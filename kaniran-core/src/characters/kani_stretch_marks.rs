//! Not in ichiran, which reads ～ and 〜 as punctuation, so a word stretched
//! with them is cut in two: た～んと is た + ～ + んと, いただきま～す is
//! いただき + ま + ～ + す. kaniran writes such a mark as ー when it stretches
//! a kana, one character for one, so positions in the text do not move.
//! After a longer katakana word the mark is left alone: there it separates
//! two names (リエージュ〜バストーニュ, パストラール〜カタストロフ). So is a mark
//! after a small vowel, which ends a drawn-out word (いいなぁ〜って,
//! やったぁ〜と).

use std::borrow::Cow;

/// Full-width tilde, wave dash, ASCII tilde.
const KANI_STRETCH_MARKS: [char; 3] = ['～', '〜', '~'];

fn kani_is_stretch_mark(character: char) -> bool {
    KANI_STRETCH_MARKS.contains(&character)
}

/// Longest katakana run before a mark that still counts as stretched:
/// ガ~ン, シリ〜ズ; not ルームス〜エルトン.
const KANI_MAX_STRETCHED_KATAKANA: usize = 2;

fn kani_is_hiragana(character: char) -> bool {
    ('ぁ'..='ゖ').contains(&character)
}

fn kani_is_katakana(character: char) -> bool {
    ('ァ'..='ヺ').contains(&character) || character == 'ー'
}

/// Small hiragana vowels: なぁ, ねぇ, もぅ.
const KANI_SMALL_VOWELS: [char; 5] = ['ぁ', 'ぃ', 'ぅ', 'ぇ', 'ぉ'];

/// True when the mark run starting at `run_start` stretches the kana before
/// it: a hiragana character other than a small vowel, or a katakana run of
/// at most [`KANI_MAX_STRETCHED_KATAKANA`] characters.
fn kani_stretches_kana_before(characters: &[char], run_start: usize) -> bool {
    let Some(&before) = run_start.checked_sub(1).map(|index| &characters[index]) else {
        return false;
    };
    if kani_is_hiragana(before) {
        return !KANI_SMALL_VOWELS.contains(&before);
    }
    let katakana_run = characters[..run_start]
        .iter()
        .rev()
        .take_while(|&&character| kani_is_katakana(character))
        .count();
    katakana_run > 0 && katakana_run <= KANI_MAX_STRETCHED_KATAKANA
}

/// `text` with every run of ～, 〜 or ~ written as ー where it stretches the
/// kana before it and a kana follows:
///
/// - た～んと → たーんと, でした〜という → でしたーという, ガ~ン → ガーン,
///   そ～～だ → そーーだ
/// - unchanged: よ～ (nothing after it), 10～20, 東京～大阪, ♪～,
///   リエージュ〜バストーニュ
pub fn kani_join_stretch_marks(text: &str) -> Cow<'_, str> {
    if !text.chars().any(kani_is_stretch_mark) {
        return Cow::Borrowed(text);
    }
    let characters: Vec<char> = text.chars().collect();
    let mut joined = characters.clone();
    let mut position = 0;
    while position < characters.len() {
        if !kani_is_stretch_mark(characters[position]) {
            position += 1;
            continue;
        }
        let run_start = position;
        while position < characters.len() && kani_is_stretch_mark(characters[position]) {
            position += 1;
        }
        let kana_after = characters
            .get(position)
            .is_some_and(|&next| kani_is_hiragana(next) || kani_is_katakana(next));
        if kana_after && kani_stretches_kana_before(&characters, run_start) {
            joined[run_start..position].fill('ー');
        }
    }
    Cow::Owned(joined.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_between_hiragana_becomes_a_long_vowel_mark() {
        assert_eq!(kani_join_stretch_marks("はいはい た～んとおあがり"), "はいはい たーんとおあがり");
        assert_eq!(kani_join_stretch_marks("それじゃあ いただきま～す！"), "それじゃあ いただきまーす！");
    }

    #[test]
    fn every_kind_of_mark_is_joined() {
        assert_eq!(kani_join_stretch_marks("ちょ〜だい"), "ちょーだい");
        assert_eq!(kani_join_stretch_marks("ちょ~だい"), "ちょーだい");
    }

    #[test]
    fn mark_after_a_short_katakana_run_is_joined() {
        assert_eq!(kani_join_stretch_marks("ラ～メン食べたい"), "ラーメン食べたい");
        assert_eq!(kani_join_stretch_marks("ガ~ンって感じですよね"), "ガーンって感じですよね");
        assert_eq!(kani_join_stretch_marks("知らなかったシリ〜ズ"), "知らなかったシリーズ");
        assert_eq!(kani_join_stretch_marks("カーネーキーさ～ん"), "カーネーキーさーん");
    }

    #[test]
    fn mark_after_a_longer_katakana_word_is_left_alone() {
        assert_eq!(kani_join_stretch_marks("リエージュ〜バストーニュ"), "リエージュ〜バストーニュ");
        assert_eq!(kani_join_stretch_marks("パストラール〜カタストロフ"), "パストラール〜カタストロフ");
        assert_eq!(kani_join_stretch_marks("アップ〜ロング"), "アップ〜ロング");
    }

    #[test]
    fn mark_at_the_end_of_a_word_before_the_next_word_is_joined() {
        assert_eq!(
            kani_join_stretch_marks("ひとりでした〜という話"),
            "ひとりでしたーという話"
        );
    }

    #[test]
    fn a_run_of_marks_keeps_its_length() {
        assert_eq!(kani_join_stretch_marks("そ～～だね"), "そーーだね");
    }

    #[test]
    fn mark_with_no_kana_after_it_is_left_alone() {
        assert_eq!(kani_join_stretch_marks("おいしいよ～"), "おいしいよ～");
        assert_eq!(kani_join_stretch_marks("ふ～ん、そう～。"), "ふーん、そう～。");
    }

    #[test]
    fn mark_after_a_small_vowel_is_left_alone() {
        assert_eq!(
            kani_join_stretch_marks("かっこいいなぁ〜って、憧れたものでした。"),
            "かっこいいなぁ〜って、憧れたものでした。"
        );
        assert_eq!(kani_join_stretch_marks("やったぁ〜と心の中で"), "やったぁ〜と心の中で");
    }

    #[test]
    fn mark_after_a_small_ya_yu_yo_is_joined() {
        assert_eq!(kani_join_stretch_marks("ちょ〜だい"), "ちょーだい");
        assert_eq!(kani_join_stretch_marks("びみょ~ですよ"), "びみょーですよ");
    }

    #[test]
    fn mark_next_to_anything_but_kana_is_left_alone() {
        assert_eq!(kani_join_stretch_marks("10～20"), "10～20");
        assert_eq!(kani_join_stretch_marks("東京～大阪"), "東京～大阪");
        assert_eq!(kani_join_stretch_marks("ちょ～大事"), "ちょ～大事");
        assert_eq!(kani_join_stretch_marks("♪～"), "♪～");
        assert_eq!(kani_join_stretch_marks("～です"), "～です");
    }

    #[test]
    fn text_without_a_mark_is_borrowed() {
        assert!(matches!(kani_join_stretch_marks("ぜんぶ あなたのものよ"), Cow::Borrowed(_)));
    }

    #[test]
    fn character_count_never_changes() {
        for text in ["た～んと", "そ～～だね", "10～20", "あ～あ 気分わりい", "～"] {
            assert_eq!(kani_join_stretch_marks(text).chars().count(), text.chars().count(), "{text}");
        }
    }
}
