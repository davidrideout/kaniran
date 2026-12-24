//! Not in ichiran. A longer word followed by one kanji can cut a common
//! two-kanji word in two: 経済学 + 科 cuts 学科, 西宮市 + 民 cuts 市民.
//! kaniran drops the one-kanji word there, so the path search takes 経済 +
//! 学科.

use crate::characters::kani_char_kinds::kani_is_numeral;
use crate::dict::path::SegmentList;
use crate::kanji::kani_furigana::kani_is_kanji;

/// Drops the segment list of one kanji at (k, k+1) when
///
/// - the kanji before it and the kanji itself are a word (k-1, k+1) for
///   which `is_common` holds,
/// - a word of three or more characters ends at k (s, k), and the text from
///   s to k-1 is a word too, so s..k-1 + k-1..k+1 can replace s..k + k..k+1
///   (経済 + 学科 for 経済学 + 科; a one-kanji head as in 冷 + 戦中 for 冷戦 +
///   中 is not enough),
/// - the character at k-2 is no digit or numeral kanji (1990年頃 and
///   1980年代 belong to the number rules),
/// - the kanji is none of [`KANI_WHOLE_NOUN_SUFFIXES`],
/// - `keeps_word` is false for the list.
///
/// `lists` are the scored segment lists of the chunk `text`.
pub fn kani_keep_two_kanji_words_whole(
    text: &str,
    lists: &mut Vec<SegmentList>,
    keeps_word: impl Fn(&SegmentList) -> bool,
    is_common: impl Fn(&SegmentList) -> bool,
) {
    let characters: Vec<char> = text.chars().collect();
    let spans: Vec<(usize, usize)> = lists.iter().map(|list| (list.start, list.end)).collect();
    let common_spans: Vec<(usize, usize)> = lists
        .iter()
        .filter(|list| list.end == list.start + 2 && is_common(list))
        .map(|list| (list.start, list.end))
        .collect();
    let kanji_at = |index: usize| characters.get(index).copied().is_some_and(kani_is_kanji);
    let cuts_two_kanji_word = |list: &SegmentList| {
        let (start, end) = (list.start, list.end);
        end == start + 1
            && start >= 3
            && kanji_at(start)
            && kanji_at(start - 1)
            && !kani_is_numeral(characters[start - 2])
            && !KANI_WHOLE_NOUN_SUFFIXES.contains(&characters[start])
            && common_spans.contains(&(start - 1, end))
            && (0..start - 2).any(|head| spans.contains(&(head, start)) && spans.contains(&(head, start - 1)))
            && !keeps_word(list)
    };
    let dropped: Vec<(usize, usize)> = lists
        .iter()
        .filter(|list| cuts_two_kanji_word(list))
        .map(|list| (list.start, list.end))
        .collect();
    if dropped.is_empty() {
        return;
    }
    lists.retain(|list| !dropped.contains(&(list.start, list.end)));
}

/// Suffixes that attach to the whole noun before them: 叙事詩 + 的 (not
/// 叙事 + 詩的), 地下鉄 + 線, 共和国 + 軍, 海水浴 + 客, 本塁打 + 数.
const KANI_WHOLE_NOUN_SUFFIXES: &[char] = &['的', '性', '化', '用', '式', '線', '軍', '岸', '客', '数', '型'];

#[cfg(test)]
mod tests {
    use super::*;

    /// The spans left after the rule, for a chunk whose words are at
    /// `spans`; `suffix_spans` are lists holding a kanji suffix entry,
    /// `rare_spans` lists whose words carry no common mark.
    fn kept_with(
        text: &str,
        spans: &[(usize, usize)],
        suffix_spans: &[(usize, usize)],
        rare_spans: &[(usize, usize)],
    ) -> Vec<(usize, usize)> {
        let mut lists: Vec<SegmentList> = spans
            .iter()
            .map(|&(start, end)| SegmentList { segments: Vec::new(), start, end, top: None, matches: 0 })
            .collect();
        kani_keep_two_kanji_words_whole(
            text,
            &mut lists,
            |list| suffix_spans.contains(&(list.start, list.end)),
            |list| !rare_spans.contains(&(list.start, list.end)),
        );
        lists.iter().map(|list| (list.start, list.end)).collect()
    }

    /// [`kept_with`], every word common.
    fn kept(text: &str, spans: &[(usize, usize)], suffix_spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
        kept_with(text, spans, suffix_spans, &[])
    }

    #[test]
    fn one_kanji_cutting_a_two_kanji_word_is_dropped() {
        // 経済 0-2, 経済学 0-3, 学 2-3, 学科 2-4, 科 3-4, を 4-5
        assert_eq!(
            kept("経済学科を", &[(0, 2), (0, 3), (2, 3), (2, 4), (3, 4), (4, 5)], &[]),
            vec![(0, 2), (0, 3), (2, 3), (2, 4), (4, 5)]
        );
        // 西宮 0-2, 西宮市 0-3, 市民 2-4, 民 3-4, が 4-5
        assert_eq!(
            kept("西宮市民が", &[(0, 2), (0, 3), (2, 4), (3, 4), (4, 5)], &[]),
            vec![(0, 2), (0, 3), (2, 4), (4, 5)]
        );
    }

    #[test]
    fn one_kanji_after_a_one_kanji_head_stays() {
        // 冷 0-1, 冷戦 0-2, 戦中 1-3, 中 2-3: 冷 + 戦中 is no better
        assert_eq!(
            kept("冷戦中", &[(0, 1), (0, 2), (1, 3), (2, 3)], &[]),
            vec![(0, 1), (0, 2), (1, 3), (2, 3)]
        );
    }

    #[test]
    fn one_kanji_stays_after_a_number_or_beside_a_rare_word() {
        // 1990 0-4, 1990年 0-5, 年頃 4-6, 頃 5-6
        assert_eq!(
            kept("1990年頃", &[(0, 4), (0, 5), (4, 6), (5, 6)], &[]),
            vec![(0, 4), (0, 5), (4, 6), (5, 6)]
        );
        // 二千 0-2, 二千年 0-3, 年代 2-4, 代 3-4
        assert_eq!(
            kept("二千年代", &[(0, 2), (0, 3), (2, 4), (3, 4)], &[]),
            vec![(0, 2), (0, 3), (2, 4), (3, 4)]
        );
        // 品等 (2-4) has no common mark
        assert_eq!(
            kept_with("医療品等", &[(0, 2), (0, 3), (2, 4), (3, 4)], &[], &[(2, 4)]),
            vec![(0, 2), (0, 3), (2, 4), (3, 4)]
        );
    }

    #[test]
    fn suffixes_of_the_whole_noun_stay() {
        // 叙事 0-2, 叙事詩 0-3, 詩的 2-4, 的 3-4
        assert_eq!(
            kept("叙事詩的", &[(0, 2), (0, 3), (2, 4), (3, 4)], &[]),
            vec![(0, 2), (0, 3), (2, 4), (3, 4)]
        );
        // 地下 0-2, 地下鉄 0-3, 鉄線 2-4, 線 3-4
        assert_eq!(
            kept("地下鉄線", &[(0, 2), (0, 3), (2, 4), (3, 4)], &[]),
            vec![(0, 2), (0, 3), (2, 4), (3, 4)]
        );
    }

    #[test]
    fn one_kanji_stays_without_the_other_split() {
        // no word 経済 (0-2): 経済学 + 科 has no replacement
        assert_eq!(
            kept("経済学科", &[(0, 3), (2, 4), (3, 4)], &[]),
            vec![(0, 3), (2, 4), (3, 4)]
        );
        // no word 学科 (2-4)
        assert_eq!(
            kept("経済学科", &[(0, 2), (0, 3), (3, 4)], &[]),
            vec![(0, 2), (0, 3), (3, 4)]
        );
        // only a one-character word ends before 科: 学 + 科
        assert_eq!(kept("学科", &[(0, 1), (0, 2), (1, 2)], &[]), vec![(0, 1), (0, 2), (1, 2)]);
    }

    #[test]
    fn suffix_entries_hiragana_and_longer_words_stay() {
        // 上 (じょう) is a kanji suffix entry
        assert_eq!(
            kept("日本史上", &[(0, 2), (0, 3), (2, 4), (3, 4)], &[(3, 4)]),
            vec![(0, 2), (0, 3), (2, 4), (3, 4)]
        );
        // the character before is no kanji
        assert_eq!(
            kept("見る科", &[(0, 1), (0, 2), (1, 3), (2, 3)], &[]),
            vec![(0, 1), (0, 2), (1, 3), (2, 3)]
        );
        // only one-character lists are dropped
        assert_eq!(
            kept("経済学科目", &[(0, 2), (0, 3), (2, 4), (3, 5)], &[]),
            vec![(0, 2), (0, 3), (2, 4), (3, 5)]
        );
    }
}
