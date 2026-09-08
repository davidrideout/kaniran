//! Synthetic surface rows: packed derivs, metadata overrides,
//! front-coded text, seq window index.

use std::collections::{BTreeMap, HashMap};

use super::index::*;

// --- synthetic surface tables ---

/// Number of texts per front-coded block: the first text of a block is
/// stored whole, the next 15 as (shared-prefix length, suffix).
const KANI_FRONT_CODED_BLOCK: usize = 16;

/// `packed` bit width of the text-rank field (bits 0–22; max distinct
/// texts observed 5,229,629 < 2^23).
const SURFACE_RANK_BITS: u32 = 23;
const SURFACE_RANK_MASK: u32 = (1 << SURFACE_RANK_BITS) - 1;
/// `packed` shift of the 6-bit `ord` field (bits 23–28; max observed 51).
const SURFACE_ORD_SHIFT: u32 = SURFACE_RANK_BITS;
const SURFACE_ORD_MASK: u32 = 0x3F;
/// `packed` bit 29: the row is itself further conjugatable.
const SURFACE_CONJUGATE_P: u32 = 1 << 29;
/// `packed` bit 30: the row's metadata deviates from the constant
/// baseline and lives in the override table.
const SURFACE_HAS_OVERRIDE: u32 = 1 << 30;

/// The `(text rank, ord, conjugate_p, has_override)` word of a
/// [`KaniFstSurfaceDeriv`], as one `Copy` value so archived rows
/// unpack through the same accessors the build packed with.
///
/// ```text
/// KaniFstSurfacePacked::new(4211, 0, false, false).rank() == 4211
/// ```
#[derive(Clone, Copy)]
pub struct KaniFstSurfacePacked(pub u32);

impl KaniFstSurfacePacked {
    /// Pack the word. Build-time only; panics when field outgrows
    /// its bits
    pub fn new(rank: u32, ord: i32, conjugate_p: bool, has_override: bool) -> Self {
        assert!(rank <= SURFACE_RANK_MASK, "surface text rank {rank} does not fit 23 bits");
        assert!(
            (0..=SURFACE_ORD_MASK as i32).contains(&ord),
            "surface row ord {ord} does not fit 6 bits",
        );
        let mut packed = rank | ((ord as u32) << SURFACE_ORD_SHIFT);
        if conjugate_p {
            packed |= SURFACE_CONJUGATE_P;
        }
        if has_override {
            packed |= SURFACE_HAS_OVERRIDE;
        }
        Self(packed)
    }

    /// The sorted text rank (bits 0–22) — the FST value of the row's
    /// surface text.
    pub fn rank(self) -> u32 {
        self.0 & SURFACE_RANK_MASK
    }

    /// The `ord` column (bits 23–28).
    pub fn ord(self) -> i32 {
        ((self.0 >> SURFACE_ORD_SHIFT) & SURFACE_ORD_MASK) as i32
    }

    /// The `conjugate_p` flag (bit 29).
    pub fn conjugate_p(self) -> bool {
        self.0 & SURFACE_CONJUGATE_P != 0
    }

    /// True when the row's metadata lives in the override table (bit 30).
    pub fn has_override(self) -> bool {
        self.0 & SURFACE_HAS_OVERRIDE != 0
    }
}

/// One synthetic surface row reduced to 12 bytes:
///   - identity (`seq`),
///   - original physical position (`ctid`, the merge key against the real
///     rows),
///   - packed `(text rank, ord, conjugate_p, has_override)` word.
///
/// The row id is NOT stored — synthetic ids are renumbered to
/// `synth_id_base + deriv ordinal`. The four metadata fields
/// (`common`, `common_tags`, `nokanji`, `best_paired`) hold their
/// constant baseline (`None`, `""`, `false`, `None`) unless
/// `has_override` is set.
///
/// ```text
/// // 食べた of a derived entry, physically row 8,500,000 of the full table:
/// KaniFstSurfaceDeriv {
///     seq: 10000001, ctid: 8500000,
///     packed: KaniFstSurfacePacked::new(4211, 0, false, false).0,
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSurfaceDeriv {
    pub seq: i32,
    pub ctid: u32,
    pub packed: u32,
}

/// Full metadata of a synthetic row that deviates from the constant
/// baseline (~0.07% of rows). `best_paired` is `best_kanji` for a kana
/// row, `best_kana` for a kanji row.
///
/// ```text
/// KaniFstSurfaceOverrideRow {
///     common: Some(0), common_tags: "[spec1]", nokanji: false,
///     best_paired: Some("走りました"),
/// }
/// ```
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSurfaceOverrideRow {
    pub common: Option<u8>,
    pub common_tags: String,
    pub nokanji: bool,
    pub best_paired: Option<String>,
}

/// The distinct surface texts in sorted (rank) order, front-coded in
/// blocks of [`KANI_FRONT_CODED_BLOCK`]:
///   - block's first text: `varint(len) + bytes`, stored whole,
///   - the rest: `varint(shared-prefix len) + varint(suffix len) +
///     suffix bytes`, against the previous text.
///
/// ```text
/// // texts ["いた", "いたい"]: block 0 holds "いた" whole, then (6, "い").
/// KaniFstFrontCodedText { text_count: 2, block_offsets: vec![0], bytes: … }
/// ```
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstFrontCodedText {
    pub text_count: u32,
    /// Byte offset of each block's first entry into `bytes`.
    pub block_offsets: Vec<u32>,
    pub bytes: Vec<u8>,
}

/// LEB128-encode `value` into `out`.
fn push_varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Decode one LEB128 `u32` at `position`, returning `(value, next
/// position)`.
fn read_varint(bytes: &[u8], mut position: usize) -> (u32, usize) {
    let mut value: u32 = 0;
    let mut shift: u32 = 0;
    loop {
        let byte = bytes[position];
        position += 1;
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return (value, position);
        }
        shift += 7;
    }
}

/// Decode the text at `index_in_block` within the block starting at
/// `block_start`.
fn front_coded_decode(bytes: &[u8], block_start: usize, index_in_block: usize) -> String {
    let (first_len, mut position) = read_varint(bytes, block_start);
    let mut text: Vec<u8> = bytes[position..position + first_len as usize].to_vec();
    position += first_len as usize;
    for _ in 0..index_in_block {
        let (prefix_len, after_prefix) = read_varint(bytes, position);
        let (suffix_len, suffix_start) = read_varint(bytes, after_prefix);
        text.truncate(prefix_len as usize);
        text.extend_from_slice(&bytes[suffix_start..suffix_start + suffix_len as usize]);
        position = suffix_start + suffix_len as usize;
    }
    // Exact bytes of an originally valid UTF-8 string; the build
    // verifies every rank round-trips.
    unsafe { String::from_utf8_unchecked(text) }
}

/// Visit every text of a front-coded store in rank order, one shared
/// decode buffer.
fn front_coded_for_each(
    text_count: u32,
    block_offsets: &[u32],
    bytes: &[u8],
    mut visit: impl FnMut(u32, &str),
) {
    let mut text: Vec<u8> = Vec::new();
    let mut position: usize = 0;
    for rank in 0..text_count {
        if (rank as usize).is_multiple_of(KANI_FRONT_CODED_BLOCK) {
            position = block_offsets[rank as usize / KANI_FRONT_CODED_BLOCK] as usize;
            let (first_len, after_len) = read_varint(bytes, position);
            text.clear();
            text.extend_from_slice(&bytes[after_len..after_len + first_len as usize]);
            position = after_len + first_len as usize;
        } else {
            let (prefix_len, after_prefix) = read_varint(bytes, position);
            let (suffix_len, suffix_start) = read_varint(bytes, after_prefix);
            text.truncate(prefix_len as usize);
            text.extend_from_slice(&bytes[suffix_start..suffix_start + suffix_len as usize]);
            position = suffix_start + suffix_len as usize;
        }
        // Same invariant as front_coded_decode: exact original bytes.
        visit(rank, unsafe { std::str::from_utf8_unchecked(&text) });
    }
}

impl ArchivedKaniFstFrontCodedText {
    /// The text stored at `rank`, decoded to an owned `String`.
    pub fn text_of_rank(&self, rank: u32) -> String {
        let block = rank as usize / KANI_FRONT_CODED_BLOCK;
        front_coded_decode(
            self.bytes.as_slice(),
            self.block_offsets[block].to_native() as usize,
            rank as usize % KANI_FRONT_CODED_BLOCK,
        )
    }

    /// Visit every `(rank, text)` in rank order (one shared buffer, no
    /// per-text allocation).
    pub fn for_each(&self, visit: impl FnMut(u32, &str)) {
        let offsets: Vec<u32> = self.block_offsets.iter().map(|offset| offset.to_native()).collect();
        front_coded_for_each(self.text_count.to_native(), &offsets, self.bytes.as_slice(), visit);
    }
}

/// `seq → deriv ordinals` lookup. Synthetic seqs cluster contiguously
/// above 10M, so most hit a dense window:
///   - `seq >= window_base`: direct slot `slots[seq - window_base]`,
///   - `seq < window_base` (a handful of outliers): binary search of
///     the sorted spill arrays.
///
/// Values encode as in [`KaniFstSlots`]. Ordinal runs are in ctid
/// order.
///
/// ```text
/// // seq 10000001 -> deriv 7, outlier seq 2611370 -> deriv 3:
/// KaniFstSeqWindowIndex {
///     window_base: 10000001, slots: vec![7],
///     spill_seqs: vec![2611370], spill_values: vec![3], …
/// }
/// ```
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSeqWindowIndex {
    pub window_base: i32,
    slots: Vec<u32>,
    /// Outlier seqs below `window_base`, ascending; parallel to
    /// `spill_values`.
    spill_seqs: Vec<i32>,
    spill_values: Vec<u32>,
    offsets: Vec<u32>,
    ordinals: Vec<u32>,
}

impl ArchivedKaniFstSeqWindowIndex {
    /// Deriv ordinals for `seq` in ctid (original physical) order, or
    /// `None`.
    pub fn get(&self, seq: i32) -> Option<KaniFstOrdinals<'_>> {
        let offset = i64::from(seq) - i64::from(self.window_base.to_native());
        let value = if offset >= 0 {
            let slot = self.slots.get(offset as usize)?.to_native();
            if slot == KANI_SLOT_EMPTY {
                return None;
            }
            slot
        } else {
            let position = self
                .spill_seqs
                .binary_search_by(|probe| probe.to_native().cmp(&seq))
                .ok()?;
            self.spill_values[position].to_native()
        };
        Some(decode_slot_value(value, &self.offsets, &self.ordinals))
    }
}

/// One table's synthetic surface rows, serving text→ / seq→ / id→
/// lookups without materialized rows.
///
/// - `fst_bytes`: [`fst::Map`], distinct surface text → sorted rank.
/// - `texts`: the same texts front-coded, rank → text.
/// - `derivs`: one 12-byte row per synthetic surface row, sorted by
///   `(text rank, ctid)`; rank `r`'s rows are
///   `derivs[run_offsets[r]..run_offsets[r + 1]]`.
/// - `by_seq`: seq → deriv ordinals (ctid order).
/// - `overrides` + `override_ordinals`: the ~0.07% of rows whose
///   metadata deviates from the constant baseline, keyed by deriv
///   ordinal.
/// - `synth_id_base`: real max row id + 1; deriv ordinal `d` serves
///   row id `synth_id_base + d`.
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSurfaceTable {
    pub fst_bytes: Vec<u8>,
    pub texts: KaniFstFrontCodedText,
    pub derivs: Vec<KaniFstSurfaceDeriv>,
    /// `text_count + 1` entries; rank `r` owns
    /// `derivs[run_offsets[r]..run_offsets[r + 1]]`.
    pub run_offsets: Vec<u32>,
    pub by_seq: KaniFstSeqWindowIndex,
    /// Deriv ordinals carrying an override, ascending; parallel to
    /// `overrides`.
    pub override_ordinals: Vec<u32>,
    pub overrides: Vec<KaniFstSurfaceOverrideRow>,
    pub synth_id_base: i32,
}

impl ArchivedKaniFstSurfaceTable {
    /// Number of synthetic rows.
    pub fn deriv_count(&self) -> usize {
        self.derivs.len()
    }

    /// The deriv-ordinal bounds of `rank`'s run.
    pub fn run_bounds(&self, rank: u32) -> (u32, u32) {
        (
            self.run_offsets[rank as usize].to_native(),
            self.run_offsets[rank as usize + 1].to_native(),
        )
    }

    /// The renumbered row id of deriv `ordinal`.
    pub fn synth_id_of(&self, ordinal: u32) -> i32 {
        self.synth_id_base.to_native() + ordinal as i32
    }

    /// The deriv ordinal serving row id `id`, or `None` when `id` is
    /// outside the synthetic range.
    pub fn ordinal_of_id(&self, id: i32) -> Option<u32> {
        let offset = i64::from(id) - i64::from(self.synth_id_base.to_native());
        if (0..self.derivs.len() as i64).contains(&offset) {
            Some(offset as u32)
        } else {
            None
        }
    }

    /// The override row of deriv `ordinal`, if it carries one. Callers
    /// check the deriv's `has_override` bit first.
    pub fn override_of(
        &self,
        ordinal: u32,
    ) -> Option<&<KaniFstSurfaceOverrideRow as rkyv::Archive>::Archived> {
        let position = self
            .override_ordinals
            .binary_search_by(|probe| probe.to_native().cmp(&ordinal))
            .ok()?;
        Some(&self.overrides[position])
    }
}

/// One synthetic surface row as fed to
/// [`KaniFstSurfaceTable::build`], borrowing its strings from the
/// fetched source rows. `best_paired` is `best_kanji` for a kana row
/// and `best_kana` for a kanji row.
///
/// ```text
/// KaniFstSurfaceRowInput {
///     seq: 10000001, text: "食べた", ord: 0, conjugate_p: false,
///     common: None, common_tags: "", nokanji: false,
///     best_paired: None, ctid: 8500000,
/// }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct KaniFstSurfaceRowInput<'src> {
    pub seq: i32,
    pub text: &'src str,
    pub ord: i32,
    pub conjugate_p: bool,
    pub common: Option<i32>,
    pub common_tags: &'src str,
    pub nokanji: bool,
    pub best_paired: Option<&'src str>,
    pub ctid: u32,
}

impl KaniFstSurfaceRowInput<'_> {
    /// True when the four metadata fields hold their constant
    /// baseline, so no override row is needed.
    fn is_constant_metadata(&self) -> bool {
        self.common.is_none()
            && self.common_tags.is_empty()
            && !self.nokanji
            && self.best_paired.is_none()
    }
}

/// Length of the longest common byte prefix of two strings.
fn common_prefix_len(left: &[u8], right: &[u8]) -> usize {
    left.iter().zip(right).take_while(|(a, b)| a == b).count()
}

impl KaniFstSurfaceTable {
    /// Build one table's surface structures from its synthetic rows,
    /// fed in ctid order, then verify every row and text reconstructs
    /// exactly. Dump-time only; panics on a field outgrowing the
    /// packed layout or a reconstruction mismatch. `synth_id_base` is
    /// the table's real max row id + 1.
    pub fn build(
        rows: &[KaniFstSurfaceRowInput<'_>],
        synth_id_base: i32,
        table_name: &str,
    ) -> Self {
        for window in rows.windows(2) {
            assert!(
                window[0].ctid < window[1].ctid,
                "{table_name}: surface rows must arrive in ascending ctid order",
            );
        }
        assert!(
            i64::from(synth_id_base) + rows.len() as i64 <= i64::from(i32::MAX),
            "{table_name}: renumbered synthetic ids overflow i32",
        );

        // Distinct texts in sorted byte order = the FST key order and
        // the rank space.
        let mut distinct: Vec<&str> = rows.iter().map(|row| row.text).collect();
        distinct.sort_unstable();
        distinct.dedup();
        assert!(
            distinct.len() <= SURFACE_RANK_MASK as usize,
            "{table_name}: {} distinct surface texts do not fit the 23-bit rank",
            distinct.len(),
        );

        let mut fst_builder = fst::MapBuilder::memory();
        let mut rank_of: HashMap<&str, u32> = HashMap::with_capacity(distinct.len());
        for (rank, text) in distinct.iter().enumerate() {
            fst_builder
                .insert(text.as_bytes(), rank as u64)
                .expect("sorted deduped keys are strictly increasing");
            rank_of.insert(*text, rank as u32);
        }
        let fst_bytes = fst_builder.into_inner().expect("in-memory fst build cannot fail");

        // Front-code the distinct texts.
        let mut texts = KaniFstFrontCodedText {
            text_count: distinct.len() as u32,
            block_offsets: Vec::with_capacity(distinct.len().div_ceil(KANI_FRONT_CODED_BLOCK)),
            bytes: Vec::new(),
        };
        for (rank, text) in distinct.iter().enumerate() {
            if rank.is_multiple_of(KANI_FRONT_CODED_BLOCK) {
                texts.block_offsets.push(texts.bytes.len() as u32);
                push_varint(&mut texts.bytes, text.len() as u32);
                texts.bytes.extend_from_slice(text.as_bytes());
            } else {
                let previous = distinct[rank - 1].as_bytes();
                let prefix_len = common_prefix_len(previous, text.as_bytes());
                push_varint(&mut texts.bytes, prefix_len as u32);
                push_varint(&mut texts.bytes, (text.len() - prefix_len) as u32);
                texts.bytes.extend_from_slice(&text.as_bytes()[prefix_len..]);
            }
        }

        // Deriv order: (rank, input index); inputs are ctid-ascending,
        // so the sort leaves each rank's run in ctid order.
        let mut order: Vec<(u32, u32)> = rows
            .iter()
            .enumerate()
            .map(|(input_index, row)| (rank_of[row.text], input_index as u32))
            .collect();
        order.sort_unstable_by_key(|(rank, input_index)| (*rank, *input_index));

        let mut derivs: Vec<KaniFstSurfaceDeriv> = Vec::with_capacity(rows.len());
        let mut override_ordinals: Vec<u32> = Vec::new();
        let mut overrides: Vec<KaniFstSurfaceOverrideRow> = Vec::new();
        let mut run_offsets: Vec<u32> = vec![0; distinct.len() + 1];
        for &(rank, input_index) in &order {
            let row = &rows[input_index as usize];
            let has_override = !row.is_constant_metadata();
            if has_override {
                override_ordinals.push(derivs.len() as u32);
                overrides.push(KaniFstSurfaceOverrideRow {
                    common: row.common.map(|value| {
                        u8::try_from(value).unwrap_or_else(|_| {
                            panic!("{table_name}: override common {value} does not fit u8")
                        })
                    }),
                    common_tags: row.common_tags.to_owned(),
                    nokanji: row.nokanji,
                    best_paired: row.best_paired.map(str::to_owned),
                });
            }
            derivs.push(KaniFstSurfaceDeriv {
                seq: row.seq,
                ctid: row.ctid,
                packed: KaniFstSurfacePacked::new(rank, row.ord, row.conjugate_p, has_override)
                    .0,
            });
            run_offsets[rank as usize + 1] += 1;
        }
        for rank in 1..run_offsets.len() {
            run_offsets[rank] += run_offsets[rank - 1];
        }

        // seq → deriv ordinals, each run re-sorted to ctid order.
        let mut runs_by_seq: BTreeMap<i32, Vec<(u32, u32)>> = BTreeMap::new();
        for (ordinal, deriv) in derivs.iter().enumerate() {
            runs_by_seq
                .entry(deriv.seq)
                .or_default()
                .push((deriv.ctid, ordinal as u32));
        }
        let by_seq = build_seq_window(runs_by_seq, table_name);

        let table = Self {
            fst_bytes,
            texts,
            derivs,
            run_offsets,
            by_seq,
            override_ordinals,
            overrides,
            synth_id_base,
        };
        table.verify(rows, &distinct, &order, table_name);
        table
    }

    /// Reconstruction gate: every rank round-trips through the front
    /// coding and the FST; every deriv reproduces its source row
    /// field-exact (ids are renumbered by construction).
    fn verify(
        &self,
        rows: &[KaniFstSurfaceRowInput<'_>],
        distinct: &[&str],
        order: &[(u32, u32)],
        table_name: &str,
    ) {
        let block_offsets = &self.texts.block_offsets;
        front_coded_for_each(
            self.texts.text_count,
            block_offsets,
            &self.texts.bytes,
            |rank, text| {
                assert_eq!(
                    text, distinct[rank as usize],
                    "{table_name}: front-coded text at rank {rank} does not round-trip",
                );
            },
        );
        let map = fst::Map::new(self.fst_bytes.as_slice())
            .expect("just-built fst bytes must reopen");
        assert_eq!(map.len(), distinct.len(), "{table_name}: fst key count");
        for (rank, text) in distinct.iter().enumerate() {
            assert_eq!(
                map.get(text.as_bytes()),
                Some(rank as u64),
                "{table_name}: fst rank of {text:?}",
            );
        }
        assert_eq!(self.derivs.len(), rows.len(), "{table_name}: deriv count");
        for (ordinal, (&(rank, input_index), deriv)) in
            order.iter().zip(&self.derivs).enumerate()
        {
            let row = &rows[input_index as usize];
            let packed = KaniFstSurfacePacked(deriv.packed);
            let in_run = self.run_offsets[rank as usize] as usize <= ordinal
                && ordinal < self.run_offsets[rank as usize + 1] as usize;
            let (common, common_tags, nokanji, best_paired) = if packed.has_override() {
                let position = self
                    .override_ordinals
                    .binary_search(&(ordinal as u32))
                    .unwrap_or_else(|_| {
                        panic!("{table_name}: deriv {ordinal} has_override without an override row")
                    });
                let row_override = &self.overrides[position];
                (
                    row_override.common.map(i32::from),
                    row_override.common_tags.as_str(),
                    row_override.nokanji,
                    row_override.best_paired.as_deref(),
                )
            } else {
                (None, "", false, None)
            };
            let reconstructs = in_run
                && packed.rank() == rank
                && deriv.seq == row.seq
                && deriv.ctid == row.ctid
                && packed.ord() == row.ord
                && packed.conjugate_p() == row.conjugate_p
                && common == row.common
                && common_tags == row.common_tags
                && nokanji == row.nokanji
                && best_paired == row.best_paired;
            assert!(
                reconstructs,
                "{table_name}: deriv {ordinal} (seq {}, ctid {}) does not reconstruct its source row",
                row.seq, row.ctid,
            );
        }
    }
}

/// Build the seq window index from per-seq `(ctid, ordinal)` runs.
/// `window_base` = smallest key whose remaining window is ≥¼ dense
/// (≤4 slots per key); keys below it go to the spill arrays. Panics
/// when the spill outgrows a sanity cap.
fn build_seq_window(
    runs_by_seq: BTreeMap<i32, Vec<(u32, u32)>>,
    table_name: &str,
) -> KaniFstSeqWindowIndex {
    if runs_by_seq.is_empty() {
        return KaniFstSeqWindowIndex::default();
    }
    let keys: Vec<i32> = runs_by_seq.keys().copied().collect();
    let max_seq = *keys.last().expect("non-empty keys");
    // The last key always qualifies (window 1), so the search always
    // terminates.
    let spill_count = (0..keys.len())
        .find(|&index| {
            let window = (i64::from(max_seq) - i64::from(keys[index]) + 1) as usize;
            window <= (keys.len() - index).saturating_mul(4).max(1024)
        })
        .expect("a base index always exists");
    assert!(
        spill_count <= 1024,
        "{table_name}: {spill_count} synthetic seqs spill below the dense window — \
         the synthetic classification changed",
    );
    let window_base = keys[spill_count];
    let window = (i64::from(max_seq) - i64::from(window_base) + 1) as usize;

    let mut slots: Vec<u32> = vec![KANI_SLOT_EMPTY; window];
    let mut spill_seqs: Vec<i32> = Vec::with_capacity(spill_count);
    let mut spill_values: Vec<u32> = Vec::with_capacity(spill_count);
    let mut offsets: Vec<u32> = vec![0];
    let mut ordinals: Vec<u32> = Vec::new();
    for (seq, mut run) in runs_by_seq {
        run.sort_unstable_by_key(|(ctid, _)| *ctid);
        let list: Vec<u32> = run.into_iter().map(|(_, ordinal)| ordinal).collect();
        let value = slot_value_for(&list, &mut offsets, &mut ordinals);
        if seq >= window_base {
            slots[(seq - window_base) as usize] = value;
        } else {
            // BTreeMap iterates ascending, keeping the spill sorted.
            spill_seqs.push(seq);
            spill_values.push(value);
        }
    }
    KaniFstSeqWindowIndex {
        window_base,
        slots,
        spill_seqs,
        spill_values,
        offsets,
        ordinals,
    }
}

