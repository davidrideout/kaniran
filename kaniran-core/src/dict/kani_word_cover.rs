//! Not in ichiran. Which stretches of a chunk dictionary words can cover
//! from end to end, so a gap between two words on a path can be told apart:
//! text with no reading at all, or words the path only skipped.

use std::collections::{HashMap, HashSet};

/// Reachability between character positions of one chunk.
///
/// For 彼はトムだ with words 彼 (0-1), は (1-2), だ (4-5) and no word for
/// トム:
///
/// KaniWordCover {
///     width: 6,
///     reach: [..],   // covers(0, 2), covers(1, 2), covers(4, 5) are true;
///                    // covers(2, 4) and covers(0, 5) are false
/// }
#[derive(Debug)]
pub struct KaniWordCover {
    width: usize,
    reach: Vec<u64>,
    /// Highest score of the words over each (start, end); empty for a cover
    /// built without scores. 日本 in 日本国内: (0, 2) → 104.
    top_scores: HashMap<(usize, usize), i32>,
    /// (start, end) of every hiragana verb or adjective that is a common
    /// word. だまして in 彼をだまして: (2, 6).
    common_kana_verbs: HashSet<(usize, usize)>,
    /// Start of every suffix word that begins with ん and runs past it. ん家
    /// in お前ん家: 2.
    n_suffix_starts: HashSet<usize>,
}

impl KaniWordCover {
    /// `words` are the (start, end) character positions of every word found
    /// in a chunk of `length` characters.
    pub fn new(words: impl Iterator<Item = (usize, usize)>, length: usize) -> Self {
        let width = length + 1;
        let row_words = width.div_ceil(64);
        let mut spans: Vec<(usize, usize)> = words
            .filter(|&(start, end)| start < end && end < width)
            .collect();
        // Rows are filled from the last start position back, so the row of
        // a word's end is complete when the word is added.
        spans.sort_unstable_by(|left, right| right.0.cmp(&left.0));
        let mut reach = vec![0u64; width * row_words];
        for (start, end) in spans {
            let (head, tail) = reach.split_at_mut(end * row_words);
            let row = &mut head[start * row_words..(start + 1) * row_words];
            row[end / 64] |= 1 << (end % 64);
            for (target, source) in row.iter_mut().zip(&tail[..row_words]) {
                *target |= *source;
            }
        }
        Self {
            width,
            reach,
            top_scores: HashMap::new(),
            common_kana_verbs: HashSet::new(),
            n_suffix_starts: HashSet::new(),
        }
    }

    /// [`KaniWordCover::new`] for words given as (start, end, score).
    pub fn new_scored(words: impl Iterator<Item = (usize, usize, i32)>, length: usize) -> Self {
        let words: Vec<(usize, usize, i32)> = words.collect();
        let mut cover = Self::new(words.iter().map(|&(start, end, _score)| (start, end)), length);
        for (start, end, score) in words {
            let best = cover.top_scores.entry((start, end)).or_insert(score);
            *best = (*best).max(score);
        }
        cover
    }

    /// This cover with the (start, end) of the chunk's hiragana verbs and
    /// adjectives that are common words.
    pub fn with_common_kana_verbs(mut self, spans: Vec<(usize, usize)>) -> Self {
        self.common_kana_verbs.extend(spans);
        self
    }

    /// True when a hiragana verb or adjective that is a common word spans
    /// `from` to `to`.
    pub fn has_common_kana_verb(&self, from: usize, to: usize) -> bool {
        self.common_kana_verbs.contains(&(from, to))
    }

    /// This cover with the starts of the chunk's suffix words beginning with
    /// ん (ん家, んち).
    pub fn with_n_suffix_starts(mut self, starts: Vec<usize>) -> Self {
        self.n_suffix_starts.extend(starts);
        self
    }

    /// True when a suffix word beginning with ん (ん家, んち) starts at `from`.
    pub fn has_n_suffix_word_from(&self, from: usize) -> bool {
        self.n_suffix_starts.contains(&from)
    }

    /// Highest score of the words from `from` to `to`.
    pub fn top_score(&self, from: usize, to: usize) -> Option<i32> {
        self.top_scores.get(&(from, to)).copied()
    }

    /// True when one word spans `from` to `to`.
    pub fn has_word(&self, from: usize, to: usize) -> bool {
        self.top_scores.contains_key(&(from, to))
    }

    /// True when one word starts at `from` and ends at `to` or later.
    pub fn has_word_from_through(&self, from: usize, to: usize) -> bool {
        (to..self.width).any(|end| self.has_word(from, end))
    }

    /// True when words cover the text from `from` to `to` with nothing left
    /// over.
    pub fn covers(&self, from: usize, to: usize) -> bool {
        if from >= to || to >= self.width {
            return false;
        }
        let row_words = self.width.div_ceil(64);
        self.reach[from * row_words + to / 64] & (1 << (to % 64)) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::KaniWordCover;

    #[test]
    fn covers_only_what_words_reach() {
        // 彼はトムだ: 彼 0-1, は 1-2, 彼は 0-2, だ 4-5; nothing for トム
        let cover = KaniWordCover::new([(0, 1), (1, 2), (0, 2), (4, 5)].into_iter(), 5);
        assert!(cover.covers(0, 1));
        assert!(cover.covers(0, 2));
        assert!(cover.covers(1, 2));
        assert!(cover.covers(4, 5));
        assert!(!cover.covers(2, 4));
        assert!(!cover.covers(0, 5));
        assert!(!cover.covers(2, 2));
    }

    /// 日本国内: 日本 0-2 (104), 日本国 0-3 (221), 国内 2-4 (163), 内 3-4 (18
    /// and 9).
    #[test]
    fn scored_words_by_span() {
        let cover = KaniWordCover::new_scored(
            [(0, 2, 104), (0, 3, 221), (2, 4, 163), (3, 4, 18), (3, 4, 9)].into_iter(),
            4,
        );
        assert_eq!(cover.top_score(0, 2), Some(104));
        assert_eq!(cover.top_score(3, 4), Some(18));
        assert_eq!(cover.top_score(1, 3), None);
        assert!(cover.has_word(2, 4));
        assert!(!cover.has_word(0, 4));
        assert!(cover.covers(0, 4));
        // 日本国 starts at 0 and runs through 3; no word from 2 stops before 4
        assert!(cover.has_word_from_through(0, 3));
        assert!(!cover.has_word_from_through(0, 4));
        assert!(cover.has_word_from_through(2, 3));
        assert!(!cover.has_word_from_through(1, 2));
    }

    /// 彼をだまして: だまして 2-6. お前ん家: ん家 starts at 2.
    #[test]
    fn kana_verbs_and_n_suffix_words() {
        let cover = KaniWordCover::new([(0, 1), (1, 2), (2, 3), (2, 6), (3, 6)].into_iter(), 6)
            .with_common_kana_verbs(vec![(2, 6)]);
        assert!(cover.has_common_kana_verb(2, 6));
        assert!(!cover.has_common_kana_verb(3, 6));

        let cover = KaniWordCover::new([(0, 2), (2, 3), (2, 4), (3, 4)].into_iter(), 4)
            .with_n_suffix_starts(vec![2]);
        assert!(cover.has_n_suffix_word_from(2));
        assert!(!cover.has_n_suffix_word_from(3));
    }

    /// 彼はトムだ: だ at 4-5 follows unknown text (トム, 2-4) but not text
    /// that words cover (彼は, 0-2), and nothing lies before an adjacent word.
    #[test]
    fn segment_list_knows_whether_unknown_text_precedes_it() {
        use crate::dict::kani_lite_segment_list::KaniLiteSegmentList;
        use std::sync::Arc;
        let cover = Arc::new(KaniWordCover::new([(0, 1), (1, 2), (0, 2), (4, 5)].into_iter(), 5));
        let list_at = |start: usize, end: usize| KaniLiteSegmentList {
            start,
            end,
            matches: 1,
            segments: Vec::new(),
            top: None,
            word_cover: Some(Arc::clone(&cover)),
            kani_match_ichiran: false,
        };
        let da = list_at(4, 5);
        assert!(da.kani_follows_unknown_text(2)); // トム between は and だ
        assert!(da.kani_follows_unknown_text(0)); // 彼はトム: not covered end to end
        assert!(!da.kani_follows_unknown_text(4)); // nothing in between
        let ha = list_at(1, 2);
        assert!(!ha.kani_follows_unknown_text(0)); // 彼 is a word, only skipped
        let tomu_onward = list_at(2, 5);
        assert!(!tomu_onward.kani_follows_unknown_text(0)); // 彼は is covered
    }

    #[test]
    fn chains_words_across_a_long_chunk() {
        // 70 one-character words in a row, then a hole at 70-71
        let cover = KaniWordCover::new((0..70).map(|start| (start, start + 1)).chain([(71, 72)]), 72);
        assert!(cover.covers(0, 70));
        assert!(cover.covers(3, 66));
        assert!(!cover.covers(0, 71));
        assert!(!cover.covers(69, 72));
        assert!(cover.covers(71, 72));
    }
}
