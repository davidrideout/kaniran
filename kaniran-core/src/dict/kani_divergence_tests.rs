//! Sentence-level tests for output kaniran changed on purpose. Each
//! sentence comes from the 2026-12-05 segmenter review; the comment on a
//! case shows what ichiran produces for it.

use crate::core::kani_romanize_method::KaniRomanizeMethod;
use crate::core::romanize::{romanize_star_, RomanizeStarSegment};
use crate::dict::word_info_str::word_info_gloss_json;
use serde_json::{json, Value};

/// The v1 word objects of the top-scoring path for `sentence`, at beam
/// limit 5, punctuation dropped.
fn best_path_words(sentence: &str) -> Vec<Value> {
    let ctx = crate::test_support::shared_ctx();
    let segments = romanize_star_(&ctx, sentence, KaniRomanizeMethod::Kana, Some(5), |_, _| ())
        .expect("romanize_star_");
    let mut words = Vec::new();
    for segment in segments {
        let RomanizeStarSegment::Word(alternatives) = segment else {
            continue;
        };
        let Some((best_path, _score)) = alternatives.into_iter().next() else {
            continue;
        };
        for (_romanized, word_info, _prop) in best_path {
            words.push(word_info_gloss_json(&ctx, &word_info, false).expect("word_info_gloss_json"));
        }
    }
    words
}

/// The first word object whose text is `text`.
fn word_with_text<'a>(words: &'a [Value], text: &str) -> &'a Value {
    words
        .iter()
        .find(|word| word["text"] == text)
        .unwrap_or_else(|| panic!("no word {text:?} in {words:?}"))
}

/// The particles な and よ carry no conjugation.
#[test]
fn particles_na_and_yo_carry_no_conjugation() {
    // ichiran: な <Adjective Stem of ない>
    let words = best_path_words("われはあなたが無知な者とならないよう戒める。");
    let na = word_with_text(&words, "な");
    assert_eq!(na["seq"], json!(2029110));
    assert_eq!(na["conj"], json!([]));

    // ichiran: よ <Adjective Stem of いい>
    let words = best_path_words("別のパソコンを買おうなんて、論外よ。");
    let yo = word_with_text(&words, "よ");
    assert_eq!(yo["seq"], json!(2029090));
    assert_eq!(yo["conj"], json!([]));
}

/// The text and seq of each word in the top path; a tied word gives its first reading.
fn best_path_text_and_seq(sentence: &str) -> Vec<(String, Option<i64>)> {
    best_path_words(sentence)
        .iter()
        .map(|word| {
            let entry = match word.get("alternative") {
                Some(alternatives) => &alternatives[0],
                None => word,
            };
            (
                entry["text"].as_str().unwrap_or_default().to_owned(),
                entry["seq"].as_i64(),
            )
        })
        .collect()
}

/// True when `expected` appears as consecutive words of `path`.
fn has_run(path: &[(String, Option<i64>)], expected: &[(&str, i64)]) -> bool {
    path.windows(expected.len()).any(|window| {
        window
            .iter()
            .zip(expected)
            .all(|((text, seq), (expected_text, expected_seq))| {
                text == expected_text && *seq == Some(*expected_seq)
            })
    })
}

/// ものの "although" (2029030) is a word at the end of a clause.
#[test]
fn mono_no_although_at_clause_end() {
    // ichiran: 建設された / もの / の
    let path = best_path_text_and_seq(
        "陸上交通においては、植民地時代にベンゲラ鉄道が建設されたものの、内戦中に運行停止した。",
    );
    assert!(has_run(&path, &[("ものの", 2029030)]), "{path:?}");

    // ichiran: 成功した / もの / の
    let path = best_path_text_and_seq(
        "また次の12号は成功したものの、13号では機械船の酸素タンクが爆発するという事故が発生した。",
    );
    assert!(has_run(&path, &[("ものの", 2029030)]), "{path:?}");
}

/// Inside a clause もの + の stays two words, as in ichiran.
#[test]
fn mono_no_inside_a_clause_stays_split() {
    let path = best_path_text_and_seq(
        "(そのような初期の発見の代表的なもののひとつがウイリアム・ハーベーによる血液循環の発見である。",
    );
    assert!(has_run(&path, &[("もの", 1502390), ("の", 1469800)]), "{path:?}");
}

/// After a bare noun, clause-final もの + の stays two words.
#[test]
fn mono_no_after_a_noun_stays_split() {
    let path = best_path_text_and_seq(
        "また、1978年には「LaLa」で猫耳ものの『綿の国星』(大島弓子)が登場し、1980年前後には若者の間で猫耳をファッションとして身に着けることが流行して社会現象となった。",
    );
    assert!(has_run(&path, &[("猫耳", 2466380), ("もの", 1502390), ("の", 1469800)]), "{path:?}");
}

/// もの after anything but だ / です is the noun (1502390).
#[test]
fn mono_after_a_non_copula_is_the_noun() {
    // ichiran: もの [prt] "indicates reason or excuse" (2780660) in all three
    let path = best_path_text_and_seq("刊行年は単行本化のもの。");
    assert!(has_run(&path, &[("の", 1469800), ("もの", 1502390)]), "{path:?}");

    let path = best_path_text_and_seq(
        "それゆえ一般にはリズムを「音の長さを順次並べたもの」と定義することができる。",
    );
    assert!(has_run(&path, &[("もの", 1502390)]), "{path:?}");

    let path = best_path_text_and_seq("彼が今まで見ていたものよりはるかに大きい。");
    assert!(has_run(&path, &[("もの", 1502390)]), "{path:?}");
}

/// もの right after だ or a polite ending stays the sentence-final particle
/// (2780660).
#[test]
fn mono_after_a_copula_or_polite_ending_stays_the_particle() {
    let path = best_path_text_and_seq("私はアメリカの大統領だもの");
    assert!(has_run(&path, &[("だ", 2089020), ("もの", 2780660)]), "{path:?}");

    let path = best_path_text_and_seq("おいしいニュースですもの");
    assert!(has_run(&path, &[("です", 1628500), ("もの", 2780660)]), "{path:?}");

    let path = best_path_text_and_seq("とてもゴムの乳っ首くらいじゃ駄目なんですもの。");
    assert!(has_run(&path, &[("なんです", 2683060), ("もの", 2780660)]), "{path:?}");

    let path = best_path_text_and_seq("わたしにはそんな心持ちはみじんもありませんもの。");
    assert!(has_run(&path, &[("もの", 2780660)]), "{path:?}");
}

/// Hiragana interjections spelled with ー are matched as words.
#[test]
fn hiragana_words_spelled_with_a_long_vowel_mark_are_matched() {
    // ichiran: うー (unknown) + ん
    let path = best_path_text_and_seq("うーん 自己防衛だと 判っているから 容疑者にはしていない");
    assert!(has_run(&path, &[("うーん", 2002400)]), "{path:?}");

    // ichiran: えー (unknown) + と
    let path = best_path_text_and_seq("えーと刑事");
    assert!(has_run(&path, &[("えーと", 1001150)]), "{path:?}");

    // ichiran: おーい (unknown)
    let path = best_path_text_and_seq("おーい、そこの方！");
    assert!(has_run(&path, &[("おーい", 2853873)]), "{path:?}");

    // ichiran: あー (unknown)
    let path = best_path_text_and_seq("あーなに言っても疲れるよ。");
    assert!(has_run(&path, &[("あー", 1565440)]), "{path:?}");
}

/// おー + いい is not swallowed by おーい.
#[test]
fn long_vowel_interjection_does_not_take_the_next_word() {
    let path = best_path_text_and_seq("おーいいですねぃ");
    assert_eq!(path[0], ("おー".to_string(), Some(2711110)), "{path:?}");
    assert!(path[1].0.starts_with("いい"), "{path:?}");
}

/// ー after a word lengthens that word; it does not start an interjection.
#[test]
fn long_vowel_mark_after_a_word_does_not_make_an_interjection() {
    // without the chunk-start rule: 作曲家 + はー "sigh" (2069620)
    let path = best_path_text_and_seq(
        "昔ピアノの教師から教わりました 偉大な作曲家はー メンデルスゾーン、マイヤベーアー",
    );
    assert!(has_run(&path, &[("作曲家", 1297660), ("は", 2028920)]), "{path:?}");

    // without the chunk-start rule: 後は (unknown) + まー + くん
    let path = best_path_text_and_seq(
        "セッティングは整えておいたから、後はまーくんが根性見せなきゃダメだからね?",
    );
    assert!(has_run(&path, &[("後", 1269320), ("は", 2028920)]), "{path:?}");

    // without the dictionary-reading rule: だ + からねー (negative of 刈る)
    let path = best_path_text_and_seq("いきなり激しいのにしたら、挫折しそうだからねー");
    assert!(has_run(&path, &[("ねー", 2029080)]), "{path:?}");
}

/// The seqs of a compound word's parts, in order.
fn component_seqs(word: &Value) -> Vec<i64> {
    word["components"]
        .as_array()
        .map(|components| {
            components
                .iter()
                .filter_map(|component| component["seq"].as_i64())
                .collect()
        })
        .unwrap_or_default()
}

/// Plural ら (2067770) attaches to a noun written with kanji.
#[test]
fn plural_ra_attaches_to_nouns() {
    // ichiran: 関係者 + ら (unknown)
    let words = best_path_words(
        "一方スアレ首相はフランスのラジオ局に「政府は今も実権を握っている」と述べ、クーデターは成功しなかったと強調、軍関係者らに事態の沈静化を求めた。",
    );
    assert_eq!(component_seqs(word_with_text(&words, "関係者ら")), vec![1215850, 2067770]);

    // ichiran: 投稿者 + ら (unknown)
    let words = best_path_words(
        "ウィキペディアのライセンスでは、記事の投稿者らの帰属表示を付けることを要求しています。",
    );
    assert_eq!(component_seqs(word_with_text(&words, "投稿者ら")), vec![1447190, 2067770]);

    // ichiran: 諸 + 君ら
    let words = best_path_words(
        "その体内で諸君らは1,000年以上 かけてゆっくりと消化されるため 苦痛と苦悩という言葉の 真の意味を知るでしょう",
    );
    assert_eq!(component_seqs(word_with_text(&words, "諸君ら")), vec![1344230, 2067770]);

    // ichiran: 女 + 神ら (negative stem of 神る)
    let words = best_path_words(
        "このシャクティ派では女神らがシヴァやそれぞれの神の根源であると考えられており、パールヴァティー(女神)がシヴァに対応する相互補完的なパートナーであるとされている。",
    );
    assert_eq!(component_seqs(word_with_text(&words, "女神ら")), vec![1345210, 2067770]);
}

/// Noun + らしい is not read as noun + plural ら + しい.
#[test]
fn rashii_after_a_noun_is_not_plural_ra() {
    let path = best_path_text_and_seq("そんなネイルという女の子らしい趣味を持っていれば素敵な男性にも出会えるかもしれません！");
    assert!(has_run(&path, &[("女の子", 1344970), ("らしい", 1013240)]), "{path:?}");

    let path = best_path_text_and_seq("医者らしさを醸し出さんと言う魂胆だ。");
    assert!(has_run(&path, &[("医者", 1159980), ("らしさ", 2849732)]), "{path:?}");

    let path = best_path_text_and_seq("表面に彗星が衝突した痕跡らしきものが観測された。");
    assert!(has_run(&path, &[("痕跡", 1290580), ("らしき", 2827332)]), "{path:?}");

    // without the filter: 花嫁ら + しからぬ (negative of 叱る)
    let path = best_path_text_and_seq("私は、ええっ、と花嫁らしからぬ声をあげて驚いてしまいました。");
    assert!(has_run(&path, &[("花嫁", 1194570), ("らしからぬ", 2835828)]), "{path:?}");
}

/// 何から is 何 + から, not 何か + ら.
#[test]
fn kara_after_a_question_word_is_not_plural_ra() {
    let path = best_path_text_and_seq("何から話そうか");
    assert!(has_run(&path, &[("何", 1577100), ("から", 1002980)]), "{path:?}");
}

/// ものか (2130440, rhetorical "as if!") only ends a clause; before more
/// text it is もの + か.
#[test]
fn mono_ka_inside_a_clause_is_a_question() {
    // with the particle もの filtered and ものか unrestricted: ものか (2130440)
    let path = best_path_text_and_seq("恋ってどんなものか知ってる?");
    assert!(has_run(&path, &[("もの", 1502390), ("か", 2028970)]), "{path:?}");

    let path = best_path_text_and_seq("どんなものかやってみたい");
    assert!(has_run(&path, &[("もの", 1502390), ("か", 2028970)]), "{path:?}");
}

/// ものか at the end of a clause stays the rhetorical particle.
#[test]
fn mono_ka_at_clause_end_stays_rhetorical() {
    let path = best_path_text_and_seq("そんなものがあるものか。");
    assert!(has_run(&path, &[("ものか", 2130440)]), "{path:?}");

    let path = best_path_text_and_seq("「来るものか。");
    assert!(has_run(&path, &[("ものか", 2130440)]), "{path:?}");
}

/// 彼の is 彼 (かれ) + の, not the kanji spelling of あの / かの.
#[test]
fn kare_no_is_two_words() {
    // ichiran: 彼の (あの "that", 1000420) OR 彼の (かの, 2845746)
    let path = best_path_text_and_seq("彼の話は本題からそれた。");
    assert!(has_run(&path, &[("彼", 1483070), ("の", 1469800)]), "{path:?}");

    let path = best_path_text_and_seq("おそらく彼のチームが優勝するだろう。");
    assert!(has_run(&path, &[("彼", 1483070), ("の", 1469800)]), "{path:?}");

    let path = best_path_text_and_seq("私は彼のフランス語を日本語に通訳した。");
    assert!(has_run(&path, &[("彼", 1483070), ("の", 1469800)]), "{path:?}");
}

/// しく after unknown text is not touched by the らしい filter.
#[test]
fn shiku_after_unknown_text_stays_one_word() {
    // 嚴 (old form of 厳) has no match here, so しく follows a gap
    let path = best_path_text_and_seq(
        "町の中央の、四隣不相應に嚴しく土塀を繞した酒造屋と向ひ合つて、大きな茅葺の家に村役場の表札が出てゐる。",
    );
    assert!(path.iter().any(|(text, _seq)| text == "しく"), "{path:?}");
}
