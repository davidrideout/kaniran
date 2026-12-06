//! Not in ichiran, which looks up every unmatched katakana word through its
//! hiragana spelling and accepts any dictionary-form entry
//! (`find-word-as-hiragana`, `dict.lisp:592`): トム becomes 富む "to be
//! rich", イラン becomes 要らん, ジャン becomes じゃん.
//!
//! kaniran keeps that match only for the kinds of word people do write in
//! katakana: キミ, ココ, モウ, イイ, the particles of katakana prose (ノ, ヲ,
//! ニ), and words the dictionary marks as usually written in kana (コト,
//! モン). Everything else stays unknown text, or the katakana word's own
//! entry when it has one.

use crate::conn::kani_backend::KaniBackend;
use crate::conn::kani_context::KaniranContext;
use crate::conn::KaniDbError;
use crate::dict::kani_explanatory_n::kani_is_verb_tag;
use crate::dict::scoring::score::get_non_arch_posi;
use crate::dict::text_classes::find_word_as_hiragana;

const KANI_LONG_MATCH_LENGTH: usize = 5;

/// True when the katakana word `katakana` may be read as entry `seq`, which
/// was found through the hiragana spelling.
///
/// - verb: no (トム → 富む, アル → 有る)
/// - particle: only one kana long (ノ, ヲ; not ジャン → じゃん, ケン → けん)
/// - pronoun, adverb, interjection, い-adjective: yes (キミ, モウ, マア, イイ)
/// - five or more kana: yes, too long for a chance match (ホッカイドウ,
///   タンジュン, オバチャン)
/// - expression: no (イラン → 要らん)
/// - anything else: only when a sense is marked "usually written in kana"
///   (コト → 事 yes; ルイ → 類, サン → さん no)
pub fn kani_katakana_fallback_allowed(
    ctx: &KaniranContext,
    katakana: &str,
    seq: i32,
) -> Result<bool, KaniDbError> {
    let tags = get_non_arch_posi(ctx, &[seq])?;
    let has_tag = |wanted: &[&str]| tags.iter().any(|tag| wanted.contains(&tag.as_str()));
    if tags.iter().any(|tag| kani_is_verb_tag(tag)) {
        return Ok(false);
    }
    if has_tag(&["prt"]) && katakana.chars().count() == 1 {
        return Ok(true);
    }
    if has_tag(&["pn", "adv", "int", "adj-i", "adj-ix"]) {
        return Ok(true);
    }
    if katakana.chars().count() >= KANI_LONG_MATCH_LENGTH {
        return Ok(true);
    }
    if has_tag(&["prt", "exp"]) {
        return Ok(false);
    }
    Ok(!ctx.store.uk_sense_ids(&[seq])?.is_empty())
}

/// True when the hiragana spelling of the katakana word `katakana` is in the
/// dictionary. When it is, and the full lookup of the word still returns
/// nothing, every match was refused by [`kani_katakana_fallback_allowed`];
/// such a word stays one unknown word. Without that ヤマト is cut into
/// ヤマ + ト and サイモン into サイ + モン.
pub fn kani_katakana_word_has_hiragana_entry(
    ctx: &KaniranContext,
    katakana: &str,
) -> Result<bool, KaniDbError> {
    Ok(!find_word_as_hiragana(ctx, katakana, &[], None)?.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{kani_katakana_fallback_allowed, kani_katakana_word_has_hiragana_entry};

    /// Each pair is a katakana word of the 252k corpus and the entry its
    /// hiragana spelling reaches; the comment gives the entry's kind.
    #[test]
    fn allowed_by_kind_of_entry() {
        let ctx = crate::test_support::shared_ctx();
        let allowed = |katakana: &str, seq: i32| {
            kani_katakana_fallback_allowed(&ctx, katakana, seq).expect("lookup")
        };
        assert!(!allowed("トム", 1496740)); // 富む, verb
        assert!(!allowed("イラン", 2719580)); // 要らん, expression (also "usually kana")
        assert!(!allowed("ジャン", 2135280)); // じゃん, particle of two kana
        assert!(!allowed("デス", 1628500)); // です, copula
        assert!(!allowed("ダ", 2089020)); // だ, copula
        assert!(!allowed("ルイ", 1555910)); // 塁, noun written in kanji
        assert!(!allowed("カレン", 1191250)); // 可憐, な-adjective written in kanji
        assert!(!allowed("アンナ", 1000590)); // あんな, pre-noun adjective
        assert!(allowed("ノ", 1469800)); // の, particle of one kana
        assert!(allowed("ヲ", 2029010)); // を, particle of one kana
        assert!(allowed("キミ", 1247250)); // 君, pronoun
        assert!(allowed("ココ", 1288810)); // ここ, pronoun
        assert!(allowed("アナタ", 1223615)); // あなた, pronoun
        assert!(allowed("イイ", 2820690)); // いい, い-adjective
        assert!(allowed("コト", 1313580)); // 事, noun marked "usually kana"
        assert!(allowed("ホッカイドウ", 1520810)); // 北海道, noun in kanji, six kana
    }

    /// やまと, とむ and さいもん are dictionary readings; てにす is not.
    #[test]
    fn hiragana_entry_of_a_katakana_word() {
        let ctx = crate::test_support::shared_ctx();
        let has_entry = |katakana: &str| {
            kani_katakana_word_has_hiragana_entry(&ctx, katakana).expect("lookup")
        };
        assert!(has_entry("ヤマト"));
        assert!(has_entry("トム"));
        assert!(has_entry("サイモン"));
        assert!(!has_entry("テニス"));
    }
}
