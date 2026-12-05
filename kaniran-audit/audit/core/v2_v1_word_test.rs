//! Checks that the first result of the `v2` format agrees with `v1` on every
//! word, over every sentence of a corpus. Both formats come from kaniran (the
//! parquet only supplies the sentences), so a failure is a `v2` serializer
//! difference, not a segmentation one.
//!
//! `v1` is canonical. A `v2` token's `entry` must be `v1`'s `seq` whenever
//! that is a real dictionary entry (one with senses), even where it names
//! the wrong word; only when `v1`'s `seq` is a generated conjugation must it
//! be the root `v1`'s first conjugation names, so `v2` never reports a
//! generated id. Ties (`v1` `alternative`, `v2` `alternatives`) follow the
//! same rule. Each `v2` conjugation analysis
//! must match one `v1` conjugation chain, in order: the same root reading
//! (zero-width marks stripped), the same root entry (the root meanings `v1`
//! shows belong to it), the same steps, and the same reading match. The
//! token sequence, readings, scores, suffix notes, and counter values must
//! match too.
//!
//! Each failure prints as a block: a `[kind]` line, then the whole sentence,
//! `v2`'s value, the expected value, and an arrow at what's wrong. Count a
//! kind with `grep -c '^\[kind\]'` over the saved output.
//!
//! Run with:
//!   DATABASE_URL=memory://corpus/jmdict_2026_06_03/kaniran_ichiran_latest_fst.rkyv \
//!   KANI_AUDIT_CONCURRENCY=8 \
//!   cargo run --profile testing -p kaniran-audit --features rkyv --bin v2_v1_word_test -- \
//!     --path corpus/jmdict_2026_06_03/cli_full_ichiran_latest_2026_06_09.parquet

#[path = "../common/mod.rs"]
mod common;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use kaniran_core::conn::kani_backend::KaniBackend;
use kaniran_core::conn::kani_context::KaniranContext;
use kaniran_core::core::kani_romanize_method::KaniRomanizeMethod;
use kaniran_core::core::methods::{hepburn_traditional, RomanizationMethod};
use kaniran_core::dict::senses::get_senses;
use kaniran_core::serializers::{render, Format, V2Options};

use common::CapturedRow;
use serde_json::Value;

const EXPECTED_FQN: &str = "CL-USER::CLI-FULL";

/// Beam width for both formats, the same as the cli_full oracle.
const LIMIT: usize = 5;

/// One item of `v1`'s first result, in the order `v2` emits tokens: a gap
/// per misc string, a word per word, and each compound replaced by its
/// members. A tie (`alternative`) stays one item.
enum V1Item<'a> {
    Gap(&'a str),
    Word { word: &'a Value, member: bool },
}

fn flatten_v1(v1: &Value) -> Result<Vec<V1Item<'_>>, String> {
    let mut items = Vec::new();
    for segment in v1.as_array().ok_or("v1 is not an array")? {
        match segment {
            Value::String(misc) => items.push(V1Item::Gap(misc)),
            Value::Array(paths) => {
                let Some(best) = paths.first() else { continue };
                let words = best[0].as_array().ok_or("v1 path has no word list")?;
                for word in words {
                    push_word(&word[1], false, &mut items);
                }
            }
            other => return Err(format!("unexpected v1 segment {other}")),
        }
    }
    Ok(items)
}

fn push_word<'a>(word: &'a Value, member: bool, items: &mut Vec<V1Item<'a>>) {
    match word.get("components").and_then(Value::as_array) {
        Some(members) => {
            for component in members {
                push_word(component, true, items);
            }
        }
        None => items.push(V1Item::Word { word, member }),
    }
}

/// One conjugation chain, root first: what `v2` flattens into one analysis.
#[derive(PartialEq)]
struct Chain {
    /// `"齧り付く 【かじりつく】"`, marks stripped; `None` when there is none.
    root: Option<String>,
    /// The root's meanings `v1` shows (`v1` only).
    root_glosses: Vec<String>,
    /// `(form, pos, negative, formal)` per step, root to surface.
    steps: Vec<(String, String, bool, bool)>,
    reading_matched: bool,
}

/// `v1`'s `conj` list as chains: a base entry is one chain; a `via` entry
/// contributes one chain per deeper chain, its own steps appended.
fn v1_chains(conj_list: &Value) -> Vec<Chain> {
    let mut chains = Vec::new();
    for conj in conj_list.as_array().map(Vec::as_slice).unwrap_or_default() {
        let steps: Vec<_> = conj["prop"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|prop| {
                (
                    prop["type"].as_str().unwrap_or_default().to_owned(),
                    prop["pos"].as_str().unwrap_or_default().to_owned(),
                    prop.get("neg") == Some(&Value::Bool(true)),
                    prop.get("fml") == Some(&Value::Bool(true)),
                )
            })
            .collect();
        match conj.get("via") {
            Some(via) => {
                for mut chain in v1_chains(via) {
                    chain.steps.extend(steps.iter().cloned());
                    chains.push(chain);
                }
            }
            None => chains.push(Chain {
                root: conj["reading"].as_str().map(strip_marks),
                root_glosses: conj["gloss"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|gloss| gloss["gloss"].as_str().map(str::to_owned))
                    .collect(),
                steps,
                reading_matched: conj.get("readok") == Some(&Value::Bool(true)),
            }),
        }
    }
    chains
}

/// `v2`'s analyses as chains, the root written the way `v1` writes it.
fn v2_chains(spot: &Value) -> Vec<(Option<i64>, Chain)> {
    spot["conjugation"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|analysis| {
            let root = analysis["base_form"].as_str().map(|form| {
                match analysis["base_reading"].as_str() {
                    Some(reading) if reading != form => format!("{form} 【{reading}】"),
                    _ => form.to_owned(),
                }
            });
            let steps = analysis["steps"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|step| {
                    (
                        step["form"].as_str().unwrap_or_default().to_owned(),
                        step["pos"].as_str().unwrap_or_default().to_owned(),
                        step.get("negative") == Some(&Value::Bool(true)),
                        step.get("formal") == Some(&Value::Bool(true)),
                    )
                })
                .collect();
            let chain = Chain {
                root,
                root_glosses: Vec::new(),
                steps,
                reading_matched: analysis.get("reading_matched") != Some(&Value::Bool(false)),
            };
            (analysis["entry"].as_i64(), chain)
        })
        .collect()
}

/// `v1` readings carry zero-width marks that `v2` strips.
fn strip_marks(reading: &str) -> String {
    reading
        .chars()
        .filter(|character| !matches!(character, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}'))
        .collect()
}

/// The first kana reading `v1` shows for a word, or its text without one.
fn v1_reading(word: &Value) -> String {
    fn first_string(value: &Value) -> Option<&str> {
        match value {
            Value::String(text) => Some(text),
            Value::Array(list) => list.iter().find_map(first_string),
            _ => None,
        }
    }
    let text = first_string(&word["kana"]).or_else(|| word["text"].as_str());
    strip_marks(text.unwrap_or_default())
}

/// Terminal columns a string takes: CJK and full-width characters take two.
fn display_width(text: &str) -> usize {
    text.chars()
        .map(|character| match character as u32 {
            0x200B..=0x200D | 0xFEFF => 0,
            0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFD => 2,
            _ => 1,
        })
        .sum()
}

/// One failure block: the kind, the whole sentence, `v2`'s value and the
/// expected one for `word`, and an arrow under the value.
fn block(kind: &str, text: &str, word: &str, ours: &str, expected: &str, note: &str) -> String {
    let arrow_pad = " ".repeat(11 + display_width(word) + 1);
    format!(
        "[{kind}]\nText:      {text}\nv2:        {word} {ours}\nExpected:  {word} {expected}\n{arrow_pad}^ {note}"
    )
}

/// `entry <id> <headword> "<first meaning>"` for a failure block.
fn describe_entry(ctx: &KaniranContext, seq: Option<i64>) -> String {
    let Some(seq) = seq else {
        return "no entry".to_owned();
    };
    let seq32 = seq as i32;
    let headword = ctx
        .store
        .headword_kanji_text(seq32)
        .ok()
        .flatten()
        .or_else(|| ctx.store.headword_kana_text(seq32).ok().flatten())
        .map(|text| text.into_owned())
        .unwrap_or_default();
    let meaning = get_senses(ctx, seq32)
        .ok()
        .and_then(|senses| senses.into_iter().next())
        .map(|(_, gloss, _)| gloss.split("; ").next().unwrap_or_default().to_owned());
    match meaning {
        Some(meaning) => format!("entry {seq} {headword} \"{meaning}\""),
        None => format!("entry {seq} {headword} (generated conjugation, no meanings)"),
    }
}

fn describe_chain(chain: &Chain) -> String {
    let root = chain.root.as_deref().unwrap_or("(none)");
    let steps: Vec<String> = chain
        .steps
        .iter()
        .map(|(form, pos, negative, formal)| {
            let mut step = format!("{form} [{pos}]");
            if *negative {
                step.push_str(" neg");
            }
            if *formal {
                step.push_str(" fml");
            }
            step
        })
        .collect();
    let matched = if chain.reading_matched { "" } else { ", reading not matched" };
    format!("root {root}, steps {}{matched}", steps.join(" > "))
}

/// Whether `seq` is a real dictionary entry (one with senses) rather than a
/// generated conjugation.
fn is_real_entry(ctx: &KaniranContext, seq: i64) -> Result<bool, String> {
    Ok(!get_senses(ctx, seq as i32)
        .map_err(|error| error.to_string())?
        .is_empty())
}

/// Check one `v1` word against the `v2` token or alternative built from it.
/// `token` is false for an alternative, which carries no suffix or counter.
fn check_word(
    ctx: &KaniranContext,
    text: &str,
    word: &Value,
    spot: &Value,
    member: bool,
    token: bool,
    problems: &mut Vec<String>,
) -> Result<(), String> {
    let label = word["text"].as_str().unwrap_or_default();
    let v1_seq = word.get("seq").and_then(Value::as_i64);
    let v2_entry = spot.get("entry").and_then(Value::as_i64);

    let expected_reading = v1_reading(word);
    let v2_reading = spot["reading"].as_str().unwrap_or_default();
    if v2_reading != expected_reading {
        problems.push(block(
            "reading",
            text,
            label,
            &format!("reading {v2_reading}"),
            &format!("reading {expected_reading}"),
            "different reading",
        ));
    }

    if !member {
        let v1_score = word.get("score").and_then(Value::as_i64);
        let v2_score = spot.get("score").and_then(Value::as_i64);
        if v1_score != v2_score {
            problems.push(block(
                "score",
                text,
                label,
                &format!("score {v2_score:?}"),
                &format!("score {v1_score:?}"),
                "different score",
            ));
        }
    }

    if token {
        let v1_suffix = word.get("suffix").and_then(Value::as_str);
        let v2_suffix = spot["suffix"]["description"].as_str();
        if v1_suffix != v2_suffix {
            problems.push(block(
                "suffix",
                text,
                label,
                &format!("suffix {v2_suffix:?}"),
                &format!("suffix {v1_suffix:?}"),
                "different grammar note",
            ));
        }
        let v1_counter = word.get("counter").map(|counter| {
            let value = counter["value"].as_str().unwrap_or_default();
            (
                value.strip_prefix("Value: ").unwrap_or(value).to_owned(),
                counter["ordinal"] == Value::Bool(true),
            )
        });
        let v2_counter = spot.get("counter").map(|counter| {
            (
                counter["value"].as_str().unwrap_or_default().to_owned(),
                counter.get("ordinal") == Some(&Value::Bool(true)),
            )
        });
        if v1_counter != v2_counter {
            problems.push(block(
                "counter",
                text,
                label,
                &format!("counter {v2_counter:?}"),
                &format!("counter {v1_counter:?}"),
                "different counter",
            ));
        }
    }

    let expected_chains = v1_chains(&word["conj"]);
    let our_chains = v2_chains(spot);
    let mut chains_agree = expected_chains.len() == our_chains.len();
    if !chains_agree {
        let ours: Vec<String> = our_chains.iter().map(|(_, chain)| describe_chain(chain)).collect();
        let expected: Vec<String> = expected_chains.iter().map(describe_chain).collect();
        problems.push(block(
            "conj-count",
            text,
            label,
            &format!("{} analyses: {}", ours.len(), ours.join(" | ")),
            &format!("{} analyses: {}", expected.len(), expected.join(" | ")),
            "different conjugation analyses",
        ));
    } else {
        for (index, (expected, (root_entry, ours))) in
            expected_chains.iter().zip(&our_chains).enumerate()
        {
            let (kind, note) = if expected.root != ours.root {
                ("root", "different root spelling")
            } else if expected.steps != ours.steps {
                ("steps", "different steps")
            } else if expected.reading_matched != ours.reading_matched {
                ("readok", "different reading match")
            } else {
                // The root meanings v1 shows must belong to v2's root entry.
                let root_glosses: Vec<String> = match root_entry {
                    Some(seq) => get_senses(ctx, *seq as i32)
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .map(|(_, gloss, _)| gloss)
                        .collect(),
                    None => Vec::new(),
                };
                if expected
                    .root_glosses
                    .iter()
                    .all(|gloss| root_glosses.contains(gloss))
                {
                    continue;
                }
                problems.push(block(
                    "root-entry",
                    text,
                    label,
                    &format!("analysis {index} {}", describe_entry(ctx, *root_entry)),
                    &format!(
                        "analysis {index} root with meanings \"{}\"",
                        expected.root_glosses.join(" / ")
                    ),
                    "root entry isn't the one v1 names",
                ));
                chains_agree = false;
                continue;
            };
            problems.push(block(
                kind,
                text,
                label,
                &format!("analysis {index} {}", describe_chain(ours)),
                &format!("analysis {index} {}", describe_chain(expected)),
                note,
            ));
            chains_agree = false;
        }
    }

    // Rule: v1's own id when it is a real entry, else the root of v1's first
    // conjugation, which (once the analyses agree) is v2's first analysis.
    let (expected_entry, note) = match v1_seq {
        Some(seq) if is_real_entry(ctx, seq)? => {
            let shows = if word.get("gloss").is_some() {
                "v1 shows this entry's meanings"
            } else if word.get("suffix").is_some() {
                "v1 shows this entry's grammar note"
            } else {
                "v1 shows this entry's conjugation info"
            };
            (Some(seq), shows)
        }
        Some(seq) => match our_chains.first() {
            Some((root, _)) if chains_agree => (*root, "the root v1's conjugation names"),
            Some(_) => return Ok(()), // reported above as an analysis difference
            None => (Some(seq), "v1's generated id, no conjugation to name a root"),
        },
        None => (None, "v1 has no entry"),
    };
    if v2_entry != expected_entry {
        problems.push(block(
            "entry",
            text,
            label,
            &describe_entry(ctx, v2_entry),
            &describe_entry(ctx, expected_entry),
            note,
        ));
    } else if let Some(seq) = v2_entry.filter(|seq| !is_real_entry(ctx, *seq).unwrap_or(false)) {
        // v2 promises real ids only; a generated id with nothing to name a
        // root would break that even while agreeing with v1.
        problems.push(block(
            "generated-id",
            text,
            label,
            &describe_entry(ctx, Some(seq)),
            "a real dictionary entry",
            "v2 reports a generated id",
        ));
    }
    Ok(())
}

/// Every problem in one sentence. Only a token-count mismatch stops the
/// walk, since nothing lines up after it.
fn compare(ctx: &KaniranContext, text: &str, v1: &Value, v2: &Value) -> Result<Vec<String>, String> {
    let items = flatten_v1(v1)?;
    let tokens = v2["tokens"].as_array().ok_or("v2 has no tokens")?;
    if items.len() != tokens.len() {
        return Ok(vec![format!(
            "[count]\nText:      {text}\nv2:        {} tokens\nExpected:  {} words and gaps",
            tokens.len(),
            items.len()
        )]);
    }
    let mut problems = Vec::new();
    for (item, token) in items.iter().zip(tokens) {
        match item {
            V1Item::Gap(misc) => {
                if token.get("gap") != Some(&Value::Bool(true))
                    || token["romanization"].as_str() != Some(misc)
                {
                    problems.push(block(
                        "gap",
                        text,
                        misc,
                        &format!("token {}", token["text"]),
                        "gap",
                        "not the same gap",
                    ));
                }
            }
            V1Item::Word { word, member } => match word.get("alternative").and_then(Value::as_array) {
                Some(tied) => {
                    let (best, rest) = tied.split_first().ok_or("empty v1 alternative")?;
                    check_word(ctx, text, best, token, *member, true, &mut problems)?;
                    let ours = token["alternatives"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    if ours.len() != rest.len() {
                        problems.push(block(
                            "alternatives",
                            text,
                            best["text"].as_str().unwrap_or_default(),
                            &format!("{} alternatives", ours.len()),
                            &format!("{} alternatives", rest.len()),
                            "different number of ties",
                        ));
                        continue;
                    }
                    for (v1_tied, v2_tied) in rest.iter().zip(ours) {
                        check_word(ctx, text, v1_tied, v2_tied, false, false, &mut problems)?;
                    }
                }
                None => check_word(ctx, text, word, token, *member, true, &mut problems)?,
            },
        }
    }
    Ok(problems)
}

fn audit_one(ctx: &KaniranContext, row: &CapturedRow) -> Result<(), String> {
    let text = row
        .args
        .first()
        .and_then(Value::as_str)
        .ok_or("missing sentence arg")?;
    let method = || {
        KaniRomanizeMethod::Method(RomanizationMethod::TraditionalHepburn(hepburn_traditional()))
    };
    // The entries table and furigana don't change any token field checked
    // here, so skip building them.
    let options = V2Options {
        include_paths: false,
        include_entries: false,
        include_furigana: false,
    };
    let v1_text = render(ctx, text, method(), Format::V1, LIMIT, options)
        .map_err(|error| error.to_string())?;
    let v2_text = render(ctx, text, method(), Format::V2, LIMIT, options)
        .map_err(|error| error.to_string())?;
    let v1: Value = serde_json::from_str(&v1_text).map_err(|error| format!("v1 parse: {error}"))?;
    let v2: Value = serde_json::from_str(&v2_text).map_err(|error| format!("v2 parse: {error}"))?;
    let problems = compare(ctx, text, &v1, &v2)?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("\n{}", problems.join("\n")))
    }
}

fn main() {
    // The unverified runner skips parsing the parquet's saved ichiran
    // result, which this check never reads; failures still count.
    common::run_async_streaming_unverified(EXPECTED_FQN, audit_one);
}
