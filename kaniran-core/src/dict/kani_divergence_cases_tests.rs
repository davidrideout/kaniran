//! Cases of the deliberate divergences from ichiran: for each situation a
//! fix handles, one real errored sentence and its complete expected best
//! path. Not every finding is a case. The cases are in
//! `kani_divergence_cases.jsonl`, one JSON object per line:
//!
//! {"bug": "B02", "id": "14-011", "text": "…", "words": ["眺めた=10…:ながめた", "ん=1469800:の", …], "ichiran": [… "ん=2139720:ん", …]}
//!
//! `id` is the finding id in the 2026-12-05 review, or `row N` for a
//! sentence of the 252k corpus. A word is `text=entry:kana`; tied readings
//! are joined with `/`, a compound shows the entries of its parts in
//! `[a+b]`, and `-` stands for unknown text. A case with `"open"` in place
//! of `"words"` is an errored sentence the fix does not reach; the value
//! says why, and nothing is asserted for it under the default setting.
//!
//! `"ichiran"` is the best path in ichiran's stored output for the 252k
//! corpus (`cli_full_ichiran_latest_2026_06_09.parquet`), rendered the same
//! way. Under the `match_ichiran` setting every case, open ones included,
//! must give it. [`write_divergence_cases`] leaves it as it is.

use super::kani_divergence_tests::best_path_words_with;
use crate::conn::kani_context::KaniranContext;
use crate::test_support::{shared_ctx, shared_match_ichiran_ctx};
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
fn rendered_best_path(ctx: &KaniranContext, sentence: &str) -> Vec<String> {
    best_path_words_with(ctx, sentence).iter().map(render_word).collect()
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

/// Which expected path a run checks: `"words"` under the default setting,
/// `"ichiran"` under `match_ichiran`.
#[derive(Clone, Copy)]
enum KaniCaseSetting {
    Default,
    MatchIchiran,
}

/// Runs every case of `bug` (every case when `None`) under `setting` and
/// reports all that differ.
fn check_cases(bug: Option<&str>, setting: KaniCaseSetting) {
    let (ctx, field) = match setting {
        KaniCaseSetting::Default => (shared_ctx(), "words"),
        KaniCaseSetting::MatchIchiran => (shared_match_ichiran_ctx(), "ichiran"),
    };
    let label = bug.unwrap_or("all");
    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for case in case_lines().filter(|case| bug.is_none_or(|bug| case["bug"] == bug)) {
        let Some(expected_values) = case[field].as_array() else {
            assert!(
                matches!(setting, KaniCaseSetting::Default) && case["open"].is_string(),
                "case without {field}: {case}"
            );
            continue;
        };
        let expected: Vec<String> = expected_values
            .iter()
            .map(|word| word.as_str().unwrap_or_default().to_owned())
            .collect();
        let text = case["text"].as_str().expect("text");
        let ours = rendered_best_path(&ctx, text);
        checked += 1;
        if ours != expected {
            let at = ours
                .iter()
                .zip(&expected)
                .position(|(our_word, expected_word)| our_word != expected_word)
                .unwrap_or_else(|| ours.len().min(expected.len()));
            failures.push(format!(
                "{} {}\nText:     {text}\nOurs:     {}\nExpected: {}\n",
                case["bug"].as_str().unwrap_or_default(),
                case["id"].as_str().unwrap_or_default(),
                marked(&ours, at),
                marked(&expected, at),
            ));
        }
    }
    assert!(checked > 0, "no cases for {label}");
    assert!(
        failures.is_empty(),
        "{} of {checked} {label} cases differ:\n\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ん before だ / です after a predicate is the particle の.
#[test]
fn b02_cases() {
    check_cases(Some("B02"), KaniCaseSetting::Default);
}

/// A katakana word reaches a hiragana entry only for some kinds of word.
#[test]
fn b01_cases() {
    check_cases(Some("B01"), KaniCaseSetting::Default);
}

/// する, って, ない, 言う and 君 are kept after unknown text.
#[test]
fn b20_cases() {
    check_cases(Some("B20"), KaniCaseSetting::Default);
}

/// A katakana run with an unread piece is one unknown word.
#[test]
fn b21_cases() {
    check_cases(Some("B21"), KaniCaseSetting::Default);
}

/// それは is それ + は.
#[test]
fn b07_cases() {
    check_cases(Some("B07"), KaniCaseSetting::Default);
}

/// A katakana run that is itself a dictionary word is not cut in two.
#[test]
fn b09_cases() {
    check_cases(Some("B09"), KaniCaseSetting::Default);
}

/// ものの "although" at the end of a clause is one word.
#[test]
fn b06_cases() {
    check_cases(Some("B06"), KaniCaseSetting::Default);
}

/// もの after a word other than だ or a polite ending is the noun.
#[test]
fn b16_cases() {
    check_cases(Some("B16"), KaniCaseSetting::Default);
}

/// うーん is one word.
#[test]
fn b18_cases() {
    check_cases(Some("B18"), KaniCaseSetting::Default);
}

/// Plural ら attaches to nouns.
#[test]
fn b12_cases() {
    check_cases(Some("B12"), KaniCaseSetting::Default);
}

/// 彼の is 彼 + の.
#[test]
fn b10_cases() {
    check_cases(Some("B10"), KaniCaseSetting::Default);
}

/// A word stretched with ～ or ー is read as the word it stretches.
#[test]
fn b22_cases() {
    check_cases(Some("B22"), KaniCaseSetting::Default);
}

/// Under the `match_ichiran` setting every case gives ichiran's best path.
#[test]
fn every_case_gives_ichiran_s_path_under_match_ichiran() {
    check_cases(None, KaniCaseSetting::MatchIchiran);
}

/// Every case has ichiran's path, and a case with words differs from it
/// (otherwise it does not show its fix).
#[test]
fn every_case_records_ichiran_s_path_and_differs_from_it() {
    for case in case_lines() {
        let ichiran = case["ichiran"].as_array().unwrap_or_else(|| panic!("no ichiran path: {case}"));
        if let Some(words) = case["words"].as_array() {
            assert_ne!(words, ichiran, "{} {}", case["bug"], case["id"]);
        }
    }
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
            let words = rendered_best_path(&shared_ctx(), case["text"].as_str().expect("text"));
            case["words"] = json!(words);
        }
        content.push_str(&case.to_string());
        content.push('\n');
    }
    std::fs::write(path, content).expect("write the case file");
}
