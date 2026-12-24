//! Not in ichiran. Points added to a word's score for a few spellings that
//! lose to another reading or cut by a small margin. Off under the
//! `match_ichiran` setting.

use crate::characters::kani_char_kinds::kani_is_hiragana;
use crate::dict::scoring::score::Segment;

/// Hiragana words that lose to two shorter words, the points each gets, and
/// the characters before it that take the points away:
///
/// - もと (も + と), not after か: 負けるかもと is かも + と
/// - わが (わ + が), とおり (と + おり), よい (よ + いか)
/// - ないし (ない + し), not after hiragana: 1604年ないし1605年, but
///   時間もないし is ない + し
const KANI_KANA_WORD_BONUSES: &[(&str, i32, Option<fn(char) -> bool>)] = &[
    ("もと", 8, Some(|before| before == 'か')),
    ("わが", 20, None),
    ("とおり", 35, None),
    ("よい", 5, None),
    ("ないし", 25, Some(kani_is_hiragana)),
];

/// 土 (ど) "Saturday", and the points it gets as a whole chunk: (土), 土・日.
const KANI_SATURDAY_SEQ: i32 = 2248580;
const KANI_SATURDAY_BONUS: i32 = 30;

/// The points added to the score of `segment`, a word of the chunk
/// `characters`; 0 for most words.
pub(crate) fn kani_word_bonus(characters: &[char], segment: &Segment) -> i32 {
    if characters == ['土'] {
        let is_saturday = segment.info.as_ref().is_some_and(|info| info.seq_set.contains(&KANI_SATURDAY_SEQ));
        return if is_saturday { KANI_SATURDAY_BONUS } else { 0 };
    }
    kani_kana_word_bonus(characters, segment.start, segment.end)
}

/// The points of [`KANI_KANA_WORD_BONUSES`] for the word over
/// `characters[start..end]`.
fn kani_kana_word_bonus(characters: &[char], start: usize, end: usize) -> i32 {
    let word = &characters[start..end];
    let before = start.checked_sub(1).map(|index| characters[index]);
    KANI_KANA_WORD_BONUSES
        .iter()
        .find(|(text, _points, _blocks)| text.chars().eq(word.iter().copied()))
        .filter(|(_text, _points, blocks)| !before.zip(*blocks).is_some_and(|(character, blocks)| blocks(character)))
        .map_or(0, |(_text, points, _blocks)| *points)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The points of `word`, at its first place in `chunk`.
    fn points(chunk: &str, word: &str) -> i32 {
        let start = chunk[..chunk.find(word).expect("word in chunk")].chars().count();
        let characters: Vec<char> = chunk.chars().collect();
        kani_kana_word_bonus(&characters, start, start + word.chars().count())
    }

    #[test]
    fn listed_hiragana_words_get_points() {
        for (chunk, word, expected) in [
            ("もとの場所に戻して下さい", "もと", 8),
            ("またわが許から慈愛と清純な心を授けた", "わが", 20),
            ("お前は思ったとおりだ", "とおり", 35),
            ("彼は何を答えてよいか考えた", "よい", 5),
            ("またはないし", "または", 0),
            ("お前は思ったとおりだ", "思った", 0),
        ] {
            assert_eq!(points(chunk, word), expected, "{word} in {chunk}");
        }
    }

    #[test]
    fn the_character_before_can_take_the_points_away() {
        for (chunk, word, expected) in [
            ("協力要請をするかもと言ったね", "もと", 0),
            ("アフガン公共事業庁の監督のもと", "もと", 8),
            ("1604年ないし1605年", "ないし", 25),
            ("無料のところが少なくないし", "ないし", 0),
        ] {
            assert_eq!(points(chunk, word), expected, "{word} in {chunk}");
        }
    }
}
