//! Embedded lookup indexes: slot tables, keyed/text/dense maps,
//! ordinal runs.

use std::collections::BTreeMap;

/// FNV-1a over the UTF-8 bytes — the stored per-group key hash of
/// [`KaniFstTextIndex`].
pub fn kani_text_key_hash(text: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

// --- embedded lookup indexes ---

/// Slot value standing for "no row" in a [`KaniFstDenseIndex`].
const DENSE_ABSENT: u32 = u32::MAX;

/// The row ordinals one key maps to, in ctid order. Single-row keys
/// carry their ordinal inline; multi-row keys borrow their run from
/// the archive.
///
/// ```text
/// KaniFstOrdinals::Inline(6954)              // one row
/// KaniFstOrdinals::Slice(&[6954, 6955])      // several rows
/// ```
pub enum KaniFstOrdinals<'a> {
    Inline(u32),
    Slice(&'a [rkyv::Archived<u32>]),
}

impl KaniFstOrdinals<'_> {
    /// Row ordinals for the key, ascending = physical (ctid) row order.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        let (inline, slice): (Option<u32>, &[rkyv::Archived<u32>]) = match self {
            KaniFstOrdinals::Inline(ordinal) => (Some(*ordinal), &[]),
            KaniFstOrdinals::Slice(list) => (None, list),
        };
        inline
            .into_iter()
            .map(|ordinal| ordinal as usize)
            .chain(slice.iter().map(|ordinal| ordinal.to_native() as usize))
    }

    /// True when the key maps to no rows.
    pub fn is_empty(&self) -> bool {
        match self {
            KaniFstOrdinals::Inline(_) => false,
            KaniFstOrdinals::Slice(list) => list.is_empty(),
        }
    }
}

/// Shared open-addressing slot table of the unique / keyed / text
/// indexes. One `u64` per slot: the key (an `i32` cast to
/// `u32`, or the [`kani_text_key_hash`] of a text key) in the high 32
/// bits, the value in the low 32:
///
/// - value [`KANI_SLOT_EMPTY`] — empty slot;
/// - top bit clear — the key's single row ordinal, inline (no second
///   memory touch);
/// - top bit set — low 31 bits index the owning table's `offsets`
///   vector: key `g` owns `ordinals[offsets[g]..offsets[g + 1]]`.
///
/// Capacity is a power of two holding load factor ≤ 0.7; the home slot
/// is the Fibonacci-mixed key's high bits and collisions probe
/// linearly. Distinct text keys sharing a stored hash occupy separate
/// slots under the same slot key; text lookups confirm each candidate
/// against actual row text.
///
/// ```text
/// // capacity 4, one key 1047070 -> single row 6954:
/// KaniFstSlots { slots: vec![EMPTY, 1047070 << 32 | 6954, EMPTY, EMPTY] }
/// ```
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstSlots {
    slots: Vec<u64>,
}

/// Low-32 slot value marking an empty [`KaniFstSlots`] slot. Never
/// ambiguous: an inline ordinal has the top bit clear, and a group
/// value of `0x7fff_ffff` would need that many multi-row keys in one
/// index (the builder asserts far below that).
pub const KANI_SLOT_EMPTY: u32 = u32::MAX;

/// Group-value discriminator bit in a [`KaniFstSlots`] slot value.
const SLOT_GROUP_BIT: u32 = 1 << 31;

/// Home slot of `key` in a table of `slot_count` slots (a power of two
/// ≥ 2): high bits of the Fibonacci-mixed key.
#[inline]
fn kani_slot_home(key: u32, slot_count: usize) -> usize {
    let shift = 32 - slot_count.trailing_zeros();
    (key.wrapping_mul(0x9e37_79b9) >> shift) as usize
}

impl ArchivedKaniFstSlots {
    /// Walk the probe chain of `key`, yielding each occupied slot's
    /// value until the chain ends at an empty slot. Integer indexes
    /// take the first yield (keys are unique); the text index confirms
    /// candidates against row text and keeps walking on a hash-only
    /// match.
    #[inline]
    fn probe(&self, key: u32) -> impl Iterator<Item = u32> + '_ {
        let slot_count = self.slots.len();
        let mask = slot_count.wrapping_sub(1);
        let mut position = if slot_count == 0 { 0 } else { kani_slot_home(key, slot_count) };
        std::iter::from_fn(move || {
            if slot_count == 0 {
                return None;
            }
            loop {
                let packed = self.slots[position].to_native();
                let value = packed as u32;
                if value == KANI_SLOT_EMPTY {
                    return None;
                }
                let slot_key = (packed >> 32) as u32;
                position = (position + 1) & mask;
                if slot_key == key {
                    return Some(value);
                }
            }
        })
    }
}

// --- build side of the slot tables (dumper) ---

/// Slot table sized for `key_count` keys: power-of-two capacity with
/// load factor ≤ 0.7 (`slot_count ≥ key_count * 10/7`), minimum 2 so
/// the home-slot shift stays in range.
fn empty_slots(key_count: usize) -> Vec<u64> {
    let slot_count = ((key_count as u64) * 10 / 7).max(2).next_power_of_two() as usize;
    vec![u64::from(KANI_SLOT_EMPTY); slot_count]
}

/// Linear-probe insert. The layout is deterministic because every
/// builder inserts in a deterministic key order (ascending key /
/// ascending key text) into a capacity fixed by the key count.
fn insert_slot(slots: &mut [u64], key: u32, value: u32) {
    assert_ne!(value, KANI_SLOT_EMPTY, "slot value collides with the empty marker");
    let mask = slots.len() - 1;
    let mut position = kani_slot_home(key, slots.len());
    while (slots[position] as u32) != KANI_SLOT_EMPTY {
        position = (position + 1) & mask;
    }
    slots[position] = (u64::from(key) << 32) | u64::from(value);
}

/// The slot value of one key's ordinal run: inline for a single row,
/// else a group index into `offsets`/`ordinals` (which the caller
/// appends to).
pub(super) fn slot_value_for(list: &[u32], offsets: &mut Vec<u32>, ordinals: &mut Vec<u32>) -> u32 {
    if let [ordinal] = list {
        assert!(*ordinal < SLOT_GROUP_BIT, "row ordinal does not fit an inline slot value");
        return *ordinal;
    }
    // offsets holds group_count + 1 entries; the group being added is
    // offsets.len() - 1.
    let group = (offsets.len() - 1) as u32;
    assert!(group < SLOT_GROUP_BIT - 1, "multi-row group count does not fit a slot value");
    ordinals.extend_from_slice(list);
    offsets.push(ordinals.len() as u32);
    group | SLOT_GROUP_BIT
}

/// One row ordinal per `i32` key — e.g. `entry` keyed by `seq`. A
/// [`KaniFstSlots`] table whose values are always inline ordinals.
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstUniqueIndex {
    table: KaniFstSlots,
}

/// Many row ordinals per `i32` key — e.g. `kana_text` keyed by `seq`.
/// A [`KaniFstSlots`] table; multi-row keys spill their ordinal
/// runs end-to-end into `ordinals` (group `g` owns
/// `ordinals[offsets[g]..offsets[g + 1]]`, stored in physical row
/// order).
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstKeyedIndex {
    table: KaniFstSlots,
    offsets: Vec<u32>,
    ordinals: Vec<u32>,
}

/// Like [`KaniFstKeyedIndex`] but keyed by text. Key strings are
/// *not* stored (every row in a group shares the same text, so a
/// group's key is recoverable as the `.text` of its first row) — the
/// slot key is the 4-byte [`kani_text_key_hash`] of the key text. Distinct
/// texts sharing a hash occupy separate slots on the same probe chain.
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstTextIndex {
    table: KaniFstSlots,
    offsets: Vec<u32>,
    ordinals: Vec<u32>,
}

/// Direct-indexed lookup for the maps keyed by dense Postgres serial
/// primary keys: `slots[id]` is the row ordinal, or [`DENSE_ABSENT`].
/// One bounds-checked index, no hashing and no binary search.
///
/// ```text
/// // kana_text id 2 is at row ordinal 1; id 0 and 1 have no row.
/// KaniFstDenseIndex { slots: vec![u32::MAX, u32::MAX, 1] }
/// ```
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstDenseIndex {
    slots: Vec<u32>,
}

/// Every lookup index the reader serves, one field per index map.
/// The surface indexes cover only the REAL rows: real ids are
/// scattered across the full id range (synthetic ids interleaved
/// before renumbering), so `*_text_by_id` is a slot table rather than
/// a 92%-empty dense array.
#[derive(Default, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct KaniFstIndexes {
    pub entry_by_seq: KaniFstUniqueIndex,
    pub kanji_text_by_id: KaniFstUniqueIndex,
    pub kanji_text_by_seq: KaniFstKeyedIndex,
    pub kanji_text_by_text: KaniFstTextIndex,
    pub kana_text_by_id: KaniFstUniqueIndex,
    pub kana_text_by_seq: KaniFstKeyedIndex,
    pub kana_text_by_text: KaniFstTextIndex,
    /// The three conj indexes point into `flat_conjugations`; their
    /// `conj_prop_by_conj_id` / `csr_by_conj_id` siblings
    /// are gone with their tables — props ride inside the flat rows
    /// and source readings regenerate at query time.
    pub conj_by_id: KaniFstDenseIndex,
    pub conj_by_seq: KaniFstKeyedIndex,
    pub conj_by_from: KaniFstKeyedIndex,
    pub sense_by_id: KaniFstDenseIndex,
    pub sense_by_seq: KaniFstKeyedIndex,
    pub gloss_by_sense_id: KaniFstKeyedIndex,
    pub sense_prop_by_seq: KaniFstKeyedIndex,
    pub sense_prop_by_sense_id: KaniFstKeyedIndex,
    pub restricted_by_seq: KaniFstKeyedIndex,
    pub kanji_by_text: KaniFstTextIndex,
    pub reading_by_kanji_id: KaniFstKeyedIndex,
    pub okurigana_by_reading_id: KaniFstKeyedIndex,
    pub meaning_by_kanji_id: KaniFstKeyedIndex,
}

// --- read-side accessors on the archived index types ---

/// Decode a hit slot value into the key's ordinals, resolving a group
/// value through the owning table's `offsets`/`ordinals` vectors.
#[inline]
pub(super) fn decode_slot_value<'a>(
    value: u32,
    offsets: &'a [rkyv::Archived<u32>],
    ordinals: &'a [rkyv::Archived<u32>],
) -> KaniFstOrdinals<'a> {
    if value & SLOT_GROUP_BIT == 0 {
        return KaniFstOrdinals::Inline(value);
    }
    let group = (value & !SLOT_GROUP_BIT) as usize;
    let start = offsets[group].to_native() as usize;
    let end = offsets[group + 1].to_native() as usize;
    KaniFstOrdinals::Slice(&ordinals[start..end])
}

impl ArchivedKaniFstUniqueIndex {
    /// Row ordinal for `key`, or `None`.
    pub fn get(&self, key: i32) -> Option<u32> {
        self.table.probe(key as u32).next()
    }
}

impl ArchivedKaniFstKeyedIndex {
    /// Row ordinals for `key`, in physical row order, or `None`.
    pub fn get(&self, key: i32) -> Option<KaniFstOrdinals<'_>> {
        let value = self.table.probe(key as u32).next()?;
        Some(decode_slot_value(value, &self.offsets, &self.ordinals))
    }

    /// True when `key` maps to at least one row.
    pub fn contains_key(&self, key: i32) -> bool {
        self.table.probe(key as u32).next().is_some()
    }
}

impl ArchivedKaniFstTextIndex {
    /// Row ordinals for `query`, in physical row order, or `None`.
    /// `text_of` maps a row ordinal to that row's key text, used to
    /// confirm each hash-matching candidate (rarely more than one) —
    /// the keys themselves are not stored.
    pub fn get(
        &self,
        query: &str,
        text_of: impl Fn(usize) -> &'static str,
    ) -> Option<KaniFstOrdinals<'_>> {
        let query_hash = kani_text_key_hash(query);
        for value in self.table.probe(query_hash) {
            let candidate = decode_slot_value(value, &self.offsets, &self.ordinals);
            let representative = candidate
                .iter()
                .next()
                .expect("occupied slot decodes to at least one ordinal");
            if text_of(representative) == query {
                return Some(candidate);
            }
        }
        None
    }
}

impl ArchivedKaniFstDenseIndex {
    /// Row ordinal for serial primary key `id`, or `None`.
    pub fn get(&self, id: i32) -> Option<u32> {
        if id < 0 {
            return None;
        }
        let ordinal = self.slots.get(id as usize)?.to_native();
        (ordinal != DENSE_ABSENT).then_some(ordinal)
    }
}

// --- build side (dumper): owned tables -> indexes ---

pub(super) fn build_unique(map: BTreeMap<i32, u32>) -> KaniFstUniqueIndex {
    let mut slots = empty_slots(map.len());
    for (key, ordinal) in map {
        assert!(ordinal < SLOT_GROUP_BIT, "row ordinal does not fit an inline slot value");
        insert_slot(&mut slots, key as u32, ordinal);
    }
    KaniFstUniqueIndex { table: KaniFstSlots { slots } }
}

pub(super) fn build_keyed(map: BTreeMap<i32, Vec<u32>>) -> KaniFstKeyedIndex {
    let mut slots = empty_slots(map.len());
    let mut offsets: Vec<u32> = vec![0];
    let mut ordinals: Vec<u32> = Vec::new();
    for (key, list) in map {
        let value = slot_value_for(&list, &mut offsets, &mut ordinals);
        insert_slot(&mut slots, key as u32, value);
    }
    KaniFstKeyedIndex { table: KaniFstSlots { slots }, offsets, ordinals }
}

pub(super) fn build_text(map: BTreeMap<String, Vec<u32>>) -> KaniFstTextIndex {
    // BTreeMap iterates keys in ascending `str` order, fixing the
    // insertion (and so probe-chain) order of texts that share a
    // hash — the layout is deterministic. The key string itself is
    // dropped — it is recoverable from any row in the group.
    let mut slots = empty_slots(map.len());
    let mut offsets: Vec<u32> = vec![0];
    let mut ordinals: Vec<u32> = Vec::new();
    for (text, list) in map {
        let value = slot_value_for(&list, &mut offsets, &mut ordinals);
        insert_slot(&mut slots, kani_text_key_hash(&text), value);
    }
    KaniFstTextIndex { table: KaniFstSlots { slots }, offsets, ordinals }
}

pub(super) fn build_dense(pairs: &[(i32, u32)]) -> KaniFstDenseIndex {
    let max_id = pairs.iter().map(|(id, _)| *id).max().unwrap_or(-1);
    let len = if max_id >= 0 { max_id as usize + 1 } else { 0 };
    let mut slots = vec![DENSE_ABSENT; len];
    // Last row wins on a duplicate id (later inserts overwrite earlier).
    for &(id, ordinal) in pairs {
        if id >= 0 {
            slots[id as usize] = ordinal;
        }
    }
    KaniFstDenseIndex { slots }
}

