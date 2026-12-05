use super::*;

fn segment(text: &str, reading: Option<&str>) -> KaniFuriganaSegment {
    KaniFuriganaSegment {
        text: text.to_string(),
        reading: reading.map(str::to_string),
    }
}

// The reading table's rows for the kanji used below, ja_na excluded,
// in id order (ichiran_latest, 2026-09-08), and the okurigana table's rows
// for the kanji of the okurigana tests (ichiran_latest, 2026-12-05).
struct FixtureReadings;

impl KaniReadingSource for FixtureReadings {
    fn reading_pairs(&self, c: char) -> Result<Vec<(String, String)>, KaniDbError> {
        Ok(pairs_of(c))
    }

    fn reading_okurigana(&self, c: char) -> Result<Vec<(String, String)>, KaniDbError> {
        Ok(okurigana_of(c))
    }
}

fn okurigana_of(c: char) -> Vec<(String, String)> {
    let raw: &[(&str, &str)] = match c {
        '受' => &[("う", "かる"), ("う", "け"), ("う", "ける")],
        '一' => &[("ひと", "つ")],
        '摘' => &[("つ", "む")],
        '付' => &[
            ("つ", "き"), ("つ", "く"), ("つ", "け"), ("つ", "ける"),
            ("づ", "き"), ("づ", "く"), ("づ", "け"), ("づ", "ける"),
        ],
        '引' => &[("ひ", "ける"), ("ひ", "く")],
        '越' => &[("こ", "える"), ("こ", "す"), ("ご", "え"), ("ご", "し")],
        '締' => &[("し", "め"), ("し", "める"), ("し", "まり"), ("し", "まる"), ("じ", "め")],
        '切' => &[("き", "れ"), ("き", "れる"), ("き", "り"), ("き", "る"), ("ぎ", "れ"), ("ぎ", "り")],
        _ => &[],
    };
    raw.iter().map(|(reading, okurigana)| (reading.to_string(), okurigana.to_string())).collect()
}

fn pairs_of(c: char) -> Vec<(String, String)> {
    let raw: &[(&str, &str)] = match c {
        '協' => &[("きょう", "ja_on")],
        '太' => &[("たい", "ja_on"), ("た", "ja_on"), ("ふと", "ja_kun")],
        '定' => &[("てい", "ja_on"), ("じょう", "ja_on"), ("さだ", "ja_kun")],
        '帰' => &[("き", "ja_on"), ("かえ", "ja_kun"), ("おく", "ja_kun"), ("とつ", "ja_kun")],
        '平' => &[("へい", "ja_on"), ("びょう", "ja_on"), ("ひょう", "ja_on"), ("たい", "ja_kun"), ("ひら", "ja_kun")],
        '戦' => &[("せん", "ja_on"), ("いくさ", "ja_kun"), ("たたか", "ja_kun"), ("おのの", "ja_kun"), ("そよ", "ja_kun"), ("わなな", "ja_kun")],
        '持' => &[("じ", "ja_on"), ("も", "ja_kun")],
        '携' => &[("けい", "ja_on"), ("たずさ", "ja_kun")],
        '来' => &[("らい", "ja_on"), ("たい", "ja_on"), ("く", "ja_kun"), ("きた", "ja_kun"), ("き", "ja_kun"), ("こ", "ja_kun")],
        '洋' => &[("よう", "ja_on")],
        '済' => &[("さい", "ja_on"), ("せい", "ja_on"), ("す", "ja_kun"), ("ず", "ja_kun"), ("ずみ", "ja_kun"), ("すく", "ja_kun"), ("な", "ja_kun"), ("わたし", "ja_kun"), ("わた", "ja_kun")],
        '環' => &[("かん", "ja_on"), ("わ", "ja_kun")],
        '略' => &[("りゃく", "ja_on"), ("ほぼ", "ja_kun"), ("はぶ", "ja_kun"), ("おか", "ja_kun"), ("おさ", "ja_kun"), ("はかりごと", "ja_kun"), ("はか", "ja_kun")],
        '的' => &[("てき", "ja_on"), ("まと", "ja_kun")],
        '経' => &[("けい", "ja_on"), ("きょう", "ja_on"), ("きん", "ja_on"), ("へ", "ja_kun"), ("た", "ja_kun"), ("たていと", "ja_kun"), ("はか", "ja_kun"), ("のり", "ja_kun")],
        '良' => &[("りょう", "ja_on"), ("よ", "ja_kun"), ("い", "ja_kun")],
        '連' => &[("れん", "ja_on"), ("つら", "ja_kun"), ("つ", "ja_kun"), ("づ", "ja_kun")],
        '食' => &[("しょく", "ja_on"), ("じき", "ja_on"), ("く", "ja_kun"), ("た", "ja_kun"), ("は", "ja_kun")],
        '受' => &[("じゅ", "ja_on"), ("う", "ja_kun")],
        '一' => &[("いち", "ja_on"), ("いつ", "ja_on"), ("ひと", "ja_kun")],
        '摘' => &[("てき", "ja_on"), ("つ", "ja_kun")],
        '付' => &[("ふ", "ja_on"), ("つ", "ja_kun"), ("づ", "ja_kun"), ("づけ", "ja_kun"), ("つき", "ja_kun"), ("づき", "ja_kun")],
        '引' => &[("いん", "ja_on"), ("ひ", "ja_kun")],
        '越' => &[("えつ", "ja_on"), ("おつ", "ja_on"), ("こ", "ja_kun"), ("ご", "ja_kun")],
        '締' => &[("てい", "ja_on"), ("し", "ja_kun"), ("じ", "ja_kun")],
        '切' => &[("せつ", "ja_on"), ("さい", "ja_on"), ("き", "ja_kun"), ("ぎ", "ja_kun")],
        _ => &[],
    };
    raw.iter().map(|(reading, kind)| (reading.to_string(), kind.to_string())).collect()
}

#[test]
fn paired_kana_honors_restrictions_then_falls_back() {
    let kana = [("あ", false), ("い", false)];
    let restricted = vec![("あ".to_string(), "甲".to_string())];
    assert_eq!(kani_paired_kana("乙", &kana, &restricted), Some("い"));
    assert_eq!(kani_paired_kana("甲", &kana, &restricted), Some("あ"));
    let nokanji_only = [("あ", true)];
    assert_eq!(kani_paired_kana("甲", &nokanji_only, &[]), Some("あ"));
    assert_eq!(kani_paired_kana("甲", &[], &[]), None);
}

#[test]
fn applicable_kana_lists_paired_first_then_the_rest() {
    // 何 1577100 has kana なに, ナニ; the entry 何 1188270 has なん first.
    let kana = [("なん", false), ("なに", false), ("ナニ", true)];
    assert_eq!(kani_applicable_kana("何", &kana, &[]), vec!["なん", "なに"]);
    let restricted = vec![("なに".to_string(), "何".to_string())];
    assert_eq!(kani_applicable_kana("何", &kana, &restricted), vec!["なん", "なに"]);
    assert_eq!(kani_applicable_kana("甚", &kana, &restricted), vec!["なん"]);
}

#[test]
fn dictionary_form_stores_one_alignment_per_kana() {
    // 持ち帰る 【もちかえる】, JMdict 1658430: server v2 furigana 持(も)ち帰(かえ)る.
    let stored = kani_furigana_record(&FixtureReadings, "持ち帰る", &["もちかえる"]).unwrap();
    assert_eq!(stored, "もちかえる=も|かえ");
    assert_eq!(
        kani_furigana_segments("持ち帰る", &stored),
        vec![segment("持", Some("も")), segment("ち", None), segment("帰", Some("かえ")), segment("る", None)]
    );
    let two = kani_furigana_record(&FixtureReadings, "何", &["なん", "なに"]).unwrap();
    assert_eq!(two, "なん=なん;なに=なに");
    assert_eq!(kani_furigana_pairs(&two), vec![("なん", "なん"), ("なに", "なに")]);
    assert_eq!(kani_furigana_segments("何", &two), vec![segment("何", Some("なん"))]);
}

#[test]
fn thirteen_kanji_compound_aligns_in_polynomial_time() {
    // 環太平洋戦略的経済連携協定, JMdict 13 kanji / 28 kana: the unmemoized
    // search explores 17,383,860 paths here; the server's v2 output.
    let stored = kani_furigana_string(
        &FixtureReadings,
        "環太平洋戦略的経済連携協定",
        "かんたいへいようせんりゃくてきけいざいれんけいきょうてい",
    )
    .unwrap()
    .unwrap();
    assert_eq!(stored, "かん|たい|へい|よう|せん|りゃく|てき|けい|ざい|れん|けい|きょう|てい");
}

#[test]
fn kana_only_text_has_no_furigana() {
    assert_eq!(kani_furigana_string(&FixtureReadings, "たい", "たい").unwrap(), None);
    assert_eq!(kani_furigana_record(&FixtureReadings, "たい", &["たい"]).unwrap(), "");
    assert!(kani_furigana_segments("たい", "").is_empty());
}

#[test]
fn decode_rejects_reading_count_mismatch() {
    assert!(kani_decode_readings("持ち帰る", "も").is_empty());
    assert!(kani_decode_readings("持ち帰る", "も|かえ|る").is_empty());
}

#[test]
fn token_equal_to_a_form_decodes_the_matching_kana() {
    let forms = [("持ち帰る", "もちかえる=も|かえ")];
    assert_eq!(
        kani_token_furigana("持ち帰る", "もちかえる", &forms),
        vec![segment("持", Some("も")), segment("ち", None), segment("帰", Some("かえ")), segment("る", None)]
    );
    // Server v2 output 2026-09-08: token 何 read なに under an entry whose
    // first kana is なん must not print なん.
    let forms = [("何", "なん=なん;なに=なに")];
    assert_eq!(kani_token_furigana("何", "なに", &forms), vec![segment("何", Some("なに"))]);
    assert_eq!(kani_token_furigana("何", "なん", &forms), vec![segment("何", Some("なん"))]);
}

#[test]
fn regular_conjugation_reuses_the_base_readings() {
    // Server v2 output 2026-09-07: 持ち帰った → 持(も)ち帰(かえ)った, 食べ → 食(た)べ.
    let forms = [("持ち帰る", "もちかえる=も|かえ")];
    assert_eq!(
        kani_token_furigana("持ち帰った", "もちかえった", &forms),
        vec![segment("持", Some("も")), segment("ち", None), segment("帰", Some("かえ")), segment("った", None)]
    );
    let forms = [("食べる", "たべる=た"), ("喰べる", "たべる=た")];
    assert_eq!(
        kani_token_furigana("食べ", "たべ", &forms),
        vec![segment("食", Some("た")), segment("べ", None)]
    );
}

#[test]
fn conjugation_tries_every_form_until_one_fits() {
    // 思い起こす 1658170 stores 起=お (おこす splits お+こす) and 思い起す
    // stores 起=おこ; the token 思い起せ (おもいおこせ) fits only the second.
    // Server v2 output 2026-09-08: 思(おも)い起(おこ)せ.
    let forms = [
        ("思い起こす", "おもいおこす=おも|お"),
        ("思い起す", "おもいおこす=おも|おこ"),
        ("思起す", "おもいおこす=おもい|おこ"),
    ];
    assert_eq!(
        kani_token_furigana("思い起せ", "おもいおこせ", &forms),
        vec![segment("思", Some("おも")), segment("い", None), segment("起", Some("おこ")), segment("せ", None)]
    );
}

#[test]
fn changed_stem_reading_is_assigned_to_a_single_kanji() {
    // Server v2 output 2026-09-07: 来た → 来(き)た, 来ない → 来(こ)ない,
    // 来い → 来(こ)い, 良かった → 良(よ)かった.
    let forms = [("来る", "くる=く")];
    assert_eq!(kani_token_furigana("来た", "きた", &forms), vec![segment("来", Some("き")), segment("た", None)]);
    assert_eq!(kani_token_furigana("来ない", "こない", &forms), vec![segment("来", Some("こ")), segment("ない", None)]);
    assert_eq!(kani_token_furigana("来い", "こい", &forms), vec![segment("来", Some("こ")), segment("い", None)]);
    let forms = [("良い", "よい=よ"), ("好い", "よい=よ"), ("善い", "よい=よ")];
    assert_eq!(
        kani_token_furigana("良かった", "よかった", &forms),
        vec![segment("良", Some("よ")), segment("かった", None)]
    );
}

#[test]
fn counter_tokens_group_the_number_and_keep_the_counter_readings() {
    // Counter tokens carry the counter's entry: 三冊 (さんさつ) under 冊 1298520,
    // 十八歳 (じゅうはっさい) under 歳 1294940, both server v2 tokens 2026-09-08.
    let forms = [("冊", "さつ=さつ")];
    assert_eq!(
        kani_token_furigana("三冊", "さんさつ", &forms),
        vec![segment("三", Some("さん")), segment("冊", Some("さつ"))]
    );
    // Live server v2 output 2026-09-08: 十(じゅう)八(はっ)歳(さい); the number
    // splits per numeral. 百二三十戸 (さんびゃくさんじゅっこ) does not fit
    // any numeral split and stays one group.
    let forms = [("歳", "さい=さい"), ("才", "さい=さい")];
    assert_eq!(
        kani_token_furigana("十八歳", "じゅうはっさい", &forms),
        vec![segment("十", Some("じゅう")), segment("八", Some("はっ")), segment("歳", Some("さい"))]
    );
    let forms = [("戸", "こ=こ")];
    assert_eq!(
        kani_token_furigana("百二三十戸", "さんびゃくさんじゅっこ", &forms),
        vec![segment("百二三十", Some("さんびゃくさんじゅっ")), segment("戸", Some("こ"))]
    );
    assert_eq!(
        kani_numeral_segments("六百", "ろっぴゃく"),
        Some(vec![segment("六", Some("ろっ")), segment("百", Some("ぴゃく"))])
    );
    assert_eq!(kani_numeral_segments("一", "つい"), None);
    // Kana-only counter forms and mixed number runs: live server v2 output
    // 2026-09-08 十(じゅっ)キロ under キロ, 三(みっ)つ目(め) under 目, 参(みっ)つ under つ.
    let forms = [("キロ", "")];
    assert_eq!(
        kani_token_furigana("十キロ", "じゅっキロ", &forms),
        vec![segment("十", Some("じゅっ")), segment("キロ", None)]
    );
    let forms = [("目", "め=め")];
    assert_eq!(
        kani_token_furigana("三つ目", "みっつめ", &forms),
        vec![segment("三", Some("みっ")), segment("つ", None), segment("目", Some("め"))]
    );
    let forms = [("つ", "")];
    assert_eq!(
        kani_token_furigana("参つ", "みっつ", &forms),
        vec![segment("参", Some("みっ")), segment("つ", None)]
    );
    // Voiced counter: 三階 さんがい against 階 かい.
    let forms = [("階", "かい=かい")];
    assert_eq!(
        kani_token_furigana("三階", "さんがい", &forms),
        vec![segment("三", Some("さん")), segment("階", Some("がい"))]
    );
    // A counter whose reading the token does not contain: no guess.
    let forms = [("人", "にん=にん")];
    assert!(kani_token_furigana("一人", "ひとり", &forms).is_empty());
    // Counter between kanji runs: 十年間 (じゅうねんかん) under 年 2084840,
    // 二日目 (ふつかめ) under 日 2083110; live server v2 output 2026-09-08
    // 十(じゅう)年(ねん)間(かん) and 二(ふつ)日(か)目(め).
    let forms = [("年", "ねん=ねん")];
    assert_eq!(
        kani_token_furigana("十年間", "じゅうねんかん", &forms),
        vec![segment("十", Some("じゅう")), segment("年", Some("ねん")), segment("間", Some("かん"))]
    );
    let forms = [("日", "か=か")];
    assert_eq!(
        kani_token_furigana("二日目", "ふつかめ", &forms),
        vec![segment("二", Some("ふつ")), segment("日", Some("か")), segment("目", Some("め"))]
    );
}

#[test]
fn okurigana_dropped_stem_extends_the_last_kanji_reading() {
    // 割引 read わりびき is the masu stem of 割り引く 1207750 written without
    // okurigana; 気持 read きもち under 気持ちい 2858260. Live server v2 output
    // 2026-09-08: 割(わり)引(びき), 気(き)持(もち).
    let forms = [("割り引く", "わりびく=わ|び"), ("割引く", "わりびく=わり|び")];
    assert_eq!(
        kani_token_furigana("割引", "わりびき", &forms),
        vec![segment("割", Some("わり")), segment("引", Some("びき"))]
    );
    let forms = [("気持ちい", "きもちい=き|も")];
    assert_eq!(
        kani_token_furigana("気持", "きもち", &forms),
        vec![segment("気", Some("き")), segment("持", Some("もち"))]
    );
}

#[test]
fn unrelated_form_or_multi_kanji_mismatch_yields_nothing() {
    let forms = [("持ち帰る", "もちかえる=も|かえ")];
    assert!(kani_token_furigana("帰った", "かえった", &forms).is_empty());
    // A multi-kanji stem whose implied kana does not start the token kana.
    assert!(kani_token_furigana("持ち帰った", "もちかった", &forms).is_empty());
    assert!(kani_token_furigana("たべた", "たべた", &[("食べる", "たべる=た")]).is_empty());
    // 上げ segmented under 揚げる: the token's kanji is in no form.
    assert!(kani_token_furigana("上げ", "あげ", &[("揚げる", "あげる=あ")]).is_empty());
}

#[test]
fn form_without_okurigana_folds_it_into_each_kanji() {
    // 受付 うけつけ (1588060) and 締切 しめきり (1594590) are written without
    // their okurigana; the plain search gave 受(う)付(けつけ), 締(し)切(めきり).
    let stored = kani_furigana_record(&FixtureReadings, "受付", &["うけつけ"]).unwrap();
    assert_eq!(stored, "うけつけ=うけ|つけ");
    assert_eq!(
        kani_furigana_segments("受付", &stored),
        vec![segment("受", Some("うけ")), segment("付", Some("つけ"))]
    );
    assert_eq!(
        kani_furigana_string(&FixtureReadings, "締切", "しめきり").unwrap().as_deref(),
        Some("しめ|きり")
    );
    // Okurigana written for one kanji and dropped for the next: 受け付.
    assert_eq!(
        kani_furigana_string(&FixtureReadings, "受け付", "うけつけ").unwrap().as_deref(),
        Some("う|つけ")
    );
}

#[test]
fn folded_verb_ending_takes_the_continuative_and_doubles_before_a_kanji() {
    // 引越 ひっこし (1601880): 越す's す becomes し, and 引く's き doubles
    // into っ before 越.
    assert_eq!(
        kani_furigana_string(&FixtureReadings, "引越", "ひっこし").unwrap().as_deref(),
        Some("ひっ|こし")
    );
}

#[test]
fn okurigana_that_explains_the_kana_only_in_part_is_not_used() {
    // 一摘み ひとつまみ (1162690): 摘 has only つ, so no alignment is regular.
    // Folding 一's okurigana つ would give 一(ひとつ)摘(ま)み.
    assert_eq!(
        kani_furigana_string(&FixtureReadings, "一摘み", "ひとつまみ").unwrap().as_deref(),
        Some("ひと|つま")
    );
}

/// Readings without okurigana; asking for okurigana fails the test.
struct NoOkuriganaAsked;

impl KaniReadingSource for NoOkuriganaAsked {
    fn reading_pairs(&self, c: char) -> Result<Vec<(String, String)>, KaniDbError> {
        Ok(pairs_of(c))
    }

    fn reading_okurigana(&self, c: char) -> Result<Vec<(String, String)>, KaniDbError> {
        panic!("okurigana asked for {c} although the plain search found regular readings");
    }
}

#[test]
fn form_the_plain_search_aligns_never_folds_okurigana() {
    assert_eq!(
        kani_furigana_record(&NoOkuriganaAsked, "持ち帰る", &["もちかえる"]).unwrap(),
        "もちかえる=も|かえ"
    );
    assert_eq!(
        kani_furigana_string(&NoOkuriganaAsked, "受付", "じゅふ").unwrap().as_deref(),
        Some("じゅ|ふ")
    );
}

#[test]
fn runtime_context_reads_the_same_okurigana_as_the_fixture() {
    let ctx = crate::test_support::shared_ctx();
    for kanji in ['受', '付', '引', '越', '締', '切', '一', '摘'] {
        let mut runtime = ctx.reading_okurigana(kanji).unwrap();
        runtime.sort();
        let mut fixture = okurigana_of(kanji);
        fixture.sort();
        assert_eq!(runtime, fixture, "okurigana of {kanji}");
    }
    assert_eq!(
        kani_furigana_string(&ctx, "受付", "うけつけ").unwrap().as_deref(),
        Some("うけ|つけ")
    );
}
