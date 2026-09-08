use std::collections::BTreeMap;

use super::index::*;
use super::prefix_walk::*;
use super::surface::*;


/// Build → serialize → archived-probe round trip of the three slot
/// table kinds against their BTreeMap sources, at full 0.7 load so
/// linear-probe chains and wrap-around are exercised. Keys are
/// spread multiplicatively (not sequential) to stress home-slot
/// collisions.
#[test]
fn slot_tables_round_trip() {
    let key_count = 10_000usize;

    // keyed: key i*2654435761 (wrapped positive) holds 1 + i%4 ordinals.
    let mut keyed_map: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    let mut unique_map: BTreeMap<i32, u32> = BTreeMap::new();
    let mut next_ordinal: u32 = 0;
    for index in 0..key_count {
        let key = ((index as u32).wrapping_mul(2_654_435_761) >> 1) as i32;
        let list: Vec<u32> = (0..=(index % 4) as u32)
            .map(|offset| next_ordinal + offset)
            .collect();
        next_ordinal += list.len() as u32;
        keyed_map.insert(key, list);
        unique_map.insert(key, index as u32);
    }
    let keyed_source = keyed_map.clone();
    let unique_source = unique_map.clone();

    // text: group "t{i}" holds rows whose text is "t{i}".
    let mut text_map: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut row_texts: Vec<String> = Vec::new();
    for index in 0..2_000usize {
        let text = format!("t{index}");
        let rows: Vec<u32> = (0..=(index % 2) as u32)
            .map(|_| {
                row_texts.push(text.clone());
                (row_texts.len() - 1) as u32
            })
            .collect();
        text_map.insert(text, rows);
    }
    let text_source = text_map.clone();
    let row_texts: &'static [String] = Box::leak(row_texts.into_boxed_slice());

    #[derive(rkyv::Archive, rkyv::Serialize)]
    struct Tables {
        keyed: KaniFstKeyedIndex,
        unique: KaniFstUniqueIndex,
        text: KaniFstTextIndex,
    }
    let tables = Tables {
        keyed: build_keyed(keyed_map),
        unique: build_unique(unique_map),
        text: build_text(text_map),
    };
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&tables).expect("serialize");
    let archived =
        rkyv::access::<ArchivedTables, rkyv::rancor::Error>(&bytes).expect("validate");

    for (key, expected) in &keyed_source {
        let got: Vec<usize> = archived
            .keyed
            .get(*key)
            .expect("keyed key present")
            .iter()
            .collect();
        let expected: Vec<usize> =
            expected.iter().map(|ordinal| *ordinal as usize).collect();
        assert_eq!(got, expected, "keyed ordinals for key {key}");
        assert!(archived.keyed.contains_key(*key));
    }
    for (key, expected) in &unique_source {
        assert_eq!(archived.unique.get(*key), Some(*expected), "unique key {key}");
    }
    for (text, expected) in &text_source {
        let got: Vec<usize> = archived
            .text
            .get(text, |ordinal| row_texts[ordinal].as_str())
            .expect("text key present")
            .iter()
            .collect();
        let expected: Vec<usize> =
            expected.iter().map(|ordinal| *ordinal as usize).collect();
        assert_eq!(got, expected, "text ordinals for {text}");
    }

    // Missing keys end their probe chains at an empty slot.
    for index in 0..1_000i32 {
        let missing = -1 - index;
        assert!(archived.keyed.get(missing).is_none());
        assert!(!archived.keyed.contains_key(missing));
        assert!(archived.unique.get(missing).is_none());
    }
    assert!(archived
        .text
        .get("missing", |ordinal| row_texts[ordinal].as_str())
        .is_none());

    // Empty (Default) tables answer None rather than probing.
    let empty = Tables {
        keyed: KaniFstKeyedIndex::default(),
        unique: KaniFstUniqueIndex::default(),
        text: KaniFstTextIndex::default(),
    };
    let empty_bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&empty).expect("serialize");
    let empty_archived =
        rkyv::access::<ArchivedTables, rkyv::rancor::Error>(&empty_bytes).expect("validate");
    assert!(empty_archived.keyed.get(0).is_none());
    assert!(empty_archived.unique.get(0).is_none());
    assert!(empty_archived
        .text
        .get("t0", |ordinal| row_texts[ordinal].as_str())
        .is_none());
}

/// Constant-metadata input for the surface-table tests.
fn surface_input(
    seq: i32,
    text: &'static str,
    ord: i32,
    ctid: u32,
) -> KaniFstSurfaceRowInput<'static> {
    KaniFstSurfaceRowInput {
        seq,
        text,
        ord,
        conjugate_p: false,
        common: None,
        common_tags: "",
        nokanji: false,
        best_paired: None,
        ctid,
    }
}

/// Build → serialize → archived-probe round trip of a surface
/// table: rank runs, by-seq window, id renumbering, overrides,
/// and front-coded decode across multiple blocks. Rows are real
/// conjugated forms of 食べる (seq 1358280 → derived 10000001…)
/// plus filler forms to cross a block boundary.
#[test]
fn surface_table_round_trip() {
    // Filler texts to push the distinct count past one front-coded
    // block; leaked so inputs can borrow with 'static.
    let filler: &'static [String] = Box::leak(
        (0..40)
            .map(|index| format!("たべさせられ{index:02}"))
            .collect::<Vec<String>>()
            .into_boxed_slice(),
    );
    let mut rows: Vec<KaniFstSurfaceRowInput<'static>> = vec![
        // Below the dense derived-seq cluster (the なり 2611370
        // case) — must land in the spill array.
        surface_input(2611370, "なり", 0, 2),
        // Shared text across two seqs — run must keep ctid order.
        surface_input(10000002, "食べた", 0, 5),
        surface_input(10000001, "食べた", 1, 9),
        surface_input(10000001, "食べました", 0, 12),
        // Override row: deviating metadata reconstructs verbatim.
        KaniFstSurfaceRowInput {
            seq: 10000003,
            text: "走りました",
            ord: 2,
            conjugate_p: true,
            common: Some(12),
            common_tags: "[spec1]",
            nokanji: true,
            best_paired: Some("走りました"),
            ctid: 20,
        },
    ];
    for (index, text) in filler.iter().enumerate() {
        rows.push(surface_input(10000005 + index as i32, text, 0, 30 + index as u32));
    }
    let table = KaniFstSurfaceTable::build(&rows, 3_329_665, "kana_text");

    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&table).expect("serialize");
    let archived = rkyv::access::<ArchivedKaniFstSurfaceTable, rkyv::rancor::Error>(&bytes)
        .expect("validate");
    let map = fst::Map::new(archived.fst_bytes.as_slice()).expect("fst reopens");

    assert_eq!(archived.deriv_count(), rows.len());
    assert_eq!(map.len() as u32, archived.texts.text_count.to_native());

    // by text: 食べた names two derivs, ctid order (5 then 9),
    // seq/ord/ids reconstructing from the packed word.
    let rank = map.get("食べた").expect("食べた is a key") as u32;
    let (start, end) = archived.run_bounds(rank);
    let run: Vec<(i32, u32, i32)> = (start..end)
        .map(|ordinal| {
            let deriv = &archived.derivs[ordinal as usize];
            let packed = KaniFstSurfacePacked(deriv.packed.to_native());
            assert_eq!(packed.rank(), rank);
            (deriv.seq.to_native(), deriv.ctid.to_native(), packed.ord())
        })
        .collect();
    assert_eq!(run, vec![(10000002, 5, 0), (10000001, 9, 1)]);
    assert_eq!(archived.texts.text_of_rank(rank), "食べた");

    // by seq: 10000001 has two rows in ctid order (9, 12) across
    // two different texts.
    let ordinals: Vec<usize> = archived.by_seq.get(10000001).expect("seq present").iter().collect();
    let ctids: Vec<u32> = ordinals
        .iter()
        .map(|&ordinal| archived.derivs[ordinal].ctid.to_native())
        .collect();
    assert_eq!(ctids, vec![9, 12]);
    assert!(archived.by_seq.get(10000004).is_none(), "window gap answers None");
    assert!(archived.by_seq.get(9_999_999).is_none(), "below window answers None");

    // Spill outlier below the dense window resolves; its
    // neighbours miss the spill binary search.
    let spill_ordinals: Vec<usize> =
        archived.by_seq.get(2611370).expect("spill seq present").iter().collect();
    assert_eq!(spill_ordinals.len(), 1);
    assert_eq!(archived.derivs[spill_ordinals[0]].ctid.to_native(), 2);
    assert_eq!(archived.texts.text_of_rank(
        KaniFstSurfacePacked(archived.derivs[spill_ordinals[0]].packed.to_native()).rank(),
    ), "なり");
    assert!(archived.by_seq.get(2611369).is_none());
    assert!(archived.by_seq.get(2611371).is_none());

    // id renumbering: ordinal 0 serves synth_id_base, out-of-range
    // ids answer None.
    assert_eq!(archived.synth_id_of(0), 3_329_665);
    assert_eq!(archived.ordinal_of_id(3_329_665), Some(0));
    assert_eq!(
        archived.ordinal_of_id(3_329_665 + rows.len() as i32 - 1),
        Some(rows.len() as u32 - 1),
    );
    assert!(archived.ordinal_of_id(3_329_664).is_none());
    assert!(archived.ordinal_of_id(3_329_665 + rows.len() as i32).is_none());

    // Override resolution through the archived accessors.
    let override_rank = map.get("走りました").expect("override text") as u32;
    let (override_start, _) = archived.run_bounds(override_rank);
    let override_deriv = &archived.derivs[override_start as usize];
    let packed = KaniFstSurfacePacked(override_deriv.packed.to_native());
    assert!(packed.has_override() && packed.conjugate_p());
    let row_override = archived.override_of(override_start).expect("override row");
    assert_eq!(row_override.common.as_ref().map(|value| *value), Some(12));
    assert_eq!(row_override.common_tags.as_str(), "[spec1]");
    assert!(row_override.nokanji);
    assert_eq!(
        row_override.best_paired.as_ref().map(|value| value.as_str()),
        Some("走りました"),
    );
    // Constant rows carry no override entry.
    assert!(archived.override_of(start).is_none());

    // Every text round-trips: for_each agrees with per-rank decode
    // and with the FST (multi-block coverage: 44 texts, 3 blocks).
    let mut visited = 0u32;
    archived.texts.for_each(|rank, text| {
        assert_eq!(archived.texts.text_of_rank(rank), text);
        assert_eq!(map.get(text.as_bytes()), Some(u64::from(rank)));
        visited += 1;
    });
    assert_eq!(visited, archived.texts.text_count.to_native());
}

/// An empty surface table (a --limit smoke dump with no synthetic
/// rows) serializes and answers every lookup with None/empty.
#[test]
fn surface_table_empty() {
    let table = KaniFstSurfaceTable::build(&[], 1, "kana_text");
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&table).expect("serialize");
    let archived = rkyv::access::<ArchivedKaniFstSurfaceTable, rkyv::rancor::Error>(&bytes)
        .expect("validate");
    let map = fst::Map::new(archived.fst_bytes.as_slice()).expect("empty fst reopens");
    assert_eq!(map.len(), 0);
    assert_eq!(archived.deriv_count(), 0);
    assert!(archived.by_seq.get(10000001).is_none());
    assert!(archived.ordinal_of_id(1).is_none());
}

/// The walk emits exactly the set keys that prefix the query
/// suffix, as ascending byte lengths — surface texts from 食べたい
/// (Tatoeba 「私は魚を食べたい」), including a shared-prefix chain
/// and a key longer than the suffix (must not emit).
#[test]
fn fst_prefix_walk() {
    let mut keys: Vec<&str> = vec![
        "食", "食べ", "食べた", "食べたい", "食べたいです", "食べる", "魚", "たい",
    ];
    keys.sort_unstable();
    let bytes = kani_build_surface_prefix_fst(keys.iter().copied());
    let set = fst::Set::new(bytes).expect("just-built surface-prefix fst reopens");

    let mut lens: Vec<u32> = Vec::new();
    kani_fst_prefix_lens(&set, "食べたい魚", &mut lens);
    // 食(3) 食べ(6) 食べた(9) 食べたい(12); 食べたいです is longer
    // than the suffix, 魚/たい do not start it.
    assert_eq!(lens, vec![3, 6, 9, 12]);

    lens.clear();
    kani_fst_prefix_lens(&set, "魚を食べたい", &mut lens);
    assert_eq!(lens, vec![3]);

    // Dead-end on the first byte: no key starts with を.
    lens.clear();
    kani_fst_prefix_lens(&set, "を食べたい", &mut lens);
    assert!(lens.is_empty());

    // Empty suffix (the capability probe) emits nothing.
    lens.clear();
    kani_fst_prefix_lens(&set, "", &mut lens);
    assert!(lens.is_empty());
}
