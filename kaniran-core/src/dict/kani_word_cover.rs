//! Not in ichiran. Which stretches of a chunk dictionary words can cover
//! from end to end, so a gap between two words on a path can be told apart:
//! text with no reading at all, or words the path only skipped.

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
        Self { width, reach }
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
