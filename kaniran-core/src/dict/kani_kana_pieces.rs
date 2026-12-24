//! Not in ichiran. Segment filters against kana text cut into pieces where
//! the grammar does not allow them. Off under the `match_ichiran` setting.
//!
//! - A te-form spelled like a sentence-final particle + って (なって, よって,
//!   ねって) right after a finished verb, adjective or phrase is the
//!   particle and the quoting って: 呼ぶな + って, いいことなんだよ + って.
//! - The text is not cut after a sentence-final particle or the copula that
//!   starts a common hiragana verb or adjective: だまして, not だ + まして;
//!   よすぎる, not よ + すぎる; は + なされなかった, not はな + されなかった.
//! - ん (yes, the explanatory ん, the negative ん) does not follow a noun
//!   when a word takes it in: ぽつん, not ぽつ + ん; お前 + ん家, not お前 +
//!   ん + 家.

use std::sync::Arc;

use crate::characters::kani_char_kinds::kani_is_hiragana;
use crate::dict::grammar::segfilter::def_segfilter_must_follow_body;
use crate::dict::kani_lite_segment::{KaniLiteSegment, POS_NOUN, POS_PN};
use crate::dict::kani_lite_segment_list::{make_kani_lite_segment_list_from, KaniLiteSegmentList};
use crate::dict::path::SegmentList;
use crate::dict::scoring::score::Segment;

/// Te-forms whose text is a sentence-final particle followed by って:
/// なって (成る), よって (寄る, 酔う), わって (割る), ねって (練る), さって (去る).
const KANI_PARTICLE_QUOTE_TEXTS: &[&str] = &["なって", "よって", "わって", "ねって", "さって"];

/// Conjugation type of the te-form (+conj-te+ in ichiran's conj.csv).
const KANI_CONJ_TE: i32 = 3;

/// Conjugation types that end a clause: non-past (1) and past (2).
const KANI_FINISHED_CONJ_TYPES: &[i32] = &[1, 2];

/// Endings that make any word a finished clause: the copula and the polite
/// forms (だ, です, ます, だった, でした, でしょう, だろう, ません).
const KANI_FINISHED_ENDINGS: &[&str] = &["だ", "です", "ます", "だった", "でした", "でしょう", "だろう", "ません"];

/// True for a part of speech of a verb, an i-adjective, the copula or an
/// auxiliary: v1, v5k, vs-i, adj-i, cop, aux-v; not vs (a noun taking する),
/// vt or vi.
fn kani_is_predicate_tag(tag: &str) -> bool {
    (tag.starts_with('v') && !matches!(tag, "vs" | "vt" | "vi"))
        || tag.starts_with("adj-i")
        || matches!(tag, "cop" | "aux-v" | "aux-adj")
}

/// The parts of speech of a segment's word.
fn kani_segment_tags(segment: &Segment) -> &[String] {
    segment.info.as_ref().map_or(&[], |info| info.posi.as_slice())
}

/// True when `segment` ends a clause:
/// - a verb, adjective or the copula in its dictionary form, non-past or
///   past: 呼ぶ, いい, 言った, 見える
/// - a predicate, expression, auxiliary or interjection ending in the
///   copula or a polite ending: なんだ, 行きます, んだ
/// - an expression or auxiliary ending in い: といい, ではない
///
/// False for te-forms, stems, adverbial forms and conditionals (なくて, 遊び,
/// 大きく, 行ったら) and for words that are not predicates (まだ, そう).
fn kani_is_finished_form(segment: &KaniLiteSegment) -> bool {
    let tags = kani_segment_tags(&segment.source);
    let predicate = tags.iter().any(|tag| kani_is_predicate_tag(tag));
    let phrase = tags.iter().any(|tag| matches!(tag.as_str(), "exp" | "aux"));
    let interjection = tags.iter().any(|tag| tag == "int");
    if (predicate || phrase || interjection)
        && KANI_FINISHED_ENDINGS.iter().any(|ending| segment.text.ends_with(ending))
    {
        return true;
    }
    if phrase && segment.conj_types.is_empty() && segment.text.ends_with('い') {
        return true;
    }
    predicate
        && segment.conj_types.iter().all(|conj_type| KANI_FINISHED_CONJ_TYPES.contains(conj_type))
        && !segment.text.ends_with(['て', 'で'])
}

/// True for a te-form of [`KANI_PARTICLE_QUOTE_TEXTS`].
fn kani_is_particle_quote_te_form(segment: &Arc<KaniLiteSegment>) -> bool {
    KANI_PARTICLE_QUOTE_TEXTS.contains(&&*segment.text) && segment.conj_types.contains(&KANI_CONJ_TE)
}

/// Not in ichiran. True when `seg_right` holds a word one of the kana piece
/// segment filters may drop; the segment filters' fast path skips the
/// others.
pub(crate) fn kani_kana_pieces_may_fire(seg_right: &KaniLiteSegmentList) -> bool {
    if seg_right.kani_match_ichiran {
        return false;
    }
    if seg_right.segments.iter().any(kani_is_particle_quote_te_form) || seg_right.segments.iter().any(kani_is_n) {
        return true;
    }
    seg_right.start > 0
        && seg_right
            .word_cover
            .as_ref()
            .is_some_and(|cover| cover.has_common_kana_verb(seg_right.start - 1, seg_right.end))
}

/// Not in ichiran. なって, よって, ねって, わって and さって as te-forms only
/// after a word that does not end a clause: 呼ぶなって is 呼ぶ + な + って,
/// 大好きだよって is だ + よ + って; 大きくなって, 静かになって, そうなって keep
/// なって (成る). Off under the `match_ichiran` setting.
pub fn kani_segfilter_particle_quote(
    seg_left: Option<&Arc<KaniLiteSegmentList>>,
    seg_right: &Arc<KaniLiteSegmentList>,
) -> Option<Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)>> {
    if seg_right.kani_match_ichiran {
        return None;
    }
    let left = seg_left?;
    if left.end != seg_right.start {
        return None;
    }
    def_segfilter_must_follow_body(
        seg_left,
        seg_right,
        |segment| !kani_is_finished_form(segment),
        kani_is_particle_quote_te_form,
        true,
    )
}

/// One-character sentence-final particles.
const KANI_FINAL_PARTICLE_TEXTS: &[&str] = &["よ", "な", "わ", "ね", "さ", "ぞ", "ぜ"];

/// だ, the plain copula.
const KANI_COPULA_DA_SEQ: i32 = 2089020;

/// True for a one-character sentence-final particle (よ, な, ね, わ, さ, ぞ,
/// ぜ) or the copula だ.
fn kani_is_final_particle_or_copula(segment: &Arc<KaniLiteSegment>) -> bool {
    let particle = KANI_FINAL_PARTICLE_TEXTS.contains(&&*segment.text)
        && kani_segment_tags(&segment.source).iter().any(|tag| tag == "prt");
    particle || (&*segment.text == "だ" && segment.seq_set.contains(&KANI_COPULA_DA_SEQ))
}

/// `left` without the segments `drop`, paired with `seg_right`; no pair when
/// nothing is left. `None` (the pair passes unchanged) when `drop` matches
/// none of `left`.
fn kani_without_left<F>(
    left: &Arc<KaniLiteSegmentList>,
    seg_right: &Arc<KaniLiteSegmentList>,
    drop: F,
) -> Option<Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)>>
where
    F: Fn(&Arc<KaniLiteSegment>) -> bool,
{
    if !left.segments.iter().any(&drop) {
        return None;
    }
    let kept: Vec<Arc<KaniLiteSegment>> = left.segments.iter().filter(|segment| !drop(segment)).cloned().collect();
    if kept.is_empty() {
        return Some(Vec::new());
    }
    Some(vec![(Some(Arc::new(make_kani_lite_segment_list_from(left, kept))), Arc::clone(seg_right))])
}

/// Parts of speech of words that may follow a sentence-final particle or
/// the copula as they are (だ + そう, だ + し, な + って).
const KANI_FUNCTION_WORD_TAGS: &[&str] = &["prt", "aux", "aux-v", "aux-adj", "conj", "cop"];

/// True when a reading of the list is a particle, auxiliary or conjunction.
fn kani_has_function_word(list: &KaniLiteSegmentList) -> bool {
    list.segments.iter().any(|segment| {
        kani_segment_tags(&segment.source).iter().any(|tag| KANI_FUNCTION_WORD_TAGS.contains(&tag.as_str()))
    })
}

/// Last characters of a two-character hiragana word that hides a
/// sentence-final particle or だ at its end (はな, はよ, がわ).
const KANI_FINAL_PARTICLE_CHARACTERS: &[char] = &['よ', 'な', 'わ', 'ね', 'さ', 'ぞ', 'ぜ', 'だ'];

/// First characters of a two-character hiragana word that hides a case or
/// topic particle at its start (はな, はよ, がわ).
const KANI_CASE_PARTICLE_CHARACTERS: &[char] = &['は', 'が', 'を', 'に', 'も', 'と', 'で', 'へ'];

/// True for a two-character hiragana word that reads as a case or topic
/// particle followed by a sentence-final particle or だ: はな (は + な), はよ,
/// がわ.
fn kani_is_particle_pair_word(segment: &Arc<KaniLiteSegment>) -> bool {
    let mut characters = segment.text.chars();
    match (characters.next(), characters.next(), characters.next()) {
        (Some(first), Some(last), None) => {
            KANI_CASE_PARTICLE_CHARACTERS.contains(&first) && KANI_FINAL_PARTICLE_CHARACTERS.contains(&last)
        }
        _ => false,
    }
}

/// Not in ichiran. When one hiragana verb or adjective that is a common
/// word spans a one-character sentence-final particle (or だ) and the word
/// after it, and that word is not a particle or auxiliary, the text is not
/// cut after the particle: を + だまして, not を + だ + まして; には +
/// よすぎる, not には + よ + すぎる, nor に + はよ + すぎる; は +
/// なされなかった, not はな + されなかった. Dropped as the left word: the
/// particle alone, or before a word of two or more characters a
/// two-character word that reads as a case particle + the particle (はな,
/// はよ, がわ). Stay: だ + そう, だ + し and な + って (function words), それ +
/// よ + それ (よそれ is no common word), まだ + まし, ひな + え付け. Off under
/// the `match_ichiran` setting.
pub fn kani_segfilter_particle_inside_kana_verb(
    seg_left: Option<&Arc<KaniLiteSegmentList>>,
    seg_right: &Arc<KaniLiteSegmentList>,
) -> Option<Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)>> {
    if seg_right.kani_match_ichiran {
        return None;
    }
    let left = seg_left?;
    if left.end != seg_right.start || left.end == left.start {
        return None;
    }
    let cover = seg_right.word_cover.as_ref()?;
    if !cover.has_common_kana_verb(left.end - 1, seg_right.end) || kani_has_function_word(seg_right) {
        return None;
    }
    match left.end - left.start {
        1 => kani_without_left(left, seg_right, kani_is_final_particle_or_copula),
        2 if seg_right.end - seg_right.start >= 2 => kani_without_left(left, seg_right, kani_is_particle_pair_word),
        _ => None,
    }
}

/// ん: the interjection (yes), the explanatory ん of んだ and the negative ん
/// (the words ichiran's segfilter-n keeps away from particles).
const KANI_N_SEQS: &[i32] = &[2139720, 2849370, 2849387];

/// True for a word ん of [`KANI_N_SEQS`].
fn kani_is_n(segment: &Arc<KaniLiteSegment>) -> bool {
    &*segment.text == "ん" && KANI_N_SEQS.iter().any(|seq| segment.seq_set.contains(seq))
}

/// True for a noun of one entry, not a conjugated form and not a compound
/// (苦労 + する, 両替 + したい are compounds of a noun).
fn kani_is_plain_noun(segment: &Arc<KaniLiteSegment>) -> bool {
    segment.has_simple_seq && segment.pos & POS_NOUN != 0 && segment.conj_types.is_empty()
}

/// Not in ichiran, which keeps ん away from particles only. ん does not
/// follow a word that can only be a noun when one word takes it in:
/// - a suffix word from ん on: お前 + ん家, not お前 + ん + 家
/// - a word from the noun's start through ん, unless the noun is a pronoun:
///   ぽつん, not ぽつ + ん; きちんと; そこ + ん + ところ stays (そこん is a
///   form of 損なう)
///
/// A word with any other reading (a verb, an auxiliary) keeps ん after it.
/// こちら + ん at the end of a chunk and 俺 + ん + だ stay. Off under the
/// `match_ichiran` setting.
pub fn kani_segfilter_n_after_noun(
    seg_left: Option<&Arc<KaniLiteSegmentList>>,
    seg_right: &Arc<KaniLiteSegmentList>,
) -> Option<Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)>> {
    if seg_right.kani_match_ichiran || !seg_right.segments.iter().any(kani_is_n) {
        return None;
    }
    let left = seg_left?;
    if left.end != seg_right.start {
        return None;
    }
    let cover = seg_right.word_cover.as_ref()?;
    let only_nouns = if left.segments.is_empty() {
        false
    } else if cover.has_n_suffix_word_from(seg_right.start) {
        left.segments.iter().all(kani_is_plain_noun)
    } else if cover.has_word_from_through(left.start, seg_right.end) {
        left.segments.iter().all(|segment| kani_is_plain_noun(segment) && segment.pos & POS_PN == 0)
    } else {
        false
    };
    only_nouns.then(Vec::new)
}

/// Not in ichiran. The (start, end) of every list of `segment_lists` that
/// holds a hiragana verb or adjective that is a common word (だまして,
/// よすぎる), for
/// [`crate::dict::kani_word_cover::KaniWordCover::with_common_kana_verbs`].
pub fn kani_common_kana_verb_spans(segment_lists: &[SegmentList]) -> Vec<(usize, usize)> {
    segment_lists
        .iter()
        .filter(|list| {
            list.segments.iter().any(|segment| {
                segment.info.as_ref().is_some_and(|info| info.kpcl.2) && kani_is_kana_verb_word(segment)
            })
        })
        .map(|list| (list.start, list.end))
        .collect()
}

/// Not in ichiran. The start of every list of `segment_lists` that holds a
/// suffix word beginning with ん and running past it (ん家, んち: お前ん家),
/// for [`crate::dict::kani_word_cover::KaniWordCover::with_n_suffix_starts`].
pub fn kani_n_suffix_starts(segment_lists: &[SegmentList]) -> Vec<usize> {
    segment_lists
        .iter()
        .filter(|list| list.end - list.start >= 2)
        .filter(|list| {
            list.segments.iter().any(|segment| {
                kani_segment_text(segment).starts_with('ん')
                    && kani_segment_tags(segment).iter().any(|tag| tag == "suf")
            })
        })
        .map(|list| list.start)
        .collect()
}

/// The text of a segment's word as matched.
fn kani_segment_text(segment: &Segment) -> std::borrow::Cow<'_, str> {
    match &segment.text {
        Some(text) => std::borrow::Cow::Borrowed(text.as_str()),
        None => crate::dict::counters::methods::text(&segment.word),
    }
}

/// True for a verb or adjective word written in hiragana only.
fn kani_is_kana_verb_word(segment: &Segment) -> bool {
    kani_is_hiragana_text(&kani_segment_text(segment))
        && kani_segment_tags(segment)
            .iter()
            .any(|tag| kani_is_predicate_tag(tag) && !matches!(tag.as_str(), "cop" | "aux-v" | "aux-adj"))
}

/// True for non-empty text of hiragana only.
fn kani_is_hiragana_text(text: &str) -> bool {
    !text.is_empty() && text.chars().all(kani_is_hiragana)
}

#[cfg(test)]
mod tests {
    use super::{kani_common_kana_verb_spans, kani_n_suffix_starts};
    use crate::dict::kani_number_tests::assert_paths;
    use crate::dict::path::join_substring_words;
    use crate::test_support::{shared_ctx, shared_match_ichiran_ctx};

    /// 彼をだまして: だまして (2-6) is a common hiragana verb; だま (2-4) is not
    /// a verb. それよそれ: よそれ (2-5) is a verb, but no common word.
    #[test]
    fn common_kana_verbs_of_a_chunk() {
        let spans = |chunk: &str| {
            kani_common_kana_verb_spans(&join_substring_words(&shared_ctx(), chunk).expect("lists"))
        };
        assert!(spans("彼をだまして").contains(&(2, 6)));
        assert!(!spans("彼をだまして").contains(&(2, 4)));
        assert!(!spans("それよそれ").contains(&(2, 5)));
    }

    /// お前ん家の (from Tatoeba dev S2494): ん家 starts at 2; ん alone (2-3)
    /// and 家の do not count.
    #[test]
    fn n_suffix_starts_of_a_chunk() {
        let lists = join_substring_words(&shared_ctx(), "お前ん家の").expect("lists");
        assert_eq!(kani_n_suffix_starts(&lists), vec![2]);
    }

    /// Sentences where a te-form spelled particle + って follows a finished
    /// form: Tatoeba dev S3443, S3884, S1864 and 1.5M rows 161257, 496365
    /// (といい, an expression ending in い), 405463 and 598307 (んだ, also an
    /// interjection).
    const PARTICLE_QUOTE_SENTENCES: &[&str] = &[
        "学校ではトムって呼ぶなって言っただろ。",
        "いずれ、そうなるだろうなって思ってたよ。",
        "化学と生物学の先生が、草木におしっこをするのはいいことなんだよって言ったよ。",
        "よく周りから大人しいねって言われます。",
        "物価が下がるといいなってみんな思ってるよ。",
        "こんな目的の人もいるんだなって最初は驚きました。",
        "男女は平等なんだなって、つくづく感じるよ。",
    ];

    #[test]
    fn particle_and_quote_after_a_finished_form() {
        let expected = [
            "学校(がっこう) では(で は) トム(トム) って(って) 呼ぶ(よぶ) な(な) って(って) 言った(いった) だろ(だろ)",
            "いずれ(いずれ) そう(そう/そう) なる(なる) だろう(だろう) な(な) って(って) 思ってた(おもってた) よ(よ)",
            "化学(かがく) と(と) 生物学(せいぶつがく) の(の) 先生(せんせい) が(が) 草木(くさき) に(に) おしっこ(おしっこ) を(を) する(する) の(の) は(は) いいこと(いいこと) なんだ(なんだ) よ(よ) って(って) 言った(いった) よ(よ)",
            "よく(よく/よく) 周り(まわり) から(から) 大人しい(おとなしい) ね(ね) って(って) 言われます(いわれます)",
            "物価(ぶっか) が(が) 下がる(さがる) と(と) いい(いい) な(な) って(って) みんな(みんな) 思ってる(おもってる) よ(よ)",
            "こんな(こんな) 目的(もくてき) の(の) 人(ひと) も(も) いる(いる) ん(ん) だ(だ) な(な) って(って) 最初(さいしょ) は(は) 驚きました(おどろきました)",
            "男女(だんじょ) は(は) 平等(びょうどう) な(な) ん(ん) だ(だ) な(な) って(って) つくづく(つくづく) 感じる(かんじる) よ(よ)",
        ];
        let cases: Vec<(&str, &str)> = PARTICLE_QUOTE_SENTENCES.iter().copied().zip(expected).collect();
        assert_paths(&shared_ctx(), &cases);
    }

    /// なって after an adverb (そう) or an adverbial form (小さく) and によって
    /// stay (1.5M rows 115542 and 1193).
    #[test]
    fn particle_quote_leaves_naru_and_niyotte() {
        assert_paths(
            &shared_ctx(),
            &[
                (
                    "ので、できるだけ多くの人にそうなってほしくないんだ。",
                    "ので(ので) できるだけ(できるだけ) 多く(おおく) の(の) 人(ひと) に(に) そう(そう/そう) なって(なって) ほしくない(ほしくない) ん(ん) だ(だ)",
                ),
                (
                    "ステンレス鋼の場合、含有するクロムやニッケルによって熱伝導率が小さくなっている。",
                    "ステンレス(ステンレス) 鋼(はがね) の(の) 場合(ばあい) 含有する(がんゆう する) クロム(クロム) や(や) ニッケル(ニッケル) によって(によって) 熱伝導率(ねつでんどうりつ) が(が) 小さくなっている(ちいさくなっている)",
                ),
            ],
        );
    }

    #[test]
    fn particle_quote_is_off_under_match_ichiran() {
        let expected = [
            "学校(がっこう) では(で は) トム(トム) って(って) 呼ぶ(よぶ) なって(なって) 言った(いった) だろ(だろ)",
            "いずれ(いずれ) そう(そう/そう) なる(なる) だろう(だろう) なって(なって) 思ってた(おもってた) よ(よ)",
            "化学(かがく) と(と) 生物学(せいぶつがく) の(の) 先生(せんせい) が(が) 草木(くさき) に(に) おしっこ(おしっこ) を(を) する(する) の(の) は(は) いいこと(いいこと) な(な) ん(ん) だ(だ) よって(よって) 言った(いった) よ(よ)",
            "よく(よく/よく) 周り(まわり) から(から) 大人しい(おとなしい) ねって(ねって) 言われます(いわれます)",
            "物価(ぶっか) が(が) 下がる(さがる) と(と) いい(いい) なって(なって) みんな(みんな) 思ってる(おもってる) よ(よ)",
            "こんな(こんな) 目的(もくてき) の(の) 人(ひと) も(も) いる(いる) ん(ん) だ(だ) なって(なって) 最初(さいしょ) は(は) 驚きました(おどろきました)",
            "男女(だんじょ) は(は) 平等(びょうどう) な(な) ん(ん) だ(だ) なって(なって) つくづく(つくづく) 感じる(かんじる) よ(よ)",
        ];
        let cases: Vec<(&str, &str)> = PARTICLE_QUOTE_SENTENCES.iter().copied().zip(expected).collect();
        assert_paths(&shared_match_ichiran_ctx(), &cases);
    }

    /// だ, な or よ that starts a hiragana verb or adjective: Tatoeba dev
    /// S2493, gsd dev-s394; with はな or はよ as the competing word before
    /// the rest: 1.5M rows 224040 and 603211, Tatoeba dev S3641.
    const PARTICLE_IN_VERB_SENTENCES: &[&str] = &[
        "ジョンは、その誠実でないセールスマンが、彼をだまして無用な機械を買わせたと主張した。",
        "それに加えて,毎月の損失を50%以上軽減するための大規模な努力がなされました。",
        "1831年には同じくイギリスの J.Elliotson により、証明はなされなかったが花粉が原因であろうとの推定がなされた。",
        "しかし、要求を満たす能力を持つロケットが存在しないなど、時期尚早であるとしてプロジェクトの提案はなされなかった。",
        "本当であるにはよすぎる。",
    ];

    #[test]
    fn particle_does_not_start_a_kana_verb() {
        let expected = [
            "ジョン(ジョン) は(は) その(その) 誠実(せいじつ) で(で) ない(ない/ない) セールスマン(セールスマン) が(が) 彼(かれ) を(を) だまして(だまして) 無用(むよう) な(な) 機械(きかい) を(を) 買わせた(かわせた) と(と) 主張した(しゅちょう した)",
            "それに加えて(それにくわえて) 毎月(まいつき) の(の) 損失(そんしつ) を(を) 50(ごじゅう) 以上(いじょう) 軽減する(けいげん する) ため(ため) の(の) 大規模(だいきぼ) な(な) 努力(どりょく) が(が) なされました(なされました/なされました/なされました)",
            "1831年(せんはっぴゃくさんじゅういちねん) には(には) 同じく(おなじく) イギリス(イギリス) の(の) により(により) 証明(しょうめい) は(は) なされなかった(なされなかった/なされなかった/なされなかった) が(が) 花粉(かふん) が(が) 原因(げんいん) で(で) あろう(あろう) と(と) の(の) 推定(すいてい) が(が) なされた(なされた/なされた/なされた)",
            "しかし(しかし) 要求(ようきゅう) を(を) 満たす(みたす) 能力(のうりょく) を(を) 持つ(もつ) ロケット(ロケット) が(が) 存在しない(そんざい しない) など(など) 時期尚早(じきしょうそう) で(で) ある(ある/ある) として(として) プロジェクト(プロジェクト) の(の) 提案(ていあん) は(は) なされなかった(なされなかった/なされなかった/なされなかった)",
            "本当(ほんとう) で(で) ある(ある/ある) には(には) よすぎる(よすぎる)",
        ];
        let cases: Vec<(&str, &str)> = PARTICLE_IN_VERB_SENTENCES.iter().copied().zip(expected).collect();
        assert_paths(&shared_ctx(), &cases);
    }

    /// だ + そう (hearsay), だ + し (listing) and さ + さえ (a particle after
    /// it) stay, though だそう, だし and ささえ are verb forms (1.5M rows 20410
    /// and 83264, kwdlc w201106-0001156045-1). So do:
    /// - ひな + え before 付け, though なえ is a verb: a word of one character
    ///   follows (kwdlc w201106-0001672839-2)
    /// - それ + よ + それ: よそれ is no common word (1.5M row 197269)
    /// - まだ + まし and ありさ + さん: まだ and ありさ do not read as two
    ///   particles (1.5M rows 173116 and 103286)
    #[test]
    fn particle_cut_stays_before_function_words_and_one_character_words() {
        assert_paths(
            &shared_ctx(),
            &[
                (
                    "それよそれ、私が捜してたやつ。",
                    "それ(それ) よ(よ) それ(それ) 私(わたし) が(が) 捜してた(さがしてた) やつ(やつ)",
                ),
                (
                    "社会人にもそういう人はいるが、まだましである。",
                    "社会人(しゃかいじん) にも(にも) そういう(そういう) 人(ひと) は(は) いる(いる) が(が) まだ(まだ) まし(まし/まし) で(で) ある(ある/ある)",
                ),
                (
                    "マンガ家・やまもとありささんが、決まっていた自身の初連載が開始2日前に中止になったとブログで公表。",
                    "マンガ家(マンガか) やまもと(やまもと) ありさ(ありさ) さん(さん) が(が) 決まっていた(きまっていた) 自身(じしん) の(の) 初(はつ) 連載(れんさい) が(が) 開始(かいし) 2日(ふつか) 前(まえ/ぜん) に(に) 中止(ちゅうし) に(に) なった(なった) と(と) ブログ(ブログ) で(で) 公表(こうひょう)",
                ),
                (
                    "ひなえ付け羽数は採卵用、ブロイラー用ともに昨年１１月から６か月連続の増加となった。",
                    "ひな(ひな/ひな) え(え) 付け(つけ/つけ) 羽数(はすう) は(は) 採卵(さいらん) 用(よう) ブロイラー(ブロイラー) 用(よう) ともに(ともに) 昨年(さくねん) 11月(じゅういちがつ) から(から) 6か月(ろっかげつ) 連続(れんぞく) の(の) 増加(ぞうか) と(と) なった(なった)",
                ),
                (
                    "最近彼女の従姉妹のうちの一人の結婚が決まったんだそうです。",
                    "最近(さいきん) 彼女(かのじょ) の(の) 従姉妹(いとこ) の(の) うち(うち/うち) の(の) 一人(ひとり) の(の) 結婚(けっこん) が(が) 決まった(きまった) ん(ん) だ(だ) そう(そう) です(です)",
                ),
                (
                    "なんて思えてしまうのだが、麺類は好きだし、時々食べている。",
                    "なんて(なんて/なんて) 思えてしまう(おもえてしまう) のだ(のだ) が(が) 麺類(めんるい) は(は) 好き(すき) だ(だ) し(し) 時々(ときどき) 食べている(たべている)",
                ),
                (
                    "帯揚げは結んだ帯の形をささえ、また結び目が下がらないようにする為のものです。",
                    "帯揚げ(おびあげ) は(は) 結んだ(むすんだ) 帯(たい/おび) の(の) 形(かたち) を(を) さ(さ) さえ(さえ) また(また) 結び目(むすびめ) が(が) 下がらない(さがらない) ようにする(ようにする) 為(ため) の(の) もの(もの) です(です)",
                ),
            ],
        );
    }

    #[test]
    fn particle_in_verb_is_off_under_match_ichiran() {
        let expected = [
            "ジョン(ジョン) は(は) その(その) 誠実(せいじつ) で(で) ない(ない/ない) セールスマン(セールスマン) が(が) 彼(かれ) を(を) だ(だ) まして(まして) 無用(むよう) な(な) 機械(きかい) を(を) 買わせた(かわせた) と(と) 主張した(しゅちょう した)",
            "それに加えて(それにくわえて) 毎月(まいつき) の(の) 損失(そんしつ) を(を) 以上(いじょう) 軽減する(けいげん する) ため(ため) の(の) 大規模(だいきぼ) な(な) 努力(どりょく) が(が) な(な) されました(されました)",
            "1831年(せんはっぴゃくさんじゅういちねん) には(には) 同じく(おなじく) イギリス(イギリス) の(の) により(により) 証明(しょうめい) は(は) な(な) されなかった(されなかった) が(が) 花粉(かふん) が(が) 原因(げんいん) で(で) あろう(あろう) と(と) の(の) 推定(すいてい) が(が) なされた(なされた/なされた/なされた)",
            "しかし(しかし) 要求(ようきゅう) を(を) 満たす(みたす) 能力(のうりょく) を(を) 持つ(もつ) ロケット(ロケット) が(が) 存在しない(そんざい しない) など(など) 時期尚早(じきしょうそう) で(で) ある(ある/ある) として(として) プロジェクト(プロジェクト) の(の) 提案(ていあん) は(は) な(な) されなかった(されなかった)",
            "本当(ほんとう) で(で) ある(ある/ある) には(には) よ(よ) すぎる(すぎる)",
        ];
        let cases: Vec<(&str, &str)> = PARTICLE_IN_VERB_SENTENCES.iter().copied().zip(expected).collect();
        assert_paths(&shared_match_ichiran_ctx(), &cases);
    }

    /// ん after a noun that a word takes in: Tatoeba dev S3273 (ぽつん), S2494
    /// (ん家).
    const N_AFTER_NOUN_SENTENCES: &[&str] = &[
        "一番星が夕闇の中にぽつんと輝いていた。",
        "昨日の夜10時ぐらいにさ、お前ん家の近くを通ったんだ。",
    ];

    #[test]
    fn n_does_not_follow_a_noun() {
        let expected = [
            "一番星(いちばんぼし) が(が) 夕闇(ゆうやみ) の(の) 中(ちゅう/なか) に(に) ぽつん(ぽつん) と(と) 輝いていた(かがやいていた)",
            "昨日(きのう) の(の) 夜(よる) 10時(じゅうじ) ぐらい(ぐらい) に(に) さ(さ) お前(おまえ) ん家(んち) の(の) 近く(ちかく) を(を) 通った(とおった/かよった) ん(ん) だ(だ)",
        ];
        let cases: Vec<(&str, &str)> = N_AFTER_NOUN_SENTENCES.iter().copied().zip(expected).collect();
        assert_paths(&shared_ctx(), &cases);
    }

    /// ん after an adjective, after なん and after a compound of a noun and
    /// する stays (1.5M rows 95285, 2008; Tatoeba dev S1238). So does ん after
    /// a noun when no word from the noun's start reaches ん and no suffix
    /// word begins with it: こちら + ん, 重さ + ん, 俺 + ん + だ, お前 + ん + だ
    /// (1.5M rows 17267, 134127, 391769; kwdlc w201106-0000103584-1-01), and
    /// ん after けない (1.5M row 30135). ここ + ん and そこ + ん stay though
    /// ここん (古今) and そこん (損なう) are words: ここ and そこ are pronouns
    /// (1.5M rows 60167 and 3738).
    #[test]
    fn n_stays_where_no_word_takes_it_in() {
        assert_paths(
            &shared_ctx(),
            &[
                ("ここん中、めちゃ煙たいな。", "ここ(ここ) ん(ん) 中(じゅう/ちゅう/なか) めちゃ(めちゃ) 煙たい(けむたい) な(な)"),
                (
                    "そこんところに惹かれてまぁサービスポイントがあったので消費まで",
                    "そこ(そこ) ん(ん) ところ(ところ) に(に) 惹かれて(ひかれて) まぁ(まぁ) サービス(サービス) ポイント(ポイント) が(が) あった(あった/あった) ので(ので) 消費(しょうひ) まで(まで)",
                ),
                ("腕が痛いんだ。", "腕(うで) が(が) 痛い(いたい) ん(ん) だ(だ)"),
                ("その金は、俺んだ。", "その(その) 金(きん/かね) は(は) 俺(おれ) ん(ん) だ(だ)"),
                ("あのカップ、お前んだぞ。", "あの(あの/あの) カップ(カップ) お前(おまえ) ん(ん) だ(だ) ぞ(ぞ)"),
                (
                    "文書ファイルが開らけないんだ。",
                    "文書ファイル(ぶんしょファイル) が(が) 開(かい) ら(ら) けない(けない) ん(ん) だ(だ)",
                ),
                ("あなた、作家なんですって?", "あなた(あなた) 作家(さっか) なんです(なんです) って(って)"),
                ("両替したいんですが。", "両替したい(りょうがえ したい) ん(ん) ですが(ですが)"),
                ("詳細記事はこちらん", "詳細(しょうさい) 記事(きじ) は(は) こちら(こちら) ん(ん)"),
                (
                    "伊藤元重さんの「経済危機は世界に何をもたらしたか」を読みました。",
                    "伊(い) 藤(ふじ) 元(もと/もと) 重さ(おもさ) ん(ん) の(の) 経済危機(けいざいきき) は(は) 世界(せかい) に(に) 何(なに/なん) を(を) もたらした(もたらした) か(か) を(を) 読みました(よみました)",
                ),
            ],
        );
    }

    #[test]
    fn n_after_noun_is_off_under_match_ichiran() {
        let expected = [
            "一番星(いちばんぼし) が(が) 夕闇(ゆうやみ) の(の) 中(ちゅう/なか) に(に) ぽつ(ぽつ) ん(ん) と(と) 輝いていた(かがやいていた)",
            "昨日(きのう) の(の) 夜(よる) 10時(じゅうじ) ぐらい(ぐらい) に(に) さ(さ) お前(おまえ) ん(ん) 家(いえ/うち) の(の) 近く(ちかく) を(を) 通った(とおった/かよった) ん(ん) だ(だ)",
        ];
        let cases: Vec<(&str, &str)> = N_AFTER_NOUN_SENTENCES.iter().copied().zip(expected).collect();
        assert_paths(&shared_match_ichiran_ctx(), &cases);
    }
}
