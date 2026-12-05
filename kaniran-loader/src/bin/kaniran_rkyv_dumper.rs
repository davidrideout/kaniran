//! Dumps the runtime dictionary tables of a kaniran Postgres database
//! into one rkyv archive: the full [`KaniSnapshot`] by default, or the
//! FST [`KaniFstSnapshot`] with `--format fst`.
//!
//! ```sh
//! cargo run --release -p kaniran-loader --bin kaniran-rkyv-dumper -- \
//!     --out kaniran_snapshot.rkyv [--format fst]
//! ```
//!
//! Peak memory is roughly two and a half times the archive size.

use clap::Parser;
use futures_util::TryStreamExt;
use kaniran_core::conn::get_ichiran_connection_env::get_ichiran_connection_env;
use kaniran_core::conn::KaniDbError;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use kaniran_core::conn::fst::{
    kani_build_surface_prefix_fst, kani_fst_header, kani_pack_conj_prop, ArchivedKaniFstSnapshot,
    KaniFstCsrOverridePairRow, KaniFstCsrOverridesTable, KaniFstEntryRow,
    KaniFstExtraPropsTable, KaniFstFlatConjRow, KaniFstGlossRow, KaniFstIndexes,
    KaniFstKanaTextRow, KaniFstKanjiRow, KaniFstKanjiTextRow, KaniFstMeaningRow,
    KaniFstOkuriganaRow, KaniFstReadingRow, KaniFstRestrictedReadingRow,
    KaniFstSensePropRow, KaniFstSenseRow, KaniFstSnapshot, KaniFstSnapshotMeta,
    KaniFstSurfaceRowInput, KaniFstSurfaceTable, KANI_FST_FORMAT_VERSION,
    KANI_CONJ_PROP_ESCAPE,
};
use kaniran_core::conn::fst::{
    regenerate_row_sources_from_readings, KaniConjBaseReading,
};
use kaniran_core::conn::rkyv::snapshot::{
    KaniFuriganaRow,
    kani_text_prefix, ArchivedKaniSnapshot, KaniIntSpanIndex, KaniKanaTextRow, KaniKanjiTextRow,
    KaniSnapshot, KaniSnapshotIndexes, KaniSnapshotMeta, KaniTextIndex, KaniUniqueKeyIndex,
    KANI_ORDINAL_ABSENT, KANI_SNAPSHOT_FORMAT_VERSION,
};
use kaniran_core::dict::dao::{
    ConjProp, ConjSourceReading, Conjugation, Entry, Gloss, RestrictedReadings, Sense, SenseProp,
};
use kaniran_core::kanji::dao::{Kanji, Meaning, Okurigana, Reading};
use kaniran_core::kanji::kani_furigana::{kani_applicable_kana, kani_furigana_record};
use kaniran_core::kanji::kani_reading_source::{KaniReadingSource, KANI_EXCLUDED_READING_TYPES};
use sqlx::postgres::{PgPoolOptions, PgRow};
use sqlx::PgPool;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const TABLE_NAMES: [&str; 14] = [
    "entry",
    "kanji_text",
    "kana_text",
    "conjugation",
    "conj_prop",
    "conj_source_reading",
    "sense",
    "gloss",
    "sense_prop",
    "restricted_readings",
    "kanji",
    "reading",
    "okurigana",
    "meaning",
];

#[derive(Parser)]
#[command(
    name = "kaniran-rkyv-dumper",
    about = "Dump the runtime dictionary tables into a kaniran rkyv snapshot archive"
)]
struct Args {
    /// Output archive path.
    #[arg(long, default_value = "kaniran_snapshot.rkyv")]
    out: PathBuf,

    /// Postgres URL; falls back to the layered kaniran config
    /// (DATABASE_URL env var).
    #[arg(long)]
    db_url: Option<String>,

    /// Cap the rows fetched per table. Smoke-test runs only — a capped
    /// archive is not a faithful snapshot.
    #[arg(long)]
    limit: Option<i64>,

    /// Archive format: the full snapshot (default) or the FST
    /// snapshot.
    #[arg(long, value_enum, default_value = "full")]
    format: DumpFormat,
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum DumpFormat {
    Full,
    Fst,
}

/// `1234567` → `"1,234,567"`.
fn group_digits(value: usize) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

fn rate_per_second(rows: usize, elapsed_seconds: f64) -> String {
    group_digits((rows as f64 / elapsed_seconds.max(0.001)) as usize)
}

/// Stream one table into a row vector in physical (ctid) order,
/// printing progress every 500k rows.
async fn fetch_table<Row>(
    pool: &PgPool,
    table_index: usize,
    table_name: &str,
    limit: Option<i64>,
) -> Result<Vec<Row>, sqlx::Error>
where
    Row: for<'r> sqlx::FromRow<'r, PgRow> + Send + Unpin,
{
    let started = Instant::now();
    let sql = match limit {
        Some(cap) => format!("SELECT * FROM {table_name} ORDER BY ctid LIMIT {cap}"),
        None => format!("SELECT * FROM {table_name} ORDER BY ctid"),
    };
    let mut rows: Vec<Row> = Vec::new();
    let mut stream = sqlx::query_as::<_, Row>(&sql).fetch(pool);
    while let Some(row) = stream.try_next().await? {
        rows.push(row);
        if rows.len().is_multiple_of(500_000) {
            let elapsed = started.elapsed().as_secs_f64();
            println!(
                "  …{table_name}: {} rows so far, {elapsed:.1}s elapsed, {} rows/s",
                group_digits(rows.len()),
                rate_per_second(rows.len(), elapsed),
            );
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "[{table_index}/{}] {table_name}: {} rows in {elapsed:.1}s ({} rows/s)",
        TABLE_NAMES.len(),
        group_digits(rows.len()),
        rate_per_second(rows.len(), elapsed),
    );
    Ok(rows)
}

/// The tag set the runtime senses query asks for — must match `TAGS` in
/// `kaniran-core/src/dict/senses.rs` (`get_senses_raw`).
const SENSES_QUERY_TAGS: &[&str] = &["pos", "s_inf", "stagk", "stagr", "field"];

/// Pin row order for the senses query where its ORDER BY is ambiguous.
///
/// The runtime senses query sorts by (sense.ord, tag, sense_prop.ord),
/// but ichiran's errata inserts extra pos rows with ord = 0, so a few
/// groups carry duplicate ords and Postgres breaks the tie with an
/// unstable sort that a stable sort over the archive cannot reproduce.
/// Re-run the exact runtime query for the affected seqs and renumber
/// the archived ords to the order Postgres actually returned, making
/// the sort key unique.
async fn pin_ambiguous_sense_prop_order(
    pool: &PgPool,
    senses: &[Sense],
    sense_props: &mut [SenseProp],
) -> Result<(), sqlx::Error> {
    let started = Instant::now();

    // Groups (sense_id, tag) holding duplicate ord values, restricted to
    // the tag set the runtime query asks for.
    let mut ords_seen: HashMap<(i32, usize), HashSet<i32>> = HashMap::new();
    let mut tied_groups: HashSet<(i32, usize)> = HashSet::new();
    for prop in sense_props.iter() {
        let Some(tag_index) = SENSES_QUERY_TAGS.iter().position(|tag| *tag == prop.tag) else {
            continue;
        };
        let group_key = (prop.sense_id, tag_index);
        if !ords_seen.entry(group_key).or_default().insert(prop.ord) {
            tied_groups.insert(group_key);
        }
    }
    if tied_groups.is_empty() {
        println!("sense_prop order pinning: no ambiguous groups found");
        return Ok(());
    }

    let mut affected_seqs: Vec<i32> = sense_props
        .iter()
        .filter(|prop| {
            SENSES_QUERY_TAGS
                .iter()
                .position(|tag| *tag == prop.tag)
                .is_some_and(|tag_index| tied_groups.contains(&(prop.sense_id, tag_index)))
        })
        .map(|prop| prop.seq)
        .collect();
    affected_seqs.sort_unstable();
    affected_seqs.dedup();

    let affected_seq_set: HashSet<i32> = affected_seqs.iter().copied().collect();
    let mut sense_id_by_seq_ord: HashMap<(i32, i32), i32> = HashMap::new();
    for sense in senses {
        if affected_seq_set.contains(&sense.seq) {
            sense_id_by_seq_ord.insert((sense.seq, sense.ord), sense.id);
        }
    }

    // Observed order, captured with the same SQL the runtime backend
    // sends (KaniPostgresBackend::sense_prop_rows_tagged).
    let mut new_ord_by_text: HashMap<(i32, usize, String), i32> = HashMap::new();
    let mut next_rank: HashMap<(i32, usize), i32> = HashMap::new();
    for &seq in &affected_seqs {
        let observed_rows: Vec<(i32, String, String)> = sqlx::query_as(
            "SELECT sense.ord AS ord, sense_prop.tag AS tag, sense_prop.text AS text \
             FROM sense, sense_prop \
             WHERE sense.seq = $1 \
               AND sense_prop.sense_id = sense.id \
               AND sense_prop.tag = ANY($2) \
             ORDER BY sense.ord, sense_prop.tag, sense_prop.ord",
        )
        .bind(seq)
        .bind(SENSES_QUERY_TAGS)
        .fetch_all(pool)
        .await?;
        for (sense_ord, tag, text) in observed_rows {
            let Some(tag_index) = SENSES_QUERY_TAGS.iter().position(|candidate| *candidate == tag)
            else {
                continue;
            };
            let Some(&sense_id) = sense_id_by_seq_ord.get(&(seq, sense_ord)) else {
                continue;
            };
            if !tied_groups.contains(&(sense_id, tag_index)) {
                continue;
            }
            let rank = next_rank.entry((sense_id, tag_index)).or_insert(0);
            if new_ord_by_text
                .insert((sense_id, tag_index, text), *rank)
                .is_some()
            {
                panic!(
                    "sense_prop group (sense_id {sense_id}, tag {}) repeats a text — \
                     observed order is ambiguous, cannot pin",
                    SENSES_QUERY_TAGS[tag_index],
                );
            }
            *rank += 1;
        }
    }

    let mut renumbered = 0usize;
    for prop in sense_props.iter_mut() {
        let Some(tag_index) = SENSES_QUERY_TAGS.iter().position(|tag| *tag == prop.tag) else {
            continue;
        };
        if !tied_groups.contains(&(prop.sense_id, tag_index)) {
            continue;
        }
        match new_ord_by_text.get(&(prop.sense_id, tag_index, prop.text.clone())) {
            Some(&rank) => {
                prop.ord = rank;
                renumbered += 1;
            }
            None => panic!(
                "sense_prop row (sense_id {}, tag {}, text {}) missing from the \
                 observed-order query",
                prop.sense_id, prop.tag, prop.text,
            ),
        }
    }
    println!(
        "pinned sense_prop order: {renumbered} rows renumbered across {} groups / {} seqs in {:.1}s",
        tied_groups.len(),
        affected_seqs.len(),
        started.elapsed().as_secs_f64(),
    );
    Ok(())
}


/// The fetched row vectors. Moved field-by-field into [`KaniSnapshot`]
/// after index construction.
struct KaniDumpedTables {
    entries: Vec<Entry>,
    kanji_texts: Vec<KaniKanjiTextRow>,
    kana_texts: Vec<KaniKanaTextRow>,
    conjugations: Vec<Conjugation>,
    conj_props: Vec<ConjProp>,
    conj_source_readings: Vec<ConjSourceReading>,
    senses: Vec<Sense>,
    glosses: Vec<Gloss>,
    sense_props: Vec<SenseProp>,
    restricted_readings: Vec<RestrictedReadings>,
    kanji: Vec<Kanji>,
    readings: Vec<Reading>,
    okurigana: Vec<Okurigana>,
    meanings: Vec<Meaning>,
}

/// Smallest and largest key, for sizing a direct-indexed vector from
/// the key range rather than from zero.
fn key_range(keys: &[i32]) -> (i32, usize) {
    let min_key = keys.iter().copied().min().unwrap_or(0);
    let max_key = keys.iter().copied().max().unwrap_or(min_key);
    (min_key, (max_key as i64 - min_key as i64 + 1) as usize)
}

/// Direct-indexed index over a unique integer key: slot `key -
/// min_key` holds that key's row ordinal. Panics on a repeated key —
/// every caller indexes a primary key or an entry seq.
fn unique_key_index(label: &str, keys: &[i32]) -> KaniUniqueKeyIndex {
    let (min_key, span) = key_range(keys);
    let mut ordinals = vec![KANI_ORDINAL_ABSENT; span];
    for (ordinal, key) in keys.iter().enumerate() {
        let slot = (*key as i64 - min_key as i64) as usize;
        assert_eq!(
            ordinals[slot], KANI_ORDINAL_ABSENT,
            "{label}: key {key} appears on more than one row",
        );
        ordinals[slot] = ordinal as u32;
    }
    KaniUniqueKeyIndex { min_key, ordinals }
}

/// Direct-indexed index from key to that key's run of row ordinals.
/// Every run comes out ascending — physical row order.
fn int_span_index(keys: &[i32]) -> KaniIntSpanIndex {
    let (min_key, span) = key_range(keys);
    let mut offsets = vec![0u32; span + 1];
    for key in keys {
        let slot = (*key as i64 - min_key as i64) as usize;
        offsets[slot + 1] += 1;
    }
    for slot in 0..span {
        offsets[slot + 1] += offsets[slot];
    }
    let mut filled = vec![0u32; span];
    let mut ordinals = vec![0u32; keys.len()];
    for (ordinal, key) in keys.iter().enumerate() {
        let slot = (*key as i64 - min_key as i64) as usize;
        ordinals[(offsets[slot] + filled[slot]) as usize] = ordinal as u32;
        filled[slot] += 1;
    }
    KaniIntSpanIndex {
        min_key,
        offsets,
        ordinals,
    }
}

/// Text index: row ordinals permuted into (row text, ordinal) order
/// — one key's rows form one ascending run — plus each row's 8-byte
/// key prefix.
fn text_index(texts: &[&str]) -> KaniTextIndex {
    let mut ordinals: Vec<u32> = (0..texts.len() as u32).collect();
    ordinals.sort_unstable_by(|left, right| {
        texts[*left as usize]
            .cmp(texts[*right as usize])
            .then(left.cmp(right))
    });
    let prefixes: Vec<u64> = ordinals
        .iter()
        .map(|ordinal| kani_text_prefix(texts[*ordinal as usize]))
        .collect();
    KaniTextIndex { prefixes, ordinals }
}

/// Checks: each run ascends, holds only rows carrying that key, and
/// the runs together account for every row exactly once.
fn verify_int_span_index(label: &str, index: &KaniIntSpanIndex, keys: &[i32]) {
    assert_eq!(
        index.offsets.len(),
        key_range(keys).1 + 1,
        "{label}: offsets do not cover the key range plus a terminator",
    );
    assert_eq!(index.offsets[0], 0, "{label}: first offset is not zero");
    assert_eq!(
        *index.offsets.last().expect("offsets carry a terminator") as usize,
        keys.len(),
        "{label}: runs do not account for every row",
    );
    assert_eq!(
        index.ordinals.len(),
        keys.len(),
        "{label}: ordinal arena length diverges from the row count",
    );
    for slot in 0..index.offsets.len() - 1 {
        let start = index.offsets[slot] as usize;
        let end = index.offsets[slot + 1] as usize;
        let expected_key = index.min_key + slot as i32;
        for position in start..end {
            let ordinal = index.ordinals[position];
            assert_eq!(
                keys[ordinal as usize], expected_key,
                "{label}: run for key {expected_key} holds a row keyed {}",
                keys[ordinal as usize],
            );
            if position > start {
                assert!(
                    index.ordinals[position - 1] < ordinal,
                    "{label}: run for key {expected_key} is not ascending",
                );
            }
        }
    }
}

fn verify_unique_key_index(label: &str, index: &KaniUniqueKeyIndex, keys: &[i32]) {
    let mut present = 0usize;
    for (slot, ordinal) in index.ordinals.iter().enumerate() {
        if *ordinal == KANI_ORDINAL_ABSENT {
            continue;
        }
        present += 1;
        assert_eq!(
            keys[*ordinal as usize],
            index.min_key + slot as i32,
            "{label}: slot holds a row carrying a different key",
        );
    }
    assert_eq!(present, keys.len(), "{label}: not every row is reachable");
}

fn verify_text_index(label: &str, index: &KaniTextIndex, texts: &[&str]) {
    assert_eq!(
        index.ordinals.len(),
        texts.len(),
        "{label}: permutation length diverges from the row count",
    );
    assert_eq!(
        index.prefixes.len(),
        texts.len(),
        "{label}: prefix length diverges from the row count",
    );
    for (position, ordinal) in index.ordinals.iter().enumerate() {
        assert_eq!(
            index.prefixes[position],
            kani_text_prefix(texts[*ordinal as usize]),
            "{label}: prefix does not match its row text",
        );
        if position == 0 {
            continue;
        }
        let earlier = index.ordinals[position - 1];
        let earlier_text = texts[earlier as usize];
        let text = texts[*ordinal as usize];
        assert!(
            earlier_text < text || (earlier_text == text && earlier < *ordinal),
            "{label}: permutation is not (text, ordinal)-ordered",
        );
    }
}

/// Compute every lookup index the backend serves queries from. Each
/// one is verified against its key vector before it goes in.
fn build_indexes(tables: &KaniDumpedTables) -> KaniSnapshotIndexes {
    let started = Instant::now();

    macro_rules! int_span {
        ($label:literal, $keys:expr) => {{
            let keys: Vec<i32> = $keys;
            let index = int_span_index(&keys);
            verify_int_span_index($label, &index, &keys);
            index
        }};
    }
    macro_rules! unique_key {
        ($label:literal, $keys:expr) => {{
            let keys: Vec<i32> = $keys;
            let index = unique_key_index($label, &keys);
            verify_unique_key_index($label, &index, &keys);
            index
        }};
    }
    macro_rules! by_text {
        ($label:literal, $texts:expr) => {{
            let texts: Vec<&str> = $texts;
            let index = text_index(&texts);
            verify_text_index($label, &index, &texts);
            index
        }};
    }

    let indexes = KaniSnapshotIndexes {
        entry_by_seq: unique_key!(
            "entry_by_seq",
            tables.entries.iter().map(|row| row.seq).collect()
        ),
        kanji_text_by_id: unique_key!(
            "kanji_text_by_id",
            tables.kanji_texts.iter().map(|row| row.id).collect()
        ),
        kanji_text_by_seq: int_span!(
            "kanji_text_by_seq",
            tables.kanji_texts.iter().map(|row| row.seq).collect()
        ),
        kanji_text_by_text: by_text!(
            "kanji_text_by_text",
            tables
                .kanji_texts
                .iter()
                .map(|row| row.text.as_str())
                .collect()
        ),
        kana_text_by_id: unique_key!(
            "kana_text_by_id",
            tables.kana_texts.iter().map(|row| row.id).collect()
        ),
        kana_text_by_seq: int_span!(
            "kana_text_by_seq",
            tables.kana_texts.iter().map(|row| row.seq).collect()
        ),
        kana_text_by_text: by_text!(
            "kana_text_by_text",
            tables
                .kana_texts
                .iter()
                .map(|row| row.text.as_str())
                .collect()
        ),
        conj_by_id: unique_key!(
            "conj_by_id",
            tables.conjugations.iter().map(|row| row.id).collect()
        ),
        conj_by_seq: int_span!(
            "conj_by_seq",
            tables.conjugations.iter().map(|row| row.seq).collect()
        ),
        conj_by_from: int_span!(
            "conj_by_from",
            tables
                .conjugations
                .iter()
                .map(|row| row.seq_from)
                .collect()
        ),
        conj_prop_by_conj_id: int_span!(
            "conj_prop_by_conj_id",
            tables.conj_props.iter().map(|row| row.conj_id).collect()
        ),
        csr_by_conj_id: int_span!(
            "csr_by_conj_id",
            tables
                .conj_source_readings
                .iter()
                .map(|row| row.conj_id)
                .collect()
        ),
        sense_by_id: unique_key!(
            "sense_by_id",
            tables.senses.iter().map(|row| row.id).collect()
        ),
        sense_by_seq: int_span!(
            "sense_by_seq",
            tables.senses.iter().map(|row| row.seq).collect()
        ),
        gloss_by_sense_id: int_span!(
            "gloss_by_sense_id",
            tables.glosses.iter().map(|row| row.sense_id).collect()
        ),
        sense_prop_by_seq: int_span!(
            "sense_prop_by_seq",
            tables.sense_props.iter().map(|row| row.seq).collect()
        ),
        sense_prop_by_sense_id: int_span!(
            "sense_prop_by_sense_id",
            tables
                .sense_props
                .iter()
                .map(|row| row.sense_id)
                .collect()
        ),
        restricted_by_seq: int_span!(
            "restricted_by_seq",
            tables
                .restricted_readings
                .iter()
                .map(|row| row.seq)
                .collect()
        ),
        kanji_by_text: by_text!(
            "kanji_by_text",
            tables
                .kanji
                .iter()
                .map(|row| row.text.as_str())
                .collect()
        ),
        reading_by_kanji_id: int_span!(
            "reading_by_kanji_id",
            tables.readings.iter().map(|row| row.kanji_id).collect()
        ),
        okurigana_by_reading_id: int_span!(
            "okurigana_by_reading_id",
            tables
                .okurigana
                .iter()
                .map(|row| row.reading_id)
                .collect()
        ),
        meaning_by_kanji_id: int_span!(
            "meaning_by_kanji_id",
            tables.meanings.iter().map(|row| row.kanji_id).collect()
        ),
    };
    println!(
        "indexes: 22 built and verified in {:.1}s",
        started.elapsed().as_secs_f64(),
    );
    indexes
}

// --- fetched rows -> FST rows (checked narrowing) ---

/// Narrow a bounded `i32` column to `u8`, panicking with the column
/// name if the source data ever outgrows the FST format.
fn narrow_u8(value: i32, table: &str, column: &str) -> u8 {
    u8::try_from(value)
        .unwrap_or_else(|_| panic!("{table}.{column} value {value} does not fit u8"))
}

fn fst_entry_row(row: Entry) -> KaniFstEntryRow {
    KaniFstEntryRow {
        seq: row.seq,
        root_p: row.root_p,
        n_kanji: narrow_u8(row.n_kanji, "entry", "n_kanji"),
        n_kana: narrow_u8(row.n_kana, "entry", "n_kana"),
        primary_nokanji: row.primary_nokanji,
    }
}

/// Kanji readings from the fetched `kanji` + `reading` rows, excluded
/// types left out, in reading-id order like the runtime query, and the
/// okurigana of each reading from the `okurigana` rows.
struct KaniDumpReadingSource {
    by_char: HashMap<char, Vec<(String, String)>>,
    okurigana_by_char: HashMap<char, Vec<(String, String)>>,
}

impl KaniDumpReadingSource {
    fn from_rows(kanji: &[Kanji], readings: &[Reading], okurigana: &[Okurigana]) -> Self {
        let kanji_char_by_id: HashMap<i32, char> = kanji
            .iter()
            .filter_map(|row| row.text.chars().next().map(|c| (row.id, c)))
            .collect();
        let mut with_ids: HashMap<char, Vec<(i32, String, String)>> = HashMap::new();
        for reading in readings {
            if KANI_EXCLUDED_READING_TYPES.contains(&reading.reading_type.as_str()) {
                continue;
            }
            let Some(&c) = kanji_char_by_id.get(&reading.kanji_id) else {
                continue;
            };
            with_ids.entry(c).or_default().push((
                reading.id,
                reading.text.clone(),
                reading.reading_type.clone(),
            ));
        }
        let by_char = with_ids
            .into_iter()
            .map(|(c, mut pairs)| {
                pairs.sort_by_key(|(id, _, _)| *id);
                (c, pairs.into_iter().map(|(_, text, kind)| (text, kind)).collect())
            })
            .collect();

        let reading_by_id: HashMap<i32, &Reading> =
            readings.iter().map(|reading| (reading.id, reading)).collect();
        let mut okurigana_rows: Vec<&Okurigana> = okurigana.iter().collect();
        okurigana_rows.sort_by_key(|row| (row.reading_id, row.id));
        let mut okurigana_by_char: HashMap<char, Vec<(String, String)>> = HashMap::new();
        for row in okurigana_rows {
            let Some(reading) = reading_by_id.get(&row.reading_id) else {
                continue;
            };
            if KANI_EXCLUDED_READING_TYPES.contains(&reading.reading_type.as_str()) {
                continue;
            }
            let Some(&c) = kanji_char_by_id.get(&reading.kanji_id) else {
                continue;
            };
            let pair = (reading.text.clone(), row.text.clone());
            let pairs = okurigana_by_char.entry(c).or_default();
            if !pairs.contains(&pair) {
                pairs.push(pair);
            }
        }
        Self {
            by_char,
            okurigana_by_char,
        }
    }
}

impl KaniReadingSource for KaniDumpReadingSource {
    fn reading_pairs(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        Ok(self.by_char.get(&kanji).cloned().unwrap_or_default())
    }

    fn reading_okurigana(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        Ok(self.okurigana_by_char.get(&kanji).cloned().unwrap_or_default())
    }
}

/// Align every base kanji form against each of its applicable kana (see
/// `kaniran_core::kanji::kani_furigana`); one row per form with a
/// non-empty record, sorted by `kanji_text_id`.
fn compute_kanji_form_furigana(
    kanji_texts: &[KaniKanjiTextRow],
    kana_texts: &[KaniKanaTextRow],
    restricted_readings: &[RestrictedReadings],
    kanji: &[Kanji],
    readings: &[Reading],
    okurigana: &[Okurigana],
    conjugated_seqs: &HashSet<i32>,
) -> Result<Vec<KaniFuriganaRow>, KaniDbError> {
    let started = Instant::now();
    let source = KaniDumpReadingSource::from_rows(kanji, readings, okurigana);

    let mut kana_by_seq: HashMap<i32, Vec<&KaniKanaTextRow>> = HashMap::new();
    for kana in kana_texts {
        kana_by_seq.entry(kana.seq).or_default().push(kana);
    }
    for kana_rows in kana_by_seq.values_mut() {
        kana_rows.sort_by_key(|kana| kana.ord);
    }
    let mut restricted_by_seq: HashMap<i32, Vec<(String, String)>> = HashMap::new();
    for row in restricted_readings {
        restricted_by_seq
            .entry(row.seq)
            .or_default()
            .push((row.reading.clone(), row.text.clone()));
    }

    let total = kanji_texts.len();
    let mut aligned = 0usize;
    let mut unaligned = 0usize;
    let mut out: Vec<KaniFuriganaRow> = Vec::new();
    for (done, row) in kanji_texts.iter().enumerate() {
        if conjugated_seqs.contains(&row.seq) {
            continue;
        }
        let kana_pairs: Vec<(&str, bool)> = kana_by_seq
            .get(&row.seq)
            .map(|kana_rows| {
                kana_rows
                    .iter()
                    .map(|kana| (kana.text.as_str(), kana.nokanji))
                    .collect()
            })
            .unwrap_or_default();
        let restricted: &[(String, String)] = restricted_by_seq
            .get(&row.seq)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let kana_list = kani_applicable_kana(&row.text, &kana_pairs, restricted);
        if kana_list.is_empty() {
            continue;
        }
        let stored = kani_furigana_record(&source, &row.text, &kana_list)?;
        if stored.is_empty() {
            unaligned += 1;
        } else {
            out.push(KaniFuriganaRow {
                kanji_text_id: row.id,
                record: stored,
            });
            aligned += 1;
        }
        if (done + 1).is_multiple_of(500_000) {
            let elapsed = started.elapsed().as_secs_f64();
            println!(
                "  …furigana: {}/{} rows scanned, {} aligned, {elapsed:.1}s elapsed",
                group_digits(done + 1),
                group_digits(total),
                group_digits(aligned),
            );
        }
    }
    println!(
        "furigana: {} base kanji forms aligned, {} with no alignment, in {:.1}s",
        group_digits(aligned),
        group_digits(unaligned),
        started.elapsed().as_secs_f64(),
    );
    out.sort_by_key(|row| row.kanji_text_id);
    Ok(out)
}

fn fst_kanji_text_row(row: KaniKanjiTextRow, ctid: u32, kani_furigana: String) -> KaniFstKanjiTextRow {
    KaniFstKanjiTextRow {
        id: row.id,
        seq: row.seq,
        text: row.text,
        ord: narrow_u8(row.ord, "kanji_text", "ord"),
        common: row.common.map(|value| narrow_u8(value, "kanji_text", "common")),
        common_tags: row.common_tags,
        conjugate_p: row.conjugate_p,
        nokanji: row.nokanji,
        best_kana: row.best_kana,
        ctid,
        kani_furigana,
    }
}

fn fst_kana_text_row(row: KaniKanaTextRow, ctid: u32) -> KaniFstKanaTextRow {
    KaniFstKanaTextRow {
        id: row.id,
        seq: row.seq,
        text: row.text,
        ord: narrow_u8(row.ord, "kana_text", "ord"),
        common: row.common.map(|value| narrow_u8(value, "kana_text", "common")),
        common_tags: row.common_tags,
        conjugate_p: row.conjugate_p,
        nokanji: row.nokanji,
        best_kanji: row.best_kanji,
        ctid,
    }
}

/// Build the surface-prefix FST: one `fst::Set` over every distinct
/// surface text in both fetched tables, real and synthetic. Verifies
/// every fetched row text is a member.
fn build_surface_prefix_fst(kanji_rows: &[KaniKanjiTextRow], kana_rows: &[KaniKanaTextRow]) -> Vec<u8> {
    let started = Instant::now();
    let distinct: BTreeSet<&str> = kanji_rows
        .iter()
        .map(|row| row.text.as_str())
        .chain(kana_rows.iter().map(|row| row.text.as_str()))
        .collect();
    let bytes = kani_build_surface_prefix_fst(distinct.iter().copied());
    let set = fst::Set::new(bytes.as_slice()).expect("just-built surface-prefix fst reopens");
    assert_eq!(set.len(), distinct.len(), "surface-prefix fst key count");
    for row in kanji_rows {
        assert!(set.contains(row.text.as_bytes()), "surface-prefix fst misses kanji text {:?}", row.text);
    }
    for row in kana_rows {
        assert!(set.contains(row.text.as_bytes()), "surface-prefix fst misses kana text {:?}", row.text);
    }
    println!(
        "surface-prefix fst: {} distinct surface texts ({} bytes) in {:.1}s",
        group_digits(set.len() as usize),
        group_digits(bytes.len()),
        started.elapsed().as_secs_f64(),
    );
    bytes
}

/// Split the fetched `kanji_text` table: real rows narrowed and
/// tagged with their physical position, synthetic rows (seq in
/// `synthetic_seqs`) built into a [`KaniFstSurfaceTable`] with ids
/// renumbered from real max + 1. Row index in the fetched vector =
/// ctid.
fn split_kanji_surface(
    rows: Vec<KaniKanjiTextRow>,
    synthetic_seqs: &HashSet<i32>,
    kani_furigana: &[KaniFuriganaRow],
) -> (Vec<KaniFstKanjiTextRow>, KaniFstSurfaceTable) {
    let furigana_by_id: HashMap<i32, &str> = kani_furigana
        .iter()
        .map(|row| (row.kanji_text_id, row.record.as_str()))
        .collect();
    let started = Instant::now();
    let mut real_max_id: i32 = 0;
    let inputs: Vec<KaniFstSurfaceRowInput<'_>> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| synthetic_seqs.contains(&row.seq))
        .map(|(ctid, row)| KaniFstSurfaceRowInput {
            seq: row.seq,
            text: &row.text,
            ord: row.ord,
            conjugate_p: row.conjugate_p,
            common: row.common,
            common_tags: &row.common_tags,
            nokanji: row.nokanji,
            best_paired: row.best_kana.as_deref(),
            ctid: ctid as u32,
        })
        .collect();
    for row in &rows {
        if !synthetic_seqs.contains(&row.seq) {
            real_max_id = real_max_id.max(row.id);
        }
    }
    let surface = KaniFstSurfaceTable::build(&inputs, real_max_id + 1, "kanji_text");
    let synthetic_count = inputs.len();
    drop(inputs);
    let real: Vec<KaniFstKanjiTextRow> = rows
        .into_iter()
        .enumerate()
        .filter(|(_, row)| !synthetic_seqs.contains(&row.seq))
        .map(|(ctid, row)| {
            let record = furigana_by_id.get(&row.id).map(|record| record.to_string()).unwrap_or_default();
            fst_kanji_text_row(row, ctid as u32, record)
        })
        .collect();
    println!(
        "kanji_text surface split: {} real / {} synthetic rows ({} distinct texts, {} overrides, \
         fst {} bytes) in {:.1}s",
        group_digits(real.len()),
        group_digits(synthetic_count),
        group_digits(surface.texts.text_count as usize),
        group_digits(surface.overrides.len()),
        group_digits(surface.fst_bytes.len()),
        started.elapsed().as_secs_f64(),
    );
    (real, surface)
}

/// Kana twin of [`split_kanji_surface`] (`best_paired` = `best_kanji`).
fn split_kana_surface(
    rows: Vec<KaniKanaTextRow>,
    synthetic_seqs: &HashSet<i32>,
) -> (Vec<KaniFstKanaTextRow>, KaniFstSurfaceTable) {
    let started = Instant::now();
    let mut real_max_id: i32 = 0;
    let inputs: Vec<KaniFstSurfaceRowInput<'_>> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| synthetic_seqs.contains(&row.seq))
        .map(|(ctid, row)| KaniFstSurfaceRowInput {
            seq: row.seq,
            text: &row.text,
            ord: row.ord,
            conjugate_p: row.conjugate_p,
            common: row.common,
            common_tags: &row.common_tags,
            nokanji: row.nokanji,
            best_paired: row.best_kanji.as_deref(),
            ctid: ctid as u32,
        })
        .collect();
    for row in &rows {
        if !synthetic_seqs.contains(&row.seq) {
            real_max_id = real_max_id.max(row.id);
        }
    }
    let surface = KaniFstSurfaceTable::build(&inputs, real_max_id + 1, "kana_text");
    let synthetic_count = inputs.len();
    drop(inputs);
    let real: Vec<KaniFstKanaTextRow> = rows
        .into_iter()
        .enumerate()
        .filter(|(_, row)| !synthetic_seqs.contains(&row.seq))
        .map(|(ctid, row)| fst_kana_text_row(row, ctid as u32))
        .collect();
    println!(
        "kana_text surface split: {} real / {} synthetic rows ({} distinct texts, {} overrides, \
         fst {} bytes) in {:.1}s",
        group_digits(real.len()),
        group_digits(synthetic_count),
        group_digits(surface.texts.text_count as usize),
        group_digits(surface.overrides.len()),
        group_digits(surface.fst_bytes.len()),
        started.elapsed().as_secs_f64(),
    );
    (real, surface)
}

/// Reshape `conjugation` / `conj_prop` / `conj_source_reading` into
/// the FST flat form:
///   - one [`KaniFstFlatConjRow`] per conjugation, ctid order,
///     props bit-packed inline (multi-prop rows escape to the
///     extra-props table),
///   - source readings not stored: per row,
///     [`regenerate_row_sources_from_readings`] is checked against the
///     stored pairs as a set; errata rows it cannot reproduce keep
///     their pairs verbatim in the overrides table.
fn build_fst_flat_conjugations(
    conjugations: &[Conjugation],
    conj_props: &[ConjProp],
    conj_source_readings: &[ConjSourceReading],
    kanji_texts: &[KaniKanjiTextRow],
    kana_texts: &[KaniKanaTextRow],
) -> (
    Vec<KaniFstFlatConjRow>,
    KaniFstExtraPropsTable,
    KaniFstCsrOverridesTable,
) {
    let started = Instant::now();

    // Per-base-entry conjugatable readings (kanji rows first, then
    // kana, each in table order) and the full reading-text set (the
    // get-all-readings membership set the regeneration filter uses).
    let mut readings_by_seq: HashMap<i32, Vec<KaniConjBaseReading>> = HashMap::new();
    let mut all_texts_by_seq: HashMap<i32, HashSet<String>> = HashMap::new();
    for row in kanji_texts {
        all_texts_by_seq.entry(row.seq).or_default().insert(row.text.clone());
        if row.conjugate_p {
            readings_by_seq
                .entry(row.seq)
                .or_default()
                .push((row.text.clone(), row.ord, 1));
        }
    }
    for row in kana_texts {
        all_texts_by_seq.entry(row.seq).or_default().insert(row.text.clone());
        if row.conjugate_p {
            readings_by_seq
                .entry(row.seq)
                .or_default()
                .push((row.text.clone(), row.ord, 0));
        }
    }
    let empty_readings: Vec<KaniConjBaseReading> = Vec::new();
    let empty_texts: HashSet<String> = HashSet::new();

    // props per conj_id in conj_prop-id order (production scan order —
    // the order the packed props must replay).
    let mut props_by_id: HashMap<i32, Vec<&ConjProp>> = HashMap::new();
    for prop in conj_props {
        props_by_id.entry(prop.conj_id).or_default().push(prop);
    }
    for props in props_by_id.values_mut() {
        props.sort_by_key(|prop| prop.id);
    }

    // stored sources per conj_id in conj_source_reading-id order.
    let mut sources_by_id: HashMap<i32, Vec<&ConjSourceReading>> = HashMap::new();
    for source in conj_source_readings {
        sources_by_id.entry(source.conj_id).or_default().push(source);
    }
    for sources in sources_by_id.values_mut() {
        sources.sort_by_key(|source| source.id);
    }

    let mut flat: Vec<KaniFstFlatConjRow> = Vec::with_capacity(conjugations.len());
    // BTreeMaps give the ascending conj_id layout the archived tables'
    // binary searches require.
    let mut extra_props: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    let mut overrides: BTreeMap<i32, Vec<(String, String)>> = BTreeMap::new();
    for conj in conjugations {
        let props: Vec<ConjProp> = props_by_id
            .get(&conj.id)
            .map(|props| props.iter().map(|prop| (*prop).clone()).collect())
            .unwrap_or_default();
        assert!(
            !props.is_empty(),
            "conjugation {} has no conj_prop rows — the packed format cannot represent it",
            conj.id,
        );
        let packed: Vec<u32> = props
            .iter()
            .map(|prop| kani_pack_conj_prop(prop.conj_type, &prop.pos, prop.neg, prop.fml))
            .collect();
        let packed_prop = if packed.len() == 1 {
            packed[0]
        } else {
            extra_props.insert(conj.id, packed);
            KANI_CONJ_PROP_ESCAPE
        };
        assert_ne!(conj.seq_via, Some(0), "conjugation {} has seq_via 0 — the NULL sentinel", conj.id);
        flat.push(KaniFstFlatConjRow {
            conj_id: conj.id,
            seq: conj.seq,
            root_seq: conj.seq_from,
            via_seq: conj.seq_via.unwrap_or(0),
            packed_prop,
        });

        // Override decision: a secondary row conjugates its via target,
        // a primary row its real root.
        let conj_base = conj.seq_via.unwrap_or(conj.seq_from);
        let readings = readings_by_seq.get(&conj_base).map_or(empty_readings.as_slice(), Vec::as_slice);
        let all_texts = all_texts_by_seq.get(&conj_base).unwrap_or(&empty_texts);
        let regenerated = regenerate_row_sources_from_readings(readings, all_texts, &props);
        let stored: Vec<(String, String)> = sources_by_id
            .get(&conj.id)
            .map(|sources| {
                sources
                    .iter()
                    .map(|source| (source.text.clone(), source.source_text.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let regenerated_set: HashSet<&(String, String)> = regenerated.iter().collect();
        let stored_set: HashSet<&(String, String)> = stored.iter().collect();
        if regenerated_set != stored_set {
            overrides.insert(conj.id, stored);
        }
    }

    let mut extra_props_table = KaniFstExtraPropsTable::default();
    extra_props_table.offsets.push(0);
    for (conj_id, packed) in extra_props {
        extra_props_table.conj_ids.push(conj_id);
        extra_props_table.packed.extend_from_slice(&packed);
        extra_props_table.offsets.push(extra_props_table.packed.len() as u32);
    }

    let mut overrides_table = KaniFstCsrOverridesTable::default();
    overrides_table.offsets.push(0);
    for (conj_id, pairs) in overrides {
        overrides_table.conj_ids.push(conj_id);
        for (text, source_text) in pairs {
            overrides_table.pairs.push(KaniFstCsrOverridePairRow { text, source_text });
        }
        overrides_table.offsets.push(overrides_table.pairs.len() as u32);
    }

    println!(
        "flat conjugation reshape: {} rows ({} multi-prop escapes), {} source-reading override \
         conjugations ({} pairs) in {:.1}s",
        group_digits(flat.len()),
        group_digits(extra_props_table.conj_ids.len()),
        group_digits(overrides_table.conj_ids.len()),
        group_digits(overrides_table.pairs.len()),
        started.elapsed().as_secs_f64(),
    );
    (flat, extra_props_table, overrides_table)
}

fn fst_sense_row(row: Sense) -> KaniFstSenseRow {
    KaniFstSenseRow {
        id: row.id,
        seq: row.seq,
        ord: narrow_u8(row.ord, "sense", "ord"),
    }
}

fn fst_gloss_row(row: Gloss) -> KaniFstGlossRow {
    KaniFstGlossRow {
        sense_id: row.sense_id,
        text: row.text,
        ord: narrow_u8(row.ord, "gloss", "ord"),
    }
}

fn fst_sense_prop_row(row: SenseProp) -> KaniFstSensePropRow {
    KaniFstSensePropRow {
        tag: row.tag,
        sense_id: row.sense_id,
        text: row.text,
        ord: narrow_u8(row.ord, "sense_prop", "ord"),
        seq: row.seq,
    }
}

fn fst_restricted_reading_row(row: RestrictedReadings) -> KaniFstRestrictedReadingRow {
    KaniFstRestrictedReadingRow {
        seq: row.seq,
        reading: row.reading,
        text: row.text,
    }
}

fn fst_kanji_row(row: Kanji) -> KaniFstKanjiRow {
    KaniFstKanjiRow {
        id: row.id,
        text: row.text,
        radical_c: narrow_u8(row.radical_c, "kanji", "radical_c"),
        radical_n: narrow_u8(row.radical_n, "kanji", "radical_n"),
        grade: row.grade.map(|value| narrow_u8(value, "kanji", "grade")),
        strokes: narrow_u8(row.strokes, "kanji", "strokes"),
        freq: row.freq,
        stat_common: row.stat_common,
        stat_irregular: row.stat_irregular,
    }
}

fn fst_reading_row(row: Reading) -> KaniFstReadingRow {
    KaniFstReadingRow {
        id: row.id,
        kanji_id: row.kanji_id,
        reading_type: row.reading_type,
        text: row.text,
        suffixp: row.suffixp,
        prefixp: row.prefixp,
        stat_common: row.stat_common,
    }
}

fn fst_okurigana_row(row: Okurigana) -> KaniFstOkuriganaRow {
    KaniFstOkuriganaRow {
        reading_id: row.reading_id,
        text: row.text,
    }
}

fn fst_meaning_row(row: Meaning) -> KaniFstMeaningRow {
    KaniFstMeaningRow {
        id: row.id,
        kanji_id: row.kanji_id,
        text: row.text,
    }
}

/// Database name component of a Postgres URL — the last path segment,
/// query string stripped. Credentials and host stay out of the archive.
fn db_name_of(url: &str) -> String {
    url.rsplit('/')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("")
        .to_string()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let total_started = Instant::now();

    let db_url = match args.db_url {
        Some(url) => url,
        None => get_ichiran_connection_env()?
            .ok_or("database URL is not set — pass --db-url or define DATABASE_URL")?,
    };
    if db_url.starts_with("memory://") {
        return Err(
            "the dumper reads from Postgres; pass --db-url postgres://... or set \
             DATABASE_URL=postgres://... (memory:// is the read-only runtime backend)"
                .into(),
        );
    }
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect(&db_url)
        .await?;

    // Catalog-only footprint pre-pass, so the operator sees the
    // magnitude before the dump holds everything in memory.
    let table_names: Vec<String> = TABLE_NAMES.iter().map(|name| name.to_string()).collect();
    let on_disk_sizes: Vec<(String, String)> = sqlx::query_as(
        "SELECT relname::text, pg_size_pretty(pg_total_relation_size(oid)) \
         FROM pg_class WHERE relname = ANY($1) AND relkind = 'r' \
         ORDER BY pg_total_relation_size(oid) DESC",
    )
    .bind(&table_names)
    .fetch_all(&pool)
    .await?;
    println!("source: {} ({} tables, on-disk incl. indexes):", db_name_of(&db_url), on_disk_sizes.len());
    for (table_name, size_pretty) in &on_disk_sizes {
        println!("  {table_name}: {size_pretty}");
    }
    if let Some(cap) = args.limit {
        println!("row cap ACTIVE: {cap} rows/table — smoke-test archive, not a faithful snapshot");
    }

    let entries: Vec<Entry> = fetch_table(&pool, 1, "entry", args.limit).await?;
    let kanji_texts: Vec<KaniKanjiTextRow> = fetch_table(&pool, 2, "kanji_text", args.limit).await?;
    let kana_texts: Vec<KaniKanaTextRow> = fetch_table(&pool, 3, "kana_text", args.limit).await?;
    let conjugations: Vec<Conjugation> = fetch_table(&pool, 4, "conjugation", args.limit).await?;
    let conj_props: Vec<ConjProp> = fetch_table(&pool, 5, "conj_prop", args.limit).await?;
    let conj_source_readings: Vec<ConjSourceReading> =
        fetch_table(&pool, 6, "conj_source_reading", args.limit).await?;
    let senses: Vec<Sense> = fetch_table(&pool, 7, "sense", args.limit).await?;
    let glosses: Vec<Gloss> = fetch_table(&pool, 8, "gloss", args.limit).await?;
    let mut sense_props: Vec<SenseProp> = fetch_table(&pool, 9, "sense_prop", args.limit).await?;
    let restricted_readings: Vec<RestrictedReadings> =
        fetch_table(&pool, 10, "restricted_readings", args.limit).await?;
    let kanji: Vec<Kanji> = fetch_table(&pool, 11, "kanji", args.limit).await?;
    let readings: Vec<Reading> = fetch_table(&pool, 12, "reading", args.limit).await?;
    let okurigana: Vec<Okurigana> = fetch_table(&pool, 13, "okurigana", args.limit).await?;
    let meanings: Vec<Meaning> = fetch_table(&pool, 14, "meaning", args.limit).await?;
    if args.limit.is_none() {
        pin_ambiguous_sense_prop_order(&pool, &senses, &mut sense_props).await?;
    } else {
        println!("row cap active — skipping sense_prop order pinning");
    }
    pool.close().await;

    let source_db_name = db_name_of(&db_url);
    let dumped_at_unix_seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();

    // Furigana of every base kanji form, stored on the row for the v2
    // serializer. Conjugated rows (seqs that are conjugation targets and
    // carry no senses, synthetic in either format) stay empty: tokens
    // derive theirs from the base form at request time.
    let seqs_with_senses: HashSet<i32> = senses.iter().map(|sense| sense.seq).collect();
    let conjugated_seqs: HashSet<i32> = conjugations
        .iter()
        .map(|conj| conj.seq)
        .filter(|seq| !seqs_with_senses.contains(seq))
        .collect();
    let kani_furigana: Vec<KaniFuriganaRow> = compute_kanji_form_furigana(
        &kanji_texts,
        &kana_texts,
        &restricted_readings,
        &kanji,
        &readings,
        &okurigana,
        &conjugated_seqs,
    )?;

    if args.format == DumpFormat::Fst {
        let (flat_conjugations, flat_conj_extra_props, csr_overrides) =
            build_fst_flat_conjugations(
                &conjugations,
                &conj_props,
                &conj_source_readings,
                &kanji_texts,
                &kana_texts,
            );
        // A surface row is synthetic — dropped from the row vectors,
        // served from the surface tables — iff its seq is a
        // conjugation target AND has no sense rows. A handful of
        // JMdict entries are BOTH real (with senses, hit by the
        // sense/root-gated lookups) and conjugation targets (e.g. あり
        // 2150170); those stay materialized.
        let synthetic_seqs: HashSet<i32> = conjugated_seqs;
        println!(
            "synthetic classification: {} conjugation-target seqs without senses",
            group_digits(synthetic_seqs.len()),
        );
        let kanji_fetched = kanji_texts.len();
        let kana_fetched = kana_texts.len();
        let surface_prefix_fst_bytes = build_surface_prefix_fst(&kanji_texts, &kana_texts);
        let (real_kanji_texts, kanji_surface) =
            split_kanji_surface(kanji_texts, &synthetic_seqs, &kani_furigana);
        let (real_kana_texts, kana_surface) = split_kana_surface(kana_texts, &synthetic_seqs);
        assert_eq!(
            real_kanji_texts.len() + kanji_surface.derivs.len(),
            kanji_fetched,
            "kanji_text: real + synthetic row counts diverge from the fetched table",
        );
        assert_eq!(
            real_kana_texts.len() + kana_surface.derivs.len(),
            kana_fetched,
            "kana_text: real + synthetic row counts diverge from the fetched table",
        );
        let convert_started = Instant::now();
        let mut snapshot = KaniFstSnapshot {
            meta: KaniFstSnapshotMeta {
                format_version: KANI_FST_FORMAT_VERSION,
                source_db_name,
                dumped_at_unix_seconds,
            },
            entries: entries.into_iter().map(fst_entry_row).collect(),
            kanji_texts: real_kanji_texts,
            kana_texts: real_kana_texts,
            kana_surface,
            kanji_surface,
            surface_prefix_fst_bytes,
            flat_conjugations,
            flat_conj_extra_props,
            csr_overrides,
            senses: senses.into_iter().map(fst_sense_row).collect(),
            glosses: glosses.into_iter().map(fst_gloss_row).collect(),
            sense_props: sense_props.into_iter().map(fst_sense_prop_row).collect(),
            restricted_readings: restricted_readings
                .into_iter()
                .map(fst_restricted_reading_row)
                .collect(),
            kanji: kanji.into_iter().map(fst_kanji_row).collect(),
            readings: readings.into_iter().map(fst_reading_row).collect(),
            okurigana: okurigana.into_iter().map(fst_okurigana_row).collect(),
            meanings: meanings.into_iter().map(fst_meaning_row).collect(),
            indexes: KaniFstIndexes::default(),
        };
        println!(
            "converted rows to FST structs in {:.1}s",
            convert_started.elapsed().as_secs_f64(),
        );

        let index_started = Instant::now();
        snapshot.build_indexes();
        println!(
            "built lookup indexes in {:.1}s",
            index_started.elapsed().as_secs_f64(),
        );

        let serialize_started = Instant::now();
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&snapshot)?;
        println!(
            "serialized: {} bytes in {:.1}s",
            group_digits(bytes.len()),
            serialize_started.elapsed().as_secs_f64(),
        );

        // Structural validation of the buffer we are about to write,
        // plus a per-table row-count cross-check.
        let validate_started = Instant::now();
        let archived = rkyv::access::<ArchivedKaniFstSnapshot, rkyv::rancor::Error>(&bytes)?;
        assert_eq!(
            snapshot.flat_conjugations.len(),
            conjugations.len(),
            "flat_conjugation row count diverges from the fetched conjugation table",
        );
        let count_checks: [(&str, usize, usize); 19] = [
            ("entry", snapshot.entries.len(), archived.entries.len()),
            ("kanji_text", snapshot.kanji_texts.len(), archived.kanji_texts.len()),
            ("kana_text", snapshot.kana_texts.len(), archived.kana_texts.len()),
            (
                "kanji_surface_derivs",
                snapshot.kanji_surface.derivs.len(),
                archived.kanji_surface.derivs.len(),
            ),
            (
                "kana_surface_derivs",
                snapshot.kana_surface.derivs.len(),
                archived.kana_surface.derivs.len(),
            ),
            (
                "kanji_surface_overrides",
                snapshot.kanji_surface.overrides.len(),
                archived.kanji_surface.overrides.len(),
            ),
            (
                "kana_surface_overrides",
                snapshot.kana_surface.overrides.len(),
                archived.kana_surface.overrides.len(),
            ),
            (
                "flat_conjugation",
                snapshot.flat_conjugations.len(),
                archived.flat_conjugations.len(),
            ),
            (
                "flat_conj_extra_props",
                snapshot.flat_conj_extra_props.packed.len(),
                archived.flat_conj_extra_props.packed.len(),
            ),
            (
                "csr_override_pairs",
                snapshot.csr_overrides.pairs.len(),
                archived.csr_overrides.pairs.len(),
            ),
            ("sense", snapshot.senses.len(), archived.senses.len()),
            ("gloss", snapshot.glosses.len(), archived.glosses.len()),
            ("sense_prop", snapshot.sense_props.len(), archived.sense_props.len()),
            (
                "restricted_readings",
                snapshot.restricted_readings.len(),
                archived.restricted_readings.len(),
            ),
            ("kanji", snapshot.kanji.len(), archived.kanji.len()),
            ("reading", snapshot.readings.len(), archived.readings.len()),
            ("okurigana", snapshot.okurigana.len(), archived.okurigana.len()),
            ("meaning", snapshot.meanings.len(), archived.meanings.len()),
            (
                "surface_prefix_fst_bytes",
                snapshot.surface_prefix_fst_bytes.len(),
                archived.surface_prefix_fst_bytes.len(),
            ),
        ];
        let mut total_rows = 0usize;
        for (table_name, source_count, archived_count) in count_checks {
            assert_eq!(
                source_count, archived_count,
                "{table_name}: archived row count diverges from fetched rows",
            );
            total_rows += source_count;
        }
        println!(
            "validated: {} rows across {} tables in {:.1}s",
            group_digits(total_rows),
            count_checks.len(),
            validate_started.elapsed().as_secs_f64(),
        );

        {
            use std::io::Write;
            let mut out_file = std::fs::File::create(&args.out)?;
            out_file.write_all(&kani_fst_header())?;
            out_file.write_all(bytes.as_slice())?;
        }
        println!(
            "wrote {} ({} bytes incl. header, FST format v{}, source {}) — total {:.1}s",
            args.out.display(),
            group_digits(kani_fst_header().len() + bytes.len()),
            snapshot.meta.format_version,
            snapshot.meta.source_db_name,
            total_started.elapsed().as_secs_f64(),
        );
        return Ok(());
    }

    let tables = KaniDumpedTables {
        entries,
        kanji_texts,
        kana_texts,
        conjugations,
        conj_props,
        conj_source_readings,
        senses,
        glosses,
        sense_props,
        restricted_readings,
        kanji,
        readings,
        okurigana,
        meanings,
    };
    let indexes = build_indexes(&tables);

    let snapshot = KaniSnapshot {
        meta: KaniSnapshotMeta {
            format_version: KANI_SNAPSHOT_FORMAT_VERSION,
            source_db_name,
            dumped_at_unix_seconds,
        },
        entries: tables.entries,
        kanji_texts: tables.kanji_texts,
        kana_texts: tables.kana_texts,
        conjugations: tables.conjugations,
        conj_props: tables.conj_props,
        conj_source_readings: tables.conj_source_readings,
        senses: tables.senses,
        glosses: tables.glosses,
        sense_props: tables.sense_props,
        restricted_readings: tables.restricted_readings,
        kanji: tables.kanji,
        readings: tables.readings,
        okurigana: tables.okurigana,
        meanings: tables.meanings,
        kani_furigana,
        indexes,
    };

    let serialize_started = Instant::now();
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&snapshot)?;
    println!(
        "serialized: {} bytes in {:.1}s",
        group_digits(bytes.len()),
        serialize_started.elapsed().as_secs_f64(),
    );

    // Structural validation of the buffer we are about to write, plus
    // a per-table row-count cross-check against the fetched vectors.
    let validate_started = Instant::now();
    let archived = rkyv::access::<ArchivedKaniSnapshot, rkyv::rancor::Error>(&bytes)?;
    let count_checks: [(&str, usize, usize); 14] = [
        ("entry", snapshot.entries.len(), archived.entries.len()),
        ("kanji_text", snapshot.kanji_texts.len(), archived.kanji_texts.len()),
        ("kana_text", snapshot.kana_texts.len(), archived.kana_texts.len()),
        ("conjugation", snapshot.conjugations.len(), archived.conjugations.len()),
        ("conj_prop", snapshot.conj_props.len(), archived.conj_props.len()),
        (
            "conj_source_reading",
            snapshot.conj_source_readings.len(),
            archived.conj_source_readings.len(),
        ),
        ("sense", snapshot.senses.len(), archived.senses.len()),
        ("gloss", snapshot.glosses.len(), archived.glosses.len()),
        ("sense_prop", snapshot.sense_props.len(), archived.sense_props.len()),
        (
            "restricted_readings",
            snapshot.restricted_readings.len(),
            archived.restricted_readings.len(),
        ),
        ("kanji", snapshot.kanji.len(), archived.kanji.len()),
        ("reading", snapshot.readings.len(), archived.readings.len()),
        ("okurigana", snapshot.okurigana.len(), archived.okurigana.len()),
        ("meaning", snapshot.meanings.len(), archived.meanings.len()),
    ];
    let mut total_rows = 0usize;
    for (table_name, source_count, archived_count) in count_checks {
        assert_eq!(
            source_count, archived_count,
            "{table_name}: archived row count diverges from fetched rows",
        );
        total_rows += source_count;
    }
    println!(
        "validated: {} rows across {} tables in {:.1}s",
        group_digits(total_rows),
        TABLE_NAMES.len(),
        validate_started.elapsed().as_secs_f64(),
    );

    std::fs::write(&args.out, bytes.as_slice())?;
    println!(
        "wrote {} ({} bytes, format v{}, source {}) — total {:.1}s",
        args.out.display(),
        group_digits(bytes.len()),
        snapshot.meta.format_version,
        snapshot.meta.source_db_name,
        total_started.elapsed().as_secs_f64(),
    );
    Ok(())
}
