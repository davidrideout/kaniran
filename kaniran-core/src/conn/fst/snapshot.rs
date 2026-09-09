//! The FST archive schema — sibling of
//! [`kani_snapshot`](crate::conn::rkyv::snapshot).
//! A 16-byte header ([`KANI_FST_MAGIC`] + format version + padding)
//! followed by the rkyv bytes of [`KaniFstSnapshot`].
//! Written by `kaniran-rkyv-dumper --format fst`; read by
//! [`KaniFstBackend`](crate::conn::fst::KaniFstBackend).

use std::collections::BTreeMap;
use super::conj::*;
use super::index::*;
use super::surface::*;

/// FST archive starts with this magic; nothing else does.
pub const KANI_FST_MAGIC: [u8; 8] = *b"KANIFST1";

/// Bumped on any change to [`KaniFstSnapshot`] or the row structs
/// it contains. Readers will refuse an archive whose header version
/// (and [`KaniFstSnapshotMeta::format_version`]) differs.
pub const KANI_FST_FORMAT_VERSION: u32 = 2;

/// Header length in bytes: magic + little-endian `u32` version + zero
/// padding. A multiple of 16 so the rkyv payload keeps the mmap's
/// page alignment.
pub const KANI_FST_HEADER_LEN: usize = 16;

/// The 16 header bytes for the current format version.
pub fn kani_fst_header() -> [u8; KANI_FST_HEADER_LEN] {
    let mut header = [0u8; KANI_FST_HEADER_LEN];
    header[..8].copy_from_slice(&KANI_FST_MAGIC);
    header[8..12].copy_from_slice(&KANI_FST_FORMAT_VERSION.to_le_bytes());
    header
}

/// Parse an FST header: `Some(version)` when `bytes` starts with the
/// magic, `None` otherwise (a full snapshot, or too short).
pub fn kani_fst_header_version(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < KANI_FST_HEADER_LEN || bytes[..8] != KANI_FST_MAGIC {
        return None;
    }
    Some(u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]))
}

/// Identity stamp recorded inside every FST archive, mirroring
/// [`KaniSnapshotMeta`](crate::conn::rkyv::snapshot::KaniSnapshotMeta).
///
/// ```text
/// KaniFstSnapshotMeta {
///     format_version: 1,
///     source_db_name: "ichiran_latest",
///     dumped_at_unix_seconds: 1781050000,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSnapshotMeta {
    pub format_version: u32,
    /// Database name component of the source URL (credentials and
    /// host are deliberately not recorded).
    pub source_db_name: String,
    pub dumped_at_unix_seconds: u64,
}

/// One `entry` table row. `n_kanji` / `n_kana` are row counts per seq
/// (max observed 42), narrowed to `u8`.
///
/// ```text
/// KaniFstEntryRow {
///     seq: 1536670, root_p: true, n_kanji: 1, n_kana: 1,
///     primary_nokanji: false,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstEntryRow {
    pub seq: i32,
    pub root_p: bool,
    pub n_kanji: u8,
    pub n_kana: u8,
    pub primary_nokanji: bool,
}

/// `kanji_text` table row. `ord` (position within the entry) and `common`
/// (news-frequency rank, 0–48) are narrowed to `u8`. `ctid` is the
/// row's physical position in the FULL original table (real and
/// synthetic rows interleaved)
///
/// ```text
/// KaniFstKanjiTextRow {
///     id: 50963, seq: 1536670, text: "夜空", ord: 0, common: Some(17),
///     common_tags: "[ichi1][news1][nf17]", conjugate_p: true,
///     nokanji: false, best_kana: Some("よぞら"), ctid: 50962,
///     kani_furigana: "よぞら=よ|ぞら",
/// }
/// ```
///
/// `kani_furigana` is the dump-time furigana record of the form, one
/// alignment per applicable kana (see [`crate::kanji::kani_furigana`]);
/// empty when no kana aligns.
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstKanjiTextRow {
    pub id: i32,
    pub seq: i32,
    pub text: String,
    pub ord: u8,
    pub common: Option<u8>,
    pub common_tags: String,
    pub conjugate_p: bool,
    pub nokanji: bool,
    pub best_kana: Option<String>,
    pub ctid: u32,
    pub kani_furigana: String,
}

/// `kana_text` table row — same narrowing and `ctid` role as
/// [`KaniFstKanjiTextRow`].
///
/// ```text
/// KaniFstKanaTextRow {
///     id: 6954, seq: 1047070, text: "グリーンランド", ord: 0,
///     common: Some(0), common_tags: "[gai1]", conjugate_p: true,
///     nokanji: false, best_kanji: Some("臥児狼徳"), ctid: 6953,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstKanaTextRow {
    pub id: i32,
    pub seq: i32,
    pub text: String,
    pub ord: u8,
    pub common: Option<u8>,
    pub common_tags: String,
    pub conjugate_p: bool,
    pub nokanji: bool,
    pub best_kanji: Option<String>,
    pub ctid: u32,
}

/// One `sense` table row. `ord` (sense position within the entry) is
/// narrowed to `u8`.
///
/// ```text
/// KaniFstSenseRow { id: 100, seq: 1000090, ord: 0 }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSenseRow {
    pub id: i32,
    pub seq: i32,
    pub ord: u8,
}

/// One `gloss` table row, without its never-read serial `id`; `ord`
/// narrowed to `u8`.
///
/// ```text
/// KaniFstGlossRow { sense_id: 100, text: "circle", ord: 0 }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstGlossRow {
    pub sense_id: i32,
    pub text: String,
    pub ord: u8,
}

/// One `sense_prop` table row, without its never-read serial `id`;
/// `ord` narrowed to `u8`.
///
/// ```text
/// KaniFstSensePropRow {
///     tag: "pos", sense_id: 100, text: "n", ord: 0, seq: 1000090,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSensePropRow {
    pub tag: String,
    pub sense_id: i32,
    pub text: String,
    pub ord: u8,
    pub seq: i32,
}

/// One `restricted_readings` table row, without its never-read serial
/// `id`.
///
/// ```text
/// KaniFstRestrictedReadingRow {
///     seq: 1000090, reading: "まる", text: "丸",
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstRestrictedReadingRow {
    pub seq: i32,
    pub reading: String,
    pub text: String,
}

/// One kanjidic `kanji` character row. Radical numbers (≤214), grade
/// (≤10), and stroke count (≤34) are narrowed to `u8`.
///
/// ```text
/// KaniFstKanjiRow {
///     id: 662, text: "夜", radical_c: 36, radical_n: 36,
///     grade: Some(2), strokes: 8, freq: Some(487),
///     stat_common: 4761, stat_irregular: 41,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstKanjiRow {
    pub id: i32,
    pub text: String,
    pub radical_c: u8,
    pub radical_n: u8,
    pub grade: Option<u8>,
    pub strokes: u8,
    pub freq: Option<i32>,
    pub stat_common: i32,
    pub stat_irregular: i32,
}

/// One kanjidic `reading` row (all columns read; `id` is the join key
/// for okurigana).
///
/// ```text
/// KaniFstReadingRow {
///     id: 5347, kanji_id: 662, reading_type: "ja_kun", text: "よ",
///     suffixp: false, prefixp: false, stat_common: 587,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstReadingRow {
    pub id: i32,
    pub kanji_id: i32,
    pub reading_type: String,
    pub text: String,
    pub suffixp: bool,
    pub prefixp: bool,
    pub stat_common: i32,
}

/// One kanjidic `okurigana` row, without its never-read serial `id`.
///
/// ```text
/// KaniFstOkuriganaRow { reading_id: 5347, text: "する" }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstOkuriganaRow {
    pub reading_id: i32,
    pub text: String,
}

/// One kanjidic `meaning` row (`id` kept — the reader sorts meanings
/// by it).
///
/// ```text
/// KaniFstMeaningRow { id: 3025, kanji_id: 662, text: "night" }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstMeaningRow {
    pub id: i32,
    pub kanji_id: i32,
    pub text: String,
}

/// The whole runtime dictionary as one serializable value. Every row
/// vector is in the source table's physical (ctid) order.
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSnapshot {
    pub meta: KaniFstSnapshotMeta,
    pub entries: Vec<KaniFstEntryRow>,
    /// REAL `kanji_text` rows only; each carries its
    /// original physical position in `ctid`. The synthetic rows live
    /// in `kanji_surface`.
    pub kanji_texts: Vec<KaniFstKanjiTextRow>,
    /// REAL `kana_text` rows only — see `kanji_texts`.
    pub kana_texts: Vec<KaniFstKanaTextRow>,
    /// The dropped synthetic `kana_text` rows: FST + front-coded text
    /// + 12-byte derivs + overrides.
    pub kana_surface: KaniFstSurfaceTable,
    /// The dropped synthetic `kanji_text` rows.
    pub kanji_surface: KaniFstSurfaceTable,
    /// One `fst::Set` over the union of every distinct surface text in
    /// both tables, real and synthetic. Serves only
    /// [`kani_fst_prefix_lens`] — values are not stored; matched
    /// texts fetch their rows through the ordinary by-text lookups.
    pub surface_prefix_fst_bytes: Vec<u8>,
    /// The `conjugation` table flattened with its `conj_prop` flags —
    /// one row per stored conjugation, in `conjugation` ctid order.
    /// Replaces the `conjugation` / `conj_prop` / `conj_source_reading`
    /// tables.
    pub flat_conjugations: Vec<KaniFstFlatConjRow>,
    /// Packed props of the flat-conj rows whose `packed_prop` is
    /// [`KANI_CONJ_PROP_ESCAPE`] (more than one `conj_prop` row).
    pub flat_conj_extra_props: KaniFstExtraPropsTable,
    /// Verbatim source readings of the errata conjugations the
    /// flag-driven regeneration cannot reproduce, keyed by `conj_id`.
    pub csr_overrides: KaniFstCsrOverridesTable,
    pub senses: Vec<KaniFstSenseRow>,
    pub glosses: Vec<KaniFstGlossRow>,
    pub sense_props: Vec<KaniFstSensePropRow>,
    pub restricted_readings: Vec<KaniFstRestrictedReadingRow>,
    /// Kanjidic character records (table `kanji` — single characters,
    /// distinct from the JMdict word writings in `kanji_texts`).
    pub kanji: Vec<KaniFstKanjiRow>,
    /// Kanjidic per-character readings (table `reading`).
    pub readings: Vec<KaniFstReadingRow>,
    /// Kanjidic okurigana fragments (table `okurigana`).
    pub okurigana: Vec<KaniFstOkuriganaRow>,
    /// Kanjidic English meanings (table `meaning`).
    pub meanings: Vec<KaniFstMeaningRow>,
    /// Lookup indexes over the table vectors above, built by
    /// [`KaniFstSnapshot::build_indexes`] in the dumper and served
    /// from the mmap by the reader. Empty until `build_indexes` runs.
    pub indexes: KaniFstIndexes,
}

impl KaniFstSnapshot {
    /// Compute every lookup index from the table vectors and store it
    /// in `self.indexes`. Each ordinal run is built by walking rows in
    /// archive (ctid) order, so runs come out ascending — single-key
    /// lookups reproduce Postgres no-`ORDER BY` result order. Called
    /// once by the dumper before serialization.
    pub fn build_indexes(&mut self) {
        // entry.seq is unique; ascending insertion order via BTreeMap.
        let mut entry_map: BTreeMap<i32, u32> = BTreeMap::new();
        for (ordinal, row) in self.entries.iter().enumerate() {
            entry_map.insert(row.seq, ordinal as u32);
        }
        let entry_by_seq = build_unique(entry_map);

        let mut kanji_text_by_id: BTreeMap<i32, u32> = BTreeMap::new();
        let mut kanji_text_by_seq: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        let mut kanji_text_by_text: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.kanji_texts.iter().enumerate() {
            let ordinal = ordinal as u32;
            kanji_text_by_id.insert(row.id, ordinal);
            kanji_text_by_seq.entry(row.seq).or_default().push(ordinal);
            kanji_text_by_text.entry(row.text.clone()).or_default().push(ordinal);
        }

        let mut kana_text_by_id: BTreeMap<i32, u32> = BTreeMap::new();
        let mut kana_text_by_seq: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        let mut kana_text_by_text: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.kana_texts.iter().enumerate() {
            let ordinal = ordinal as u32;
            kana_text_by_id.insert(row.id, ordinal);
            kana_text_by_seq.entry(row.seq).or_default().push(ordinal);
            kana_text_by_text.entry(row.text.clone()).or_default().push(ordinal);
        }

        let mut conj_by_id: Vec<(i32, u32)> = Vec::new();
        let mut conj_by_seq: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        let mut conj_by_from: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.flat_conjugations.iter().enumerate() {
            let ordinal = ordinal as u32;
            conj_by_id.push((row.conj_id, ordinal));
            conj_by_seq.entry(row.seq).or_default().push(ordinal);
            conj_by_from.entry(row.root_seq).or_default().push(ordinal);
        }

        let mut sense_by_id: Vec<(i32, u32)> = Vec::new();
        let mut sense_by_seq: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.senses.iter().enumerate() {
            let ordinal = ordinal as u32;
            sense_by_id.push((row.id, ordinal));
            sense_by_seq.entry(row.seq).or_default().push(ordinal);
        }

        let mut gloss_by_sense_id: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.glosses.iter().enumerate() {
            gloss_by_sense_id.entry(row.sense_id).or_default().push(ordinal as u32);
        }

        let mut sense_prop_by_seq: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        let mut sense_prop_by_sense_id: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.sense_props.iter().enumerate() {
            let ordinal = ordinal as u32;
            sense_prop_by_seq.entry(row.seq).or_default().push(ordinal);
            sense_prop_by_sense_id.entry(row.sense_id).or_default().push(ordinal);
        }

        let mut restricted_by_seq: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.restricted_readings.iter().enumerate() {
            restricted_by_seq.entry(row.seq).or_default().push(ordinal as u32);
        }

        let mut kanji_by_text: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.kanji.iter().enumerate() {
            kanji_by_text.entry(row.text.clone()).or_default().push(ordinal as u32);
        }

        let mut reading_by_kanji_id: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.readings.iter().enumerate() {
            reading_by_kanji_id.entry(row.kanji_id).or_default().push(ordinal as u32);
        }

        let mut okurigana_by_reading_id: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.okurigana.iter().enumerate() {
            okurigana_by_reading_id.entry(row.reading_id).or_default().push(ordinal as u32);
        }

        let mut meaning_by_kanji_id: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
        for (ordinal, row) in self.meanings.iter().enumerate() {
            meaning_by_kanji_id.entry(row.kanji_id).or_default().push(ordinal as u32);
        }

        self.indexes = KaniFstIndexes {
            entry_by_seq,
            kanji_text_by_id: build_unique(kanji_text_by_id),
            kanji_text_by_seq: build_keyed(kanji_text_by_seq),
            kanji_text_by_text: build_text(kanji_text_by_text),
            kana_text_by_id: build_unique(kana_text_by_id),
            kana_text_by_seq: build_keyed(kana_text_by_seq),
            kana_text_by_text: build_text(kana_text_by_text),
            conj_by_id: build_dense(&conj_by_id),
            conj_by_seq: build_keyed(conj_by_seq),
            conj_by_from: build_keyed(conj_by_from),
            sense_by_id: build_dense(&sense_by_id),
            sense_by_seq: build_keyed(sense_by_seq),
            gloss_by_sense_id: build_keyed(gloss_by_sense_id),
            sense_prop_by_seq: build_keyed(sense_prop_by_seq),
            sense_prop_by_sense_id: build_keyed(sense_prop_by_sense_id),
            restricted_by_seq: build_keyed(restricted_by_seq),
            kanji_by_text: build_text(kanji_by_text),
            reading_by_kanji_id: build_keyed(reading_by_kanji_id),
            okurigana_by_reading_id: build_keyed(okurigana_by_reading_id),
            meaning_by_kanji_id: build_keyed(meaning_by_kanji_id),
        };
    }
}

