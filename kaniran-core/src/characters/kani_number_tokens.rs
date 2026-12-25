//! Not in ichiran, which makes digits part of a word only when a Japanese
//! character follows them: 2が is 2 + が, but the 2 of 2~3cm, the 20 of 20%,
//! a number standing alone (2014) and every number with a thousands comma or
//! a decimal point (5,000, 4.8, 1,000円, 2.5倍) are left as plain text with
//! no word. kaniran makes each number one word: a thousands comma or a
//! decimal point belongs to the number around it.
//!
//! - A number is a run of digits; with commas only as thousands commas
//!   (1,000, 2,289,762) and at most one decimal point (4.8, 1,000.5).
//! - A time (21:00, 8:55, 16:32:05) and a date with its year (2010/07/27,
//!   2010.10.13, 2004-01-31) are one number each.
//! - A run whose marks do not fit (2,3 two or three; 1.5.3) is cut at every
//!   mark into numbers of their own.

use std::borrow::Cow;
use std::sync::OnceLock;

use fancy_regex::Regex;

use super::char_class::{basic_split, consecutive_char_groups, CharClass, SegmentKind};
use super::constants::WORD_REGEX;
use super::kani_char_kinds::kani_is_digit;
use super::kani_stretch_marks::kani_join_stretch_marks;

/// One ASCII or full-width digit. 〇 is a word character (`WORD_REGEX`).
const KANI_DIGIT: &str = "[0-9０-９]";

/// Marks a number can hold: thousands comma, decimal point, the colon of a
/// time, the separators of a date.
const KANI_NUMBER_MARKS: &str = ",.:/\\-−－";

/// A number whose marks all fit: a date with its year, a time, or thousands
/// commas then at most one decimal point. Not after a digit or a digit and
/// a mark, not before a digit or a mark and a digit, so a run that does not
/// fit is not cut into a number with marks and a remainder.
fn kani_well_formed_number() -> String {
    let digit = KANI_DIGIT;
    let marks = KANI_NUMBER_MARKS;
    let year = "(?:19|20|１９|２０)[0-9０-９]{2}";
    let month = "(?:1[0-2]|１[０-２]|0?[1-9]|０?[１-９])";
    let day = "(?:3[01]|３[０１]|[12][0-9]|[１２][０-９]|0?[1-9]|０?[１-９])";
    let date = ["/", "\\.", "[\\-−－]"]
        .iter()
        .map(|separator| format!("{year}{separator}{month}{separator}{day}"))
        .collect::<Vec<String>>()
        .join("|");
    let hour = "(?:2[0-4]|２[０-４]|[01０１]?[0-9０-９])";
    let sixty = "[0-5０-５][0-9０-９]";
    let time = format!("{hour}:{sixty}(?::{sixty})?");
    let plain = format!("(?:{digit}{{1,3}}(?:,{digit}{{3}})+|{digit}+)(?:\\.{digit}+)?");
    // each shape with the marks that would continue it: a time may stand
    // next to a hyphen (18:20−21:00), a decimal next to a colon
    let bounded = |shape: &str, continuing: &str| {
        format!("(?<!{digit})(?<!{digit}[{continuing}])(?:{shape})(?!{digit})(?![{continuing}]{digit})")
    };
    format!(
        "(?:{}|{}|{})",
        bounded(&date, marks),
        bounded(&time, ":.,"),
        bounded(&plain, ".,")
    )
}

/// One number: a well-formed one, else a plain run of digits.
fn kani_number_token() -> String {
    format!("(?:{}|(?<!{KANI_DIGIT}){KANI_DIGIT}+)", kani_well_formed_number())
}

fn kani_well_formed_scanner() -> &'static Regex {
    static SCANNER: OnceLock<Regex> = OnceLock::new();
    SCANNER.get_or_init(|| Regex::new(&kani_well_formed_number()).expect("number regex compiles"))
}

/// A word chunk: Japanese characters and numbers, in any order.
fn kani_chunk_scanner() -> &'static Regex {
    static SCANNER: OnceLock<Regex> = OnceLock::new();
    SCANNER.get_or_init(|| {
        let pattern = format!("(?:{}|{WORD_REGEX})+", kani_number_token());
        Regex::new(&pattern).expect("chunk regex compiles")
    })
}

/// [`kani_chunk_scanner`] for text without a digit.
fn kani_word_run_scanner() -> &'static Regex {
    static SCANNER: OnceLock<Regex> = OnceLock::new();
    SCANNER.get_or_init(|| Regex::new(&format!("(?:{WORD_REGEX})+")).expect("word run regex compiles"))
}

/// `text` with a full-width comma written `,` where it is a thousands comma
/// (a digit before it, exactly three digits after it), a full-width full
/// stop written `.` between two digits, and a full-width colon written `:`
/// between a digit and two digits. One character for one, so positions in
/// the text do not move; `normalize` would make the comma `, ` and cut the
/// number in two (３，０００円 read as 3 and 000円).
///
/// - ３，０００円 → ３,０００円; １．８％ → １.８％; １８：２０ → １８:２０
/// - unchanged: ２，３回 (two or three times), 東京，大阪
pub fn kani_number_marks(text: &str) -> Cow<'_, str> {
    if !text.contains(['，', '．', '：']) {
        return Cow::Borrowed(text);
    }
    let characters: Vec<char> = text.chars().collect();
    let mut marked = characters.clone();
    let mut changed = false;
    for position in 0..characters.len() {
        let after_digit = position > 0 && kani_is_digit(characters[position - 1]);
        if !after_digit {
            continue;
        }
        let digits_after = characters[position + 1..]
            .iter()
            .take_while(|&&character| kani_is_digit(character))
            .count();
        let ascii = match characters[position] {
            '，' if digits_after == 3 => ',',
            '．' if digits_after > 0 => '.',
            '：' if digits_after == 2 => ':',
            _ => continue,
        };
        marked[position] = ascii;
        changed = true;
    }
    if !changed {
        return Cow::Borrowed(text);
    }
    Cow::Owned(marked.into_iter().collect())
}

/// The text before normalization, as kaniran rewrites it, one character
/// for one: [`kani_join_stretch_marks`] then [`kani_number_marks`].
pub fn kani_prepare_text(text: &str) -> Cow<'_, str> {
    match kani_join_stretch_marks(text) {
        Cow::Borrowed(borrowed) => kani_number_marks(borrowed),
        Cow::Owned(owned) => Cow::Owned(kani_number_marks(&owned).into_owned()),
    }
}

/// The split of normalized text into word chunks and plain text:
/// ichiran's `basic_split` under the match_ichiran setting, else
/// [`kani_basic_split`].
pub fn kani_split_text(match_ichiran: bool, text: &str) -> Vec<(SegmentKind, String)> {
    if match_ichiran {
        basic_split(text)
    } else {
        kani_basic_split(text)
    }
}

/// [`crate::characters::char_class::basic_split`] with every number a word
/// chunk or part of one: Japanese characters and numbers next to each other
/// are one chunk (2014年, 1,000円, 直径2); everything else is plain text.
///
/// - `約5,000°C` → word 約5,000, misc °C
/// - `直径2~3cm` → word 直径2, misc ~, word 3, misc cm
pub fn kani_basic_split(text: &str) -> Vec<(SegmentKind, String)> {
    let mut pieces = Vec::new();
    let mut last = 0;
    let scanner = if text.contains(kani_is_digit) { kani_chunk_scanner() } else { kani_word_run_scanner() };
    for found in scanner.find_iter(text) {
        let found = found.expect("chunk regex iteration");
        if found.start() > last {
            pieces.push((SegmentKind::Misc, text[last..found.start()].to_string()));
        }
        pieces.push((SegmentKind::Word, found.as_str().to_string()));
        last = found.end();
    }
    if last < text.len() {
        pieces.push((SegmentKind::Misc, text[last..].to_string()));
    }
    pieces
}

/// Character spans `(start, end)` of the numbers in `text` that hold a
/// mark: `"約1,000円と2.5倍"` → `[(1, 6), (8, 11)]`.
pub fn kani_marked_number_spans(text: &str) -> Vec<(usize, usize)> {
    let is_mark = |character: char| KANI_NUMBER_MARKS.contains(character);
    if !text.contains(kani_is_digit) || !text.contains(is_mark) {
        return Vec::new();
    }
    kani_well_formed_scanner()
        .find_iter(text)
        .map(|found| found.expect("number regex iteration"))
        .filter(|found| found.as_str().contains(|character| KANI_NUMBER_MARKS.contains(character)))
        .map(|found| {
            let start = text[..found.start()].chars().count();
            (start, start + found.as_str().chars().count())
        })
        .collect()
}

/// [`crate::characters::char_class::consecutive_char_groups`] for
/// `CharClass::Number` over all of `text`, with a number holding a
/// thousands comma or a decimal point one group: `"約1,000円"` →
/// `[(1, 6)]` where ichiran has `[(1, 2), (3, 6)]`.
///
/// - Kanji after a number with thousands commas stay in its group
///   (`"3,000万円"` → `[(0, 6)]`).
/// - After a decimal only one 万, 億 or 兆 does (`"2.5万人"` → `[(0, 4)]`);
///   other kanji numerals there, and after a time or a date, are a group of
///   their own (`"1.5十"` → `[(0, 3), (3, 4)]`).
pub fn kani_number_groups(text: &str) -> Vec<(usize, usize)> {
    let length = text.chars().count();
    let groups = consecutive_char_groups(CharClass::Number, text, 0, length);
    let marked = kani_marked_number_spans(text);
    if marked.is_empty() {
        return groups;
    }
    let characters: Vec<char> = text.chars().collect();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for &(group_start, group_end) in &groups {
        let Some(&(number_start, number_end)) = marked
            .iter()
            .find(|&&(number_start, number_end)| group_start < number_end && group_end > number_start)
        else {
            merged.push((group_start, group_end));
            continue;
        };
        if group_start < number_start {
            // kanji numerals right before the number
            merged.push((group_start, number_start));
        }
        if group_end <= number_end {
            // a part of the number already added, or its first part
            if !merged.contains(&(number_start, number_end)) {
                merged.push((number_start, number_end));
            }
            continue;
        }
        // the group runs on past the number's last digit
        merged.retain(|&span| span != (number_start, number_end));
        let marks: Vec<char> = characters[number_start..number_end]
            .iter()
            .copied()
            .filter(|&character| !kani_is_digit(character))
            .collect();
        let thousands = marks.iter().all(|&mark| mark == ',');
        let decimal = marks.iter().all(|&mark| mark == ',' || mark == '.');
        let tail = &characters[number_end..group_end];
        if thousands || (decimal && matches!(tail, ['万'] | ['億'] | ['兆'])) {
            merged.push((number_start, group_end));
        } else {
            merged.push((number_start, number_end));
            merged.push((number_end, group_end));
        }
    }
    merged.sort_unstable();
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use SegmentKind::{Misc, Word};

    fn pieces(expected: &[(SegmentKind, &str)]) -> Vec<(SegmentKind, String)> {
        expected.iter().map(|(kind, piece)| (*kind, (*piece).to_string())).collect()
    }

    #[test]
    fn full_width_thousands_comma_becomes_ascii() {
        // kwdlc: 初診料に３，０００〜５，０００円程度
        assert_eq!(
            kani_number_marks("初診料に３，０００〜５，０００円程度"),
            "初診料に３,０００〜５,０００円程度"
        );
        // kwdlc: 前月比▲１．８％の低下
        assert_eq!(kani_number_marks("前月比▲１．８％の低下"), "前月比▲１.８％の低下");
    }

    #[test]
    fn comma_between_counts_and_text_commas_stay() {
        // kwdlc: 年に２，３回発行しています。
        assert_eq!(kani_number_marks("年に２，３回発行しています。"), "年に２，３回発行しています。");
        assert!(matches!(kani_number_marks("東京，大阪"), Cow::Borrowed(_)));
        // a full stop that ends a list number: その1．浦和
        assert_eq!(kani_number_marks("その1．浦和"), "その1．浦和");
    }

    #[test]
    fn marks_keep_the_character_count() {
        for text in ["３，０００円", "１．８％", "２，３回", "1，2345"] {
            assert_eq!(kani_number_marks(text).chars().count(), text.chars().count(), "{text}");
        }
    }

    #[test]
    fn number_standing_alone_is_a_word_chunk() {
        // gsd dev-s25: 麺棒は直径2~3cm、長さ1m程度のものが一般的という。
        assert_eq!(
            kani_basic_split("麺棒は直径2~3cm、長さ1m程度のものが一般的という。"),
            pieces(&[
                (Word, "麺棒は直径2"),
                (Misc, "~"),
                (Word, "3"),
                (Misc, "cm、"),
                (Word, "長さ1"),
                (Misc, "m"),
                (Word, "程度のものが一般的という"),
                (Misc, "。"),
            ])
        );
        assert_eq!(kani_basic_split("2014"), pieces(&[(Word, "2014")]));
        assert_eq!(kani_basic_split("20%"), pieces(&[(Word, "20"), (Misc, "%")]));
        assert_eq!(
            kani_basic_split("1)パスタ"),
            pieces(&[(Word, "1"), (Misc, ")"), (Word, "パスタ")])
        );
    }

    /// Both scanners cut text without a digit the same way.
    #[test]
    fn text_without_a_digit_is_cut_into_word_runs() {
        assert_eq!(
            kani_basic_split("森に行き 友だちを売る..."),
            pieces(&[(Word, "森に行き"), (Misc, " "), (Word, "友だちを売る"), (Misc, "...")])
        );
        assert_eq!(
            kani_basic_split("(Portal:アジア / プロジェクト:アジア)"),
            pieces(&[
                (Misc, "(Portal:"),
                (Word, "アジア"),
                (Misc, " / "),
                (Word, "プロジェクト"),
                (Misc, ":"),
                (Word, "アジア"),
                (Misc, ")"),
            ])
        );
        for text in ["森に行き 友だちを売る...", "- 中山マサ代：立石凉子", "Author:mugumogu", "当然、途中何箇所かで泊る。"] {
            let spans = |scanner: &Regex| -> Vec<(usize, usize)> {
                scanner.find_iter(text).map(|found| found.expect("scan")).map(|found| (found.start(), found.end())).collect()
            };
            assert_eq!(spans(kani_word_run_scanner()), spans(kani_chunk_scanner()), "{text}");
        }
    }

    #[test]
    fn marked_numbers_need_a_digit_and_a_mark() {
        for (text, expected) in [
            ("-そんなことない", vec![]),
            ("2016年12月15日発売。", vec![]),
            ("定員は２４名", vec![]),
            ("税込み8,400円で販売していた。", vec![(3, 8)]),
            ("山頂までの距離は、4.8kmである。", vec![(9, 12)]),
        ] {
            assert_eq!(kani_marked_number_spans(text), expected, "{text}");
        }
    }

    #[test]
    fn thousands_comma_and_decimal_point_stay_in_the_number() {
        // gsd: 中心部の温度は、約5,000°Cである。
        assert_eq!(
            kani_basic_split("約5,000°Cである。"),
            pieces(&[(Word, "約5,000"), (Misc, "°C"), (Word, "である"), (Misc, "。")])
        );
        assert_eq!(kani_basic_split("1,000円"), pieces(&[(Word, "1,000円")]));
        assert_eq!(kani_basic_split("2.5倍"), pieces(&[(Word, "2.5倍")]));
        assert_eq!(kani_basic_split("4.8km"), pieces(&[(Word, "4.8"), (Misc, "km")]));
        assert_eq!(kani_basic_split("人口820,654人"), pieces(&[(Word, "人口820,654人")]));
    }

    #[test]
    fn time_and_dated_day_are_one_number() {
        // kyoto: 毎週日曜日の21:00 - 21:54に放送され
        assert_eq!(
            kani_basic_split("毎週日曜日の21:00 - 21:54に放送され"),
            pieces(&[(Word, "毎週日曜日の21:00"), (Misc, " - "), (Word, "21:54に放送され")])
        );
        // kwdlc: ２０１０／０７／２７業務・財務 (normalized); 2010.10.13白山登山
        assert_eq!(
            kani_basic_split("2010/07/27業務"),
            pieces(&[(Word, "2010/07/27業務")])
        );
        assert_eq!(kani_basic_split("2010.10.13白山"), pieces(&[(Word, "2010.10.13白山")]));
        assert_eq!(kani_basic_split("2004-01-31"), pieces(&[(Word, "2004-01-31")]));
        assert_eq!(kani_basic_split("16:32:05"), pieces(&[(Word, "16:32:05")]));
        assert_eq!(kani_number_marks("１８：２０−２１：００"), "１８:２０−２１:００");
        // kwdlc: １８：２０−２１：００ (normalized)
        assert_eq!(
            kani_basic_split("18:20−21:00"),
            pieces(&[(Word, "18:20"), (Misc, "−"), (Word, "21:00")])
        );
        // a decimal and a year next to a hyphen: 1.5-2.0kg, 2014-15シーズン
        assert_eq!(
            kani_basic_split("1.5-2.0kg"),
            pieces(&[(Word, "1.5"), (Misc, "-"), (Word, "2.0"), (Misc, "kg")])
        );
        assert_eq!(
            kani_basic_split("2014-15シーズン"),
            pieces(&[(Word, "2014"), (Misc, "-"), (Word, "15シーズン")])
        );
    }

    #[test]
    fn colon_and_slash_that_are_not_a_time_or_dated_day_cut_the_run() {
        // a ratio, a fraction, a month and day without a year
        assert_eq!(kani_basic_split("16:9"), pieces(&[(Word, "16"), (Misc, ":"), (Word, "9")]));
        assert_eq!(kani_basic_split("1/2"), pieces(&[(Word, "1"), (Misc, "/"), (Word, "2")]));
        assert_eq!(kani_basic_split("12/17"), pieces(&[(Word, "12"), (Misc, "/"), (Word, "17")]));
        // 25:00 is not an hour; 2010.13.01 not a month
        assert_eq!(kani_basic_split("25:00"), pieces(&[(Word, "25"), (Misc, ":"), (Word, "00")]));
        assert_eq!(
            kani_basic_split("2010.13.01"),
            pieces(&[(Word, "2010"), (Misc, "."), (Word, "13"), (Misc, "."), (Word, "01")])
        );
        // a full-width colon before one digit stays
        assert_eq!(kani_number_marks("比率は１６：９"), "比率は１６：９");
    }

    #[test]
    fn marks_that_do_not_fit_cut_the_run() {
        assert_eq!(
            kani_basic_split("192.168.1.1"),
            pieces(&[(Word, "192"), (Misc, "."), (Word, "168"), (Misc, "."), (Word, "1"), (Misc, "."), (Word, "1")])
        );
        // two or three times
        assert_eq!(
            kani_basic_split("年に2,3回"),
            pieces(&[(Word, "年に2"), (Misc, ","), (Word, "3回")])
        );
        assert_eq!(
            kani_basic_split("i = 1,2)"),
            pieces(&[(Misc, "i = "), (Word, "1"), (Misc, ","), (Word, "2"), (Misc, ")")])
        );
    }

    #[test]
    fn text_without_a_number_alone_splits_as_ichiran_does() {
        // gsd dev-s1: a number a Japanese character follows was a word already
        for text in ["hello 日本 world", "日本語", "ただし、50周年ソングに変更後は、EDも歌つきのものが使われた。"] {
            let ichiran = crate::characters::char_class::basic_split(text);
            assert_eq!(kani_basic_split(text), ichiran, "{text}");
        }
    }

    #[test]
    fn prepare_text_rewrites_stretch_and_number_marks() {
        assert_eq!(kani_prepare_text("それじゃあ いただきま～す！３，０００円"), "それじゃあ いただきまーす！３,０００円");
        assert!(matches!(kani_prepare_text("日本語"), Cow::Borrowed(_)));
    }

    #[test]
    fn split_text_is_ichiran_s_under_match_ichiran() {
        let text = "約5,000°Cである。";
        assert_eq!(kani_split_text(true, text), basic_split(text));
        assert_eq!(kani_split_text(false, text), kani_basic_split(text));
    }

    #[test]
    fn number_with_marks_is_one_number_group() {
        // kyoto: 人口820,654人
        assert_eq!(kani_number_groups("人口820,654人"), vec![(2, 9)]);
        assert_eq!(kani_number_groups("約1,000円と2.5倍"), vec![(1, 6), (8, 11)]);
        assert_eq!(kani_number_groups("3,000万円"), vec![(0, 6)]);
        assert_eq!(kani_number_groups("2.5万人"), vec![(0, 4)]);
        assert_eq!(kani_number_groups("1.5十"), vec![(0, 3), (3, 4)]);
        assert_eq!(kani_number_groups("21:00から"), vec![(0, 5)]);
        assert_eq!(kani_number_groups("2010/07/27業務"), vec![(0, 10)]);
    }

    #[test]
    fn number_groups_without_marks_are_ichiran_s() {
        for text in ["2014年", "三百五十人", "第2回の1万人", "1.5.3", "年に2,3回"] {
            let length = text.chars().count();
            assert_eq!(
                kani_number_groups(text),
                consecutive_char_groups(CharClass::Number, text, 0, length),
                "{text}"
            );
        }
    }

    #[test]
    fn marked_number_spans_are_character_offsets() {
        assert_eq!(kani_marked_number_spans("約1,000円と2.5倍"), vec![(1, 6), (8, 11)]);
        assert_eq!(kani_marked_number_spans("2014年"), vec![]);
        assert_eq!(kani_marked_number_spans("2010.01.01"), vec![(0, 10)]);
        assert_eq!(kani_marked_number_spans("1.5.3"), vec![]);
    }
}
