//! Not in ichiran, which matches dictionary words inside a katakana run it
//! cannot read as a whole: ミショーン becomes ミ + ショー "show" + ン,
//! ナビスコカップ becomes ナビ "navigation" + スコ + カップ, メアリー
//! becomes メアリ "merely" + ー.
//!
//! kaniran keeps such a run as one unknown word. A run that words cover
//! from end to end (ソフトウェア + ドライバ) is left as it is.

use crate::characters::char_class::{consecutive_char_groups, CharClass};
use crate::dict::path::SegmentList;

/// True when words at `spans` cover `run` with nothing left over: a chain
/// of words, each starting where the one before ends, from the start of
/// the run (or before it) to its end (or past it).
fn is_covered(run: (usize, usize), spans: &[(usize, usize)]) -> bool {
    let (run_start, run_end) = run;
    // reached[offset]: a chain of words ends at run_start + offset
    let mut reached = vec![false; run_end - run_start + 1];
    reached[0] = true;
    for position in run_start..run_end {
        for &(start, end) in spans {
            let starts_here = if position == run_start {
                start <= run_start && end > run_start
            } else {
                reached[position - run_start] && start == position
            };
            if !starts_here {
                continue;
            }
            if end >= run_end {
                return true;
            }
            reached[end - run_start] = true;
        }
    }
    false
}

/// The run without the ー at its start. There ー is a dash in front of the
/// word (ースペインにいたとはな), not one of its kana.
fn without_leading_marks(characters: &[char], run: (usize, usize)) -> (usize, usize) {
    let start = (run.0..run.1)
        .find(|&position| characters[position] != 'ー')
        .unwrap_or(run.1);
    (start, run.1)
}

/// Drops every segment list that takes in part of a katakana run when the
/// words of the chunk leave a piece of that run unread. The run then comes
/// out as one unknown word. `lists` are the scored segment lists of the
/// chunk `text`.
pub fn kani_keep_unknown_katakana_runs_whole(text: &str, lists: &mut Vec<SegmentList>) {
    let characters: Vec<char> = text.chars().collect();
    let spans: Vec<(usize, usize)> = lists.iter().map(|list| (list.start, list.end)).collect();
    let unread_runs: Vec<(usize, usize)> =
        consecutive_char_groups(CharClass::Katakana, text, 0, characters.len())
            .into_iter()
            .map(|run| without_leading_marks(&characters, run))
            .filter(|&run| run.1 - run.0 >= 2 && !is_covered(run, &spans))
            .collect();
    if unread_runs.is_empty() {
        return;
    }
    lists.retain(|list| {
        !unread_runs
            .iter()
            .any(|&(run_start, run_end)| list.start < run_end && list.end > run_start)
    });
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
        kani_keep_unknown_katakana_runs_whole(text, &mut lists);
        lists.iter().map(|list| (list.start, list.end)).collect()
    }

    #[test]
    fn run_with_an_unread_piece_loses_its_words() {
        // ミ and ン have no word; ショー 1-4, の 5-6, 案 6-7
        assert_eq!(kept("ミショーンの案", &[(1, 4), (5, 6), (6, 7)]), vec![(5, 6), (6, 7)]);
        // ナビ 0-2, カップ 4-7; スコ 2-4 has no word
        assert_eq!(kept("ナビスコカップで", &[(0, 2), (4, 7), (7, 8)]), vec![(7, 8)]);
        // メアリ 0-3; ー has no word
        assert_eq!(kept("メアリー", &[(0, 3)]), Vec::new());
    }

    #[test]
    fn run_that_words_cover_end_to_end_is_left_alone() {
        // ソフトウェア 0-6, ドライバ 6-10, ソフト 0-3
        let spans = [(0, 6), (6, 10), (0, 3)];
        assert_eq!(kept("ソフトウェアドライバ", &spans), spans.to_vec());
    }

    #[test]
    fn run_that_is_a_word_is_left_alone() {
        // コント 0-3, コントローラ 0-6; ローラ has no word here
        let spans = [(0, 3), (0, 6)];
        assert_eq!(kept("コントローラ", &spans), spans.to_vec());
    }

    #[test]
    fn word_that_takes_in_the_run_and_more_covers_it() {
        // 授業 0-2, を 2-3, サボって 3-7 (the run is サボ 3-5), る 7-8
        let spans = [(0, 2), (2, 3), (3, 7), (7, 8)];
        assert_eq!(kept("授業をサボってる", &spans), spans.to_vec());
        // 生ビール 0-4 (the run is ビール 1-4)
        assert_eq!(kept("生ビール", &[(0, 4)]), vec![(0, 4)]);
    }

    #[test]
    fn words_that_reach_across_the_edges_can_cover_the_run() {
        // 電子メール 0-5, アドレス 5-9: the run メールアドレス 2-9 is covered
        let spans = [(0, 5), (5, 9)];
        assert_eq!(kept("電子メールアドレス", &spans), spans.to_vec());
        // 200キロ 0-5, メートル 5-9
        let spans = [(0, 5), (5, 9)];
        assert_eq!(kept("200キロメートル", &spans), spans.to_vec());
    }

    #[test]
    fn word_that_reaches_into_an_unread_run_is_dropped() {
        // 電子メール 0-5 reaches into メールボクス 2-8; ボクス 5-8 has no word
        assert_eq!(kept("電子メールボクス", &[(0, 2), (0, 5), (2, 5)]), vec![(0, 2)]);
    }

    #[test]
    fn chain_must_be_unbroken() {
        // ア 0-1, カンパ 1-4, ニス 4-6: ト 6-7 has no word
        assert_eq!(kept("アカンパニスト", &[(0, 1), (1, 4), (4, 6)]), Vec::new());
        // グリ 0-2 has no word; ソム 2-4
        assert_eq!(kept("グリソム", &[(2, 4)]), Vec::new());
        // words that overlap without meeting: マクナ 0-3 and ナマラ 2-5
        assert_eq!(kept("マクナマラ", &[(0, 3), (2, 5)]), Vec::new());
    }

    #[test]
    fn each_run_is_judged_on_its_own() {
        // ヒッチ 0-3 has no word, コック 3-6; も 6-7; データ 7-10, ベース 10-13
        assert_eq!(
            kept("ヒッチコックもデータベース", &[(3, 6), (6, 7), (7, 10), (10, 13)]),
            vec![(6, 7), (7, 10), (10, 13)]
        );
    }

    #[test]
    fn long_vowel_mark_in_front_of_a_run_is_not_part_of_it() {
        // スペイン 1-5, に 5-6; the ー at 0 has no word
        let spans = [(1, 5), (5, 6)];
        assert_eq!(kept("ースペインに", &spans), spans.to_vec());
        // ーー in front of ママ 2-4
        assert_eq!(kept("ーーママ", &[(2, 4)]), vec![(2, 4)]);
        // the rest of the run is still judged: ショー 2-5, の 6-7
        assert_eq!(kept("ーミショーンの", &[(2, 5), (6, 7)]), vec![(6, 7)]);
        // one kana after the mark is no run; marks alone are no run
        assert_eq!(kept("ーノ", &[(1, 2)]), vec![(1, 2)]);
        assert_eq!(kept("ーー", &[]), Vec::new());
    }

    #[test]
    fn long_vowel_mark_inside_or_at_the_end_of_a_run_belongs_to_it() {
        // メアリ 0-3; ー 3-4 has no word
        assert_eq!(kept("メアリー", &[(0, 3)]), Vec::new());
        // ハ 0-1 has no word; ロー 1-3
        assert_eq!(kept("ハロー", &[(1, 3)]), Vec::new());
    }

    #[test]
    fn one_katakana_character_is_not_a_run() {
        // 彼 0-1, は 1-2, 見た 3-5; ヲ 2-3 has no word
        let spans = [(0, 1), (1, 2), (3, 5)];
        assert_eq!(kept("彼はヲ見た", &spans), spans.to_vec());
    }

    #[test]
    fn text_outside_katakana_runs_is_left_alone() {
        // 嚴 0-1 has no word; しく 1-3
        assert_eq!(kept("嚴しく", &[(1, 3)]), vec![(1, 3)]);
        assert_eq!(kept("コントローラ", &[]), Vec::new());
        assert_eq!(kept("", &[]), Vec::new());
    }
}
