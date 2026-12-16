use crate::conn::kani_backend::KaniBackend;
use crate::conn::kani_context::KaniranContext;
use crate::conn::kani_backend::KaniStore;
use crate::dict::dao::{conj_info_short, conj_prop_json, ConjProp, Conjugation, WordConjugations};
use crate::dict::kani_word::{KaniSimpleTextDispatchEnum, KaniWordDispatchEnum};
use crate::dict::load::conjugate::lex_compare;
use crate::dict::readings::{find_words_seqs, get_original_text_once};
use crate::dict::senses::get_senses_json;
use crate::dict::word_info_str::{entry_info_short, reading_str_seq};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::HashSet;

/// Port of `ichiran/dict:*no-conj-data*` (`dict.lisp:329`).
///
/// Set of seqs for JMdict entries that have no rows in the
/// `conjugation` table.
/// `_cache` suffix because the bare name `no_conj_data` is reserved
/// for the predicate function port at `dict.lisp:339`
/// ([`crate::dict::conj::no_conj_data`]).
pub fn no_conj_data_cache(ctx: &KaniranContext) -> &HashSet<i32> {
    &ctx.no_conj_data
}

pub fn build_no_conj_data(store: &KaniStore) -> Result<HashSet<i32>, crate::conn::KaniDbError> {
    let seqs: Vec<i32> = store.no_conj_seqs()?;
    Ok(seqs.into_iter().collect())
}

/// Port of `ichiran/dict:conj-data` (`dict.lisp:327`).
///
/// In-memory record carrying one (entry, conjugation-from, optional
/// via-entry, conj-prop, source-text-pairs) tuple describing a single
/// conjugation candidate.
#[derive(Debug, Clone)]
pub struct ConjData {
    pub seq: Option<i32>,
    pub from: Option<i32>,
    pub via: Option<i32>,
    pub prop: Option<ConjProp>,
    pub src_map: Vec<(String, String)>,
}

/// Port of `ichiran/dict:no-conj-data` (`dict.lisp:339`).
///
/// True when `seq` has no rows in the `conjugation` table.
pub fn no_conj_data(ctx: &KaniranContext, seq: i32) -> bool {
    ctx.no_conj_data.contains(&seq)
}

/// Conjugation links kaniran ignores, as `(seq, from)` pairs. The loader
/// attaches a generated form to an existing entry with the same kana, which
/// makes these two particles conjugations of unrelated adjectives. ichiran
/// keeps both links; its errata deletes the same kind of link for an older
/// ない entry (`dict-errata.lisp:561`).
pub static KANI_IGNORED_CONJ_LINKS: &[(i32, i32)] = &[
    (2029110, 2861097), // な (particle) as the adjective stem of ない (emphatic suffix)
    (2029090, 2820690), // よ (particle) as the adjective stem of いい
];

/// Drops the [`KANI_IGNORED_CONJ_LINKS`] rows; keeps every row under the
/// `match_ichiran` setting.
fn kani_drop_ignored_conj_links(
    ctx: &KaniranContext,
    mut conjs: Vec<Conjugation>,
) -> Vec<Conjugation> {
    if !ctx.kani_match_ichiran {
        conjs.retain(|conj| !KANI_IGNORED_CONJ_LINKS.contains(&(conj.seq, conj.seq_from)));
    }
    conjs
}

/// Transliteration of `ichiran/dict:get-conj-data` (`dict.lisp:340`).
///
/// Walks the `conjugation` table for one `seq`, joins each row to its
/// `conj_prop` rows and `conj_source_reading` rows, and packs the
/// result as a [`ConjData`] per `(conjugation, conj-prop)` pair. When
/// `texts` is non-empty, conjugations whose `conj_source_reading.text`
/// doesn't intersect that set are dropped.
#[derive(Debug, Clone)]
pub enum FromOrConjIds {
    /// Lisp `NIL` — fetch every conjugation row for the seq.
    All,
    /// Lisp `:root` — short-circuit to an empty result.
    Root,
    /// Lisp integer `from/conj-ids` — fetch conjugations whose
    /// `conjugation.from` column equals the integer.
    From(i32),
    /// Lisp list `from/conj-ids` — fetch conjugations whose `id` is in
    /// the list.
    ConjIds(Vec<i32>),
}

pub fn get_conj_data(
    ctx: &KaniranContext,
    seq: i32,
    from_or_conj_ids: FromOrConjIds,
    texts: &[&str],
) -> Result<Vec<ConjData>, crate::conn::KaniDbError> {
    if matches!(from_or_conj_ids, FromOrConjIds::Root) || no_conj_data(ctx, seq) {
        return Ok(Vec::new());
    }

    let filter_by_texts = !texts.is_empty();
    let texts_owned: Vec<String> = texts.iter().map(|s| (*s).to_string()).collect();

    let conjs: Vec<Conjugation> = match &from_or_conj_ids {
        FromOrConjIds::All => ctx.store.conjs_by_seq(seq)?,
        FromOrConjIds::ConjIds(ids) => ctx.store.conjs_by_seq_and_ids(seq, ids)?,
        FromOrConjIds::From(from) => ctx.store.conjs_by_seq_and_from(seq, *from)?,
        FromOrConjIds::Root => unreachable!("filtered out at the top of the function"),
    };
    // not in ichiran
    let conjs = kani_drop_ignored_conj_links(ctx, conjs);

    let mut out: Vec<ConjData> = Vec::new();
    for conj in conjs {
        let src_map: Vec<(String, String)> = if filter_by_texts {
            ctx.store
                .conj_source_readings_by_conj_id_and_texts(conj.id, &texts_owned)?
                .into_iter()
                .map(|(text, source)| (text.into_owned(), source.into_owned()))
                .collect()
        } else {
            ctx.store
                .conj_source_readings_by_conj_id(conj.id)?
                .into_iter()
                .map(|(text, source)| (text.into_owned(), source.into_owned()))
                .collect()
        };
        if filter_by_texts && src_map.is_empty() {
            continue;
        }

        let props: Vec<ConjProp> = ctx.store.conj_props_by_conj_id(conj.id)?;
        for prop in props {
            out.push(make_conj_data(
                Some(conj.seq),
                Some(conj.seq_from),
                conj.seq_via,
                Some(prop),
                src_map.clone(),
            ));
        }
    }
    Ok(out)
}

/// Port of `ichiran/dict:select-conjs` (`dict.lisp:1603`).
///
/// Selects the conjugation rows for `seq`: restricted to `conj_ids`
/// when given, or the root (null-via) rows otherwise.
pub fn select_conjs(
    ctx: &KaniranContext,
    seq: i32,
    conj_ids: Option<&WordConjugations>,
) -> Result<Vec<Conjugation>, crate::conn::KaniDbError> {
    match conj_ids {
        // (if conj-ids …) truthy branch
        Some(WordConjugations::Root) => Ok(Vec::new()),
        // (select-dao 'conjugation (:and (:= 'seq seq) (:in 'id (:set conj-ids))))
        Some(WordConjugations::Ids(ids)) => ctx
            .store
            .conjs_by_seq_and_ids(seq, ids)
            .map(|conjs| kani_drop_ignored_conj_links(ctx, conjs)),
        // (or (select-dao … (:is-null 'via)) (select-dao … seq))
        None => {
            let with_null_via: Vec<Conjugation> =
                kani_drop_ignored_conj_links(ctx, ctx.store.conjs_by_seq_via_null(seq)?);
            if with_null_via.is_empty() {
                ctx.store.conjs_by_seq(seq).map(|conjs| kani_drop_ignored_conj_links(ctx, conjs))
            } else {
                Ok(with_null_via)
            }
        }
    }
}

/// Port of `ichiran/dict:conj-type-order` (`dict.lisp:1612`).
///
/// Swaps conj-type 10 and 13 (Continuative and Imperative) so the
/// former sorts first; all other types pass through unchanged.
pub fn conj_type_order(conj_type: i32) -> i32 {
    match conj_type {
        10 => 13,
        13 => 10,
        _ => conj_type,
    }
}

/// Port of `ichiran/dict:is-rareru` (`dict.lisp:1619`).
///
/// True when `text` ends with one of the passive/potential forms
/// られる / られます / られない / られません.
pub fn is_rareru(text: &str) -> bool {
    text.ends_with("られる")
        || text.ends_with("られます")
        || text.ends_with("られない")
        || text.ends_with("られません")
}

/// Port of `ichiran/dict:filter-props` (`dict.lisp:1627`).
///
/// Removes Passive (conj-type 6) props on `v1`/`v1s`/`vk` words whose
/// text isn't a れる form. `text` may be nil, one string, or a list.
#[derive(Clone, Copy)]
pub enum FilterPropsText<'a> {
    None,
    One(&'a str),
    Many(&'a [&'a str]),
}

pub fn filter_props<'a>(props: &'a [ConjProp], text: FilterPropsText<'_>) -> Vec<&'a ConjProp> {
    let mut result = Vec::new();
    for prop in props {
        // (and text (= (conj-type prop) 6) (find (pos prop) '("v1" "v1s" "vk")) (not …))
        let drop_passive = match text {
            // text nil → (and text …) short-circuits → keep prop
            FilterPropsText::None => false,
            FilterPropsText::One(text) => {
                prop.conj_type == 6
                    && ["v1", "v1s", "vk"].contains(&prop.pos.as_str())
                    && !is_rareru(text)
            }
            // empty list is nil → (and text …) short-circuits → keep prop
            FilterPropsText::Many(text) => {
                !text.is_empty()
                    && prop.conj_type == 6
                    && ["v1", "v1s", "vk"].contains(&prop.pos.as_str())
                    && !text.iter().any(|text| is_rareru(text))
            }
        };
        if !drop_passive {
            result.push(prop);
        }
    }
    result
}

/// Port of `ichiran/dict:select-conjs-and-props` (`dict.lisp:1638`).
///
/// Looks up the conjugations for `seq`, pairs each with its filtered
/// conjugation properties, and sorts by (root-vs-via, conj-type-order).
pub fn select_conjs_and_props(
    ctx: &KaniranContext,
    seq: i32,
    conj_ids: Option<&WordConjugations>,
    text: FilterPropsText<'_>,
) -> Result<Vec<(Conjugation, Vec<ConjProp>, [i32; 2])>, crate::conn::KaniDbError> {
    let mut result: Vec<(Conjugation, Vec<ConjProp>, [i32; 2])> = Vec::new();
    // (loop for conj in (select-conjs seq conj-ids) …)
    for conj in select_conjs(ctx, seq, conj_ids)? {
        // (select-dao 'conj-prop (:= 'conj-id (id conj)))
        let props: Vec<ConjProp> = ctx.store.conj_props_by_conj_id(conj.id)?;
        // (loop for prop in props minimizing (conj-type-order (conj-type prop)))
        let val = props
            .iter()
            .map(|prop| conj_type_order(prop.conj_type))
            .min()
            .unwrap_or(0);
        // (filter-props props text)
        let fprops: Vec<ConjProp> = filter_props(&props, text).into_iter().cloned().collect();
        // (list (if (eql (seq-via conj) :null) 0 1) val)
        let key = [if conj.seq_via.is_none() { 0 } else { 1 }, val];
        result.push((conj, fprops, key));
    }
    // (sort … (lex-compare '<) :key 'third)
    let key_cmp = lex_compare(|left: &i32, right: &i32| left < right);
    result.sort_by(|left, right| {
        if key_cmp(&left.2, &right.2) {
            Ordering::Less
        } else if key_cmp(&right.2, &left.2) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    Ok(result)
}

/// Port of `ichiran/dict:print-conj-info` (`dict.lisp:1648`).
///
/// Writes a human-readable conjugation chain for `seq` into `out`,
/// recursing through each `via` source entry it hasn't already printed.
pub fn print_conj_info(
    ctx: &KaniranContext,
    seq: i32,
    conjugations: Option<&WordConjugations>,
    out: &mut String,
) -> Result<(), crate::conn::KaniDbError> {
    let mut via_used: Vec<Option<i32>> = Vec::new();
    // (select-conjs-and-props seq conjugations) — print-conj-info passes no text
    for (conj, props, _) in
        select_conjs_and_props(ctx, seq, conjugations, FilterPropsText::None)?
    {
        let via = conj.seq_via;
        // unless (member via via-used)
        if via_used.contains(&via) {
            continue;
        }
        // dict.lisp:1655 — "~%~:[ ~;[~] Conjugation: ~a" (first → "[", else " ")
        let mut first = true;
        for conj_prop in &props {
            out.push_str(&format!(
                "\n{} Conjugation: {}",
                if first { "[" } else { " " },
                conj_info_short(conj_prop)
            ));
            first = false;
        }
        // (if (eql via :null) ...)
        match via {
            None => {
                // (format out "~%  ~a" (entry-info-short (seq-from conj)))
                out.push_str(&format!(
                    "\n  {}",
                    entry_info_short(ctx, conj.seq_from, None)?
                ));
            }
            Some(via_seq) => {
                // (format out "~% --(via)--")
                out.push_str("\n --(via)--");
                // (print-conj-info via :out out)
                print_conj_info(ctx, via_seq, None, out)?;
                // (push via via-used)
                via_used.push(via);
            }
        }
        // (princ " ]" out)
        out.push_str(" ]");
    }
    Ok(())
}

/// Port of `ichiran/dict:conj-info-json*` (`dict.lisp:1664`).
///
/// Builds the per-conjugation JSON objects (prop list, reading, gloss,
/// and any `via` chain) for an entry's conjugation data, recursing into
/// [`crate::dict::conj::conj_info_json`] for `via`-linked sources.
/// A `via` entry with no original text, or whose `via` chain comes back
/// empty, is dropped, as in ichiran 3d8f543 (2026-07-04); the
/// `match_ichiran` setting keeps it, as ichiran a97280c does.
pub fn conj_info_json_star_(
    ctx: &KaniranContext,
    seq: i32,
    conjugations: Option<&WordConjugations>,
    text: FilterPropsText<'_>,
    has_gloss: bool,
) -> Result<Vec<Value>, crate::conn::KaniDbError> {
    // (get-original-text-once … text) coerces a lone string to a list.
    let one_text;
    let texts: &[&str] = match text {
        FilterPropsText::None => &[],
        FilterPropsText::One(text) => {
            one_text = [text];
            &one_text
        }
        FilterPropsText::Many(text) => text,
    };

    let mut via_used: Vec<i32> = Vec::new();
    let mut result: Vec<Value> = Vec::new();

    for (conj, props, _key) in select_conjs_and_props(ctx, seq, conjugations, text)? {
        let via = conj.seq_via;
        // unless (member via via-used) — via-used only ever holds non-null vias
        if let Some(via) = via {
            if via_used.contains(&via) {
                continue;
            }
        }

        // (get-original-text-once (get-conj-data seq (list (id conj))) text)
        let conj_datas =
            get_conj_data(ctx, seq, FromOrConjIds::ConjIds(vec![conj.id]), &[])?;
        let orig_text = get_original_text_once(&conj_datas, texts);
        let orig_text_refs: Vec<&str> = orig_text.iter().map(String::as_str).collect();

        // ("prop" (loop … do (push (pos conj-prop) conj-pos) collect (conj-prop-json conj-prop)))
        let mut conj_pos: Vec<String> = Vec::new();
        let mut prop_array: Vec<Value> = Vec::new();
        for conj_prop in &props {
            conj_pos.push(conj_prop.pos.clone());
            prop_array.push(conj_prop_json(conj_prop));
        }
        let mut js = Map::new();
        js.insert("prop".to_owned(), Value::Array(prop_array));

        match via {
            // dict.lisp:1676 ((eql via :null))
            None => {
                let orig_reading: Option<KaniWordDispatchEnum> = if orig_text.is_empty() {
                    None
                } else {
                    // (car (find-words-seqs orig-text (seq-from conj)))
                    find_words_seqs(ctx, &orig_text_refs, &[conj.seq_from])
                        ?
                        .into_iter()
                        .next()
                };
                // (when (and has-gloss (not orig-reading)) (return-from outer nil))
                if has_gloss && orig_reading.is_none() {
                    continue;
                }
                let has_orig_reading = orig_reading.is_some();
                // ("reading" (reading-str (or orig-reading (seq-from conj))))
                let reading = match &orig_reading {
                    Some(KaniWordDispatchEnum::Kanji(kanji_text)) => {
                        KaniSimpleTextDispatchEnum::Kanji(kanji_text.clone())
                            .reading_str(ctx)
                            ?
                    }
                    Some(KaniWordDispatchEnum::Kana(kana_text)) => {
                        KaniSimpleTextDispatchEnum::Kana(kana_text.clone())
                            .reading_str(ctx)
                            ?
                    }
                    Some(_) => panic!("find-words-seqs returns only kanji-text / kana-text"),
                    None => reading_str_seq(ctx, conj.seq_from)?,
                };
                let reading = match reading {
                    Some(reading) => Value::String(reading),
                    None => Value::Array(Vec::new()),
                };
                // ("gloss" (get-senses-json (seq-from conj) :pos-list conj-pos
                //           :reading-getter (lambda () orig-reading)))
                let gloss = get_senses_json(
                    ctx,
                    conj.seq_from,
                    &conj_pos,
                    None,
                    Some(move || Ok(orig_reading)),
                )
                ?;
                js.insert("reading".to_owned(), reading);
                js.insert("gloss".to_owned(), Value::Array(gloss));
                // ("readok" (when orig-reading t))
                js.insert(
                    "readok".to_owned(),
                    if has_orig_reading {
                        Value::Bool(true)
                    } else {
                        Value::Array(Vec::new())
                    },
                );
            }
            // dict.lisp:1688 (progn (let ((cij (conj-info-json via …))) …) (push via via-used))
            Some(via) => {
                // ichiran 3d8f543 (unless orig-text (return-from outer nil)); off
                // under the match_ichiran setting.
                if orig_text.is_empty() && !ctx.kani_match_ichiran {
                    continue;
                }
                let cij = conj_info_json(
                    ctx,
                    via,
                    None,
                    FilterPropsText::Many(&orig_text_refs),
                    has_gloss,
                )
                ?;
                if !cij.is_empty() {
                    // ("readok" (jsown:val (car cij) "readok")) — jsown:val errors on an
                    // absent readok (a via chain whose recursive result is empty); the
                    // Rust treats absent as the nil value, unreachable with real data.
                    let readok = cij[0]
                        .get("readok")
                        .cloned()
                        .unwrap_or(Value::Array(Vec::new()));
                    js.insert("via".to_owned(), Value::Array(cij));
                    js.insert("readok".to_owned(), readok);
                } else if !ctx.kani_match_ichiran {
                    // ichiran 3d8f543 (if cij … (return-from outer nil)); off
                    // under the match_ichiran setting.
                    continue;
                }
                via_used.push(via);
            }
        }

        // (list js)
        result.push(Value::Object(js));
    }

    Ok(result)
}

/// Port of `ichiran/dict:conj-info-json` (`dict.lisp:1697`).
///
/// Wraps [`crate::dict::conj::conj_info_json_star_`], keeping
/// only the `readok`-true entries and falling back to the full list
/// when none pass.
// (jsown:val c "readok") as a generalized boolean — t is truthy, jsown's
// nil-rendering [] is falsy.
fn readok_truthy(entry: &Value) -> bool {
    match entry.get("readok") {
        Some(Value::Bool(readok)) => *readok,
        Some(Value::Array(readok)) => !readok.is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

pub fn conj_info_json(
    ctx: &KaniranContext,
    seq: i32,
    conjugations: Option<&WordConjugations>,
    text: FilterPropsText<'_>,
    has_gloss: bool,
) -> Result<Vec<Value>, crate::conn::KaniDbError> {
    // (apply 'conj-info-json* seq rest)
    let cij = conj_info_json_star_(ctx, seq, conjugations, text, has_gloss)?;
    // (remove-if-not (lambda (c) (jsown:val c "readok")) cij) / (or fcij cij)
    // — decide which list survives first, then filter by move so the
    // kept entries' JSON trees are never deep-cloned.
    if !cij.iter().any(readok_truthy) {
        return Ok(cij);
    }
    Ok(cij
        .into_iter()
        .filter(readok_truthy)
        .collect())
}

/// Port of `ichiran/dict:simplify-reading-list` (`dict.lisp:1704`).
///
/// Collapse a list of readings into one display string per distinct
/// de-spaced reading, marking the word boundaries the spaces encoded.
/// For each reading the spaces are stripped and the boundary positions
/// recorded; readings sharing the same de-spaced text are merged. A
/// boundary every merged reading agrees on becomes a space; a boundary
/// only some readings carried becomes a `·` (`#\MIDDLE_DOT`, U+00B7).
/// Mirrors `(remove-duplicates positions)`. Order is unobservable here
/// (callers either sort the result or use it only for `count`), so this
/// keeps first occurrences.
fn remove_duplicates(positions: &[usize]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for &position in positions {
        if !out.contains(&position) {
            out.push(position);
        }
    }
    out
}

pub fn simplify_reading_list(reading_list: &[String]) -> Vec<String> {
    // assoc entries are `(can cnt . spos)`: de-spaced text, count of
    // readings that mapped to it, and the accumulated boundary positions
    // (each reading's positions concatenated, cross-reading duplicates
    // kept so `count` below can measure agreement). Kept in encounter
    // order (Lisp builds the reverse and `nreverse`s; see the push arm).
    let mut assoc: Vec<(String, i32, Vec<usize>)> = Vec::new();
    for reading in reading_list {
        let mut can = String::new();
        let mut spos: Vec<usize> = Vec::new();
        let mut off: usize = 0;
        for (i, char) in reading.chars().enumerate() {
            if char == ' ' {
                spos.push(i - off);
                off += 1;
            } else {
                can.push(char);
            }
        }
        let spos = remove_duplicates(&spos);
        match assoc.iter_mut().find(|(entry_can, _, _)| *entry_can == can) {
            // dict.lisp:1713 — (setf (cddr a) (nconc spos (cddr a))) (incf (cadr a)).
            Some(entry) => {
                entry.2.extend(spos);
                entry.1 += 1;
            }
            // dict.lisp:1714 — (push (list* can 1 spos) assoc). Lisp pushes
            // onto the front and `nreverse`s at the end; appending here builds
            // the same encounter order directly.
            None => assoc.push((can, 1, spos)),
        }
    }
    let mut out: Vec<String> = Vec::with_capacity(assoc.len());
    for (can, cnt, spos) in &assoc {
        let mut sspos = remove_duplicates(spos);
        sspos.sort_unstable();
        let mut sspos = sspos.into_iter().peekable();
        let mut s = String::new();
        for (i, char) in can.chars().enumerate() {
            if sspos.peek() == Some(&i) {
                let count = spos.iter().filter(|&&position| position == i).count() as i32;
                s.push(if count == *cnt { ' ' } else { '\u{00B7}' });
                sspos.next();
            }
            s.push(char);
        }
        out.push(s);
    }
    out
}

/// Port of `ichiran/dict:conj-data-from` (`dict.lisp:325`).
///
/// Returns a [`ConjData`]'s `from` field — the seq id of the source
/// entry the conjugation derives from.
pub fn conj_data_from(cd: &ConjData) -> Option<i32> {
    cd.from
}

/// Port of `ichiran/dict:conj-data-prop` (`dict.lisp:325`).
///
/// Returns a [`crate::dict::conj::ConjData`]'s `prop` field — its
/// `conj-prop` row.
pub fn conj_data_prop(cd: &ConjData) -> Option<ConjProp> {
    cd.prop.clone()
}

/// Port of `ichiran/dict:make-conj-data` (`dict.lisp:325`).
///
/// Constructor for the `conj-data` struct (slots seq, from, via, prop,
/// src-map).
pub fn make_conj_data(
    seq: Option<i32>,
    from: Option<i32>,
    via: Option<i32>,
    prop: Option<ConjProp>,
    src_map: Vec<(String, String)>,
) -> ConjData {
    ConjData {
        seq,
        from,
        via,
        prop,
        src_map,
    }
}

#[cfg(test)]
mod tests;
