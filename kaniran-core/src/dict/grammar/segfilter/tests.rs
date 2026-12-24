use crate::dict::grammar::segfilter::{def_segfilter_must_follow_body, SegFilter};
use crate::dict::kani_lite_segment::KaniLiteSegment;
use crate::dict::kani_lite_segment_list::KaniLiteSegmentList;
use std::sync::Arc;

/// Re-expand a segfilter's pass-through `None` into the explicit
/// `(left, right)` pair the pre-Option signature returned, so the
/// branch assertions below keep their original shapes.
fn resolved(
    segfilter: SegFilter,
    seg_left: Option<&Arc<KaniLiteSegmentList>>,
    seg_right: &Arc<KaniLiteSegmentList>,
) -> Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)> {
    segfilter(seg_left, seg_right)
        .unwrap_or_else(|| vec![(seg_left.cloned(), Arc::clone(seg_right))])
}

/// A copy of `list` with the `match_ichiran` setting on, as the path
/// search builds it under that setting.
fn under_match_ichiran(list: &Arc<KaniLiteSegmentList>) -> Arc<KaniLiteSegmentList> {
    let mut list = KaniLiteSegmentList::clone(list);
    list.kani_match_ichiran = true;
    Arc::new(list)
}

/// [`resolved`] for direct `def_segfilter_must_follow_body` calls.
fn resolved_body<FL, FR>(
    seg_left: Option<&Arc<KaniLiteSegmentList>>,
    seg_right: &Arc<KaniLiteSegmentList>,
    filter_left: FL,
    filter_right: FR,
    allow_first: bool,
) -> Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)>
where
    FL: Fn(&Arc<KaniLiteSegment>) -> bool,
    FR: Fn(&Arc<KaniLiteSegment>) -> bool,
{
    def_segfilter_must_follow_body(seg_left, seg_right, filter_left, filter_right, allow_first)
        .unwrap_or_else(|| vec![(seg_left.cloned(), Arc::clone(seg_right))])
}

mod penalty_short {
    use crate::dict::conj::ConjData;
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with(kpcl: (bool, bool, bool, bool), seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![] as Vec<ConjData>,
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl,
        }
    }

    fn seg(start: usize, end: usize, kpcl: (bool, bool, bool, bool), text: &str) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info_with(kpcl, vec![999])),
            top: None,
            text: Some(text.to_string()),
        }
    }

    fn lite_sl_owned(start: usize, end: usize, segments: Vec<Segment>) -> KaniLiteSegmentList {
        KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        })
    }

    #[test]
    fn d1_both_spans_one_returns_synergy() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, (false, false, false, false), "あ")]);
        let r = lite_sl_owned(3, 4, vec![seg(3, 4, (false, false, false, false), "い")]);
        let got = penalty_short(&l, &r).expect("synergy");
        assert_eq!(got.description.as_deref(), Some("short"));
        assert_eq!(got.connector.as_deref(), Some(" "));
        assert_eq!(got.score, -9);
        assert_eq!(got.start, 1);
        assert_eq!(got.end, 3);
    }

    #[test]
    fn d2_l_span_two_returns_none() {
        let l = lite_sl_owned(0, 2, vec![seg(0, 2, (false, false, false, false), "あい")]);
        let r = lite_sl_owned(2, 3, vec![seg(2, 3, (false, false, false, false), "い")]);
        assert!(penalty_short(&l, &r).is_none());
    }

    #[test]
    fn d3_r_text_in_r_except_returns_none() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, (false, false, false, false), "あ")]);
        let r = lite_sl_owned(5, 6, vec![seg(5, 6, (false, false, false, false), "と")]);
        assert!(penalty_short(&l, &r).is_none());
    }

    #[test]
    fn d4_l_text_to_not_in_l_except_returns_synergy() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, (false, false, false, false), "と")]);
        let r = lite_sl_owned(3, 4, vec![seg(3, 4, (false, false, false, false), "い")]);
        let got = penalty_short(&l, &r).expect("synergy");
        assert_eq!(got.score, -9);
    }

    #[test]
    fn d5_l_kpcl_first_set_returns_none() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, (true, false, false, false), "あ")]);
        let r = lite_sl_owned(2, 3, vec![seg(2, 3, (false, false, false, false), "い")]);
        assert!(penalty_short(&l, &r).is_none());
    }

    #[test]
    fn d6_serial_nil_allows_non_adjacent() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, (false, false, false, false), "あ")]);
        let r = lite_sl_owned(
            100,
            101,
            vec![seg(100, 101, (false, false, false, false), "い")],
        );
        let got = penalty_short(&l, &r).expect("synergy");
        assert_eq!(got.start, 1);
        assert_eq!(got.end, 100);
    }

    #[test]
    fn d7_empty_l_segments_returns_none() {
        let l = lite_sl_owned(0, 1, vec![]);
        let r = lite_sl_owned(1, 2, vec![seg(1, 2, (false, false, false, false), "い")]);
        assert!(penalty_short(&l, &r).is_none());
    }
}

mod penalty_semi_final {
    use crate::dict::conj::ConjData;
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![] as Vec<ConjData>,
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, seq_set: Vec<i32>) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info_with(seq_set)),
            top: None,
            text: None,
        }
    }

    fn lite_sl_owned(start: usize, end: usize, segments: Vec<Segment>) -> KaniLiteSegmentList {
        KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        })
    }

    #[test]
    fn b1_non_adjacent_returns_none() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, vec![2029120])]);
        let r = lite_sl_owned(5, 6, vec![seg(5, 6, vec![999])]);
        assert!(penalty_semi_final(&l, &r).is_none());
    }

    #[test]
    fn b2_adjacent_with_semi_final_seq_returns_synergy() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, vec![2029120])]);
        let r = lite_sl_owned(1, 2, vec![seg(1, 2, vec![999])]);
        let got = penalty_semi_final(&l, &r).expect("synergy");
        assert_eq!(got.description.as_deref(), Some("semi-final not final"));
        assert_eq!(got.connector.as_deref(), Some(" "));
        assert_eq!(got.score, -15);
        assert_eq!(got.start, 1);
        assert_eq!(got.end, 1);
    }

    #[test]
    fn b3_adjacent_no_semi_final_seq_returns_none() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, vec![999])]);
        let r = lite_sl_owned(1, 2, vec![seg(1, 2, vec![888])]);
        assert!(penalty_semi_final(&l, &r).is_none());
    }

    #[test]
    fn b4_empty_l_segments_returns_none() {
        let l = lite_sl_owned(0, 1, vec![]);
        let r = lite_sl_owned(1, 2, vec![seg(1, 2, vec![888])]);
        assert!(penalty_semi_final(&l, &r).is_none());
    }

    #[test]
    fn b5_l_two_segs_one_matches_returns_synergy() {
        let l = lite_sl_owned(0, 1, vec![seg(0, 1, vec![999]), seg(0, 1, vec![2086640])]);
        let r = lite_sl_owned(1, 2, vec![seg(1, 2, vec![888])]);
        let got = penalty_semi_final(&l, &r).expect("synergy");
        assert_eq!(got.score, -15);
        assert_eq!(got.description.as_deref(), Some("semi-final not final"));
    }

    #[test]
    fn b6_start_end_carry_through() {
        let l = lite_sl_owned(1, 3, vec![seg(1, 3, vec![2029120])]);
        let r = lite_sl_owned(3, 4, vec![seg(3, 4, vec![999])]);
        let got = penalty_semi_final(&l, &r).expect("synergy");
        assert_eq!(got.start, 3);
        assert_eq!(got.end, 3);
        assert_eq!(got.score, -15);
    }
}

mod get_penalties {
    use crate::dict::conj::ConjData;
    use crate::dict::kani_seg_split_enum::KaniSegSplitEnum;
    use crate::dict::errata::semi_final_prt;
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with(kpcl: (bool, bool, bool, bool), seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![] as Vec<ConjData>,
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl,
        }
    }

    fn seg(
        start: usize,
        end: usize,
        kpcl: (bool, bool, bool, bool),
        seq_set: Vec<i32>,
        text: &str,
    ) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info_with(kpcl, seq_set)),
            top: None,
            text: Some(text.to_string()),
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    fn unwrap_plain(
        split: &KaniSegSplitEnum,
    ) -> (&Arc<KaniLiteSegmentList>, &Arc<KaniLiteSegmentList>) {
        match split {
            KaniSegSplitEnum::Plain { right, left } => (right, left),
            other => panic!("expected Plain, got {:?}", other),
        }
    }

    fn unwrap_with_synergy(
        split: &KaniSegSplitEnum,
    ) -> (
        &Arc<KaniLiteSegmentList>,
        &crate::dict::grammar::synergy::Synergy,
        &Arc<KaniLiteSegmentList>,
    ) {
        match split {
            KaniSegSplitEnum::WithSynergy {
                right,
                synergy,
                left,
            } => (right, synergy, left),
            other => panic!("expected WithSynergy, got {:?}", other),
        }
    }

    #[test]
    fn a_no_penalty_returns_two_element_list() {
        let l = lite_sl(
            0,
            3,
            vec![seg(0, 3, (true, false, false, false), vec![999], "abc")],
        );
        let r = lite_sl(
            3,
            6,
            vec![seg(3, 6, (true, false, false, false), vec![888], "def")],
        );
        let res = get_penalties(&l, &r);
        let (s0, s1) = unwrap_plain(&res);
        assert_eq!(s0.start, 3);
        assert_eq!(s0.end, 6);
        assert_eq!(s0.segments.len(), 1);
        assert_eq!(s0.segments[0].text.as_ref(), "def");
        assert_eq!(s1.start, 0);
        assert_eq!(s1.end, 3);
        assert_eq!(s1.segments[0].text.as_ref(), "abc");
    }

    #[test]
    fn b_penalty_short_triggers_returns_three_element_list() {
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, (false, false, false, false), vec![999], "あ")],
        );
        let r = lite_sl(
            3,
            4,
            vec![seg(3, 4, (false, false, false, false), vec![888], "い")],
        );
        let res = get_penalties(&l, &r);
        let (s0, syn, s2) = unwrap_with_synergy(&res);
        assert_eq!(s0.start, 3);
        assert_eq!(s0.end, 4);
        assert_eq!(s0.segments[0].text.as_ref(), "い");
        assert_eq!(syn.description.as_deref(), Some("short"));
        assert_eq!(syn.connector.as_deref(), Some(" "));
        assert_eq!(syn.score, -9);
        assert_eq!(syn.start, 1);
        assert_eq!(syn.end, 3);
        assert_eq!(s2.start, 0);
        assert_eq!(s2.end, 1);
        assert_eq!(s2.segments[0].text.as_ref(), "あ");
    }

    #[test]
    fn c_penalty_semi_final_triggers_returns_three_element_list() {
        let semi_seq = semi_final_prt()[0];
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, (false, false, false, false), vec![semi_seq], "x")],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, (false, false, false, false), vec![999], "y")],
        );
        let res = get_penalties(&l, &r);
        let (s0, syn, s2) = unwrap_with_synergy(&res);
        assert_eq!(s0.start, 1);
        assert_eq!(s0.end, 2);
        assert_eq!(s0.segments[0].seq_set, vec![999]);
        assert_eq!(syn.description.as_deref(), Some("semi-final not final"));
        assert_eq!(syn.score, -15);
        assert_eq!(s2.start, 0);
        assert_eq!(s2.end, 1);
        assert_eq!(s2.segments[0].seq_set, vec![semi_seq]);
    }

    #[test]
    fn d_both_could_match_semi_final_wins_first_in_list() {
        let semi_seq = semi_final_prt()[0];
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, (false, false, false, false), vec![semi_seq], "x")],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, (false, false, false, false), vec![999], "y")],
        );
        let res = get_penalties(&l, &r);
        let (_s0, syn, _s2) = unwrap_with_synergy(&res);
        assert_eq!(syn.description.as_deref(), Some("semi-final not final"));
        assert_eq!(syn.score, -15);
    }

    #[test]
    fn e_penalty_branch_arg_order_seg_right_then_seg_left() {
        let l = lite_sl(
            10,
            11,
            vec![seg(10, 11, (false, false, false, false), vec![444], "α")],
        );
        let r = lite_sl(
            13,
            14,
            vec![seg(13, 14, (false, false, false, false), vec![555], "β")],
        );
        let res = get_penalties(&l, &r);
        let (s0, syn, s2) = unwrap_with_synergy(&res);
        assert_eq!(s0.start, 13);
        assert_eq!(s0.end, 14);
        assert_eq!(s0.segments[0].text.as_ref(), "β");
        assert_eq!(syn.description.as_deref(), Some("short"));
        assert_eq!(syn.score, -9);
        assert_eq!(syn.start, 11);
        assert_eq!(syn.end, 13);
        assert_eq!(s2.start, 10);
        assert_eq!(s2.end, 11);
        assert_eq!(s2.segments[0].text.as_ref(), "α");
    }

    #[test]
    fn f_no_penalty_branch_arg_order_seg_right_then_seg_left() {
        let l = lite_sl(
            10,
            13,
            vec![seg(
                10,
                13,
                (true, false, false, false),
                vec![444],
                "α-long",
            )],
        );
        let r = lite_sl(
            13,
            16,
            vec![seg(
                13,
                16,
                (true, false, false, false),
                vec![555],
                "β-long",
            )],
        );
        let res = get_penalties(&l, &r);
        let (s0, s1) = unwrap_plain(&res);
        assert_eq!(s0.start, 13);
        assert_eq!(s0.end, 16);
        assert_eq!(s0.segments[0].text.as_ref(), "β-long");
        assert_eq!(s1.start, 10);
        assert_eq!(s1.end, 13);
        assert_eq!(s1.segments[0].text.as_ref(), "α-long");
    }

    #[test]
    fn g_empty_l_segments_no_penalty_branch() {
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, (false, false, false, false), vec![999], "い")],
        );
        let l = lite_sl(0, 1, vec![]);
        let res = get_penalties(&l, &r);
        let (s0, s1) = unwrap_plain(&res);
        assert_eq!(s0.start, 1);
        assert_eq!(s0.end, 2);
        assert_eq!(s0.segments.len(), 1);
        assert_eq!(s1.start, 0);
        assert_eq!(s1.end, 1);
        assert_eq!(s1.segments.len(), 0);
    }
}

mod classify {
    use crate::dict::grammar::segfilter::*;

    #[test]
    fn partitions_by_predicate_preserving_order() {
        let (yep, nope) = classify(|n: &i32| n % 2 != 0, &[1, 2, 3, 4, 5]);
        assert_eq!(yep, vec![1, 3, 5]);
        assert_eq!(nope, vec![2, 4]);
    }

    #[test]
    fn empty_input_yields_empty_outputs() {
        let (yep, nope) = classify(|n: &i32| n % 2 != 0, &[]);
        assert!(yep.is_empty());
        assert!(nope.is_empty());
    }

    #[test]
    fn all_nope_branch() {
        let (yep, nope) = classify(|n: &i32| n % 2 != 0, &[2, 4, 6]);
        assert!(yep.is_empty());
        assert_eq!(nope, vec![2, 4, 6]);
    }

    #[test]
    fn all_yep_branch() {
        let (yep, nope) = classify(|_n: &i32| true, &[1, 2, 3]);
        assert_eq!(yep, vec![1, 2, 3]);
        assert!(nope.is_empty());
    }
}

mod def_segfilter_must_follow_macro {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;
    // Each test exercises one branch of the segfilter helper with
    // synthetic left/right segments, independent of any dictionary lookup.

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, seq_set: Vec<i32>) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info(seq_set)),
            top: None,
            text: None,
        }
    }

    fn sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    /// `sat-r` empty → pass through `(l, r)` unchanged.
    #[test]
    fn clause_1_no_right_match_passes_through() {
        let r = sl(0, 1, vec![seg(0, 1, vec![999])]);
        let result =
            super::resolved_body(None, &r, |_| true, |s| s.seq_set.contains(&100), false);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    /// `allow_first && l=None` → pass through even when sat-r is full.
    #[test]
    fn clause_1_allow_first_passes_through_when_l_none() {
        let r = sl(0, 1, vec![seg(0, 1, vec![100])]);
        let result =
            super::resolved_body(None, &r, |_| true, |s| s.seq_set.contains(&100), true);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    /// `l=None` without `allow_first`, `con_r` empty → empty result.
    #[test]
    fn clause_2_l_none_all_right_matches_returns_empty() {
        let r = sl(0, 1, vec![seg(0, 1, vec![100])]);
        let result =
            super::resolved_body(None, &r, |_| true, |s| s.seq_set.contains(&100), false);
        assert!(result.is_empty());
    }

    /// `l=None` without `allow_first`, `con_r` non-empty → drop matching segs.
    #[test]
    fn clause_2_l_none_mixed_right_drops_matches() {
        let r = sl(0, 1, vec![seg(0, 1, vec![100]), seg(0, 1, vec![999])]);
        let result =
            super::resolved_body(None, &r, |_| true, |s| s.seq_set.contains(&100), false);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    /// Gap (l.end ≠ r.start) with `con_r` empty → empty result.
    #[test]
    fn clause_2_gap_all_right_matches_returns_empty() {
        let l = sl(0, 1, vec![seg(0, 1, vec![999])]);
        let r = sl(2, 3, vec![seg(2, 3, vec![100])]);
        let result = super::resolved_body(
            Some(&l),
            &r,
            |_| true,
            |s| s.seq_set.contains(&100),
            true,
        );
        assert!(result.is_empty());
    }

    /// T-branch with `con_l` empty → pass through `(l, r)` unchanged.
    #[test]
    fn t_branch_all_left_satisfies_passes_through() {
        let l = sl(0, 1, vec![seg(0, 1, vec![999])]);
        let r = sl(1, 2, vec![seg(1, 2, vec![100])]);
        let result = super::resolved_body(
            Some(&l),
            &r,
            |_| true,
            |s| s.seq_set.contains(&100),
            false,
        );
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    /// T-branch with `sat_l` non-empty and `con_r` non-empty → two pairs,
    /// `(sat_l, sat_r)` prepended.
    #[test]
    fn t_branch_mixed_both_emits_two_pairs() {
        let l = sl(0, 1, vec![seg(0, 1, vec![100]), seg(0, 1, vec![999])]);
        let r = sl(1, 2, vec![seg(1, 2, vec![100]), seg(1, 2, vec![999])]);
        let result = super::resolved_body(
            Some(&l),
            &r,
            |s| s.seq_set.contains(&100),
            |s| s.seq_set.contains(&100),
            false,
        );
        assert_eq!(result.len(), 2);
        // First pair: sat_l × sat_r (prepended).
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![100]);
        assert_eq!(result[0].1.segments[0].seq_set, vec![100]);
        // Second pair: l unchanged × con_r.
        assert_eq!(result[1].0.as_ref().unwrap().segments.len(), 2);
        assert_eq!(result[1].1.segments[0].seq_set, vec![999]);
    }

    /// T-branch with `sat_l` empty and `con_r` non-empty → only the
    /// base pair (no prepended sat-pair).
    #[test]
    fn t_branch_no_left_satisfies_emits_base_only() {
        let l = sl(0, 1, vec![seg(0, 1, vec![999])]);
        let r = sl(1, 2, vec![seg(1, 2, vec![100]), seg(1, 2, vec![999])]);
        let result = super::resolved_body(
            Some(&l),
            &r,
            |_| false,
            |s| s.seq_set.contains(&100),
            false,
        );
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    /// T-branch with `sat_l` non-empty and `con_r` empty → only the
    /// prepended sat-pair.
    #[test]
    fn t_branch_no_right_contradicts_emits_sat_only() {
        let l = sl(0, 1, vec![seg(0, 1, vec![100]), seg(0, 1, vec![999])]);
        let r = sl(1, 2, vec![seg(1, 2, vec![100])]);
        let result = super::resolved_body(
            Some(&l),
            &r,
            |s| s.seq_set.contains(&100),
            |s| s.seq_set.contains(&100),
            false,
        );
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![100]);
        assert_eq!(result[0].1.segments[0].seq_set, vec![100]);
    }
}

mod segfilter_aux_verb {
    use crate::dict::conj::ConjData;
    use crate::dict::dao::ConjProp;
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn cdata(conj_type: i32) -> ConjData {
        ConjData {
            seq: None,
            from: None,
            via: None,
            prop: Some(ConjProp {
                id: 0,
                conj_id: 0,
                conj_type,
                pos: String::new(),
                neg: None,
                fml: None,
            }),
            src_map: vec![],
        }
    }

    fn info_with_conj(conj: Vec<ConjData>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set: vec![],
            conj,
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn a_l_nil_r_no_match() {
        // No left, right has no aux-verb match: right passes through unchanged.
        let r = lite_sl(0, 2, vec![seg(0, 2, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_aux_verb, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn b_l_nil_r_all_match() {
        // No left, every right segment is an aux verb: result is empty.
        let r = lite_sl(0, 2, vec![seg(0, 2, info_with_seq_set(vec![1342560]))]);
        let result = super::resolved(segfilter_aux_verb, None, &r);
        assert!(result.is_empty());
    }

    #[test]
    fn c_l_nil_r_mixed() {
        // No left, right is mixed: only the non-aux-verb segment survives.
        let r = lite_sl(
            0,
            2,
            vec![
                seg(0, 2, info_with_seq_set(vec![1342560])),
                seg(0, 2, info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_aux_verb, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn d_l_adj_gap_r_mixed() {
        // Left not adjacent to right, right mixed: left unchanged, right
        // reduced to the non-aux-verb segment.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_conj(vec![]))]);
        let r = lite_sl(
            2,
            4,
            vec![
                seg(2, 4, info_with_seq_set(vec![1342560])),
                seg(2, 4, info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_aux_verb, Some(&l), &r);
        assert_eq!(result.len(), 1);
        let (lp, rp) = &result[0];
        let lp_ref = lp.as_ref().unwrap();
        assert_eq!(lp_ref.segments.len(), 1);
        assert_eq!(rp.segments.len(), 1);
        assert_eq!(rp.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn e_l_no_sat_r_mixed() {
        // Left has no qualifying conjugation, right mixed: left unchanged,
        // right reduced to the non-aux-verb segment.
        let l = lite_sl(0, 2, vec![seg(0, 2, info_with_conj(vec![]))]);
        let r = lite_sl(
            2,
            4,
            vec![
                seg(2, 4, info_with_seq_set(vec![1342560])),
                seg(2, 4, info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_aux_verb, Some(&l), &r);
        assert_eq!(result.len(), 1);
        let (lp, rp) = &result[0];
        assert_eq!(lp.as_ref().unwrap().segments.len(), 1);
        assert_eq!(rp.segments.len(), 1);
        assert_eq!(rp.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn f_l_mixed_r_mixed() {
        // Both sides mixed: two splits result — the qualifying-left ×
        // aux-verb-right pair, and the full-left × remaining-right pair.
        let l = lite_sl(
            0,
            2,
            vec![
                seg(0, 2, info_with_conj(vec![cdata(13)])),
                seg(0, 2, info_with_conj(vec![cdata(3)])),
            ],
        );
        let r = lite_sl(
            2,
            4,
            vec![
                seg(2, 4, info_with_seq_set(vec![1342560])),
                seg(2, 4, info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_aux_verb, Some(&l), &r);
        assert_eq!(result.len(), 2);

        // First pair: qualifying left × aux-verb right.
        let (lp0, rp0) = &result[0];
        let lp0_ref = lp0.as_ref().unwrap();
        assert_eq!(lp0_ref.segments.len(), 1);
        assert_eq!(rp0.segments.len(), 1);
        assert_eq!(rp0.segments[0].seq_set, vec![1342560]);

        // Second pair: full left × remaining right.
        let (lp1, rp1) = &result[1];
        let lp1_ref = lp1.as_ref().unwrap();
        assert_eq!(lp1_ref.segments.len(), 2);
        assert_eq!(rp1.segments.len(), 1);
        assert_eq!(rp1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn g_l_all_sat_r_all_sat() {
        // Whole left qualifies and whole right is an aux verb: both pass
        // through unchanged.
        let l = lite_sl(0, 2, vec![seg(0, 2, info_with_conj(vec![cdata(13)]))]);
        let r = lite_sl(2, 4, vec![seg(2, 4, info_with_seq_set(vec![1342560]))]);
        let result = super::resolved(segfilter_aux_verb, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn i_l_all_sat_r_no_match() {
        // Whole left qualifies but right has no aux verb: both pass through
        // unchanged.
        let l = lite_sl(0, 2, vec![seg(0, 2, info_with_conj(vec![cdata(13)]))]);
        let r = lite_sl(2, 4, vec![seg(2, 4, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_aux_verb, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn j_l_mixed_r_all_sat() {
        // Left mixed, whole right is an aux verb: only the qualifying-left ×
        // right pair, no full-left pair.
        let l = lite_sl(
            0,
            2,
            vec![
                seg(0, 2, info_with_conj(vec![cdata(13)])),
                seg(0, 2, info_with_conj(vec![cdata(3)])),
            ],
        );
        let r = lite_sl(2, 4, vec![seg(2, 4, info_with_seq_set(vec![1342560]))]);
        let result = super::resolved(segfilter_aux_verb, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![1342560]);
    }
}

mod segfilter_tsu_iru {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn ti_a_l_nil_r_iru_pass_through() {
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![1577980]))]);
        let result = super::resolved(segfilter_tsu_iru, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn ti_b_l_nil_r_no_match() {
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_tsu_iru, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn ti_c_l_not_tsu_r_iru() {
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1577980]))]);
        let result = super::resolved(segfilter_tsu_iru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn ti_d_l_tsu_r_iru_empty() {
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2221640]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1577980]))]);
        let result = super::resolved(segfilter_tsu_iru, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn ti_e_l_mixed_r_iru() {
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, info_with_seq_set(vec![2221640])),
                seg(0, 1, info_with_seq_set(vec![999])),
            ],
        );
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1577980]))]);
        let result = super::resolved(segfilter_tsu_iru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }
}

mod segfilter_n {
    use crate::dict::text_classes::{CompoundText, ScoreMod};
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn kana(seq: i32) -> KanaText {
        KanaText {
            id: 0,
            seq,
            text: "x".into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        }
    }

    fn simple_word(seq: i32) -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(kana(seq))
    }

    fn compound_word(child_seqs: &[i32]) -> KaniWordDispatchEnum {
        let words: Vec<KaniWordDispatchEnum> = child_seqs
            .iter()
            .map(|s| KaniWordDispatchEnum::Kana(kana(*s)))
            .collect();
        let primary = Box::new(words[0].clone());
        KaniWordDispatchEnum::Compound(CompoundText {
            text: String::new(),
            kana: String::new(),
            primary,
            words,
            score_base: None,
            score_mod: ScoreMod::Single(0),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, word: KaniWordDispatchEnum, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word,
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn n_a_l_nil_r_all_n_pass_through() {
        // No left, whole right is a noun: right passes through unchanged.
        let r = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(2139720),
                info_with_seq_set(vec![2139720]),
            )],
        );
        let result = super::resolved(segfilter_n, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn n_b_l_nil_r_no_match() {
        // No left, right is not a noun: right passes through unchanged.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, simple_word(999), info_with_seq_set(vec![999]))],
        );
        let result = super::resolved(segfilter_n, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn n_c_l_nil_r_mixed_pass_through() {
        // No left, right is mixed: both segments pass through.
        let r = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, simple_word(2139720), info_with_seq_set(vec![2139720])),
                seg(0, 1, simple_word(999), info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_n, None, &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn n_d_l_not_noun_r_n() {
        // Left is not a noun particle, right is a noun: both pass through.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, simple_word(999), info_with_seq_set(vec![999]))],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(
                1,
                2,
                simple_word(2139720),
                info_with_seq_set(vec![2139720]),
            )],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn n_e_l_is_noun_r_n_empty() {
        // Left is the noun particle は and right is a noun: result is empty.
        let l = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(2028920),
                info_with_seq_set(vec![2028920]),
            )],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(
                1,
                2,
                simple_word(2139720),
                info_with_seq_set(vec![2139720]),
            )],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn n_f_l_is_noun_r_mixed() {
        // Left is a noun particle, right mixed: left unchanged, right reduced
        // to the non-noun segment.
        let l = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(2028920),
                info_with_seq_set(vec![2028920]),
            )],
        );
        let r = lite_sl(
            1,
            2,
            vec![
                seg(1, 2, simple_word(2139720), info_with_seq_set(vec![2139720])),
                seg(1, 2, simple_word(999), info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(
            result[0].0.as_ref().unwrap().segments[0].seq_set,
            vec![2028920]
        );
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn n_g_l_mixed_r_all_n() {
        // Left mixes a noun particle with a non-noun, right is all noun: only
        // the non-noun left × noun right pair survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, simple_word(2028920), info_with_seq_set(vec![2028920])),
                seg(0, 1, simple_word(999), info_with_seq_set(vec![999])),
            ],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(
                1,
                2,
                simple_word(2139720),
                info_with_seq_set(vec![2139720]),
            )],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn n_h_gap_r_mixed() {
        // Left not adjacent to right, right mixed: right reduced to the
        // non-noun segment.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, simple_word(999), info_with_seq_set(vec![999]))],
        );
        let r = lite_sl(
            2,
            3,
            vec![
                seg(2, 3, simple_word(2139720), info_with_seq_set(vec![2139720])),
                seg(2, 3, simple_word(999), info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn n_i_gap_r_all_n_empty() {
        // Left not adjacent to right, whole right is a noun: result is empty.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, simple_word(999), info_with_seq_set(vec![999]))],
        );
        let r = lite_sl(
            2,
            3,
            vec![seg(
                2,
                3,
                simple_word(2139720),
                info_with_seq_set(vec![2139720]),
            )],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn n_j_l_compound_r_all_n() {
        // A compound left is never treated as a noun particle, so it passes
        // through together with the noun right.
        let lseg = Segment {
            start: 0,
            end: 2,
            word: compound_word(&[2028920, 999]),
            score: None,
            info: Some(info_with_seq_set(vec![2028920, 999])),
            top: None,
            text: None,
        };
        let l = lite_sl(0, 2, vec![lseg]);
        let r = lite_sl(
            2,
            3,
            vec![seg(
                2,
                3,
                simple_word(2139720),
                info_with_seq_set(vec![2139720]),
            )],
        );
        let result = super::resolved(segfilter_n, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }
}

mod segfilter_wokarasu {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn w_a_l_nil_r_karasu_empty() {
        // No left, whole right is からす: result is empty.
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2087020]))]);
        let result = super::resolved(segfilter_wokarasu, None, &r);
        assert!(result.is_empty());
    }

    #[test]
    fn w_b_l_nil_r_mixed() {
        // No left, right mixed: only the non-からす segment survives.
        let r = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, info_with_seq_set(vec![2087020])),
                seg(0, 1, info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_wokarasu, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn w_c_l_nil_r_no_match() {
        // No left, right has no からす match: right passes through.
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_wokarasu, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn w_d_l_wo_r_karasu_pass_through() {
        // Left を, right からす: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2029010]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![2087020]))]);
        let result = super::resolved(segfilter_wokarasu, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn w_e_l_not_wo_r_karasu_empty() {
        // Left is not を, right is からす: result is empty.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![2087020]))]);
        let result = super::resolved(segfilter_wokarasu, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn w_f_l_mixed_r_mixed_two_pairs() {
        // Both sides mix を/からす with other words: two pairs result — the
        // を × からす pair, and the full-left × remaining-right pair.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, info_with_seq_set(vec![2029010])),
                seg(0, 1, info_with_seq_set(vec![999])),
            ],
        );
        let r = lite_sl(
            1,
            2,
            vec![
                seg(1, 2, info_with_seq_set(vec![2087020])),
                seg(1, 2, info_with_seq_set(vec![888])),
            ],
        );
        let result = super::resolved(segfilter_wokarasu, Some(&l), &r);
        assert_eq!(result.len(), 2);

        // First pair: を left × からす right.
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(
            result[0].0.as_ref().unwrap().segments[0].seq_set,
            vec![2029010]
        );
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![2087020]);

        // Second pair: full left × remaining right.
        assert_eq!(result[1].0.as_ref().unwrap().segments.len(), 2);
        assert_eq!(result[1].1.segments.len(), 1);
        assert_eq!(result[1].1.segments[0].seq_set, vec![888]);
    }

    #[test]
    fn w_g_gap_r_mixed() {
        // Left not adjacent to right, right mixed: right reduced to the
        // non-からす segment.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2029010]))]);
        let r = lite_sl(
            2,
            3,
            vec![
                seg(2, 3, info_with_seq_set(vec![2087020])),
                seg(2, 3, info_with_seq_set(vec![888])),
            ],
        );
        let result = super::resolved(segfilter_wokarasu, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![888]);
    }

    #[test]
    fn w_h_gap_r_all_karasu_empty() {
        // Left not adjacent to right, whole right is からす: result is empty.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2029010]))]);
        let r = lite_sl(2, 3, vec![seg(2, 3, info_with_seq_set(vec![2087020]))]);
        let result = super::resolved(segfilter_wokarasu, Some(&l), &r);
        assert!(result.is_empty());
    }
}

mod segfilter_badend {
    use crate::dict::text_classes::{CompoundText, ScoreMod};
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::Segment;
    use crate::dict::dao::SimpleText;

    fn kana(text: &str, seq: i32) -> KanaText {
        KanaText {
            id: 0,
            seq,
            text: text.to_string().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: true,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        }
    }

    fn compound(child_texts: &[&str]) -> KaniWordDispatchEnum {
        let words: Vec<KaniWordDispatchEnum> = child_texts
            .iter()
            .enumerate()
            .map(|(i, t)| KaniWordDispatchEnum::Kana(kana(t, 9900 + i as i32)))
            .collect();
        let primary = Box::new(words[0].clone());
        KaniWordDispatchEnum::Compound(CompoundText {
            text: String::new(),
            kana: String::new(),
            primary,
            words,
            score_base: None,
            score_mod: ScoreMod::Single(0),
        })
    }

    fn seg(start: usize, end: usize, word: KaniWordDispatchEnum) -> Segment {
        Segment {
            start,
            end,
            word,
            score: None,
            info: None,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn ba_a_l_nil_r_all_match_returns_empty() {
        // No left, every right segment is a bad ending: result is empty.
        let seg_chai = seg(1, 2, compound(&["ちゃい"]));
        let r = lite_sl(1, 2, vec![seg_chai]);
        let result = super::resolved(segfilter_badend, None, &r);
        assert!(result.is_empty());
    }

    #[test]
    fn ba_b_l_nil_r_mixed() {
        // No left, right mixed: only the non-bad-ending segment survives.
        let seg_chai = seg(1, 2, compound(&["ちゃい"]));
        let seg_x = seg(1, 2, compound(&["x"]));
        let r = lite_sl(1, 2, vec![seg_chai, seg_x]);
        let result = super::resolved(segfilter_badend, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn ba_c_l_nil_r_no_match() {
        // No left, right has no bad ending: right passes through.
        let seg_x = seg(1, 2, compound(&["x"]));
        let r = lite_sl(1, 2, vec![seg_x]);
        let result = super::resolved(segfilter_badend, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn ba_d_l_adj_r_mixed_emits_base_pair_only() {
        // The left is never split (it has no qualifying half), so an adjacent
        // left with a mixed right yields only the left × non-bad-ending pair.
        let seg_simp = seg(0, 1, KaniWordDispatchEnum::Kana(kana("い", 9995)));
        let seg_chai = seg(1, 3, compound(&["ちゃい"]));
        let seg_x = seg(1, 3, compound(&["x"]));
        let l = lite_sl(0, 1, vec![seg_simp]);
        let r = lite_sl(1, 3, vec![seg_chai, seg_x]);
        let result = super::resolved(segfilter_badend, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn ba_e_l_adj_r_all_match_empty_result() {
        // Adjacent left, whole right is a bad ending: result is empty.
        let seg_simp = seg(0, 1, KaniWordDispatchEnum::Kana(kana("い", 9995)));
        let seg_chai = seg(1, 3, compound(&["ちゃい"]));
        let l = lite_sl(0, 1, vec![seg_simp]);
        let r = lite_sl(1, 3, vec![seg_chai]);
        let result = super::resolved(segfilter_badend, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn ba_f_l_adj_gap_r_mixed() {
        // Left not adjacent to right, right mixed: left unchanged, right
        // reduced to the non-bad-ending segment.
        let seg_simp = seg(0, 1, KaniWordDispatchEnum::Kana(kana("い", 9995)));
        let seg_chai = seg(2, 4, compound(&["ちゃい"]));
        let seg_x = seg(2, 4, compound(&["x"]));
        let l = lite_sl(0, 1, vec![seg_simp]);
        let r = lite_sl(2, 4, vec![seg_chai, seg_x]);
        let result = super::resolved(segfilter_badend, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn ba_g_l_adj_r_no_match() {
        // Adjacent left, right has no bad ending: both pass through.
        let seg_simp = seg(0, 1, KaniWordDispatchEnum::Kana(kana("い", 9995)));
        let seg_x = seg(1, 3, compound(&["x"]));
        let l = lite_sl(0, 1, vec![seg_simp]);
        let r = lite_sl(1, 3, vec![seg_x]);
        let result = super::resolved(segfilter_badend, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }
}

mod segfilter_sukiyoki {
    use crate::dict::conj::ConjData;
    use crate::dict::dao::ConjProp;
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn kana(text: &str, seq: i32) -> KanaText {
        KanaText {
            id: 0,
            seq,
            text: text.to_string().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: true,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        }
    }

    fn cdata_54() -> ConjData {
        ConjData {
            seq: Some(1),
            from: Some(2),
            via: None,
            prop: Some(ConjProp {
                id: 0,
                conj_id: 0,
                conj_type: 54,
                pos: String::new(),
                neg: None,
                fml: None,
            }),
            src_map: vec![],
        }
    }

    fn info(seq_set: Vec<i32>, conj: Vec<ConjData>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj,
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, t: &str, seq: i32, info: Option<KaniSegmentInfo>) -> Segment {
        Segment {
            start,
            end,
            word: KaniWordDispatchEnum::Kana(kana(t, seq)),
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn sk_a_l_nil_r_suki_conj54_empty() {
        // No left, right is the matching 好き conjugation: result is empty.
        let r = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                "好き",
                100,
                Some(info(vec![100], vec![cdata_54()])),
            )],
        );
        let result = super::resolved(segfilter_sukiyoki, None, &r);
        assert!(result.is_empty());
    }

    #[test]
    fn sk_b_l_nil_r_mixed() {
        // No left, right mixed: only the non-matching segment survives.
        let r = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, "好き", 100, Some(info(vec![100], vec![cdata_54()]))),
                seg(0, 1, "abc", 999, Some(info(vec![999], vec![]))),
            ],
        );
        let result = super::resolved(segfilter_sukiyoki, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
        match &result[0].1.segments[0].source.word {
            KaniWordDispatchEnum::Kana(k) => {
                assert_eq!(k.seq, 999);
                assert_eq!(k.text, "abc");
            }
            _ => panic!("expected Kana variant"),
        }
    }

    #[test]
    fn sk_c_l_nil_r_no_match() {
        // No left, right has no match: right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, "abc", 999, Some(info(vec![999], vec![])))],
        );
        let result = super::resolved(segfilter_sukiyoki, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn sk_d_l_simple_r_suki_empty() {
        // Plain left adjacent to a matching 好き right: result is empty.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, "abc", 999, Some(info(vec![999], vec![])))],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(
                1,
                2,
                "好き",
                100,
                Some(info(vec![100], vec![cdata_54()])),
            )],
        );
        let result = super::resolved(segfilter_sukiyoki, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn sk_e_l_simple_r_mixed_base_only() {
        // Plain left, right mixed: left unchanged, right reduced to the
        // non-matching segment.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, "abc", 999, Some(info(vec![999], vec![])))],
        );
        let r = lite_sl(
            1,
            2,
            vec![
                seg(1, 2, "好き", 100, Some(info(vec![100], vec![cdata_54()]))),
                seg(1, 2, "abc", 999, Some(info(vec![999], vec![]))),
            ],
        );
        let result = super::resolved(segfilter_sukiyoki, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        match &result[0].1.segments[0].source.word {
            KaniWordDispatchEnum::Kana(k) => assert_eq!(k.seq, 999),
            _ => panic!("expected Kana variant"),
        }
    }

    #[test]
    fn sk_f_gap_r_suki_empty() {
        // Left not adjacent to right, whole right is 好き: result is empty.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, "abc", 999, Some(info(vec![999], vec![])))],
        );
        let r = lite_sl(
            2,
            3,
            vec![seg(
                2,
                3,
                "好き",
                100,
                Some(info(vec![100], vec![cdata_54()])),
            )],
        );
        let result = super::resolved(segfilter_sukiyoki, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn sk_g_l_nil_r_suki_no_conj_pass_through() {
        // 好き text without the required conjugation does not match, so the
        // right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, "好き", 100, Some(info(vec![100], vec![])))],
        );
        let result = super::resolved(segfilter_sukiyoki, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn sk_h_l_nil_r_conj54_not_suki_pass_through() {
        // The right conjugation without text ending in 好き does not match, so
        // the right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                "abc",
                100,
                Some(info(vec![100], vec![cdata_54()])),
            )],
        );
        let result = super::resolved(segfilter_sukiyoki, None, &r);
        assert_eq!(result.len(), 1);
    }
}

mod segfilter_roku {
    use crate::dict::text_classes::{CompoundText, ScoreMod};
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::Segment;
    use crate::dict::dao::SimpleText;

    fn kana(text: &str, seq: i32) -> KanaText {
        KanaText {
            id: 0,
            seq,
            text: text.to_string().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: true,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        }
    }

    fn simple_seg(start: usize, end: usize, t: &str, seq: i32) -> Segment {
        Segment {
            start,
            end,
            word: KaniWordDispatchEnum::Kana(kana(t, seq)),
            score: None,
            info: None,
            top: None,
            text: None,
        }
    }

    fn compound_ending_seg(start: usize, end: usize, inner_text: &str, inner_seq: i32) -> Segment {
        let words = vec![
            KaniWordDispatchEnum::Kana(kana("z", 11111)),
            KaniWordDispatchEnum::Kana(kana(inner_text, inner_seq)),
        ];
        let primary = Box::new(words[0].clone());
        let c = CompoundText {
            text: String::new(),
            kana: String::new(),
            primary,
            words,
            score_base: None,
            score_mod: ScoreMod::Single(0),
        };
        Segment {
            start,
            end,
            word: KaniWordDispatchEnum::Compound(c),
            score: None,
            info: None,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn r_a_l_nil_r_ku_pass_through() {
        // No left, right is くる: right passes through.
        let r = lite_sl(0, 1, vec![simple_seg(0, 1, "くる", 100)]);
        let result = super::resolved(segfilter_roku, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn r_b_l_nil_r_not_ku() {
        // No left, right is not くる: right passes through.
        let r = lite_sl(0, 1, vec![simple_seg(0, 1, "あさ", 100)]);
        let result = super::resolved(segfilter_roku, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn r_c_l_simple_r_ku_pass_through() {
        // Plain left, right くる: both pass through.
        let l = lite_sl(0, 1, vec![simple_seg(0, 1, "abc", 999)]);
        let r = lite_sl(1, 2, vec![simple_seg(1, 2, "くる", 100)]);
        let result = super::resolved(segfilter_roku, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn r_d_l_iro_r_ku_empty() {
        // Left ends in いろ, right is くる: result is empty.
        let l = lite_sl(0, 2, vec![compound_ending_seg(0, 2, "いろ", 50)]);
        let r = lite_sl(2, 3, vec![simple_seg(2, 3, "くる", 100)]);
        let result = super::resolved(segfilter_roku, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn r_e_l_mixed_iro_r_ku_sat_push() {
        // Left mixes an いろ-ending compound with a plain word, right is くる:
        // only the plain left × くる pair survives.
        let l = lite_sl(
            0,
            2,
            vec![
                compound_ending_seg(0, 2, "いろ", 50),
                simple_seg(0, 2, "abc", 999),
            ],
        );
        let r = lite_sl(2, 3, vec![simple_seg(2, 3, "くる", 100)]);
        let result = super::resolved(segfilter_roku, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        // Surviving L seg is the simple one (text="abc", seq=999).
        match &result[0].0.as_ref().unwrap().segments[0].source.word {
            KaniWordDispatchEnum::Kana(k) => {
                assert_eq!(k.text, "abc");
                assert_eq!(k.seq, 999);
            }
            _ => panic!("expected Kana variant"),
        }
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn r_f_gap_r_mixed() {
        // Left not adjacent to right, right mixed: only the non-くる reading
        // survives.
        let l = lite_sl(0, 1, vec![simple_seg(0, 1, "abc", 999)]);
        let r = lite_sl(
            2,
            3,
            vec![simple_seg(2, 3, "くる", 100), simple_seg(2, 3, "あさ", 999)],
        );
        let result = super::resolved(segfilter_roku, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        match &result[0].1.segments[0].source.word {
            KaniWordDispatchEnum::Kana(k) => assert_eq!(k.text, "あさ"),
            _ => panic!("expected Kana variant"),
        }
    }
}

mod segfilter_sae {
    use crate::dict::text_classes::{CompoundText, ScoreMod};
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn kana(text: &str, seq: i32) -> KanaText {
        KanaText {
            id: 0,
            seq,
            text: text.to_string().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: true,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        }
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn simple_seg(
        start: usize,
        end: usize,
        t: &str,
        seq: i32,
        info: Option<KaniSegmentInfo>,
    ) -> Segment {
        Segment {
            start,
            end,
            word: KaniWordDispatchEnum::Kana(kana(t, seq)),
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn compound_ending_seg(start: usize, end: usize, last_seq: i32) -> Segment {
        let words = vec![
            KaniWordDispatchEnum::Kana(kana("a", 999)),
            KaniWordDispatchEnum::Kana(kana("b", last_seq)),
        ];
        let primary = Box::new(words[0].clone());
        let c = CompoundText {
            text: String::new(),
            kana: String::new(),
            primary,
            words,
            score_base: None,
            score_mod: ScoreMod::Single(0),
        };
        Segment {
            start,
            end,
            word: KaniWordDispatchEnum::Compound(c),
            score: None,
            info: None,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn s_a_l_nil_r_e_pass_through() {
        // No left, right is える: right passes through.
        let r = lite_sl(0, 1, vec![simple_seg(0, 1, "える", 100, None)]);
        let result = super::resolved(segfilter_sae, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn s_b_l_nil_r_not_e() {
        // No left, right is not える: right passes through.
        let r = lite_sl(0, 1, vec![simple_seg(0, 1, "abc", 100, None)]);
        let result = super::resolved(segfilter_sae, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn s_c_l_simple_r_e() {
        // Plain left, right える: both pass through.
        let l = lite_sl(
            0,
            1,
            vec![simple_seg(
                0,
                1,
                "abc",
                999,
                Some(info_with_seq_set(vec![999])),
            )],
        );
        let r = lite_sl(1, 2, vec![simple_seg(1, 2, "える", 100, None)]);
        let result = super::resolved(segfilter_sae, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn s_d_l_compound_end_sae_r_e_empty() {
        // Left is a compound ending in さえ, right is える: result is empty.
        let l = lite_sl(0, 2, vec![compound_ending_seg(0, 2, 2029120)]);
        let r = lite_sl(2, 3, vec![simple_seg(2, 3, "える", 100, None)]);
        let result = super::resolved(segfilter_sae, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn s_e_l_mixed_r_e_sat_push() {
        // Left mixes a さえ-ending compound with a plain word, right is える:
        // only the plain left × える pair survives.
        let l = lite_sl(
            0,
            2,
            vec![
                compound_ending_seg(0, 2, 2029120),
                simple_seg(0, 2, "abc", 999, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let r = lite_sl(2, 3, vec![simple_seg(2, 3, "える", 100, None)]);
        let result = super::resolved(segfilter_sae, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        match &result[0].0.as_ref().unwrap().segments[0].source.word {
            KaniWordDispatchEnum::Kana(k) => {
                assert_eq!(k.text, "abc");
                assert_eq!(k.seq, 999);
            }
            _ => panic!("expected simple Kana variant"),
        }
        assert_eq!(result[0].1.segments.len(), 1);
    }
}

mod segfilter_janai {
    use crate::dict::text_classes::{CompoundText, ScoreMod};
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn kana(text: &str, seq: i32) -> KanaText {
        KanaText {
            id: 0,
            seq,
            text: text.to_string().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        }
    }

    fn simple_word(seq: i32) -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(kana("x", seq))
    }

    fn compound_word_ending_in(seq: i32) -> KaniWordDispatchEnum {
        let words = vec![
            KaniWordDispatchEnum::Kana(kana("a", 999)),
            KaniWordDispatchEnum::Kana(kana("b", seq)),
        ];
        let primary = Box::new(words[0].clone());
        KaniWordDispatchEnum::Compound(CompoundText {
            text: String::new(),
            kana: String::new(),
            primary,
            words,
            score_base: None,
            score_mod: ScoreMod::Single(0),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(
        start: usize,
        end: usize,
        word: KaniWordDispatchEnum,
        info: Option<KaniSegmentInfo>,
    ) -> Segment {
        Segment {
            start,
            end,
            word,
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn j_a_l_nil_r_janai_pass_through() {
        // No left, right is じゃない: right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(1529520),
                Some(info_with_seq_set(vec![1529520])),
            )],
        );
        let result = super::resolved(segfilter_janai, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn j_b_l_simple_r_janai_pass_through() {
        // A simple left is never a compound ending in は, so it and the
        // じゃない right both pass through.
        let l = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(999),
                Some(info_with_seq_set(vec![999])),
            )],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(
                1,
                2,
                simple_word(1529520),
                Some(info_with_seq_set(vec![1529520])),
            )],
        );
        let result = super::resolved(segfilter_janai, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn j_c_l_compound_ending_ha_r_janai_empty() {
        // A compound left ending in は disqualifies it; against a じゃない
        // right the result is empty.
        let l = lite_sl(
            0,
            2,
            vec![seg(
                0,
                2,
                compound_word_ending_in(2028920),
                Some(info_with_seq_set(vec![2028920])),
            )],
        );
        let r = lite_sl(
            2,
            3,
            vec![seg(
                2,
                3,
                simple_word(1529520),
                Some(info_with_seq_set(vec![1529520])),
            )],
        );
        let result = super::resolved(segfilter_janai, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn j_d_l_mixed_compound_r_janai() {
        // Left mixes a は-ending compound with a simple word, right is
        // じゃない: only the simple left × right pair survives.
        let l = lite_sl(
            0,
            2,
            vec![
                seg(
                    0,
                    2,
                    compound_word_ending_in(2028920),
                    Some(info_with_seq_set(vec![2028920])),
                ),
                seg(0, 2, simple_word(999), Some(info_with_seq_set(vec![999]))),
            ],
        );
        let r = lite_sl(
            2,
            3,
            vec![seg(
                2,
                3,
                simple_word(1529520),
                Some(info_with_seq_set(vec![1529520])),
            )],
        );
        let result = super::resolved(segfilter_janai, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
    }

    #[test]
    fn j_e_gap_r_janai_mixed() {
        // Not in ichiran: unknown text lies between left and right, so the
        // pair passes through unchanged. ichiran drops the matching right
        // segment here.
        let l = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(999),
                Some(info_with_seq_set(vec![999])),
            )],
        );
        let r = lite_sl(
            2,
            3,
            vec![
                seg(
                    2,
                    3,
                    simple_word(1296400),
                    Some(info_with_seq_set(vec![1296400])),
                ),
                seg(2, 3, simple_word(999), Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_janai, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn j_e_gap_r_janai_mixed_match_ichiran() {
        // Under the match_ichiran setting the rule is ichiran's: the gap
        // before the right word does not keep it.
        let l = lite_sl(
            0,
            1,
            vec![seg(
                0,
                1,
                simple_word(999),
                Some(info_with_seq_set(vec![999])),
            )],
        );
        let r = lite_sl(
            2,
            3,
            vec![
                seg(
                    2,
                    3,
                    simple_word(1296400),
                    Some(info_with_seq_set(vec![1296400])),
                ),
                seg(2, 3, simple_word(999), Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_janai, Some(&l), &super::under_match_ichiran(&r));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }
}

mod segfilter_nohayamete {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn nh_a_l_nil_r_match() {
        // No left, right matches: right passes through.
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![1601080]))]);
        let result = super::resolved(segfilter_nohayamete, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn nh_b_l_nil_r_no_match() {
        // No left, right has no match: right passes through.
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_nohayamete, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn nh_c_l_not_no_r_hayamete() {
        // Left is not の, right is はやめて: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1601080]))]);
        let result = super::resolved(segfilter_nohayamete, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn nh_d_l_is_no_r_hayamete_empty() {
        // Left is の, right is はやめて: result is empty.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![1469800]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1601080]))]);
        let result = super::resolved(segfilter_nohayamete, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn nh_e_l_mixed_r_hayamete() {
        // Left mixes の with a non-の word, right is はやめて: only the
        // non-の left × right pair survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, info_with_seq_set(vec![1469800])),
                seg(0, 1, info_with_seq_set(vec![999])),
            ],
        );
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1601080]))]);
        let result = super::resolved(segfilter_nohayamete, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn nh_f_gap_r_mixed() {
        // Left not adjacent to right, right mixed: right reduced to the
        // non-はやめて segment.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let r = lite_sl(
            2,
            3,
            vec![
                seg(2, 3, info_with_seq_set(vec![1601080])),
                seg(2, 3, info_with_seq_set(vec![999])),
            ],
        );
        let result = super::resolved(segfilter_nohayamete, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }
}

mod segfilter_toomou {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn tm_a_l_nil_r_omou_pass_through() {
        // No left, right is おもう: right passes through.
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![1589350]))]);
        let result = super::resolved(segfilter_toomou, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn tm_b_l_nil_r_no_match() {
        // No left, right has no match: right passes through.
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_toomou, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn tm_c_l_not_nandato_r_omou() {
        // Left is not なんだと, right is おもう: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1589350]))]);
        let result = super::resolved(segfilter_toomou, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn tm_d_l_nandato_r_omou_empty() {
        // Left is なんだと, right is おもう: result is empty.
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2837117]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1589350]))]);
        let result = super::resolved(segfilter_toomou, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn tm_e_l_mixed_r_omou() {
        // Left mixes なんだと with another word, right is おもう: only the
        // non-なんだと left × right pair survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, info_with_seq_set(vec![2837117])),
                seg(0, 1, info_with_seq_set(vec![999])),
            ],
        );
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![1589350]))]);
        let result = super::resolved(segfilter_toomou, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }
}

mod segfilter_totte {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn t_a_l_nil_r_totte_pass_through() {
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2086960]))]);
        let result = super::resolved(segfilter_totte, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
    }

    #[test]
    fn t_b_l_nil_r_no_match() {
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let result = super::resolved(segfilter_totte, None, &r);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn t_c_l_not_to_r_totte() {
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![999]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![2086960]))]);
        let result = super::resolved(segfilter_totte, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn t_d_l_to_r_totte_empty() {
        let l = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![1008490]))]);
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![2086960]))]);
        let result = super::resolved(segfilter_totte, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn t_e_l_mixed_r_totte() {
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, info_with_seq_set(vec![1008490])),
                seg(0, 1, info_with_seq_set(vec![999])),
            ],
        );
        let r = lite_sl(1, 2, vec![seg(1, 2, info_with_seq_set(vec![2086960]))]);
        let result = super::resolved(segfilter_totte, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }
}

mod segfilter_dashi {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: Option<KaniSegmentInfo>) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn da_a_l_nil_r_all_match_passes_through_allow_first() {
        // No left, whole right is する: right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![1157170])))],
        );
        let result = super::resolved(segfilter_dashi, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn da_b_l_nil_r_mixed_passes_through() {
        // No left, right mixed: both segments pass through.
        let r = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![1157170]))),
                seg(0, 1, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_dashi, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn da_c_l_da_r_no_match_passes_through() {
        // Left is だ, right has no する match: both pass through.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2089020])))],
        );
        let r = lite_sl(1, 3, vec![seg(1, 3, Some(info_with_seq_set(vec![999])))]);
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn da_d_l_sat_l_r_sat_r() {
        // Left has no だ and right is する: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![123])))]);
        let r = lite_sl(
            1,
            3,
            vec![seg(1, 3, Some(info_with_seq_set(vec![1157170])))],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn da_e_l_da_r_mixed() {
        // Left is only だ, right mixed: left unchanged, right reduced to the
        // non-する segment.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2089020])))],
        );
        let r = lite_sl(
            1,
            3,
            vec![
                seg(1, 3, Some(info_with_seq_set(vec![1157170]))),
                seg(1, 3, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn da_f_l_de_r_suru() {
        // Left contains で, right is する: both pass through.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2028980])))],
        );
        let r = lite_sl(
            1,
            3,
            vec![seg(1, 3, Some(info_with_seq_set(vec![1157170])))],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn da_g_l_da_then_da_de_r_suru() {
        // Left has a だ-only segment and a だ+で segment, right is する: only
        // the だ+で left × right pair survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![2089020]))),
                seg(0, 1, Some(info_with_seq_set(vec![2089020, 2028980]))),
            ],
        );
        let r = lite_sl(
            1,
            3,
            vec![seg(1, 3, Some(info_with_seq_set(vec![1157170])))],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(
            result[0].0.as_ref().unwrap().segments[0].seq_set,
            vec![2089020, 2028980]
        );
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn da_h_l_da_r_mixed_gap() {
        // Not in ichiran: unknown text lies between left and right, so the
        // pair passes through unchanged. ichiran drops the matching right
        // segment here.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2089020])))],
        );
        let r = lite_sl(
            2,
            4,
            vec![
                seg(2, 4, Some(info_with_seq_set(vec![1157170]))),
                seg(2, 4, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn da_h_l_da_r_mixed_gap_match_ichiran() {
        // Under the match_ichiran setting the rule is ichiran's: the gap
        // before the right word does not keep it.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2089020])))],
        );
        let r = lite_sl(
            2,
            4,
            vec![
                seg(2, 4, Some(info_with_seq_set(vec![1157170]))),
                seg(2, 4, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &super::under_match_ichiran(&r));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn da_i_l_info_nil_r_suru() {
        // A left segment with no info (empty sequence set) is treated as
        // qualifying, so it and the する right both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, None)]);
        let r = lite_sl(
            1,
            3,
            vec![seg(1, 3, Some(info_with_seq_set(vec![1157170])))],
        );
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert!(result[0].0.as_ref().unwrap().segments[0].seq_set.is_empty());
    }

    /// A だ-family left segment with the given display text, and a right
    /// list holding する (1157170) and 利する in kana (2062590), as in
    /// 敏感肌だったりすると.
    fn da_text_left_suru_right(left_text: &str) -> (Arc<KaniLiteSegmentList>, Arc<KaniLiteSegmentList>) {
        let mut left = seg(0, 4, Some(info_with_seq_set(vec![2089020])));
        left.text = Some(left_text.to_owned());
        let l = lite_sl(0, 4, vec![left]);
        let r = lite_sl(
            4,
            6,
            vec![
                seg(4, 6, Some(info_with_seq_set(vec![1157170]))),
                seg(4, 6, Some(info_with_seq_set(vec![2062590]))),
            ],
        );
        (l, r)
    }

    #[test]
    fn da_j_l_tari_form_r_suru() {
        // Not in ichiran: the たり form of だ (だったり) takes する.
        let (l, r) = da_text_left_suru_right("だったり");
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 2);

        // ではなかったり also takes する
        let (l, r) = da_text_left_suru_right("ではなかったり");
        let result = super::resolved(segfilter_dashi, Some(&l), &r);
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn da_k_l_other_da_forms_r_suru() {
        // Other forms of だ still drop する on the right.
        for left_text in ["だった", "だ", "だろう"] {
            let (l, r) = da_text_left_suru_right(left_text);
            let result = super::resolved(segfilter_dashi, Some(&l), &r);
            assert_eq!(result.len(), 1, "{left_text}");
            assert_eq!(result[0].1.segments.len(), 1, "{left_text}");
            assert_eq!(result[0].1.segments[0].seq_set, vec![2062590], "{left_text}");
        }
    }

    #[test]
    fn da_l_l_tari_form_r_suru_match_ichiran() {
        // Under the match_ichiran setting だったり drops する, as in ichiran.
        let (l, r) = da_text_left_suru_right("だったり");
        let result = super::resolved(segfilter_dashi, Some(&l), &super::under_match_ichiran(&r));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![2062590]);
    }
}

mod segfilter_dekiru {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: Option<KaniSegmentInfo>) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn de_a_l_nil_r_all_match() {
        // No left, whole right is 来る: right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2830009])))],
        );
        let result = super::resolved(segfilter_dekiru, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn de_b_l_nil_r_mixed() {
        // No left, right mixed: both segments pass through.
        let r = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![999]))),
                seg(0, 1, Some(info_with_seq_set(vec![2830009]))),
            ],
        );
        let result = super::resolved(segfilter_dekiru, None, &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn de_c_l_de_r_no_match() {
        // Left is 出, right is not 来る: both pass through.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![1896380])))],
        );
        let r = lite_sl(1, 2, vec![seg(1, 2, Some(info_with_seq_set(vec![999])))]);
        let result = super::resolved(segfilter_dekiru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn de_d_l_sat_l_r_sat_r() {
        // Left is not 出 and right is 来る: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![123])))]);
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![2830009])))],
        );
        let result = super::resolved(segfilter_dekiru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn de_e_l_de_r_mixed() {
        // Left is only 出, right mixed: left unchanged, right reduced to the
        // non-来る segment.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![1896380])))],
        );
        let r = lite_sl(
            1,
            2,
            vec![
                seg(1, 2, Some(info_with_seq_set(vec![2830009]))),
                seg(1, 2, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_dekiru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn de_f_l_mixed_r_mixed() {
        // Both sides mixed: two splits — the non-出 left × 来る right pair, and
        // the full-left × remaining-right pair.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![1896380]))),
                seg(0, 1, Some(info_with_seq_set(vec![888]))),
            ],
        );
        let r = lite_sl(
            1,
            2,
            vec![
                seg(1, 2, Some(info_with_seq_set(vec![2830009]))),
                seg(1, 2, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_dekiru, Some(&l), &r);
        assert_eq!(result.len(), 2);

        // First pair: non-出 left × 来る right.
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![888]);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![2830009]);

        // Second pair: full left × remaining right.
        assert_eq!(result[1].0.as_ref().unwrap().segments.len(), 2);
        assert_eq!(result[1].1.segments.len(), 1);
        assert_eq!(result[1].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn de_g_l_mixed_r_all_sat() {
        // Left mixed, whole right is 来る: only the non-出 left × right pair
        // survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![1896380]))),
                seg(0, 1, Some(info_with_seq_set(vec![888]))),
            ],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![2830009])))],
        );
        let result = super::resolved(segfilter_dekiru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![888]);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn de_h_l_info_nil_r_sat() {
        // A left segment with no info (empty sequence set) is treated as
        // qualifying, so it and the 来る right both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, None)]);
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![2830009])))],
        );
        let result = super::resolved(segfilter_dekiru, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert!(result[0].0.as_ref().unwrap().segments[0].seq_set.is_empty());
    }
}

mod apply_segfilters {
    use crate::dict::conj::ConjData;
    use crate::dict::dao::ConjProp;
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_lite_segment::KaniLiteSegment;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn cdata(conj_type: i32) -> ConjData {
        ConjData {
            seq: None,
            from: None,
            via: None,
            prop: Some(ConjProp {
                id: 0,
                conj_id: 0,
                conj_type,
                pos: String::new(),
                neg: None,
                fml: None,
            }),
            src_map: vec![],
        }
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn info_with_conj(conj: Vec<ConjData>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set: vec![],
            conj,
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: KaniSegmentInfo) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info: Some(info),
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    fn assert_seq_set_seg(seg: &Arc<KaniLiteSegment>, start: usize, end: usize, seq_set: &[i32]) {
        assert_eq!(seg.source.start, start);
        assert_eq!(seg.source.end, end);
        assert_eq!(seg.seq_set, seq_set);
        assert!(seg.conj_types.is_empty());
        assert_eq!(seg.pos, 0);
        assert_eq!(seg.kpcl, 0);
    }

    fn assert_conj_seg(seg: &Arc<KaniLiteSegment>, start: usize, end: usize, conj_type: i32) {
        assert_eq!(seg.source.start, start);
        assert_eq!(seg.source.end, end);
        assert!(seg.seq_set.is_empty());
        assert_eq!(seg.conj_types, vec![conj_type]);
        assert_eq!(seg.pos, 0);
        assert_eq!(seg.kpcl, 0);
    }

    fn assert_sl(
        sl: &KaniLiteSegmentList,
        start: usize,
        end: usize,
        matches: usize,
        n_segs: usize,
    ) {
        assert_eq!(sl.start, start);
        assert_eq!(sl.end, end);
        assert_eq!(sl.matches, matches);
        assert!(sl.top.is_none());
        assert_eq!(sl.segments.len(), n_segs);
    }

    #[test]
    fn a_nil_left_unmatched_right_identity() {
        let r = lite_sl(0, 2, vec![seg(0, 2, info_with_seq_set(vec![999]))]);
        let result = apply_segfilters(None, &r);
        assert_eq!(result.len(), 1);
        let (lp, rp) = &result[0];
        assert!(lp.is_none());
        assert_sl(rp, 0, 2, 0, 1);
        assert_seq_set_seg(&rp.segments[0], 0, 2, &[999]);
    }

    #[test]
    fn b_nil_left_aux_verb_only_right_filtered_to_empty() {
        let r = lite_sl(0, 2, vec![seg(0, 2, info_with_seq_set(vec![1342560]))]);
        let result = apply_segfilters(None, &r);
        assert!(result.is_empty());
    }

    #[test]
    fn c_adjacent_l_conj13_r_aux_verb_full_pair() {
        let l = lite_sl(0, 2, vec![seg(0, 2, info_with_conj(vec![cdata(13)]))]);
        let r = lite_sl(2, 4, vec![seg(2, 4, info_with_seq_set(vec![1342560]))]);
        let result = apply_segfilters(Some(&l), &r);
        assert_eq!(result.len(), 1);
        let (lp, rp) = &result[0];
        let lp_ref = lp.as_ref().unwrap();
        assert_sl(lp_ref, 0, 2, 0, 1);
        assert_sl(rp, 2, 4, 0, 1);
        assert_conj_seg(&lp_ref.segments[0], 0, 2, 13);
        assert_seq_set_seg(&rp.segments[0], 2, 4, &[1342560]);
    }

    #[test]
    fn d_adjacent_l_mixed_conj_r_mixed_aux_two_splits() {
        let l = lite_sl(
            0,
            2,
            vec![
                seg(0, 2, info_with_conj(vec![cdata(13)])),
                seg(0, 2, info_with_conj(vec![cdata(3)])),
            ],
        );
        let r = lite_sl(
            2,
            4,
            vec![
                seg(2, 4, info_with_seq_set(vec![1342560])),
                seg(2, 4, info_with_seq_set(vec![999])),
            ],
        );
        let result = apply_segfilters(Some(&l), &r);
        assert_eq!(result.len(), 2);

        let (lp0, rp0) = &result[0];
        let lp0_ref = lp0.as_ref().unwrap();
        assert_sl(lp0_ref, 0, 2, 0, 1);
        assert_sl(rp0, 2, 4, 0, 1);
        assert_conj_seg(&lp0_ref.segments[0], 0, 2, 13);
        assert_seq_set_seg(&rp0.segments[0], 2, 4, &[1342560]);

        let (lp1, rp1) = &result[1];
        let lp1_ref = lp1.as_ref().unwrap();
        assert_sl(lp1_ref, 0, 2, 0, 2);
        assert_sl(rp1, 2, 4, 0, 1);
        assert_conj_seg(&lp1_ref.segments[0], 0, 2, 13);
        assert_conj_seg(&lp1_ref.segments[1], 0, 2, 3);
        assert_seq_set_seg(&rp1.segments[0], 2, 4, &[999]);
    }

    #[test]
    fn e_nil_left_n_only_right_filtered() {
        let r = lite_sl(0, 1, vec![seg(0, 1, info_with_seq_set(vec![2139720]))]);
        let result = apply_segfilters(None, &r);
        assert_eq!(result.len(), 1);
        let (lp, rp) = &result[0];
        assert!(lp.is_none());
        assert_sl(rp, 0, 1, 0, 1);
        assert_seq_set_seg(&rp.segments[0], 0, 1, &[2139720]);
    }
}

mod segfilter_honorific {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: Option<KaniSegmentInfo>) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn h_a_l_nil_r_all_honor_empty() {
        // No left, whole right is honorific: result is empty.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![1247260])))],
        );
        let result = super::resolved(segfilter_honorific, None, &r);
        assert!(result.is_empty());
    }

    #[test]
    fn h_b_l_nil_r_mixed() {
        // No left, right mixed: only the non-honorific segment survives.
        let r = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![1247260]))),
                seg(0, 1, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_honorific, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn h_c_l_nil_r_no_match() {
        // No left, right has no honorific: right passes through.
        let r = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let result = super::resolved(segfilter_honorific, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn h_d_l_not_noun_r_honor() {
        // Left is not a noun particle, right is honorific: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![1247260])))],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn h_e_l_is_noun_r_honor_empty() {
        // Left is a noun particle, right is honorific: result is empty.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2028920])))],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![1247260])))],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn h_f_l_is_noun_r_mixed() {
        // Left is a noun particle, right mixed: left unchanged, right reduced
        // to the non-honorific segment.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2028920])))],
        );
        let r = lite_sl(
            1,
            2,
            vec![
                seg(1, 2, Some(info_with_seq_set(vec![1247260]))),
                seg(1, 2, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
        assert_eq!(result[0].1.segments[0].seq_set, vec![999]);
    }

    #[test]
    fn h_g_l_mixed_r_honor() {
        // Left mixes a noun particle with a non-noun, right is honorific: only
        // the non-noun left × right pair survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![2028920]))),
                seg(0, 1, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![1247260])))],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn h_h_gap_r_mixed() {
        // Not in ichiran: unknown text lies between left and right, so the
        // pair passes through unchanged. ichiran drops the matching right
        // segment here.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let r = lite_sl(
            2,
            3,
            vec![
                seg(2, 3, Some(info_with_seq_set(vec![1247260]))),
                seg(2, 3, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 2);
    }

    #[test]
    fn h_h_gap_r_mixed_match_ichiran() {
        // Under the match_ichiran setting the rule is ichiran's: the gap
        // before the right word does not keep it.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let r = lite_sl(
            2,
            3,
            vec![
                seg(2, 3, Some(info_with_seq_set(vec![1247260]))),
                seg(2, 3, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &super::under_match_ichiran(&r));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn h_i_gap_r_all_honor_empty() {
        // Not in ichiran: unknown text lies between left and right, so the
        // pair passes through unchanged. ichiran drops the matching right
        // segment here.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let r = lite_sl(
            2,
            3,
            vec![seg(2, 3, Some(info_with_seq_set(vec![1247260])))],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn h_i_gap_r_all_honor_empty_match_ichiran() {
        // Under the match_ichiran setting the rule is ichiran's: the gap
        // before the right word does not keep it.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let r = lite_sl(
            2,
            3,
            vec![seg(2, 3, Some(info_with_seq_set(vec![1247260])))],
        );
        let result = super::resolved(segfilter_honorific, Some(&l), &super::under_match_ichiran(&r));
        assert!(result.is_empty());
    }
}

mod segfilter_mononi {
    use crate::dict::grammar::segfilter::*;
    use crate::dict::dao::KanaText;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::dao::SimpleText;

    fn dummy_word() -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq: 0,
            text: String::new().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn info_with_seq_set(seq_set: Vec<i32>) -> KaniSegmentInfo {
        KaniSegmentInfo {
            posi: vec![],
            seq_set,
            conj: vec![],
            common: None,
            score_info: KaniScoreInfo {
                prop_score: 0,
                kanji_break: vec![],
                use_length_bonus: 0,
                split_info: KaniSplitInfo::None,
            },
            kpcl: (false, false, false, false),
        }
    }

    fn seg(start: usize, end: usize, info: Option<KaniSegmentInfo>) -> Segment {
        Segment {
            start,
            end,
            word: dummy_word(),
            score: None,
            info,
            top: None,
            text: None,
        }
    }

    fn lite_sl(start: usize, end: usize, segments: Vec<Segment>) -> Arc<KaniLiteSegmentList> {
        Arc::new(KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: segments.into_iter().map(std::sync::Arc::new).collect(),
            start,
            end,
            top: None,
            matches: 0,
        }))
    }

    #[test]
    fn m_a_l_nil_r_mononi_pass_through() {
        // No left, right is ものに: right passes through.
        let r = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![1009980])))],
        );
        let result = super::resolved(segfilter_mononi, None, &r);
        assert_eq!(result.len(), 1);
        assert!(result[0].0.is_none());
        assert_eq!(result[0].1.segments.len(), 1);
    }

    #[test]
    fn m_b_l_not_mo_r_mononi() {
        // Left is not も, right is ものに: both pass through.
        let l = lite_sl(0, 1, vec![seg(0, 1, Some(info_with_seq_set(vec![999])))]);
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![1009980])))],
        );
        let result = super::resolved(segfilter_mononi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
    }

    #[test]
    fn m_c_l_mo_r_mononi_empty() {
        // Left is も, right is ものに: result is empty.
        let l = lite_sl(
            0,
            1,
            vec![seg(0, 1, Some(info_with_seq_set(vec![2028940])))],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![1009980])))],
        );
        let result = super::resolved(segfilter_mononi, Some(&l), &r);
        assert!(result.is_empty());
    }

    #[test]
    fn m_d_l_mixed_mo_r_mononi() {
        // Left mixes も with a non-も word, right is ものに: only the non-も
        // left × right pair survives.
        let l = lite_sl(
            0,
            1,
            vec![
                seg(0, 1, Some(info_with_seq_set(vec![2028940]))),
                seg(0, 1, Some(info_with_seq_set(vec![999]))),
            ],
        );
        let r = lite_sl(
            1,
            2,
            vec![seg(1, 2, Some(info_with_seq_set(vec![1009980])))],
        );
        let result = super::resolved(segfilter_mononi, Some(&l), &r);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments.len(), 1);
        assert_eq!(result[0].0.as_ref().unwrap().segments[0].seq_set, vec![999]);
        assert_eq!(result[0].1.segments.len(), 1);
    }
}

/// Rules that are not in ichiran: the unknown-text exception of five "must
/// not follow" rules, and the four filters for ものの, the particle もの,
/// one-kana words lengthened with ー, and らしい after the plural ら.
mod kani_rules {
    use super::under_match_ichiran;
    use crate::dict::conj::ConjData;
    use crate::dict::dao::{ConjProp, KanaText, SimpleText};
    use crate::dict::grammar::segfilter::*;
    use crate::dict::kani_word::KaniWordDispatchEnum;
    use crate::dict::kani_word_cover::KaniWordCover;
    use crate::dict::path::SegmentList;
    use crate::dict::scoring::score::{KaniScoreInfo, KaniSegmentInfo, KaniSplitInfo, Segment};
    use crate::dict::text_classes::{CompoundText, ScoreMod};

    type Splits = Option<Vec<(Option<Arc<KaniLiteSegmentList>>, Arc<KaniLiteSegmentList>)>>;

    /// One candidate word of a segment list. A conjugated form carries the
    /// entry id of its dictionary form here; the ids of the forms
    /// themselves change with every archive build.
    ///
    /// Candidate {
    ///     text: "関係者ら",
    ///     seq: 1215850,
    ///     tags: &["n"],
    ///     conj_types: &[],
    ///     compound_end: Some(("ら", 2067770)),   // last part of a compound
    /// }
    #[derive(Clone, Copy)]
    struct Candidate {
        text: &'static str,
        seq: i32,
        tags: &'static [&'static str],
        conj_types: &'static [i32],
        compound_end: Option<(&'static str, i32)>,
    }

    /// A word with an entry and nothing else.
    const fn word(text: &'static str, seq: i32) -> Candidate {
        Candidate { text, seq, tags: &[], conj_types: &[], compound_end: None }
    }

    /// A noun entry.
    const fn noun(text: &'static str, seq: i32) -> Candidate {
        Candidate { text, seq, tags: &["n"], conj_types: &[], compound_end: None }
    }

    /// Some word no rule knows.
    const OTHER: Candidate = word("x", 999);

    fn kana(text: &str, seq: i32) -> KaniWordDispatchEnum {
        KaniWordDispatchEnum::Kana(KanaText {
            id: 0,
            seq,
            text: text.to_string().into(),
            ord: 0,
            common: None,
            common_tags: String::new().into(),
            conjugate_p: false,
            nokanji: false,
            best_kanji: None,
            state: SimpleText::default(),
        })
    }

    fn segment(start: usize, end: usize, candidate: &Candidate) -> Segment {
        let word = match candidate.compound_end {
            None => kana(candidate.text, candidate.seq),
            Some((end_text, end_seq)) => {
                let head_length = candidate.text.len() - end_text.len();
                let words = vec![
                    kana(&candidate.text[..head_length], candidate.seq),
                    kana(end_text, end_seq),
                ];
                KaniWordDispatchEnum::Compound(CompoundText {
                    text: candidate.text.to_string(),
                    kana: candidate.text.to_string(),
                    primary: Box::new(words[0].clone()),
                    words,
                    score_base: None,
                    score_mod: ScoreMod::Single(0),
                })
            }
        };
        let conj = candidate
            .conj_types
            .iter()
            .map(|conj_type| ConjData {
                seq: None,
                from: None,
                via: None,
                prop: Some(ConjProp {
                    id: 0,
                    conj_id: 0,
                    conj_type: *conj_type,
                    pos: String::new(),
                    neg: None,
                    fml: None,
                }),
                src_map: vec![],
            })
            .collect();
        Segment {
            start,
            end,
            word,
            score: None,
            info: Some(KaniSegmentInfo {
                posi: candidate.tags.iter().map(|tag| tag.to_string()).collect(),
                seq_set: vec![candidate.seq],
                conj,
                common: None,
                score_info: KaniScoreInfo {
                    prop_score: 0,
                    kanji_break: vec![],
                    use_length_bonus: 0,
                    split_info: KaniSplitInfo::None,
                },
                kpcl: (false, false, false, false),
            }),
            top: None,
            text: None,
        }
    }

    /// A segment list at `start`-`end`. `cover` holds the (start, end) of
    /// every word of the chunk, as the path search attaches it; `None` is a
    /// list outside the path search.
    fn list(
        start: usize,
        end: usize,
        candidates: &[Candidate],
        cover: Option<&[(usize, usize)]>,
    ) -> Arc<KaniLiteSegmentList> {
        let mut lite = KaniLiteSegmentList::from_segment_list(&SegmentList {
            segments: candidates
                .iter()
                .map(|candidate| Arc::new(segment(start, end, candidate)))
                .collect(),
            start,
            end,
            top: None,
            matches: 0,
        });
        lite.word_cover = cover.map(|words| Arc::new(KaniWordCover::new(words.iter().copied(), 8)));
        Arc::new(lite)
    }

    /// One lite segment of `candidate`.
    fn lite(candidate: &Candidate) -> Arc<KaniLiteSegment> {
        Arc::clone(&list(0, 1, &[*candidate], None).segments[0])
    }

    /// The entry ids left on the right side of each pair of `splits`.
    fn right_seqs(splits: &Splits) -> Vec<Vec<i32>> {
        splits
            .as_ref()
            .expect("the rule rewrote the pair")
            .iter()
            .map(|(_left, right)| right.segments.iter().map(|segment| segment.seq_set[0]).collect())
            .collect()
    }

    /// The entry ids left on the left side of each pair of `splits`.
    fn left_seqs(splits: &Splits) -> Vec<Vec<i32>> {
        splits
            .as_ref()
            .expect("the rule rewrote the pair")
            .iter()
            .map(|(left, _right)| {
                left.as_ref()
                    .map(|left| left.segments.iter().map(|segment| segment.seq_set[0]).collect())
                    .unwrap_or_default()
            })
            .collect()
    }

    mod must_not_follow {
        use super::*;

        /// The five rules with the unknown-text exception.
        ///
        /// MustNotFollow {
        ///     name: "dashi",
        ///     rule: segfilter_dashi,
        ///     right: word("する", 1157170),   // the word the rule can drop
        ///     blocker: word("だ", 2089020),   // the word it must not follow
        ///     keeps_first_word: true,          // ichiran keeps `right` with nothing before it
        /// }
        struct MustNotFollow {
            name: &'static str,
            rule: SegFilter,
            right: Candidate,
            blocker: Candidate,
            keeps_first_word: bool,
        }

        const RULES: &[MustNotFollow] = &[
            MustNotFollow {
                name: "dashi",
                rule: segfilter_dashi,
                right: word("する", 1157170),
                blocker: word("だ", 2089020),
                keeps_first_word: true,
            },
            MustNotFollow {
                name: "totte",
                rule: segfilter_totte,
                right: word("って", 2086960),
                blocker: word("と", 1008490),
                keeps_first_word: true,
            },
            MustNotFollow {
                name: "janai",
                rule: segfilter_janai,
                right: word("ない", 1529520),
                blocker: Candidate {
                    text: "では",
                    seq: 2028980,
                    tags: &[],
                    conj_types: &[],
                    compound_end: Some(("は", 2028920)),
                },
                keeps_first_word: true,
            },
            MustNotFollow {
                name: "toomou",
                rule: segfilter_toomou,
                right: word("思う", 1589350),
                blocker: word("何だと", 2837117),
                keeps_first_word: true,
            },
            MustNotFollow {
                name: "honorific",
                rule: segfilter_honorific,
                right: word("君", 1247260),
                blocker: word("は", 2028920),
                keeps_first_word: false,
            },
        ];

        /// 0-1 a word, 1-2 nothing, 2-3 the right word.
        const HOLE_AT_1: &[(usize, usize)] = &[(0, 1), (2, 3)];
        /// 0-1, 1-2 and 2-3 are all words.
        const NO_HOLE: &[(usize, usize)] = &[(0, 1), (1, 2), (2, 3)];
        /// 0-2 nothing, 2-3 the right word.
        const HOLE_AT_0: &[(usize, usize)] = &[(2, 3)];

        #[test]
        fn word_after_unknown_text_is_kept() {
            for case in RULES {
                let left = list(0, 1, &[OTHER], Some(HOLE_AT_1));
                let right = list(2, 3, &[case.right, OTHER], Some(HOLE_AT_1));
                assert!((case.rule)(Some(&left), &right).is_none(), "{}", case.name);
            }
        }

        /// The path skipped a word at 1-2: no unknown text, so the right
        /// word is dropped as in ichiran.
        #[test]
        fn word_after_skipped_words_is_dropped() {
            for case in RULES {
                let left = list(0, 1, &[OTHER], Some(NO_HOLE));
                let right = list(2, 3, &[case.right, OTHER], Some(NO_HOLE));
                let splits = (case.rule)(Some(&left), &right);
                assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);
                assert_eq!(left_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);

                // nothing else to keep on the right: the pair goes
                let right = list(2, 3, &[case.right], Some(NO_HOLE));
                let splits = (case.rule)(Some(&left), &right);
                assert_eq!(splits.map(|pairs| pairs.len()), Some(0), "{}", case.name);
            }
        }

        #[test]
        fn word_after_unknown_text_that_starts_the_chunk_is_kept() {
            for case in RULES {
                let right = list(2, 3, &[case.right, OTHER], Some(HOLE_AT_0));
                assert!((case.rule)(None, &right).is_none(), "{}", case.name);
            }
        }

        /// Words cover 0-2 and the path skipped them: the right word is the
        /// first on the path, and each rule does what it does in ichiran.
        #[test]
        fn first_word_after_skipped_words_follows_ichiran() {
            for case in RULES {
                let cover: &[(usize, usize)] = &[(0, 2), (2, 3)];
                let right = list(2, 3, &[case.right, OTHER], Some(cover));
                let splits = (case.rule)(None, &right);
                if case.keeps_first_word {
                    assert!(splits.is_none(), "{}", case.name);
                } else {
                    assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);
                }
            }
        }

        #[test]
        fn first_word_of_the_chunk_follows_ichiran() {
            for case in RULES {
                let cover: &[(usize, usize)] = &[(0, 1)];
                let right = list(0, 1, &[case.right, OTHER], Some(cover));
                let splits = (case.rule)(None, &right);
                if case.keeps_first_word {
                    assert!(splits.is_none(), "{}", case.name);
                } else {
                    assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);
                }
            }
        }

        /// Right after the word it must not follow, the right word is
        /// dropped, with a cover table attached as in the path search.
        #[test]
        fn word_right_after_its_blocker_is_dropped() {
            for case in RULES {
                let cover: &[(usize, usize)] = &[(0, 2), (2, 3)];
                let left = list(0, 2, &[case.blocker], Some(cover));
                let right = list(2, 3, &[case.right, OTHER], Some(cover));
                let splits = (case.rule)(Some(&left), &right);
                assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);
            }
        }

        #[test]
        fn word_right_after_any_other_word_is_kept() {
            for case in RULES {
                let cover: &[(usize, usize)] = &[(0, 2), (2, 3)];
                let left = list(0, 2, &[OTHER], Some(cover));
                let right = list(2, 3, &[case.right, OTHER], Some(cover));
                assert!((case.rule)(Some(&left), &right).is_none(), "{}", case.name);
            }
        }

        /// A list built outside the path search has no cover table; any gap
        /// before it counts as unknown text.
        #[test]
        fn without_a_cover_table_a_gap_is_unknown_text() {
            for case in RULES {
                let left = list(0, 1, &[OTHER], None);
                let right = list(2, 3, &[case.right, OTHER], None);
                assert!((case.rule)(Some(&left), &right).is_none(), "{}", case.name);
            }
        }

        /// Under the match_ichiran setting the five rules drop their word
        /// after unknown text, as ichiran does. The path search attaches no
        /// cover table then.
        #[test]
        fn word_after_unknown_text_is_dropped_under_match_ichiran() {
            for case in RULES {
                let left = under_match_ichiran(&list(0, 1, &[OTHER], None));
                let right = under_match_ichiran(&list(2, 3, &[case.right, OTHER], None));
                let splits = (case.rule)(Some(&left), &right);
                assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);
            }
        }

        /// Unknown text that starts the chunk: under the match_ichiran
        /// setting each rule does what it does in ichiran with nothing
        /// before the word.
        #[test]
        fn word_after_unknown_text_that_starts_the_chunk_follows_ichiran_under_match_ichiran() {
            for case in RULES {
                let right = under_match_ichiran(&list(2, 3, &[case.right, OTHER], None));
                let splits = (case.rule)(None, &right);
                if case.keeps_first_word {
                    assert!(splits.is_none(), "{}", case.name);
                } else {
                    assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]], "{}", case.name);
                }
            }
        }

        /// The rules without the exception still drop their word after
        /// unknown text: ん (segfilter-n) and のに after も (segfilter-mononi).
        #[test]
        fn rules_without_the_exception_drop_after_unknown_text() {
            let left = list(0, 1, &[OTHER], Some(HOLE_AT_1));
            let right = list(2, 3, &[word("ん", 2139720), OTHER], Some(HOLE_AT_1));
            let splits = segfilter_n(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]]);

            let right = list(2, 3, &[word("のに", 1009980), OTHER], Some(HOLE_AT_1));
            let splits = segfilter_mononi(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]]);
        }
    }

    mod mono_no {
        use super::*;

        const MONO_NO: Candidate = word("ものの", 2029030);
        const NEKOMIMI: Candidate = noun("猫耳", 2466380);
        /// 違う, as in 年度によって違うものの
        const CHIGAU: Candidate = Candidate {
            text: "違う",
            seq: 1158880,
            tags: &["v5u", "vi"],
            conj_types: &[],
            compound_end: None,
        };
        /// 成功 + した, as in 成功したものの
        const SEIKOU_SHITA: Candidate = Candidate {
            text: "成功した",
            seq: 1375690,
            tags: &["n"],
            conj_types: &[],
            compound_end: Some(("した", 1157170)),
        };
        /// 遊び: a noun entry that is also the continuative of 遊ぶ.
        const ASOBI: Candidate = Candidate {
            text: "遊び",
            seq: 1542070,
            tags: &["n"],
            conj_types: &[13],
            compound_end: None,
        };

        #[test]
        fn bare_noun_has_a_noun_tag_and_is_no_form_or_compound() {
            assert!(kani_is_bare_noun(&lite(&NEKOMIMI)));
            assert!(kani_is_bare_noun(&lite(&Candidate {
                text: "有名",
                seq: 1541620,
                tags: &["adj-na"],
                conj_types: &[],
                compound_end: None,
            })));
            // a noun that carries a conjugation
            assert!(!kani_is_bare_noun(&lite(&ASOBI)));
            // a compound
            assert!(!kani_is_bare_noun(&lite(&SEIKOU_SHITA)));
            // no noun tag
            assert!(!kani_is_bare_noun(&lite(&CHIGAU)));
            assert!(!kani_is_bare_noun(&lite(&OTHER)));
        }

        #[test]
        fn mono_no_after_a_verb_a_compound_or_a_conjugated_noun_is_kept() {
            for candidate in [CHIGAU, SEIKOU_SHITA, ASOBI] {
                let left = list(0, 2, &[candidate], None);
                let right = list(2, 5, &[MONO_NO], None);
                assert!(kani_segfilter_mono_no(Some(&left), &right).is_none(), "{}", candidate.text);
            }
        }

        /// Under the match_ichiran setting the rule passes every pair.
        #[test]
        fn mono_no_rule_is_off_under_match_ichiran() {
            let left = list(0, 2, &[NEKOMIMI], None);
            let right = under_match_ichiran(&list(2, 5, &[MONO_NO, OTHER], None));
            assert!(kani_segfilter_mono_no(Some(&left), &right).is_none());
            let right = under_match_ichiran(&list(0, 3, &[MONO_NO, OTHER], None));
            assert!(kani_segfilter_mono_no(None, &right).is_none());
        }

        #[test]
        fn mono_no_after_a_bare_noun_is_dropped() {
            let left = list(0, 2, &[NEKOMIMI], None);
            let right = list(2, 5, &[MONO_NO, OTHER], None);
            let splits = kani_segfilter_mono_no(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]]);
        }

        /// The left side is tied between a bare noun and a verb: ものの
        /// stays only with the verb.
        #[test]
        fn mono_no_is_paired_with_the_left_words_that_allow_it() {
            let left = list(0, 2, &[NEKOMIMI, CHIGAU], None);
            let right = list(2, 5, &[MONO_NO, OTHER], None);
            let splits = kani_segfilter_mono_no(Some(&left), &right);
            assert_eq!(left_seqs(&splits), vec![vec![CHIGAU.seq], vec![NEKOMIMI.seq, CHIGAU.seq]]);
            assert_eq!(right_seqs(&splits), vec![vec![MONO_NO.seq], vec![OTHER.seq]]);
        }

        #[test]
        fn mono_no_with_nothing_or_a_gap_before_it_is_dropped() {
            let right = list(0, 3, &[MONO_NO, OTHER], None);
            assert_eq!(right_seqs(&kani_segfilter_mono_no(None, &right)), vec![vec![OTHER.seq]]);

            let left = list(0, 2, &[CHIGAU], None);
            let right = list(3, 6, &[MONO_NO, OTHER], None);
            assert_eq!(right_seqs(&kani_segfilter_mono_no(Some(&left), &right)), vec![vec![OTHER.seq]]);
        }

        #[test]
        fn other_words_pass_the_mono_no_rule() {
            let left = list(0, 2, &[NEKOMIMI], None);
            let right = list(2, 4, &[noun("もの", 1502390)], None);
            assert!(kani_segfilter_mono_no(Some(&left), &right).is_none());
        }
    }

    mod mo_nodesu {
        use super::*;

        const PARTICLE_MO: Candidate = word("も", 2028940);
        const NODESU: Candidate = word("のです", 2087820);
        const SEIZOU_SARETA: Candidate = word("製造された", 1392950);

        #[test]
        fn nodesu_right_after_particle_mo_is_dropped() {
            // 製造された + も + のです
            let left = list(5, 6, &[PARTICLE_MO], None);
            let right = list(6, 9, &[NODESU, OTHER], None);
            let splits = kani_segfilter_mo_nodesu(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]]);
        }

        /// The left side is tied between も and another word: のです stays
        /// only with the other word.
        #[test]
        fn nodesu_is_paired_with_the_left_words_that_allow_it() {
            let left = list(5, 6, &[PARTICLE_MO, OTHER], None);
            let right = list(6, 9, &[NODESU, OTHER], None);
            let splits = kani_segfilter_mo_nodesu(Some(&left), &right);
            assert_eq!(left_seqs(&splits), vec![vec![OTHER.seq], vec![PARTICLE_MO.seq, OTHER.seq]]);
            assert_eq!(right_seqs(&splits), vec![vec![NODESU.seq], vec![OTHER.seq]]);
        }

        #[test]
        fn nodesu_after_other_words_nothing_or_a_gap_is_kept() {
            let left = list(0, 5, &[SEIZOU_SARETA], None);
            let right = list(5, 8, &[NODESU], None);
            assert!(kani_segfilter_mo_nodesu(Some(&left), &right).is_none());
            let right = list(0, 3, &[NODESU], None);
            assert!(kani_segfilter_mo_nodesu(None, &right).is_none());
            let left = list(4, 5, &[PARTICLE_MO], None);
            let right = list(6, 9, &[NODESU], None);
            assert!(kani_segfilter_mo_nodesu(Some(&left), &right).is_none());
        }

        #[test]
        fn other_words_after_particle_mo_are_kept() {
            // 何年 + も + のち
            let left = list(2, 3, &[PARTICLE_MO], None);
            let right = list(3, 5, &[noun("のち", 1257870)], None);
            assert!(kani_segfilter_mo_nodesu(Some(&left), &right).is_none());
        }

        /// Under the match_ichiran setting the rule passes every pair.
        #[test]
        fn mo_nodesu_rule_is_off_under_match_ichiran() {
            let left = list(5, 6, &[PARTICLE_MO], None);
            let right = under_match_ichiran(&list(6, 9, &[NODESU, OTHER], None));
            assert!(kani_segfilter_mo_nodesu(Some(&left), &right).is_none());
        }
    }

    mod mono_particle {
        use super::*;

        const MONO_PARTICLE: Candidate = word("もの", 2780660);
        const MONO_NOUN: Candidate = noun("もの", 1502390);
        const DA: Candidate = word("だ", 2089020);

        #[test]
        fn copula_and_polite_endings_are_recognised() {
            for candidate in [
                DA,
                word("んだ", 2849387),
                word("なんだ", 2140410),
                word("です", 1628500),
                word("なんです", 2683060),
                word("あります", 1296400),
                word("ありません", 1296400),
            ] {
                assert!(kani_ends_in_copula_or_polite_form(&lite(&candidate)), "{}", candidate.text);
            }
            for candidate in [
                word("遊んだ", 1542160),   // a past form that ends in だ
                word("だった", 2819970),
                word("大統領", 1414650),
                word("ない", 1529520),
                MONO_NOUN,
            ] {
                assert!(!kani_ends_in_copula_or_polite_form(&lite(&candidate)), "{}", candidate.text);
            }
        }

        #[test]
        fn particle_after_a_copula_is_kept() {
            let left = list(0, 1, &[DA], None);
            let right = list(1, 3, &[MONO_PARTICLE, MONO_NOUN], None);
            assert!(kani_segfilter_mono_particle(Some(&left), &right).is_none());
        }

        /// Under the match_ichiran setting the rule passes every pair.
        #[test]
        fn mono_particle_rule_is_off_under_match_ichiran() {
            let left = list(0, 1, &[word("の", 1469800)], None);
            let right = under_match_ichiran(&list(1, 3, &[MONO_PARTICLE, MONO_NOUN], None));
            assert!(kani_segfilter_mono_particle(Some(&left), &right).is_none());
            let right = under_match_ichiran(&list(0, 2, &[MONO_PARTICLE, MONO_NOUN], None));
            assert!(kani_segfilter_mono_particle(None, &right).is_none());
        }

        /// 単行本化 + の + もの
        #[test]
        fn particle_after_any_other_word_is_dropped_and_the_noun_stays() {
            let left = list(0, 1, &[word("の", 1469800)], None);
            let right = list(1, 3, &[MONO_PARTICLE, MONO_NOUN], None);
            let splits = kani_segfilter_mono_particle(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![MONO_NOUN.seq]]);
        }

        #[test]
        fn particle_with_nothing_or_a_gap_before_it_is_dropped() {
            let right = list(0, 2, &[MONO_PARTICLE, MONO_NOUN], None);
            assert_eq!(right_seqs(&kani_segfilter_mono_particle(None, &right)), vec![vec![MONO_NOUN.seq]]);

            let left = list(0, 1, &[DA], None);
            let right = list(2, 4, &[MONO_PARTICLE, MONO_NOUN], None);
            assert_eq!(
                right_seqs(&kani_segfilter_mono_particle(Some(&left), &right)),
                vec![vec![MONO_NOUN.seq]]
            );
        }

        /// The もん spelling of the same entry is not touched.
        #[test]
        fn mon_spelling_passes_the_rule() {
            let left = list(0, 4, &[word("知らない", 1420470)], None);
            let right = list(4, 6, &[word("もん", 2780660)], None);
            assert!(kani_segfilter_mono_particle(Some(&left), &right).is_none());
        }

        #[test]
        fn noun_mono_passes_the_rule() {
            let left = list(0, 1, &[word("の", 1469800)], None);
            let right = list(1, 3, &[MONO_NOUN], None);
            assert!(kani_segfilter_mono_particle(Some(&left), &right).is_none());
        }
    }

    mod short_long_vowel_word {
        use super::*;

        const AA: Candidate = word("あー", 1565440);
        const NEE_PARTICLE: Candidate = word("ねー", 2029080);

        #[test]
        fn one_hiragana_plus_long_vowel_marks_is_a_short_long_vowel_word() {
            for candidate in [
                AA,
                word("えー", 1001140),
                word("はー", 2069620),
                word("もー", 1012480),
                word("あーー", 1565440),
            ] {
                assert!(kani_is_short_long_vowel_word(&lite(&candidate)), "{}", candidate.text);
            }
            for candidate in [
                NEE_PARTICLE,
                word("ねー", 2841117),   // colloquial ない
                word("なー", 2029110),
                word("よー", 2853599),
                word("うーん", 2002400),
                word("おーい", 2853873),
                word("アー", 1565440),   // katakana
                word("あ", 999),
                word("ー", 999),
                word("あーあ", 2205270),
            ] {
                assert!(!kani_is_short_long_vowel_word(&lite(&candidate)), "{}", candidate.text);
            }
        }

        /// わー, the particle わ stretched with ー: a proxy for わ.
        fn stretched_wa() -> Arc<KaniLiteSegment> {
            use crate::dict::kani_word::KaniSimpleTextDispatchEnum;
            use crate::dict::text_classes::ProxyText;
            let source = match kana("わ", 2029100) {
                KaniWordDispatchEnum::Kana(row) => KaniSimpleTextDispatchEnum::Kana(row),
                other => panic!("not a kana word: {other:?}"),
            };
            let mut stretched = segment(1, 3, &word("わー", 2029100));
            stretched.word = KaniWordDispatchEnum::Proxy(ProxyText {
                text: "わー".to_string(),
                kana: "わー".to_string(),
                source: Box::new(source),
                state: SimpleText::default(),
            });
            let list = KaniLiteSegmentList::from_segment_list(&SegmentList {
                segments: vec![Arc::new(stretched)],
                start: 1,
                end: 3,
                top: None,
                matches: 0,
            });
            Arc::clone(&list.segments[0])
        }

        #[test]
        fn stretched_particle_is_not_a_short_long_vowel_word() {
            assert!(!kani_is_short_long_vowel_word(&stretched_wa()));
        }

        #[test]
        fn short_long_vowel_word_that_starts_the_chunk_is_kept() {
            let right = list(0, 2, &[AA], None);
            assert!(kani_segfilter_short_long_vowel_word(None, &right).is_none());
        }

        /// Under the match_ichiran setting the rule passes every pair.
        #[test]
        fn short_long_vowel_word_rule_is_off_under_match_ichiran() {
            let left = list(0, 3, &[noun("作曲家", 1297660)], None);
            let right = under_match_ichiran(&list(3, 5, &[word("はー", 2069620), OTHER], None));
            assert!(kani_segfilter_short_long_vowel_word(Some(&left), &right).is_none());
            let right = under_match_ichiran(&list(2, 4, &[AA, OTHER], None));
            assert!(kani_segfilter_short_long_vowel_word(None, &right).is_none());
        }

        /// 作曲家 + は + ー: はー right after 作曲家
        #[test]
        fn short_long_vowel_word_after_a_word_is_dropped() {
            let left = list(0, 3, &[noun("作曲家", 1297660)], None);
            let right = list(3, 5, &[word("はー", 2069620), OTHER], None);
            let splits = kani_segfilter_short_long_vowel_word(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]]);

            let right = list(3, 5, &[word("はー", 2069620)], None);
            let splits = kani_segfilter_short_long_vowel_word(Some(&left), &right);
            assert_eq!(splits.map(|pairs| pairs.len()), Some(0));
        }

        #[test]
        fn short_long_vowel_word_after_unknown_text_is_dropped() {
            // unknown text at 0-2, nothing on the path before the word
            let right = list(2, 4, &[AA, OTHER], None);
            assert_eq!(
                right_seqs(&kani_segfilter_short_long_vowel_word(None, &right)),
                vec![vec![OTHER.seq]]
            );
            // a word, unknown text, then the word
            let left = list(0, 1, &[OTHER], None);
            let right = list(3, 5, &[AA, OTHER], None);
            assert_eq!(
                right_seqs(&kani_segfilter_short_long_vowel_word(Some(&left), &right)),
                vec![vec![OTHER.seq]]
            );
        }

        #[test]
        fn lengthened_particle_after_a_word_is_kept() {
            let left = list(0, 3, &[word("だから", 1007310)], None);
            let right = list(3, 5, &[NEE_PARTICLE], None);
            assert!(kani_segfilter_short_long_vowel_word(Some(&left), &right).is_none());
        }
    }

    mod semi_final {
        use super::*;
        use crate::dict::grammar::segfilter::penalty_semi_final;

        const MONO_KA: Candidate = word("ものか", 2130440);
        const MONO_NO: Candidate = word("ものの", 2029030);
        /// ね, a semi-final particle in ichiran as well
        const NE: Candidate = word("ね", 2029080);

        /// ものか and ものの followed by a word get the "semi-final not
        /// final" penalty with kaniran's differences on.
        #[test]
        fn kaniran_final_particles_are_semi_final() {
            for candidate in [MONO_KA, MONO_NO] {
                let left = list(0, 3, &[candidate], None);
                let right = list(3, 4, &[OTHER], None);
                let penalty = penalty_semi_final(&left, &right);
                assert_eq!(penalty.map(|synergy| synergy.score), Some(-15), "{}", candidate.text);
            }
        }

        /// Under the match_ichiran setting they are not, as in ichiran.
        #[test]
        fn kaniran_final_particles_are_not_semi_final_under_match_ichiran() {
            for candidate in [MONO_KA, MONO_NO] {
                let left = under_match_ichiran(&list(0, 3, &[candidate], None));
                let right = under_match_ichiran(&list(3, 4, &[OTHER], None));
                assert!(penalty_semi_final(&left, &right).is_none(), "{}", candidate.text);
            }
        }

        /// ichiran's own semi-final particles keep the penalty either way.
        #[test]
        fn ichiran_semi_final_particles_keep_the_penalty_under_both_settings() {
            let left = list(0, 1, &[NE], None);
            let right = list(1, 2, &[OTHER], None);
            assert_eq!(penalty_semi_final(&left, &right).map(|synergy| synergy.score), Some(-15));
            let left = under_match_ichiran(&left);
            let right = under_match_ichiran(&right);
            assert_eq!(penalty_semi_final(&left, &right).map(|synergy| synergy.score), Some(-15));
        }
    }

    mod rashii_tail {
        use super::*;

        const SHII: Candidate = word("しい", 2684620);
        /// 関係者 + ら
        const KANKEISHA_RA: Candidate = Candidate {
            text: "関係者ら",
            seq: 1215850,
            tags: &["n"],
            conj_types: &[],
            compound_end: Some(("ら", 2067770)),
        };
        const HANAYOME: Candidate = noun("花嫁", 1194570);

        #[test]
        fn rashii_tails_are_the_endings_of_rashii() {
            for text in ["しい", "しく", "しさ", "しき", "しきもの", "しからぬ", "しかった", "しければ"] {
                assert!(kani_is_rashii_tail(&lite(&word(text, 999))), "{text}");
            }
            for text in ["し", "した", "して", "しか", "しかし", "しける", "しも", "らしい", "いしい"] {
                assert!(!kani_is_rashii_tail(&lite(&word(text, 999))), "{text}");
            }
        }

        /// Under the match_ichiran setting the rule passes every pair.
        #[test]
        fn rashii_tail_rule_is_off_under_match_ichiran() {
            let left = list(0, 4, &[KANKEISHA_RA], None);
            let right = under_match_ichiran(&list(4, 6, &[SHII, OTHER], None));
            assert!(kani_segfilter_rashii_tail(Some(&left), &right).is_none());
        }

        #[test]
        fn tail_right_after_a_plural_ra_compound_is_dropped() {
            let left = list(0, 4, &[KANKEISHA_RA], None);
            let right = list(4, 6, &[SHII, OTHER], None);
            let splits = kani_segfilter_rashii_tail(Some(&left), &right);
            assert_eq!(right_seqs(&splits), vec![vec![OTHER.seq]]);

            let right = list(4, 6, &[SHII], None);
            let splits = kani_segfilter_rashii_tail(Some(&left), &right);
            assert_eq!(splits.map(|pairs| pairs.len()), Some(0));
        }

        #[test]
        fn tail_after_any_other_word_is_kept() {
            let left = list(0, 2, &[HANAYOME], None);
            let right = list(2, 4, &[SHII], None);
            assert!(kani_segfilter_rashii_tail(Some(&left), &right).is_none());

            // a compound that ends in another word: 成功 + した
            let left = list(0, 4, &[Candidate {
                text: "成功した",
                seq: 1375690,
                tags: &["n"],
                conj_types: &[],
                compound_end: Some(("した", 1157170)),
            }], None);
            let right = list(4, 6, &[SHII], None);
            assert!(kani_segfilter_rashii_tail(Some(&left), &right).is_none());
        }

        /// The left side is tied between 関係者ら and another word: the tail
        /// stays only with the other word.
        #[test]
        fn tail_is_paired_with_the_left_words_that_allow_it() {
            let left = list(0, 4, &[KANKEISHA_RA, OTHER], None);
            let right = list(4, 6, &[SHII], None);
            let splits = kani_segfilter_rashii_tail(Some(&left), &right);
            assert_eq!(left_seqs(&splits), vec![vec![OTHER.seq]]);
            assert_eq!(right_seqs(&splits), vec![vec![SHII.seq]]);
        }

        #[test]
        fn tail_with_nothing_or_unknown_text_before_it_is_kept() {
            let right = list(0, 2, &[SHII], None);
            assert!(kani_segfilter_rashii_tail(None, &right).is_none());

            // 嚴しく: 嚴 has no word, しく follows unknown text
            let right = list(1, 3, &[word("しく", 1497020)], None);
            assert!(kani_segfilter_rashii_tail(None, &right).is_none());

            let left = list(0, 4, &[KANKEISHA_RA], None);
            let right = list(5, 7, &[SHII], None);
            assert!(kani_segfilter_rashii_tail(Some(&left), &right).is_none());
        }
    }
}
