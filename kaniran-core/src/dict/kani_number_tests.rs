//! Sentence-level tests for kaniran's number words. Sentences are from the
//! hand-annotated sets (`corpus/training/`) and the 1.5M corpus; expected
//! values are kaniran's output for them.

use crate::conn::kani_context::KaniranContext;
use crate::core::kani_romanize_method::KaniRomanizeMethod;
use crate::core::methods::{hepburn_traditional, RomanizationMethod};
use crate::core::romanize::{romanize_star_, RomanizeStarSegment};
use crate::dict::kani_lite_segment_list::KaniLiteSegmentList;
use crate::dict::path::{expand_segment_list, join_substring_words, kani_lite_segment_lists};
use crate::dict::word_info_str::word_info_gloss_json;
use crate::test_support::{shared_ctx, shared_match_ichiran_ctx};
use serde_json::Value;
use std::sync::Arc;

/// The v1 word objects of the best path for `sentence` as the server
/// renders it (Hepburn, so full-width digits are made ASCII), limit 5.
pub(crate) fn best_path_words_with(ctx: &KaniranContext, sentence: &str) -> Vec<Value> {
    let method = KaniRomanizeMethod::Method(RomanizationMethod::TraditionalHepburn(hepburn_traditional()));
    let segments = romanize_star_(ctx, sentence, method, Some(5), |_, _| ()).expect("romanize_star_");
    let mut words = Vec::new();
    for segment in segments {
        let RomanizeStarSegment::Word(alternatives) = segment else {
            continue;
        };
        let Some((best_path, _score)) = alternatives.into_iter().next() else {
            continue;
        };
        for (_romanized, word_info, _prop) in best_path {
            words.push(word_info_gloss_json(ctx, &word_info, false).expect("word_info_gloss_json"));
        }
    }
    words
}

/// One word as `text(kana/kana)`, readings in the order shown.
pub(crate) fn shown(word: &Value) -> String {
    let alternatives = match word["alternative"].as_array() {
        Some(alternatives) => alternatives.clone(),
        None => vec![word.clone()],
    };
    let text = alternatives[0]["text"].as_str().unwrap_or_default().to_owned();
    let readings: Vec<String> = alternatives
        .iter()
        .map(|alternative| {
            alternative["kana"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(|character| !matches!(character, '\u{200b}' | '\u{200c}' | '\u{200d}'))
                .collect()
        })
        .collect();
    format!("{text}({})", readings.join("/"))
}

/// The best path of `sentence` at limit 5, each word [`shown`].
pub(crate) fn shown_path(ctx: &KaniranContext, sentence: &str) -> Vec<String> {
    best_path_words_with(ctx, sentence).iter().map(shown).collect()
}

/// The lists of the words found in `chunk`, as the path search takes them.
pub(crate) fn lite_lists(ctx: &KaniranContext, chunk: &str) -> Vec<Arc<KaniLiteSegmentList>> {
    let mut lists = join_substring_words(ctx, chunk).expect("join_substring_words");
    for list in &mut lists {
        expand_segment_list(ctx, list).expect("expand_segment_list");
    }
    kani_lite_segment_lists(ctx, &lists, chunk.chars().count())
}

/// Asserts the best path of each `(sentence, expected words)` under `ctx`.
pub(crate) fn assert_paths(ctx: &KaniranContext, cases: &[(&str, &str)]) {
    let mut failures = Vec::new();
    for (sentence, expected) in cases {
        let ours = shown_path(ctx, sentence).join(" ");
        if ours != *expected {
            failures.push(format!("Text:     {sentence}\nOurs:     {ours}\nExpected: {expected}\n"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A number with no Japanese character after it is a word: the 2 and 3 of
/// 2~3cm, the 1 of 1m, the 1 of a list number １）, the 11 of 11％.
#[test]
fn number_standing_alone_is_a_word() {
    assert_paths(
        &shared_ctx(),
        &[
            // gsd dev-s25
            (
                "麺棒は直径2~3cm、長さ1m程度のものが一般的という。",
                "麺棒(めんぼう) は(は) 直径(ちょっけい) 2(に) 3(さん) 長さ(ながさ) 1(いち) 程度(ていど) の(の) もの(もの) が(が) 一般的(いっぱんてき) という(という)",
            ),
            // kwdlc w201106-0000111849-1
            (
                "１）パスタは表示よりやや短い時間でゆでておく。",
                "1(いち) パスタ(パスタ) は(は) 表示(ひょうじ) より(より/より) やや(やや) 短い(みじかい) 時間(じかん) で(で) ゆでて(ゆでて) おく(おく)",
            ),
            // 1.5M row 520
            (
                "石炭を燃焼した粉塵には、少量のガリウムが含まれる場合があるが、通常、重量にして1%以下である。",
                "石炭(せきたん) を(を) 燃焼した(ねんしょう した) 粉塵(ふんじん) には(には) 少量(しょうりょう) の(の) ガリウム(ガリウム) が(が) 含まれる(ふくまれる) 場合(ばあい) が(が) ある(ある/ある) が(が) 通常(つうじょう) 重量(じゅうりょう) に(に) して(して) 1(いち) 以下(いか) で(で) ある(ある/ある)",
            ),
            // pud n01008017: 1996年 was a word already
            (
                "その割合は、年々着実に増加しており、国勢調査局によると、1996年には総投票数の11％だけが大統領選選挙日の前に投票されたが、今年再度伸びている可能性が高いようだ。",
                "その(その) 割合(わりあい) は(は) 年々(ねんねん) 着実(ちゃくじつ) に(に) 増加しており(ぞうか しており) 国勢調査(こくせいちょうさ) 局(きょく) によると(によると) 1996年(せんきゅうひゃくきゅうじゅうろくねん) には(には) 総(そう) 投票数(とうひょうすう) の(の) 11(じゅういち) だけ(だけ) が(が) 大統領選(だいとうりょうせん) 選挙日(せんきょび) の(の) 前(まえ/ぜん) に(に) 投票された(とうひょう された) が(が) 今年(ことし) 再度(さいど) 伸びている(のびている) 可能性が高い(かのうせいがたかい) よう(よう) だ(だ)",
            ),
        ],
    );
}

/// A thousands comma belongs to its number, ASCII or full-width; the
/// number takes the counter after it (1,050円 せんごじゅうえん, where
/// ichiran read 050円 ごじゅうえん and ３，０００ as 000円 れいえん).
#[test]
fn number_with_thousands_comma_is_one_word() {
    assert_paths(
        &shared_ctx(),
        &[
            // gsd dev-s92
            (
                "しかしながら、中心部の温度は、約5,000°Cである。",
                "しかしながら(しかしながら) 中心部(ちゅうしんぶ) の(の) 温度(おんど) は(は) 約(やく) 5,000(ごせん) で(で) ある(ある/ある)",
            ),
            // kwdlc w201106-0000122493-1
            (
                "総合病院では、初診外来患者特別医療費として１，０５０円が、また大学病院などの大病院は、初診料に３，０００〜５，０００円程度の金額がかかります。",
                "総合病院(そうごうびょういん) では(で は) 初診(しょしん) 外来患者(がいらいかんじゃ) 特別(とくべつ) 医療費(いりょうひ) として(として) 1,050円(せんごじゅうえん) が(が) また(また) 大学病院(だいがくびょういん) など(など) の(の) 大病院(だいびょういん) は(は) 初診料(しょしんりょう) に(に) 3,000(さんぜん) 5,000円(ごせんえん) 程度(ていど) の(の) 金額(きんがく) が(が) かかります(かかります/かかります)",
            ),
        ],
    );
}

/// A comma between two counts is not a thousands comma: ２，３回 is 2 and 3回.
#[test]
fn comma_between_two_counts_cuts_them() {
    assert_paths(
        &shared_ctx(),
        &[
            // kwdlc w201106-0000134786-2
            ("年に２，３回発行しています。", "年(とし/ねん) に(に) 2(に) 3回(さんかい) 発行しています(はっこう しています)"),
        ],
    );
}

/// A decimal is read with てん and its digits one by one, with or without
/// a counter after it (8.4円 はってんよえん).
#[test]
fn decimal_is_read_with_ten() {
    assert_paths(
        &shared_ctx(),
        &[
            // pud n01022027
            (
                "パリ協定を締結したことは素晴らしいが、現時点での貢献では1.5℃の目標にはほど遠い。",
                "パリ協定(パリきょうてい) を(を) 締結した(ていけつ した) こと(こと) は(は) 素晴らしい(すばらしい) が(が) 現時点(げんじてん) で(で) の(の) 貢献(こうけん) では(で は) 1.5(いってんご) の(の) 目標(もくひょう) には(には) ほど遠い(ほどとおい)",
            ),
            // kwdlc w201106-0000204181-2-02
            ("月額８．４円", "月額(げつがく) 8.4円(はってんよえん)"),
            // kwdlc w201106-0000207292-1-01
            (
                "１０月の生産は、前月比▲１．８％の低下となった。",
                "10月(じゅうがつ) の(の) 生産(せいさん) は(は) 前月比(ぜんげつひ) 1.8(いってんはち) の(の) 低下(ていか) と(と) なった(なった)",
            ),
        ],
    );
}

/// A decimal takes 万 and a counter whose own readings are for small whole
/// numbers (17.3万人, not ばんにん) and 日 read にち (3.6日); it stays apart
/// from a word that is not its counter (3.1 + 日本語版).
#[test]
fn decimal_takes_its_counter() {
    assert_paths(
        &shared_ctx(),
        &[
            // 1.5M row 285313
            ("人口は約17.3万人。", "人口(じんこう) は(は) 約(やく) 17.3万人(じゅうななてんさんまんにん)"),
            // 1.5M row 888671
            (
                "ラスベガスはまさに典型で、平均滞在日数は3.6日だという。",
                "ラス(ラス) ベガス(ベガス) は(は) まさに(まさに) 典型(てんけい) で(で) 平均(へいきん) 滞在(たいざい) 日数(にっすう) は(は) 3.6日(さんてんろくにち) だ(だ) という(という)",
            ),
            // 1.5M row 715943
            (
                "そこでWindows 3.1日本語版では標準で日本語入力システム「MS-IME」を供給。",
                "そこで(そこで) 3.1(さんてんいち) 日本語版(にほんごばん) では(で は) 標準(ひょうじゅん) で(で) 日本語(にほんご) 入力(にゅうりょく) システム(システム) を(を) 供給(きょうきゅう)",
            ),
        ],
    );
}

/// A bare number with a leading zero is read digit by digit; 0 alone and
/// before a counter is ぜろ, before 時 れい as before (0時 れいじ).
#[test]
fn leading_zero_and_zero_readings() {
    assert_paths(
        &shared_ctx(),
        &[
            // 1.5M row 8782
            ("電話 03-5768-2061", "電話(でんわ) 03(ぜろさん) 5768(ごせんななひゃくろくじゅうはち) 2061(にせんろくじゅういち)"),
            // 1.5M row 1242
            ("16時32分 トラックバック ( 0 )", "16時(じゅうろくじ) 32分(さんじゅうにふん) トラックバック(トラックバック) 0(ぜろ)"),
            // 1.5M row 65410
            (
                "1977年に生まれたミルトンは、0歳のときにキャロライン・ブラッドレーに購入された。",
                "1977年(せんきゅうひゃくななじゅうしちねん) に(に) 生まれた(うまれた) ミル(ミル/ミル/ミル/ミル) トン(トン) は(は) 0歳(ぜろさい) の(の) とき(とき/とき/とき/とき/とき/とき) に(に) キャロライン(キャロライン) ブラッドレー(ブラッドレー) に(に) 購入された(こうにゅう された)",
            ),
            // 1.5M row 134617
            (
                "2022年3月21日0時30分、頸部食道がんのため、死去した、57歳。",
                "2022年(にせんにじゅうにねん) 3月(さんがつ) 21日(にじゅういちにち) 0時(れいじ) 30分(さんじゅっぷん) 頸部(けいぶ) 食道がん(しょくどうがん) の(の) ため(ため) 死去した(しきょ した) 57歳(ごじゅうななさい)",
            ),
        ],
    );
}

/// Under the match_ichiran setting numbers are ichiran's: a number with no
/// Japanese character after it gets no word, 1,050円 is 050円, 0歳 れいさい.
#[test]
fn numbers_are_ichiran_s_under_match_ichiran() {
    assert_paths(
        &shared_match_ichiran_ctx(),
        &[
            (
                "麺棒は直径2~3cm、長さ1m程度のものが一般的という。",
                "麺棒(めんぼう) は(は) 直径(ちょっけい) 長さ(ながさ) 程度(ていど) の(の) もの(もの) が(が) 一般的(いっぱんてき) という(という)",
            ),
            (
                "総合病院では、初診外来患者特別医療費として１，０５０円が、また大学病院などの大病院は、初診料に３，０００〜５，０００円程度の金額がかかります。",
                "総合病院(そうごうびょういん) では(で は) 初診(しょしん) 外来患者(がいらいかんじゃ) 特別(とくべつ) 医療費(いりょうひ) として(として) 050円(ごじゅうえん) が(が) また(また) 大学病院(だいがくびょういん) など(など) の(の) 大病院(だいびょういん) は(は) 初診料(しょしんりょう) に(に) 000円(れいえん) 程度(ていど) の(の) 金額(きんがく) が(が) かかります(かかります/かかります)",
            ),
            ("月額８．４円", "月額(げつがく) 4円(よえん)"),
            ("人口は約17.3万人。", "人口(じんこう) は(は) 約(やく) 万人(ばんにん)"),
            ("電話 03-5768-2061", "電話(でんわ)"),
            (
                "1977年に生まれたミルトンは、0歳のときにキャロライン・ブラッドレーに購入された。",
                "1977年(せんきゅうひゃくななじゅうしちねん) に(に) 生まれた(うまれた) ミル(ミル/ミル/ミル/ミル) トン(トン) は(は) 0歳(れいさい) の(の) とき(とき/とき/とき/とき/とき/とき) に(に) キャロ(キャロ) ライン(ライン) ブラッド(ブラッド/ブラッド) レー(レー) に(に) 購入された(こうにゅう された)",
            ),
        ],
    );
}

/// The counters `find_counter` makes for `number` + `counter`, as
/// `kind:kana:value` each (kana without its zero-width spaces), sorted.
fn counters_found(ctx: &KaniranContext, number: &str, counter: &str) -> Vec<String> {
    use crate::dict::counters::classes::Counter;
    use crate::dict::counters::dispatchers::find_counter;
    use crate::dict::counters::methods::value_string;
    find_counter(ctx, number, counter, None)
        .iter()
        .map(|found| {
            let kind = match found {
                Counter::Base(_) => "base",
                Counter::NumberText(_) => "number",
                Counter::People(_) => "people",
                Counter::DaysOn(_) => "days-on",
                Counter::DaysKun(_) => "days-kun",
                _ => "other",
            };
            let kana: String = found.get_kana().chars().filter(|character| *character != '\u{200b}').collect();
            format!("{kind}:{kana}:{}", value_string(found))
        })
        .collect::<std::collections::BTreeSet<String>>()
        .into_iter()
        .collect()
}

/// Which counters take a decimal, and what a number kaniran reads its own
/// way gives, against ichiran (no counter for a number with a mark).
#[test]
fn counters_for_numbers_with_marks() {
    let kani = shared_ctx();
    let ichiran = shared_match_ichiran_ctx();
    for (number, counter, kani_expected, ichiran_expected) in [
        ("2.5", "人", vec!["people:にてんごにん:Value: 2.5"], vec![]),
        ("2.5万", "人", vec!["people:にてんごまんにん:Value: 2.5万"], vec![]),
        // 日 read にち takes a decimal, and so does the colloquial 日 (んち)
        (
            "1.5",
            "日",
            vec!["base:いってんごんち:Value: 1.5", "days-on:いってんごにち:Value: 1.5"],
            vec![],
        ),
        // つ, months and 目 do not take a decimal; nor 重 read え (a list of allowed numbers)
        ("1.5", "つ", vec![], vec![]),
        ("1.5", "月", vec![], vec![]),
        ("1.5", "回目", vec![], vec![]),
        ("2.5", "重", vec!["base:にてんごじゅう:Value: 2.5"], vec![]),
        // a decimal followed by a kanji numeral other than 万, 億, 兆
        ("2.5千", "人", vec![], vec![]),
        ("1,000", "円", vec!["base:せんえん:Value: 1000"], vec![]),
        ("1.5", "", vec!["number:いってんご:Value: 1.5"], vec![]),
        // a leading zero: digit by digit when bare, the value before a counter
        ("080", "", vec!["number:ぜろはちぜろ:Value: 80"], vec!["number:はちじゅう:Value: 80"]),
        ("080", "円", vec!["base:はちじゅうえん:Value: 80"], vec!["base:はちじゅうえん:Value: 80"]),
        // a time or a date: a bare number read with its counters, no counter after it
        ("21:30", "", vec!["number:にじゅういちじさんじゅっぷん:Value: 21:30"], vec![]),
        ("00:00", "", vec!["number:れいじ:Value: 00:00"], vec![]),
        ("2010/01/01", "", vec!["number:にせんじゅうねんいちがつついたち:Value: 2010/01/01"], vec![]),
        ("2010/12/30", "", vec!["number:にせんじゅうねんじゅうにがつさんじゅうにち:Value: 2010/12/30"], vec![]),
        ("21:30", "円", vec![], vec![]),
        ("0", "", vec!["number:ぜろ:Value: 0"], vec!["number:れい:Value: 0"]),
        ("0", "時", vec!["base:れいじ:Value: 0"], vec!["base:れいじ:Value: 0"]),
    ] {
        assert_eq!(counters_found(&kani, number, counter), kani_expected, "{number}{counter}");
        assert_eq!(counters_found(&ichiran, number, counter), ichiran_expected, "{number}{counter} match_ichiran");
    }
}

/// 1日 shows ついたち first as a date and いちにち first as a length of
/// time; 14日 and 24日 show the day of the month first; 30日 is
/// さんじゅうにち; 10日 is とおか; 日間 and 日目 after 1, 11 and 30 read
/// にち (1日間 いちにちかん, 11日間 one word, 30日間 さんじゅうにちかん);
/// 110番 is ひゃくとおばん.
#[test]
fn day_counters_read_by_context() {
    assert_paths(
        &shared_ctx(),
        &[
            // kwdlc w201106-0000936133-2
            (
                "１０月１日より大阪市住まい公社のホームページがリニューアルされました。",
                "10月(じゅうがつ) 1日(ついたち/いちにち) より(より/より) 大阪市(おおさかし) 住まい(すまい/すまい) 公社(こうしゃ) の(の) ホームページ(ホームページ) が(が) リニューアルされました(リニューアル されました)",
            ),
            // kwdlc w201106-0000243365-2
            ("集荷は１日２回です。", "集荷(しゅうか) は(は) 1日(いちにち/ついたち) 2回(にかい) です(です)"),
            // kwdlc w201106-0000616585-2
            (
                "１日あたり１３万７０４０キロリットルが湧き出ていると言われている。",
                "1日(いちにち/ついたち) あたり(あたり/あたり) 13万7040(じゅうさんまんななせんよんじゅう) キロリットル(キロリットル) が(が) 湧き出ている(わきでている) と(と) 言われている(いわれている)",
            ),
            // kwdlc w201106-0001032464-3
            (
                "さて、前回で旅の道程はほぼ終了しましたが、最後の１日がまだ残っております。",
                "さて(さて) 前回(ぜんかい) で(で) 旅(たび) の(の) 道程(みちのり) は(は) ほぼ(ほぼ) 終了しました(しゅうりょう しました) が(が) 最後(さいご) の(の) 1日(いちにち/ついたち) が(が) まだ(まだ) 残っております(のこっております)",
            ),
            // gsd train-s416
            (
                "韓国政府は24日、哨戒艦沈没事件を受けた対北朝鮮制裁措置として、6年間中断していたラジオ宣伝放送を再開した。",
                "韓国(かんこく) 政府(せいふ) は(は) 24日(にじゅうよっか/にじゅうよんにち) 哨戒(しょうかい) 艦(かん) 沈没(ちんぼつ) 事件(じけん) を(を) 受けた(うけた) 対(つい/たい) 北朝鮮(きたちょうせん) 制裁(せいさい) 措置(そち) として(として) 6年間(ろくねんかん) 中断していた(ちゅうだん していた) ラジオ(ラジオ) 宣伝(せんでん) 放送(ほうそう) を(を) 再開した(さいかい した)",
            ),
            // gsd dev-s240
            (
                "昨年の12月30日、日中は病棟当番だった鈴木は、夕方当直勤務に入った。",
                "昨年(さくねん) の(の) 12月(じゅうにがつ) 30日(さんじゅうにち) 日中(にっちゅう) は(は) 病棟(びょうとう) 当番(とうばん) だった(だった) 鈴(すず) 木(き) は(は) 夕方(ゆうがた) 当直勤務(とうちょくきんむ) に(に) 入った(はいった/いった)",
            ),
            // kwdlc w201106-0001027676-1
            (
                "８月１０日にて締め切りました、第２回高校生対象イラストコンテストの優秀作品発表が行われました。",
                "8月(はちがつ) 10日(とおか) にて(にて) 締め切りました(しめきりました) 第(だい) 2回(にかい) 高校生(こうこうせい) 対象(たいしょう) イラスト(イラスト) コンテスト(コンテスト) の(の) 優秀(ゆうしゅう) 作品(さくひん) 発表(はっぴょう) が(が) 行われました(おこなわれました)",
            ),
            // kwdlc w201106-0000694304-3
            (
                "また、３０日間利息０円を打ち出していますので、給料日までのつなぎに利用することも可能です。",
                "また(また) 30日間(さんじゅうにちかん) 利息(りそく) 0円(ぜろえん) を(を) 打ち出しています(うちだしています) ので(ので) 給料日(きゅうりょうび) まで(まで) の(の) つなぎ(つなぎ) に(に) 利用する(りよう する) こと(こと) も(も) 可能(かのう) です(です)",
            ),
            // kwdlc w201106-0000963465-2
            (
                "過去メモリーは１４日間、累計日数９，９９９日まで可能。",
                "過去(かこ) メモリー(メモリー) は(は) 14日間(じゅうよっかかん/じゅうよんにちかん) 累計(るいけい) 日数(にっすう) 9,999日(きゅうせんきゅうひゃくきゅうじゅうきゅうにち) まで(まで) 可能(かのう)",
            ),
            // 1.5M row 357411
            ("時間：（全1日間、3時間）", "時間(じかん) 全(ぜん) 1日間(いちにちかん) 3時間(さんじかん)"),
            // 1.5M row 117209
            (
                "東京から銚子方面へ11日間軍装で行軍するという、軍事演習色の強いものであった。",
                "東京(とうきょう) から(から) 銚子(ちょうし) 方面(ほうめん) へ(へ) 11日間(じゅういちにちかん) 軍装(ぐんそう) で(で) 行軍する(こうぐん する) という(という) 軍事演習(ぐんじえんしゅう) 色(いろ) の(の) 強い(つよい) もの(もの) で(で) あった(あった/あった)",
            ),
            // gsd train-s936
            (
                "ひまわり祭のおもな日程は、1日目が学校での文化発表、2日目が体育祭となっている。",
                "ひまわり(ひまわり) 祭(まつり) の(の) おも(おも) な(な) 日程(にってい) は(は) 1日目(いちにちめ) が(が) 学校(がっこう) で(で) の(の) 文化(ぶんか) 発表(はっぴょう) 2日目(ふつかめ) が(が) 体育祭(たいいくさい) と(と) なっている(なっている)",
            ),
            // gsd train-s3860
            (
                "私を犯罪の構成要件を満たす刑法犯として告発するために110番通報したんじゃなかったのか?",
                "私(わたし) を(を) 犯罪(はんざい) の(の) 構成要件(こうせいようけん) を(を) 満たす(みたす) 刑法犯(けいほうはん) として(として) 告発する(こくはつ する) ために(ために) 110番(ひゃくとおばん) 通報した(つうほう した) ん(ん) じゃなかった(じゃなかった) のか(のか)",
            ),
        ],
    );
}

/// Under the match_ichiran setting the day readings are ichiran's: 30日
/// みそか first, 10日 とうか, 1日間 ついたちかん, 11日 + 間, 110番
/// ひゃくじゅうばん, and 1日 ついたち first whatever follows.
#[test]
fn day_counters_are_ichiran_s_under_match_ichiran() {
    assert_paths(
        &shared_match_ichiran_ctx(),
        &[
            ("集荷は１日２回です。", "集荷(しゅうか) は(は) 1日(ついたち/いちにち) 2回(にかい) です(です)"),
            (
                "昨年の12月30日、日中は病棟当番だった鈴木は、夕方当直勤務に入った。",
                "昨年(さくねん) の(の) 12月(じゅうにがつ) 30日(みそか/さんじゅうにち) 日中(にっちゅう) は(は) 病棟(びょうとう) 当番(とうばん) だった(だった) 鈴(すず) 木(き) は(は) 夕方(ゆうがた) 当直勤務(とうちょくきんむ) に(に) 入った(はいった/いった)",
            ),
            (
                "８月１０日にて締め切りました、第２回高校生対象イラストコンテストの優秀作品発表が行われました。",
                "8月(はちがつ) 10日(とうか) にて(にて) 締め切りました(しめきりました) 第(だい) 2回(にかい) 高校生(こうこうせい) 対象(たいしょう) イラスト(イラスト) コンテスト(コンテスト) の(の) 優秀(ゆうしゅう) 作品(さくひん) 発表(はっぴょう) が(が) 行われました(おこなわれました)",
            ),
            ("時間：（全1日間、3時間）", "時間(じかん) 全(ぜん) 1日間(ついたちかん) 3時間(さんじかん)"),
            (
                "東京から銚子方面へ11日間軍装で行軍するという、軍事演習色の強いものであった。",
                "東京(とうきょう) から(から) 銚子(ちょうし) 方面(ほうめん) へ(へ) 11日(じゅういちにち) 間(かん) 軍装(ぐんそう) で(で) 行軍する(こうぐん する) という(という) 軍事演習(ぐんじえんしゅう) 色(いろ) の(の) 強い(つよい) もの(もの) で(で) あった(あった/あった)",
            ),
            (
                "私を犯罪の構成要件を満たす刑法犯として告発するために110番通報したんじゃなかったのか?",
                "私(わたし) を(を) 犯罪(はんざい) の(の) 構成要件(こうせいようけん) を(を) 満たす(みたす) 刑法犯(けいほうはん) として(として) 告発する(こくはつ する) ために(ために) 110番(ひゃくじゅうばん) 通報した(つうほう した) ん(ん) じゃなかった(じゃなかった) のか(のか)",
            ),
        ],
    );
}

/// The counter readings that tie come out in one order in every process and
/// both settings: the later JMdict entry first (限 げん before きり, 重
/// じゅう before え, 日 か before にち).
#[test]
fn tied_counter_readings_have_a_fixed_order() {
    use crate::dict::counters::dispatchers::find_counter;
    for ctx in [shared_ctx(), shared_match_ichiran_ctx()] {
        for (number, counter, expected) in [
            ("3", "限", vec!["さんげん", "みきり"]),
            ("2", "重", vec!["にじゅう", "ふたえ"]),
            // the colloquial 日 (んち, entry 2856786) first, then か, then にち
            ("14", "日", vec!["じゅう\u{200b}よんんち", "じゅうよっか", "じゅう\u{200b}よんにち"]),
        ] {
            let kana: Vec<String> =
                find_counter(&ctx, number, counter, None).iter().map(|found| found.get_kana()).collect();
            assert_eq!(kana, expected, "{number}{counter}");
        }
    }
    // in sentences: 1.5M rows 714224 and 132570
    assert_paths(
        &shared_ctx(),
        &[
            (
                "2限はよはじまってくれたほがいい。",
                "2限(にげん/ふたきり) は(は) よ(よ) はじまってくれた(はじまって くれた) ほ(ほ) が(が) いい(いい)",
            ),
            ("この語には２重の意味がある。", "この(この) 語(ご) には(には) 2重(にじゅう/ふたえ) の(の) 意味がある(いみがある)"),
        ],
    );
}

/// A time is one word read as hours and minutes (seconds too), minutes 00
/// unread; a date with its year is one word read as year, month and day; a
/// decimal stays a decimal next to a hyphen (0.1-0.2%).
#[test]
fn time_and_dated_day_are_one_word() {
    assert_paths(
        &shared_ctx(),
        &[
            // kyoto wiki00019999-00-01
            (
                "『日曜劇場』は、1956年12月2日よりTBS系列で、毎週日曜日の21:00　-　21:54に放送されているテレビドラマ枠およびその冠タイトルである。",
                "日曜(にちよう) 劇場(げきじょう) は(は) 1956年(せんきゅうひゃくごじゅうろくねん) 12月(じゅうにがつ) 2日(ふつか) より(より) 系列(けいれつ) で(で) 毎週(まいしゅう) 日曜日(にちようび) の(の) 21:00(にじゅういちじ) 21:54(にじゅういちじごじゅうよんぷん) に(に) 放送されている(ほうそう されている) テレビドラマ(テレビドラマ) 枠(わく) および(および) その(その) 冠(かんむり) タイトル(タイトル) で(で) ある(ある/ある)",
            ),
            // kwdlc w201106-0000101509-2-03
            ("８：５５−２１：００", "8:55(はちじごじゅうごふん) 21:00(にじゅういちじ)"),
            // kwdlc w201106-0000225209-3
            (
                "金土・祝前日の営業時間は１１：００〜翌０４：００です。",
                "金土(きんど) 祝(しゅく/はふり/いわい) 前日(ぜんじつ) の(の) 営業時間(えいぎょうじかん) は(は) 11:00(じゅういちじ) 翌(よく) 04:00(よじ) です(です)",
            ),
            // kwdlc w201106-0000599096-2
            (
                "２０１０／０７／２７業務・財務に関する資料を更新しました。",
                "2010/07/27(にせんじゅうねんしちがつにじゅうななにち) 業務(ぎょうむ) 財務(ざいむ) に(に) 関する(かんする) 資料(しりょう) を(を) 更新しました(こうしん しました)",
            ),
            // kwdlc w201106-0000685962-1
            (
                "２０１０．１０．１３白山登山の最中の事です。",
                "2010.10.13(にせんじゅうねんじゅうがつじゅうさんにち) 白山(はくさん) 登山(とざん) の(の) 最中(さいちゅう) の(の) 事(こと) です(です)",
            ),
            // 1.5M row 5163
            (
                "投稿日時 - 2006-12-17 09:36:23",
                "投稿(とうこう) 日時(にちじ) 2006-12-17(にせんろくねんじゅうにがつじゅうななにち) 09:36:23(くじさんじゅうろっぷんにじゅうさんびょう)",
            ),
            // 1.5M row 142742
            (
                "クロム、モリブデン、チタン、ジルコニウムに微量のイットリウム (0.1-0.2%) を添加すると、その粒径が小さくなる。",
                "クロム(クロム) モリブデン(モリブデン) チタン(チタン) ジルコニウム(ジルコニウム) に(に) 微量(びりょう) の(の) イットリウム(イットリウム) 0.1(れいてんいち) 0.2(れいてんに) を(を) 添加する(てんか する) と(と) その(その) 粒径(りゅうけい) が(が) 小さくなる(ちいさくなる)",
            ),
        ],
    );
}

/// Under the match_ichiran setting times and dates are ichiran's: only the
/// digits a Japanese character follows have a word.
#[test]
fn time_and_dated_day_are_ichiran_s_under_match_ichiran() {
    assert_paths(
        &shared_match_ichiran_ctx(),
        &[
            ("８：５５−２１：００", ""),
            (
                "金土・祝前日の営業時間は１１：００〜翌０４：００です。",
                "金土(きんど) 祝(しゅく/はふり/いわい) 前日(ぜんじつ) の(の) 営業時間(えいぎょうじかん) は(は) 翌(よく) 00(れい) です(です)",
            ),
            (
                "２０１０／０７／２７業務・財務に関する資料を更新しました。",
                "27(にじゅうなな) 業務(ぎょうむ) 財務(ざいむ) に(に) 関する(かんする) 資料(しりょう) を(を) 更新しました(こうしん しました)",
            ),
            ("投稿日時 - 2006-12-17 09:36:23", "投稿(とうこう) 日時(にちじ)"),
        ],
    );
}
