use super::*;

fn fits(chunk: &str, word: &str) -> bool {
    let characters: Vec<char> = chunk.chars().collect();
    let text: Vec<char> = word.chars().collect();
    let start = (0..characters.len())
        .find(|&position| characters[position..].starts_with(&text))
        .unwrap_or_else(|| panic!("{word} not in {chunk}"));
    kani_word_fits_after_number(&characters, start, start + text.len())
}

#[test]
fn word_after_a_digit_taking_its_counter_is_dropped() {
    assert!(!fits("1日中履いても自然な感じ", "日中"));
    assert!(!fits("2011年8月末まで募集いたします", "月末"));
    assert!(!fits("１人当たりのＧＤＰ", "人当たり"));
}

#[test]
fn dai_after_a_year_number_is_dropped() {
    assert!(!fits("1980年代前半", "代"));
    assert!(!fits("１９９０年代", "代"));
}

#[test]
fn words_after_a_number_and_counter_are_dropped() {
    assert!(!fits("1990年代作品", "代作"));
    assert!(!fits("7月初めに", "初めに"));
    assert!(!fits("1日中でも", "中でも"));
}

#[test]
fn words_after_a_counter_without_a_number_are_kept() {
    assert!(fits("今年代作を頼んだ", "代作"));
    assert!(fits("今月初めに", "初めに"));
    assert!(fits("その中でも", "中でも"));
}

#[test]
fn same_words_without_a_digit_before_are_kept() {
    assert!(fits("日中は暑い", "日中"));
    assert!(fits("毎月月末に払う", "月末"));
    assert!(fits("平成時代", "代"));
    assert!(fits("二十代", "代"));
}

#[test]
fn words_with_no_digit_in_the_two_characters_before_are_kept() {
    // one character before; a digit three characters before
    assert!(fits("彼は年とともに賢くなった", "は"));
    assert!(fits("大学卒業後の1982年に電通映画社に入社", "電通"));
}

#[test]
fn words_right_whole_after_a_number_are_kept() {
    assert!(fits("4年ぶりの来日", "年ぶり"));
    assert!(fits("K-1時代から", "時代"));
    assert!(fits("20代の女性", "代"));
}

#[test]
fn word_at_the_start_of_a_chunk_is_kept() {
    assert!(fits("日中の気温", "日中"));
    assert!(fits("代わりに", "代"));
}

#[test]
fn naka_after_one_day_or_one_year_is_juu() {
    assert_eq!(kani_reading_after_counter("1日", "中"), Some("じゅう"));
    assert_eq!(kani_reading_after_counter("１年", "中"), Some("じゅう"));
}

#[test]
fn naka_after_other_counts_is_not_decided() {
    assert_eq!(kani_reading_after_counter("3日", "中"), None);
    assert_eq!(kani_reading_after_counter("11日", "中"), None);
    assert_eq!(kani_reading_after_counter("会議", "中"), None);
}

#[test]
fn tsuke_after_a_day_of_the_month() {
    assert_eq!(kani_reading_after_counter("22日", "付"), Some("づけ"));
    assert_eq!(kani_reading_after_counter("８日", "付"), Some("づけ"));
}

#[test]
fn tsuke_without_a_numbered_day_is_not_decided() {
    assert_eq!(kani_reading_after_counter("日", "付"), None);
    assert_eq!(kani_reading_after_counter("2月", "付"), None);
    assert_eq!(kani_reading_after_counter("", "付"), None);
}

/// 中 shown with two entries: ちゅう (1620400) and じゅう (1423320).
fn naka() -> WordInfo {
    let single = |kana: &str| WordInfoKana::Single(kana.to_string());
    let component = |kana: &str, seq: i32| WordInfo {
        text: "中".to_string(),
        kana: Some(single(kana)),
        seq: Some(WordInfoSeq::Single(seq)),
        ..Default::default()
    };
    WordInfo {
        text: "中".to_string(),
        kana: Some(WordInfoKana::Multi(vec![Some(single("ちゅう")), Some(single("じゅう"))])),
        seq: Some(WordInfoSeq::Multi(vec![
            Some(WordInfoSeq::Single(1620400)),
            Some(WordInfoSeq::Single(1423320)),
        ])),
        components: vec![component("ちゅう", 1620400), component("じゅう", 1423320)],
        alternative: true,
        ..Default::default()
    }
}

fn word(text: &str) -> WordInfo {
    WordInfo { text: text.to_string(), ..Default::default() }
}

/// 1日中: じゅう comes first, with its component and entry id.
#[test]
fn reading_after_a_counter_comes_first_with_its_entry() {
    let mut words = [word("1日"), naka()];
    kani_order_readings_after_counter(&mut words);
    let ordered = &words[1];
    let readings: Vec<_> = ordered.components.iter().map(|component| component.kana.clone()).collect();
    assert_eq!(ordered.kana, Some(WordInfoKana::Multi(readings.clone())));
    assert_eq!(readings[0], Some(WordInfoKana::Single("じゅう".to_string())));
    assert_eq!(
        ordered.seq,
        Some(WordInfoSeq::Multi(vec![
            Some(WordInfoSeq::Single(1423320)),
            Some(WordInfoSeq::Single(1620400)),
        ]))
    );
}

/// 会議中, 中 at the start of a chunk, and 中 shown with one entry.
#[test]
fn readings_no_counter_decides_keep_their_order() {
    let one_entry = WordInfo { alternative: false, ..naka() };
    for before in [vec![word("会議"), naka()], vec![naka(), word("1日")], vec![word("1日"), one_entry]] {
        let mut words = before.clone();
        kani_order_readings_after_counter(&mut words);
        assert_eq!(format!("{words:?}"), format!("{before:?}"));
    }
}

// Sentence-level: best paths at limit 5 (kaniran's output).

use crate::dict::kani_number_tests::assert_paths;
use crate::test_support::{shared_ctx, shared_match_ichiran_ctx};

#[test]
fn counter_stays_with_its_number() {
    assert_paths(
        &shared_ctx(),
        &[
            (
                "1日中履いても自然な感じ。",
                "1日(いちにち/ついたち) 中(じゅう/ちゅう) 履いても(はいても) 自然(しぜん) な(な) 感じ(かんじ)",
            ),
            (
                "2011年8月末まで募集いたします。",
                "2011年(にせんじゅういちねん) 8月(はちがつ) 末(まつ) まで(まで) 募集いたします(ぼしゅう いたします)",
            ),
            (
                "美容院経営などで3人の子を育てていた。",
                "美容院(びよういん) 経営(けいえい) など(など) で(で) 3人(さんにん) の(の) 子(こ) を(を) 育てていた(そだてていた)",
            ),
            (
                "「7年に一度上陸できるが」と言った。",
                "7年(しちねん) に(に) 一度(いちど) 上陸できる(じょうりく できる) が(が) と(と) 言った(いった)",
            ),
        ],
    );
}

/// Decades: 1980 + 年代, not 1980年 + 代.
#[test]
fn decade_is_number_and_nendai() {
    assert_paths(
        &shared_ctx(),
        &[(
            "1980年代前半 - 中盤に当たる。",
            "1980(せんきゅうひゃくはちじゅう) 年代(ねんだい) 前半(ぜんはん) 中盤(ちゅうばん) に(に) 当たる(あたる)",
        )],
    );
}

/// A day of the month before 付 reads it づけ.
#[test]
fn tsuke_after_a_date() {
    assert_paths(
        &shared_ctx(),
        &[(
            "2010年2月22日付の官報で公示された。",
            "2010年(にせんじゅうねん) 2月(にがつ) 22日(にじゅうににち) 付(づけ/つき) の(の) 官報(かんぽう) で(で) 公示された(こうじ された)",
        )],
    );
}

/// Words right whole after a number, and the same words with no number
/// before them, are left alone.
#[test]
fn words_not_in_the_table_are_left_alone() {
    assert_paths(
        &shared_ctx(),
        &[
            ("4年ぶりの来日です。", "4(よん) 年ぶり(ねんぶり) の(の) 来日(らいにち) です(です)"),
            ("日中は暑いです。", "日中(にっちゅう) は(は) 暑いです(あついです)"),
            ("20代の女性です。", "20代(にじゅうだい) の(の) 女性(じょせい) です(です)"),
        ],
    );
}

/// Off under match_ichiran: ichiran's path for the same sentences.
#[test]
fn match_ichiran_keeps_ichirans_path() {
    assert_paths(
        &shared_match_ichiran_ctx(),
        &[
            (
                "1日中履いても自然な感じ。",
                "1(いち) 日中(にっちゅう) 履いても(はいても) 自然(しぜん) な(な) 感じ(かんじ)",
            ),
            (
                "1980年代前半 - 中盤に当たる。",
                "1980年(せんきゅうひゃくはちじゅうねん) 代(だい) 前半(ぜんはん) 中盤(ちゅうばん) に(に) 当たる(あたる)",
            ),
        ],
    );
}
