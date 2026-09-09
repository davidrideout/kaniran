//! Rust-only sidecar (feature `rkyv`): the archive schema for the
//! rkyv-backed dictionary store. [`KaniSnapshot`] holds every table the
//! runtime seam ([`KaniPostgresBackend`](crate::conn::kani_postgres_backend::KaniPostgresBackend))
//! reads, each as one row vector captured in physical row order
//! (`ORDER BY ctid`) — the order Postgres returns rows for queries with
//! no `ORDER BY`, which several seam queries and their downstream
//! consumers depend on, plus the [`KaniSnapshotIndexes`] the backend
//! serves lookups from. Written by the `kaniran-rkyv-dumper` binary in
//! kaniran-loader; read by the in-memory backend.

use crate::dict::dao::{
    ConjProp, ConjSourceReading, Conjugation, Entry, Gloss, RestrictedReadings, Sense, SenseProp,
};
use crate::kanji::dao::{Kanji, Meaning, Okurigana, Reading};

/// Bumped on any change to [`KaniSnapshot`] or the row structs it
/// contains. Readers must refuse an archive whose
/// [`KaniSnapshotMeta::format_version`] differs.
///
/// v2: dropped the unused `Entry.content` field (raw JMdict XML,
/// ~80 MB across the corpus).
///
/// v3: added [`KaniSnapshotIndexes`], so the backend maps the lookup
/// indexes instead of rebuilding them from every row at startup.
pub const KANI_SNAPSHOT_FORMAT_VERSION: u32 = 4;

/// Slot value for a key with no row, in [`KaniUniqueKeyIndex`].
pub const KANI_ORDINAL_ABSENT: u32 = u32::MAX;

/// A row ordinal as it sits in the archive (fixed little-endian);
/// call `.to_native()` before indexing a table with it.
pub type KaniArchivedOrdinal = rkyv::Archived<u32>;

/// The first eight bytes of `text`, zero-padded and read big-endian,
/// so ordering the numbers orders the strings. Both the dumper (when
/// it fills [`KaniTextIndex::prefixes`]) and the backend (when it
/// searches them) key on this function.
#[inline]
pub fn kani_text_prefix(text: &str) -> u64 {
    let bytes = text.as_bytes();
    let mut padded = [0u8; 8];
    let take = bytes.len().min(8);
    padded[..take].copy_from_slice(&bytes[..take]);
    u64::from_be_bytes(padded)
}

/// Identity stamp recorded inside every archive, so audits can name
/// the snapshot they ran against.
///
/// ```text
/// KaniSnapshotMeta {
///     format_version: 1,
///     source_db_name: "ichiran_latest",
///     dumped_at_unix_seconds: 1781050000,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniSnapshotMeta {
    pub format_version: u32,
    /// Database name component of the source URL (credentials and
    /// host are deliberately not recorded).
    pub source_db_name: String,
    pub dumped_at_unix_seconds: u64,
}

/// One `kanji_text` table row — the persisted columns of
/// [`crate::dict::dao::KanjiText`] without its runtime-only `state`
/// field.
///
/// ```text
/// KaniKanjiTextRow {
///     id: 50963, seq: 1536670, text: "夜空", ord: 0, common: Some(17),
///     common_tags: "[ichi1][news1][nf17]", conjugate_p: true,
///     nokanji: false, best_kana: Some("よぞら"),
/// }
/// ```
#[cfg_attr(feature = "postgres", derive(sqlx::FromRow))]
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniKanjiTextRow {
    pub id: i32,
    pub seq: i32,
    pub text: String,
    pub ord: i32,
    pub common: Option<i32>,
    pub common_tags: String,
    pub conjugate_p: bool,
    pub nokanji: bool,
    pub best_kana: Option<String>,
}

/// The dump-time furigana record of one base `kanji_text` row (see
/// [`crate::kanji::kani_furigana`]). A separate table rather than a row
/// column because this format also holds 5.3 million synthetic
/// conjugated rows, and an empty string on each of them would push the
/// archive past rkyv's 2 GiB limit.
///
/// ```text
/// KaniFuriganaRow { kanji_text_id: 50963, record: "よぞら=よ|ぞら" }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFuriganaRow {
    pub kanji_text_id: i32,
    pub record: String,
}

/// One `kana_text` table row — the persisted columns of
/// [`crate::dict::dao::KanaText`] without its runtime-only `state`
/// field.
///
/// ```text
/// KaniKanaTextRow {
///     id: 6954, seq: 1047070, text: "グリーンランド", ord: 0,
///     common: Some(0), common_tags: "[gai1]", conjugate_p: true,
///     nokanji: false, best_kanji: Some("臥児狼徳"),
/// }
/// ```
#[cfg_attr(feature = "postgres", derive(sqlx::FromRow))]
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniKanaTextRow {
    pub id: i32,
    pub seq: i32,
    pub text: String,
    pub ord: i32,
    pub common: Option<i32>,
    pub common_tags: String,
    pub conjugate_p: bool,
    pub nokanji: bool,
    pub best_kanji: Option<String>,
}

/// Direct-indexed map from a unique integer key to the ordinal of its
/// row. `min_key` is subtracted before indexing, so the vector covers
/// the key range rather than starting at zero, and gaps in the range
/// hold [`KANI_ORDINAL_ABSENT`].
///
/// ```text
/// // rows with ids [5, 7] →
/// KaniUniqueKeyIndex { min_key: 5, ordinals: [0, u32::MAX, 1] }
/// ```
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniUniqueKeyIndex {
    pub min_key: i32,
    pub ordinals: Vec<u32>,
}

impl ArchivedKaniUniqueKeyIndex {
    #[inline]
    pub fn get(&self, key: i32) -> Option<u32> {
        let slot = key as i64 - self.min_key.to_native() as i64;
        if slot < 0 {
            return None;
        }
        let ordinal = self.ordinals.get(slot as usize)?.to_native();
        (ordinal != KANI_ORDINAL_ABSENT).then_some(ordinal)
    }
}

/// Direct-indexed map from an integer key to that key's run of row
/// ordinals, ascending = physical row order. Key `key` owns
/// `ordinals[offsets[key - min_key] .. offsets[key - min_key + 1]]`,
/// so `offsets` carries one entry per key slot plus a terminator and
/// an absent key is an empty run.
///
/// ```text
/// // rows with keys [1, 1, 3, 3, 3] →
/// KaniIntSpanIndex { min_key: 1, offsets: [0, 2, 2, 5], ordinals: [0, 1, 2, 3, 4] }
/// // key 1 → [0, 1]; key 2 → []; key 3 → [2, 3, 4]
/// ```
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniIntSpanIndex {
    pub min_key: i32,
    pub offsets: Vec<u32>,
    pub ordinals: Vec<u32>,
}

impl ArchivedKaniIntSpanIndex {
    #[inline]
    pub fn get(&self, key: i32) -> Option<&[KaniArchivedOrdinal]> {
        let slot = key as i64 - self.min_key.to_native() as i64;
        if slot < 0 {
            return None;
        }
        let slot = slot as usize;
        if slot + 1 >= self.offsets.len() {
            return None;
        }
        let start = self.offsets[slot].to_native() as usize;
        let end = self.offsets[slot + 1].to_native() as usize;
        if start == end {
            return None;
        }
        Some(&self.ordinals[start..end])
    }

    #[inline]
    pub fn contains_key(&self, key: i32) -> bool {
        self.get(key).is_some()
    }
}

/// Text-keyed index: row ordinals permuted into (row text, ordinal)
/// order, so one key's rows form one ascending run, alongside each
/// row's [`kani_text_prefix`]. The prefixes settle most steps of a
/// binary search without reaching into the archived row, which both
/// speeds the search up and keeps it off the row pages.
///
/// ```text
/// // rows ["猫", "犬", "猫"] →
/// KaniTextIndex { prefixes: [prefix("犬"), prefix("猫"), prefix("猫")], ordinals: [1, 0, 2] }
/// ```
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniTextIndex {
    pub prefixes: Vec<u64>,
    pub ordinals: Vec<u32>,
}

impl ArchivedKaniTextIndex {
    /// `text_of` resolves a row ordinal to that row's text; the caller
    /// owns the table, so this type stays free of table knowledge.
    #[inline]
    pub fn get<'index, F>(
        &'index self,
        key: &str,
        text_of: F,
    ) -> Option<&'index [KaniArchivedOrdinal]>
    where
        F: Fn(u32) -> &'index str,
    {
        let key_prefix = kani_text_prefix(key);
        let prefixes: &[rkyv::Archived<u64>] = &self.prefixes;
        let tie_start = prefixes.partition_point(|prefix| prefix.to_native() < key_prefix);
        let tie_len =
            prefixes[tie_start..].partition_point(|prefix| prefix.to_native() <= key_prefix);
        let tied = &self.ordinals[tie_start..tie_start + tie_len];
        let start = tied.partition_point(|ordinal| text_of(ordinal.to_native()) < key);
        if start == tied.len() || text_of(tied[start].to_native()) != key {
            return None;
        }
        let len = tied[start..].partition_point(|ordinal| text_of(ordinal.to_native()) <= key);
        Some(&tied[start..start + len])
    }
}

/// Every lookup index the backend serves queries from, computed by the
/// dumper. Names match the query shapes in
/// [`KaniRkyvBackend`](crate::conn::rkyv::KaniRkyvBackend):
/// `*_by_id` and `entry_by_seq` are unique-key, the rest are runs.
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniSnapshotIndexes {
    pub entry_by_seq: KaniUniqueKeyIndex,
    pub kanji_text_by_id: KaniUniqueKeyIndex,
    pub kanji_text_by_seq: KaniIntSpanIndex,
    pub kanji_text_by_text: KaniTextIndex,
    pub kana_text_by_id: KaniUniqueKeyIndex,
    pub kana_text_by_seq: KaniIntSpanIndex,
    pub kana_text_by_text: KaniTextIndex,
    pub conj_by_id: KaniUniqueKeyIndex,
    pub conj_by_seq: KaniIntSpanIndex,
    pub conj_by_from: KaniIntSpanIndex,
    pub conj_prop_by_conj_id: KaniIntSpanIndex,
    pub csr_by_conj_id: KaniIntSpanIndex,
    pub sense_by_id: KaniUniqueKeyIndex,
    pub sense_by_seq: KaniIntSpanIndex,
    pub gloss_by_sense_id: KaniIntSpanIndex,
    pub sense_prop_by_seq: KaniIntSpanIndex,
    pub sense_prop_by_sense_id: KaniIntSpanIndex,
    pub restricted_by_seq: KaniIntSpanIndex,
    pub kanji_by_text: KaniTextIndex,
    pub reading_by_kanji_id: KaniIntSpanIndex,
    pub okurigana_by_reading_id: KaniIntSpanIndex,
    pub meaning_by_kanji_id: KaniIntSpanIndex,
}

/// The whole runtime dictionary as one serializable value. Every row
/// vector is in the source table's physical (ctid) order; a row's
/// index within its vector is its tie-break ordinal for reproducing
/// Postgres result orderings.
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniSnapshot {
    pub meta: KaniSnapshotMeta,
    pub entries: Vec<Entry>,
    pub kanji_texts: Vec<KaniKanjiTextRow>,
    pub kana_texts: Vec<KaniKanaTextRow>,
    pub conjugations: Vec<Conjugation>,
    pub conj_props: Vec<ConjProp>,
    pub conj_source_readings: Vec<ConjSourceReading>,
    pub senses: Vec<Sense>,
    pub glosses: Vec<Gloss>,
    pub sense_props: Vec<SenseProp>,
    pub restricted_readings: Vec<RestrictedReadings>,
    /// Kanjidic character records (table `kanji` — single characters,
    /// distinct from the JMdict word writings in `kanji_texts`).
    pub kanji: Vec<Kanji>,
    /// Kanjidic per-character readings (table `reading`).
    pub readings: Vec<Reading>,
    /// Kanjidic okurigana fragments (table `okurigana`).
    pub okurigana: Vec<Okurigana>,
    /// Kanjidic English meanings (table `meaning`).
    pub meanings: Vec<Meaning>,
    /// Furigana of the base kanji forms, sorted by `kanji_text_id` for
    /// binary search.
    pub kani_furigana: Vec<KaniFuriganaRow>,
    pub indexes: KaniSnapshotIndexes,
}
