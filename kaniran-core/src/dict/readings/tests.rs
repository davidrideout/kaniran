mod get_original_text_once {
    use crate::dict::conj::make_conj_data;
    use crate::dict::readings::*;

    fn cd(pairs: &[(&str, &str)]) -> ConjData {
        make_conj_data(
            None,
            None,
            None,
            None,
            pairs
                .iter()
                .map(|(txt, src_txt)| (txt.to_string(), src_txt.to_string()))
                .collect(),
        )
    }

    /// Output order tracks src-map iteration order, not the input `texts`
    /// order — both two-text rows below collect `("たべる" "食べる")`
    /// regardless of how the texts are ordered.
    #[test]
    fn get_original_text_once_fixtures() {
        let cd1 = cd(&[
            ("たべます", "たべる"),
            ("喰べます", "喰べる"),
            ("食べます", "食べる"),
        ]);
        let cd2 = cd(&[
            ("たべない", "たべる"),
            ("喰べない", "喰べる"),
            ("食べない", "食べる"),
        ]);
        let cases: &[(&[ConjData], &[&str], &[&str])] = &[
            (std::slice::from_ref(&cd1), &["食べます"], &["食べる"]),
            (std::slice::from_ref(&cd1), &["たべます"], &["たべる"]),
            (
                std::slice::from_ref(&cd1),
                &["食べます", "たべます"],
                &["たべる", "食べる"],
            ),
            (
                std::slice::from_ref(&cd1),
                &["たべます", "食べます"],
                &["たべる", "食べる"],
            ),
            (std::slice::from_ref(&cd1), &["xyz"], &[]),
            (std::slice::from_ref(&cd1), &[], &[]),
            (
                std::slice::from_ref(&cd1),
                &["たべます", "喰べます", "食べます"],
                &["たべる", "喰べる", "食べる"],
            ),
            (
                &[cd1.clone(), cd2.clone()],
                &["食べます", "食べない"],
                &["食べる", "食べる"],
            ),
            (std::slice::from_ref(&cd2), &["食べない"], &["食べる"]),
            (&[], &["食べます"], &[]),
        ];
        for (conj_datas, texts, expected) in cases {
            let actual = get_original_text_once(conj_datas, texts);
            let actual_refs: Vec<&str> = actual.iter().map(String::as_str).collect();
            assert_eq!(actual_refs.as_slice(), *expected, "texts={texts:?}");
        }
    }
}

mod find_substring_words {
    use crate::dict::readings::*;
    // Each bucket is compared as a sorted `(seq, ord, common)` list: the
    // populating query has no ORDER BY, so the bucket order is not stable
    // and sorting both sides keeps the comparison order-independent. Run
    // with `cargo test -- --test-threads=1` per the DB-test convention.

    fn ctx_from_env() -> std::sync::Arc<KaniranContext> {
        crate::test_support::shared_ctx()
    }

    /// A key's bucket as a sorted `(seq, ord, common)` list. Both this
    /// and the expected literal are in seq order so the unordered SQL
    /// bucket can't make the comparison flake.
    fn rows_sorted(h: &SubstringHash, key: &str) -> Vec<(i32, i32, Option<i32>)> {
        let mut out: Vec<(i32, i32, Option<i32>)> =
            match h.get(key).unwrap_or_else(|| panic!("missing key {key:?}")) {
                FindWordRows::Kana(v) => v.iter().map(|r| (r.seq, r.ord, r.common)).collect(),
                FindWordRows::Kanji(v) => v.iter().map(|r| (r.seq, r.ord, r.common)).collect(),
            };
        out.sort();
        out
    }

    fn keys_sorted(h: &SubstringHash) -> Vec<String> {
        let mut ks: Vec<String> = h.keys().cloned().collect();
        ks.sort();
        ks
    }

    fn is_kana(h: &SubstringHash, key: &str) -> bool {
        matches!(h.get(key), Some(FindWordRows::Kana(_)))
    }

    // 'こ' and 'ね' buckets are each shared by two tests — one copy here.
    fn ko_rows() -> Vec<(i32, i32, Option<i32>)> {
        vec![
            (1264740, 0, Some(0)),
            (1267110, 0, None),
            (1307770, 0, Some(1)),
            (1504770, 1, None),
            (1531190, 1, None),
            (1659920, 0, None),
            (1956240, 0, Some(28)),
            (2065150, 1, None),
            (2087990, 0, None),
            (2153770, 0, Some(0)),
            (2215030, 0, None),
            (2230390, 0, None),
            (2577750, 0, None),
            (2788170, 0, None),
            (2842951, 0, None),
            (2844354, 0, None),
        ]
    }

    // The stable (base-seq) rows of the 'ね' bucket. The bucket also holds one
    // synthetic conjugated-entry row (asserted separately) whose seq renumbers
    // per build.
    fn ne_stable_rows() -> Vec<(i32, i32, Option<i32>)> {
        vec![
            (1290020, 0, Some(5)),
            (1307780, 0, Some(0)),
            (1642760, 0, Some(15)),
            (2029080, 0, Some(0)),
            (2836242, 0, None),
            (2841117, 3, None),
            (2859162, 0, Some(0)),
        ]
    }

    /// Split a sorted `(seq, ord, common)` bucket into its stable base-seq
    /// rows (pinned by seq) and the `(ord, common)` of its synthetic
    /// conjugated-entry rows, whose seqs renumber per build. Both stay sorted.
    fn stable_and_synthetic(
        rows: &[(i32, i32, Option<i32>)],
    ) -> (Vec<(i32, i32, Option<i32>)>, Vec<(i32, Option<i32>)>) {
        let min = crate::test_support::SYNTHETIC_SEQ_MIN;
        let stable: Vec<(i32, i32, Option<i32>)> =
            rows.iter().copied().filter(|(seq, _, _)| *seq < min).collect();
        let mut synthetic: Vec<(i32, Option<i32>)> = rows
            .iter()
            .filter(|(seq, _, _)| *seq >= min)
            .map(|(_, ord, common)| (*ord, *common))
            .collect();
        synthetic.sort();
        (stable, synthetic)
    }

    #[test]
    fn single_kanji_char_one_key() {
        // '猫' (no sticky): one kanji-classified key, two rows.
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "猫", &[]).unwrap();
        assert_eq!(keys_sorted(&h), vec!["猫".to_string()]);
        assert!(!is_kana(&h, "猫"), "'猫' should be kanji variant");
        assert_eq!(
            rows_sorted(&h, "猫"),
            vec![(1467640, 0, Some(7)), (2698030, 0, None)]
        );
    }

    /// Variants return identical maps — same keys, variants,
    /// bucket rows in the same order. Skips on
    /// stores without one (the probed path is then the only path).
    #[test]
    fn swept_equals_probed() {
        let ctx = ctx_from_env();
        let mut lens: Vec<u32> = Vec::new();
        if !ctx.store.kani_surface_prefix_lens("", &mut lens) {
            eprintln!("store has no surface-prefix FST — nothing to compare");
            return;
        }
        // Real corpus sentences; sticky both computed (find-sticky-positions
        // yields non-empty lists for the っ/ッ/ー sentences) and forced, to
        // exercise the sticky start/end filters.
        let sentences = [
            "私は魚を食べたい",
            "ちょっと待ってください",
            "東京タワーはどこにありますか",
            "彼は日本語を話すことができます",
            "体にいいから毎朝走っています",
        ];
        for sentence in sentences {
            let computed_sticky = crate::dict::scoring::score::find_sticky_positions(sentence);
            let forced_sticky: Vec<usize> = vec![1, 4];
            for sticky in [&computed_sticky, &forced_sticky] {
                let swept = crate::dict::readings::find_substring_words_prefix_walk(
                    &ctx,
                    sentence,
                    sticky,
                    Vec::new(),
                )
                .unwrap();
                let probed =
                    crate::dict::readings::find_substring_words_probed(&ctx, sentence, sticky)
                        .unwrap();
                assert_eq!(
                    keys_sorted(&swept),
                    keys_sorted(&probed),
                    "key sets diverge on {sentence:?} sticky {sticky:?}",
                );
                for key in keys_sorted(&probed) {
                    assert_eq!(
                        format!("{:?}", swept.get(&key)),
                        format!("{:?}", probed.get(&key)),
                        "bucket diverges for {key:?} on {sentence:?} sticky {sticky:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn mixed_kana_kanji_three_keys() {
        // '猫が': が (7 kana), 猫 (2 kanji), 猫が (empty, kanji-classified
        // — the mixed string contains a kanji).
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "猫が", &[]).unwrap();
        assert_eq!(
            keys_sorted(&h),
            vec!["が".to_string(), "猫".to_string(), "猫が".to_string()]
        );
        assert!(is_kana(&h, "が"), "'が' should be kana variant");
        assert_eq!(
            rows_sorted(&h, "が"),
            vec![
                (1197760, 0, Some(40)),
                (1202270, 1, None),
                (2028930, 0, Some(0)),
                (2220800, 0, None),
                (2224630, 0, None),
                (2232110, 0, None),
                (2834041, 0, None),
            ]
        );
        assert!(!is_kana(&h, "猫"), "'猫' should be kanji variant");
        assert_eq!(
            rows_sorted(&h, "猫"),
            vec![(1467640, 0, Some(7)), (2698030, 0, None)]
        );
        assert!(!is_kana(&h, "猫が"), "mixed substring classified non-kana");
        assert!(rows_sorted(&h, "猫が").is_empty());
    }

    #[test]
    fn sticky_end_blocks_substrings() {
        // '猫が' sticky=(1): every 1-char substring starts or ends at
        // pos 1, so only the length-2 key survives (empty bucket).
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "猫が", &[1]).unwrap();
        assert_eq!(keys_sorted(&h), vec!["猫が".to_string()]);
        assert!(rows_sorted(&h, "猫が").is_empty());
    }

    #[test]
    fn sticky_start_and_end_block() {
        // 'ねこが' sticky=(0 3): start=0 and end=3 blocked, so only 'こ'
        // (start=1, end=2) survives.
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "ねこが", &[0, 3]).unwrap();
        assert_eq!(keys_sorted(&h), vec!["こ".to_string()]);
        assert_eq!(rows_sorted(&h, "こ"), ko_rows());
    }

    #[test]
    fn sticky_interior_blocks_boundary_only() {
        // 'ねこが' sticky=(2): ね (8), こが (6), ねこが (empty). start=2
        // and end=2 are both blocked.
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "ねこが", &[2]).unwrap();
        assert_eq!(
            keys_sorted(&h),
            vec!["こが".to_string(), "ね".to_string(), "ねこが".to_string()]
        );
        // こが: two stable base-seq rows plus four synthetic conjugated-entry
        // rows, all (ord 0, common None).
        let (koga_stable, koga_synth) = stable_and_synthetic(&rows_sorted(&h, "こが"));
        assert_eq!(koga_stable, vec![(1265180, 0, None), (1265190, 0, None)]);
        assert_eq!(koga_synth, vec![(0, None), (0, None), (0, None), (0, None)]);
        let (ne_stable, ne_synth) = stable_and_synthetic(&rows_sorted(&h, "ね"));
        assert_eq!(ne_stable, ne_stable_rows());
        assert_eq!(ne_synth, vec![(0, None)]);
        assert!(rows_sorted(&h, "ねこが").is_empty());
    }

    #[test]
    fn empty_string_empty_hash() {
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "", &[]).unwrap();
        assert!(h.is_empty());
    }

    #[test]
    fn ascii_unknown_pre_seeds_empty_entry() {
        // 'x': one kanji-classified key, empty bucket — the pre-seeded
        // empty entry survives the no-row query.
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "x", &[]).unwrap();
        assert_eq!(keys_sorted(&h), vec!["x".to_string()]);
        assert!(
            !is_kana(&h, "x"),
            "'x' classified kanji (not in kana char set)"
        );
        assert!(rows_sorted(&h, "x").is_empty());
    }

    #[test]
    fn full_kana_three_keys() {
        // 'ねこ': こ (16), ね (8), ねこ (1).
        let ctx = ctx_from_env();
        let h = find_substring_words(&ctx, "ねこ", &[]).unwrap();
        assert_eq!(
            keys_sorted(&h),
            vec!["こ".to_string(), "ね".to_string(), "ねこ".to_string()]
        );
        assert_eq!(rows_sorted(&h, "こ"), ko_rows());
        let (ne_stable, ne_synth) = stable_and_synthetic(&rows_sorted(&h, "ね"));
        assert_eq!(ne_stable, ne_stable_rows());
        assert_eq!(ne_synth, vec![(0, None)]);
        assert_eq!(rows_sorted(&h, "ねこ"), vec![(1467640, 0, Some(7))]);
    }

    /// A multi-row bucket must be the reverse of the database's fetch
    /// order. Compared unsorted, unlike the other tests here — that's the
    /// point. The expected order is derived from the same query the
    /// populator runs, so it pins the reversal rather than hard-coded seqs.
    #[cfg(feature = "postgres")]
    #[test]
    fn bucket_is_reverse_of_fetch_order() {
        let ctx = ctx_from_env();
        let keys = vec!["行って".to_string()];
        let fetch: Vec<i32> = tokio::runtime::Runtime::new()
            .expect("tokio runtime")
            .block_on(
                sqlx::query_scalar("SELECT seq FROM kanji_text WHERE text = ANY($1)")
                    .bind(&keys)
                    .fetch_all(ctx.pool.as_ref().expect("postgres pool")),
            )
            .unwrap();
        assert!(fetch.len() > 1, "test needs a multi-row bucket");
        let h = find_substring_words(&ctx, "行って", &[]).unwrap();
        let bucket: Vec<i32> = match h.get("行って").unwrap() {
            FindWordRows::Kanji(v) => v.iter().map(|r| r.seq).collect(),
            FindWordRows::Kana(v) => v.iter().map(|r| r.seq).collect(),
        };
        let mut expected = fetch;
        expected.reverse();
        assert_eq!(bucket, expected, "bucket must be reverse of fetch order");
    }
}

mod find_words_seqs {
    use crate::dict::readings::*;

    fn ctx() -> std::sync::Arc<KaniranContext> {
        crate::test_support::shared_ctx()
    }

    fn describe(word: &KaniWordDispatchEnum) -> (&'static str, i32, &str) {
        match word {
            KaniWordDispatchEnum::Kanji(k) => ("kanji", k.seq, k.text.as_ref()),
            KaniWordDispatchEnum::Kana(k) => ("kana", k.seq, k.text.as_ref()),
            _ => panic!("find_words_seqs must only return kanji-text / kana-text"),
        }
    }

    /// Each case returns one row: a kanji word lands in the kanji
    /// partition, a kana word in the kana partition.
    #[test]
    fn single_row_fixtures() {
        let ctx = ctx();
        let cases: &[(&[&str], &[i32], (&str, i32, &str))] = &[
            (&["食べる"], &[1358280], ("kanji", 1358280, "食べる")),
            (&["たべる"], &[1358280], ("kana", 1358280, "たべる")),
            (&["見る"], &[1259290], ("kanji", 1259290, "見る")),
        ];
        for (words, seqs, expected) in cases {
            let result = find_words_seqs(&ctx, words, seqs).unwrap();
            assert_eq!(result.len(), 1, "words={words:?}");
            assert_eq!(describe(&result[0]), *expected, "words={words:?}");
        }
    }

    /// A kana word against six seqs returns one kana-text row per matching seq.
    #[test]
    fn kana_multi_seq() {
        let ctx = ctx();
        // The sixth seq is a synthetic conjugated-entry seq (>= 10,000,000)
        // whose kana spelling is みる. Synthetic seqs renumber per build, so
        // resolve it from its stable surface rather than pinning the number.
        let synthetic = crate::test_support::conj_entry_seq("みる");
        let mut seqs = [1213770, 1259290, 1365450, 1772790, 2255060, synthetic];
        let result = find_words_seqs(&ctx, &["みる"], &seqs).unwrap();
        assert_eq!(result.len(), 6);
        let mut got: Vec<i32> = result
            .iter()
            .map(|word| {
                let (kind, seq, text) = describe(word);
                assert_eq!((kind, text), ("kana", "みる"));
                seq
            })
            .collect();
        got.sort_unstable();
        seqs.sort_unstable();
        assert_eq!(got, seqs);
    }

    /// A kanji and a kana word return the kanji row first, then the kana
    /// row — both partitions non-empty.
    #[test]
    fn mixed_two_words() {
        let ctx = ctx();
        let result = find_words_seqs(&ctx, &["食べる", "たべる"], &[1358280])

            .unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(describe(&result[0]), ("kanji", 1358280, "食べる"));
        assert_eq!(describe(&result[1]), ("kana", 1358280, "たべる"));
    }

    /// All kanji rows precede all kana rows; order within each partition
    /// is the database's.
    #[test]
    fn mixed_partition() {
        let ctx = ctx();
        let result = find_words_seqs(&ctx, &["見る", "みる", "食べる"], &[1259290, 1358280])

            .unwrap();
        assert_eq!(result.len(), 3);
        let kana_start = result
            .iter()
            .position(|word| matches!(word, KaniWordDispatchEnum::Kana(_)))
            .unwrap();
        assert!(result[..kana_start]
            .iter()
            .all(|word| matches!(word, KaniWordDispatchEnum::Kanji(_))));
        assert!(result[kana_start..]
            .iter()
            .all(|word| matches!(word, KaniWordDispatchEnum::Kana(_))));
        let mut got: Vec<(&str, i32, &str)> = result.iter().map(describe).collect();
        got.sort_unstable();
        let mut expected = vec![
            ("kanji", 1259290, "見る"),
            ("kanji", 1358280, "食べる"),
            ("kana", 1259290, "みる"),
        ];
        expected.sort_unstable();
        assert_eq!(got, expected);
    }

    /// The word matches a row but no row carries the requested seq, so the
    /// seq filter empties the result.
    #[test]
    fn no_match_seq() {
        let ctx = ctx();
        let result = find_words_seqs(&ctx, &["食べる"], &[9999999])

            .unwrap();
        assert!(result.is_empty());
    }

    /// Empty `words` skips every query and returns nothing.
    #[test]
    fn empty_words() {
        let ctx = ctx();
        let result = find_words_seqs(&ctx, &[], &[1358280]).unwrap();
        assert!(result.is_empty());
    }
}

mod word_readings {
    use crate::dict::readings::*;

    fn ctx_from_env() -> std::sync::Arc<KaniranContext> {
        crate::test_support::shared_ctx()
    }

    #[test]
    fn word_readings_fixtures() {
        let ctx = ctx_from_env();
        // (word, readings, romanizations). Cases cover:
        // - kana branch (word is itself in kana-text): word returned verbatim;
        // - kanji branch (ORDER BY id over the kana spellings): single & multi;
        // - katakana kana-branch input; macron long vowels; empty-on-both.
        let cases: &[(&str, &[&str], &[&str])] = &[
            // kanji branch, multiple kana readings ordered by id.
            (
                "猫",
                &["ねこ", "ネコ", "ねこま"],
                &["neko", "neko", "nekoma"],
            ),
            // kana branch — word is in kana-text, returned as-is.
            ("ねこ", &["ねこ"], &["neko"]),
            // kana branch, katakana surface form (long-vowel bar).
            ("コーヒー", &["コーヒー"], &["kohi"]),
            // kana branch, hiragana with macron long vowel.
            ("ありがとう", &["ありがとう"], &["arigatō"]),
            // kanji branch, single reading.
            ("図書館", &["としょかん"], &["toshokan"]),
            ("東京", &["とうきょう"], &["tōkyō"]),
            ("牛乳", &["ぎゅうにゅう"], &["gyūnyū"]),
            // mixed kanji+kana surface; not in kana-text, one kanji reading.
            ("食べる", &["たべる"], &["taberu"]),
            // not present in either table → empty kanji-seq → empty IN set.
            ("ヌルポポポ", &[], &[]),
        ];
        for (word, exp_readings, exp_rom) in cases {
            let (readings, romanizations) = word_readings(&ctx, word).unwrap();
            assert_eq!(&readings, exp_readings, "readings for {word}");
            assert_eq!(&romanizations, exp_rom, "romanizations for {word}");
        }
    }
}
