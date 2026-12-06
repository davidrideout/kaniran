//! Cases of the deliberate divergences from ichiran: for each situation a
//! fix handles, one real errored sentence and its complete expected best
//! path. Not every finding is a case. The cases are in
//! `kani_divergence_cases.jsonl`, one JSON object per line:
//!
//! {"bug": "B02", "id": "14-011", "text": "…", "words": ["眺めた=10…:ながめた", "ん=1469800:の", …]}
//!
//! `id` is the finding id in the 2026-12-05 review, or `row N` for a
//! sentence of the 252k corpus. A word is `text=entry:kana`; tied readings
//! are joined with `/`, a compound shows the entries of its parts in
//! `[a+b]`, and `-` stands for unknown text. A case with `"open"` in place
//! of `"words"` is an errored sentence the fix does not reach; the value
//! says why, and nothing is asserted for it.

use super::kani_divergence_tests::best_path_words;
use serde_json::{json, Value};

const CASES: &str = include_str!("kani_divergence_cases.jsonl");

fn entry_of(reading: &Value) -> String {
    reading["seq"]
        .as_i64()
        .map_or_else(|| "-".to_owned(), |seq| seq.to_string())
}

fn render_reading(reading: &Value) -> String {
    let kana: String = reading["kana"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|character| !matches!(character, '\u{200b}' | '\u{200c}' | '\u{200d}'))
        .collect();
    let entry = match reading["components"].as_array() {
        Some(components) if !components.is_empty() => {
            let parts: Vec<String> = components.iter().map(entry_of).collect();
            format!("[{}]", parts.join("+"))
        }
        _ => entry_of(reading),
    };
    format!("{entry}:{kana}")
}

fn render_word(word: &Value) -> String {
    let (text, mut readings) = match word["alternative"].as_array() {
        Some(alternatives) => (
            alternatives[0]["text"].as_str().unwrap_or_default(),
            alternatives.iter().map(render_reading).collect::<Vec<String>>(),
        ),
        None => (word["text"].as_str().unwrap_or_default(), vec![render_reading(word)]),
    };
    readings.sort_unstable();
    format!("{text}={}", readings.join("/"))
}

/// Every word of the best path for `sentence`, rendered.
fn rendered_best_path(sentence: &str) -> Vec<String> {
    best_path_words(sentence).iter().map(render_word).collect()
}

fn case_lines() -> impl Iterator<Item = Value> {
    CASES
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}")))
}

/// The words joined for a failure report, with the word at `at` marked.
fn marked(words: &[String], at: usize) -> String {
    words
        .iter()
        .enumerate()
        .map(|(position, word)| if position == at { format!("▶{word}◀") } else { word.clone() })
        .collect::<Vec<String>>()
        .join(" | ")
}

/// Runs every case of `bug` and reports all that differ.
fn check_cases(bug: &str) {
    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for case in case_lines().filter(|case| case["bug"] == bug) {
        let Some(expected_values) = case["words"].as_array() else {
            assert!(case["open"].is_string(), "case without words or open: {case}");
            continue;
        };
        let expected: Vec<String> = expected_values
            .iter()
            .map(|word| word.as_str().unwrap_or_default().to_owned())
            .collect();
        let text = case["text"].as_str().expect("text");
        let ours = rendered_best_path(text);
        checked += 1;
        if ours != expected {
            let at = ours
                .iter()
                .zip(&expected)
                .position(|(our_word, expected_word)| our_word != expected_word)
                .unwrap_or_else(|| ours.len().min(expected.len()));
            failures.push(format!(
                "{bug} {}\nText:     {text}\nOurs:     {}\nExpected: {}\n",
                case["id"].as_str().unwrap_or_default(),
                marked(&ours, at),
                marked(&expected, at),
            ));
        }
    }
    assert!(checked > 0, "no cases for {bug}");
    assert!(
        failures.is_empty(),
        "{} of {checked} {bug} cases differ:\n\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ん before だ / です after a predicate is the particle の.
#[test]
fn b02_cases() {
    check_cases("B02");
}

/// A katakana word reaches a hiragana entry only for some kinds of word.
#[test]
fn b01_cases() {
    check_cases("B01");
}

/// する, って, ない, 言う and 君 are kept after unknown text.
#[test]
fn b20_cases() {
    check_cases("B20");
}

/// A katakana run with an unread piece is one unknown word.
#[test]
fn b21_cases() {
    check_cases("B21");
}

/// それは is それ + は.
#[test]
fn b07_cases() {
    check_cases("B07");
}

/// A katakana run that is itself a dictionary word is not cut in two.
#[test]
fn b09_cases() {
    check_cases("B09");
}

/// Rewrites the expected words of every case from the current output. Run
/// it only after a deliberate change, then read the diff of the case file:
/// `cargo test -p kaniran-core --lib -- --ignored write_divergence_cases`
#[test]
#[ignore]
fn write_divergence_cases() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/dict/kani_divergence_cases.jsonl");
    let mut content = String::new();
    for mut case in case_lines() {
        if case.get("open").is_none() {
            let words = rendered_best_path(case["text"].as_str().expect("text"));
            case["words"] = json!(words);
        }
        content.push_str(&case.to_string());
        content.push('\n');
    }
    std::fs::write(path, content).expect("write the case file");
}
