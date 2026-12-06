//! Not in ichiran, where a katakana compound without a "common" mark can
//! lose to two common words that happen to spell it: コントローラ becomes
//! コント "short story" + ローラ "roller", フロントデスク becomes フロント +
//! デスク, ハイテンション becomes ハイ + テンション.

use crate::characters::char_class::{consecutive_char_groups, CharClass};
use crate::dict::path::SegmentList;

/// The (start, end) of every katakana run of `text`, two characters or
/// longer, that has a segment list of its own among `spans`.
fn whole_word_runs(text: &str, spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let length = text.chars().count();
    consecutive_char_groups(CharClass::Katakana, text, 0, length)
        .into_iter()
        .filter(|run| run.1 - run.0 >= 2 && spans.contains(run))
        .collect()
}

/// True when the span takes in part of the run and not all of it.
fn covers_part_of(span: (usize, usize), run: (usize, usize)) -> bool {
    span.0 < run.1 && span.1 > run.0 && !(span.0 <= run.0 && span.1 >= run.1)
}

/// Drops every segment list that covers only part of a katakana run when
/// the run as a whole has a segment list of its own. `lists` are the
/// scored segment lists of the chunk `text`.
pub fn kani_keep_katakana_words_whole(text: &str, lists: &mut Vec<SegmentList>) {
    if lists.is_empty() {
        return;
    }
    let spans: Vec<(usize, usize)> = lists.iter().map(|list| (list.start, list.end)).collect();
    let runs = whole_word_runs(text, &spans);
    if runs.is_empty() {
        return;
    }
    lists.retain(|list| !runs.iter().any(|&run| covers_part_of((list.start, list.end), run)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spans left after the rule, for a chunk whose words are at
    /// `spans`.
    fn kept(text: &str, spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let mut lists: Vec<SegmentList> = spans
            .iter()
            .map(|&(start, end)| SegmentList { segments: Vec::new(), start, end, top: None, matches: 0 })
            .collect();
        kani_keep_katakana_words_whole(text, &mut lists);
        lists.iter().map(|list| (list.start, list.end)).collect()
    }

    #[test]
    fn words_inside_a_run_that_is_a_word_are_dropped() {
        // コント 0-3, ローラ 3-6, コントローラ 0-6, は 6-7
        assert_eq!(
            kept("コントローラは", &[(0, 3), (3, 6), (0, 6), (6, 7)]),
            vec![(0, 6), (6, 7)]
        );
    }

    #[test]
    fn run_that_is_not_a_word_is_left_alone() {
        // ダイアル 0-4, コントローラ 4-10, コント 4-7, ローラ 7-10; no word
        // for the whole run 0-10
        let spans = [(0, 4), (4, 10), (4, 7), (7, 10)];
        assert_eq!(kept("ダイアルコントローラ", &spans), spans.to_vec());
    }

    #[test]
    fn word_that_reaches_outside_the_run_and_covers_part_of_it_is_dropped() {
        // 電子 0-2, 電子メール 0-5, メール 2-5, アドレス 5-9, メールアドレス 2-9
        assert_eq!(
            kept("電子メールアドレス", &[(0, 2), (0, 5), (2, 5), (5, 9), (2, 9)]),
            vec![(0, 2), (2, 9)]
        );
        // グランド 0-4, オープン 4-8, グランドオープン 0-8, オープンし 4-9, し 8-9
        assert_eq!(
            kept("グランドオープンし", &[(0, 4), (4, 8), (0, 8), (4, 9), (8, 9)]),
            vec![(0, 8), (8, 9)]
        );
    }

    #[test]
    fn word_that_covers_the_whole_run_and_more_is_kept() {
        // イメージ 0-4, チェンジ 4-8, イメージチェンジ 0-8, チェンジした 4-10,
        // イメージチェンジした 0-10, した 8-10
        assert_eq!(
            kept("イメージチェンジした", &[(0, 4), (4, 8), (0, 8), (4, 10), (0, 10), (8, 10)]),
            vec![(0, 8), (0, 10), (8, 10)]
        );
    }

    #[test]
    fn each_run_is_judged_on_its_own() {
        // ライブ 0-3, ラリ 3-5, ライブラリ 0-5, と 5-6, データ 6-9, ベース 9-12;
        // no word for データベース here
        assert_eq!(
            kept("ライブラリとデータベース", &[(0, 3), (3, 5), (0, 5), (5, 6), (6, 9), (9, 12)]),
            vec![(0, 5), (5, 6), (6, 9), (9, 12)]
        );
    }

    #[test]
    fn one_katakana_character_is_not_a_run() {
        // 彼 0-1, は 1-2, ヲ 2-3, 見た 3-5
        let spans = [(0, 1), (1, 2), (2, 3), (3, 5)];
        assert_eq!(kept("彼はヲ見た", &spans), spans.to_vec());
    }

    #[test]
    fn words_outside_katakana_runs_are_left_alone() {
        // 私 0-1, 私は 0-2, は 1-2, 学生 2-4, 学 2-3, 生 3-4
        let spans = [(0, 1), (0, 2), (1, 2), (2, 4), (2, 3), (3, 4)];
        assert_eq!(kept("私は学生", &spans), spans.to_vec());
    }

    #[test]
    fn chunk_without_words_is_left_alone() {
        assert_eq!(kept("コントローラ", &[]), Vec::new());
    }
}
