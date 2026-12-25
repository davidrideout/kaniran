//! Not in ichiran. A word that takes the counter of the number written
//! before it is dropped from the words found for a chunk, so the path search
//! keeps the counter with its number: 1日中 is 1日 + 中, not 1 + 日中
//! "daytime"; 8月末 is 8月 + 末, not 8 + 月末 (げつまつ); 1980年代 is 1980 +
//! 年代, not 1980年 + 代. Off under the `match_ichiran` setting.

use crate::characters::kani_char_kinds::kani_is_digit;
use crate::dict::word_info::{WordInfo, WordInfoKana, WordInfoSeq};

/// Words that never follow a number written in digits: the number's counter
/// (日, 月, 年, 人, 分, 本) followed by a word or ending. 年ぶり, 歳未満,
/// 階建て, 本塁打, 分子, 回線, 回生 and 時代 are whole words after a number
/// (4年ぶり, K-1時代) and are not listed.
const KANI_WORDS_TAKING_THE_COUNTER: &[&str] = &[
    // 8月末, 9月初め, 6月半ば
    "月末", "月初め", "月半ば",
    // 1日中, 22日付, 22日付け, 22日夜, 1日当たり, 1日あたり
    "日中", "日付", "日付け", "日夜", "日当たり", "日あたり",
    // 7年に一度, 5年頃
    "年に一度", "年頃",
    // 3人の子, 1人当たり, 1人あたり (ひとりあたり)
    "人の子", "人当たり", "人あたり",
    // 2分だけ, 2本分
    "分だけ", "本分",
];

/// Words that never follow a number and its counter: (counter, word).
/// 1980年代 is 1980 + 年代, and 代 also starts 代作 in 1990年代作品 and 代打ち in
/// 1960年代打ち上げ; 7月初めに is 初め + に, not 初めに "first of all"; 1日中でも
/// is 中 + でも, not 中でも "among".
const KANI_WORDS_AFTER_A_COUNTER: &[(char, &str)] = &[
    ('年', "代"),
    ('年', "代作"),
    ('年', "代打ち"),
    ('月', "初めに"),
    ('日', "中でも"),
];

/// False when the word at `start..end` of the chunk `characters` does not
/// fit after the number before it: it is one of
/// [`KANI_WORDS_TAKING_THE_COUNTER`] right after a digit, or one of
/// [`KANI_WORDS_AFTER_A_COUNTER`] right after a digit and its counter.
pub fn kani_word_fits_after_number(characters: &[char], start: usize, end: usize) -> bool {
    if start == 0 || end > characters.len() || start >= end {
        return true;
    }
    let digit_before = |distance: usize| start >= distance && kani_is_digit(characters[start - distance]);
    if !digit_before(1) && !digit_before(2) {
        return true;
    }
    let word: String = characters[start..end].iter().collect();
    if kani_is_digit(characters[start - 1]) && KANI_WORDS_TAKING_THE_COUNTER.contains(&word.as_str()) {
        return false;
    }
    let after_counter = start >= 2 && kani_is_digit(characters[start - 2]);
    !(after_counter
        && KANI_WORDS_AFTER_A_COUNTER
            .iter()
            .any(|(counter, listed)| characters[start - 1] == *counter && word == *listed))
}

/// The reading `word` takes after the counter word `previous`, when the
/// counter decides it: 中 after 1日 or 1年 is じゅう (1日中 いちにちじゅう,
/// 1年中 いちねんじゅう); 付 after a day of the month is づけ (22日付
/// にじゅうににちづけ). None when the counter does not decide it.
pub fn kani_reading_after_counter(previous: &str, word: &str) -> Option<&'static str> {
    let previous_characters: Vec<char> = previous.chars().collect();
    let [.., last_digit, counter] = previous_characters.as_slice() else { return None };
    if !kani_is_digit(*last_digit) {
        return None;
    }
    let one = previous_characters.len() == 2 && matches!(last_digit, '1' | '１');
    match (word, counter) {
        ("中", '日' | '年') if one => Some("じゅう"),
        ("付", '日') => Some("づけ"),
        _ => None,
    }
}

/// Puts the reading [`kani_reading_after_counter`] gives first, in every
/// word of a chunk that is shown with more than one entry: 1日 + 中
/// (じゅう/ちゅう).
pub fn kani_order_readings_after_counter(words: &mut [WordInfo]) {
    for index in 1..words.len() {
        if !words[index].alternative {
            continue;
        }
        if let Some(reading) = kani_reading_after_counter(&words[index - 1].text, &words[index].text) {
            kani_put_reading_first(&mut words[index], reading);
        }
    }
}

/// Moves the first component read `reading` to the front of `word`, with its
/// entry id and its kana.
fn kani_put_reading_first(word: &mut WordInfo, reading: &str) {
    let is_reading = |kana: &Option<WordInfoKana>| matches!(kana, Some(WordInfoKana::Single(text)) if text == reading);
    let Some(position) = word.components.iter().position(|component| is_reading(&component.kana)) else {
        return;
    };
    word.components[..=position].rotate_right(1);
    if let Some(WordInfoSeq::Multi(seqs)) = &mut word.seq {
        if position < seqs.len() {
            seqs[..=position].rotate_right(1);
        }
    }
    if let Some(WordInfoKana::Multi(kanas)) = &mut word.kana {
        if let Some(kana_position) = kanas.iter().position(is_reading) {
            kanas[..=kana_position].rotate_right(1);
        }
    }
}

#[cfg(test)]
mod tests;
