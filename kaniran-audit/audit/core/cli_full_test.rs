//! Fixture-replay runner for the e2e complete-result JSON — ichiran's
//! `ichiran-cli --full` output, captured via the synthetic entry point
//! `CL-USER::CLI-FULL` = `(jsown:to-json (romanize* text :limit 5))`.
//!
//! Run with:
//!   cargo run --release --bin cli_full_test -- \
//!     --path corpus/extracted_romanize_json_2026_05_25/cl-user/cli_full.parquet
//!
//! A sentence passes when kaniran's output equals ichiran's stored output,
//! or when the sentence is in the divergence ledger and kaniran's output
//! has the hash approved there. The ledger is `<parquet file stem>.ledger.tsv`
//! next to the parquet file (`--ledger <path>` to use another file);
//! ichiran's stored output is never regenerated.
//!
//!   --write-ledger <bug id>   rewrite the ledger from this run: one row per
//!                             sentence that differs from ichiran. Rows that
//!                             are new or whose output changed get the bug
//!                             id; unchanged rows keep theirs.
//!
//! Under the `match_ichiran` setting (`MATCH_ICHIRAN=true` or
//! `kaniran.toml`) kaniran's own differences are off: the ledger is not
//! read, every sentence must equal ichiran's stored output as stored, and
//! `--write-ledger` is refused.

#[path = "../common/mod.rs"]
mod common;

// mimalloc over macOS system malloc: measured 1.57x end-to-end on the
// allocation-bound segmentation pipeline (perf pass 2026-06-10).
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use kaniran_core::conn::kani_context::KaniranContext;
use kaniran_core::conn::kani_match_ichiran_env::get_kani_match_ichiran_env;
use kaniran_core::core::methods::hepburn_traditional;
use kaniran_core::core::methods::RomanizationMethod;
use kaniran_core::core::kani_romanize_method::KaniRomanizeMethod;
use kaniran_core::core::romanize::{romanize_star_, RomanizeStarSegment};
use kaniran_core::dict::word_info_str::word_info_gloss_json;

use common::{single_result, CapturedRow};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const EXPECTED_FQN: &str = "CL-USER::CLI-FULL";

/// Reproduce `(jsown:to-json (romanize* text :limit 5))`. `:method` is the
/// default (traditional-hepburn) the capture ran under; `wordprop-fn` is
/// `(constantly nil)` upstream, and jsown renders the resulting nil `prop`
/// as `[]`.
fn full_json(ctx: &KaniranContext, text: &str) -> Result<Value, kaniran_core::conn::KaniDbError> {
    let method = KaniRomanizeMethod::Method(RomanizationMethod::TraditionalHepburn(
        hepburn_traditional(),
    ));
    let segments = romanize_star_(ctx, text, method, Some(5), |_, _| ())?;

    let mut top = Vec::with_capacity(segments.len());
    for segment in &segments {
        match segment {
            RomanizeStarSegment::Misc(s) => top.push(Value::String(s.clone())),
            RomanizeStarSegment::Word(alternatives) => {
                let mut alts = Vec::with_capacity(alternatives.len());
                for (words, score) in alternatives {
                    let mut word_jsons = Vec::with_capacity(words.len());
                    for (romaji, word_info, _prop) in words {
                        let gloss = word_info_gloss_json(ctx, word_info, false)?;
                        word_jsons.push(json!([romaji, gloss, []]));
                    }
                    alts.push(json!([word_jsons, score]));
                }
                top.push(Value::Array(alts));
            }
        }
    }
    Ok(Value::Array(top))
}

fn brief(s: &str) -> String {
    match s.char_indices().nth(220) {
        Some((cut, _)) => format!("{}…", &s[..cut]),
        None => s.to_string(),
    }
}

/// First structural divergence between actual (rust) and expected (lisp),
/// as a JSON-path string. Object comparison is key-wise (order-independent).
fn first_diff(rust: &Value, lisp: &Value, path: &str) -> Option<String> {
    match (rust, lisp) {
        (Value::Array(xs), Value::Array(ys)) => {
            if xs.len() != ys.len() {
                return Some(format!("{path}: array len rust={} lisp={}", xs.len(), ys.len()));
            }
            xs.iter()
                .zip(ys)
                .enumerate()
                .find_map(|(i, (x, y))| first_diff(x, y, &format!("{path}[{i}]")))
        }
        (Value::Object(xs), Value::Object(ys)) => {
            for (k, xv) in xs {
                match ys.get(k) {
                    None => return Some(format!("{path}.{k}: present rust, absent lisp")),
                    Some(yv) => {
                        if let Some(d) = first_diff(xv, yv, &format!("{path}.{k}")) {
                            return Some(d);
                        }
                    }
                }
            }
            ys.keys()
                .find(|k| !xs.contains_key(*k))
                .map(|k| format!("{path}.{k}: absent rust, present lisp"))
        }
        _ if rust == lisp => None,
        _ => Some(format!(
            "{path}: rust={} lisp={}",
            brief(&rust.to_string()),
            brief(&lisp.to_string())
        )),
    }
}

/// Canonicalize order-unstable parts before comparison. Two axes come
/// back in the database's unordered SQL row order (no `ORDER BY`
/// upstream), so the order carries no meaning on either side:
///   - a word's alternative readings, joined into the `/`-separated
///     romaji string (e.g. `naka/chū` vs `chū/naka`);
///   - the `alternative` array inside a gloss object.
/// Both are compared as sets: sort the `/`-tokens, sort the
/// `alternative` array, and sort object keys so that array sort is
/// itself order-independent. Genuine divergences (a different reading
/// or seq) survive because only pure reorderings collapse to equal.
fn normalize(v: &Value) -> Value {
    match v {
        Value::Array(xs) => Value::Array(xs.iter().map(normalize).collect()),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for k in keys {
                let mut nv = normalize(&map[k]);
                if k == "alternative" {
                    if let Value::Array(a) = &mut nv {
                        a.sort_by_key(|x| x.to_string());
                    }
                }
                out.insert(k.clone(), nv);
            }
            Value::Object(out)
        }
        Value::String(s) if s.contains('/') => {
            let mut parts: Vec<&str> = s.split('/').collect();
            parts.sort_unstable();
            Value::String(parts.join("/"))
        }
        other => other.clone(),
    }
}

/// One `conj` element that kaniran no longer reports for one entry.
///
/// DroppedConj {
///     seq: 2029110,                 // the particle な
///     reading: "ない",              // base form the element names
///     pos: "adj-i",
///     conj_type: "Adjective Stem",
/// }
struct DroppedConj {
    seq: i64,
    reading: &'static str,
    pos: &'static str,
    conj_type: &'static str,
}

/// Label-only divergences from ichiran: kaniran ignores these conjugation
/// links (`KANI_IGNORED_CONJ_LINKS` in kaniran-core `dict/conj.rs`), so the
/// matching element is removed from ichiran's output before comparison.
/// Every other difference in the same sentence still fails.
const DROPPED_CONJS: &[DroppedConj] = &[
    DroppedConj { seq: 2029110, reading: "ない", pos: "adj-i", conj_type: "Adjective Stem" },
    DroppedConj { seq: 2029090, reading: "いい", pos: "adj-ix", conj_type: "Adjective Stem" },
];

fn is_dropped_conj(rule: &DroppedConj, conj: &Value) -> bool {
    conj.get("reading").and_then(Value::as_str) == Some(rule.reading)
        && conj.get("prop") == Some(&json!([{"pos": rule.pos, "type": rule.conj_type}]))
        && conj.get("via").is_none()
}

/// ichiran's stored output as the run compares it: without the
/// [`DROPPED_CONJS`] elements, or as stored under the `match_ichiran`
/// setting, where kaniran reports them too.
fn expected_for_run(mut expected: Value, match_ichiran: bool) -> Value {
    if !match_ichiran {
        drop_ignored_conjs(&mut expected);
    }
    expected
}

/// Remove every [`DROPPED_CONJS`] element from ichiran's output.
fn drop_ignored_conjs(expected: &mut Value) {
    match expected {
        Value::Array(items) => items.iter_mut().for_each(drop_ignored_conjs),
        Value::Object(map) => {
            let seq = map.get("seq").and_then(Value::as_i64);
            if let Some(rule) = DROPPED_CONJS.iter().find(|rule| Some(rule.seq) == seq) {
                if let Some(Value::Array(conjs)) = map.get_mut("conj") {
                    conjs.retain(|conj| !is_dropped_conj(rule, conj));
                }
            }
            map.values_mut().for_each(drop_ignored_conjs);
        }
        _ => {}
    }
}

/// The first 8 bytes of the SHA-256 of `text`.
fn hash64(text: &str) -> u64 {
    let digest = Sha256::digest(text.as_bytes());
    u64::from_be_bytes(digest[..8].try_into().expect("a SHA-256 digest has 32 bytes"))
}

/// One sentence whose kaniran output differs from ichiran's on purpose.
///
/// LedgerRow {
///     bugs: "B16,B02",              // review bug ids that changed the sentence
///     output: 0x9f8e7d6c5b4a3921,   // hash64 of the approved kaniran output
/// }
#[derive(Debug)]
struct LedgerRow {
    bugs: String,
    output: u64,
}

/// Ledger file plus what this run has seen.
///
/// - `rows`: by hash64 of the sentence
/// - `write_bug`: `--write-ledger` bug id; `None` when checking
/// - `match_ichiran`: the `match_ichiran` setting of this run
/// - `differing`: (sentence hash, output hash) of every sentence that
///   differs from ichiran in this run; filled when writing
/// - `met`: ledger sentences found in this run's corpus; filled when checking
struct Gate {
    path: PathBuf,
    rows: HashMap<u64, LedgerRow>,
    write_bug: Option<String>,
    match_ichiran: bool,
    differing: Mutex<Vec<(u64, u64)>>,
    met: Mutex<HashSet<u64>>,
}

static GATE: OnceLock<Gate> = OnceLock::new();

fn gate() -> &'static Gate {
    GATE.get().expect("gate is set up in main")
}

const LEDGER_HEADER: &str = "sentence\tbugs\toutput";

fn arg_value(name: &str) -> Option<String> {
    let argv: Vec<String> = std::env::args().collect();
    let position = argv.iter().position(|arg| arg == name)?;
    Some(argv.get(position + 1).unwrap_or_else(|| panic!("{name} needs a value")).clone())
}

/// The ledger of the fixture file `parquet`: `<stem>.ledger.tsv` in the same
/// folder.
fn default_ledger_path(parquet: &Path) -> PathBuf {
    let stem = parquet.file_stem().expect("--path names a file").to_string_lossy();
    parquet.with_file_name(format!("{stem}.ledger.tsv"))
}

/// `--ledger <path>`, else the ledger next to the parquet file.
fn ledger_path() -> PathBuf {
    if let Some(path) = arg_value("--ledger") {
        return PathBuf::from(path);
    }
    default_ledger_path(&common::parse_path_arg())
}

/// One 16-digit hex hash of a ledger row.
fn parse_hash(field: &str) -> Result<u64, String> {
    if field.len() != 16 || !field.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("{field:?} is not a 16-digit hex hash"));
    }
    u64::from_str_radix(field, 16).map_err(|err| format!("{field:?}: {err}"))
}

/// The rows of a ledger file, by sentence hash. The header line and empty
/// lines are skipped.
fn parse_ledger(content: &str) -> Result<HashMap<u64, LedgerRow>, String> {
    let mut rows = HashMap::new();
    for line in content.lines().filter(|line| !line.is_empty() && *line != LEDGER_HEADER) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [sentence, bugs, output] = fields[..] else {
            return Err(format!("expected 3 tab-separated fields in {line:?}"));
        };
        rows.insert(
            parse_hash(sentence)?,
            LedgerRow { bugs: bugs.to_string(), output: parse_hash(output)? },
        );
    }
    Ok(rows)
}

/// The ledger rows this run checks against. Under the `match_ichiran`
/// setting none: the file is not read (`read` is not called), and writing
/// a ledger is an error, because the ledger lists kaniran's differences
/// from ichiran and the setting turns them off.
fn ledger_rows_for_run(
    match_ichiran: bool,
    write_bug: Option<&str>,
    read: impl FnOnce() -> HashMap<u64, LedgerRow>,
) -> Result<HashMap<u64, LedgerRow>, String> {
    match (match_ichiran, write_bug) {
        (true, Some(bug)) => Err(format!(
            "--write-ledger {bug} under match_ichiran: the ledger lists kaniran's own \
             differences, which this setting turns off"
        )),
        (true, None) => Ok(HashMap::new()),
        (false, _) => Ok(read()),
    }
}

fn read_ledger(path: &PathBuf) -> HashMap<u64, LedgerRow> {
    let Ok(content) = std::fs::read_to_string(path) else {
        eprintln!("ledger: no file at {path:?}; every sentence must match ichiran");
        return HashMap::new();
    };
    parse_ledger(&content).unwrap_or_else(|err| panic!("ledger {path:?}: {err}"))
}

/// What a `--write-ledger` run did to one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowChange {
    /// The sentence was not in the ledger.
    Added,
    /// The sentence was in the ledger with another output.
    Changed,
    /// Same sentence, same output.
    Kept,
}

/// The bug ids of a row after a `--write-ledger <bug>` run. A new row gets
/// `bug`; a row whose output changed gets `bug` added once; an unchanged
/// row keeps its ids.
fn bugs_after_run(previous: Option<&LedgerRow>, output: u64, bug: &str) -> (String, RowChange) {
    match previous {
        Some(row) if row.output == output => (row.bugs.clone(), RowChange::Kept),
        Some(row) if row.bugs.split(',').any(|existing| existing == bug) => {
            (row.bugs.clone(), RowChange::Changed)
        }
        Some(row) => (format!("{},{bug}", row.bugs), RowChange::Changed),
        None => (bug.to_string(), RowChange::Added),
    }
}

/// Row counts of a `--write-ledger` run.
///
/// LedgerCounts { rows: 22648, added: 5802, changed: 574, kept: 16272, removed: 3 }
#[derive(Debug, Default, PartialEq, Eq)]
struct LedgerCounts {
    rows: usize,
    added: usize,
    changed: usize,
    kept: usize,
    /// Rows of the old ledger whose sentence no longer differs from ichiran.
    removed: usize,
}

/// The ledger file text after a `--write-ledger <bug>` run: one row per
/// sentence in `differing` (sentence hash to output hash), sorted by
/// sentence hash. `rows` is the ledger as it was read.
fn ledger_after_run(
    rows: &HashMap<u64, LedgerRow>,
    differing: &HashMap<u64, u64>,
    bug: &str,
) -> (String, LedgerCounts) {
    let mut counts = LedgerCounts { rows: differing.len(), ..LedgerCounts::default() };
    let mut lines: Vec<String> = Vec::with_capacity(differing.len());
    for (sentence, output) in differing {
        let (bugs, change) = bugs_after_run(rows.get(sentence), *output, bug);
        match change {
            RowChange::Added => counts.added += 1,
            RowChange::Changed => counts.changed += 1,
            RowChange::Kept => counts.kept += 1,
        }
        lines.push(format!("{sentence:016x}\t{bugs}\t{output:016x}"));
    }
    lines.sort_unstable();
    counts.removed = rows.keys().filter(|sentence| !differing.contains_key(*sentence)).count();
    let mut content = String::from(LEDGER_HEADER);
    content.push('\n');
    for line in &lines {
        content.push_str(line);
        content.push('\n');
    }
    (content, counts)
}

/// Rewrite the ledger from the sentences that differed in this run.
fn write_ledger(gate: &Gate, bug: &str) {
    let differing: HashMap<u64, u64> = gate.differing.lock().expect("lock").iter().copied().collect();
    let (content, counts) = ledger_after_run(&gate.rows, &differing, bug);
    if let Some(parent) = gate.path.parent() {
        std::fs::create_dir_all(parent).unwrap_or_else(|err| panic!("create {parent:?}: {err}"));
    }
    std::fs::write(&gate.path, content).unwrap_or_else(|err| panic!("write {:?}: {err}", gate.path));
    eprintln!(
        "ledger written to {:?}: {} rows ({} new, {} changed, {} unchanged, {} removed)",
        gate.path, counts.rows, counts.added, counts.changed, counts.kept, counts.removed
    );
}

/// What the gate says about one sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GateVerdict {
    Pass,
    /// Not in the ledger, and the output differs from ichiran's.
    Differs,
    /// In the ledger, and the output is neither the approved one nor
    /// ichiran's.
    NotApproved,
    /// In the ledger, and the output equals ichiran's again.
    EqualsIchiran,
}

/// A sentence in the ledger must produce the approved output; any other
/// sentence must equal ichiran's stored output. `approved` is the ledger's
/// output hash for the sentence, `output` gives the hash of this run's
/// output (called only for a ledger sentence), `differs` is whether this
/// run's output differs from ichiran's.
fn gate_verdict(approved: Option<u64>, output: impl FnOnce() -> u64, differs: bool) -> GateVerdict {
    match approved {
        Some(approved_output) if approved_output == output() => GateVerdict::Pass,
        Some(_) if differs => GateVerdict::NotApproved,
        Some(_) => GateVerdict::EqualsIchiran,
        None if differs => GateVerdict::Differs,
        None => GateVerdict::Pass,
    }
}

fn summarise_ledger(gate: &Gate) {
    let met = gate.met.lock().expect("lock").len();
    eprintln!(
        "ledger {:?}: {} rows, {met} met in this corpus, {} not met",
        gate.path,
        gate.rows.len(),
        gate.rows.len() - met
    );
}

fn audit_one(ctx: &KaniranContext, row: &CapturedRow) -> Result<(), String> {
    let text = row
        .args
        .first()
        .and_then(|v| v.as_str())
        .ok_or("missing sentence arg")?;
    let expected_str = single_result(&row.result)?
        .as_str()
        .ok_or("result not a string")?;
    let expected: Value =
        serde_json::from_str(expected_str).map_err(|e| format!("expected JSON parse failed: {e}"))?;
    let gate = gate();
    assert_eq!(
        ctx.kani_match_ichiran, gate.match_ichiran,
        "the context and the gate read different match_ichiran settings"
    );
    let expected = expected_for_run(expected, gate.match_ichiran);

    let actual = full_json(ctx, text).map_err(|e| e.to_string())?;

    let actual = normalize(&actual);
    let expected = normalize(&expected);
    let differs = actual != expected;
    let sentence = hash64(text);
    if gate.write_bug.is_some() {
        if differs {
            gate.differing.lock().expect("lock").push((sentence, hash64(&actual.to_string())));
        }
        return Ok(());
    }
    let diff = || first_diff(&actual, &expected, "$").unwrap_or_else(|| "(equal?)".into());
    let ledger_row = gate.rows.get(&sentence);
    if ledger_row.is_some() {
        gate.met.lock().expect("lock").insert(sentence);
    }
    let bugs = ledger_row.map_or("", |row| row.bugs.as_str());
    let output = || hash64(&actual.to_string());
    match gate_verdict(ledger_row.map(|row| row.output), output, differs) {
        GateVerdict::Pass => Ok(()),
        GateVerdict::Differs => Err(format!("\n  sentence: {text:?}\n  diff: {}", diff())),
        GateVerdict::NotApproved => Err(format!(
            "\n  sentence: {text:?}\n  diff: [ledger {bugs}: not the approved output] {}",
            diff()
        )),
        GateVerdict::EqualsIchiran => Err(format!(
            "\n  sentence: {text:?}\n  diff: [ledger {bugs}: equals ichiran again]"
        )),
    }
}

/// `--skip-verification` speed path: run the full pipeline and discard the
/// output (no expected-JSON parse, no `normalize`, no diff) so the run
/// measures throughput rather than parity. `black_box` keeps the optimizer
/// from dropping the work.
fn audit_one_fast(ctx: &KaniranContext, row: &CapturedRow) -> Result<(), String> {
    let text = row
        .args
        .first()
        .and_then(|v| v.as_str())
        .ok_or("missing sentence arg")?;
    let value = full_json(ctx, text).map_err(|e| e.to_string())?;
    std::hint::black_box(&value);
    Ok(())
}

fn main() {
    if std::env::args().any(|arg| arg == "--skip-verification") {
        common::run_async_streaming_unverified(EXPECTED_FQN, audit_one_fast);
    }
    let path = ledger_path();
    let match_ichiran = get_kani_match_ichiran_env().expect("match_ichiran setting");
    let write_bug = arg_value("--write-ledger");
    let rows = ledger_rows_for_run(match_ichiran, write_bug.as_deref(), || read_ledger(&path))
        .unwrap_or_else(|err| panic!("{err}"));
    if match_ichiran {
        eprintln!("match_ichiran: ledger not used; every sentence must match ichiran as stored");
    }
    let gate = GATE.get_or_init(|| Gate {
        path,
        rows,
        write_bug,
        match_ichiran,
        differing: Mutex::new(Vec::new()),
        met: Mutex::new(HashSet::new()),
    });
    common::run_async_streaming_then(EXPECTED_FQN, audit_one, || match &gate.write_bug {
        Some(bug) => write_ledger(gate, bug),
        None if gate.match_ichiran => {}
        None => summarise_ledger(gate),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ledger_is_next_to_the_fixture_file() {
        assert_eq!(
            default_ledger_path(Path::new("corpus/jmdict_2026_06_03/cli_full_ichiran_latest_2026_06_09.parquet")),
            PathBuf::from("corpus/jmdict_2026_06_03/cli_full_ichiran_latest_2026_06_09.ledger.tsv")
        );
        // an absolute path keeps its folder
        assert_eq!(
            default_ledger_path(Path::new("/data/oracle/cli_full.parquet")),
            PathBuf::from("/data/oracle/cli_full.ledger.tsv")
        );
        // a bare file name stays in the current folder
        assert_eq!(default_ledger_path(Path::new("cli_full.parquet")), PathBuf::from("cli_full.ledger.tsv"));
        // only the last extension is dropped
        assert_eq!(
            default_ledger_path(Path::new("/data/cli_full.sample.parquet")),
            PathBuf::from("/data/cli_full.sample.ledger.tsv")
        );
    }

    fn row(bugs: &str, output: u64) -> LedgerRow {
        LedgerRow { bugs: bugs.to_string(), output }
    }

    /// The hash is the first 8 bytes of the SHA-256, big-endian, over the
    /// UTF-8 text: the same value `hashlib.sha256(text).digest()[:8]` gives.
    #[test]
    fn hash64_is_the_first_eight_bytes_of_sha256() {
        assert_eq!(hash64("abc"), 0xba78_16bf_8f01_cfea);
        assert_eq!(hash64(""), 0xe3b0_c442_98fc_1c14);
        assert_eq!(hash64("トムはハンサムだ。"), 0x1171_fc73_ec5c_7c5c);
    }

    #[test]
    fn parse_ledger_reads_rows_and_skips_header_and_empty_lines() {
        let content = "sentence\tbugs\toutput\n\
            00000000000000ff\tB16,B02\t9f8e7d6c5b4a3921\n\
            \n\
            ba7816bf8f01cfea\tBASE\t0000000000000001\n";
        let rows = parse_ledger(content).expect("valid ledger");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[&0xff].bugs, "B16,B02");
        assert_eq!(rows[&0xff].output, 0x9f8e_7d6c_5b4a_3921);
        assert_eq!(rows[&0xba78_16bf_8f01_cfea].bugs, "BASE");
        assert_eq!(rows[&0xba78_16bf_8f01_cfea].output, 1);
    }

    #[test]
    fn parse_ledger_accepts_an_empty_file_and_a_file_without_header() {
        assert!(parse_ledger("").expect("empty").is_empty());
        let rows = parse_ledger("00000000000000ff\tB01\t00000000000000aa\n").expect("no header");
        assert_eq!(rows[&0xff].output, 0xaa);
    }

    #[test]
    fn parse_ledger_rejects_a_row_without_three_fields() {
        let two = parse_ledger("00000000000000ff\t00000000000000aa\n").unwrap_err();
        assert!(two.contains("expected 3 tab-separated fields"), "{two}");
        let four = parse_ledger("00000000000000ff\tB01\t00000000000000aa\textra\n").unwrap_err();
        assert!(four.contains("expected 3 tab-separated fields"), "{four}");
    }

    #[test]
    fn parse_ledger_rejects_a_hash_that_is_not_sixteen_hex_digits() {
        for line in [
            "ff\tB01\t00000000000000aa",                 // short sentence hash
            "00000000000000ff\tB01\taa",                 // short output hash
            "0000000000000zff\tB01\t00000000000000aa",   // not hex
            "+000000000000ff0\tB01\t00000000000000aa",   // sign
            "00000000000000ff0\tB01\t00000000000000aa",  // 17 digits
        ] {
            let error = parse_ledger(line).unwrap_err();
            assert!(error.contains("is not a 16-digit hex hash"), "{line:?}: {error}");
        }
    }

    #[test]
    fn bugs_after_run_gives_a_new_row_the_bug_id() {
        assert_eq!(bugs_after_run(None, 7, "B09"), ("B09".to_string(), RowChange::Added));
    }

    #[test]
    fn bugs_after_run_keeps_the_ids_of_an_unchanged_row() {
        let previous = row("B16,B02", 7);
        assert_eq!(
            bugs_after_run(Some(&previous), 7, "B09"),
            ("B16,B02".to_string(), RowChange::Kept)
        );
    }

    #[test]
    fn bugs_after_run_adds_the_bug_id_once_to_a_changed_row() {
        let previous = row("B16,B02", 7);
        assert_eq!(
            bugs_after_run(Some(&previous), 8, "B09"),
            ("B16,B02,B09".to_string(), RowChange::Changed)
        );
        // already listed: not repeated
        assert_eq!(
            bugs_after_run(Some(&previous), 8, "B02"),
            ("B16,B02".to_string(), RowChange::Changed)
        );
        // B1 is not B10
        let previous = row("B10", 7);
        assert_eq!(
            bugs_after_run(Some(&previous), 8, "B1"),
            ("B10,B1".to_string(), RowChange::Changed)
        );
    }

    #[test]
    fn ledger_after_run_writes_sorted_zero_padded_rows() {
        let differing = HashMap::from([(0xba78_16bf_8f01_cfea, 2), (1, 0xaa)]);
        let (content, counts) = ledger_after_run(&HashMap::new(), &differing, "BASE");
        assert_eq!(
            content,
            "sentence\tbugs\toutput\n\
             0000000000000001\tBASE\t00000000000000aa\n\
             ba7816bf8f01cfea\tBASE\t0000000000000002\n"
        );
        assert_eq!(counts, LedgerCounts { rows: 2, added: 2, changed: 0, kept: 0, removed: 0 });
    }

    #[test]
    fn ledger_after_run_counts_added_changed_kept_and_removed_rows() {
        let before = HashMap::from([
            (1, row("B03", 0x11)), // same output in this run
            (2, row("B03", 0x22)), // another output in this run
            (3, row("B06", 0x33)), // equals ichiran in this run
        ]);
        let differing = HashMap::from([(1, 0x11), (2, 0x99), (4, 0x44)]);
        let (content, counts) = ledger_after_run(&before, &differing, "B09");
        assert_eq!(counts, LedgerCounts { rows: 3, added: 1, changed: 1, kept: 1, removed: 1 });

        let after = parse_ledger(&content).expect("the written file parses");
        assert_eq!(after.len(), 3);
        assert_eq!((after[&1].bugs.as_str(), after[&1].output), ("B03", 0x11));
        assert_eq!((after[&2].bugs.as_str(), after[&2].output), ("B03,B09", 0x99));
        assert_eq!((after[&4].bugs.as_str(), after[&4].output), ("B09", 0x44));
        assert!(!after.contains_key(&3));
    }

    #[test]
    fn gate_passes_a_sentence_outside_the_ledger_that_equals_ichiran() {
        let never = || -> u64 { panic!("the output hash is not needed outside the ledger") };
        assert_eq!(gate_verdict(None, never, false), GateVerdict::Pass);
    }

    #[test]
    fn gate_fails_a_sentence_outside_the_ledger_that_differs() {
        let never = || -> u64 { panic!("the output hash is not needed outside the ledger") };
        assert_eq!(gate_verdict(None, never, true), GateVerdict::Differs);
    }

    #[test]
    fn gate_passes_a_ledger_sentence_with_the_approved_output() {
        assert_eq!(gate_verdict(Some(0x11), || 0x11, true), GateVerdict::Pass);
    }

    #[test]
    fn gate_fails_a_ledger_sentence_with_another_output() {
        assert_eq!(gate_verdict(Some(0x11), || 0x99, true), GateVerdict::NotApproved);
    }

    #[test]
    fn gate_fails_a_ledger_sentence_that_equals_ichiran_again() {
        assert_eq!(gate_verdict(Some(0x11), || 0x99, false), GateVerdict::EqualsIchiran);
    }

    /// A ledger written from a run passes that run; with one row removed and
    /// one output altered, exactly those two sentences fail.
    #[test]
    fn written_ledger_passes_its_own_run_and_fails_on_edited_rows() {
        let differing = HashMap::from([(1, 0x11), (2, 0x22), (3, 0x33)]);
        let (content, _counts) = ledger_after_run(&HashMap::new(), &differing, "B01");
        let ledger = parse_ledger(&content).expect("the written file parses");
        let verdict = |ledger: &HashMap<u64, LedgerRow>, sentence: u64| {
            gate_verdict(ledger.get(&sentence).map(|row| row.output), || differing[&sentence], true)
        };
        for sentence in [1, 2, 3] {
            assert_eq!(verdict(&ledger, sentence), GateVerdict::Pass);
        }

        let mut edited = ledger;
        edited.remove(&1);
        edited.insert(2, row("B01", 0xdead));
        assert_eq!(verdict(&edited, 1), GateVerdict::Differs);
        assert_eq!(verdict(&edited, 2), GateVerdict::NotApproved);
        assert_eq!(verdict(&edited, 3), GateVerdict::Pass);
    }

    /// ichiran's stored word object for the particle な, with the gloss
    /// list cut to its last sense.
    fn na_word() -> Value {
        json!({
            "reading": "な", "text": "な", "kana": "な", "score": 6, "seq": 2029110,
            "gloss": [{"pos": "[prt]", "gloss": "indicates な-adjective"}],
            "conj": [{
                "prop": [{"pos": "adj-i", "type": "Adjective Stem"}],
                "reading": "ない",
                "gloss": [{"pos": "[suf,adj-i]", "gloss": "emphatic suffix", "info": "after the root of an adjective"}],
                "readok": true
            }]
        })
    }

    #[test]
    fn dropped_conj_is_removed_from_na_and_yo() {
        let mut na = na_word();
        drop_ignored_conjs(&mut na);
        assert_eq!(na["conj"], json!([]));
        assert_eq!(na["seq"], json!(2029110));

        // ichiran's stored word object for the particle よ, glosses cut
        let mut yo = json!({
            "reading": "よ", "text": "よ", "kana": "よ", "score": 16, "seq": 2029090,
            "gloss": [{"pos": "[int]", "gloss": "yo; hey"}],
            "conj": [{
                "prop": [{"pos": "adj-ix", "type": "Adjective Stem"}],
                "reading": "いい",
                "gloss": [{"pos": "[adj-ix]", "gloss": "sufficient; enough; ready; prepared"}],
                "readok": true
            }]
        });
        drop_ignored_conjs(&mut yo);
        assert_eq!(yo["conj"], json!([]));
    }

    #[test]
    fn dropped_conj_is_found_inside_paths_alternatives_and_components() {
        let mut output = json!([
            [[[["na", na_word(), []]], 6]],
            {"alternative": [na_word(), {"text": "な", "seq": 1}]},
            {"text": "無知な", "components": [{"text": "無知", "seq": 1529560}, na_word()]}
        ]);
        drop_ignored_conjs(&mut output);
        assert_eq!(output[0][0][0][0][1]["conj"], json!([]));
        assert_eq!(output[1]["alternative"][0]["conj"], json!([]));
        assert_eq!(output[2]["components"][1]["conj"], json!([]));
    }

    #[test]
    fn other_conj_elements_are_kept() {
        // the same element on another entry
        let mut other_entry = na_word();
        other_entry["seq"] = json!(1529520);
        let before = other_entry.clone();
        drop_ignored_conjs(&mut other_entry);
        assert_eq!(other_entry, before);

        // another base form, another type, and a form reached through a
        // second conjugation, all on な
        let mut na = na_word();
        na["conj"] = json!([
            {"prop": [{"pos": "adj-i", "type": "Adjective Stem"}], "reading": "いい"},
            {"prop": [{"pos": "adj-i", "type": "Continuative (~ku)"}], "reading": "ない"},
            {"prop": [{"pos": "adj-i", "type": "Adjective Stem"}], "reading": "ない", "via": []},
            {"prop": [{"pos": "adj-ix", "type": "Adjective Stem"}], "reading": "ない"}
        ]);
        let before = na.clone();
        drop_ignored_conjs(&mut na);
        assert_eq!(na, before);

        // the よ rule does not apply to な
        let mut na = na_word();
        na["conj"] = json!([{"prop": [{"pos": "adj-ix", "type": "Adjective Stem"}], "reading": "いい"}]);
        let before = na.clone();
        drop_ignored_conjs(&mut na);
        assert_eq!(na, before);
    }

    #[test]
    fn expected_output_keeps_the_dropped_conj_under_match_ichiran() {
        let sentence = json!([[[[["na", na_word(), []]], 6]]]);
        let kept = expected_for_run(sentence.clone(), true);
        assert_eq!(kept, sentence);
        let dropped = expected_for_run(sentence, false);
        assert_eq!(dropped[0][0][0][0][1]["conj"], json!([]));
    }

    #[test]
    fn ledger_is_read_when_match_ichiran_is_off() {
        let rows = ledger_rows_for_run(false, None, || HashMap::from([(1, row("B01", 0x11))]))
            .expect("checking run");
        assert_eq!(rows[&1].bugs, "B01");
        let rows = ledger_rows_for_run(false, Some("B22"), || HashMap::from([(1, row("B01", 0x11))]))
            .expect("writing run");
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn ledger_is_not_read_under_match_ichiran() {
        let rows = ledger_rows_for_run(true, None, || panic!("the ledger file must not be read"))
            .expect("checking run");
        assert!(rows.is_empty());
    }

    #[test]
    fn writing_a_ledger_is_refused_under_match_ichiran() {
        let err = ledger_rows_for_run(true, Some("B22"), || panic!("the ledger file must not be read"))
            .unwrap_err();
        assert!(err.contains("--write-ledger B22 under match_ichiran"), "{err}");
    }

    #[test]
    fn normalize_ignores_the_order_of_readings_and_alternatives() {
        let ours = json!(["chū/naka", {"alternative": [{"seq": 2}, {"seq": 1}], "text": "中"}]);
        let theirs = json!(["naka/chū", {"text": "中", "alternative": [{"seq": 1}, {"seq": 2}]}]);
        assert_eq!(normalize(&ours), normalize(&theirs));
    }

    #[test]
    fn normalize_keeps_real_differences() {
        // another reading
        assert_ne!(normalize(&json!("naka/chū")), normalize(&json!("naka/jū")));
        // another entry among the alternatives
        assert_ne!(
            normalize(&json!({"alternative": [{"seq": 1}, {"seq": 2}]})),
            normalize(&json!({"alternative": [{"seq": 1}, {"seq": 3}]}))
        );
        // word order
        assert_ne!(normalize(&json!([{"seq": 1}, {"seq": 2}])), normalize(&json!([{"seq": 2}, {"seq": 1}])));
    }

    #[test]
    fn first_diff_names_the_first_differing_place() {
        assert_eq!(first_diff(&json!([1, 2]), &json!([1, 2]), "$"), None);
        assert_eq!(
            first_diff(&json!([1, {"seq": 2}]), &json!([1, {"seq": 3}]), "$").as_deref(),
            Some("$[1].seq: rust=2 lisp=3")
        );
        assert_eq!(
            first_diff(&json!([1]), &json!([1, 2]), "$").as_deref(),
            Some("$: array len rust=1 lisp=2")
        );
        assert_eq!(
            first_diff(&json!({"conj": []}), &json!({}), "$").as_deref(),
            Some("$.conj: present rust, absent lisp")
        );
        assert_eq!(
            first_diff(&json!({}), &json!({"conj": []}), "$").as_deref(),
            Some("$.conj: absent rust, present lisp")
        );
    }
}
