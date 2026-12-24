//! Not in ichiran, which reads only whole numbers written without marks:
//! 1,000 and 4.8 are not numbers to it, and 080 is read はち. kaniran reads
//! a number with thousands commas as the whole number (1,000 せん), a
//! decimal digit by digit after てん (4.8 よんてんはち, 2.5万 にてんごまん),
//! a bare number with a leading zero digit by digit (080 ぜろはちぜろ), 0 as
//! ぜろ, a time as hours and minutes (21:30 にじゅういちじさんじゅっぷん) and
//! a date with its year as year, month and day (2010/07/27
//! にせんじゅうねんしちがつにじゅうしちにち).

use super::constants::{DIGIT_TO_KANA, POWER_TO_KANA};

/// How kaniran reads a number of a counter or a bare number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KaniNumberForm {
    /// The number's value, as ichiran reads it: 1,000 せん, 14 じゅうよん.
    Whole,
    /// Digit by digit, 0 as ぜろ: a bare number with a leading zero
    /// (`"080"` ぜろはちぜろ).
    Digitwise,
    /// A decimal: the integer part as a number, てん, then each digit after
    /// the point, then a power after them. `decimals` holds the digits after
    /// the point (`"8"` for 4.8); `power` the exponent of a 万, 億 or 兆
    /// after them (`Some(4)` for 2.5万).
    Decimal { decimals: String, power: Option<u8> },
    /// A time: the hour, minute and second as written (`"21:00"` →
    /// `{ hour: "21", minute: "00", second: None }`). `find_counter` reads
    /// each with its counter (時, 分, 秒) and keeps the result as `Spoken`.
    Time { hour: String, minute: String, second: Option<String> },
    /// A date with its year (`"2010/07/27"` → `{ year: "2010", month:
    /// "07", day: "27" }`), read with 年, 月 and 日 into `Spoken`.
    Date { year: String, month: String, day: String },
    /// The whole reading, worked out from a time or a date:
    /// `Spoken("にじゅういちじ")` for 21:00.
    Spoken(String),
}

/// The power kanji a decimal may end with, by exponent.
const KANI_DECIMAL_POWERS: [(char, u8); 3] = [('万', 4), ('億', 8), ('兆', 12)];

/// The text `parse_number` reads for `number_text`, and how to read it.
/// `bare` is true for a number with no counter after it.
///
/// - `"1,000"` → `("1000", Whole)`; `"3,000万"` → `("3000万", Whole)`
/// - `"4.8"` → `("4", Decimal { decimals: "8", power: None })`
/// - `"2.5万"` → `("2", Decimal { decimals: "5", power: Some(4) })`
/// - `"080"`, bare → `("080", Digitwise)`; with a counter → `Whole`
/// - a decimal followed by anything but one power kanji (`"2.5千"`) is
///   returned whole, for `parse_number` to refuse.
/// - `"21:00"` → `("21", Time { .. })`; `"2010/07/27"` → `("2010", Date { .. })`
pub fn kani_number_parts(number_text: &str, bare: bool) -> (String, KaniNumberForm) {
    if let Some(parts) = kani_time_or_date(number_text) {
        return parts;
    }
    let without_commas: String = number_text.chars().filter(|&character| character != ',').collect();
    let Some((integer, after_point)) = without_commas.split_once('.') else {
        let digitwise = bare
            && without_commas.chars().count() > 1
            && without_commas.starts_with(['0', '０'])
            && !number_text.contains(',')
            && without_commas.chars().all(|character| kani_digit_value(character).is_some());
        let form = if digitwise { KaniNumberForm::Digitwise } else { KaniNumberForm::Whole };
        return (without_commas, form);
    };
    let decimals: String = after_point
        .chars()
        .take_while(|&character| kani_digit_value(character).is_some())
        .collect();
    let rest: Vec<char> = after_point.chars().skip(decimals.chars().count()).collect();
    let power = match rest.as_slice() {
        [] => None,
        [kanji] => match KANI_DECIMAL_POWERS.iter().find(|(power_kanji, _)| power_kanji == kanji) {
            Some((_, exponent)) => Some(*exponent),
            None => return (without_commas, KaniNumberForm::Whole),
        },
        _ => return (without_commas, KaniNumberForm::Whole),
    };
    if decimals.is_empty() || integer.is_empty() {
        return (without_commas, KaniNumberForm::Whole);
    }
    (integer.to_string(), KaniNumberForm::Decimal { decimals, power })
}

/// A time (`h:mm`, `h:mm:ss`) or a date with its year (`yyyy/m/d`,
/// `yyyy.m.d`, `yyyy-m-d`) as `parse_number`'s text and form; `None` for
/// anything else. The shapes are the ones the word split lets through.
fn kani_time_or_date(number_text: &str) -> Option<(String, KaniNumberForm)> {
    let is_digits = |part: &str| !part.is_empty() && part.chars().all(|character| kani_digit_value(character).is_some());
    let time_parts: Vec<&str> = number_text.split(':').collect();
    if (2..=3).contains(&time_parts.len()) && time_parts.iter().all(|part| is_digits(part)) {
        let form = KaniNumberForm::Time {
            hour: time_parts[0].to_string(),
            minute: time_parts[1].to_string(),
            second: time_parts.get(2).map(|second| (*second).to_string()),
        };
        return Some((time_parts[0].to_string(), form));
    }
    let date_parts: Vec<&str> = number_text.split(['/', '.', '-', '−', '－']).collect();
    if date_parts.len() == 3 && date_parts.iter().all(|part| is_digits(part)) && date_parts[0].chars().count() == 4 {
        let form = KaniNumberForm::Date {
            year: date_parts[0].to_string(),
            month: date_parts[1].to_string(),
            day: date_parts[2].to_string(),
        };
        return Some((date_parts[0].to_string(), form));
    }
    None
}

/// Reading of one digit after a decimal point or in a digit-by-digit
/// number: 0 is ぜろ.
fn kani_digit_kana(digit: char) -> &'static str {
    match kani_digit_value(digit) {
        Some(0) => "ぜろ",
        Some(value) => DIGIT_TO_KANA[value as usize],
        None => "",
    }
}

/// `digits` read one by one: `"080"` → ぜろはちぜろ.
pub fn kani_digitwise_kana(digits: &str) -> String {
    digits.chars().map(kani_digit_kana).collect()
}

/// A decimal read aloud: `integer_kana` (the integer part's reading; 0 is
/// れい), てん, each digit of `decimals`, then the power. The integer part
/// ends short before てん where it ends in いち, はち or じゅう:
///
/// - `(4, "よん", "8", None)` → よんてんはち
/// - `(1, "いち", "544", None)` → いってんごよんよん
/// - `(0, "れい", "5", None)` → れいてんご
/// - `(2, "に", "5", Some(4))` → にてんごまん
pub fn kani_decimal_kana(integer: u128, integer_kana: &str, decimals: &str, power: Option<u8>) -> String {
    let mut kana = if integer == 0 { "れい".to_string() } else { integer_kana.to_string() };
    let shortened = ["いち", "はち", "じゅう"].iter().any(|ending| kana.ends_with(ending));
    if integer != 0 && shortened {
        kana.pop();
        kana.push('っ');
    }
    kana.push_str("てん");
    kana.push_str(&kani_digitwise_kana(decimals));
    if let Some(exponent) = power {
        if let Some((_, power_kana)) = POWER_TO_KANA.iter().find(|(power_exponent, _)| *power_exponent == exponent) {
            kana.push_str(power_kana);
        }
    }
    kana
}

/// The number a counter's sound change goes by for a decimal: the power
/// when there is one (2.5万本 like 万本), else the last digit read (1.5本
/// like 5本, 2.1本 like 1本).
pub fn kani_decimal_sound_number(decimals: &str, power: Option<u8>) -> u128 {
    if let Some(exponent) = power {
        return 10u128.pow(u32::from(exponent));
    }
    decimals
        .chars()
        .last()
        .and_then(kani_digit_value)
        .map_or(0, u128::from)
}

/// Value of an ASCII or full-width digit.
fn kani_digit_value(digit: char) -> Option<u32> {
    digit
        .to_digit(10)
        .or_else(|| ('０'..='９').contains(&digit).then(|| digit as u32 - '０' as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_commas_are_dropped_for_the_value() {
        // kyoto: 人口820,654人
        assert_eq!(kani_number_parts("820,654", true), ("820654".to_string(), KaniNumberForm::Whole));
        assert_eq!(kani_number_parts("3,000万", false), ("3000万".to_string(), KaniNumberForm::Whole));
    }

    #[test]
    fn decimal_keeps_its_digits_and_power() {
        assert_eq!(
            kani_number_parts("4.8", true),
            ("4".to_string(), KaniNumberForm::Decimal { decimals: "8".to_string(), power: None })
        );
        assert_eq!(
            kani_number_parts("2.5万", false),
            ("2".to_string(), KaniNumberForm::Decimal { decimals: "5".to_string(), power: Some(4) })
        );
        assert_eq!(
            kani_number_parts("1,000.25", true),
            ("1000".to_string(), KaniNumberForm::Decimal { decimals: "25".to_string(), power: None })
        );
    }

    #[test]
    fn decimal_with_other_kanji_after_is_left_for_parse_number_to_refuse() {
        assert_eq!(kani_number_parts("2.5千", false), ("2.5千".to_string(), KaniNumberForm::Whole));
        assert_eq!(kani_number_parts("2.5万5", false), ("2.5万5".to_string(), KaniNumberForm::Whole));
    }

    #[test]
    fn leading_zero_reads_digitwise_only_when_bare() {
        // 担当直通 080-1653-0367
        assert_eq!(kani_number_parts("080", true), ("080".to_string(), KaniNumberForm::Digitwise));
        assert_eq!(kani_number_parts("080", false), ("080".to_string(), KaniNumberForm::Whole));
        assert_eq!(kani_number_parts("0", true), ("0".to_string(), KaniNumberForm::Whole));
        assert_eq!(kani_number_parts("10", true), ("10".to_string(), KaniNumberForm::Whole));
    }

    #[test]
    fn time_and_date_are_split_into_their_parts() {
        // kyoto: 毎週日曜日の21:00 - 21:54に放送され
        assert_eq!(
            kani_number_parts("21:54", true),
            (
                "21".to_string(),
                KaniNumberForm::Time { hour: "21".to_string(), minute: "54".to_string(), second: None }
            )
        );
        assert_eq!(
            kani_number_parts("16:32:05", true),
            (
                "16".to_string(),
                KaniNumberForm::Time {
                    hour: "16".to_string(),
                    minute: "32".to_string(),
                    second: Some("05".to_string())
                }
            )
        );
        // kwdlc: ２０１０／０７／２７業務・財務
        assert_eq!(
            kani_number_parts("2010/07/27", true),
            (
                "2010".to_string(),
                KaniNumberForm::Date { year: "2010".to_string(), month: "07".to_string(), day: "27".to_string() }
            )
        );
        // a decimal is not a date
        assert_eq!(
            kani_number_parts("10.13", true),
            ("10".to_string(), KaniNumberForm::Decimal { decimals: "13".to_string(), power: None })
        );
    }

    #[test]
    fn digitwise_reading_uses_zero_as_zero() {
        assert_eq!(kani_digitwise_kana("080"), "ぜろはちぜろ");
        assert_eq!(kani_digitwise_kana("0367"), "ぜろさんろくなな");
    }

    #[test]
    fn decimal_reading_shortens_ichi_hachi_juu_before_ten() {
        // kwdlc: 季節調整済指数９１．１ (gold きゅうじゅういちてんいち; spoken きゅうじゅういってんいち)
        assert_eq!(kani_decimal_kana(91, "きゅうじゅういち", "1", None), "きゅうじゅういってんいち");
        assert_eq!(kani_decimal_kana(4, "よん", "8", None), "よんてんはち");
        // 1.544Mbps
        assert_eq!(kani_decimal_kana(1, "いち", "544", None), "いってんごよんよん");
        assert_eq!(kani_decimal_kana(8, "はち", "5", None), "はってんご");
        assert_eq!(kani_decimal_kana(10, "じゅう", "5", None), "じゅってんご");
        assert_eq!(kani_decimal_kana(6, "ろく", "5", None), "ろくてんご");
        assert_eq!(kani_decimal_kana(0, "れい", "5", None), "れいてんご");
        assert_eq!(kani_decimal_kana(3, "さん", "0", None), "さんてんぜろ");
        assert_eq!(kani_decimal_kana(2, "に", "5", Some(4)), "にてんごまん");
    }

    #[test]
    fn decimal_sound_number_is_the_last_digit_or_the_power() {
        assert_eq!(kani_decimal_sound_number("5", None), 5);
        assert_eq!(kani_decimal_sound_number("21", None), 1);
        assert_eq!(kani_decimal_sound_number("0", None), 0);
        assert_eq!(kani_decimal_sound_number("5", Some(4)), 10_000);
    }
}
