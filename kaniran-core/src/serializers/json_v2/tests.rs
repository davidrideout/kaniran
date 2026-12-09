//! Logic tests for the v2 reshaping helpers, plus DB-backed tests that
//! render real sentences against the configured backend and assert the
//! tokens + entries contract (`docs/output_formats.md`). Expected values
//! are real pipeline output / ichiran_latest rows.

use super::*;
use crate::core::methods::{hepburn_traditional, RomanizationMethod};
use serde_json::Value;

/// A conjugation step with a form name; `pos` is irrelevant to display.
fn step(form: &str, negative: bool, formal: bool) -> V2Step {
    V2Step {
        form: form.to_owned(),
        pos: "v1".to_owned(),
        negative,
        formal,
    }
}

#[test]
fn build_display_single_step_is_just_the_form() {
    let steps = [step("Continuative (~i)", false, false)];
    assert_eq!(build_display(&steps), "Continuative (~i)");
}

#[test]
fn build_display_via_chain_appends_deeper_steps_reversed() {
    // 食べさせられ: steps run root→surface [Causative-Passive, Continuative],
    // and display is surface-first, deeper trailing after " via ".
    let steps = [
        step("Causative-Passive", false, false),
        step("Continuative (~i)", false, false),
    ];
    assert_eq!(
        build_display(&steps),
        "Continuative (~i) via Causative-Passive"
    );
}

#[test]
fn build_display_marks_negative_and_formal_on_the_surface_step() {
    assert_eq!(
        build_display(&[step("Past (~ta)", true, false)]),
        "Past (~ta), negative"
    );
    assert_eq!(
        build_display(&[step("Past (~ta)", false, true)]),
        "Past (~ta), formal"
    );
    assert_eq!(build_display(&[]), "");
}

#[test]
fn split_reading_handles_composite_kana_only_and_none() {
    // The conjugation base reading arrives as "食べる 【たべる】"; たい has
    // no kanji head, so it is both the form and the reading.
    let (base_form, base_reading) = split_reading(Some("食べる 【たべる】".to_owned()));
    assert_eq!(base_form.as_deref(), Some("食べる"));
    assert_eq!(base_reading.as_deref(), Some("たべる"));

    let (base_form, base_reading) = split_reading(Some("たい".to_owned()));
    assert_eq!(base_form.as_deref(), Some("たい"));
    assert_eq!(base_reading.as_deref(), Some("たい"));

    assert_eq!(split_reading(None), (None, None));
}

#[test]
fn strip_marks_drops_zero_width_markers() {
    // The は particle reading carries a leading zero-width non-joiner.
    assert_eq!(strip_marks("\u{200c}は"), "は");
    assert_eq!(strip_marks("こんにち\u{200c}は"), "こんにちは");
}

#[test]
fn parse_common_tags_splits_bracketed_priority_tags() {
    // kanji_text.common_tags for 食べる, straight from ichiran_latest.
    assert_eq!(
        parse_common_tags("[ichi1][news2][nf25]"),
        ["ichi1", "news2", "nf25"]
    );
    assert_eq!(parse_common_tags(""), Vec::<String>::new());
}

#[test]
fn split_glosses_inverts_the_join_and_keeps_empty_empty() {
    assert_eq!(
        split_glosses("to live on (e.g. a salary); to live off; to subsist on"),
        [
            "to live on (e.g. a salary)",
            "to live off",
            "to subsist on"
        ]
    );
    assert_eq!(split_glosses(""), Vec::<String>::new());
    assert_eq!(strip_value_prefix("Value: 35"), "35");
}

// --- DB-backed rendering tests ---

fn method() -> KaniRomanizeMethod<'static> {
    KaniRomanizeMethod::Method(RomanizationMethod::TraditionalHepburn(hepburn_traditional()))
}

fn render_value_with(input: &str, options: V2Options) -> Value {
    let ctx = crate::test_support::shared_ctx();
    let document = render(&ctx, input, method(), 1, options).unwrap();
    serde_json::from_str(&document).unwrap()
}

fn render_value(input: &str) -> Value {
    render_value_with(input, V2Options::default())
}

fn token_texts(value: &Value) -> Vec<String> {
    value["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|token| token["text"].as_str().unwrap().to_owned())
        .collect()
}

/// Every entry id referenced anywhere in the tokens must resolve in the
/// entries table.
fn assert_entry_integrity(value: &Value) {
    let entries = value["entries"].as_object().unwrap();
    let check = |spot: &Value| {
        if let Some(id) = spot["entry"].as_i64() {
            assert!(
                entries.contains_key(&id.to_string()),
                "entry {id} referenced but not in entries"
            );
        }
        for analysis in spot["conjugation"].as_array().into_iter().flatten() {
            let id = analysis["entry"].as_i64().unwrap();
            assert!(
                entries.contains_key(&id.to_string()),
                "analysis entry {id} referenced but not in entries"
            );
        }
    };
    for token in value["tokens"].as_array().unwrap() {
        check(token);
        for alternative in token["alternatives"].as_array().into_iter().flatten() {
            check(alternative);
        }
    }
}

#[test]
fn verbatim_tokens_reconstruct_the_input() {
    // 、 and 。 normalize to ", " / ". " in the romanization, but token text
    // must quote the input; concatenating tokens[].text reproduces it exactly.
    let value = render_value("はい、そうです。");
    assert_eq!(token_texts(&value).concat(), "はい、そうです。");

    let tokens = value["tokens"].as_array().unwrap();
    let comma = tokens
        .iter()
        .find(|token| token["text"] == "、")
        .expect("、 gap token");
    assert_eq!(comma["romanization"], ", ");
    assert_eq!(comma["gap"], true);
    assert!(comma.get("reading").is_none());
    assert!(comma.get("entry").is_none());
    assert!(comma.get("score").is_none());

    // Full-width digits: dictionary matching runs on the normalized "10本",
    // the token quotes the input, and the counter carries the bare value.
    let value = render_value("１０本ください。");
    assert_eq!(token_texts(&value).concat(), "１０本ください。");
    let counter_token = &value["tokens"][0];
    assert_eq!(counter_token["text"], "１０本");
    assert_eq!(counter_token["counter"]["value"], "10");
}

#[test]
fn compound_members_share_an_id_and_carry_suffix_and_analysis() {
    // 食べている = 食べて + いる, one suffix compound.
    let value = render_value("食べている");
    let tokens = value["tokens"].as_array().unwrap();
    assert_eq!(token_texts(&value), ["食べて", "いる"]);
    assert_eq!(tokens[0]["compound"], 1);
    assert_eq!(tokens[1]["compound"], 1);

    let taberu = &tokens[0];
    assert_eq!(taberu["entry"], 1358280);
    let analysis = &taberu["conjugation"][0];
    assert_eq!(analysis["entry"], 1358280);
    assert_eq!(analysis["base_form"], "食べる");
    assert_eq!(analysis["base_reading"], "たべる");
    assert_eq!(analysis["description"], "Conjunctive (~te)");
    assert_eq!(analysis["steps"][0]["form"], "Conjunctive (~te)");
    assert_eq!(analysis["steps"][0]["pos"], "v1");
    // negative/formal are omitted when false, reading_matched when true.
    assert!(analysis["steps"][0].get("negative").is_none());
    assert!(analysis.get("reading_matched").is_none());

    let iru = &tokens[1];
    assert_eq!(iru["entry"], 1577980);
    assert_eq!(iru["suffix"]["class"], "iru");
    assert_eq!(
        iru["suffix"]["description"],
        "indicates continuing action (to be ...ing)"
    );

    // Surface-form ruby: 食 reads た, べて passes through.
    let furigana = taberu["furigana"].as_array().unwrap();
    assert_eq!(furigana.len(), 2);
    assert_eq!(furigana[0]["text"], "食");
    assert_eq!(furigana[0]["reading"], "た");
    assert_eq!(furigana[1]["text"], "べて");
    assert!(furigana[1].get("reading").is_none());

    assert_entry_integrity(&value);
}

#[test]
fn entries_carry_forms_commonness_senses_and_headword_furigana() {
    let value = render_value("食べている");
    let entries = value["entries"].as_object().unwrap();
    assert_eq!(
        entries.keys().collect::<Vec<_>>(),
        ["1358280", "1577980"]
    );

    // 食べる: forms with JMdict priority data (ichiran_latest kanji_text /
    // kana_text rows) and headword ruby on the kanji form.
    let taberu = &entries["1358280"];
    let kanji = taberu["kanji"].as_array().unwrap();
    assert_eq!(kanji[0]["text"], "食べる");
    assert_eq!(kanji[0]["common"], 25);
    assert_eq!(
        kanji[0]["tags"].as_array().unwrap().to_vec(),
        [Value::from("ichi1"), Value::from("news2"), Value::from("nf25")]
    );
    assert_eq!(kanji[0]["furigana"][0]["text"], "食");
    assert_eq!(kanji[0]["furigana"][0]["reading"], "た");
    assert_eq!(kanji[0]["furigana"][1]["text"], "べる");
    assert_eq!(kanji[1]["text"], "喰べる");
    assert!(kanji[1].get("common").is_none());
    assert_eq!(taberu["kana"][0]["text"], "たべる");
    assert_eq!(taberu["kana"][0]["common"], 25);

    let senses = taberu["senses"].as_array().unwrap();
    assert_eq!(
        senses[0]["pos"].as_array().unwrap().to_vec(),
        [Value::from("v1"), Value::from("vt")]
    );
    assert_eq!(
        senses[0]["gloss"].as_array().unwrap().to_vec(),
        [Value::from("to eat")]
    );

    // 居る: kanji form not marked common while the kana form is — plus
    // every sense tagged uk ("usually kana") — the popup's cue to display いる.
    let iru = &entries["1577980"];
    assert!(iru["kanji"][0].get("common").is_none());
    assert_eq!(iru["kana"][0]["text"], "いる");
    assert_eq!(iru["kana"][0]["common"], 0);
    assert_eq!(
        iru["kana"][0]["tags"].as_array().unwrap().to_vec(),
        [Value::from("ichi1")]
    );
    let iru_senses = iru["senses"].as_array().unwrap();
    assert!(!iru_senses.is_empty());
    for sense in iru_senses {
        assert_eq!(
            sense["misc"].as_array().unwrap().to_vec(),
            [Value::from("uk")],
            "every 居る sense is tagged uk"
        );
    }
}

#[test]
fn reading_restricted_senses_expose_their_restrictions() {
    // 頭 (1582310) has senses valid only for あたま and one only for かしら;
    // entries are shared per entry, so the senses say so instead of being
    // pre-filtered (ichiran_latest sense_prop stagr rows). Bare 頭 resolves
    // to the とう counter entry (1450690), so give it a clause.
    let value = render_value("頭を洗う");
    let token = &value["tokens"][0];
    assert_eq!(token["entry"], 1582310);
    assert_eq!(token["reading"], "あたま");

    let senses = value["entries"]["1582310"]["senses"].as_array().unwrap();
    let restricted_to = |reading: &str| {
        senses
            .iter()
            .filter(|sense| {
                sense["restrict_kana"]
                    .as_array()
                    .is_some_and(|restrict| restrict.iter().any(|value| value == reading))
            })
            .count()
    };
    assert_eq!(restricted_to("あたま"), 4);
    assert_eq!(restricted_to("かしら"), 1);
}

#[test]
fn tied_alternatives_are_slim_refs_with_their_own_scores() {
    // がくせい ties 学生 (1206900) and 学制 (1761180) at one span. The token
    // holds the winner; the tie is an entry reference with its own score —
    // not the winner's (the v1 scores are 240 vs 176).
    let value = render_value("わたしはがくせいです");
    assert_eq!(token_texts(&value), ["わたし", "は", "がくせい", "です"]);

    let gakusei = &value["tokens"][2];
    assert_eq!(gakusei["entry"], 1206900);
    assert_eq!(gakusei["score"], 240);
    assert!(gakusei.get("compound").is_none());
    let alternatives = gakusei["alternatives"].as_array().unwrap();
    assert_eq!(alternatives.len(), 1);
    assert_eq!(alternatives[0]["entry"], 1761180);
    assert_eq!(alternatives[0]["score"], 176);
    assert_eq!(alternatives[0]["reading"], "がくせい");
    assert_entry_integrity(&value);

    // Kanji homograph ties collapse the same way: 一日 = いちにち (1576260)
    // with ついたち (2225040) as the alternative.
    let value = render_value("一日");
    let tokens = value["tokens"].as_array().unwrap();
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0]["entry"], 1576260);
    let alternatives = tokens[0]["alternatives"].as_array().unwrap();
    assert_eq!(alternatives.len(), 1);
    assert_eq!(alternatives[0]["entry"], 2225040);
    assert_eq!(alternatives[0]["reading"], "ついたち");
    assert_entry_integrity(&value);
}

#[test]
fn include_entries_false_drops_only_the_entries_table() {
    // The tokens stay at full detail — furigana included.
    let value = render_value_with(
        "食べている",
        V2Options {
            include_entries: false,
            ..V2Options::default()
        },
    );
    assert!(value.get("entries").is_none());
    let tokens = value["tokens"].as_array().unwrap();
    assert_eq!(tokens[0]["furigana"][0]["text"], "食");
    assert_eq!(tokens[0]["conjugation"][0]["base_form"], "食べる");
}

#[test]
fn include_furigana_false_drops_ruby_everywhere_else_stays() {
    let value = render_value_with(
        "食べている",
        V2Options {
            include_furigana: false,
            ..V2Options::default()
        },
    );
    let tokens = value["tokens"].as_array().unwrap();
    assert!(tokens[0].get("furigana").is_none());
    // Analyses, suffix, and the entries table are untouched — including
    // kanji forms, just without their ruby.
    assert_eq!(tokens[0]["conjugation"][0]["base_form"], "食べる");
    assert_eq!(tokens[1]["suffix"]["class"], "iru");
    let taberu_kanji = &value["entries"]["1358280"]["kanji"][0];
    assert_eq!(taberu_kanji["text"], "食べる");
    assert!(taberu_kanji.get("furigana").is_none());
}

// --- v1 is canonical: entry ids and root spellings follow v1 ---
//
// Corpus sentences (cli_full_ichiran_latest_2026_06_09) at the cli_full beam
// width. v1 ids, root readings, and reading matches are from
// `ichiran-cli-latest -f -l 5` on .80; root entry ids are the ichiran_latest
// conjugation rows behind v1's conjugation.

fn render_limit_5(input: &str) -> Value {
    render_limit_5_with(&crate::test_support::shared_ctx(), input)
}

fn render_limit_5_with(ctx: &crate::conn::kani_context::KaniranContext, input: &str) -> Value {
    let document = render(ctx, input, method(), 5, V2Options::default()).unwrap();
    serde_json::from_str(&document).unwrap()
}

fn word_token<'a>(value: &'a Value, text: &str) -> &'a Value {
    value["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|token| token["text"] == text)
        .unwrap_or_else(|| panic!("no token {text}"))
}

/// Under the match_ichiran setting よ is also a form of いい (2820690), as
/// in ichiran's v1 output; the token keeps the particle's own id.
#[test]
fn particle_yo_reports_the_conjugation_of_ii_under_match_ichiran() {
    let value = render_limit_5_with(&crate::test_support::shared_match_ichiran_ctx(), "まあ 待ってよ");
    let yo = word_token(&value, "よ");
    assert_eq!(yo["entry"], 2029090);
    assert_eq!(yo["conjugation"][0]["entry"], 2820690);
    assert_eq!(yo["conjugation"][0]["base_form"], "いい");
    assert_entry_integrity(&value);
}

#[test]
fn a_real_entry_is_reported_even_when_it_also_matches_a_conjugation() {
    // v1 gives もらい the id 2828389 (貰い "tip") and also lists it as a form
    // of 貰う (1535910); the root stays in the analysis. 待って is a generated
    // conjugation (10294839), so it reports its root 待つ.
    let value = render_limit_5("私は鍵をもらい、二階の部屋へ行った。");
    let morai = word_token(&value, "もらい");
    assert_eq!(morai["entry"], 2828389);
    assert_eq!(morai["conjugation"][0]["entry"], 1535910);
    assert_eq!(morai["conjugation"][0]["base_form"], "貰う");
    assert_entry_integrity(&value);

    let value = render_limit_5("まあ 待ってよ");
    let yo = word_token(&value, "よ");
    assert_eq!(yo["entry"], 2029090);
    assert!(yo.get("conjugation").is_none());

    let matte = word_token(&value, "待って");
    assert_eq!(matte["entry"], 1410590);
    assert_eq!(matte["conjugation"][0]["entry"], 1410590);
    assert_eq!(matte["conjugation"][0]["base_form"], "待つ");
    assert_eq!(matte["conjugation"][0]["base_reading"], "まつ");
    assert_entry_integrity(&value);
}

#[test]
fn grammar_note_and_conjugation_only_words_keep_their_v1_entry() {
    // v1 shows できる (1340450 出来る) with only a grammar note and its
    // conjugation off 為る (1157170).
    let value = render_limit_5("有機化学の理論は構造論と反応論に大別できる。");
    let dekiru = word_token(&value, "できる");
    assert_eq!(dekiru["entry"], 1340450);
    assert!(dekiru.get("suffix").is_some());
    let analysis = &dekiru["conjugation"][0];
    assert_eq!(analysis["entry"], 1157170);
    assert_eq!(analysis["base_form"], "為る");
    assert_eq!(analysis["base_reading"], "する");
    assert_entry_integrity(&value);

    // v1 shows 続いて (2542450) with only its conjugation off 続く (1405790).
    let value = render_limit_5("この河はニューオリンズまで続いている。");
    let tsuzuite = word_token(&value, "続いて");
    assert_eq!(tsuzuite["entry"], 2542450);
    assert_eq!(tsuzuite["conjugation"][0]["entry"], 1405790);
    assert_eq!(tsuzuite["conjugation"][0]["base_form"], "続く");
    assert_entry_integrity(&value);
}

#[test]
fn tied_alternatives_follow_the_same_entry_rule() {
    // v1 ties three いけない: generated conjugations of 生ける (1587190) and
    // 行く (1578850), which report their roots, and the real entry 1000730
    // 行けない, which stays itself rather than its root 行ける (1631370).
    let value = render_limit_5("彼を笑ってはいけない。");
    let ikenai = word_token(&value, "いけない");
    assert_eq!(ikenai["entry"], 1587190);
    let alternatives = ikenai["alternatives"].as_array().unwrap();
    assert_eq!(alternatives.len(), 2);
    assert_eq!(alternatives[0]["entry"], 1578850);
    assert_eq!(alternatives[1]["entry"], 1000730);
    assert_eq!(alternatives[1]["conjugation"][0]["entry"], 1631370);
    assert_entry_integrity(&value);
}

#[test]
fn the_root_is_spelled_the_way_the_text_conjugates_it() {
    // 齧り付く's first reading is かぶりつく; the text conjugates かじりつく.
    let value = render_limit_5(
        "「ええ、後からかじりついて、『姐さん、お金をおくれよう』って言って、……」",
    );
    let analysis = &word_token(&value, "かじりついて")["conjugation"][0];
    assert_eq!(analysis["entry"], 1575570);
    assert_eq!(analysis["base_form"], "齧り付く");
    assert_eq!(analysis["base_reading"], "かじりつく");

    // 来る (1547720) reads くる and クる; v1 names クる for the tied きた.
    let value = render_limit_5("時はきた。");
    let kita = word_token(&value, "きた");
    assert_eq!(kita["entry"], 1520670);
    let kuru = &kita["alternatives"][0]["conjugation"][0];
    assert_eq!(kuru["entry"], 1547720);
    assert_eq!(kuru["base_form"], "来る");
    assert_eq!(kuru["base_reading"], "クる");
}

#[test]
fn analyses_whose_root_form_was_found_win_and_misses_are_flagged() {
    // じゃない (10019840) is a conjugation of both ではある and だ; v1 keeps
    // only だ (2089020), the one whose form the text was built from.
    let value = render_limit_5("今じゃない");
    let ja_nai = word_token(&value, "じゃない");
    let analyses = ja_nai["conjugation"].as_array().unwrap();
    assert_eq!(analyses.len(), 1);
    assert_eq!(analyses[0]["entry"], 2089020);
    assert_eq!(analyses[0]["base_form"], "だ");
    assert!(analyses[0].get("reading_matched").is_none());
    assert_eq!(ja_nai["entry"], 2089020);

    // でしょ is the real entry でしょう (1008420); v1 names だ as its root
    // without finding the form, which v2 flags.
    let value = render_limit_5("血が栄養って わけじゃないでしょ");
    let desho = word_token(&value, "でしょ");
    assert_eq!(desho["entry"], 1008420);
    assert_eq!(desho["conjugation"][0]["base_form"], "だ");
    assert_eq!(desho["conjugation"][0]["reading_matched"], false);
}

#[test]
fn counters_carry_no_conjugation_analyses() {
    // v1 shows a counter's value and meanings, never conjugations, though
    // 組 (1397450) also matches the stem of 組む.
    let value = render_limit_5("あそこでは 2組に1組は離婚するのです");
    let pair = word_token(&value, "2組");
    assert_eq!(pair["entry"], 1397450);
    assert_eq!(pair["counter"]["value"], "2");
    assert!(pair.get("conjugation").is_none());
    assert_entry_integrity(&value);
}

/// A stretched word's token quotes the input, mark included; the reading
/// has ー in its place.
#[test]
fn stretched_word_token_keeps_the_mark_as_written() {
    let value = render_limit_5("「いただきま~す」");
    assert_eq!(token_texts(&value).concat(), "「いただきま~す」");
    let word = word_token(&value, "いただきま~す");
    assert_eq!(word["entry"], 1410800);
    assert_eq!(word["reading"], "いただきまーす");
    assert_entry_integrity(&value);
}

/// Under the match_ichiran setting the mark is punctuation, as in ichiran.
#[test]
fn stretch_mark_is_punctuation_under_match_ichiran() {
    let value = render_limit_5_with(&crate::test_support::shared_match_ichiran_ctx(), "「いただきま~す」");
    assert_eq!(token_texts(&value).concat(), "「いただきま~す」");
    assert_eq!(word_token(&value, "いただき")["entry"], 1430200);
    assert!(value["tokens"].as_array().unwrap().iter().all(|token| token["text"] != "いただきま~す"));
}

/// Member texts from v1 output of UD Japanese PUD sentences 6, 9, 58, 100.
#[test]
fn member_lengths_follow_the_written_compound() {
    // Member texts spell the compound exactly.
    assert_eq!(member_lengths("許可されている", 7, &["許可", "されて", "いる"]), [2, 3, 2]);
    // Dictionary form longer than the written stem.
    assert_eq!(member_lengths("堅苦しすぎる", 6, &["堅苦しい", "すぎる"]), [3, 3]);
    assert_eq!(member_lengths("持っておらず", 6, &["持って", "おらない"]), [3, 3]);
    // Last member written shorter than its dictionary text.
    assert_eq!(member_lengths("身に着けてる", 6, &["身に着けて", "いる"]), [5, 1]);
}

/// Member texts from v1 output of 252k corpus sentences: a middle member
/// written shorter than its dictionary text.
#[test]
fn member_lengths_match_later_members_from_the_right() {
    assert_eq!(member_lengths("住んでないでしょ", 8, &["住んで", "いない", "でしょ"]), [3, 2, 3]);
    assert_eq!(member_lengths("待っててください", 8, &["待って", "いて", "ください"]), [3, 1, 4]);
    assert_eq!(
        member_lengths("置いてっていただけないでしょう", 15, &["置いて", "いって", "いただけない", "でしょう"]),
        [3, 2, 6, 4]
    );
    // Last member matched by its last char only.
    assert_eq!(member_lengths("開拓してってる", 7, &["開拓", "して", "いって", "いる"]), [2, 2, 2, 1]);
    // Neither side matches the last two members: 1 char each.
    assert_eq!(member_lengths("考えてちゃ", 5, &["考えて", "いて", "は"]), [3, 1, 1]);
}

/// UD Japanese PUD sentences 9, 58 and 100: member tokens cover the written
/// compound, and the tokens join back into the input.
#[test]
fn compound_members_quote_the_written_text() {
    for (input, members) in [
        ("ドレスコードが堅苦しすぎるのだろう。", ["堅苦し", "すぎる"]),
        (
            "他人の体の一部を購入し身に着けてるという全体的な概念は、「気持ち悪い」ところがいまだある、と彼女は言う。",
            ["身に着けて", "る"],
        ),
        (
            "医師はこれらのツールを持っておらず、処方パッドと、注射1つずつしかない、とマイリスは言った。",
            ["持って", "おらず"],
        ),
    ] {
        let value = render_limit_5(input);
        let texts = token_texts(&value);
        assert_eq!(texts.concat(), input);
        let first = texts.iter().position(|text| text == members[0]).expect(members[0]);
        assert_eq!(texts[first + 1], members[1], "{input}");
        let tokens = value["tokens"].as_array().unwrap();
        assert_eq!(tokens[first]["compound"], tokens[first + 1]["compound"], "{input}");
        assert!(tokens[first]["compound"].is_u64(), "{input}");
        assert_entry_integrity(&value);
    }
}

/// 252k corpus sentences whose compound has a middle member written shorter
/// than its dictionary text.
#[test]
fn contracted_middle_members_quote_the_written_text() {
    for (input, members) in [
        ("家で待っててください。", &["待って", "て", "ください"][..]),
        ("- 私はここに住んでないでしょ?", &["住んで", "ない", "でしょ"][..]),
        (
            "できれば 手榴弾をひとつ 置いてっていただけないでしょうか",
            &["置いて", "って", "いただけない", "でしょう"][..],
        ),
    ] {
        let value = render_limit_5(input);
        let texts = token_texts(&value);
        assert_eq!(texts.concat(), input);
        let first = texts.iter().position(|text| text == members[0]).expect(members[0]);
        assert_eq!(&texts[first..first + members.len()], members, "{input}");
        let tokens = value["tokens"].as_array().unwrap();
        let compound = &tokens[first]["compound"];
        assert!(compound.is_u64(), "{input}");
        assert!(tokens[first..first + members.len()].iter().all(|token| &token["compound"] == compound));
        assert_entry_integrity(&value);
    }
}

/// Every kept path of UD Japanese PUD sentence 9 joins back into the input.
#[test]
fn every_kept_path_quotes_the_input() {
    let input = "ドレスコードが堅苦しすぎるのだろう。";
    let options = V2Options {
        include_paths: true,
        ..V2Options::default()
    };
    let document = render(&crate::test_support::shared_ctx(), input, method(), 5, options).unwrap();
    let value: Value = serde_json::from_str(&document).unwrap();
    let paths = value["paths"].as_array().expect("paths kept at limit 5");
    assert!(paths.len() > 1);
    for path in paths {
        let joined: String = path["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|token| token["text"].as_str().unwrap())
            .collect();
        assert_eq!(joined, input);
    }
}
