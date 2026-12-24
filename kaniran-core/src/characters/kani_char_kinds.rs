//! Not in ichiran. Character tests shared by kaniran's own rules.

/// An ASCII or full-width digit.
pub(crate) fn kani_is_digit(character: char) -> bool {
    character.is_ascii_digit() || ('０'..='９').contains(&character)
}

/// A digit or a numeral kanji: 〇 to 九, 十, 百, 千, 万, 億, 数, 何, 幾.
pub(crate) fn kani_is_numeral(character: char) -> bool {
    kani_is_digit(character) || "〇一二三四五六七八九十百千万億数何幾".contains(character)
}

/// A hiragana character or one of its marks (ゝ, ゞ).
pub(crate) fn kani_is_hiragana(character: char) -> bool {
    matches!(character, '\u{3041}'..='\u{309F}')
}

/// A katakana character or ー.
pub(crate) fn kani_is_katakana(character: char) -> bool {
    matches!(character, 'ァ'..='ヺ' | 'ー')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The characters of `text` for which `test` holds.
    fn holding(text: &str, test: fn(char) -> bool) -> String {
        text.chars().filter(|&character| test(character)).collect()
    }

    #[test]
    fn character_kinds() {
        // 2階の約１０畳の和室で; 数十人のデモ隊
        assert_eq!(holding("2階の約１０畳", kani_is_digit), "2１０");
        assert_eq!(holding("数十人のデモ隊が2、3回", kani_is_numeral), "数十23");
        assert_eq!(holding("お菓子のコーナー、ほゞ", kani_is_hiragana), "おのほゞ");
        assert_eq!(holding("お菓子のコーナー・ヴァ", kani_is_katakana), "コーナーヴァ");
    }
}
