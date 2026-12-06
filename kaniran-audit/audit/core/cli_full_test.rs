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
//! has the hash approved there. The ledger is
//! `kaniran-audit/ledger/<parquet file stem>.tsv` (`--ledger <path>` to use
//! another file); ichiran's stored output is never regenerated.
//!
//!   --write-ledger <bug id>   rewrite the ledger from this run: one row per
//!                             sentence that differs from ichiran. Rows that
//!                             are new or whose output changed get the bug
//!                             id; unchanged rows keep theirs.

#[path = "../common/mod.rs"]
mod common;

// mimalloc over macOS system malloc: measured 1.57x end-to-end on the
// allocation-bound segmentation pipeline (perf pass 2026-06-10).
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use kaniran_core::conn::kani_context::KaniranContext;
use kaniran_core::core::methods::hepburn_traditional;
use kaniran_core::core::methods::RomanizationMethod;
use kaniran_core::core::kani_romanize_method::KaniRomanizeMethod;
use kaniran_core::core::romanize::{romanize_star_, RomanizeStarSegment};
use kaniran_core::dict::word_info_str::word_info_gloss_json;

use common::{single_result, CapturedRow};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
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
struct LedgerRow {
    bugs: String,
    output: u64,
}

/// Ledger file plus what this run has seen.
///
/// - `rows`: by hash64 of the sentence
/// - `write_bug`: `--write-ledger` bug id; `None` when checking
/// - `differing`: (sentence hash, output hash) of every sentence that
///   differs from ichiran in this run; filled when writing
/// - `met`: ledger sentences found in this run's corpus; filled when checking
struct Gate {
    path: PathBuf,
    rows: HashMap<u64, LedgerRow>,
    write_bug: Option<String>,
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

/// `--ledger <path>`, else `kaniran-audit/ledger/<parquet file stem>.tsv`.
fn ledger_path() -> PathBuf {
    if let Some(path) = arg_value("--ledger") {
        return PathBuf::from(path);
    }
    let parquet = common::parse_path_arg();
    let stem = parquet.file_stem().expect("--path names a file").to_string_lossy().into_owned();
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ledger").join(format!("{stem}.tsv"))
}

fn read_ledger(path: &PathBuf) -> HashMap<u64, LedgerRow> {
    let Ok(content) = std::fs::read_to_string(path) else {
        eprintln!("ledger: no file at {path:?}; every sentence must match ichiran");
        return HashMap::new();
    };
    let mut rows = HashMap::new();
    for line in content.lines().filter(|line| !line.is_empty() && *line != LEDGER_HEADER) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [sentence, bugs, output] = fields[..] else {
            panic!("ledger {path:?}: expected 3 tab-separated fields in {line:?}");
        };
        let parse = |field: &str| {
            u64::from_str_radix(field, 16)
                .unwrap_or_else(|_| panic!("ledger {path:?}: {field:?} is not a 16-digit hex hash"))
        };
        rows.insert(parse(sentence), LedgerRow { bugs: bugs.to_string(), output: parse(output) });
    }
    rows
}

/// Rewrite the ledger from the sentences that differed in this run.
fn write_ledger(gate: &Gate, bug: &str) {
    let differing: HashMap<u64, u64> = gate.differing.lock().expect("lock").iter().copied().collect();
    let (mut added, mut changed, mut kept) = (0usize, 0usize, 0usize);
    let mut lines: Vec<String> = Vec::with_capacity(differing.len());
    for (sentence, output) in &differing {
        let bugs = match gate.rows.get(sentence) {
            Some(row) if row.output == *output => {
                kept += 1;
                row.bugs.clone()
            }
            Some(row) => {
                changed += 1;
                if row.bugs.split(',').any(|existing| existing == bug) {
                    row.bugs.clone()
                } else {
                    format!("{},{bug}", row.bugs)
                }
            }
            None => {
                added += 1;
                bug.to_string()
            }
        };
        lines.push(format!("{sentence:016x}\t{bugs}\t{output:016x}"));
    }
    lines.sort_unstable();
    let removed = gate.rows.keys().filter(|sentence| !differing.contains_key(*sentence)).count();
    let mut content = String::from(LEDGER_HEADER);
    content.push('\n');
    for line in &lines {
        content.push_str(line);
        content.push('\n');
    }
    if let Some(parent) = gate.path.parent() {
        std::fs::create_dir_all(parent).unwrap_or_else(|err| panic!("create {parent:?}: {err}"));
    }
    std::fs::write(&gate.path, content).unwrap_or_else(|err| panic!("write {:?}: {err}", gate.path));
    eprintln!(
        "ledger written to {:?}: {} rows ({added} new, {changed} changed, {kept} unchanged, {removed} removed)",
        gate.path,
        lines.len()
    );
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
    let mut expected: Value =
        serde_json::from_str(expected_str).map_err(|e| format!("expected JSON parse failed: {e}"))?;
    drop_ignored_conjs(&mut expected);

    let actual = full_json(ctx, text).map_err(|e| e.to_string())?;

    let actual = normalize(&actual);
    let expected = normalize(&expected);
    let differs = actual != expected;
    let gate = gate();
    let sentence = hash64(text);
    if gate.write_bug.is_some() {
        if differs {
            gate.differing.lock().expect("lock").push((sentence, hash64(&actual.to_string())));
        }
        return Ok(());
    }
    let diff = || first_diff(&actual, &expected, "$").unwrap_or_else(|| "(equal?)".into());
    match gate.rows.get(&sentence) {
        // In the ledger: the output must be the approved one.
        Some(ledger_row) => {
            gate.met.lock().expect("lock").insert(sentence);
            if hash64(&actual.to_string()) == ledger_row.output {
                Ok(())
            } else if differs {
                Err(format!(
                    "\n  sentence: {text:?}\n  diff: [ledger {}: not the approved output] {}",
                    ledger_row.bugs,
                    diff()
                ))
            } else {
                Err(format!(
                    "\n  sentence: {text:?}\n  diff: [ledger {}: equals ichiran again]",
                    ledger_row.bugs
                ))
            }
        }
        // Not in the ledger: the output must equal ichiran's.
        None if differs => Err(format!("\n  sentence: {text:?}\n  diff: {}", diff())),
        None => Ok(()),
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
    let rows = read_ledger(&path);
    let write_bug = arg_value("--write-ledger");
    let gate = GATE.get_or_init(|| Gate {
        path,
        rows,
        write_bug,
        differing: Mutex::new(Vec::new()),
        met: Mutex::new(HashSet::new()),
    });
    common::run_async_streaming_then(EXPECTED_FQN, audit_one, || match &gate.write_bug {
        Some(bug) => write_ledger(gate, bug),
        None => summarise_ledger(gate),
    });
}
