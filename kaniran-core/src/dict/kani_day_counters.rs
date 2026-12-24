//! Not in ichiran. The order of the two readings of a day counter. 1日 is
//! いちにち first where the text speaks of a length of time (1日中, 1日に3回,
//! 最後の1日) and ついたち first everywhere else, always after 月 (5月1日). For
//! the other days the kun reading comes first (14日 じゅうよっか), as a date and
//! as a length of time.

use crate::characters::kani_char_kinds::kani_is_numeral;
use crate::dict::counters::classes::Counter;
use crate::dict::kani_word::KaniWordDispatchEnum;

/// Words after 1日 that make it a length of time: 1日中, 1日以内, 1日平均,
/// 1日当たり, 1日分, 1日おき, 1日だけ, 1日も (早く), 1日で, 1日券.
const KANI_DURATION_AFTER: [&str; 36] = [
    "中", "じゅう", "以内", "以上", "未満", "後", "前", "ぶり", "振り", "ほど", "程", "当たり",
    "当り", "あたり", "辺り", "平均", "分", "おき", "置き", "ごと", "毎", "単位", "限り", "がかり",
    "掛かり", "かかり", "ずつ", "だけ", "も", "で", "券", "数", "足らず", "余り", "あまり", "たりとも",
];

/// True when the text around 1日 makes it a length of time. `before` and
/// `after` are the text of the word chunk before and after it.
///
/// - after 月 (5月1日, 毎月1日): never;
/// - before a word of time span ([`KANI_DURATION_AFTER`]) or a number,
///   directly or after に (1日1回, 1日に3回): yes;
/// - after の or な (最後の1日, 爽やかな1日): yes.
pub fn kani_is_length_of_time(before: &str, after: &str) -> bool {
    if before.ends_with('月') {
        return false;
    }
    let after_ni = after.strip_prefix('に').unwrap_or("");
    if after.chars().next().is_some_and(kani_is_numeral)
        || after_ni.chars().next().is_some_and(kani_is_numeral)
        || KANI_DURATION_AFTER.iter().any(|word| after.starts_with(word))
    {
        return true;
    }
    before.ends_with(['の', 'な'])
}

/// Puts 1日's two readings in the order [`kani_is_length_of_time`] gives,
/// and 日 read か before 日 read にち for every other number. Other words
/// keep their places.
pub fn kani_order_day_counters(words: &mut [KaniWordDispatchEnum], before: &str, after: &str) {
    let is_day = |word: &KaniWordDispatchEnum| {
        matches!(word, KaniWordDispatchEnum::Counter(counter)
            if matches!(**counter, Counter::DaysKun(_) | Counter::DaysOn(_)))
    };
    let positions: Vec<usize> = (0..words.len()).filter(|&index| is_day(&words[index])).collect();
    if positions.len() < 2 {
        return;
    }
    let is_on = |word: &KaniWordDispatchEnum| {
        matches!(word, KaniWordDispatchEnum::Counter(counter) if matches!(**counter, Counter::DaysOn(_)))
    };
    let one = positions.iter().any(|&index| match &words[index] {
        KaniWordDispatchEnum::Counter(counter) => counter.base().number == 1,
        _ => false,
    });
    let on_first = one && kani_is_length_of_time(before, after);
    let mut day_words: Vec<KaniWordDispatchEnum> =
        positions.iter().map(|&index| words[index].clone()).collect();
    day_words.sort_by_key(|word| is_on(word) != on_first);
    for (&index, word) in positions.iter().zip(day_words) {
        words[index] = word;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::kani_number_tests::assert_paths;
    use crate::test_support::{shared_ctx, shared_match_ichiran_ctx};

    /// 14日目 じゅうよっかめ first; ichiran's order under match_ichiran.
    #[test]
    fn kun_reading_comes_first_for_other_days() {
        for (ctx, expected) in [
            (shared_ctx(), "術後(じゅつご) 14日目(じゅうよっかめ/じゅうよんにちめ) 以降(いこう)"),
            (shared_match_ichiran_ctx(), "術後(じゅつご) 14日目(じゅうよんにちめ/じゅうよっかめ) 以降(いこう)"),
        ] {
            assert_paths(&ctx, &[("術後14日目以降", expected)]);
        }
    }

    #[test]
    fn after_a_month_1_nichi_is_a_date() {
        // kwdlc: ２００６年４月１日より看護部門; 5月1日平均
        assert!(!kani_is_length_of_time("2006年4月", "より看護部門"));
        assert!(!kani_is_length_of_time("5月", "平均"));
    }

    #[test]
    fn before_a_word_of_time_span_1_nichi_is_a_length_of_time() {
        // kwdlc: 1日あたり１３万７０４０キロリットル; 1日中居ても; 1日平均47隻; 1日で読めちゃう
        assert!(kani_is_length_of_time("", "あたり13万7040キロリットル"));
        assert!(kani_is_length_of_time("", "中居ても"));
        assert!(kani_is_length_of_time("", "平均47隻"));
        assert!(kani_is_length_of_time("", "で読めちゃう"));
        // kwdlc: 集荷は1日2回です; 1日に3回
        assert!(kani_is_length_of_time("集荷は", "2回です"));
        assert!(kani_is_length_of_time("", "に3回"));
    }

    #[test]
    fn after_no_or_na_1_nichi_is_a_length_of_time() {
        // kwdlc: 最後の1日がまだ残って; なかなかの爽やかな1日になりそうです
        assert!(kani_is_length_of_time("最後の", "がまだ残って"));
        assert!(kani_is_length_of_time("なかなかの爽やかな", "になりそうです"));
    }

    #[test]
    fn elsewhere_1_nichi_is_a_date() {
        // kwdlc: 桜まつりが1日から11日; 正史投手が1日、名古屋市
        assert!(!kani_is_length_of_time("桜まつりが", "から11日"));
        assert!(!kani_is_length_of_time("正史投手が", ""));
        // a date followed by に: 5月1日にリニューアルオープン
        assert!(!kani_is_length_of_time("5月", "にリニューアルオープン"));
    }
}
