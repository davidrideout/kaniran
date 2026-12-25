//! Not in ichiran. One-kanji suffixes and prefixes read as such next to a
//! noun: 帰国後 is 後 (ご), not 後 (あと); 高エネルギー is 高 (こう), not 高
//! (たか). Off under the `match_ichiran` setting.

use std::ops::Range;
use std::sync::Arc;

use crate::characters::kani_char_kinds::{kani_is_katakana, kani_is_numeral};
use crate::dict::grammar::synergy::{
    def_generic_synergy_body, filter_in_seq_set, filter_is_noun, DefGenericSynergyOpts, Synergy,
};
use crate::dict::kani_lite_segment::KaniLiteSegment;
use crate::dict::kani_lite_segment_list::KaniLiteSegmentList;
use crate::dict::scoring::score::{cull_segments, Segment};
use crate::kanji::kani_furigana::kani_is_kanji;

/// Entry ids of the suffix reading of single kanji that follow a noun:
/// 帰国後, 終了時, 生態学者.
const KANI_KANJI_SUFFIX_SEQS: &[i32] = &[
    2147630, // 後 (ご)
    2098290, // 内 (ない)
    2020680, // 時 (じ)
    2153760, // 者 (しゃ)
    1554840, // 力 (りょく)
    2153790, // 名 (めい)
    1409150, // 体 (たい)
    2227930, // 外 (がい)
    2254010, // 形 (けい)
    1352170, // 上 (じょう)
    2159100, // 下 (か)
    KANI_SUFFIX_SAN,
    2109010, // 器 (き)
    2855971, // 船 (せん)
    2080730, // 戦 (せん)
    1429740, // 長 (ちょう)
    KANI_SUFFIX_JIN,
    KANI_SUFFIX_TOU,
    2773260, // 車 (しゃ)
    2088010, // 城 (じょう)
    2188520, // 値 (ち)
    KANI_SUFFIX_BUTSU,
    2273780, // 所 (しょ)
    2085750, // 港 (こう)
    2087990, // 湖 (こ)
    1441830, // 伝 (でん)
    2057030, // 訳 (やく)
    1992130, // 源 (げん)
    2701230, // 病 (びょう)
    KANI_SUFFIX_HA,
    2220820, // 薬 (やく)
    2153780, // 水 (すい)
    2787310, // 紙 (し)
    1621290, // 素 (そ)
    2106250, // 産 (さん)
    2179300, // 弾 (だん)
    2723660, // 邸 (てい)
    2836325, // 罪 (ざい)
    2658320, // 則 (そく)
    1581310, // 側 (がわ)
    2248580, // 土 (ど)
    1525260, // 末 (まつ)
    1328810, // 種 (しゅ)
];

/// 人 (じん).
const KANI_SUFFIX_JIN: i32 = 1366410;
/// 物 (ぶつ).
const KANI_SUFFIX_BUTSU: i32 = 2095920;
/// 山 (さん).
const KANI_SUFFIX_SAN: i32 = 2085690;
/// 島 (とう).
const KANI_SUFFIX_TOU: i32 = 2085760;
/// 波 (は).
const KANI_SUFFIX_HA: i32 = 2844141;

/// Entry ids of the prefix reading of single kanji that come before a noun:
/// 高エネルギー, 重武装, 要注目, 小部隊, 土休日.
const KANI_KANJI_PREFIX_SEQS: &[i32] = &[
    2183260, // 高 (こう)
    2108240, // 重 (じゅう)
    2188720, // 要 (よう)
    2083540, // 小 (しょう)
    KANI_PREFIX_DO,
];

/// 土 (ど).
const KANI_PREFIX_DO: i32 = 2248580;

/// True for a one-character word with an entry of
/// [`KANI_KANJI_SUFFIX_SEQS`] or [`KANI_KANJI_PREFIX_SEQS`].
pub(crate) fn kani_is_kanji_affix(segment: &Segment) -> bool {
    segment.end - segment.start == 1
        && segment.info.as_ref().is_some_and(|info| {
            info.seq_set
                .iter()
                .any(|seq| KANI_KANJI_SUFFIX_SEQS.contains(seq) || KANI_KANJI_PREFIX_SEQS.contains(seq))
        })
}

/// [`cull_segments`], with every [`kani_is_kanji_affix`] word kept: 港
/// (こう) scores 5 beside 港 (みなと) 22.
pub(crate) fn kani_cull_keeping_affixes(segments: Vec<Segment>) -> Vec<Segment> {
    let affixes: Vec<Segment> = segments.iter().filter(|segment| kani_is_kanji_affix(segment)).cloned().collect();
    let mut kept = cull_segments(segments);
    for affix in affixes {
        if !kept.iter().any(|segment| kani_same_entries(segment, &affix)) {
            kept.push(affix);
        }
    }
    kept
}

/// True when two segments carry the same entries.
fn kani_same_entries(left: &Segment, right: &Segment) -> bool {
    match (&left.info, &right.info) {
        (Some(left_info), Some(right_info)) => left_info.seq_set == right_info.seq_set,
        _ => false,
    }
}

/// True for a noun that is neither a conjugated form nor a compound and is
/// written with kanji or katakana.
fn kani_is_plain_written_noun(segment: &Arc<KaniLiteSegment>) -> bool {
    filter_is_noun(segment)
        && segment.conj_types.is_empty()
        && segment.compound_end_text.is_none()
        && segment
            .text
            .chars()
            .any(|character| kani_is_kanji(character) || (kani_is_katakana(character) && character != 'ー'))
}

/// Highest score of the words of `list` that `filter` takes.
fn kani_top_score(list: &KaniLiteSegmentList, filter: impl Fn(&Arc<KaniLiteSegment>) -> bool) -> Option<i32> {
    list.segments.iter().filter(|segment| filter(segment)).filter_map(|segment| segment.score).max()
}

/// True when the text of `l` and `r` is one dictionary word, or two words
/// that meet at one of `splits` and score more than `score` together.
fn kani_has_better_cut(
    l: &KaniLiteSegmentList,
    r: &KaniLiteSegmentList,
    mut splits: Range<usize>,
    score: Option<i32>,
) -> bool {
    let Some(cover) = l.word_cover.as_ref() else {
        return false;
    };
    cover.has_word(l.start, r.end)
        || score.is_some_and(|score| {
            splits.any(|split| match (cover.top_score(l.start, split), cover.top_score(split, r.end)) {
                (Some(left), Some(right)) => left + right > score,
                _ => false,
            })
        })
}

/// Bonus 30 for a noun ([`kani_is_plain_written_noun`]) followed by a
/// suffix of [`KANI_KANJI_SUFFIX_SEQS`]: 帰国後. 起訴された後 and 仕事の後
/// keep 後 (あと).
///
/// - 人 (じん) not after a numeral: 数百人.
/// - 物 (ぶつ) not after katakana: スポーツ物 is もの.
/// - 山 (さん), 島 (とう) and 波 (は) only after katakana: サイパン島, but
///   小宮 + 山 やま.
/// - No bonus when noun and suffix together are one dictionary word (副長),
///   or cut in two other words score more: 日本 104 + 国内 163 against 日本国
///   221 + 内 18. The first of the two has at least two characters.
pub fn kani_synergy_noun_kanji_suffix(
    l: &KaniLiteSegmentList,
    r: &KaniLiteSegmentList,
) -> Vec<(Arc<KaniLiteSegmentList>, Synergy, Arc<KaniLiteSegmentList>)> {
    if l.kani_match_ichiran || l.end != r.start || r.end - r.start != 1 {
        return vec![];
    }
    let is_suffix = filter_in_seq_set(KANI_KANJI_SUFFIX_SEQS);
    if !r.segments.iter().any(&is_suffix) || !l.segments.iter().any(kani_is_plain_written_noun) {
        return vec![];
    }
    let score = kani_top_score(l, |_| true).zip(kani_top_score(r, &is_suffix)).map(|(noun, suffix)| noun + suffix);
    if kani_has_better_cut(l, r, l.start + 2..l.end, score) {
        return vec![];
    }
    let noun_ends_in =
        |test: fn(char) -> bool| l.segments.iter().any(|noun| noun.text.chars().last().is_some_and(test));
    let after_numeral = noun_ends_in(kani_is_numeral);
    let after_katakana = noun_ends_in(kani_is_katakana);
    def_generic_synergy_body(
        l,
        r,
        kani_is_plain_written_noun,
        |segment| {
            let has_entry = |seq: i32| segment.seq_set.contains(&seq);
            is_suffix(segment)
                && !(after_numeral && has_entry(KANI_SUFFIX_JIN))
                && !(after_katakana && has_entry(KANI_SUFFIX_BUTSU))
                && (after_katakana || ![KANI_SUFFIX_SAN, KANI_SUFFIX_TOU, KANI_SUFFIX_HA].into_iter().any(has_entry))
        },
        &DefGenericSynergyOpts {
            description: Some("noun+kanji suffix"),
            connector: "",
            score: 30,
        },
    )
}

/// Bonus 30 for a prefix of [`KANI_KANJI_PREFIX_SEQS`] before a noun
/// ([`kani_is_plain_written_noun`]) of two or more characters: 高 (こう) +
/// オレイン酸. 高橋 keeps 高 (たか).
///
/// - 土 (ど) only before a noun starting with 日, 休 or 祝: 土休日; 土主体 is
///   つち.
/// - No bonus when prefix and noun together are one dictionary word, or cut
///   in two other words score more: 小動物 + 好き against 小 + 動物好き.
pub fn kani_synergy_kanji_prefix_noun(
    l: &KaniLiteSegmentList,
    r: &KaniLiteSegmentList,
) -> Vec<(Arc<KaniLiteSegmentList>, Synergy, Arc<KaniLiteSegmentList>)> {
    if l.kani_match_ichiran || l.end != r.start || l.end - l.start != 1 {
        return vec![];
    }
    let is_prefix = filter_in_seq_set(KANI_KANJI_PREFIX_SEQS);
    if r.end - r.start < 2 || !l.segments.iter().any(&is_prefix) {
        return vec![];
    }
    let score = kani_top_score(l, &is_prefix).zip(kani_top_score(r, |_| true)).map(|(prefix, noun)| prefix + noun);
    if kani_has_better_cut(l, r, r.start + 1..r.end, score) {
        return vec![];
    }
    let after_do = l.segments.iter().any(|segment| segment.seq_set.contains(&KANI_PREFIX_DO));
    def_generic_synergy_body(
        l,
        r,
        &is_prefix,
        |segment| {
            kani_is_plain_written_noun(segment)
                && r.end - r.start >= 2
                && (!after_do || segment.text.starts_with(['日', '休', '祝']))
        },
        &DefGenericSynergyOpts {
            description: Some("one-kanji prefix+noun"),
            connector: "",
            score: 30,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::kani_number_tests::lite_lists;
    use crate::test_support::shared_ctx;

    /// The bonus `synergy` gives the words `left` and `right`, next to each
    /// other in `chunk`; None when it does not fire.
    fn bonus(synergy: crate::dict::grammar::synergy::SynergyFn, chunk: &str, left: &str, right: &str) -> Option<i32> {
        let lists = lite_lists(&shared_ctx(), chunk);
        let pair_start = chunk.find(&format!("{left}{right}")).expect("pair in chunk");
        let start = chunk[..pair_start].chars().count();
        let middle = start + left.chars().count();
        let end = middle + right.chars().count();
        let list_at = |from: usize, to: usize| {
            lists.iter().find(|list| (list.start, list.end) == (from, to)).expect("word found in chunk")
        };
        let found = synergy(list_at(start, middle), list_at(middle, end));
        assert!(found.len() <= 1);
        found.first().map(|(_right, synergy, _left)| synergy.score)
    }

    #[test]
    fn suffix_bonus_needs_a_noun_and_a_suffix() {
        for (chunk, left, right, expected) in [
            ("帰国後に日本人として初の物理学教授になった後に", "帰国", "後", Some(30)),
            // 卒業後 is one dictionary word
            ("大学卒業後の1982年に電通映画社に入社", "卒業", "後", None),
            // が is no suffix; 降った is a verb form
            ("雨が降った後は植物がすくすく育つ", "植物", "が", None),
            ("雨が降った後は植物がすくすく育つ", "降った", "後", None),
        ] {
            assert_eq!(bonus(kani_synergy_noun_kanji_suffix, chunk, left, right), expected, "{left} + {right}");
        }
    }

    #[test]
    fn prefix_bonus_needs_a_prefix_and_a_longer_noun() {
        for (chunk, left, right, expected) in [
            ("アスタチン211は細胞殺傷性の高エネルギーの", "高", "エネルギー", Some(30)),
            // 音 is one character; が is no prefix
            ("高音楽器", "高", "音", None),
            ("雨が降った後は植物がすくすく育つ", "が", "降った", None),
        ] {
            assert_eq!(bonus(kani_synergy_kanji_prefix_noun, chunk, left, right), expected, "{left} + {right}");
        }
    }
}
