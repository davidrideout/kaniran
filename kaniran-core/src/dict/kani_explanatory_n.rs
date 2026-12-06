//! Not in ichiran. ん between a predicate and だ / です is the particle の
//! (1469800) said short: 行くんだ, 忙しいんです, 科学者なんだ. ichiran shows
//! that ん as entry 2139720, whose first sense is "yes; yeah".
//!
//! The word boundaries and scores stay as the path search left them; only
//! the entry shown for ん changes.

use crate::conn::kani_context::KaniranContext;
use crate::conn::KaniDbError;
use crate::dict::accessors::word_conj_data;
use crate::dict::counters::methods::{seq, text};
use crate::dict::kani_word::KaniWordDispatchEnum;
use crate::dict::path::SegmentList;
use crate::dict::scoring::score::get_non_arch_posi;
use crate::dict::word_info::{WordInfo, WordInfoSeq};

const KANI_N_SEQ: i32 = 2139720;
const KANI_NO_SEQ: i32 = 1469800;
const KANI_NO_TEXT: &str = "の";
const KANI_NA_SEQ: i32 = 2029110;

/// The suffix もいい of てもいい (a kaniran entry with no senses).
const KANI_MO_II_SEQ: i32 = 900001;

/// Conjugation types whose forms take の directly: 行く / 行かない (1),
/// 行った (2), 行ける (5), 行かれる (6), 行かせる (7), 行かせられる (8),
/// 行かす (53).
const KANI_PLAIN_CONJ_TYPES: &[i32] = &[1, 2, 5, 6, 7, 8, 53];

/// Conjunctive (~te). 隠れてんだ stands for 隠れてるんだ.
const KANI_TE_CONJ_TYPE: i32 = 3;

/// Particles after which な + ん is 何 (これはなんでしょう).
const KANI_NAN_PARTICLE_SEQS: &[i32] = &[
    2028920, // は
    2028930, // が
    2029010, // を
    2028940, // も
    2028990, // に
    1008490, // と
    2028950, // とは
    2215430, // には
    2086960, // って
];

/// Tags of set phrases that can end in a plain verb or adjective form.
const KANI_PHRASE_TAGS: &[&str] = &["exp", "conj", "adj-pn", "adj-f", "aux"];

/// Last characters of a plain non-past or past form: 言う, かもしれない,
/// そう言った.
const KANI_PLAIN_ENDINGS: &[char] = &[
    'い', 'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'た', 'だ',
];

/// The last word of a compound, or the word itself.
fn last_word(word: &KaniWordDispatchEnum) -> &KaniWordDispatchEnum {
    match word {
        KaniWordDispatchEnum::Compound(compound) => match compound.words.last() {
            Some(last) => last_word(last),
            None => word,
        },
        _ => word,
    }
}

/// A verb tag: v1, v5r, vk, vs-i. vs (a noun that takes する), vt and vi
/// are not.
pub(crate) fn kani_is_verb_tag(tag: &str) -> bool {
    tag.starts_with('v') && !matches!(tag, "vs" | "vt" | "vi")
}

/// A verb or い-adjective tag: v1, v5r, vk, vs-i, adj-i, adj-ix, aux-adj.
fn is_predicate_tag(tag: &str) -> bool {
    matches!(tag, "adj-i" | "adj-ix" | "aux-adj") || kani_is_verb_tag(tag)
}

/// How `word` ends, as far as の is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WordEnd {
    /// A plain form: 行く, 行った, 行かない, 強い, 思っている.
    Plain,
    /// A て form: 隠れて, やって.
    Te,
    Other,
}

fn word_end(ctx: &KaniranContext, word: &KaniWordDispatchEnum) -> Result<WordEnd, KaniDbError> {
    let last = last_word(word);
    if matches!(last, KaniWordDispatchEnum::Counter(_)) {
        return Ok(WordEnd::Other);
    }
    let conj_types: Vec<i32> = word_conj_data(ctx, last)?
        .iter()
        .filter_map(|conj_data| conj_data.prop.as_ref().map(|prop| prop.conj_type))
        .collect();
    if !conj_types.is_empty() {
        return Ok(if conj_types.iter().any(|conj_type| KANI_PLAIN_CONJ_TYPES.contains(conj_type)) {
            WordEnd::Plain
        } else if conj_types.contains(&KANI_TE_CONJ_TYPE) {
            WordEnd::Te
        } else {
            WordEnd::Other
        });
    }
    let Some(WordInfoSeq::Single(word_seq)) = seq(last) else {
        return Ok(WordEnd::Other);
    };
    if word_seq == KANI_MO_II_SEQ {
        return Ok(WordEnd::Plain);
    }
    let tags = get_non_arch_posi(ctx, &[word_seq])?;
    if tags.iter().any(|tag| is_predicate_tag(tag)) {
        return Ok(WordEnd::Plain);
    }
    // A set phrase with no verb or adjective tag: という, かもしれない,
    // っていう, そう言う, 変わった.
    if tags.iter().any(|tag| KANI_PHRASE_TAGS.contains(&tag.as_str()))
        && text(last).chars().last().is_some_and(|last_char| KANI_PLAIN_ENDINGS.contains(&last_char))
    {
        return Ok(WordEnd::Plain);
    }
    Ok(WordEnd::Other)
}

/// The best [`WordEnd`] over the segments of `list`: Plain, else Te.
fn list_end(ctx: &KaniranContext, list: &SegmentList) -> Result<WordEnd, KaniDbError> {
    let mut best = WordEnd::Other;
    for segment in &list.segments {
        match word_end(ctx, &segment.word)? {
            WordEnd::Plain => return Ok(WordEnd::Plain),
            WordEnd::Te => best = WordEnd::Te,
            WordEnd::Other => {}
        }
    }
    Ok(best)
}

fn list_has_seq(list: &SegmentList, seqs: &[i32]) -> bool {
    list.segments.iter().any(|segment| {
        matches!(seq(&segment.word), Some(WordInfoSeq::Single(word_seq)) if seqs.contains(&word_seq))
    })
}

/// The list right before `lists[index]`, when no unknown text lies between.
fn left_of<'a>(lists: &[&'a SegmentList], index: usize) -> Option<&'a SegmentList> {
    let previous = *lists.get(index.checked_sub(1)?)?;
    (previous.end == lists[index].start).then_some(previous)
}

/// True when `rest` starts a form of だ: だ, です, だろう, でしょう, じゃない,
/// だけど. じゃん is left out: 決まってんじゃん stands for 決まってるじゃん.
fn starts_with_copula(rest: &str) -> bool {
    ["だ", "で", "じゃ", "ぢゃ"].iter().any(|prefix| rest.starts_with(prefix))
        && !rest.starts_with("じゃん")
}

/// True when the ん at `lists[index]` is the particle の. `rest` is the
/// text right after that ん.
fn n_is_no(
    ctx: &KaniranContext,
    lists: &[&SegmentList],
    index: usize,
    rest: &str,
) -> Result<bool, KaniDbError> {
    // ずんば, べくんば: the old conditional.
    if rest.starts_with('ば') {
        return Ok(false);
    }
    let Some(left) = left_of(lists, index) else {
        return Ok(false);
    };
    // 科学者 + な + ん. な + ん that starts the text, or follows は / が, is 何.
    if list_has_seq(left, &[KANI_NA_SEQ]) && left.end - left.start == 1 {
        if left.start == 0 {
            return Ok(false);
        }
        return Ok(match left_of(lists, index - 1) {
            Some(before_na) => !list_has_seq(before_na, KANI_NAN_PARTICLE_SEQS),
            None => true,
        });
    }
    Ok(match list_end(ctx, left)? {
        WordEnd::Plain => true,
        WordEnd::Te => starts_with_copula(rest),
        WordEnd::Other => false,
    })
}

/// Shows ん (2139720) as の (1469800) when it follows a predicate: a plain
/// verb or adjective form, noun + な, or a て form before だ / です. `chunk`
/// is the text the path covers, `lists` holds the path's segment lists in
/// order, and `word_info` was built from `lists[index]`.
pub fn kani_explanatory_n(
    ctx: &KaniranContext,
    chunk: &str,
    lists: &[&SegmentList],
    index: usize,
    mut word_info: WordInfo,
) -> Result<WordInfo, KaniDbError> {
    if word_info.alternative
        || word_info.text != "ん"
        || word_info.seq != Some(WordInfoSeq::Single(KANI_N_SEQ))
    {
        return Ok(word_info);
    }
    let rest = chunk
        .char_indices()
        .nth(lists[index].end)
        .map_or("", |(byte_index, _)| &chunk[byte_index..]);
    if n_is_no(ctx, lists, index, rest)? {
        word_info.seq = Some(WordInfoSeq::Single(KANI_NO_SEQ));
        word_info.true_text = Some(KANI_NO_TEXT.to_string());
    }
    Ok(word_info)
}
