//! Furigana for dictionary kanji forms, computed once at dump time and
//! stored on the archive row, plus the request-time decode and the rules
//! that derive a token's furigana from its entry's forms.
//! Rust-only; no upstream counterpart.
//!
//! Stored record: one alignment per applicable kana of the form, the
//! paired kana first, as `kana=reading|reading;kana=...`. `持ち帰る`
//! with kana `もちかえる` stores `"もちかえる=も|かえ"`. An empty record
//! means no alignment was found for any kana.

use super::kani_reading_source::KaniReadingSource;
use super::matching::{make_rmap, match_readings_star, MatchItem, MatchResult, RmapEntry};
use super::readings::get_reading_alternatives;
use crate::characters::voicing::{rendaku, Voicing};
use crate::conn::KaniDbError;

/// Joins the per-kanji readings inside one alignment. Kana never
/// contains it.
pub const KANI_FURIGANA_SEPARATOR: char = '|';
/// Separates the kana from its readings inside one alignment.
pub const KANI_FURIGANA_KANA_SEPARATOR: char = '=';
/// Separates the alignments of one form.
pub const KANI_FURIGANA_RECORD_SEPARATOR: char = ';';

/// One ruby segment: a kanji (or a grouped kanji run) with its reading,
/// or a run of non-kanji text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KaniFuriganaSegment {
    pub text: String,
    pub reading: Option<String>,
}

/// Same membership as `kanji::matching::is_kanji` (private there; keep
/// in sync).
pub fn kani_is_kanji(c: char) -> bool {
    matches!(c, '々' | 'ヶ' | '〆' | '\u{4e00}'..='\u{9faf}')
}

/// The kana form a kanji form is paired with for its headword furigana:
/// the entry's first kana that is not marked `nokanji` and is either
/// unrestricted or restricted to this kanji form; failing that, the
/// entry's first kana. `entry_kana` is `(text, nokanji)` in entry order;
/// `restricted` is `(reading, kanji)` pairs from `restricted_readings`.
pub fn kani_paired_kana<'a>(
    kanji_text: &str,
    entry_kana: &[(&'a str, bool)],
    restricted: &[(String, String)],
) -> Option<&'a str> {
    entry_kana
        .iter()
        .filter(|(_, nokanji)| !nokanji)
        .find(|(kana, _)| kana_applies(kana, kanji_text, restricted))
        .or_else(|| entry_kana.first())
        .map(|(kana, _)| *kana)
}

/// Every kana the form can be read as, paired kana first: the
/// [`kani_paired_kana`] choice, then each remaining non-`nokanji` kana
/// that is unrestricted or restricted to this form, in entry order.
pub fn kani_applicable_kana<'a>(
    kanji_text: &str,
    entry_kana: &[(&'a str, bool)],
    restricted: &[(String, String)],
) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = Vec::new();
    if let Some(paired) = kani_paired_kana(kanji_text, entry_kana, restricted) {
        out.push(paired);
    }
    for (kana, nokanji) in entry_kana {
        if !nokanji && kana_applies(kana, kanji_text, restricted) && !out.contains(kana) {
            out.push(kana);
        }
    }
    out
}

fn kana_applies(kana: &str, kanji_text: &str, restricted: &[(String, String)]) -> bool {
    let mut restrictions = restricted
        .iter()
        .filter(|(reading, _)| reading == kana)
        .peekable();
    restrictions.peek().is_none()
        || restrictions.any(|(_, restricted_kanji)| restricted_kanji == kanji_text)
}

/// Dump-time: the readings of `text` aligned against one `kana` through
/// the ported reading map and search (`kanji::matching`), joined by
/// [`KANI_FURIGANA_SEPARATOR`]. `None` when the text has no kanji or no
/// alignment exists.
///
/// The ported map knows only bare kun readings (受 う, 付 つ), so a form
/// written without okurigana leaves kana that only an irregular reading
/// can take: 受付 うけつけ comes out 受(う)付(けつけ). When the plain
/// search needs an irregular reading, it runs again with each kun
/// reading's okurigana folded in (see [`kani_okurigana_rmap`]), and that
/// alignment is kept only when it needs no irregular reading at all:
/// 受(うけ)付(つけ). A partial fit stays plain — 一摘み ひとつまみ would
/// otherwise trade 一(ひと)摘(つま)み for 一(ひとつ)摘(ま)み. A form the
/// plain search aligns without irregular readings never changes.
pub fn kani_furigana_string(
    source: &impl KaniReadingSource,
    text: &str,
    kana: &str,
) -> Result<Option<String>, KaniDbError> {
    if !text.chars().any(kani_is_kanji) {
        return Ok(None);
    }
    let rmap = make_rmap(source, text)?;
    let mut best = match_readings_star(&rmap, kana);
    if matches!(&best, MatchResult::Some { score, .. } if *score < 0) {
        let folded = kani_okurigana_rmap(source, text, rmap)?;
        let retry = match_readings_star(&folded, kana);
        if matches!(&retry, MatchResult::Some { score: 0, .. }) {
            best = retry;
        }
    }
    let MatchResult::Some { items, .. } = best else {
        return Ok(None);
    };
    let readings: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            MatchItem::Reading(reading) => Some(reading.reading.as_str()),
            MatchItem::Char(_) => None,
        })
        .collect();
    Ok(Some(readings.join(&KANI_FURIGANA_SEPARATOR.to_string())))
}

/// `text`'s reading map with every kun reading of each kanji also offered
/// with its okurigana folded in, as a form written without okurigana
/// reads it: 受 (う, okurigana け/ける/かる) also offers うけ, うける, うか,
/// うかる. Voiced variants follow the plain map's rule (not on the first
/// character). The iteration and abbreviation marks (々, ヶ, 〆) are left
/// as they are.
fn kani_okurigana_rmap(
    source: &impl KaniReadingSource,
    text: &str,
    mut rmap: Vec<RmapEntry>,
) -> Result<Vec<RmapEntry>, KaniDbError> {
    for (position, (character, entry)) in text.chars().zip(rmap.iter_mut()).enumerate() {
        let RmapEntry::Readings(candidates) = entry else {
            continue;
        };
        if matches!(character, '々' | 'ヶ' | '〆') {
            continue;
        }
        for (reading, okurigana) in source.reading_okurigana(character)? {
            for folded in folded_readings(&reading, &okurigana) {
                candidates.extend(
                    get_reading_alternatives(&folded, "ja_kun", position > 0)
                        .into_iter()
                        .map(Into::into),
                );
            }
        }
    }
    Ok(rmap)
}

/// The readings a kanji takes when the okurigana after `reading` is
/// written into it: each leading part of the okurigana (う + け → うけ,
/// うける), the continuative of a verb ending (こ + す → こし, 越 in
/// 引越), and those with a final き, く, ち, つ or り doubled into っ
/// before the next kanji (ひ + く → ひき → ひっ, 引 in 引越 ひっこし).
fn folded_readings(reading: &str, okurigana: &str) -> Vec<String> {
    let okurigana_chars: Vec<char> = okurigana.chars().collect();
    let mut folded: Vec<String> = Vec::new();
    for end in 1..=okurigana_chars.len() {
        let written: String = okurigana_chars[..end].iter().collect();
        folded.push(format!("{reading}{written}"));
    }
    if let Some((&last, stem)) = okurigana_chars.split_last() {
        if let Some(continuative) = continuative_ending(last) {
            let stem: String = stem.iter().collect();
            folded.push(format!("{reading}{stem}{continuative}"));
        }
    }
    let doubled: Vec<String> = folded
        .iter()
        .filter_map(|form| {
            let (last, rest) = split_last_char(form)?;
            matches!(last, 'き' | 'く' | 'ち' | 'つ' | 'り').then(|| format!("{rest}っ"))
        })
        .collect();
    folded.extend(doubled);
    folded
}

/// The continuative (連用形) kana for a verb's dictionary-form ending.
fn continuative_ending(ending: char) -> Option<char> {
    Some(match ending {
        'う' => 'い',
        'く' => 'き',
        'ぐ' => 'ぎ',
        'す' => 'し',
        'つ' => 'ち',
        'ぬ' => 'に',
        'ぶ' => 'び',
        'む' => 'み',
        'る' => 'り',
        _ => return None,
    })
}

fn split_last_char(text: &str) -> Option<(char, &str)> {
    let last = text.chars().next_back()?;
    Some((last, &text[..text.len() - last.len_utf8()]))
}

/// Dump-time: the stored record for a form, one alignment per kana in
/// `kana_list` order (see [`kani_applicable_kana`]); kana with no
/// alignment are left out.
pub fn kani_furigana_record(
    source: &impl KaniReadingSource,
    text: &str,
    kana_list: &[&str],
) -> Result<String, KaniDbError> {
    let mut parts: Vec<String> = Vec::new();
    for kana in kana_list {
        if let Some(readings) = kani_furigana_string(source, text, kana)? {
            parts.push(format!("{kana}{KANI_FURIGANA_KANA_SEPARATOR}{readings}"));
        }
    }
    Ok(parts.join(&KANI_FURIGANA_RECORD_SEPARATOR.to_string()))
}

/// The `(kana, readings)` alignments of a stored record, in stored order.
pub fn kani_furigana_pairs(stored: &str) -> Vec<(&str, &str)> {
    stored
        .split(KANI_FURIGANA_RECORD_SEPARATOR)
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.split_once(KANI_FURIGANA_KANA_SEPARATOR))
        .collect()
}

/// Decode one alignment's readings against the text they were computed
/// for: every kanji takes the next reading; runs of non-kanji collapse
/// into one text-only segment. Empty when the reading count and the
/// kanji count disagree.
pub fn kani_decode_readings(text: &str, readings: &str) -> Vec<KaniFuriganaSegment> {
    if readings.is_empty() {
        return Vec::new();
    }
    let mut readings = readings.split(KANI_FURIGANA_SEPARATOR);
    let mut segments: Vec<KaniFuriganaSegment> = Vec::new();
    let mut plain = String::new();
    for c in text.chars() {
        if kani_is_kanji(c) {
            let Some(reading) = readings.next() else {
                return Vec::new();
            };
            if !plain.is_empty() {
                segments.push(KaniFuriganaSegment {
                    text: std::mem::take(&mut plain),
                    reading: None,
                });
            }
            segments.push(KaniFuriganaSegment {
                text: c.to_string(),
                reading: Some(reading.to_string()),
            });
        } else {
            plain.push(c);
        }
    }
    if readings.next().is_some() {
        return Vec::new();
    }
    if !plain.is_empty() {
        segments.push(KaniFuriganaSegment {
            text: plain,
            reading: None,
        });
    }
    segments
}

/// Headword furigana of a form: its first stored alignment, the one for
/// the paired kana.
pub fn kani_furigana_segments(text: &str, stored: &str) -> Vec<KaniFuriganaSegment> {
    match kani_furigana_pairs(stored).first() {
        Some((_, readings)) => kani_decode_readings(text, readings),
        None => Vec::new(),
    }
}

/// Readings a numeral kanji takes inside a number, longest first so a
/// greedy left-to-right split prefers じゅう over じゅっ only when the
/// kana says so.
fn numeral_readings(c: char) -> &'static [&'static str] {
    match c {
        '〇' | '零' => &["ぜろ", "れい", "まる"],
        '一' | '壱' => &["いち", "いっ", "ひと", "ひ"],
        '二' | '弐' => &["ふた", "に", "ふ"],
        '三' | '参' => &["さん", "みっ", "み"],
        '四' | '肆' => &["よん", "よっ", "し", "よ"],
        '五' | '伍' => &["いつ", "ご"],
        '六' | '陸' => &["ろく", "ろっ", "むっ", "む"],
        '七' | '漆' => &["なな", "しち"],
        '八' | '捌' => &["はち", "はっ", "やっ", "や"],
        '九' | '玖' => &["きゅう", "ここの", "く"],
        '十' | '拾' => &["じゅう", "じゅっ", "じっ", "とお", "と"],
        '百' => &["ひゃく", "びゃく", "ぴゃく"],
        '千' => &["せん", "ぜん"],
        '万' => &["まん", "ばん"],
        '億' => &["おく"],
        '兆' => &["ちょう"],
        '数' => &["すう"],
        '何' => &["なん"],
        _ => &[],
    }
}

/// Split a number written with numeral kanji and literal kana (三つ,
/// 十八) against its kana: one reading per numeral, greedily left to
/// right from [`numeral_readings`], kana matched literally. `None` unless
/// every kanji is a numeral and the kana is consumed exactly.
pub fn kani_numeral_segments(text: &str, kana: &str) -> Option<Vec<KaniFuriganaSegment>> {
    let mut rest = kana;
    let mut segments: Vec<KaniFuriganaSegment> = Vec::new();
    for c in text.chars() {
        if !kani_is_kanji(c) {
            rest = rest.strip_prefix(c)?;
            match segments.last_mut() {
                Some(last) if last.reading.is_none() => last.text.push(c),
                _ => segments.push(KaniFuriganaSegment {
                    text: c.to_string(),
                    reading: None,
                }),
            }
            continue;
        }
        let readings = numeral_readings(c);
        if readings.is_empty() {
            return None;
        }
        let reading = readings.iter().find(|reading| rest.starts_with(*reading))?;
        rest = &rest[reading.len()..];
        segments.push(KaniFuriganaSegment {
            text: c.to_string(),
            reading: Some(reading.to_string()),
        });
    }
    rest.is_empty().then_some(segments)
}

/// The run of text beside a counter form, with its kana: kana-only text
/// must equal the kana and stays text-only; a number splits per numeral;
/// any other all-kanji run becomes one grouped segment. `None` when the
/// run is mixed and fits none of those.
fn run_segments(text: &str, kana: &str) -> Option<Vec<KaniFuriganaSegment>> {
    if !text.chars().any(kani_is_kanji) {
        return (text == kana).then(|| {
            vec![KaniFuriganaSegment {
                text: text.to_string(),
                reading: None,
            }]
        });
    }
    if let Some(segments) = kani_numeral_segments(text, kana) {
        return Some(segments);
    }
    text.chars().all(kani_is_kanji).then(|| {
        vec![KaniFuriganaSegment {
            text: text.to_string(),
            reading: Some(kana.to_string()),
        }]
    })
}

/// The kana a stretch of text implies under one alignment: readings for
/// kanji, the characters themselves otherwise. `None` when the readings
/// run out.
fn implied_kana<'a>(chars: &[char], readings: &mut impl Iterator<Item = &'a str>) -> Option<String> {
    let mut implied = String::new();
    for &c in chars {
        if kani_is_kanji(c) {
            implied.push_str(readings.next()?);
        } else {
            implied.push(c);
        }
    }
    Some(implied)
}

/// Furigana for a token from its entry's kanji forms, each given as
/// `(form text, stored record)` in entry order, tried in this order:
///
/// 1. The token is a form and its kana has a stored alignment: decode it.
/// 2. Conjugation: a form sharing the token's kanji, whose readings for
///    the shared prefix are a prefix of the token's kana; the rest of the
///    token is a text-only tail. A token written without okurigana, 割引
///    read わりびき against 割引く, has no tail, and the leftover kana
///    extends the last kanji's reading. Every form and every stored kana
///    is a candidate, largest shared prefix first.
/// 3. Changed stem reading, as in 来た against 来る: a token with a single
///    kanji takes the kana minus its surrounding literal kana.
/// 4. Counter: a form inside the token between kanji runs (三冊 against
///    冊, 十年間 against 年). The form's readings apply where its kana
///    occurs in the token's kana, allowing the form's first mora to be
///    voiced. A kanji run before or after it is split per numeral by
///    [`kani_numeral_segments`] when it is a number, else it becomes one
///    grouped ruby segment.
///
/// Anything else yields no furigana rather than a guess.
pub fn kani_token_furigana(
    token_text: &str,
    token_kana: &str,
    forms: &[(&str, &str)],
) -> Vec<KaniFuriganaSegment> {
    let token_chars: Vec<char> = token_text.chars().collect();
    if !token_chars.iter().copied().any(kani_is_kanji) {
        return Vec::new();
    }

    // 1. Exact form and kana.
    for (form_text, stored) in forms {
        if *form_text != token_text {
            continue;
        }
        for (kana, readings) in kani_furigana_pairs(stored) {
            if kana == token_kana {
                let segments = kani_decode_readings(form_text, readings);
                if !segments.is_empty() {
                    return segments;
                }
            }
        }
    }

    // 2. Conjugation from a base form.
    let mut candidates: Vec<(usize, &str)> = Vec::new();
    for (form_text, stored) in forms {
        let form_chars: Vec<char> = form_text.chars().collect();
        let shared = token_chars
            .iter()
            .zip(form_chars.iter())
            .take_while(|(a, b)| a == b)
            .count();
        let covers_token = token_chars[shared..].iter().copied().all(|c| !kani_is_kanji(c));
        let covers_form = form_chars[shared..].iter().copied().all(|c| !kani_is_kanji(c));
        if shared == 0 || !covers_token || !covers_form {
            continue;
        }
        for (_, readings) in kani_furigana_pairs(stored) {
            candidates.push((shared, readings));
        }
    }
    candidates.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
    for (shared, readings) in &candidates {
        let mut reading_iter = readings.split(KANI_FURIGANA_SEPARATOR);
        let Some(implied) = implied_kana(&token_chars[..*shared], &mut reading_iter) else {
            continue;
        };
        let tail: String = token_chars[*shared..].iter().collect();
        let Some(remainder) = token_kana.strip_prefix(implied.as_str()) else {
            continue;
        };
        let prefix_ends_in_kanji = token_chars[..*shared].last().copied().is_some_and(kani_is_kanji);
        let okurigana_dropped = tail.is_empty() && !remainder.is_empty() && prefix_ends_in_kanji;
        if remainder != tail && !okurigana_dropped {
            continue;
        }
        let prefix_text: String = token_chars[..*shared].iter().collect();
        let mut segments = kani_decode_readings(&prefix_text, readings);
        if segments.is_empty() {
            continue;
        }
        if okurigana_dropped {
            if let Some(reading) = segments.last_mut().and_then(|last| last.reading.as_mut()) {
                reading.push_str(remainder);
            }
        }
        if !tail.is_empty() {
            match segments.last_mut() {
                Some(last) if last.reading.is_none() => last.text.push_str(&tail),
                _ => segments.push(KaniFuriganaSegment {
                    text: tail,
                    reading: None,
                }),
            }
        }
        return segments;
    }

    // 3. Single-kanji stem whose reading changed under conjugation.
    let kanji_positions: Vec<usize> = token_chars
        .iter()
        .enumerate()
        .filter(|(_, c)| kani_is_kanji(**c))
        .map(|(position, _)| position)
        .collect();
    if let [position] = kanji_positions.as_slice() {
        if !candidates.is_empty() {
            let before: String = token_chars[..*position].iter().collect();
            let after: String = token_chars[position + 1..].iter().collect();
            if let Some(reading) = token_kana
                .strip_prefix(before.as_str())
                .and_then(|rest| rest.strip_suffix(after.as_str()))
                .filter(|reading| !reading.is_empty())
            {
                let mut segments: Vec<KaniFuriganaSegment> = Vec::new();
                if !before.is_empty() {
                    segments.push(KaniFuriganaSegment {
                        text: before,
                        reading: None,
                    });
                }
                segments.push(KaniFuriganaSegment {
                    text: token_chars[*position].to_string(),
                    reading: Some(reading.to_string()),
                });
                if !after.is_empty() {
                    segments.push(KaniFuriganaSegment {
                        text: after,
                        reading: None,
                    });
                }
                return segments;
            }
        }
    }

    // 4. Counter: a whole form between kanji runs.
    for (form_text, stored) in forms {
        let Some(at) = token_text.find(form_text) else {
            continue;
        };
        let prefix_text = &token_text[..at];
        let suffix_text = &token_text[at + form_text.len()..];
        if prefix_text.is_empty() && suffix_text.is_empty() {
            continue;
        }
        let form_chars: Vec<char> = form_text.chars().collect();
        let form_has_kanji = form_chars.iter().copied().any(kani_is_kanji);
        // A kana-only form (キロ, つ) reads as itself and carries no readings.
        let alignments: Vec<&str> = if form_has_kanji {
            kani_furigana_pairs(stored).into_iter().map(|(_, readings)| readings).collect()
        } else {
            vec![""]
        };
        for readings in alignments {
            let mut reading_iter = readings.split(KANI_FURIGANA_SEPARATOR);
            let Some(implied) = implied_kana(&form_chars, &mut reading_iter) else {
                continue;
            };
            let mut variants: Vec<(String, Option<Voicing>)> = vec![(implied.clone(), None)];
            if form_chars.first().copied().is_some_and(kani_is_kanji) {
                for voicing in [Voicing::Dakuten, Voicing::Handakuten] {
                    let mut voiced = implied.clone();
                    rendaku(&mut voiced, voicing);
                    if voiced != implied {
                        variants.push((voiced, Some(voicing)));
                    }
                }
            }
            for (form_kana, voicing) in variants {
                let Some(found) = token_kana.match_indices(form_kana.as_str()).find(|(offset, _)| {
                    let prefix_kana = &token_kana[..*offset];
                    let suffix_kana = &token_kana[offset + form_kana.len()..];
                    prefix_kana.is_empty() == prefix_text.is_empty()
                        && suffix_kana.is_empty() == suffix_text.is_empty()
                }) else {
                    continue;
                };
                let (offset, _) = found;
                let prefix_kana = &token_kana[..offset];
                let suffix_kana = &token_kana[offset + form_kana.len()..];
                let mut segments = if form_has_kanji {
                    kani_decode_readings(form_text, readings)
                } else {
                    vec![KaniFuriganaSegment {
                        text: form_text.to_string(),
                        reading: None,
                    }]
                };
                if segments.is_empty() {
                    continue;
                }
                if let Some(voicing) = voicing {
                    if let Some(reading) = segments[0].reading.as_mut() {
                        rendaku(reading, voicing);
                    }
                }
                let prefix_segments = if prefix_text.is_empty() {
                    Some(Vec::new())
                } else {
                    run_segments(prefix_text, prefix_kana)
                };
                let suffix_segments = if suffix_text.is_empty() {
                    Some(Vec::new())
                } else {
                    run_segments(suffix_text, suffix_kana)
                };
                let (Some(mut with_prefix), Some(suffix_segments)) = (prefix_segments, suffix_segments) else {
                    continue;
                };
                with_prefix.append(&mut segments);
                with_prefix.extend(suffix_segments);
                return with_prefix;
            }
        }
    }

    Vec::new()
}

#[cfg(test)]
mod tests;
