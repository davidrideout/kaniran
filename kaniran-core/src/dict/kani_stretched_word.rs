//! Not in ichiran, which finds a word stretched with ー only when the
//! dictionary lists that spelling: すごーい and ちょーだい are found,
//! たーんと, いただきまーす, そーだね and 頑張ろうー are not.
//!
//! kaniran looks such a word up again with each ー run after a hiragana
//! character dropped or written as the vowel it stretches, and offers every
//! entry found as a proxy that keeps the text as written. A run at the end of
//! the word counts too: ふつー is found as ふつう, でしたー as でした. Without
//! the kanji form, 頑張ろうー would be read as 頑 + 張 + ろうー.
//!
//! A run at the end of the word also joins whatever word the text before it
//! is, grammar compounds included: 持ってますー is 持ってます with the ー, where
//! the dictionary alone would give 持って + ますー (鱒, trout).

use crate::conn::kani_context::KaniranContext;
use crate::conn::KaniDbError;
use crate::dict::dao::SimpleText;
use crate::dict::kani_word::{KaniSimpleTextDispatchEnum, KaniWordDispatchEnum};
use crate::dict::path::find_word_full;
use crate::dict::readings::{find_word, FindWordRows};
use crate::dict::text_classes::{CompoundText, ProxyText};

/// Most spellings tried for one word: a word with three stretched vowels
/// already has up to 27.
const KANI_MAX_STRETCH_SPELLINGS: usize = 16;

/// Kana whose ー at the end of a word is a stretched particle or て-form,
/// never a written-out vowel: くれよー is くれよ, not くれよう; ないよー is
/// not 内容; してー is not 指定.
const KANI_STRETCHED_PARTICLE_ENDINGS: &str = "よねなさわぞぜのてで";

/// The vowels a ー after `kana` may stand for: あ after か, い after き,
/// う after く; え or い after け (ねえ, せんせい); う or お after こ
/// (どうも, とおい). None after ん and っ.
fn kani_stretched_vowels(kana: char) -> &'static [char] {
    const ROW_A: &str = "あかさたなはまやらわがざだばぱぁゃゎ";
    const ROW_I: &str = "いきしちにひみりぎじぢびぴぃ";
    const ROW_U: &str = "うくすつぬふむゆるぐずづぶぷぅゅゔ";
    const ROW_E: &str = "えけせてねへめれげぜでべぺぇ";
    const ROW_O: &str = "おこそとのほもよろをごぞどぼぽぉょ";
    if ROW_A.contains(kana) {
        &['あ']
    } else if ROW_I.contains(kana) {
        &['い']
    } else if ROW_U.contains(kana) {
        &['う']
    } else if ROW_E.contains(kana) {
        &['え', 'い']
    } else if ROW_O.contains(kana) {
        &['う', 'お']
    } else {
        &[]
    }
}

/// The spellings of the kana word `word` with each run of ー that follows a
/// hiragana character dropped or replaced by one vowel: たーんと → たんと,
/// たあんと; そーだね → そだね, そうだね, そおだね; ふつー → ふつ, ふつう.
/// 頑張ろうー → 頑張ろう, 頑張ろうう. A run at the end of the word after a
/// [`KANI_STRETCHED_PARTICLE_ENDINGS`] kana is only dropped: くれよー →
/// くれよ. Empty when the word has no such run (コーヒー, ーと).
pub fn kani_stretch_spellings(word: &str) -> Vec<String> {
    if !word.contains('ー') {
        return Vec::new();
    }
    let characters: Vec<char> = word.chars().collect();
    let mut spellings: Vec<String> = vec![String::new()];
    let mut stretched = false;
    let mut position = 0;
    while position < characters.len() {
        let character = characters[position];
        if character != 'ー' {
            for spelling in &mut spellings {
                spelling.push(character);
            }
            position += 1;
            continue;
        }
        let run_start = position;
        while position < characters.len() && characters[position] == 'ー' {
            position += 1;
        }
        let after_hiragana = run_start > 0 && ('ぁ'..='ゖ').contains(&characters[run_start - 1]);
        if !after_hiragana {
            for spelling in &mut spellings {
                spelling.extend(&characters[run_start..position]);
            }
            continue;
        }
        stretched = true;
        let stretched_kana = characters[run_start - 1];
        let particle_end =
            position == characters.len() && KANI_STRETCHED_PARTICLE_ENDINGS.contains(stretched_kana);
        let vowels = if particle_end { &[] } else { kani_stretched_vowels(stretched_kana) };
        let mut next: Vec<String> = Vec::new();
        for spelling in &spellings {
            next.push(spelling.clone());
            for vowel in vowels {
                let mut with_vowel = spelling.clone();
                with_vowel.push(*vowel);
                next.push(with_vowel);
            }
        }
        let mut unique: Vec<String> = Vec::new();
        for spelling in next {
            if !unique.contains(&spelling) {
                unique.push(spelling);
            }
        }
        unique.truncate(KANI_MAX_STRETCH_SPELLINGS);
        spellings = unique;
    }
    if stretched {
        spellings
    } else {
        Vec::new()
    }
}

/// Every dictionary entry found under a [`kani_stretch_spellings`] spelling
/// of `word`, once per entry, as a proxy whose text is `word`. The kana is
/// `word` for a kana word and the entry's reading of the spelling for a
/// word with kanji (頑張ろうー: がんばろう).
pub fn kani_stretched_word_proxies(
    ctx: &KaniranContext,
    word: &str,
) -> Result<Vec<ProxyText>, KaniDbError> {
    let mut proxies: Vec<ProxyText> = Vec::new();
    for spelling in kani_stretch_spellings(word) {
        let rows = find_word(ctx, &spelling, false)?;
        let sources: Vec<KaniSimpleTextDispatchEnum> = match rows.as_ref() {
            FindWordRows::Kana(rows) => rows.iter().cloned().map(KaniSimpleTextDispatchEnum::Kana).collect(),
            FindWordRows::Kanji(rows) => rows.iter().cloned().map(KaniSimpleTextDispatchEnum::Kanji).collect(),
        };
        for source in sources {
            if proxies.iter().any(|proxy| proxy.source.seq() == source.seq()) {
                continue;
            }
            let kana = match &source {
                KaniSimpleTextDispatchEnum::Kanji(_) => match source.get_kana(ctx)? {
                    Some(reading) => reading,
                    None => continue,
                },
                _ => word.to_string(),
            };
            proxies.push(ProxyText {
                text: word.to_string(),
                kana,
                source: Box::new(source),
                state: SimpleText::default(),
            });
        }
    }
    Ok(proxies)
}

/// The text a stretched proxy stands for: たんと for the proxy たーんと from
/// [`kani_stretched_word_proxies`], すかねぇ for the proxy すかねぇー from
/// [`kani_stretched_end_words`] (itself a proxy for すかねえ). `None` for
/// every other word: a katakana word read through its hiragana spelling
/// (ラーメン → らーめん), ichiran's colloquial forms (じゃねー for じゃない).
pub fn kani_stretched_source_text(reading: &KaniWordDispatchEnum) -> Option<&str> {
    let KaniWordDispatchEnum::Proxy(proxy) = reading else {
        return None;
    };
    if !proxy.text.contains('ー') {
        return None;
    }
    let source = match proxy.source.as_ref() {
        KaniSimpleTextDispatchEnum::Kanji(kanji) => kanji.text.as_ref(),
        KaniSimpleTextDispatchEnum::Kana(kana) => kana.text.as_ref(),
        KaniSimpleTextDispatchEnum::Proxy(inner) => inner.text.as_str(),
    };
    let stretched = kani_without_final_stretch(&proxy.text) == Some(source)
        || kani_stretch_spellings(&proxy.text).iter().any(|spelling| spelling == source);
    stretched.then_some(source)
}

/// Number of ー at the end of `part` that follow a hiragana character:
/// 持ってますー → 1, でしたーー → 2. 0 when the end is not such a run (コーヒー,
/// でした) or the run is all of `part`.
pub fn kani_final_stretch_length(part: &str) -> usize {
    let run = part.chars().rev().take_while(|&character| character == 'ー').count();
    let before = part.chars().rev().nth(run);
    match before {
        Some(character) if run > 0 && ('ぁ'..='ゖ').contains(&character) => run,
        _ => 0,
    }
}

/// `text` without its final ー run after hiragana (持ってますー → 持ってます).
/// None when `text` does not end in such a run.
fn kani_without_final_stretch(text: &str) -> Option<&str> {
    let stretch_length = kani_final_stretch_length(text);
    if stretch_length == 0 {
        return None;
    }
    let base_length = text.chars().count() - stretch_length;
    let base_bytes = text.char_indices().nth(base_length).map_or(text.len(), |(index, _)| index);
    Some(&text[..base_bytes])
}

/// `word` with `stretch` (a run of ー) added to its end. A word from the
/// dictionary becomes a proxy for it; a compound gets the run on its text,
/// its kana and its last word. None for a counter.
fn kani_stretch_word_end(
    ctx: &KaniranContext,
    word: KaniWordDispatchEnum,
    stretch: &str,
) -> Result<Option<KaniWordDispatchEnum>, KaniDbError> {
    let source = match word {
        KaniWordDispatchEnum::Kanji(kanji) => KaniSimpleTextDispatchEnum::Kanji(kanji),
        KaniWordDispatchEnum::Kana(kana) => KaniSimpleTextDispatchEnum::Kana(kana),
        KaniWordDispatchEnum::Proxy(proxy) => KaniSimpleTextDispatchEnum::Proxy(proxy),
        KaniWordDispatchEnum::Counter(_) => return Ok(None),
        KaniWordDispatchEnum::Compound(mut compound) => {
            let Some(last) = compound.words.pop() else {
                return Ok(None);
            };
            let Some(stretched_last) = kani_stretch_word_end(ctx, last, stretch)? else {
                return Ok(None);
            };
            compound.words.push(stretched_last);
            compound.text.push_str(stretch);
            compound.kana.push_str(stretch);
            return Ok(Some(KaniWordDispatchEnum::Compound(compound)));
        }
    };
    let text = match &source {
        KaniSimpleTextDispatchEnum::Kanji(kanji) => format!("{}{stretch}", kanji.text),
        KaniSimpleTextDispatchEnum::Kana(kana) => format!("{}{stretch}", kana.text),
        KaniSimpleTextDispatchEnum::Proxy(proxy) => format!("{}{stretch}", proxy.text),
    };
    let Some(kana) = source.get_kana(ctx)? else {
        return Ok(None);
    };
    Ok(Some(KaniWordDispatchEnum::Proxy(ProxyText {
        text,
        kana: format!("{kana}{stretch}"),
        source: Box::new(source),
        state: SimpleText::default(),
    })))
}

/// Every word the text `part` is without its final ー run, with the run
/// added back to its end (持ってますー → 持ってます + ー, でしたー → でした + ー).
/// `part_end` is the position in the sentence where `part` ends; the
/// lookup of the shorter text ends where the run starts. Empty when `part`
/// does not end in a ー run after hiragana.
pub fn kani_stretched_end_words(
    ctx: &KaniranContext,
    part: &str,
    part_end: usize,
) -> Result<Vec<KaniWordDispatchEnum>, KaniDbError> {
    let Some(base) = kani_without_final_stretch(part) else {
        return Ok(Vec::new());
    };
    let stretch = &part[base.len()..];
    let stretch_length = stretch.chars().count();
    let base_ctx = ctx.with_suffix_next_end(Some((part_end - stretch_length) as i32));
    let mut stretched: Vec<KaniWordDispatchEnum> = Vec::new();
    for word in find_word_full(&base_ctx, base, false, None)? {
        if let Some(word) = kani_stretch_word_end(ctx, word, stretch)? {
            stretched.push(word);
        }
    }
    Ok(stretched)
}

/// The text a compound from [`kani_stretched_end_words`] is scored by: its
/// text without the final ー run its last word was given (持ってますー →
/// 持ってます). None for any other compound.
pub fn kani_stretched_compound_text(compound: &CompoundText) -> Option<&str> {
    let last = compound.words.last()?;
    kani_stretched_source_text(last)?;
    kani_without_final_stretch(&compound.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_is_dropped_or_written_as_its_vowel() {
        assert_eq!(kani_stretch_spellings("たーんと"), ["たんと", "たあんと"]);
        assert_eq!(kani_stretch_spellings("いただきまーす"), ["いただきます", "いただきまあす"]);
        assert_eq!(kani_stretch_spellings("すーごい"), ["すごい", "すうごい"]);
    }

    #[test]
    fn e_row_and_o_row_try_two_vowels() {
        assert_eq!(kani_stretch_spellings("そーだね"), ["そだね", "そうだね", "そおだね"]);
        assert_eq!(kani_stretch_spellings("ねーちゃん"), ["ねちゃん", "ねえちゃん", "ねいちゃん"]);
        assert_eq!(kani_stretch_spellings("ちょーだい"), ["ちょだい", "ちょうだい", "ちょおだい"]);
    }

    #[test]
    fn stretch_after_n_or_small_tsu_is_only_dropped() {
        assert_eq!(kani_stretch_spellings("うんーと"), ["うんと"]);
        assert_eq!(kani_stretch_spellings("あっーち"), ["あっち"]);
    }

    #[test]
    fn a_run_of_marks_is_one_stretch() {
        assert_eq!(kani_stretch_spellings("そーーだね"), ["そだね", "そうだね", "そおだね"]);
    }

    #[test]
    fn two_stretches_give_every_combination() {
        assert_eq!(
            kani_stretch_spellings("あーあーい"),
            ["ああい", "あああい", "ああああい"]
        );
    }

    #[test]
    fn spellings_stop_at_the_limit() {
        assert_eq!(kani_stretch_spellings("そーそーそーだ").len(), KANI_MAX_STRETCH_SPELLINGS);
    }

    #[test]
    fn stretch_at_the_end_of_the_word_is_tried_too() {
        assert_eq!(kani_stretch_spellings("ふつー"), ["ふつ", "ふつう"]);
        assert_eq!(kani_stretch_spellings("でしたー"), ["でした", "でしたあ"]);
        assert_eq!(kani_stretch_spellings("せんせー"), ["せんせ", "せんせえ", "せんせい"]);
        assert_eq!(kani_stretch_spellings("そーだねー"), ["そだね", "そうだね", "そおだね"]);
    }

    #[test]
    fn stretched_particle_at_the_end_is_only_dropped() {
        assert_eq!(kani_stretch_spellings("くれよー"), ["くれよ"]);
        assert_eq!(kani_stretch_spellings("してー"), ["して"]);
        assert_eq!(kani_stretch_spellings("ないのー"), ["ないの"]);
    }

    #[test]
    fn stretched_particle_inside_the_word_still_tries_its_vowel() {
        assert_eq!(kani_stretch_spellings("よーく"), ["よく", "ようく", "よおく"]);
    }

    #[test]
    fn mark_at_the_start_of_the_word_is_kept() {
        assert!(kani_stretch_spellings("ーと").is_empty());
    }

    #[test]
    fn long_vowel_mark_in_katakana_is_kept() {
        assert!(kani_stretch_spellings("コーヒー").is_empty());
        assert!(kani_stretch_spellings("ラーメン").is_empty());
    }

    #[test]
    fn word_with_kanji_is_stretched_after_its_kana() {
        assert_eq!(kani_stretch_spellings("頑張ろうー"), ["頑張ろう", "頑張ろうう"]);
        assert_eq!(kani_stretch_spellings("食べたーい"), ["食べたい", "食べたあい"]);
    }

    #[test]
    fn long_vowel_mark_after_kanji_is_kept() {
        assert!(kani_stretch_spellings("本当ーに").is_empty());
    }

    #[test]
    fn word_without_a_mark_has_no_spellings() {
        assert!(kani_stretch_spellings("たんと").is_empty());
    }

    fn kana_row(ctx: &KaniranContext, text: &str, seq: i32) -> KaniSimpleTextDispatchEnum {
        let rows = find_word(ctx, text, false).expect("find_word");
        let FindWordRows::Kana(rows) = rows.as_ref() else {
            panic!("{text} has no kana rows");
        };
        let row = rows.iter().find(|row| row.seq == seq).unwrap_or_else(|| panic!("{text} has no row {seq}"));
        KaniSimpleTextDispatchEnum::Kana(row.clone())
    }

    fn proxy(text: &str, source: KaniSimpleTextDispatchEnum) -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Proxy(ProxyText {
            text: text.to_string(),
            kana: text.to_string(),
            source: Box::new(source),
            state: SimpleText::default(),
        })
    }

    #[test]
    fn kana_word_is_found_under_its_spelling_and_keeps_its_text() {
        let ctx = crate::test_support::shared_ctx();
        let proxies = kani_stretched_word_proxies(&ctx, "たーんと").unwrap();
        let tanto = proxies.iter().find(|proxy| proxy.source.seq() == 2164900).expect("たんと");
        assert_eq!(tanto.text, "たーんと");
        assert_eq!(tanto.kana, "たーんと");
    }

    #[test]
    fn word_with_kanji_is_found_with_the_entry_s_reading() {
        let ctx = crate::test_support::shared_ctx();
        let proxies = kani_stretched_word_proxies(&ctx, "頑張ろうー").unwrap();
        let ganbarou = proxies.iter().find(|proxy| proxy.source.seq() == 2804980).expect("頑張ろう");
        assert_eq!(ganbarou.text, "頑張ろうー");
        assert_eq!(ganbarou.kana, "がんばろう");
    }

    #[test]
    fn word_without_a_stretch_finds_no_proxies() {
        let ctx = crate::test_support::shared_ctx();
        assert!(kani_stretched_word_proxies(&ctx, "たんと").unwrap().is_empty());
    }

    #[test]
    fn final_stretch_joins_the_word_before_it() {
        let ctx = crate::test_support::shared_ctx();
        let words = kani_stretched_end_words(&ctx, "でしたー", 4).unwrap();
        let deshita = words
            .iter()
            .find_map(|word| match word {
                KaniWordDispatchEnum::Proxy(proxy) if proxy.source.seq() == 12319710 => Some(proxy),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no でした in {words:?}"));
        assert_eq!(deshita.text, "でしたー");
        assert_eq!(deshita.kana, "でしたー");
    }

    #[test]
    fn word_without_a_final_stretch_joins_nothing() {
        let ctx = crate::test_support::shared_ctx();
        assert!(kani_stretched_end_words(&ctx, "たーんと", 4).unwrap().is_empty());
        assert!(kani_stretched_end_words(&ctx, "でした", 3).unwrap().is_empty());
    }

    #[test]
    fn stretched_proxy_is_scored_as_the_text_beneath_it() {
        let ctx = crate::test_support::shared_ctx();
        let tanto = kana_row(&ctx, "たんと", 2164900);
        assert_eq!(kani_stretched_source_text(&proxy("たーんと", tanto.clone())), Some("たんと"));

        let inner = ProxyText {
            text: "たんと".to_string(),
            kana: "たんと".to_string(),
            source: Box::new(tanto),
            state: SimpleText::default(),
        };
        let nested = proxy("たんとー", KaniSimpleTextDispatchEnum::Proxy(inner));
        assert_eq!(kani_stretched_source_text(&nested), Some("たんと"));
    }

    #[test]
    fn other_words_are_scored_as_they_are() {
        let ctx = crate::test_support::shared_ctx();
        let tanto = kana_row(&ctx, "たんと", 2164900);
        assert_eq!(kani_stretched_source_text(&tanto.to_word()), None);
        assert_eq!(kani_stretched_source_text(&proxy("タント", tanto)), None);

        // a katakana word read through its hiragana spelling
        let sugoi = kana_row(&ctx, "すごーい", 1374550);
        assert_eq!(kani_stretched_source_text(&proxy("スゴーイ", sugoi)), None);

        // ichiran's colloquial form of ない
        let nai = kana_row(&ctx, "ない", 1529520);
        assert_eq!(kani_stretched_source_text(&proxy("ねー", nai)), None);
    }

    #[test]
    fn text_without_its_final_stretch() {
        assert_eq!(kani_without_final_stretch("持ってますー"), Some("持ってます"));
        assert_eq!(kani_without_final_stretch("でしたーー"), Some("でした"));
        assert_eq!(kani_without_final_stretch("たーんと"), None);
        assert_eq!(kani_without_final_stretch("コーヒー"), None);
    }

    #[test]
    fn final_stretch_after_hiragana_is_counted() {
        assert_eq!(kani_final_stretch_length("持ってますー"), 1);
        assert_eq!(kani_final_stretch_length("でしたーー"), 2);
    }

    #[test]
    fn final_stretch_needs_hiragana_before_it() {
        assert_eq!(kani_final_stretch_length("コーヒー"), 0);
        assert_eq!(kani_final_stretch_length("本当ー"), 0);
        assert_eq!(kani_final_stretch_length("ーー"), 0);
    }

    #[test]
    fn word_without_a_final_stretch_has_none() {
        assert_eq!(kani_final_stretch_length("でした"), 0);
        assert_eq!(kani_final_stretch_length("たーんと"), 0);
    }
}
