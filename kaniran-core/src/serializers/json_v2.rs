//! v2 JSON — the tokens + entries view of a segmentation result
//! (`docs/v2-api-spec-pt2.md`).
//!
//! Two flat collections joined by JMdict sequence number: `tokens` say where
//! things are in the text, `entries` say what the dictionary knows about
//! them. Dictionary facts (forms, senses) exist once, in the entry; tokens,
//! conjugation analyses, and tied alternatives all reference entries by id.
//!
//! Token `text` is the verbatim input slice: segmentation runs on the
//! normalized stream, and [`kani_normalize_spanned`] maps each token's
//! normalized span back to the input chars it came from, so concatenating
//! `tokens[].text` reproduces the input exactly.
//!
//! v1 is canonical: a token's `entry` is v1's `seq` whenever that is a real
//! dictionary entry, and its analyses are v1's `conj` list, root spellings
//! included. The conjugation walk mirrors
//! [`crate::dict::conj::conj_info_json`] but accumulates a flat `steps` list
//! instead of nesting `via` chains, and fetches no senses — an analysis
//! points at its root entry instead.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use serde::Serialize;

use crate::characters::kana::NormalizationContext;
use crate::characters::kani_spanned_normalize::{kani_normalize_spanned, KaniNormalizedSpans};
use crate::characters::kani_stretch_marks::kani_join_stretch_marks;
use crate::conn::kani_backend::KaniBackend;
use crate::conn::kani_context::KaniranContext;
use crate::conn::KaniDbError;
use crate::core::kani_romanize_method::KaniRomanizeMethod;
use crate::core::romanize::{join_parts, romanize_word_info, RomanizeStarSegment};
use crate::dict::conj::{get_conj_data, select_conjs_and_props, FilterPropsText, FromOrConjIds};
use crate::dict::dao::{ConjProp, KanaText, WordConjugations};
use crate::dict::grammar::suffix::constants::suffix_class;
use crate::dict::grammar::suffix::init::get_suffix_description;
use crate::dict::kani_word::{KaniSimpleTextDispatchEnum, KaniWordDispatchEnum};
use crate::dict::load::conj_rules::get_conj_description;
use crate::dict::readings::{find_words_seqs, get_original_text_once};
use crate::dict::senses::get_senses_json;
use crate::dict::word_info::{word_info_reading, WordInfo, WordInfoKana, WordInfoSeq};
use crate::dict::word_info_str::reading_str_seq;
use crate::kanji::kani_furigana::{
    kani_furigana_segments, kani_is_kanji, kani_token_furigana, KaniFuriganaSegment,
};

/// Render `input` as v2 tokens + entries JSON, shaped by `options`.
pub(super) fn render(
    ctx: &KaniranContext,
    input: &str,
    method: KaniRomanizeMethod<'_>,
    limit: usize,
    options: V2Options,
) -> Result<String, Box<dyn Error>> {
    let result = super::segment(ctx, input, method, limit)?;
    let document = to_v2(ctx, input, &result, method, options)?;
    Ok(serde_json::to_string(&document)?)
}

/// The v2 document toggles. Each drops one optional section without touching
/// the rest; `Default` matches the HTTP API defaults.
#[derive(Debug, Clone, Copy)]
pub struct V2Options {
    /// Render `paths` (every kept beam reading). Even when set, `paths`
    /// appears only if the search kept more than one reading — `limit > 1`
    /// and a genuinely ambiguous input.
    pub include_paths: bool,
    /// Render the `entries` table.
    pub include_entries: bool,
    /// Run the ruby alignment: `furigana` on tokens and on entry kanji forms.
    pub include_furigana: bool,
}

impl Default for V2Options {
    fn default() -> Self {
        Self {
            include_paths: false,
            include_entries: true,
            include_furigana: true,
        }
    }
}

/// Top-level v2 result: the segmentation as one flat ordered `tokens` array,
/// plus the `entries` those tokens reference, keyed by JMdict sequence
/// number. `paths` appears only when the caller opts in (`include_paths`)
/// and the search kept more than one reading; all paths share the one
/// entries table.
#[derive(Debug, Clone, Serialize)]
struct V2Document {
    text: String,
    romanization: String,
    score: i32,
    tokens: Vec<V2Token>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entries: Option<BTreeMap<i32, V2Entry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    paths: Option<Vec<V2Path>>,
}

/// One full segmentation reading. `paths[0]` equals the top-level best path.
#[derive(Debug, Clone, Serialize)]
struct V2Path {
    score: i32,
    romanization: String,
    tokens: Vec<V2Token>,
}

/// One token — a word or a gap — in a segmentation path. Absent means
/// empty: null/empty/false fields are omitted, so a gap token is three keys
/// and a particle five.
#[derive(Debug, Clone, Default, Serialize)]
struct V2Token {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading: Option<String>,
    romanization: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    furigana: Vec<V2Furigana>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entry: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    score: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    conjugation: Vec<V2Analysis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    compound: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suffix: Option<V2Suffix>,
    #[serde(skip_serializing_if = "Option::is_none")]
    counter: Option<V2Counter>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    alternatives: Vec<V2Alternative>,
    #[serde(skip_serializing_if = "is_false")]
    gap: bool,
}

/// One ruby segment: `reading` is present only over kanji runs, and the
/// segment `text`s concatenate to the owning token's (or form's) text.
#[derive(Debug, Clone, Serialize)]
struct V2Furigana {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading: Option<String>,
}

/// One conjugation analysis: the root entry plus the ordered steps that
/// produce the surface form. `base_form`/`base_reading` are the root as the
/// text conjugates it (かじりつく, not the entry's first reading かぶりつく),
/// or the entry's headword when that form isn't found (`reading_matched`
/// false).
#[derive(Debug, Clone, Serialize)]
struct V2Analysis {
    entry: i32,
    steps: Vec<V2Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_form: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_reading: Option<String>,
    description: String,
    #[serde(skip_serializing_if = "is_true")]
    reading_matched: bool,
}

/// One conjugation step. `steps[0]` applies to the dictionary form; the last
/// step produces the surface form.
#[derive(Debug, Clone, Serialize)]
struct V2Step {
    form: String,
    pos: String,
    #[serde(skip_serializing_if = "is_false")]
    negative: bool,
    #[serde(skip_serializing_if = "is_false")]
    formal: bool,
}

/// The suffix grammar that matched a compound member: machine `class` plus
/// the display description.
#[derive(Debug, Clone, Serialize)]
struct V2Suffix {
    #[serde(skip_serializing_if = "Option::is_none")]
    class: Option<String>,
    description: String,
}

/// Number+counter info, with v1's `"Value: "` prefix stripped.
#[derive(Debug, Clone, Serialize)]
struct V2Counter {
    value: String,
    #[serde(skip_serializing_if = "is_false")]
    ordinal: bool,
}

/// A dictionary analysis tied at the same span as the winning token — a slim
/// reference, not a nested token. Carries its own score, not the winner's.
#[derive(Debug, Clone, Serialize)]
struct V2Alternative {
    #[serde(skip_serializing_if = "Option::is_none")]
    entry: Option<i32>,
    score: i32,
    reading: String,
    romanization: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    conjugation: Vec<V2Analysis>,
}

/// One dictionary entry: its writings, readings, and senses, in JMdict order.
#[derive(Debug, Clone, Serialize)]
struct V2Entry {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    kanji: Vec<V2Form>,
    kana: Vec<V2Form>,
    senses: Vec<V2Sense>,
}

/// One writing or reading of an entry. `common` is JMdict priority data:
/// `0` = common but unranked, `1`–`48` = newspaper frequency bucket.
#[derive(Debug, Clone, Serialize)]
struct V2Form {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    common: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    furigana: Vec<V2Furigana>,
}

/// One sense. `restrict_kanji`/`restrict_kana` name the forms the sense
/// applies to (JMdict `stagk`/`stagr`); absent = all forms.
#[derive(Debug, Clone, Serialize)]
struct V2Sense {
    pos: Vec<String>,
    gloss: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    info: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    misc: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    field: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dial: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    restrict_kanji: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    restrict_kana: Vec<String>,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

fn is_true(flag: &bool) -> bool {
    *flag
}

/// Build the v2 document from a `romanize*` result.
///
/// `text` is the original input. The top-level `tokens`/`score`/
/// `romanization` come from the best path (beam rank 0); with
/// `include_paths` and a genuinely ambiguous input, every kept reading is
/// rendered into `paths`. Entry ids are collected across all rendered paths
/// and resolved once into `entries` (Full only).
fn to_v2<P>(
    ctx: &KaniranContext,
    text: &str,
    segments: &[RomanizeStarSegment<P>],
    method: KaniRomanizeMethod<'_>,
    options: V2Options,
) -> Result<V2Document, KaniDbError> {
    // Context choice mirrors `romanize_star_`'s own normalize call
    // (core/romanize.rs) — keep in sync, or spans desync from segments.
    let context = match method {
        KaniRomanizeMethod::Kana => NormalizationContext::Kana,
        KaniRomanizeMethod::Method(_) => NormalizationContext::Default,
    };
    // Same ～ → ー pass as `romanize_star_`, one character for one, so
    // `original_chars` still lines up with the spans.
    let joined = if ctx.kani_match_ichiran {
        std::borrow::Cow::Borrowed(text)
    } else {
        kani_join_stretch_marks(text)
    };
    let (_normalized, spans) = kani_normalize_spanned(&joined, context);
    let original_chars: Vec<char> = text.chars().collect();

    let builder = V2Builder {
        ctx,
        method,
        include_furigana: options.include_furigana,
        spans: &spans,
        original_chars: &original_chars,
    };

    // Beam ranks available = the most alternatives any one word segment kept.
    let n_paths = segments
        .iter()
        .map(|segment| match segment {
            RomanizeStarSegment::Word(alternatives) => alternatives.len(),
            RomanizeStarSegment::Misc(_) => 0,
        })
        .max()
        .unwrap_or(0);

    let mut entry_seqs: BTreeSet<i32> = BTreeSet::new();

    let best = build_path(&builder, segments, 0, &mut entry_seqs)?;

    let paths = if options.include_paths && n_paths > 1 {
        let mut paths = Vec::with_capacity(n_paths);
        paths.push(best.clone());
        for rank in 1..n_paths {
            paths.push(build_path(&builder, segments, rank, &mut entry_seqs)?);
        }
        Some(paths)
    } else {
        None
    };

    let entries = if options.include_entries {
        Some(build_entries(ctx, &entry_seqs, options.include_furigana)?)
    } else {
        None
    };

    Ok(V2Document {
        text: text.to_owned(),
        romanization: best.romanization,
        score: best.score,
        tokens: best.tokens,
        entries,
        paths,
    })
}

/// Render one beam path (rank `rank`) across all segments into a flat token
/// list. Each word segment contributes its `rank`-th alternative, clamped to
/// its last when it kept fewer. `compound` ids restart per path.
fn build_path<P>(
    builder: &V2Builder<'_>,
    segments: &[RomanizeStarSegment<P>],
    rank: usize,
    entry_seqs: &mut BTreeSet<i32>,
) -> Result<V2Path, KaniDbError> {
    let mut tokens = Vec::new();
    let mut romaji_parts: Vec<String> = Vec::new();
    let mut base = 0usize; // running char offset into the normalized stream
    let mut score_total = 0i32;
    let mut compound_counter = 0u32;

    for segment in segments {
        match segment {
            RomanizeStarSegment::Misc(misc) => {
                let len = misc.chars().count();
                tokens.push(builder.gap_token(misc, base, len));
                romaji_parts.push(misc.clone());
                base += len;
            }
            RomanizeStarSegment::Word(alternatives) => {
                if alternatives.is_empty() {
                    continue;
                }
                let index = rank.min(alternatives.len() - 1);
                let (word_list, score) = &alternatives[index];
                score_total += *score;
                let mut chunk_len = 0usize;
                for (romanized, word_info, _) in word_list {
                    romaji_parts.push(romanized.clone());
                    chunk_len = chunk_len.max(word_info.end.unwrap_or(0));
                    builder.explode_word(
                        word_info,
                        romanized,
                        base,
                        &mut compound_counter,
                        &mut tokens,
                        entry_seqs,
                    )?;
                }
                base += chunk_len;
            }
        }
    }

    // Every path must account for the whole normalized stream, or the
    // verbatim slices above indexed the wrong input chars.
    assert_eq!(
        base,
        builder.spans.normalized_len(),
        "v2 token spans desynced from the normalized input"
    );

    Ok(V2Path {
        score: score_total,
        romanization: join_parts(&romaji_parts),
        tokens,
    })
}

/// The constants threaded through every token.
struct V2Builder<'a> {
    ctx: &'a KaniranContext,
    method: KaniRomanizeMethod<'a>,
    include_furigana: bool,
    spans: &'a KaniNormalizedSpans,
    original_chars: &'a [char],
}

/// What a token inherits from its place in the segmentation: its normalized
/// char span, compound group, suffix flag, and score. Tied analyses of one
/// span share a placement.
#[derive(Debug, Clone, Copy)]
struct TokenPlacement {
    start: usize,
    end: usize,
    compound: Option<u32>,
    is_suffix: bool,
    score: i32,
}

/// One v1 `conj` entry: the analyses it flattens to (one per `via` chain,
/// none when its chain is empty) and whether v1 marks its root form as found
/// in the text (`readok`, taken from the first chain).
struct ConjGroup {
    reading_matched: bool,
    analyses: Vec<V2Analysis>,
}

/// Whether v1 shows a word's own meanings (`has-gloss` in
/// `word_info_gloss_json`): only when it isn't showing a suffix note, its
/// match isn't restricted to specific conjugations, and some sense applies
/// to its reading. Asked only when a root form isn't found, so computed on
/// first use.
struct OwnMeanings<'a> {
    word_info: &'a WordInfo,
    seq: i32,
    possible: bool,
    shown: Option<bool>,
}

impl OwnMeanings<'_> {
    fn shown(&mut self, ctx: &KaniranContext) -> Result<bool, KaniDbError> {
        if !self.possible {
            return Ok(false);
        }
        if let Some(shown) = self.shown {
            return Ok(shown);
        }
        let senses = get_senses_json(
            ctx,
            self.seq,
            &[],
            None,
            Some(|| word_info_reading(ctx, self.word_info)),
        )?;
        let shown = !senses.is_empty();
        self.shown = Some(shown);
        Ok(shown)
    }
}

impl V2Builder<'_> {
    /// The verbatim input slice behind the normalized char range
    /// `[start, end)`.
    fn original_slice(&self, start: usize, end: usize) -> String {
        let norm_len = self.spans.normalized_len();
        let (from, to) = self.spans.source_range(start.min(norm_len), end.min(norm_len));
        self.original_chars[from..to].iter().collect()
    }

    /// Emit a top-level word as one or more tokens: a compound explodes into
    /// adjacent members sharing a fresh `compound` id; everything else is one
    /// token.
    fn explode_word(
        &self,
        word_info: &WordInfo,
        romanized: &str,
        base: usize,
        compound_counter: &mut u32,
        out: &mut Vec<V2Token>,
        entry_seqs: &mut BTreeSet<i32>,
    ) -> Result<(), KaniDbError> {
        let score = word_info.score.unwrap_or(0);
        // An alternative wrapper carries components but is one word at one
        // span, not a compound; route it to `build_token`, which promotes the
        // best entry and fills `alternatives`.
        if word_info.components.is_empty() || word_info.alternative {
            let placement = TokenPlacement {
                start: base + word_info.start.unwrap_or(0),
                end: base + word_info.end.unwrap_or(0),
                compound: None,
                is_suffix: false,
                score,
            };
            out.push(self.build_token(word_info, romanized.to_owned(), placement, entry_seqs)?);
            return Ok(());
        }

        // Members carry the compound's score (v1 gives them none of their
        // own) and no offsets: `member_lengths` splits the compound's span.
        *compound_counter += 1;
        let id = *compound_counter;
        let compound_start = base + word_info.start.unwrap_or(0);
        let compound_end = base + word_info.end.unwrap_or(0);
        let member_texts: Vec<&str> = word_info
            .components
            .iter()
            .map(|member| member.text.as_str())
            .collect();
        let lengths = member_lengths(
            &word_info.text,
            compound_end.saturating_sub(compound_start),
            &member_texts,
        );
        let mut member_start = compound_start;
        for (member, length) in word_info.components.iter().zip(lengths) {
            let member_end = member_start + length;
            let placement = TokenPlacement {
                start: member_start,
                end: member_end,
                compound: Some(id),
                is_suffix: !member.primary,
                score,
            };
            let member_romaji = romanize_word_info(member, self.method);
            out.push(self.build_token(member, member_romaji, placement, entry_seqs)?);
            member_start = member_end;
        }
        Ok(())
    }

    /// Build one token from a single `WordInfo`.
    fn build_token(
        &self,
        word_info: &WordInfo,
        romanization: String,
        placement: TokenPlacement,
        entry_seqs: &mut BTreeSet<i32>,
    ) -> Result<V2Token, KaniDbError> {
        // A tied-analyses wrapper: promote the best entry into the token
        // itself and reference the rest as slim alternatives. All tied
        // entries share the span.
        if word_info.alternative && !word_info.components.is_empty() {
            let (best, rest) = word_info.components.split_first().expect("non-empty");
            let mut token =
                self.build_token(best, romanize_word_info(best, self.method), placement, entry_seqs)?;
            token.alternatives = rest
                .iter()
                .map(|tied| self.build_alternative(tied, entry_seqs))
                .collect::<Result<_, _>>()?;
            return Ok(token);
        }

        let reading = first_reading(word_info);
        // v1 shows a suffix member's grammar note in place of its meanings.
        let suffix = if placement.is_suffix {
            single_seq(&word_info.seq).and_then(|seq| self.suffix_info(seq))
        } else {
            None
        };
        let analyses = self.analyze(word_info, suffix.is_some(), entry_seqs)?;
        let entry = self.reported_entry(word_info, &analyses)?;
        if let Some(entry) = entry {
            entry_seqs.insert(entry);
        }

        let counter = word_info
            .counter
            .as_ref()
            .map(|(value, ordinal)| V2Counter {
                value: strip_value_prefix(value),
                ordinal: *ordinal,
            });

        let text = self.original_slice(placement.start, placement.end);

        // Furigana is derived from the normalized word text; when the
        // verbatim slice differs (exotic input), skip rather than emit
        // segments that don't concatenate to `text`. Entry-less tokens
        // (raw-character fallback paths) have no forms to look up.
        let furigana = match entry {
            Some(seq) if self.include_furigana && text == word_info.text => {
                self.token_furigana(seq, &word_info.text, &reading)?
            }
            _ => Vec::new(),
        };

        Ok(V2Token {
            text,
            reading: Some(reading),
            romanization,
            furigana,
            entry,
            score: Some(placement.score),
            conjugation: analyses,
            compound: placement.compound,
            suffix,
            counter,
            alternatives: Vec::new(),
            gap: false,
        })
    }

    /// A gap token: text with no dictionary match (punctuation, latin,
    /// unrecognized spans). `romanization` is the normalized/romanized form;
    /// `text` stays verbatim.
    fn gap_token(&self, romanization: &str, base: usize, len: usize) -> V2Token {
        V2Token {
            text: self.original_slice(base, base + len),
            romanization: romanization.to_owned(),
            gap: true,
            ..Default::default()
        }
    }

    /// A tied analysis as a slim entry reference with its own score.
    fn build_alternative(
        &self,
        word_info: &WordInfo,
        entry_seqs: &mut BTreeSet<i32>,
    ) -> Result<V2Alternative, KaniDbError> {
        let analyses = self.analyze(word_info, false, entry_seqs)?;
        let entry = self.reported_entry(word_info, &analyses)?;
        if let Some(entry) = entry {
            entry_seqs.insert(entry);
        }
        Ok(V2Alternative {
            entry,
            score: word_info.score.unwrap_or(0),
            reading: first_reading(word_info),
            romanization: romanize_word_info(word_info, self.method),
            conjugation: analyses,
        })
    }

    /// The entry a token reports: v1's id whenever it is a real dictionary
    /// entry, even where a conjugation of another word has the same spelling
    /// (よ is the particle, not a form of いい). Only a generated
    /// conjugation's id gives way to the root of its first analysis.
    fn reported_entry(
        &self,
        word_info: &WordInfo,
        analyses: &[V2Analysis],
    ) -> Result<Option<i32>, KaniDbError> {
        let own = single_seq(&word_info.seq);
        if let Some(seq) = own {
            if self.ctx.store.entry_by_seq(seq)?.is_some_and(|entry| entry.root_p) {
                return Ok(own);
            }
        }
        Ok(analyses.first().map(|analysis| analysis.entry).or(own))
    }

    /// A word's conjugation analyses: v1's `conj` list, one analysis per
    /// `via` chain. Empty for a dictionary form, and for a counter, which v1
    /// shows without conjugations. `shows_note` is whether v1 shows a suffix
    /// grammar note in place of the word's meanings.
    fn analyze(
        &self,
        word_info: &WordInfo,
        shows_note: bool,
        entry_seqs: &mut BTreeSet<i32>,
    ) -> Result<Vec<V2Analysis>, KaniDbError> {
        let Some(seq) = single_seq(&word_info.seq) else {
            return Ok(Vec::new());
        };
        if word_info.counter.is_some() {
            return Ok(Vec::new());
        }
        let text = match &word_info.true_text {
            Some(true_text) => FilterPropsText::One(true_text),
            None => FilterPropsText::None,
        };
        let mut own_meanings = OwnMeanings {
            word_info,
            seq,
            possible: !shows_note
                && matches!(word_info.conjugations, None | Some(WordConjugations::Root)),
            shown: None,
        };
        let groups = self.conj_groups(seq, word_info.conjugations.as_ref(), text, &mut own_meanings)?;
        let analyses: Vec<V2Analysis> = groups.into_iter().flat_map(|group| group.analyses).collect();
        for analysis in &analyses {
            entry_seqs.insert(analysis.entry);
        }
        Ok(analyses)
    }

    /// Walk the conjugation rows for `seq` the way `conj_info_json` does,
    /// one group per v1 `conj` entry. A base row (`seq_via == None`) is one
    /// analysis of the root `seq_from`, spelled in the form the text
    /// conjugates; a word that shows its own meanings drops a base row whose
    /// form isn't found. A `via` row recurses with the forms it was built
    /// from and appends its own steps to each deeper chain. When any group
    /// found its root form, only those are kept.
    fn conj_groups(
        &self,
        seq: i32,
        conjugations: Option<&WordConjugations>,
        text: FilterPropsText<'_>,
        own_meanings: &mut OwnMeanings<'_>,
    ) -> Result<Vec<ConjGroup>, KaniDbError> {
        let one_text;
        let texts: &[&str] = match text {
            FilterPropsText::None => &[],
            FilterPropsText::One(text) => {
                one_text = [text];
                &one_text
            }
            FilterPropsText::Many(texts) => texts,
        };
        let mut groups: Vec<ConjGroup> = Vec::new();
        let mut via_used: Vec<i32> = Vec::new();

        for (conj, props, _key) in select_conjs_and_props(self.ctx, seq, conjugations, text)? {
            if let Some(via) = conj.seq_via {
                if via_used.contains(&via) {
                    continue;
                }
            }
            let conj_datas =
                get_conj_data(self.ctx, seq, FromOrConjIds::ConjIds(vec![conj.id]), &[])?;
            let source_texts = get_original_text_once(&conj_datas, texts);
            let source_refs: Vec<&str> = source_texts.iter().map(String::as_str).collect();
            let surface_steps: Vec<V2Step> = props.iter().map(step_from_prop).collect();

            match conj.seq_via {
                None => {
                    let source_form = if source_refs.is_empty() {
                        None
                    } else {
                        find_words_seqs(self.ctx, &source_refs, &[conj.seq_from])?
                            .into_iter()
                            .next()
                    };
                    if source_form.is_none() && own_meanings.shown(self.ctx)? {
                        continue;
                    }
                    let reading_matched = source_form.is_some();
                    let reading = match source_form {
                        Some(KaniWordDispatchEnum::Kanji(kanji_text)) => {
                            KaniSimpleTextDispatchEnum::Kanji(kanji_text).reading_str(self.ctx)?
                        }
                        Some(KaniWordDispatchEnum::Kana(kana_text)) => {
                            KaniSimpleTextDispatchEnum::Kana(kana_text).reading_str(self.ctx)?
                        }
                        Some(_) => panic!("find_words_seqs returns only kanji or kana texts"),
                        None => reading_str_seq(self.ctx, conj.seq_from)?,
                    };
                    let (base_form, base_reading) =
                        split_reading(reading.map(|reading| strip_marks(&reading)));
                    let description = build_display(&surface_steps);
                    groups.push(ConjGroup {
                        reading_matched,
                        analyses: vec![V2Analysis {
                            entry: conj.seq_from,
                            steps: surface_steps,
                            base_form,
                            base_reading,
                            description,
                            reading_matched,
                        }],
                    });
                }
                Some(via) => {
                    let deeper = self.conj_groups(
                        via,
                        None,
                        FilterPropsText::Many(&source_refs),
                        own_meanings,
                    )?;
                    let reading_matched = deeper.first().is_some_and(|group| group.reading_matched);
                    let analyses = deeper
                        .into_iter()
                        .flat_map(|group| group.analyses)
                        .map(|mut chain| {
                            chain.steps.extend(surface_steps.iter().cloned());
                            chain.description = build_display(&chain.steps);
                            chain
                        })
                        .collect();
                    groups.push(ConjGroup {
                        reading_matched,
                        analyses,
                    });
                    via_used.push(via);
                }
            }
        }

        if groups.iter().any(|group| group.reading_matched) {
            groups.retain(|group| group.reading_matched);
        }
        Ok(groups)
    }

    /// The suffix-grammar annotation for a suffix member's own id (as v1
    /// looks it up): machine class plus display description.
    fn suffix_info(&self, seq: i32) -> Option<V2Suffix> {
        let description = get_suffix_description(self.ctx, seq)?;
        let class = suffix_class(self.ctx).get(&seq).cloned();
        Some(V2Suffix {
            class,
            description: description.to_owned(),
        })
    }

    /// Ruby segments for a token: looked up from the stored furigana of
    /// its entry's kanji forms, or derived from the base form when the
    /// token is a conjugation (see `kanji::kani_furigana`). Empty when
    /// the text has no kanji or no form applies.
    fn token_furigana(
        &self,
        seq: i32,
        text: &str,
        reading: &str,
    ) -> Result<Vec<V2Furigana>, KaniDbError> {
        if !text.chars().any(kani_is_kanji) {
            return Ok(Vec::new());
        }
        let mut kanji_forms = self.ctx.store.kanji_texts_by_seq_any(&[seq])?;
        kanji_forms.sort_by_key(|form| form.ord);
        // Kana forms carry no readings but can be the counter inside a
        // token (十キロ under キロ, 三つ目 under つ).
        let mut kana_forms = self.ctx.store.kana_texts_by_seq_any(&[seq])?;
        kana_forms.sort_by_key(|form| form.ord);
        let mut records: Vec<Cow<'static, str>> = Vec::with_capacity(kanji_forms.len());
        for form in &kanji_forms {
            records.push(
                self.ctx
                    .store
                    .kani_kanji_form_furigana(form.id)?
                    .unwrap_or(Cow::Borrowed("")),
            );
        }
        let forms: Vec<(&str, &str)> = kanji_forms
            .iter()
            .zip(&records)
            .map(|(form, record)| (form.text.as_ref(), record.as_ref()))
            .chain(kana_forms.iter().map(|form| (form.text.as_ref(), "")))
            .collect();
        Ok(kani_token_furigana(text, reading, &forms)
            .into_iter()
            .map(v2_furigana)
            .collect())
    }
}

fn v2_furigana(segment: KaniFuriganaSegment) -> V2Furigana {
    V2Furigana {
        text: segment.text,
        reading: segment.reading,
    }
}

// --- entries table ---

/// The sense_prop tags the entries table surfaces. Superset of the ported
/// senses layer's TAGS (`dict/senses.rs`): adds `misc` and `dial`.
const ENTRY_SENSE_TAGS: &[&str] = &["pos", "s_inf", "stagk", "stagr", "field", "misc", "dial"];

/// Resolve every referenced entry id into a `V2Entry`: forms with
/// commonness, structured senses, and (with `include_furigana`) headword
/// furigana on kanji forms.
fn build_entries(
    ctx: &KaniranContext,
    entry_seqs: &BTreeSet<i32>,
    include_furigana: bool,
) -> Result<BTreeMap<i32, V2Entry>, KaniDbError> {
    let seq_list: Vec<i32> = entry_seqs.iter().copied().collect();

    let mut kanji_rows = ctx.store.kanji_texts_by_seq_any(&seq_list)?;
    kanji_rows.sort_by_key(|row| (row.seq, row.ord));
    let mut kana_rows = ctx.store.kana_texts_by_seq_any(&seq_list)?;
    kana_rows.sort_by_key(|row| (row.seq, row.ord));

    let mut entries: BTreeMap<i32, V2Entry> = BTreeMap::new();
    for &seq in &seq_list {
        let entry_kana: Vec<&KanaText> =
            kana_rows.iter().filter(|row| row.seq == seq).collect();

        let kana: Vec<V2Form> = entry_kana
            .iter()
            .map(|row| V2Form {
                text: row.text.clone().into_owned(),
                common: row.common,
                tags: parse_common_tags(&row.common_tags),
                furigana: Vec::new(),
            })
            .collect();

        let entry_kanji: Vec<_> = kanji_rows.iter().filter(|row| row.seq == seq).collect();

        let mut kanji: Vec<V2Form> = Vec::with_capacity(entry_kanji.len());
        for row in entry_kanji {
            let furigana = if include_furigana {
                match ctx.store.kani_kanji_form_furigana(row.id)? {
                    Some(stored) => kani_furigana_segments(&row.text, &stored)
                        .into_iter()
                        .map(v2_furigana)
                        .collect(),
                    None => Vec::new(),
                }
            } else {
                Vec::new()
            };
            kanji.push(V2Form {
                text: row.text.clone().into_owned(),
                common: row.common,
                tags: parse_common_tags(&row.common_tags),
                furigana,
            });
        }

        entries.insert(
            seq,
            V2Entry {
                kanji,
                kana,
                senses: fetch_senses(ctx, seq)?,
            },
        );
    }
    Ok(entries)
}

/// Structured senses for one entry, straight off the gloss and sense_prop
/// rows. Diverges from the ported senses layer deliberately: arrays instead
/// of joined strings, `misc`/`dial` included, restrictions exposed instead
/// of pre-filtered, and prop groups in row order (no final-group reversal).
fn fetch_senses(ctx: &KaniranContext, seq: i32) -> Result<Vec<V2Sense>, KaniDbError> {
    let gloss_rows = ctx.store.sense_gloss_rows(seq)?;
    let prop_rows = ctx.store.sense_prop_rows_tagged(seq, ENTRY_SENSE_TAGS)?;

    let mut senses: Vec<(i32, V2Sense)> = gloss_rows
        .into_iter()
        .map(|(ord, gloss)| {
            (
                ord,
                V2Sense {
                    pos: Vec::new(),
                    gloss: split_glosses(gloss.as_deref().unwrap_or_default()),
                    info: None,
                    misc: Vec::new(),
                    field: Vec::new(),
                    dial: Vec::new(),
                    restrict_kanji: Vec::new(),
                    restrict_kana: Vec::new(),
                },
            )
        })
        .collect();

    for (sense_ord, tag, text) in prop_rows {
        let Some((_, sense)) = senses.iter_mut().find(|(ord, _)| *ord == sense_ord) else {
            continue;
        };
        let text = text.into_owned();
        match tag.as_ref() {
            "pos" => sense.pos.push(text),
            "s_inf" => match &mut sense.info {
                Some(info) => {
                    info.push_str("; ");
                    info.push_str(&text);
                }
                None => sense.info = Some(text),
            },
            "misc" => sense.misc.push(text),
            "field" => sense.field.push(text),
            "dial" => sense.dial.push(text),
            "stagk" => sense.restrict_kanji.push(text),
            "stagr" => sense.restrict_kana.push(text),
            _ => {}
        }
    }

    // JMdict pos carry-forward: a sense without pos props inherits the
    // previous sense's (same rule as the ported get-senses-json rpos walk).
    let mut prev_pos: Vec<String> = Vec::new();
    for (_, sense) in &mut senses {
        if sense.pos.is_empty() {
            sense.pos = prev_pos.clone();
        } else {
            prev_pos = sense.pos.clone();
        }
    }

    Ok(senses.into_iter().map(|(_, sense)| sense).collect())
}

// --- shared helpers ---

fn step_from_prop(prop: &ConjProp) -> V2Step {
    V2Step {
        form: get_conj_description(prop.conj_type)
            .unwrap_or_default()
            .to_owned(),
        pos: prop.pos.clone(),
        negative: prop.neg == Some(true),
        formal: prop.fml == Some(true),
    }
}

/// The display string: surface form first, deeper steps appended with
/// `" via "`, negation/formality of the surface step trailing.
/// Char length of each compound member's slice of a compound span of
/// `span_len` chars. Member texts are dictionary text and can differ from the
/// written compound (`堅苦しい` + `すぎる` over `堅苦しすぎる`, `いない` written
/// `ない` in `住んでないでしょ`).
///
/// - From the left, members before the last: the prefix each shares with the
///   rest of `compound_text`, stopping at the first that shares none.
/// - From the right, the members after those: the suffix each shares with
///   what is left, stopping at the first that shares none.
/// - Members still unplaced: 1 char each, the last of them the rest.
/// - Every match leaves 1 char per unplaced member; lengths sum to
///   `span_len` (0-length members only when the span is shorter than the
///   member count).
fn member_lengths(compound_text: &str, span_len: usize, member_texts: &[&str]) -> Vec<usize> {
    let compound_chars: Vec<char> = compound_text.chars().collect();
    let chars_between = |from: usize, to: usize| {
        let end = to.min(compound_chars.len());
        &compound_chars[from.min(end)..end]
    };
    let count = member_texts.len();
    let mut lengths = vec![0usize; count];

    let mut left = 0usize; // members placed from the left
    let mut left_end = 0usize;
    while left + 1 < count {
        let shared = member_texts[left]
            .chars()
            .zip(chars_between(left_end, span_len))
            .take_while(|(member_char, compound_char)| member_char == *compound_char)
            .count();
        let room = span_len.saturating_sub(left_end).saturating_sub(count - left - 1);
        let length = shared.min(room);
        if length == 0 {
            break;
        }
        lengths[left] = length;
        left_end += length;
        left += 1;
    }

    let mut right = count; // members from `right` on placed from the right
    let mut right_start = span_len;
    while right > left + 1 {
        let index = right - 1;
        let shared = member_texts[index]
            .chars()
            .rev()
            .zip(chars_between(left_end, right_start).iter().rev())
            .take_while(|(member_char, compound_char)| member_char == *compound_char)
            .count();
        let room = right_start.saturating_sub(left_end).saturating_sub(index - left);
        let length = shared.min(room);
        if length == 0 {
            break;
        }
        lengths[index] = length;
        right_start -= length;
        right = index;
    }

    let mut position = left_end;
    for index in left..right {
        let remaining = right_start.saturating_sub(position);
        let length = if index + 1 == right { remaining } else { remaining.min(1) };
        lengths[index] = length;
        position += length;
    }
    lengths
}

fn build_display(steps: &[V2Step]) -> String {
    let Some((surface, deeper)) = steps.split_last() else {
        return String::new();
    };
    let mut forms = Vec::with_capacity(steps.len());
    forms.push(surface.form.clone());
    forms.extend(deeper.iter().rev().map(|step| step.form.clone()));
    let mut display = forms.join(" via ");
    if surface.negative {
        display.push_str(", negative");
    }
    if surface.formal {
        display.push_str(", formal");
    }
    display
}

/// Split a composite reading (`"食べる 【たべる】"`) into `(base_form,
/// base_reading)`; a kana-only reading is its own base form.
fn split_reading(reading: Option<String>) -> (Option<String>, Option<String>) {
    let Some(reading) = reading else {
        return (None, None);
    };
    match reading.find('【') {
        Some(open) => {
            let kanji = reading[..open].trim().to_owned();
            let kana = reading[open + '【'.len_utf8()..]
                .trim_end_matches('】')
                .trim()
                .to_owned();
            (Some(kanji), Some(kana))
        }
        None => (Some(reading.clone()), Some(reading)),
    }
}

/// First kana reading of a word, marks stripped.
fn first_reading(word_info: &WordInfo) -> String {
    match &word_info.kana {
        None => strip_marks(&word_info.text),
        Some(WordInfoKana::Single(kana)) => strip_marks(kana),
        Some(WordInfoKana::Multi(list)) => list
            .iter()
            .flatten()
            .find_map(first_kana)
            .map(|kana| strip_marks(&kana))
            .unwrap_or_else(|| strip_marks(&word_info.text)),
    }
}

fn first_kana(kana: &WordInfoKana) -> Option<String> {
    match kana {
        WordInfoKana::Single(text) => Some(text.clone()),
        WordInfoKana::Multi(list) => list.iter().flatten().find_map(first_kana),
    }
}

fn single_seq(seq: &Option<WordInfoSeq>) -> Option<i32> {
    match seq {
        Some(WordInfoSeq::Single(seq)) => Some(*seq),
        _ => None,
    }
}

/// Drop the zero-width markers v1 embeds in kana to position romanization
/// boundaries, so v2 readings are clean display strings.
fn strip_marks(reading: &str) -> String {
    reading
        .chars()
        .filter(|char| !matches!(char, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}'))
        .collect()
}

fn strip_value_prefix(value: &str) -> String {
    value.strip_prefix("Value: ").unwrap_or(value).to_owned()
}

/// `"[ichi1][news2][nf25]"` → `["ichi1", "news2", "nf25"]`; empty → empty.
fn parse_common_tags(raw: &str) -> Vec<String> {
    raw.split(['[', ']'])
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Invert the `"; "` gloss join into one string per gloss.
fn split_glosses(joined: &str) -> Vec<String> {
    if joined.is_empty() {
        return Vec::new();
    }
    joined.split("; ").map(str::to_owned).collect()
}

#[cfg(test)]
mod tests;
