mod calc_score {
    use crate::dict::dao::KanaText;
    use crate::dict::readings::{find_word, FindWordRows};
    use crate::dict::scoring::calc_score::*;
    use crate::dict::scoring::score::KaniSplitInfo;
    use crate::dict::text_classes::CompoundText;

    fn ctx_from_env() -> std::sync::Arc<KaniranContext> {
        crate::test_support::shared_ctx()
    }

    fn first_word_for(ctx: &KaniranContext, s: &str) -> KaniWordDispatchEnum {
        match find_word(ctx, s, false).unwrap().into_owned() {
            FindWordRows::Kana(mut v) => KaniWordDispatchEnum::Kana(v.remove(0)),
            FindWordRows::Kanji(mut v) => KaniWordDispatchEnum::Kanji(v.remove(0)),
        }
    }

    /// Build a synthetic conjugated-form kana word from its stable surface text
    /// and the stable base seq it derives from. A surface can belong to several
    /// synthetic entries (the same spelling reached from different base verbs),
    /// so the base seq selects the intended one. The conjugated-entry seq and
    /// the conjugation ids both renumber on every loader build, so resolve them
    /// at runtime; the surface and base seq are stable. Fetches the real row
    /// (real id/ord/common) and tags it the way the engine tags a derived row:
    /// `state.conjugations = Ids(...)`. Returns the word plus the resolved seq
    /// and conj ids so callers can assert against them.
    fn synthetic_conj_word(
        ctx: &KaniranContext,
        surface: &str,
        base_seq: i32,
    ) -> (KaniWordDispatchEnum, i32, Vec<i32>) {
        let seq = crate::test_support::conj_entry_seqs(surface)
            .into_iter()
            .find(|&seq| crate::test_support::resolve_base_seqs(seq).contains(&base_seq))
            .unwrap_or_else(|| {
                panic!("no synthetic {surface:?} entry deriving from base {base_seq}")
            });
        let conj_ids: Vec<i32> = ctx
            .store
            .conjs_by_seq_and_from(seq, base_seq)
            .unwrap()
            .iter()
            .map(|conj| conj.id)
            .collect();
        let mut row: KanaText = ctx
            .store
            .kana_texts_by_seq_and_text(seq, surface)
            .unwrap()
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no kana_text row for synthetic {surface:?} (seq {seq})"));
        row.state.conjugations = Some(WordConjugations::Ids(conj_ids.clone()));
        (KaniWordDispatchEnum::Kana(row), seq, conj_ids)
    }

    /// Build a root (dictionary-form) kana word from its stable base `seq` and
    /// surface. Base seqs are JMdict ent_seqs and stable across builds; only the
    /// runtime `state.conjugations = Root` tag is added.
    fn root_kana_word(ctx: &KaniranContext, seq: i32, surface: &str) -> KaniWordDispatchEnum {
        let mut row: KanaText = ctx
            .store
            .kana_texts_by_seq_and_text(seq, surface)
            .unwrap()
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no kana_text row for {surface:?} (seq {seq})"));
        row.state.conjugations = Some(WordConjugations::Root);
        KaniWordDispatchEnum::Kana(row)
    }

    /// Fetch a specific kana_text row by (seq, text) — deterministic
    /// alternative to `first_word_for` when find-word's row order
    /// (no upstream ORDER BY) would make a test flaky.
    #[cfg(feature = "postgres")]
    fn kana_by_seq_text(ctx: &KaniranContext, seq: i32, text: &str) -> KaniWordDispatchEnum {
        let rows: Vec<crate::dict::dao::KanaText> = tokio::runtime::Runtime::new()
            .expect("tokio runtime")
            .block_on(
                sqlx::query_as(
                    "SELECT * FROM kana_text WHERE seq = $1 AND text = $2 ORDER BY id LIMIT 1",
                )
                .bind(seq)
                .bind(text)
                .fetch_all(ctx.pool.as_ref().expect("postgres pool")),
            )
            .expect("query");
        KaniWordDispatchEnum::Kana(rows.into_iter().next().expect("row exists"))
    }

    /// Baseline score for the common noun ねこ.
    #[test]
    fn nekko_baseline() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "ねこ");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        assert_eq!(score, 16);
        let info = info.unwrap();
        assert_eq!(info.posi, vec!["n".to_string()]);
        assert_eq!(info.seq_set, vec![1467640]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(7));
        assert_eq!(info.score_info.prop_score, 4);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (false, false, true, false));
    }

    /// The particle の scored in non-final position.
    #[test]
    fn no_particle_non_final() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "の");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        // Postgres scores の at 11; the rkyv archive's slightly different sense
        // set drives prop_score (and so the total) down to 6. Tolerate that
        // content drift rather than pin the Postgres-only number.
        crate::test_support::assert_approx_equal(score, 11, 5);
        let info = info.unwrap();
        assert_eq!(info.posi, vec!["prt".to_string()]);
        assert_eq!(info.seq_set, vec![1469800]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(0));
        crate::test_support::assert_approx_equal(info.score_info.prop_score, 11, 5);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        // Skip the primary flag (kpcl.1): the archive ranks の's entries
        // differently than the DB, so primary drifts; the other bits are stable.
        let (is_kanji, _primary, is_common, is_long) = info.kpcl;
        assert_eq!((is_kanji, is_common, is_long), (false, true, false));
    }

    /// The particle の in final position gets the final-particle bonus.
    #[test]
    fn no_particle_final_branch_bonus() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "の");
        let (score, info) = calc_score(&ctx, &w, true, None, None, &[]).unwrap();
        // Postgres scores final-position の at 16; the rkyv archive yields 6,
        // the same sense-set drift as the non-final case (here magnified by the
        // final-particle bonus, so the gap is 10).
        crate::test_support::assert_approx_equal(score, 16, 10);
        let info = info.unwrap();
        assert_eq!(info.posi, vec!["prt".to_string()]);
        assert_eq!(info.seq_set, vec![1469800]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(0));
        crate::test_support::assert_approx_equal(info.score_info.prop_score, 16, 10);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        // Skip the primary flag (kpcl.1): the archive ranks の's entries
        // differently than the DB, so primary drifts; the other bits are stable.
        let (is_kanji, _primary, is_common, is_long) = info.kpcl;
        assert_eq!((is_kanji, is_common, is_long), (false, true, false));
    }

    /// An uncommon noun reading of は (common rank absent).
    #[test]
    fn ha_n_uncommon() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "は");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        assert_eq!(score, 1);
        let info = info.unwrap();
        assert_eq!(info.posi, vec!["n".to_string()]);
        assert_eq!(info.seq_set, vec![1171680]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, None);
        assert_eq!(info.score_info.prop_score, 1);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (false, false, false, false));
    }

    /// The copula reading of だ (seq 2089020). Uses the explicit-seq
    /// helper because looking up だ returns 6 candidates in undefined
    /// order, which would otherwise alternate between the noun reading and
    /// the copula. Exercises the copula branch and the common=0 arm of the
    /// common-bonus cascade.
    #[cfg(feature = "postgres")]
    #[test]
    fn da_copula_cop_da_p_branch() {
        let ctx = ctx_from_env();
        let w = kana_by_seq_text(&ctx, 2089020, "だ");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        assert_eq!(score, 16);
        let info = info.unwrap();
        let mut posi_sorted = info.posi.clone();
        posi_sorted.sort();
        assert_eq!(
            posi_sorted,
            vec!["aux-v".to_string(), "cop".to_string(), "cop-da".to_string()]
        );
        assert_eq!(info.seq_set, vec![2089020]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(0));
        assert_eq!(info.score_info.prop_score, 16);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (false, true, true, false));

        // :final t produces the same value — particle_p is false (no "prt" in posi),
        // so the final-particle bonus block is skipped.
        let (score, _) = calc_score(&ctx, &w, true, None, None, &[]).unwrap();
        assert_eq!(score, 16);
    }

    /// The root verb 食べる.
    #[test]
    fn taberu_root_verb() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "食べる");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        assert_eq!(score, 504);
        let info = info.unwrap();
        let mut p = info.posi.clone();
        p.sort();
        assert_eq!(p, vec!["v1".to_string(), "vt".to_string()]);
        assert_eq!(info.seq_set, vec![1358280]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(25));
        assert_eq!(info.score_info.prop_score, 21);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (true, true, true, true));
    }

    /// A kanji-break only adjusts the outer score; it does not mutate any
    /// field of `info`, so every non-score-info field matches
    /// [`taberu_root_verb`].
    #[test]
    fn taberu_with_kanji_break() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "食べる");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[0]).unwrap();
        assert_eq!(score, 252);
        let info = info.unwrap();
        let mut p = info.posi.clone();
        p.sort();
        assert_eq!(p, vec!["v1".to_string(), "vt".to_string()]);
        assert_eq!(info.seq_set, vec![1358280]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(25));
        assert_eq!(info.score_info.prop_score, 21);
        assert_eq!(info.score_info.kanji_break, vec![0]);
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (true, true, true, true));
    }

    /// A long interjection (ありがとう).
    #[test]
    fn arigatou_interjection_long() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "ありがとう");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        assert_eq!(score, 525);
        let info = info.unwrap();
        assert_eq!(info.posi, vec!["int".to_string()]);
        assert_eq!(info.seq_set, vec![1586820]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(0));
        assert_eq!(info.score_info.prop_score, 21);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (false, true, true, true));
    }

    /// A long katakana noun (コンピューター).
    #[test]
    fn computer_katakana_path() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "コンピューター");
        let (score, info) = calc_score(&ctx, &w, false, None, None, &[]).unwrap();
        assert_eq!(score, 440);
        let info = info.unwrap();
        assert_eq!(info.posi, vec!["n".to_string()]);
        assert_eq!(info.seq_set, vec![1053350]);
        assert!(info.conj.is_empty());
        assert_eq!(info.common, Some(0));
        assert_eq!(info.score_info.prop_score, 11);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        // kpcl: katakana-p=T, primary-p=NIL, common-p=T, long-p=T
        assert_eq!(info.kpcl, (true, false, true, true));
    }

    /// How the use-length bonus scales the score for ねこ at lengths 5, 3,
    /// and 2 (only the score and length bonus change).
    #[test]
    fn neko_use_length_variations() {
        let ctx = ctx_from_env();
        let w = first_word_for(&ctx, "ねこ");

        // Helper to assert every field other than score / use_length_bonus,
        // which are the only quantities that change with use_length.
        let assert_neko_baseline = |info: &KaniSegmentInfo| {
            assert_eq!(info.posi, vec!["n".to_string()]);
            assert_eq!(info.seq_set, vec![1467640]);
            assert!(info.conj.is_empty());
            assert_eq!(info.common, Some(7));
            assert_eq!(info.score_info.prop_score, 4);
            assert!(info.score_info.kanji_break.is_empty());
            assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
            assert_eq!(info.kpcl, (false, false, true, false));
        };

        let (score, info) = calc_score(&ctx, &w, false, Some(5), None, &[])
            
            .unwrap();
        assert_eq!(score, 80);
        let info = info.unwrap();
        assert_neko_baseline(&info);
        assert_eq!(info.score_info.use_length_bonus, 64);

        let (score, info) = calc_score(&ctx, &w, false, Some(3), None, &[])
            
            .unwrap();
        assert_eq!(score, 32);
        let info = info.unwrap();
        assert_neko_baseline(&info);
        assert_eq!(info.score_info.use_length_bonus, 16);

        let (score, info) = calc_score(&ctx, &w, false, Some(2), None, &[])
            
            .unwrap();
        assert_eq!(score, 16);
        let info = info.unwrap();
        assert_neko_baseline(&info);
        assert_eq!(info.score_info.use_length_bonus, 0);
    }

    // A compound-text whose inner score falls on a skip-path returns 0,
    // but the result must still carry a partial info that holds only the
    // conjugation data — not an absent info.

    /// Compound `れちゃう` with no score-base (falls back to its primary).
    /// The last word ちゃう has no conjugation data on the real DB, so the
    /// synthesized info carries an empty conj list.
    #[test]
    fn compound_skipword_partial_info_conj_null() {
        let ctx = ctx_from_env();

        // れて is a synthetic te-form entry of the auxiliary れる (base 2568000;
        // seq/conj ids renumber per build); ちゃう (seq 2013800) is a stable
        // JMdict auxiliary entry.
        let (primary, _re_te_seq, _re_te_conj_ids) = synthetic_conj_word(&ctx, "れて", 2568000);
        let tail = root_kana_word(&ctx, 2013800, "ちゃう");
        let compound = CompoundText {
            text: "れちゃう".into(),
            kana: "れちゃう".into(),
            primary: Box::new(primary.clone()),
            words: vec![primary, tail],
            score_base: None,
            score_mod: ScoreMod::Single(5),
        };
        let word = KaniWordDispatchEnum::Compound(compound);

        let (score, info) = calc_score(&ctx, &word, false, None, None, &[])
            
            .unwrap();
        assert_eq!(score, 0);
        let info = info.expect(
            "compound + skip-word inner must synthesize partial info \
             (mirrors upstream `(setf (getf nil :conj) X)`)",
        );
        assert!(
            info.conj.is_empty(),
            "info.conj: expected empty (last word ちゃう :ROOT has no conj-data); got {:?}",
            info.conj,
        );
        // The other five fields default to zero/empty — only the
        // conjugation field is synthesized.
        assert!(info.posi.is_empty(), "info.posi: {:?}", info.posi);
        assert!(info.seq_set.is_empty(), "info.seq_set: {:?}", info.seq_set);
        assert_eq!(info.common, None);
        assert_eq!(info.score_info.prop_score, 0);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (false, false, false, false));
    }

    /// Compound `られなくなりました` with no score-base. Its last word
    /// なりました does have conjugation data (from なる), so the
    /// synthesized info carries a single conj-data entry.
    #[test]
    fn compound_skipword_partial_info_conj_non_null() {
        let ctx = ctx_from_env();

        // られ / なく / なりました are all synthetic conjugated entries; resolve
        // each from its stable surface and base seq (なく and なりました each have
        // several synthetic entries from different bases, so the base seq picks
        // the intended one: られ←れる 2568000, なく←無い 1529520,
        // なりました←なる 1375610). Only なりました's resolved seq/conj ids are
        // asserted on below (it is the last word, the one that synthesizes
        // info.conj), so capture them.
        let (rare, _rare_seq, _rare_conj_ids) = synthetic_conj_word(&ctx, "られ", 2568000);
        let (naku, _naku_seq, _naku_conj_ids) = synthetic_conj_word(&ctx, "なく", 1529520);
        let (narimashita, nari_seq, nari_conj_ids) = synthetic_conj_word(&ctx, "なりました", 1375610);
        let compound = CompoundText {
            text: "られなくなりました".into(),
            kana: "られなくなりました".into(),
            primary: Box::new(rare.clone()),
            words: vec![rare, naku, narimashita],
            score_base: None,
            score_mod: ScoreMod::Stack(vec![ScoreMod::Single(1), ScoreMod::Single(5)]),
        };
        let word = KaniWordDispatchEnum::Compound(compound);

        let (score, info) = calc_score(&ctx, &word, false, None, None, &[])
            
            .unwrap();
        assert_eq!(score, 0);
        let info = info.expect(
            "compound + skip-word inner must synthesize partial info \
             carrying the outer word_conj_data",
        );
        assert_eq!(
            info.conj.len(),
            1,
            "info.conj: expected single CONJ-DATA from last word なりました; got {:?}",
            info.conj,
        );
        let cd = &info.conj[0];
        // cd.seq is なりました's synthetic entry seq; cd.from / conj_id /
        // conj_type / pos / neg / fml are stable. prop.id is a per-build
        // conj_prop row id with no stable surface meaning, so it isn't pinned.
        assert_eq!(cd.seq, Some(nari_seq));
        assert_eq!(cd.from, Some(1375610));
        assert_eq!(cd.via, None);
        let prop = cd.prop.as_ref().expect("conj-prop present");
        assert!(
            nari_conj_ids.contains(&prop.conj_id),
            "prop.conj_id {} not among なりました's conj ids {nari_conj_ids:?}",
            prop.conj_id,
        );
        assert_eq!(prop.conj_type, 2);
        assert_eq!(prop.pos, "v5r");
        // Postgres false (`f`) decodes to Some(false), not None.
        assert_eq!(prop.neg, Some(false));
        assert_eq!(prop.fml, Some(true));
        assert_eq!(
            cd.src_map,
            vec![("なりました".to_string(), "なる".to_string())],
        );
        // Same zero/empty defaults for the five unsynthesized fields.
        assert!(info.posi.is_empty());
        assert!(info.seq_set.is_empty());
        assert_eq!(info.common, None);
        assert_eq!(info.score_info.prop_score, 0);
        assert!(info.score_info.kanji_break.is_empty());
        assert_eq!(info.score_info.use_length_bonus, 0);
        assert!(matches!(info.score_info.split_info, KaniSplitInfo::None));
        assert_eq!(info.kpcl, (false, false, false, false));
    }
}

/// Scores that differ from ichiran on purpose, and their neighbours that
/// must not.
mod kani_scores {
    use crate::dict::readings::{find_word, FindWordRows};
    use crate::dict::scoring::calc_score::*;

    /// The score, outside clause-final position, of the dictionary word
    /// spelled `text` that belongs to entry `seq`.
    fn score_of(text: &str, seq: i32) -> i32 {
        let ctx = crate::test_support::shared_ctx();
        let words: Vec<KaniWordDispatchEnum> = match find_word(&ctx, text, false).unwrap().into_owned() {
            FindWordRows::Kana(rows) => rows.into_iter().map(KaniWordDispatchEnum::Kana).collect(),
            FindWordRows::Kanji(rows) => rows.into_iter().map(KaniWordDispatchEnum::Kanji).collect(),
        };
        let mut scores = Vec::new();
        for word in &words {
            let (score, info) = calc_score(&ctx, word, false, None, None, &[]).unwrap();
            if info.is_some_and(|info| info.seq_set.contains(&seq)) {
                scores.push(score);
            }
        }
        assert_eq!(scores.len(), 1, "{text} in entry {seq}: {scores:?}");
        scores[0]
    }

    /// (entry, score outside clause-final position, score at the end of a
    /// clause) of every dictionary word spelled `text`, sorted by entry,
    /// under `ctx`. A word that is skipped scores 0.
    fn entry_scores(
        ctx: &crate::conn::kani_context::KaniranContext,
        text: &str,
    ) -> Vec<(i32, i32, i32)> {
        let words: Vec<(i32, KaniWordDispatchEnum)> = match find_word(ctx, text, false).unwrap().into_owned() {
            FindWordRows::Kana(rows) => {
                rows.into_iter().map(|row| (row.seq, KaniWordDispatchEnum::Kana(row))).collect()
            }
            FindWordRows::Kanji(rows) => {
                rows.into_iter().map(|row| (row.seq, KaniWordDispatchEnum::Kanji(row))).collect()
            }
        };
        let mut scores: Vec<(i32, i32, i32)> = words
            .iter()
            .map(|(seq, word)| {
                (
                    *seq,
                    calc_score(ctx, word, false, None, None, &[]).unwrap().0,
                    calc_score(ctx, word, true, None, None, &[]).unwrap().0,
                )
            })
            .collect();
        scores.sort_unstable();
        scores
    }

    /// Under the match_ichiran setting the words the scoring differences
    /// touch score as in ichiran. Values from ichiran-cli-latest on .80,
    /// 2026-12-06: `(calc-score word)` and `(calc-score word :final t)` for
    /// every `(find-word text)`.
    #[test]
    fn scores_are_ichiran_s_under_match_ichiran() {
        let ctx = crate::test_support::shared_match_ichiran_ctx();
        let cases: &[(&str, &[(i32, i32, i32)])] = &[
            ("それは", &[(2134680, 144, 144)]),
            ("彼の", &[(1000420, 40, 40), (2845746, 40, 40)]),
            ("うーん", &[(2002400, 4, 4)]),
            ("えーと", &[(1001150, 4, 4)]),
            ("おーい", &[(2853873, 4, 4)]),
            ("ものの", &[(2029030, 0, 0), (2272520, 9, 9)]),
            ("ものか", &[(2130440, 54, 99), (2840398, 9, 9)]),
        ];
        for (text, expected) in cases {
            assert_eq!(entry_scores(&ctx, text), *expected, "{text}");
        }
    }

    /// With kaniran's differences on, the same words: それは is skipped,
    /// 彼の has no kanji minimum, the ー spellings are words, and ものの /
    /// ものか count only at the end of a clause.
    #[test]
    fn scores_with_the_differences_on() {
        let ctx = crate::test_support::shared_ctx();
        let cases: &[(&str, &[(i32, i32, i32)])] = &[
            ("それは", &[(2134680, 0, 0)]),
            ("彼の", &[(1000420, 8, 8), (2845746, 8, 8)]),
            ("うーん", &[(2002400, 54, 54)]),
            ("えーと", &[(1001150, 54, 54)]),
            ("おーい", &[(2853873, 36, 36)]),
            ("ものか", &[(2130440, 0, 99), (2840398, 9, 9)]),
        ];
        for (text, expected) in cases {
            assert_eq!(entry_scores(&ctx, text), *expected, "{text}");
        }
        // ものの "although" scores at the end of a clause only
        let mono_no = entry_scores(&ctx, "ものの");
        assert_eq!(mono_no[0].0, 2029030);
        assert_eq!(mono_no[0].1, 0);
        assert!(mono_no[0].2 > 0, "{mono_no:?}");
        assert_eq!(mono_no[1], (2272520, 9, 9));
    }

    /// The score, outside clause-final position, of every dictionary word
    /// spelled `text`. A word that is skipped scores 0.
    fn all_scores_of(text: &str) -> Vec<i32> {
        let ctx = crate::test_support::shared_ctx();
        let words: Vec<KaniWordDispatchEnum> = match find_word(&ctx, text, false).unwrap().into_owned() {
            FindWordRows::Kana(rows) => rows.into_iter().map(KaniWordDispatchEnum::Kana).collect(),
            FindWordRows::Kanji(rows) => rows.into_iter().map(KaniWordDispatchEnum::Kanji).collect(),
        };
        words
            .iter()
            .map(|word| calc_score(&ctx, word, false, None, None, &[]).unwrap().0)
            .collect()
    }

    /// それは of entry 2134680 is never one word.
    #[test]
    fn skipped_spelling_scores_zero() {
        assert_eq!(all_scores_of("それは"), vec![0]);
    }

    /// The skip is by spelling: the entry's other spellings and the longer
    /// set phrases that start with それは keep their scores.
    #[test]
    fn other_spellings_and_longer_phrases_keep_their_scores() {
        assert_eq!(score_of("そりゃ", 2134680), 12);
        assert_eq!(score_of("そりゃあ", 2134680), 9);
        assert_eq!(score_of("それはそうと", 1982230), 396);
        assert_eq!(score_of("それはそれは", 2261800), 396);
        assert_eq!(score_of("それはない", 2848309), 125);
    }

    #[test]
    fn long_vowel_marks_count_only_after_hiragana() {
        assert_eq!(kani_hiragana_long_vowel_marks("うーん"), 1);
        assert_eq!(kani_hiragana_long_vowel_marks("えーーっと"), 2);
        assert_eq!(kani_hiragana_long_vowel_marks("あー"), 1);
        // katakana, kanji, a leading mark, no mark
        assert_eq!(kani_hiragana_long_vowel_marks("コーヒー"), 0);
        assert_eq!(kani_hiragana_long_vowel_marks("彼ー"), 0);
        assert_eq!(kani_hiragana_long_vowel_marks("ーん"), 0);
        assert_eq!(kani_hiragana_long_vowel_marks("ううん"), 0);
        assert_eq!(kani_hiragana_long_vowel_marks(""), 0);
        // both kinds in one text: only the mark after あ counts
        assert_eq!(kani_hiragana_long_vowel_marks("あーコーヒー"), 1);
    }

    #[test]
    fn mora_length_counts_the_mark_after_hiragana_and_not_after_katakana() {
        let ctx = crate::test_support::shared_ctx();
        // ichiran: 2, 2, 1
        assert_eq!(kani_mora_length(&ctx, "うーん"), 3);
        assert_eq!(kani_mora_length(&ctx, "えーと"), 3);
        assert_eq!(kani_mora_length(&ctx, "あー"), 2);
        assert_eq!(kani_mora_length(&ctx, "うーん"), kani_mora_length(&ctx, "ううん"));
        // unchanged
        for text in ["コーヒー", "コンピューター", "ううん", "ねこ", "きょう"] {
            assert_eq!(kani_mora_length(&ctx, text), mora_length(text), "{text}");
        }
    }

    /// Under the match_ichiran setting ー is never counted, as in ichiran.
    #[test]
    fn mora_length_is_ichiran_s_under_match_ichiran() {
        let ctx = crate::test_support::shared_match_ichiran_ctx();
        assert_eq!(kani_mora_length(&ctx, "うーん"), 2);
        assert_eq!(kani_mora_length(&ctx, "えーと"), 2);
        assert_eq!(kani_mora_length(&ctx, "あー"), 1);
        for text in ["うーん", "コーヒー", "ううん", "ねこ"] {
            assert_eq!(kani_mora_length(&ctx, text), mora_length(text), "{text}");
        }
    }

    /// A dictionary reading spelled with ー scores like a first reading.
    /// In ichiran うーん, えーと and おーい score 4, under the cutoff of 5.
    #[test]
    fn hiragana_word_spelled_with_a_long_vowel_mark_scores_as_a_word() {
        assert_eq!(score_of("うーん", 2002400), 54);
        assert_eq!(score_of("うーん", 2002400), score_of("ううん", 2002400));
        assert_eq!(score_of("えーと", 1001150), 54);
        assert_eq!(score_of("おーい", 2853873), 36);
        assert_eq!(score_of("あー", 1565440), 24);
        assert_eq!(score_of("えー", 1001140), 16);
    }

    /// The ー rules leave katakana words and plain hiragana spellings alone.
    #[test]
    fn words_without_a_hiragana_long_vowel_mark_keep_their_score() {
        assert_eq!(score_of("コーヒー", 1049180), 80);
        // a second reading without ー stays a second reading
        assert_eq!(score_of("ええと", 1001150), 9);
        assert_eq!(score_of("ああ", 1565440), 4);
    }

    /// 彼の as the kanji spelling of あの (1000420) and かの (2845746) gets
    /// no kanji minimum: 8, where ichiran gives 40.
    #[test]
    fn kare_no_spellings_get_no_kanji_minimum() {
        assert_eq!(score_of("彼の", 1000420), 8);
        assert_eq!(score_of("彼の", 2845746), 8);
    }

    /// Every other kanji spelling keeps the minimum, and the kana spellings
    /// of the two entries keep their scores.
    #[test]
    fn other_spellings_keep_their_score() {
        // rare kanji spellings of この and その
        assert_eq!(score_of("此の", 1582920), 40);
        assert_eq!(score_of("其の", 1006830), 40);
        // 彼 as a spelling of かの: the bare minimum of 5
        assert_eq!(score_of("彼", 2845746), 5);
        assert_eq!(score_of("あの", 1000420), 40);
        assert_eq!(score_of("かの", 2845746), 16);
    }
}
