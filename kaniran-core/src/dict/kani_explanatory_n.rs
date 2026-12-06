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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::path::{find_best_path, join_substring_words, PathElement};
    use crate::dict::word_info::word_info_from_segment_list;

    /// The segment lists of the best path for `chunk`, a stretch of a
    /// sentence with no punctuation or spaces in it, at beam limit 5.
    fn best_path_lists(chunk: &str) -> Vec<SegmentList> {
        let ctx = crate::test_support::shared_ctx();
        let mut lists = join_substring_words(&ctx, chunk).expect("join_substring_words");
        let paths = find_best_path(&ctx, &mut lists, chunk.chars().count(), Some(5)).expect("find_best_path");
        let (best_path, _score) = paths.into_iter().next().expect("at least one path");
        best_path
            .into_iter()
            .filter_map(|element| match element {
                PathElement::SegmentList(list) => Some(list),
                PathElement::Synergy(_) => None,
            })
            .collect()
    }

    /// The text of `chunk` that `list` covers.
    fn list_text(chunk: &str, list: &SegmentList) -> String {
        chunk.chars().skip(list.start).take(list.end - list.start).collect()
    }

    /// The position in `lists` of the `occurrence`-th word spelled `word`
    /// (0 = first).
    fn index_of(chunk: &str, lists: &[SegmentList], word: &str, occurrence: usize) -> usize {
        lists
            .iter()
            .enumerate()
            .filter(|(_position, list)| list_text(chunk, list) == word)
            .map(|(position, _list)| position)
            .nth(occurrence)
            .unwrap_or_else(|| {
                let words: Vec<String> = lists.iter().map(|list| list_text(chunk, list)).collect();
                panic!("no word {word:?} number {occurrence} in {words:?}")
            })
    }

    /// [`list_end`] of the word spelled `word` on the best path of `chunk`.
    fn end_of(chunk: &str, word: &str) -> WordEnd {
        let ctx = crate::test_support::shared_ctx();
        let lists = best_path_lists(chunk);
        let position = index_of(chunk, &lists, word, 0);
        list_end(&ctx, &lists[position]).expect("list_end")
    }

    /// [`n_is_no`] for the `occurrence`-th ん on the best path of `chunk`.
    fn nth_n_is_no(chunk: &str, occurrence: usize) -> bool {
        let ctx = crate::test_support::shared_ctx();
        let lists = best_path_lists(chunk);
        let references: Vec<&SegmentList> = lists.iter().collect();
        let position = index_of(chunk, &lists, "ん", occurrence);
        let rest: String = chunk.chars().skip(lists[position].end).collect();
        n_is_no(&ctx, &references, position, &rest).expect("n_is_no")
    }

    fn empty_list(start: usize, end: usize) -> SegmentList {
        SegmentList { segments: Vec::new(), start, end, top: None, matches: 0 }
    }

    #[test]
    fn verb_tags_exclude_the_noun_and_transitivity_tags() {
        for tag in ["v1", "v5r", "v5k-s", "vk", "vs-i", "vs-s", "vz"] {
            assert!(kani_is_verb_tag(tag), "{tag}");
        }
        for tag in ["vs", "vt", "vi", "n", "adj-i", "adv", "exp", ""] {
            assert!(!kani_is_verb_tag(tag), "{tag}");
        }
    }

    #[test]
    fn predicate_tags_are_verbs_and_i_adjectives() {
        for tag in ["adj-i", "adj-ix", "aux-adj", "v1", "v5u", "vk"] {
            assert!(is_predicate_tag(tag), "{tag}");
        }
        for tag in ["adj-na", "adj-no", "adj-pn", "adj-f", "aux", "aux-v", "n", "vs", "vt", "vi", "prt"] {
            assert!(!is_predicate_tag(tag), "{tag}");
        }
    }

    #[test]
    fn copula_starts_cover_da_de_ja_and_leave_out_jan() {
        for rest in ["だ", "だよ", "だろう", "だけど", "です", "でしょう", "で", "じゃない", "じゃ", "ぢゃない"] {
            assert!(starts_with_copula(rest), "{rest}");
        }
        for rest in ["じゃん", "じゃんか", "の", "のか", "か", "ば", "なはれ", ""] {
            assert!(!starts_with_copula(rest), "{rest}");
        }
    }

    #[test]
    fn left_of_is_the_previous_list_only_when_it_touches() {
        let first = empty_list(0, 2);
        let touching = empty_list(2, 3);
        let after_a_hole = empty_list(5, 6);
        let lists = [&first, &touching, &after_a_hole];
        assert!(left_of(&lists, 0).is_none());
        assert_eq!(left_of(&lists, 1).map(|list| (list.start, list.end)), Some((0, 2)));
        // unknown text at 3-5 separates the two
        assert!(left_of(&lists, 2).is_none());
    }

    #[test]
    fn list_has_seq_looks_at_every_segment_of_the_list() {
        // 決まって is tied between the adverb (1951150) and the て form of 決まる
        let chunk = "見たからに決まってんじゃん";
        let lists = best_path_lists(chunk);
        let kimatte = &lists[index_of(chunk, &lists, "決まって", 0)];
        assert!(kimatte.segments.len() >= 2, "{}", kimatte.segments.len());
        assert!(list_has_seq(kimatte, &[1951150]));
        assert!(!list_has_seq(kimatte, &[KANI_NA_SEQ]));
        assert!(!list_has_seq(kimatte, &[]));
    }

    #[test]
    fn plain_verb_and_adjective_forms_end_plain() {
        // past
        assert_eq!(end_of("屋上から星を眺めたんだ", "眺めた"), WordEnd::Plain);
        // negative non-past
        assert_eq!(end_of("本当に知らないんだ", "知らない"), WordEnd::Plain);
        // polite non-past
        assert_eq!(end_of("このまま絶好調で行きますんで", "行きます"), WordEnd::Plain);
        // dictionary-form verb
        assert_eq!(end_of("この線の終点まで行くんだよ", "行く"), WordEnd::Plain);
        // dictionary-form い-adjective
        assert_eq!(end_of("母は毎日とても忙しいんです", "忙しい"), WordEnd::Plain);
        // potential
        assert_eq!(end_of("強気になれないんだよねと子から聞いていたから", "なれない"), WordEnd::Plain);
    }

    #[test]
    fn compounds_end_as_their_last_word_does() {
        // 話して + いた
        assert_eq!(end_of("話してたっていうんだ", "話してた"), WordEnd::Plain);
        // 無理 + しなくて + もいい
        assert_eq!(end_of("そなんに無理しなくてもいいんじゃない", "無理しなくてもいい"), WordEnd::Plain);
        // 見て + いられ: a continuative
        assert_eq!(end_of("恥ずかしくて見てられん", "見てられ"), WordEnd::Other);
    }

    #[test]
    fn set_phrases_that_end_in_a_plain_form_end_plain() {
        // っていう [conj]
        assert_eq!(end_of("話してたっていうんだ", "っていう"), WordEnd::Plain);
        // 変わった [adj-f]
        assert_eq!(end_of("世界は変わったんだ", "変わった"), WordEnd::Plain);
        // 安くつく [exp,v5k]
        assert_eq!(end_of("結果的には安くつくんじゃないかと思うんですよね", "安くつく"), WordEnd::Plain);
        // すべく [exp,conj] ends in く; what keeps the ん after it is the ば
        // that follows (see n_before_ba_is_not_no)
        assert_eq!(end_of("罪すべくんば罪せよと", "すべく"), WordEnd::Plain);
    }

    #[test]
    fn te_forms_end_te_and_a_tie_takes_the_te_reading() {
        assert_eq!(end_of("僕今隠れてんだ", "隠れて"), WordEnd::Te);
        assert_eq!(end_of("知ってんの", "知って"), WordEnd::Te);
        // adverb 決まって OR て form of 決まる
        assert_eq!(end_of("見たからに決まってんじゃん", "決まって"), WordEnd::Te);
    }

    #[test]
    fn nouns_particles_counters_and_pronouns_end_other() {
        assert_eq!(end_of("私たちは科学者なんだ", "科学者"), WordEnd::Other);
        assert_eq!(end_of("私たちは科学者なんだ", "な"), WordEnd::Other);
        assert_eq!(end_of("3分しかないわ", "3分"), WordEnd::Other);
        assert_eq!(end_of("詳細記事はこちらん", "こちら"), WordEnd::Other);
    }

    #[test]
    fn n_after_a_plain_form_is_no() {
        assert!(nth_n_is_no("屋上から星を眺めたんだ", 0));
        assert!(nth_n_is_no("母は毎日とても忙しいんです", 0));
        assert!(nth_n_is_no("このまま絶好調で行きますんで", 0));
        // both ん of one chunk
        assert!(nth_n_is_no("結果的には安くつくんじゃないかと思うんですよね", 0));
        assert!(nth_n_is_no("結果的には安くつくんじゃないかと思うんですよね", 1));
    }

    #[test]
    fn n_before_ba_is_not_no() {
        // すべく ends Plain; the ば after ん decides
        assert!(!nth_n_is_no("罪すべくんば罪せよと", 0));
    }

    #[test]
    fn n_after_noun_plus_na_is_no() {
        assert!(nth_n_is_no("私たちは科学者なんだ", 0));
        // トム is unknown text, so nothing touches な on its left
        assert!(nth_n_is_no("昨日メアリーにキスしたのはトムなんだ", 0));
    }

    #[test]
    fn n_after_na_that_starts_the_chunk_or_follows_a_particle_is_not_no() {
        assert!(!nth_n_is_no("なんだ", 0));
        assert!(!nth_n_is_no("これはなんでしょう", 0));
    }

    #[test]
    fn n_after_a_te_form_is_no_only_before_the_copula() {
        assert!(nth_n_is_no("僕今隠れてんだ", 0));
        // の follows
        assert!(!nth_n_is_no("知ってんの", 0));
        // じゃん follows
        assert!(!nth_n_is_no("見たからに決まってんじゃん", 0));
    }

    #[test]
    fn n_after_any_other_word_or_at_the_start_is_not_no() {
        // after a pronoun
        assert!(!nth_n_is_no("詳細記事はこちらん", 0));
        // negative ん after a continuative
        assert!(!nth_n_is_no("恥ずかしくて見てられん", 0));
        // じゃ + ん: the second ん of the chunk
        assert!(!nth_n_is_no("見たからに決まってんじゃん", 1));
        // ず is unknown text, so ん is the first word of the path
        assert!(!nth_n_is_no("ずん", 0));
    }

    /// The word info of the first ん on the best path of `chunk`, before and
    /// after [`kani_explanatory_n`].
    fn relabelled(chunk: &str, edit: impl FnOnce(&mut WordInfo)) -> (WordInfo, WordInfo) {
        let ctx = crate::test_support::shared_ctx();
        let lists = best_path_lists(chunk);
        let references: Vec<&SegmentList> = lists.iter().collect();
        let position = index_of(chunk, &lists, "ん", 0);
        let mut before = word_info_from_segment_list(&ctx, &lists[position]).expect("word info");
        edit(&mut before);
        let after = kani_explanatory_n(&ctx, chunk, &references, position, before.clone()).expect("relabel");
        (before, after)
    }

    #[test]
    fn relabel_changes_the_entry_and_keeps_text_reading_and_score() {
        let (before, after) = relabelled("屋上から星を眺めたんだ", |_| ());
        assert_eq!(before.seq, Some(WordInfoSeq::Single(KANI_N_SEQ)));
        assert_eq!(before.true_text.as_deref(), Some("ん"));
        assert_eq!(after.seq, Some(WordInfoSeq::Single(KANI_NO_SEQ)));
        assert_eq!(after.true_text.as_deref(), Some("の"));
        assert_eq!(after.text, "ん");
        assert_eq!(format!("{:?}", after.kana), format!("{:?}", before.kana));
        assert_eq!(after.score, before.score);
        assert_eq!((after.start, after.end), (before.start, before.end));
    }

    #[test]
    fn relabel_leaves_n_alone_where_it_is_not_no() {
        let (before, after) = relabelled("知ってんの", |_| ());
        assert_eq!(before.seq, Some(WordInfoSeq::Single(KANI_N_SEQ)));
        assert_eq!(after.seq, before.seq);
        assert_eq!(after.true_text, before.true_text);
    }

    #[test]
    fn relabel_skips_tied_words_other_spellings_and_other_entries() {
        // each of these stands where the relabel would otherwise apply
        let (before, after) = relabelled("屋上から星を眺めたんだ", |word| word.alternative = true);
        assert_eq!(after.seq, Some(WordInfoSeq::Single(KANI_N_SEQ)));
        assert_eq!(after.true_text, before.true_text);

        let (before, after) = relabelled("屋上から星を眺めたんだ", |word| word.text = "うん".to_string());
        assert_eq!(after.seq, Some(WordInfoSeq::Single(KANI_N_SEQ)));
        assert_eq!(after.true_text, before.true_text);

        let (before, after) = relabelled("屋上から星を眺めたんだ", |word| {
            word.seq = Some(WordInfoSeq::Single(2849370));
        });
        assert_eq!(after.seq, Some(WordInfoSeq::Single(2849370)));
        assert_eq!(after.true_text, before.true_text);
    }
}
