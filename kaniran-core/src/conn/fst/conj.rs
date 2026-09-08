//! Flat conjugation rows: packed props, errata overrides, and
//! query-time source-reading regeneration (the source-reading slice
//! of `insert-conjugation`, `dict-load.lisp:377`).

use crate::conn::KaniDbError;
use crate::conn::kani_backend::KaniBackend;
use crate::dict::dao::ConjProp;
use crate::dict::load::conj_rules::conj_rules;
use crate::dict::load::conjugate::construct_conjugation;
use crate::dict::load::pos::get_pos_index;
use std::collections::HashSet;

/// One `conjugation` table row plus its `conj_prop` flags, flattened.
/// The archive stores no `conj_prop` / `conj_source_reading` tables:
///   - `packed_prop`: the single `conj_prop` row bit-packed, or
///     [`KANI_CONJ_PROP_ESCAPE`] with the props in
///     [`KaniFstExtraPropsTable`],
///   - source readings: regenerated from the flags at query time;
///     errata rows stored verbatim in [`KaniFstCsrOverrideRow`]s.
///
/// ```text
/// KaniFstFlatConjRow {
///     conj_id: 2216, seq: 10011927, root_seq: 1600260, via_seq: 0,
///     packed_prop: 0x0005021c,  // pos "v1" (28), conj_type 2, neg/fml Some(false)
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstFlatConjRow {
    /// The real stored `conjugation.id`.
    pub conj_id: i32,
    pub seq: i32,
    /// `conjugation.seq_from`.
    pub root_seq: i32,
    /// `conjugation.seq_via`, with `0` standing for NULL.
    pub via_seq: i32,
    pub packed_prop: u32,
}

/// Marker value in [`KaniFstFlatConjRow::packed_prop`]: this row's
/// props (more than one) live in the snapshot's
/// [`KaniFstExtraPropsTable`] under its `conj_id`.
pub const KANI_CONJ_PROP_ESCAPE: u32 = 1 << 31;

/// Two-bit encoding of an `Option<bool>` flag inside a packed prop.
fn pack_option_bool(flag: Option<bool>) -> u32 {
    match flag {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

fn unpack_option_bool(bits: u32) -> Option<bool> {
    match bits {
        0 => None,
        1 => Some(false),
        _ => Some(true),
    }
}

/// Bit-pack one `conj_prop` row: `pos` index in bits 0–7, `conj_type`
/// in bits 8–15, `neg` in 16–17, `fml` in 18–19 (see
/// [`pack_option_bool`]). Dump-time only; panics when a field
/// outgrows its bits or `pos` is not a known kwpos tag.
pub fn kani_pack_conj_prop(
    conj_type: i32,
    pos: &str,
    neg: Option<bool>,
    fml: Option<bool>,
) -> u32 {
    let pos_id = crate::dict::load::pos::get_pos_index(pos)
        .unwrap_or_else(|| panic!("conj_prop.pos {pos:?} is not a known kwpos tag"));
    let pos_bits = u32::try_from(pos_id)
        .ok()
        .filter(|bits| *bits < 256)
        .unwrap_or_else(|| panic!("conj_prop pos index {pos_id} does not fit 8 bits"));
    let conj_type_bits = u32::try_from(conj_type)
        .ok()
        .filter(|bits| *bits < 256)
        .unwrap_or_else(|| panic!("conj_prop.conj_type {conj_type} does not fit 8 bits"));
    // Round-trip guard: serving unpacks through get_pos, which must
    // hand back the exact stored tag.
    let round_trip = crate::dict::load::pos::get_pos(pos_id);
    assert_eq!(
        round_trip,
        Some(pos),
        "kwpos index {pos_id} does not round-trip pos tag {pos:?}",
    );
    pos_bits | (conj_type_bits << 8) | (pack_option_bool(neg) << 16) | (pack_option_bool(fml) << 18)
}

/// Reverse of [`kani_pack_conj_prop`]:
/// `(conj_type, pos, neg, fml)`. The caller must have checked for
/// [`KANI_CONJ_PROP_ESCAPE`] first.
pub fn kani_unpack_conj_prop(packed: u32) -> (i32, &'static str, Option<bool>, Option<bool>) {
    let pos_id = (packed & 0xff) as i32;
    let pos = crate::dict::load::pos::get_pos(pos_id)
        .unwrap_or_else(|| panic!("packed conj prop holds unknown pos index {pos_id}"));
    let conj_type = ((packed >> 8) & 0xff) as i32;
    let neg = unpack_option_bool((packed >> 16) & 0b11);
    let fml = unpack_option_bool((packed >> 18) & 0b11);
    (conj_type, pos, neg, fml)
}

/// Packed props of the flat-conj rows that carry more than one
/// `conj_prop` row (~15.6k of 2.37M). `conj_ids` is ascending for
/// binary search; key `i` owns `packed[offsets[i]..offsets[i + 1]]`,
/// each element a [`kani_pack_conj_prop`] value, in `conj_prop`-id
/// order.
///
/// ```text
/// // conj 123 has two props:
/// KaniFstExtraPropsTable {
///     conj_ids: vec![123], offsets: vec![0, 2],
///     packed: vec![0x0005021c, 0x0005031c],
/// }
/// ```
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstExtraPropsTable {
    pub conj_ids: Vec<i32>,
    pub offsets: Vec<u32>,
    pub packed: Vec<u32>,
}

impl ArchivedKaniFstExtraPropsTable {
    /// The packed props stored for `conj_id`, in `conj_prop`-id order.
    pub fn get(&self, conj_id: i32) -> Option<&[rkyv::Archived<u32>]> {
        let pos = self
            .conj_ids
            .binary_search_by(|probe| probe.to_native().cmp(&conj_id))
            .ok()?;
        let start = self.offsets[pos].to_native() as usize;
        let end = self.offsets[pos + 1].to_native() as usize;
        Some(&self.packed[start..end])
    }
}

/// One verbatim `(text, source_text)` source-reading pair of an errata
/// conjugation, referenced from [`KaniFstCsrOverridesTable`].
///
/// ```text
/// KaniFstCsrOverridePairRow { text: "じゃ", source_text: "だ" }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstCsrOverridePairRow {
    pub text: String,
    pub source_text: String,
}

/// Verbatim `conj_source_reading` pairs of the errata conjugations —
/// rows regeneration cannot reproduce. `conj_ids` ascending; key `i`
/// owns `pairs[offsets[i]..offsets[i + 1]]` in stored id order. A
/// `conj_id` present with an EMPTY pair range is a real answer: serve
/// nothing, do not regenerate.
///
/// ```text
/// KaniFstCsrOverridesTable {
///     conj_ids: vec![2089123], offsets: vec![0, 1],
///     pairs: vec![KaniFstCsrOverridePairRow { text: "じゃ", source_text: "だ" }],
/// }
/// ```
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstCsrOverridesTable {
    pub conj_ids: Vec<i32>,
    pub offsets: Vec<u32>,
    pub pairs: Vec<KaniFstCsrOverridePairRow>,
}

impl ArchivedKaniFstCsrOverridesTable {
    /// The verbatim pairs stored for `conj_id`, in stored id order —
    /// `None` when the conjugation is not an errata row (regenerate
    /// instead). `Some(&[])` is a real answer: serve no pairs.
    pub fn get(
        &self,
        conj_id: i32,
    ) -> Option<&[<KaniFstCsrOverridePairRow as rkyv::Archive>::Archived]> {
        let pos = self
            .conj_ids
            .binary_search_by(|probe| probe.to_native().cmp(&conj_id))
            .ok()?;
        let start = self.offsets[pos].to_native() as usize;
        let end = self.offsets[pos + 1].to_native() as usize;
        Some(&self.pairs[start..end])
    }
}


// --- source-reading regeneration ---

/// One conjugatable reading of the base entry: `(text, ord, kanji_flag)`
/// where `kanji_flag` is 1 for a `kanji_text` row, 0 for a `kana_text`
/// row — the `(reading ord kanji-flag)` triple `conjugate-entry-inner`
/// iterates (`dict-load.lisp:325-330`).
pub type KaniConjBaseReading = (String, i32, i32);

/// One reconstructed `conj-matrix` cell row, the
/// `(conj-text kanji-flag reading ord onum)` 5-tuple pushed at
/// `dict-load.lisp:338-341`.
type CellRow = (String, i32, String, i32, i32);

/// Rebuild the `(text, source_text)` source readings of one conjugation
/// row from its flags and the base entry's readings.
///
/// `readings` are the base entry's conjugatable readings (kanji rows
/// first, then kana rows, each in table order), `all_reading_texts` is
/// every reading of the base entry (not restricted to conjugatable
/// rows), and `props` are the row's `conj_prop` rows in `conj_prop`-id
/// order — the order the cross-prop set-difference depends on.
pub fn regenerate_row_sources_from_readings(
    readings: &[KaniConjBaseReading],
    all_reading_texts: &HashSet<String>,
    props: &[ConjProp],
) -> Vec<(String, String)> {
    let mut accumulated: Vec<(String, String)> = Vec::new();
    let mut accumulated_set: HashSet<(String, String)> = HashSet::new();

    for prop in props {
        let Some(pos_id) = get_pos_index(&prop.pos) else {
            continue;
        };
        // None = upstream `ignore-neg`/`ignore-fml`; the surviving
        // rules are the false side.
        let want_neg = prop.neg.unwrap_or(false);
        let want_fml = prop.fml.unwrap_or(false);

        // dict-load.lisp:316-341 — this prop's matrix cell over
        // (reading × matching rule). Readings append in table order
        // (kanji then kana); the stable sort keeps that for ties.
        // Reversed registry iteration = get-conj-rules' read order
        // (dict-load.lisp:281).
        let rules = conj_rules().get(&pos_id).map(Vec::as_slice).unwrap_or(&[]);
        let mut cell: Vec<CellRow> = Vec::new();
        for (reading, ord, kanji_flag) in readings {
            for rule in rules.iter().rev() {
                if rule.conj != prop.conj_type || rule.neg != want_neg || rule.fml != want_fml {
                    continue;
                }
                let conj_text = construct_conjugation(reading, rule);
                cell.push((conj_text, *kanji_flag, reading.clone(), *ord, rule.onum));
            }
        }

        // dict-load.lisp:356 — drop rows whose conjugated text is an
        // original reading of the base entry.
        cell.retain(|item| !all_reading_texts.contains(&item.0));
        if cell.is_empty() {
            continue;
        }

        // dict-load.lisp:379 — (sort readings (lex-compare #'<) :key #'cdddr),
        // cdddr = (ord onum). Rust's sort_by is stable, matching
        // lex-compare's "neither less" → keep order behaviour.
        cell.sort_by(|left, right| (left.3, left.4).cmp(&(right.3, right.4)));

        // dict-load.lisp:384 — (unless kana-readings (return nil)): a
        // cell with no kana reading writes nothing.
        if !cell.iter().any(|item| item.1 == 0) {
            continue;
        }

        // dict-load.lisp:380-382 / :437 — source readings are
        // (conj_text, reading); set-difference against what the row
        // already holds, then remove-duplicates (keep last).
        let this: Vec<(String, String)> = cell
            .iter()
            .map(|item| (item.0.clone(), item.2.clone()))
            .collect();
        let diff: Vec<(String, String)> = this
            .into_iter()
            .filter(|pair| !accumulated_set.contains(pair))
            .collect();
        for pair in dedupe_keep_last(diff) {
            accumulated_set.insert(pair.clone());
            accumulated.push(pair);
        }
    }

    accumulated
}

/// [`regenerate_row_sources_from_readings`] fed from a live backend:
/// fetch `conj_base_seq`'s `kanji_text` / `kana_text` rows, derive the
/// conjugatable readings (kanji then kana, conjugate_p only) and the
/// full reading-text set, then regenerate.
///
/// `conj_base_seq`: the entry whose readings are conjugated — callers
/// pass `seq_via.unwrap_or(seq_from)`.
pub fn regenerate_row_sources<B: KaniBackend + ?Sized>(
    store: &B,
    conj_base_seq: i32,
    props: &[ConjProp],
) -> Result<Vec<(String, String)>, KaniDbError> {
    let kanji = store.kanji_texts_by_seq_any(&[conj_base_seq])?;
    let kana = store.kana_texts_by_seq_any(&[conj_base_seq])?;

    let mut readings: Vec<KaniConjBaseReading> = Vec::new();
    let mut all_reading_texts: HashSet<String> = HashSet::new();
    for row in &kanji {
        all_reading_texts.insert(row.text.to_string());
        if row.conjugate_p {
            readings.push((row.text.to_string(), row.ord, 1));
        }
    }
    for row in &kana {
        all_reading_texts.insert(row.text.to_string());
        if row.conjugate_p {
            readings.push((row.text.to_string(), row.ord, 0));
        }
    }

    Ok(regenerate_row_sources_from_readings(
        &readings,
        &all_reading_texts,
        props,
    ))
}

/// Mirror CL `(remove-duplicates seq :test 'equal)` default: keep the
/// LAST occurrence of each value (the earlier duplicates drop out).
fn dedupe_keep_last(values: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut out: Vec<(String, String)> = Vec::with_capacity(values.len());
    for item in values.into_iter().rev() {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out.reverse();
    out
}
