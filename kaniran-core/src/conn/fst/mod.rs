//! The FST-archive backend: [`KaniFstBackend`] plus its schema and
//! helper submodules. Everything is stored and returned in physical
//! (ctid) row order, matching Postgres result orderings.

pub mod conj;
pub mod index;
pub mod prefix_walk;
pub mod snapshot;
pub mod surface;
#[cfg(test)]
mod tests;

pub use conj::*;
pub use index::*;
pub use prefix_walk::*;
pub use snapshot::*;
pub use surface::*;

use crate::conn::kani_backend::KaniBackend;
use crate::dict::dao::{ConjProp, Conjugation, Entry, KanaText, KanjiText, SimpleText};
use crate::kanji::dao::{Kanji, Meaning, Reading};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

/// Memory-mapped FST snapshot store. Cheap to clone — a `Copy` of
/// `&'static` pointers into the leaked, process-lifetime archive
/// (see [`Self::from_file`]). DAO rows hand out `Cow::Borrowed` views
/// straight into the mmap.
#[derive(Clone, Copy)]
pub struct KaniFstBackend {
    inner: &'static KaniFstInner,
    /// The two surface FSTs (text → rank), reopened over the mmap'd
    /// `fst_bytes` at load.
    kana_fst: &'static fst::Map<&'static [u8]>,
    kanji_fst: &'static fst::Map<&'static [u8]>,
    /// The surface-prefix FST: every distinct surface text of
    /// both tables, real and synthetic, walked by
    /// [`Self::kani_surface_prefix_lens`].
    surface_prefix_fst: &'static fst::Set<&'static [u8]>,
}

struct KaniFstInner {
    mmap: memmap2::Mmap,
}

impl KaniFstBackend {
    /// mmap `path`, check the 16-byte FST header, validate the
    /// rkyv payload once (bytecheck over the whole buffer). Errors are
    /// strings — the caller wraps them.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let load_started = Instant::now();
        let file = std::fs::File::open(path)
            .map_err(|open_error| format!("open {}: {open_error}", path.display()))?;
        // mmap safety contract: the file must not be truncated or
        // rewritten while mapped. Snapshot archives are write-once
        // artifacts of the dumper.
        let mmap = unsafe { memmap2::Mmap::map(&file) }
            .map_err(|map_error| format!("mmap {}: {map_error}", path.display()))?;
        let header_version = kani_fst_header_version(&mmap[..]).ok_or_else(|| {
            format!(
                "{}: not an FST archive (no KANIFST header)",
                path.display()
            )
        })?;
        if header_version != KANI_FST_FORMAT_VERSION {
            return Err(format!(
                "FST format version mismatch: archive v{header_version}, \
                 this build reads v{KANI_FST_FORMAT_VERSION}",
            ));
        }
        {
            let tables = rkyv::access::<ArchivedKaniFstSnapshot, rkyv::rancor::Error>(
                &mmap[KANI_FST_HEADER_LEN..],
            )
            .map_err(|validate_error| format!("validate {}: {validate_error}", path.display()))?;
            let meta_version = tables.meta.format_version.to_native();
            if meta_version != KANI_FST_FORMAT_VERSION {
                return Err(format!(
                    "FST meta version mismatch: archive v{meta_version}, \
                     this build reads v{KANI_FST_FORMAT_VERSION}",
                ));
            }
            eprintln!(
                "kaniran: FST snapshot {} ({} bytes, source {}): validated in {:.1}s \
                 (indexes served from mmap)",
                path.display(),
                mmap.len(),
                tables.meta.source_db_name.as_str(),
                load_started.elapsed().as_secs_f64(),
            );
        }
        // Leak so the mmap lives at a fixed address for the whole
        // process; `tables()` can then yield the `&'static` borrows
        // the `Cow` rows need.
        let inner: &'static KaniFstInner = Box::leak(Box::new(KaniFstInner { mmap }));
        let tables = unsafe {
            rkyv::access_unchecked::<ArchivedKaniFstSnapshot>(
                &inner.mmap[KANI_FST_HEADER_LEN..],
            )
        };
        let kana_fst = fst::Map::new(tables.kana_surface.fst_bytes.as_slice())
            .map_err(|fst_error| format!("{}: kana surface fst: {fst_error}", path.display()))?;
        let kanji_fst = fst::Map::new(tables.kanji_surface.fst_bytes.as_slice())
            .map_err(|fst_error| format!("{}: kanji surface fst: {fst_error}", path.display()))?;
        let surface_prefix_fst = fst::Set::new(tables.surface_prefix_fst_bytes.as_slice())
            .map_err(|fst_error| format!("{}: surface-prefix fst: {fst_error}", path.display()))?;
        Ok(Self {
            inner,
            kana_fst: Box::leak(Box::new(kana_fst)),
            kanji_fst: Box::leak(Box::new(kanji_fst)),
            surface_prefix_fst: Box::leak(Box::new(surface_prefix_fst)),
        })
    }

    /// The archived root. Validated once in [`Self::from_file`];
    /// unchecked access is sound — the mmap is read-only, leaked,
    /// never remapped.
    fn tables(&self) -> &'static ArchivedKaniFstSnapshot {
        let inner: &'static KaniFstInner = self.inner;
        unsafe {
            rkyv::access_unchecked::<ArchivedKaniFstSnapshot>(
                &inner.mmap[KANI_FST_HEADER_LEN..],
            )
        }
    }

    /// The embedded lookup indexes, served straight from the mmap.
    fn idx(&self) -> &'static ArchivedKaniFstIndexes {
        &self.tables().indexes
    }

    /// Read handle over the synthetic `kana_text` surface index.
    fn kana_surface(&self) -> KaniSurfaceView {
        KaniSurfaceView {
            table: &self.tables().kana_surface,
            fst: self.kana_fst,
        }
    }

    /// Read handle over the synthetic `kanji_text` surface index.
    fn kanji_surface(&self) -> KaniSurfaceView {
        KaniSurfaceView {
            table: &self.tables().kanji_surface,
            fst: self.kanji_fst,
        }
    }
}

// --- synthetic surface reconstruction ---

/// One table's synthetic surface index: the archived structures plus
/// the reopened FST.
#[derive(Clone, Copy)]
struct KaniSurfaceView {
    table: &'static ArchivedKaniFstSurfaceTable,
    fst: &'static fst::Map<&'static [u8]>,
}

/// The non-text fields of one reconstructed synthetic row: identity,
/// the packed columns, and the constant metadata baseline unless the
/// deriv carries an override. `ctid` is the row's original physical
/// position — the merge key against real rows.
struct KaniSynRowMeta {
    id: i32,
    seq: i32,
    ord: i32,
    common: Option<i32>,
    common_tags: &'static str,
    conjugate_p: bool,
    nokanji: bool,
    best_paired: Option<&'static str>,
    ctid: u32,
}

impl KaniSurfaceView {
    /// Deriv-ordinal bounds of the synthetic rows whose surface text
    /// is exactly `text`, in ctid order. `None` when no synthetic row
    /// has this text.
    fn run_of_text(&self, text: &str) -> Option<(u32, u32)> {
        let rank = self.fst.get(text.as_bytes())? as u32;
        Some(self.table.run_bounds(rank))
    }

    /// Deriv ordinals of `seq`'s synthetic rows, in ctid order.
    fn by_seq(&self, seq: i32) -> Option<KaniFstOrdinals<'static>> {
        self.table.by_seq.get(seq)
    }

    /// Decoded surface text of deriv `ordinal`.
    fn text_of(&self, ordinal: u32) -> String {
        let deriv = &self.table.derivs[ordinal as usize];
        let packed = KaniFstSurfacePacked(deriv.packed.to_native());
        self.table.texts.text_of_rank(packed.rank())
    }

    /// Everything but the text of deriv `ordinal`.
    fn meta_of(&self, ordinal: u32) -> KaniSynRowMeta {
        let deriv = &self.table.derivs[ordinal as usize];
        let packed = KaniFstSurfacePacked(deriv.packed.to_native());
        let (common, common_tags, nokanji, best_paired) = if packed.has_override() {
            let row = self.table.override_of(ordinal).unwrap_or_else(|| {
                panic!("surface deriv {ordinal} has_override without an override row")
            });
            (
                row.common.as_ref().map(|value| i32::from(*value)),
                row.common_tags.as_str(),
                row.nokanji,
                row.best_paired.as_ref().map(|value| value.as_str()),
            )
        } else {
            (None, "", false, None)
        };
        KaniSynRowMeta {
            id: self.table.synth_id_of(ordinal),
            seq: deriv.seq.to_native(),
            ord: packed.ord(),
            common,
            common_tags,
            conjugate_p: packed.conjugate_p(),
            nokanji,
            best_paired,
            ctid: deriv.ctid.to_native(),
        }
    }
}

/// One reconstructed synthetic row → a [`KanaText`] DAO row
/// (`best_paired` becomes `best_kanji`).
fn syn_kana_text(meta: KaniSynRowMeta, text: Cow<'static, str>) -> KanaText {
    KanaText {
        id: meta.id,
        seq: meta.seq,
        text,
        ord: meta.ord,
        common: meta.common,
        common_tags: Cow::Borrowed(meta.common_tags),
        conjugate_p: meta.conjugate_p,
        nokanji: meta.nokanji,
        best_kanji: meta.best_paired.map(Cow::Borrowed),
        state: SimpleText::default(),
    }
}

/// One reconstructed synthetic row → a [`KanjiText`] DAO row
/// (`best_paired` becomes `best_kana`).
fn syn_kanji_text(meta: KaniSynRowMeta, text: Cow<'static, str>) -> KanjiText {
    KanjiText {
        id: meta.id,
        seq: meta.seq,
        text,
        ord: meta.ord,
        common: meta.common,
        common_tags: Cow::Borrowed(meta.common_tags),
        conjugate_p: meta.conjugate_p,
        nokanji: meta.nokanji,
        best_kana: meta.best_paired.map(Cow::Borrowed),
        state: SimpleText::default(),
    }
}

/// Restore the original physical row order across real and synthetic
/// rows, each tagged with its original ctid (unique per table).
fn merge_by_ctid<Row>(mut tagged: Vec<(u32, Row)>) -> Vec<Row> {
    tagged.sort_unstable_by_key(|(ctid, _)| *ctid);
    tagged.into_iter().map(|(_, row)| row).collect()
}

/// [`merge_by_ctid`] with UNION semantics: duplicate input keys (the
/// `= ANY(…)` methods) may collect the same row twice; a row matches
/// once.
fn merge_unique_by_ctid<Row>(mut tagged: Vec<(u32, Row)>) -> Vec<Row> {
    tagged.sort_unstable_by_key(|(ctid, _)| *ctid);
    tagged.dedup_by_key(|(ctid, _)| *ctid);
    tagged.into_iter().map(|(_, row)| row).collect()
}

/// The synthetic rows of `seq` whose decoded text passes `keep`, as
/// `(deriv ordinal, decoded text)` in ctid order.
fn syn_by_seq_with_texts(
    surface: &KaniSurfaceView,
    seq: i32,
    keep: impl Fn(&str) -> bool,
) -> Vec<(u32, String)> {
    let Some(ordinals) = surface.by_seq(seq) else {
        return Vec::new();
    };
    ordinals
        .iter()
        .map(|ordinal| ordinal as u32)
        .filter_map(|ordinal| {
            let decoded = surface.text_of(ordinal);
            keep(&decoded).then_some((ordinal, decoded))
        })
        .collect()
}

// --- archived-row → DAO conversions (narrowed columns widen here) ---

fn dao_entry(row: &<KaniFstEntryRow as rkyv::Archive>::Archived) -> Entry {
    Entry {
        seq: row.seq.to_native(),
        root_p: row.root_p,
        n_kanji: i32::from(row.n_kanji),
        n_kana: i32::from(row.n_kana),
        primary_nokanji: row.primary_nokanji,
    }
}

fn dao_kanji_text(row: &'static ArchivedKaniFstKanjiTextRow) -> KanjiText {
    KanjiText {
        id: row.id.to_native(),
        seq: row.seq.to_native(),
        text: Cow::Borrowed(row.text.as_str()),
        ord: i32::from(row.ord),
        common: row.common.as_ref().map(|value| i32::from(*value)),
        common_tags: Cow::Borrowed(row.common_tags.as_str()),
        conjugate_p: row.conjugate_p,
        nokanji: row.nokanji,
        best_kana: row.best_kana.as_ref().map(|value| Cow::Borrowed(value.as_str())),
        state: SimpleText::default(),
    }
}

fn dao_kana_text(row: &'static ArchivedKaniFstKanaTextRow) -> KanaText {
    KanaText {
        id: row.id.to_native(),
        seq: row.seq.to_native(),
        text: Cow::Borrowed(row.text.as_str()),
        ord: i32::from(row.ord),
        common: row.common.as_ref().map(|value| i32::from(*value)),
        common_tags: Cow::Borrowed(row.common_tags.as_str()),
        conjugate_p: row.conjugate_p,
        nokanji: row.nokanji,
        best_kanji: row.best_kanji.as_ref().map(|value| Cow::Borrowed(value.as_str())),
        state: SimpleText::default(),
    }
}

/// The archived flat-conj row type (the FST `conjugation` table).
type ArchivedFlatConjRow = <KaniFstFlatConjRow as rkyv::Archive>::Archived;

/// `seq_via` view of a flat row's sentinel field (`0` = SQL NULL).
fn flat_via_seq(row: &ArchivedFlatConjRow) -> Option<i32> {
    let via_seq = row.via_seq.to_native();
    (via_seq != 0).then_some(via_seq)
}

fn dao_conjugation(row: &ArchivedFlatConjRow) -> Conjugation {
    Conjugation {
        id: row.conj_id.to_native(),
        seq: row.seq.to_native(),
        seq_from: row.root_seq.to_native(),
        seq_via: flat_via_seq(row),
    }
}

/// One [`ConjProp`] from a packed prop word. The `conj_prop` serial
/// `id` is not stored; stamped `0`.
fn dao_packed_prop(conj_id: i32, packed: u32) -> ConjProp {
    let (conj_type, pos, neg, fml) = kani_unpack_conj_prop(packed);
    ConjProp {
        id: 0,
        conj_id,
        conj_type,
        pos: pos.to_string(),
        neg,
        fml,
    }
}

fn dao_kanji(row: &<KaniFstKanjiRow as rkyv::Archive>::Archived) -> Kanji {
    Kanji {
        id: row.id.to_native(),
        text: row.text.as_str().to_string(),
        radical_c: i32::from(row.radical_c),
        radical_n: i32::from(row.radical_n),
        grade: row.grade.as_ref().map(|value| i32::from(*value)),
        strokes: i32::from(row.strokes),
        freq: row.freq.as_ref().map(|value| value.to_native()),
        stat_common: row.stat_common.to_native(),
        stat_irregular: row.stat_irregular.to_native(),
    }
}

fn dao_reading(row: &<KaniFstReadingRow as rkyv::Archive>::Archived) -> Reading {
    Reading {
        id: row.id.to_native(),
        kanji_id: row.kanji_id.to_native(),
        reading_type: row.reading_type.as_str().to_string(),
        text: row.text.as_str().to_string(),
        suffixp: row.suffixp,
        prefixp: row.prefixp,
        stat_common: row.stat_common.to_native(),
    }
}

fn dao_meaning(row: &<KaniFstMeaningRow as rkyv::Archive>::Archived) -> Meaning {
    Meaning {
        id: row.id.to_native(),
        kanji_id: row.kanji_id.to_native(),
        text: row.text.as_str().to_string(),
    }
}

// --- ordinal helpers ---

/// Merge per-key ordinal lists into one ascending list; sort + dedup
/// absorbs duplicate input keys (`= ANY` semantics: a row matches
/// once).
fn merged_i32(index: &ArchivedKaniFstKeyedIndex, keys: &[i32]) -> Vec<u32> {
    let mut ordinals: Vec<u32> = Vec::new();
    for &key in keys {
        if let Some(list) = index.get(key) {
            ordinals.extend(list.iter().map(|ordinal| ordinal as u32));
        }
    }
    ordinals.sort_unstable();
    ordinals.dedup();
    ordinals
}

impl KaniBackend for KaniFstBackend {
    // --- entry ---

    fn entry_by_seq(&self, seq: i32) -> Result<Option<Entry>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .entry_by_seq
            .get(seq)
            .map(|ordinal| dao_entry(&tables.entries[ordinal as usize])))
    }

    fn root_seqs(&self, seqs: &[i32]) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut ordinals: Vec<u32> = seqs
            .iter()
            .filter_map(|seq| self.idx().entry_by_seq.get(*seq))
            .collect();
        ordinals.sort_unstable();
        ordinals.dedup();
        Ok(ordinals
            .into_iter()
            .map(|ordinal| &tables.entries[ordinal as usize])
            .filter(|row| row.root_p)
            .map(|row| row.seq.to_native())
            .collect())
    }

    fn candidate_seqs_kana(&self, text: &str) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut seqs_out: Vec<i32> = Vec::new();
        if let Some(list) = indexes.kana_text_by_text.get(text, |row_ordinal| tables.kana_texts[row_ordinal].text.as_str()) {
            for ordinal in list.iter() {
                let row = &tables.kana_texts[ordinal];
                if row.ord != 0 {
                    continue;
                }
                let seq = row.seq.to_native();
                let Some(entry_ordinal) = indexes.entry_by_seq.get(seq) else {
                    continue;
                };
                if !tables.entries[entry_ordinal as usize].root_p {
                    continue;
                }
                // `k.text IS NULL` through the LEFT JOIN = the entry
                // has no kanji_text rows at all.
                if indexes.kanji_text_by_seq.contains_key(seq) {
                    continue;
                }
                seqs_out.push(seq);
            }
        }
        seqs_out.sort_unstable();
        Ok(seqs_out)
    }

    fn candidate_seqs_kanji(
        &self,
        text: &str,
        reading: Option<&str>,
    ) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        // `r.text = NULL` is never true in SQL, so a missing reading
        // matches nothing.
        let Some(reading) = reading else {
            return Ok(Vec::new());
        };
        let tables = self.tables();
        let indexes = self.idx();
        let mut seqs_out: Vec<i32> = Vec::new();
        if let Some(list) = indexes.kanji_text_by_text.get(text, |row_ordinal| tables.kanji_texts[row_ordinal].text.as_str()) {
            for ordinal in list.iter() {
                let row = &tables.kanji_texts[ordinal];
                if row.ord != 0 {
                    continue;
                }
                let seq = row.seq.to_native();
                let has_reading = indexes
                    .kana_text_by_seq
                    .get(seq)
                    .is_some_and(|kana_list| {
                        kana_list.iter().any(|kana_ordinal| {
                            let kana_row = &tables.kana_texts[kana_ordinal];
                            kana_row.ord == 0 && kana_row.text.as_str() == reading
                        })
                    });
                if has_reading {
                    seqs_out.push(seq);
                }
            }
        }
        seqs_out.sort_unstable();
        Ok(seqs_out)
    }

    fn kanji_words_containing_char(
        &self,
        char: &str,
    ) -> Result<Vec<(i32, Cow<'static, str>, Cow<'static, str>, i32)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut out: Vec<(i32, Cow<'static, str>, Cow<'static, str>, i32)> = Vec::new();
        for row in tables.kanji_texts.iter() {
            let Some(common) = row.common.as_ref() else {
                continue;
            };
            if !row.text.as_str().contains(char) {
                continue;
            }
            let Some(best_kana) = row.best_kana.as_ref() else {
                continue;
            };
            let seq = row.seq.to_native();
            let Some(entry_ordinal) = indexes.entry_by_seq.get(seq) else {
                continue;
            };
            if !tables.entries[entry_ordinal as usize].root_p {
                continue;
            }
            if let Some(kana_list) = indexes.kana_text_by_seq.get(seq) {
                for kana_ordinal in kana_list.iter() {
                    let kana_row = &tables.kana_texts[kana_ordinal];
                    if kana_row.text.as_str() == best_kana.as_str() {
                        out.push((
                            seq,
                            Cow::Borrowed(row.text.as_str()),
                            Cow::Borrowed(kana_row.text.as_str()),
                            i32::from(*common),
                        ));
                    }
                }
            }
        }
        Ok(out)
    }

    // --- kanji_text / kana_text ---

    // A seq's surface rows are either all real (its entry has senses)
    // or all synthetic; the headword comes from whichever side knows
    // the seq.
    fn headword_kanji_text(&self, seq: i32) -> Result<Option<Cow<'static, str>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kanji_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kanji_texts[ordinal])
                .find(|row| row.ord == 0)
                .map(|row| Cow::Borrowed(row.text.as_str())));
        }
        let surface = self.kanji_surface();
        Ok(surface.by_seq(seq).and_then(|ordinals| {
            ordinals
                .iter()
                .map(|ordinal| ordinal as u32)
                .find(|&ordinal| surface.meta_of(ordinal).ord == 0)
                .map(|ordinal| Cow::Owned(surface.text_of(ordinal)))
        }))
    }

    fn headword_kana_text(&self, seq: i32) -> Result<Option<Cow<'static, str>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kana_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kana_texts[ordinal])
                .find(|row| row.ord == 0)
                .map(|row| Cow::Borrowed(row.text.as_str())));
        }
        let surface = self.kana_surface();
        Ok(surface.by_seq(seq).and_then(|ordinals| {
            ordinals
                .iter()
                .map(|ordinal| ordinal as u32)
                .find(|&ordinal| surface.meta_of(ordinal).ord == 0)
                .map(|ordinal| Cow::Owned(surface.text_of(ordinal)))
        }))
    }

    // by seq + text: a seq's rows come from one side only — no
    // cross-side merge needed.
    fn kanji_texts_by_seq_and_text(
        &self,
        seq: i32,
        text: &str,
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kanji_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kanji_texts[ordinal])
                .filter(|row| row.text.as_str() == text)
                .map(dao_kanji_text)
                .collect());
        }
        let surface = self.kanji_surface();
        Ok(syn_by_seq_with_texts(&surface, seq, |candidate| candidate == text)
            .into_iter()
            .map(|(ordinal, decoded)| syn_kanji_text(surface.meta_of(ordinal), Cow::Owned(decoded)))
            .collect())
    }

    fn kana_texts_by_seq_and_text(
        &self,
        seq: i32,
        text: &str,
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kana_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kana_texts[ordinal])
                .filter(|row| row.text.as_str() == text)
                .map(dao_kana_text)
                .collect());
        }
        let surface = self.kana_surface();
        Ok(syn_by_seq_with_texts(&surface, seq, |candidate| candidate == text)
            .into_iter()
            .map(|(ordinal, decoded)| syn_kana_text(surface.meta_of(ordinal), Cow::Owned(decoded)))
            .collect())
    }

    fn kana_texts_by_seq_and_text_any(
        &self,
        seq: i32,
        texts: &[String],
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kana_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kana_texts[ordinal])
                .filter(|row| texts.iter().any(|text| text == row.text.as_str()))
                .map(dao_kana_text)
                .collect());
        }
        let surface = self.kana_surface();
        Ok(
            syn_by_seq_with_texts(&surface, seq, |candidate| {
                texts.iter().any(|text| text == candidate)
            })
            .into_iter()
            .map(|(ordinal, decoded)| syn_kana_text(surface.meta_of(ordinal), Cow::Owned(decoded)))
            .collect(),
        )
    }

    fn kanji_texts_by_seq_and_text_any(
        &self,
        seq: i32,
        texts: &[String],
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kanji_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kanji_texts[ordinal])
                .filter(|row| texts.iter().any(|text| text == row.text.as_str()))
                .map(dao_kanji_text)
                .collect());
        }
        let surface = self.kanji_surface();
        Ok(
            syn_by_seq_with_texts(&surface, seq, |candidate| {
                texts.iter().any(|text| text == candidate)
            })
            .into_iter()
            .map(|(ordinal, decoded)| syn_kanji_text(surface.meta_of(ordinal), Cow::Owned(decoded)))
            .collect(),
        )
    }

    fn kana_texts_by_seq_ordered(&self, seq: i32) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        // Explicit ORDER BY ord: a stable sort over the physical-order
        // base keeps equal-ord rows in physical order.
        let mut rows: Vec<KanaText> = match self.idx().kana_text_by_seq.get(seq) {
            Some(list) => list
                .iter()
                .map(|ordinal| dao_kana_text(&tables.kana_texts[ordinal]))
                .collect(),
            None => {
                let surface = self.kana_surface();
                syn_by_seq_with_texts(&surface, seq, |_| true)
                    .into_iter()
                    .map(|(ordinal, decoded)| {
                        syn_kana_text(surface.meta_of(ordinal), Cow::Owned(decoded))
                    })
                    .collect()
            }
        };
        rows.sort_by_key(|row| row.ord);
        Ok(rows)
    }

    fn kanji_text_by_id(&self, id: i32) -> Result<KanjiText, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(ordinal) = self.idx().kanji_text_by_id.get(id) {
            return Ok(dao_kanji_text(&tables.kanji_texts[ordinal as usize]));
        }
        let surface = self.kanji_surface();
        surface
            .table
            .ordinal_of_id(id)
            .map(|ordinal| syn_kanji_text(surface.meta_of(ordinal), Cow::Owned(surface.text_of(ordinal))))
            .ok_or(crate::conn::KaniDbError::RowNotFound)
    }

    fn kani_kanji_form_furigana(
        &self,
        kanji_text_id: i32,
    ) -> Result<Option<Cow<'static, str>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .kanji_text_by_id
            .get(kanji_text_id)
            .map(|ordinal| tables.kanji_texts[ordinal as usize].kani_furigana.as_str())
            .filter(|stored| !stored.is_empty())
            .map(Cow::Borrowed))
    }

    fn kana_text_by_id(&self, id: i32) -> Result<KanaText, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(ordinal) = self.idx().kana_text_by_id.get(id) {
            return Ok(dao_kana_text(&tables.kana_texts[ordinal as usize]));
        }
        let surface = self.kana_surface();
        surface
            .table
            .ordinal_of_id(id)
            .map(|ordinal| syn_kana_text(surface.meta_of(ordinal), Cow::Owned(surface.text_of(ordinal))))
            .ok_or(crate::conn::KaniDbError::RowNotFound)
    }

    fn kana_texts_by_text(&self, text: &str) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        Ok(merge_by_ctid(self.kana_rows_for_texts(&[text], &|_| true)))
    }

    fn kanji_texts_by_text(&self, text: &str) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        Ok(merge_by_ctid(self.kanji_rows_for_texts(&[text], &|_| true)))
    }

    fn kana_texts_root_by_text(&self, text: &str) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        Ok(indexes
            .kana_text_by_text
            .get(text, |row_ordinal| tables.kana_texts[row_ordinal].text.as_str())
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.kana_texts[ordinal])
                    .filter(|row| {
                        indexes
                            .entry_by_seq
                            .get(row.seq.to_native())
                            .is_some_and(|entry_ordinal| {
                                tables.entries[entry_ordinal as usize].root_p
                            })
                    })
                    .map(dao_kana_text)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn kanji_texts_root_by_text(&self, text: &str) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        Ok(indexes
            .kanji_text_by_text
            .get(text, |row_ordinal| tables.kanji_texts[row_ordinal].text.as_str())
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.kanji_texts[ordinal])
                    .filter(|row| {
                        indexes
                            .entry_by_seq
                            .get(row.seq.to_native())
                            .is_some_and(|entry_ordinal| {
                                tables.entries[entry_ordinal as usize].root_p
                            })
                    })
                    .map(dao_kanji_text)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn kana_texts_by_text_any(
        &self,
        texts: &[String],
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        Ok(merge_unique_by_ctid(self.kana_rows_for_texts(texts, &|_| true)))
    }

    fn kanji_texts_by_text_any(
        &self,
        texts: &[String],
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        Ok(merge_unique_by_ctid(self.kanji_rows_for_texts(texts, &|_| true)))
    }

    fn kani_surface_prefix_lens(&self, suffix: &str, out: &mut Vec<u32>) -> bool {
        kani_fst_prefix_lens(self.surface_prefix_fst, suffix, out);
        true
    }

    fn kanji_texts_by_text_any_and_seq_any(
        &self,
        texts: &[&str],
        seqs: &[i32],
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let seq_set: HashSet<i32> = seqs.iter().copied().collect();
        Ok(merge_unique_by_ctid(
            self.kanji_rows_for_texts(texts, &|seq| seq_set.contains(&seq)),
        ))
    }

    fn kana_texts_by_text_any_and_seq_any(
        &self,
        texts: &[&str],
        seqs: &[i32],
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let seq_set: HashSet<i32> = seqs.iter().copied().collect();
        Ok(merge_unique_by_ctid(
            self.kana_rows_for_texts(texts, &|seq| seq_set.contains(&seq)),
        ))
    }

    fn kana_texts_by_text_and_seq_any(
        &self,
        text: &str,
        seqs: &[i32],
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let seq_set: HashSet<i32> = seqs.iter().copied().collect();
        Ok(merge_by_ctid(
            self.kana_rows_for_texts(&[text], &|seq| seq_set.contains(&seq)),
        ))
    }

    fn kanji_texts_by_text_and_seq_any(
        &self,
        text: &str,
        seqs: &[i32],
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let seq_set: HashSet<i32> = seqs.iter().copied().collect();
        Ok(merge_by_ctid(
            self.kanji_rows_for_texts(&[text], &|seq| seq_set.contains(&seq)),
        ))
    }

    fn kana_texts_conj_of(
        &self,
        seqs: &[i32],
        text: &str,
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let from_set: HashSet<i32> = seqs.iter().copied().collect();
        let mut out: Vec<KanaText> = Vec::new();
        for row in self.kana_texts_by_text(text)? {
            if let Some(conj_list) = indexes.conj_by_seq.get(row.seq) {
                for conj_ordinal in conj_list.iter() {
                    let conj = &tables.flat_conjugations[conj_ordinal];
                    if from_set.contains(&conj.root_seq.to_native()) {
                        // join multiplicity: one output row per
                        // matching conjugation row
                        out.push(row.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    fn kanji_texts_conj_of(
        &self,
        seqs: &[i32],
        text: &str,
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let from_set: HashSet<i32> = seqs.iter().copied().collect();
        let mut out: Vec<KanjiText> = Vec::new();
        for row in self.kanji_texts_by_text(text)? {
            if let Some(conj_list) = indexes.conj_by_seq.get(row.seq) {
                for conj_ordinal in conj_list.iter() {
                    let conj = &tables.flat_conjugations[conj_ordinal];
                    if from_set.contains(&conj.root_seq.to_native()) {
                        out.push(row.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    fn kana_texts_with_pos(
        &self,
        text: &str,
        posi: &[String],
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        Ok(indexes
            .kana_text_by_text
            .get(text, |row_ordinal| tables.kana_texts[row_ordinal].text.as_str())
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.kana_texts[ordinal])
                    .filter(|row| {
                        // DISTINCT collapses the join multiplicity:
                        // one output row if ANY matching pos prop.
                        indexes
                            .sense_prop_by_seq
                            .get(row.seq.to_native())
                            .is_some_and(|props| {
                                props.iter().any(|prop_ordinal| {
                                    let prop = &tables.sense_props[prop_ordinal];
                                    prop.tag.as_str() == "pos"
                                        && posi.iter().any(|pos| pos == prop.text.as_str())
                                })
                            })
                    })
                    .map(dao_kana_text)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn kanji_texts_with_pos(
        &self,
        text: &str,
        posi: &[String],
    ) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        Ok(indexes
            .kanji_text_by_text
            .get(text, |row_ordinal| tables.kanji_texts[row_ordinal].text.as_str())
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.kanji_texts[ordinal])
                    .filter(|row| {
                        indexes
                            .sense_prop_by_seq
                            .get(row.seq.to_native())
                            .is_some_and(|props| {
                                props.iter().any(|prop_ordinal| {
                                    let prop = &tables.sense_props[prop_ordinal];
                                    prop.tag.as_str() == "pos"
                                        && posi.iter().any(|pos| pos == prop.text.as_str())
                                })
                            })
                    })
                    .map(dao_kanji_text)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn kana_forms_rows(&self, seq: i32) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        // Direct rows of seq UNION rows of every seq derived from it;
        // dedup, emit in physical order.
        let mut seqs: Vec<i32> = vec![seq];
        if let Some(conj_list) = indexes.conj_by_from.get(seq) {
            for conj_ordinal in conj_list.iter() {
                seqs.push(tables.flat_conjugations[conj_ordinal].seq.to_native());
            }
        }
        Ok(merge_unique_by_ctid(self.kana_rows_for_seqs(&seqs)))
    }

    fn kana_texts_by_text_and_seq(
        &self,
        text: &str,
        seq: i32,
    ) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        Ok(merge_by_ctid(
            self.kana_rows_for_texts(&[text], &|row_seq| row_seq == seq),
        ))
    }

    fn kana_seqs_by_text(&self, text: &str) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut tagged: Vec<(u32, i32)> = Vec::new();
        if let Some(list) = self
            .idx()
            .kana_text_by_text
            .get(text, |row_ordinal| tables.kana_texts[row_ordinal].text.as_str())
        {
            for ordinal in list.iter() {
                let row = &tables.kana_texts[ordinal];
                tagged.push((row.ctid.to_native(), row.seq.to_native()));
            }
        }
        let surface = self.kana_surface();
        if let Some((start, end)) = surface.run_of_text(text) {
            for ordinal in start..end {
                let deriv = &surface.table.derivs[ordinal as usize];
                tagged.push((deriv.ctid.to_native(), deriv.seq.to_native()));
            }
        }
        Ok(merge_by_ctid(tagged))
    }

    fn kanji_seqs_by_text(&self, text: &str) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut tagged: Vec<(u32, i32)> = Vec::new();
        if let Some(list) = self
            .idx()
            .kanji_text_by_text
            .get(text, |row_ordinal| tables.kanji_texts[row_ordinal].text.as_str())
        {
            for ordinal in list.iter() {
                let row = &tables.kanji_texts[ordinal];
                tagged.push((row.ctid.to_native(), row.seq.to_native()));
            }
        }
        let surface = self.kanji_surface();
        if let Some((start, end)) = surface.run_of_text(text) {
            for ordinal in start..end {
                let deriv = &surface.table.derivs[ordinal as usize];
                tagged.push((deriv.ctid.to_native(), deriv.seq.to_native()));
            }
        }
        Ok(merge_by_ctid(tagged))
    }

    fn kana_reading_texts_by_seq_any(
        &self,
        seqs: &[i32],
    ) -> Result<Vec<Cow<'static, str>>, crate::conn::KaniDbError> {
        // ORDER BY id. Synthetic ids are renumbered above the real
        // max, so mixed seq lists sort synthetic rows last (originally
        // interleaved); accepted — the only consumer is test-only.
        let mut rows: Vec<(i32, Cow<'static, str>)> = self
            .kana_rows_for_seqs(seqs)
            .into_iter()
            .map(|(_, row)| (row.id, row.text))
            .collect();
        rows.sort_by_key(|(id, _)| *id);
        rows.dedup_by_key(|(id, _)| *id);
        Ok(rows.into_iter().map(|(_, text)| text).collect())
    }

    fn kana_seqs_by_seq_and_text(
        &self,
        seq: i32,
        text: &str,
    ) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(list) = self.idx().kana_text_by_seq.get(seq) {
            return Ok(list
                .iter()
                .map(|ordinal| &tables.kana_texts[ordinal])
                .filter(|row| row.text.as_str() == text)
                .map(|row| row.seq.to_native())
                .collect());
        }
        let surface = self.kana_surface();
        Ok(syn_by_seq_with_texts(&surface, seq, |candidate| candidate == text)
            .into_iter()
            .map(|(ordinal, _)| surface.table.derivs[ordinal as usize].seq.to_native())
            .collect())
    }

    fn kana_texts_by_regex(&self, pattern: &str) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let matcher = fancy_regex::Regex::new(pattern).map_err(|regex_error| {
            crate::conn::KaniDbError::Protocol(format!("kana_texts_by_regex pattern: {regex_error}"))
        })?;
        let mut tagged: Vec<(u32, KanaText)> = Vec::new();
        for row in tables.kana_texts.iter() {
            let is_match = matcher.is_match(row.text.as_str()).map_err(|regex_error| {
                crate::conn::KaniDbError::Protocol(format!("kana_texts_by_regex match: {regex_error}"))
            })?;
            if is_match {
                tagged.push((row.ctid.to_native(), dao_kana_text(row)));
            }
        }
        // Synthetic rows: decode each distinct text once (sequential
        // front-coded walk), expand matching ranks to their deriv runs.
        let surface = self.kana_surface();
        let mut matched: Vec<(u32, String)> = Vec::new();
        let mut first_regex_error: Option<fancy_regex::Error> = None;
        surface.table.texts.for_each(|rank, text| {
            if first_regex_error.is_some() {
                return;
            }
            match matcher.is_match(text) {
                Ok(true) => matched.push((rank, text.to_owned())),
                Ok(false) => {}
                Err(regex_error) => first_regex_error = Some(regex_error),
            }
        });
        if let Some(regex_error) = first_regex_error {
            return Err(crate::conn::KaniDbError::Protocol(format!(
                "kana_texts_by_regex match: {regex_error}"
            )));
        }
        for (rank, text) in matched {
            let (start, end) = surface.table.run_bounds(rank);
            for ordinal in start..end {
                let meta = surface.meta_of(ordinal);
                tagged.push((meta.ctid, syn_kana_text(meta, Cow::Owned(text.clone()))));
            }
        }
        Ok(merge_by_ctid(tagged))
    }

    fn kana_texts_by_seq_any(&self, seqs: &[i32]) -> Result<Vec<KanaText>, crate::conn::KaniDbError> {
        Ok(merge_unique_by_ctid(self.kana_rows_for_seqs(seqs)))
    }

    fn kanji_texts_by_seq_any(&self, seqs: &[i32]) -> Result<Vec<KanjiText>, crate::conn::KaniDbError> {
        Ok(merge_unique_by_ctid(self.kanji_rows_for_seqs(seqs)))
    }

    // --- conjugation (flat table) ---

    fn conjs_by_seq(&self, seq: i32) -> Result<Vec<Conjugation>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .conj_by_seq
            .get(seq)
            .map(|list| {
                list.iter()
                    .map(|ordinal| dao_conjugation(&tables.flat_conjugations[ordinal]))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn conjs_by_seq_and_ids(
        &self,
        seq: i32,
        ids: &[i32],
    ) -> Result<Vec<Conjugation>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .conj_by_seq
            .get(seq)
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.flat_conjugations[ordinal])
                    .filter(|row| ids.contains(&row.conj_id.to_native()))
                    .map(dao_conjugation)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn conjs_by_seq_and_from(
        &self,
        seq: i32,
        from: i32,
    ) -> Result<Vec<Conjugation>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .conj_by_seq
            .get(seq)
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.flat_conjugations[ordinal])
                    .filter(|row| row.root_seq.to_native() == from)
                    .map(dao_conjugation)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn conjs_by_seq_via_null(&self, seq: i32) -> Result<Vec<Conjugation>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .conj_by_seq
            .get(seq)
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.flat_conjugations[ordinal])
                    .filter(|row| flat_via_seq(row).is_none())
                    .map(dao_conjugation)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn conj_by_id(&self, id: i32) -> Result<Conjugation, crate::conn::KaniDbError> {
        let tables = self.tables();
        self.idx()
            .conj_by_id
            .get(id)
            .map(|ordinal| dao_conjugation(&tables.flat_conjugations[ordinal as usize]))
            .ok_or(crate::conn::KaniDbError::RowNotFound)
    }

    fn conj_seqs_of_desu(&self, seqs: &[i32]) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let seq_set: HashSet<i32> = seqs.iter().copied().collect();
        Ok(self
            .idx()
            .conj_by_from
            .get(2755350)
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.flat_conjugations[ordinal])
                    .filter(|row| seq_set.contains(&row.seq.to_native()))
                    .map(|row| row.seq.to_native())
                    .collect()
            })
            .unwrap_or_default())
    }

    fn conj_seqs_from_any(&self, seqs: &[i32]) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut seen: HashSet<i32> = HashSet::new();
        let mut out: Vec<i32> = Vec::new();
        for ordinal in merged_i32(&self.idx().conj_by_from, seqs) {
            let seq = tables.flat_conjugations[ordinal as usize].seq.to_native();
            if seen.insert(seq) {
                out.push(seq);
            }
        }
        Ok(out)
    }

    fn no_conj_seqs(&self) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        Ok(tables
            .entries
            .iter()
            .map(|row| row.seq.to_native())
            .filter(|seq| !indexes.conj_by_seq.contains_key(*seq))
            .collect())
    }

    // --- conj_prop / conj_source_reading (served from flat rows) ---

    fn conj_props_by_conj_id(&self, conj_id: i32) -> Result<Vec<ConjProp>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .conj_by_id
            .get(conj_id)
            .map(|ordinal| self.flat_conj_props(&tables.flat_conjugations[ordinal as usize]))
            .unwrap_or_default())
    }

    fn conj_source_readings_by_conj_id(
        &self,
        conj_id: i32,
    ) -> Result<Vec<(Cow<'static, str>, Cow<'static, str>)>, crate::conn::KaniDbError> {
        self.regen_csr(conj_id)
    }

    fn conj_source_readings_by_conj_id_and_texts(
        &self,
        conj_id: i32,
        texts: &[String],
    ) -> Result<Vec<(Cow<'static, str>, Cow<'static, str>)>, crate::conn::KaniDbError> {
        Ok(self
            .regen_csr(conj_id)?
            .into_iter()
            .filter(|(text, _)| texts.iter().any(|wanted| wanted == text.as_ref()))
            .collect())
    }

    fn conj_source_reading_texts(
        &self,
        conj_id: i32,
        source_text: &str,
    ) -> Result<Vec<Cow<'static, str>>, crate::conn::KaniDbError> {
        Ok(self
            .regen_csr(conj_id)?
            .into_iter()
            .filter(|(_, source)| source.as_ref() == source_text)
            .map(|(text, _)| text)
            .collect())
    }

    // `query-parents-*`: a via-chain parent entry is itself synthetic,
    // so the lookup checks both sides (per seq only one answers).
    // Synthetic parents hand back their renumbered ids.
    fn parents_kanji(
        &self,
        seq: i32,
        text: &str,
    ) -> Result<Vec<(i32, i32)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut out: Vec<(i32, i32)> = Vec::new();
        if let Some(conj_list) = indexes.conj_by_seq.get(seq) {
            for conj_ordinal in conj_list.iter() {
                let conj = &tables.flat_conjugations[conj_ordinal];
                let conj_id = conj.conj_id.to_native();
                let parent_seq = flat_via_seq(conj).unwrap_or_else(|| conj.root_seq.to_native());
                for (csr_text, csr_source) in self.regen_csr(conj_id)? {
                    if csr_text.as_ref() != text {
                        continue;
                    }
                    if let Some(parent_rows) = indexes.kanji_text_by_seq.get(parent_seq) {
                        for parent_ordinal in parent_rows.iter() {
                            let parent = &tables.kanji_texts[parent_ordinal];
                            if parent.text.as_str() == csr_source.as_ref() {
                                out.push((parent.id.to_native(), conj_id));
                            }
                        }
                    } else {
                        let surface = self.kanji_surface();
                        for (ordinal, _) in syn_by_seq_with_texts(&surface, parent_seq, |candidate| {
                            candidate == csr_source.as_ref()
                        }) {
                            out.push((surface.table.synth_id_of(ordinal), conj_id));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    fn parents_kana(
        &self,
        seq: i32,
        text: &str,
    ) -> Result<Vec<(i32, i32)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut out: Vec<(i32, i32)> = Vec::new();
        if let Some(conj_list) = indexes.conj_by_seq.get(seq) {
            for conj_ordinal in conj_list.iter() {
                let conj = &tables.flat_conjugations[conj_ordinal];
                let conj_id = conj.conj_id.to_native();
                let parent_seq = flat_via_seq(conj).unwrap_or_else(|| conj.root_seq.to_native());
                for (csr_text, csr_source) in self.regen_csr(conj_id)? {
                    if csr_text.as_ref() != text {
                        continue;
                    }
                    if let Some(parent_rows) = indexes.kana_text_by_seq.get(parent_seq) {
                        for parent_ordinal in parent_rows.iter() {
                            let parent = &tables.kana_texts[parent_ordinal];
                            if parent.text.as_str() == csr_source.as_ref() {
                                out.push((parent.id.to_native(), conj_id));
                            }
                        }
                    } else {
                        let surface = self.kana_surface();
                        for (ordinal, _) in syn_by_seq_with_texts(&surface, parent_seq, |candidate| {
                            candidate == csr_source.as_ref()
                        }) {
                            out.push((surface.table.synth_id_of(ordinal), conj_id));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    // --- sense / gloss / sense_prop / restricted_readings ---

    fn sense_gloss_rows(
        &self,
        seq: i32,
    ) -> Result<Vec<(i32, Option<String>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut senses: Vec<(i32, i32)> = indexes
            .sense_by_seq
            .get(seq)
            .map(|list| {
                list.iter()
                    .map(|ordinal| {
                        let row = &tables.senses[ordinal];
                        (i32::from(row.ord), row.id.to_native())
                    })
                    .collect()
            })
            .unwrap_or_default();
        senses.sort_by_key(|(sense_ord, _)| *sense_ord);
        Ok(senses
            .into_iter()
            .map(|(sense_ord, sense_id)| (sense_ord, self.joined_gloss(sense_id)))
            .collect())
    }

    fn sense_prop_rows_tagged(
        &self,
        seq: i32,
        tags: &[&str],
    ) -> Result<Vec<(i32, Cow<'static, str>, Cow<'static, str>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut rows: Vec<(i32, Cow<'static, str>, Cow<'static, str>, i32)> = Vec::new();
        if let Some(sense_list) = indexes.sense_by_seq.get(seq) {
            for sense_ordinal in sense_list.iter() {
                let sense = &tables.senses[sense_ordinal];
                let sense_ord = i32::from(sense.ord);
                if let Some(prop_list) = indexes.sense_prop_by_sense_id.get(sense.id.to_native())
                {
                    for prop_ordinal in prop_list.iter() {
                        let prop = &tables.sense_props[prop_ordinal];
                        if tags.contains(&prop.tag.as_str()) {
                            rows.push((
                                sense_ord,
                                Cow::Borrowed(prop.tag.as_str()),
                                Cow::Borrowed(prop.text.as_str()),
                                i32::from(prop.ord),
                            ));
                        }
                    }
                }
            }
        }
        rows.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.3.cmp(&right.3))
        });
        Ok(rows
            .into_iter()
            .map(|(sense_ord, tag, text, _)| (sense_ord, tag, text))
            .collect())
    }

    fn first_sense_gloss(&self, seq: i32) -> Result<Option<Option<String>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let first_sense = self.idx().sense_by_seq.get(seq).and_then(|list| {
            list.iter()
                .map(|ordinal| &tables.senses[ordinal])
                .min_by_key(|row| row.ord)
        });
        Ok(first_sense.map(|sense| self.joined_gloss(sense.id.to_native())))
    }

    fn first_sense_gloss_with_pos(
        &self,
        seq: i32,
        pos: &str,
    ) -> Result<Option<Option<String>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let first_sense = indexes.sense_by_seq.get(seq).and_then(|list| {
            list.iter()
                .map(|ordinal| &tables.senses[ordinal])
                .filter(|sense| {
                    indexes
                        .sense_prop_by_sense_id
                        .get(sense.id.to_native())
                        .is_some_and(|props| {
                            props.iter().any(|prop_ordinal| {
                                let prop = &tables.sense_props[prop_ordinal];
                                prop.tag.as_str() == "pos" && prop.text.as_str() == pos
                            })
                        })
                })
                .min_by_key(|row| row.ord)
        });
        Ok(first_sense.map(|sense| self.joined_gloss(sense.id.to_native())))
    }

    fn glosses_by_seq_any(
        &self,
        seqs: &[i32],
    ) -> Result<Vec<(i32, Cow<'static, str>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut unique_seqs: Vec<i32> = seqs.to_vec();
        unique_seqs.sort_unstable();
        unique_seqs.dedup();
        let mut out: Vec<(i32, Cow<'static, str>)> = Vec::new();
        for seq in unique_seqs {
            if let Some(sense_list) = indexes.sense_by_seq.get(seq) {
                for sense_ordinal in sense_list.iter() {
                    let sense_id = tables.senses[sense_ordinal].id.to_native();
                    if let Some(gloss_list) = indexes.gloss_by_sense_id.get(sense_id) {
                        for gloss_ordinal in gloss_list.iter() {
                            let gloss = &tables.glosses[gloss_ordinal];
                            out.push((seq, Cow::Borrowed(gloss.text.as_str())));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    fn uk_sense_ids(&self, seqs: &[i32]) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(merged_i32(&self.idx().sense_prop_by_seq, seqs)
            .into_iter()
            .map(|ordinal| &tables.sense_props[ordinal as usize])
            .filter(|prop| prop.tag.as_str() == "misc" && prop.text.as_str() == "uk")
            .map(|prop| prop.sense_id.to_native())
            .collect())
    }

    fn sense_id_ord0(&self, ids: &[i32]) -> Result<Option<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut ordinals: Vec<u32> = ids
            .iter()
            .filter_map(|id| self.idx().sense_by_id.get(*id))
            .collect();
        ordinals.sort_unstable();
        ordinals.dedup();
        Ok(ordinals
            .into_iter()
            .map(|ordinal| &tables.senses[ordinal as usize])
            .find(|row| row.ord == 0)
            .map(|row| row.id.to_native()))
    }

    fn non_arch_posi(&self, seqs: &[i32]) -> Result<Vec<Cow<'static, str>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut seen: HashSet<&'static str> = HashSet::new();
        let mut out: Vec<Cow<'static, str>> = Vec::new();
        for ordinal in merged_i32(&indexes.sense_prop_by_seq, seqs) {
            let prop = &tables.sense_props[ordinal as usize];
            if prop.tag.as_str() != "pos" {
                continue;
            }
            let sense_is_arch = indexes
                .sense_prop_by_sense_id
                .get(prop.sense_id.to_native())
                .is_some_and(|props| {
                    props.iter().any(|other_ordinal| {
                        let other = &tables.sense_props[other_ordinal];
                        other.tag.as_str() == "misc"
                            && matches!(other.text.as_str(), "arch" | "obsc" | "rare")
                    })
                });
            if sense_is_arch {
                continue;
            }
            let text = prop.text.as_str();
            if seen.insert(text) {
                out.push(Cow::Borrowed(text));
            }
        }
        Ok(out)
    }

    fn arch_only_seqs(&self) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut first_seen: Vec<i32> = Vec::new();
        let mut every_sense_arch: HashMap<i32, bool> = HashMap::new();
        for sense in tables.senses.iter() {
            let seq = sense.seq.to_native();
            let sense_has_arch = indexes
                .sense_prop_by_sense_id
                .get(sense.id.to_native())
                .is_some_and(|props| {
                    props.iter().any(|prop_ordinal| {
                        let prop = &tables.sense_props[prop_ordinal];
                        prop.tag.as_str() == "misc"
                            && matches!(prop.text.as_str(), "arch" | "obsc" | "rare")
                    })
                });
            match every_sense_arch.entry(seq) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(sense_has_arch);
                    first_seen.push(seq);
                }
                std::collections::hash_map::Entry::Occupied(mut slot) => {
                    *slot.get_mut() = *slot.get() && sense_has_arch;
                }
            }
        }
        Ok(first_seen
            .into_iter()
            .filter(|seq| every_sense_arch[seq])
            .collect())
    }

    fn counter_seqs(&self) -> Result<Vec<i32>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut seen: HashSet<i32> = HashSet::new();
        let mut out: Vec<i32> = Vec::new();
        for prop in tables.sense_props.iter() {
            if prop.tag.as_str() == "pos" && prop.text.as_str() == "ctr" {
                let seq = prop.seq.to_native();
                if seen.insert(seq) {
                    out.push(seq);
                }
            }
        }
        Ok(out)
    }

    fn counter_stag_rows(
        &self,
        tag: &str,
        seqs: &[i32],
    ) -> Result<Vec<(i32, Cow<'static, str>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut out: Vec<(i32, Cow<'static, str>)> = Vec::new();
        for ordinal in merged_i32(&indexes.sense_prop_by_seq, seqs) {
            let prop = &tables.sense_props[ordinal as usize];
            if prop.tag.as_str() != tag {
                continue;
            }
            // self-join multiplicity: one output row per pos=ctr prop
            // sharing the sense.
            let ctr_matches = indexes
                .sense_prop_by_sense_id
                .get(prop.sense_id.to_native())
                .map(|props| {
                    props
                        .iter()
                        .filter(|&other_ordinal| {
                            let other = &tables.sense_props[other_ordinal];
                            other.tag.as_str() == "pos" && other.text.as_str() == "ctr"
                        })
                        .count()
                })
                .unwrap_or(0);
            for _ in 0..ctr_matches {
                out.push((prop.seq.to_native(), Cow::Borrowed(prop.text.as_str())));
            }
        }
        Ok(out)
    }

    fn restricted_readings_by_seq(
        &self,
        seq: i32,
    ) -> Result<Vec<(Cow<'static, str>, Cow<'static, str>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .restricted_by_seq
            .get(seq)
            .map(|list| {
                list.iter()
                    .map(|ordinal| {
                        let row = &tables.restricted_readings[ordinal];
                        (
                            Cow::Borrowed(row.reading.as_str()),
                            Cow::Borrowed(row.text.as_str()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    // --- kanjidic ---

    fn readings_non_nanori_by_kanji_id(
        &self,
        kanji_id: i32,
    ) -> Result<Vec<Reading>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut rows: Vec<Reading> = self
            .idx()
            .reading_by_kanji_id
            .get(kanji_id)
            .map(|list| {
                list.iter()
                    .map(|ordinal| &tables.readings[ordinal])
                    .filter(|row| row.reading_type.as_str() != "ja_na")
                    .map(dao_reading)
                    .collect()
            })
            .unwrap_or_default();
        rows.sort_by(|left, right| {
            right
                .reading_type
                .cmp(&left.reading_type)
                .then_with(|| right.stat_common.cmp(&left.stat_common))
        });
        Ok(rows)
    }

    fn meanings_by_kanji_id(&self, kanji_id: i32) -> Result<Vec<Meaning>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut rows: Vec<Meaning> = self
            .idx()
            .meaning_by_kanji_id
            .get(kanji_id)
            .map(|list| {
                list.iter()
                    .map(|ordinal| dao_meaning(&tables.meanings[ordinal]))
                    .collect()
            })
            .unwrap_or_default();
        rows.sort_by_key(|row| row.id);
        Ok(rows)
    }

    fn okurigana_texts_by_reading_id(
        &self,
        reading_id: i32,
    ) -> Result<Vec<Cow<'static, str>>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let mut seen: HashSet<&'static str> = HashSet::new();
        let mut out: Vec<Cow<'static, str>> = Vec::new();
        if let Some(list) = self.idx().okurigana_by_reading_id.get(reading_id) {
            for ordinal in list.iter() {
                let text = tables.okurigana[ordinal].text.as_str();
                if seen.insert(text) {
                    out.push(Cow::Borrowed(text));
                }
            }
        }
        Ok(out)
    }

    fn kanji_by_text(&self, text: &str) -> Result<Vec<Kanji>, crate::conn::KaniDbError> {
        let tables = self.tables();
        Ok(self
            .idx()
            .kanji_by_text
            .get(text, |row_ordinal| tables.kanji[row_ordinal].text.as_str())
            .map(|list| {
                list.iter()
                    .map(|ordinal| dao_kanji(&tables.kanji[ordinal]))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn reading_stats_rows(
        &self,
        kanji: &str,
        reading: &str,
        reading_type: &str,
    ) -> Result<Vec<(i32, i32, Option<i32>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut out: Vec<(i32, i32, Option<i32>)> = Vec::new();
        if let Some(kanji_list) = indexes.kanji_by_text.get(kanji, |row_ordinal| tables.kanji[row_ordinal].text.as_str()) {
            for kanji_ordinal in kanji_list.iter() {
                let kanji_row = &tables.kanji[kanji_ordinal];
                if let Some(reading_list) =
                    indexes.reading_by_kanji_id.get(kanji_row.id.to_native())
                {
                    for reading_ordinal in reading_list.iter() {
                        let reading_row = &tables.readings[reading_ordinal];
                        if reading_row.text.as_str() == reading
                            && reading_row.reading_type.as_str() == reading_type
                        {
                            out.push((
                                reading_row.stat_common.to_native(),
                                kanji_row.stat_common.to_native(),
                                kanji_row.grade.as_ref().map(|value| i32::from(*value)),
                            ));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    fn kanji_reading_pairs(
        &self,
        text: &str,
        typeset: &[String],
    ) -> Result<Vec<(Cow<'static, str>, Cow<'static, str>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        let indexes = self.idx();
        let mut rows: Vec<(i32, Cow<'static, str>, Cow<'static, str>)> = Vec::new();
        if let Some(kanji_list) = indexes.kanji_by_text.get(text, |row_ordinal| tables.kanji[row_ordinal].text.as_str()) {
            for kanji_ordinal in kanji_list.iter() {
                let kanji_id = tables.kanji[kanji_ordinal].id.to_native();
                if let Some(reading_list) = indexes.reading_by_kanji_id.get(kanji_id) {
                    for reading_ordinal in reading_list.iter() {
                        let reading_row = &tables.readings[reading_ordinal];
                        let reading_type = reading_row.reading_type.as_str();
                        if typeset.iter().any(|excluded| excluded == reading_type) {
                            continue;
                        }
                        rows.push((
                            reading_row.id.to_native(),
                            Cow::Borrowed(reading_row.text.as_str()),
                            Cow::Borrowed(reading_type),
                        ));
                    }
                }
            }
        }
        rows.sort_by_key(|(id, _, _)| *id);
        Ok(rows
            .into_iter()
            .map(|(_, reading_text, reading_type)| (reading_text, reading_type))
            .collect())
    }
}

impl KaniFstBackend {
    /// All kana rows (real + synthetic) matching any of `texts`,
    /// tagged with their original ctid; `keep_seq` filters both
    /// sides. Callers merge (with dedup when duplicate input texts
    /// can collect a row twice).
    fn kana_rows_for_texts<S: AsRef<str>>(
        &self,
        texts: &[S],
        keep_seq: &dyn Fn(i32) -> bool,
    ) -> Vec<(u32, KanaText)> {
        let tables = self.tables();
        let surface = self.kana_surface();
        let mut tagged: Vec<(u32, KanaText)> = Vec::new();
        for text in texts {
            let text = text.as_ref();
            if let Some(list) = self
                .idx()
                .kana_text_by_text
                .get(text, |row_ordinal| tables.kana_texts[row_ordinal].text.as_str())
            {
                for ordinal in list.iter() {
                    let row = &tables.kana_texts[ordinal];
                    if keep_seq(row.seq.to_native()) {
                        tagged.push((row.ctid.to_native(), dao_kana_text(row)));
                    }
                }
            }
            if let Some((start, end)) = surface.run_of_text(text) {
                for ordinal in start..end {
                    let meta = surface.meta_of(ordinal);
                    if keep_seq(meta.seq) {
                        tagged.push((meta.ctid, syn_kana_text(meta, Cow::Owned(text.to_owned()))));
                    }
                }
            }
        }
        tagged
    }

    /// Kanji twin of [`Self::kana_rows_for_texts`].
    fn kanji_rows_for_texts<S: AsRef<str>>(
        &self,
        texts: &[S],
        keep_seq: &dyn Fn(i32) -> bool,
    ) -> Vec<(u32, KanjiText)> {
        let tables = self.tables();
        let surface = self.kanji_surface();
        let mut tagged: Vec<(u32, KanjiText)> = Vec::new();
        for text in texts {
            let text = text.as_ref();
            if let Some(list) = self
                .idx()
                .kanji_text_by_text
                .get(text, |row_ordinal| tables.kanji_texts[row_ordinal].text.as_str())
            {
                for ordinal in list.iter() {
                    let row = &tables.kanji_texts[ordinal];
                    if keep_seq(row.seq.to_native()) {
                        tagged.push((row.ctid.to_native(), dao_kanji_text(row)));
                    }
                }
            }
            if let Some((start, end)) = surface.run_of_text(text) {
                for ordinal in start..end {
                    let meta = surface.meta_of(ordinal);
                    if keep_seq(meta.seq) {
                        tagged.push((meta.ctid, syn_kanji_text(meta, Cow::Owned(text.to_owned()))));
                    }
                }
            }
        }
        tagged
    }

    /// All kana rows (real + synthetic) of any of `seqs`, tagged with
    /// their original ctid. Per seq only one side answers (an entry's
    /// rows are all real or all synthetic); synthetic texts decode
    /// from the front-coded store.
    fn kana_rows_for_seqs(&self, seqs: &[i32]) -> Vec<(u32, KanaText)> {
        let tables = self.tables();
        let surface = self.kana_surface();
        let mut tagged: Vec<(u32, KanaText)> = Vec::new();
        for &seq in seqs {
            if let Some(list) = self.idx().kana_text_by_seq.get(seq) {
                for ordinal in list.iter() {
                    let row = &tables.kana_texts[ordinal];
                    tagged.push((row.ctid.to_native(), dao_kana_text(row)));
                }
            } else {
                for (ordinal, decoded) in syn_by_seq_with_texts(&surface, seq, |_| true) {
                    let meta = surface.meta_of(ordinal);
                    tagged.push((meta.ctid, syn_kana_text(meta, Cow::Owned(decoded))));
                }
            }
        }
        tagged
    }

    /// Kanji twin of [`Self::kana_rows_for_seqs`].
    fn kanji_rows_for_seqs(&self, seqs: &[i32]) -> Vec<(u32, KanjiText)> {
        let tables = self.tables();
        let surface = self.kanji_surface();
        let mut tagged: Vec<(u32, KanjiText)> = Vec::new();
        for &seq in seqs {
            if let Some(list) = self.idx().kanji_text_by_seq.get(seq) {
                for ordinal in list.iter() {
                    let row = &tables.kanji_texts[ordinal];
                    tagged.push((row.ctid.to_native(), dao_kanji_text(row)));
                }
            } else {
                for (ordinal, decoded) in syn_by_seq_with_texts(&surface, seq, |_| true) {
                    let meta = surface.meta_of(ordinal);
                    tagged.push((meta.ctid, syn_kanji_text(meta, Cow::Owned(decoded))));
                }
            }
        }
        tagged
    }

    /// The `conj_prop` rows of one flat conjugation, in stored
    /// `conj_prop`-id order: unpacked from the row's inline word, or
    /// from the extra-props table when the row carries the escape
    /// marker (more than one prop).
    fn flat_conj_props(&self, row: &ArchivedFlatConjRow) -> Vec<ConjProp> {
        let conj_id = row.conj_id.to_native();
        let packed_prop = row.packed_prop.to_native();
        if packed_prop & KANI_CONJ_PROP_ESCAPE == 0 {
            return vec![dao_packed_prop(conj_id, packed_prop)];
        }
        let packed_list = self
            .tables()
            .flat_conj_extra_props
            .get(conj_id)
            .unwrap_or_else(|| {
                panic!("flat conj {conj_id} carries the escape marker but has no extra-props entry")
            });
        packed_list
            .iter()
            .map(|packed| dao_packed_prop(conj_id, packed.to_native()))
            .collect()
    }

    /// The `(text, source_text)` source readings of one conjugation.
    /// Errata conjugations serve verbatim from the override table;
    /// everything else regenerates from the row's flags and its base
    /// entry's readings ([`regenerate_row_sources`]).
    fn regen_csr(
        &self,
        conj_id: i32,
    ) -> Result<Vec<(Cow<'static, str>, Cow<'static, str>)>, crate::conn::KaniDbError> {
        let tables = self.tables();
        if let Some(pairs) = tables.csr_overrides.get(conj_id) {
            return Ok(pairs
                .iter()
                .map(|pair| {
                    (
                        Cow::Borrowed(pair.text.as_str()),
                        Cow::Borrowed(pair.source_text.as_str()),
                    )
                })
                .collect());
        }
        let Some(ordinal) = self.idx().conj_by_id.get(conj_id) else {
            return Ok(Vec::new());
        };
        let row = &tables.flat_conjugations[ordinal as usize];
        // A secondary row conjugates its via target; a primary row its
        // real root.
        let conj_base_seq = flat_via_seq(row).unwrap_or_else(|| row.root_seq.to_native());
        let props = self.flat_conj_props(row);
        Ok(regenerate_row_sources(self, conj_base_seq, &props)?
            .into_iter()
            .map(|(text, source_text)| (Cow::Owned(text), Cow::Owned(source_text)))
            .collect())
    }

    /// `string_agg(gloss.text, '; ' ORDER BY gloss.ord)` for one sense:
    /// `None` when the sense has no gloss rows (SQL aggregate over an
    /// empty set is NULL).
    fn joined_gloss(&self, sense_id: i32) -> Option<String> {
        let tables = self.tables();
        let mut glosses: Vec<(u8, &str)> = self
            .idx()
            .gloss_by_sense_id
            .get(sense_id)
            .map(|list| {
                list.iter()
                    .map(|ordinal| {
                        let row = &tables.glosses[ordinal];
                        (row.ord, row.text.as_str())
                    })
                    .collect()
            })
            .unwrap_or_default();
        if glosses.is_empty() {
            return None;
        }
        glosses.sort_by_key(|(gloss_ord, _)| *gloss_ord);
        Some(
            glosses
                .into_iter()
                .map(|(_, text)| text)
                .collect::<Vec<&str>>()
                .join("; "),
        )
    }
}
