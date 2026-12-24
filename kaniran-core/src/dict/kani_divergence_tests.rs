//! Sentence-level tests for output kaniran changed on purpose. Each
//! sentence comes from the 2026-12-05 segmenter review; the comment on a
//! case shows what ichiran produces for it.

use crate::conn::kani_context::KaniranContext;
use crate::core::kani_romanize_method::KaniRomanizeMethod;
use crate::core::romanize::{romanize_star_, RomanizeStarSegment};
use crate::dict::word_info_str::word_info_gloss_json;
use serde_json::{json, Value};

/// The v1 word objects of the top-scoring path for `sentence`, at beam
/// limit 5, punctuation dropped.
pub(super) fn best_path_words(sentence: &str) -> Vec<Value> {
    best_path_words_with(&crate::test_support::shared_ctx(), sentence)
}

/// [`best_path_words`] with the context given.
pub(super) fn best_path_words_with(ctx: &KaniranContext, sentence: &str) -> Vec<Value> {
    let segments = romanize_star_(ctx, sentence, KaniRomanizeMethod::Kana, Some(5), |_, _| ())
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
            words.push(word_info_gloss_json(ctx, &word_info, false).expect("word_info_gloss_json"));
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

/// Under the match_ichiran setting な and よ carry ichiran's conjugation,
/// as in its stored output for these sentences (03-042, 03-043).
#[test]
fn particles_na_and_yo_carry_ichiran_s_conjugation_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    for (sentence, text, seq, base, pos) in [
        ("われはあなたが無知な者とならないよう戒める。", "な", 2029110, "ない", "adj-i"),
        ("別のパソコンを買おうなんて、論外よ。", "よ", 2029090, "いい", "adj-ix"),
    ] {
        let words = best_path_words_with(&ctx, sentence);
        let word = word_with_text(&words, text);
        assert_eq!(word["seq"], json!(seq), "{text}");
        assert_eq!(word["conj"][0]["reading"], json!(base), "{text}");
        assert_eq!(
            word["conj"][0]["prop"],
            json!([{"pos": pos, "type": "Adjective Stem"}]),
            "{text}"
        );
    }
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

/// How many words of `path` are `text` with entry `seq`.
fn count_words(path: &[(String, Option<i64>)], text: &str, seq: i64) -> usize {
    path.iter()
        .filter(|(word_text, word_seq)| word_text == text && *word_seq == Some(seq))
        .count()
}

/// ん between a predicate and だ / です is the particle の (1469800), still
/// spelled ん and still its own word.
#[test]
fn n_after_a_predicate_is_the_particle_no() {
    // ichiran: 眺めた / ん [int] "yes; yeah" (2139720) / だ
    let path = best_path_text_and_seq("昨日の夜、屋上から星を眺めたんだ。");
    assert!(has_run(&path, &[("ん", 1469800), ("だ", 2089020)]), "{path:?}");

    let path = best_path_text_and_seq("母は毎日とても忙しいんです。");
    assert!(has_run(&path, &[("忙しい", 1519290), ("ん", 1469800), ("です", 1628500)]), "{path:?}");

    let path = best_path_text_and_seq("何でトムは家にいないんだろう。");
    assert!(has_run(&path, &[("ん", 1469800), ("だろう", 1928670)]), "{path:?}");

    // both ん: 安くつく / ん / じゃない … 思う / ん / です
    let path = best_path_text_and_seq("結果的には安くつくんじゃないかと思うんですよね。");
    assert_eq!(count_words(&path, "ん", 1469800), 2, "{path:?}");
    assert_eq!(count_words(&path, "ん", 2139720), 0, "{path:?}");
}

/// The same after noun + な, and after a て form that stands for てる.
#[test]
fn n_after_na_or_a_te_form_is_the_particle_no() {
    // ichiran: 科学者 / な / ん [int] / だ
    let path = best_path_text_and_seq("私たちは科学者なんだ。");
    assert!(
        has_run(&path, &[("科学者", 1192750), ("な", 2029110), ("ん", 1469800), ("だ", 2089020)]),
        "{path:?}"
    );

    // ichiran: 隠れて / ん [int] / だ
    let path = best_path_text_and_seq("僕今隠れてんだ。");
    assert!(has_run(&path, &[("ん", 1469800), ("だ", 2089020)]), "{path:?}");
}

/// ん that is not the explanatory の keeps entry 2139720.
#[test]
fn n_elsewhere_keeps_its_own_entry() {
    // な + ん at the start of a sentence is 何
    let path = best_path_text_and_seq("なんだ、その意味深長なせき払いは?");
    assert_eq!(count_words(&path, "ん", 1469800), 0, "{path:?}");

    // は + な + ん is 何
    let path = best_path_text_and_seq("これはなんでしょう?");
    assert_eq!(count_words(&path, "ん", 1469800), 0, "{path:?}");

    // 知って + ん + の: ん stands for る
    let path = best_path_text_and_seq("知ってんの?");
    assert!(has_run(&path, &[("ん", 2139720), ("の", 1469800)]), "{path:?}");

    // negative ん after 見てられ
    let path = best_path_text_and_seq("恥ずかしくて見てられん。");
    assert_eq!(count_words(&path, "ん", 1469800), 0, "{path:?}");

    // the interjection on its own
    let path = best_path_text_and_seq("(蒲生)　鍋島 (鍋島)　ん?");
    assert!(has_run(&path, &[("ん", 2139720)]), "{path:?}");
}

/// The same after a set phrase that ends in a plain form.
#[test]
fn n_after_a_set_phrase_is_the_particle_no() {
    // っていう [conj]
    let path = best_path_text_and_seq("あぁ お前がいつ本当の事ばかり 話してたっていうんだ?");
    assert!(has_run(&path, &[("っていう", 2757880), ("ん", 1469800), ("だ", 2089020)]), "{path:?}");

    // 変わった [adj-f]
    let path = best_path_text_and_seq("世界は変わったんだ");
    assert!(has_run(&path, &[("変わった", 1510690), ("ん", 1469800), ("だ", 2089020)]), "{path:?}");
}

/// The same after てもいい.
#[test]
fn n_after_te_mo_ii_is_the_particle_no() {
    let path = best_path_text_and_seq("そなんに無理しなくてもいいんじゃない?ちゃんと休まないと、体を壊しちゃうよ。");
    assert_eq!(count_words(&path, "ん", 1469800), 1, "{path:?}");
}

/// ん before ば is the old conditional (ずんば, べくんば), and て + ん + じゃん
/// stands for てるじゃん: neither is の.
#[test]
fn n_before_ba_or_in_te_n_jan_keeps_its_own_entry() {
    let path = best_path_text_and_seq(
        "ソクラテス、雅典の子弟を迷はすの故を以て法廷に引かるゝや、曰く、我は雅典の光なり、罪すべくんば罪せよと。",
    );
    assert_eq!(count_words(&path, "ん", 1469800), 0, "{path:?}");

    let path = best_path_text_and_seq("- 見たからに決まってんじゃん。");
    assert_eq!(count_words(&path, "ん", 1469800), 0, "{path:?}");
}

/// A katakana name is not matched through the hiragana spelling of a verb,
/// a kanji word, an expression or a longer particle.
#[test]
fn katakana_name_is_not_matched_through_hiragana() {
    // ichiran: トム [v5m] "to be rich" (富む, 1496740)
    let path = best_path_text_and_seq("トムはハンサムだ。");
    assert_eq!(path[0], ("トム".to_string(), None), "{path:?}");

    // ichiran: サトル [v5r] "to sense" (悟る, 1594950)
    let path = best_path_text_and_seq("ヒノキオが自殺して サトルが死にそうなんだ！");
    assert!(path.contains(&("サトル".to_string(), None)), "{path:?}");

    // ichiran: ジャン [prt] "isn't it?" (じゃん, 2135280)
    let path = best_path_text_and_seq(
        "この童謡については他にも、ジャン・アランによる子供のためのピアノ教材用の2声カノンが出版されている。",
    );
    assert_eq!(count_words(&path, "ジャン", 2135280), 0, "{path:?}");

    // ichiran: イアン "solace" (慰安, 1156900)
    let path = best_path_text_and_seq("先日イアン・ゲイルのカルテを見た時");
    assert!(path.contains(&("イアン".to_string(), None)), "{path:?}");

    // ichiran: イラン tied between Iran (1021980), the castor oil plant
    // (2826295) and [exp] "I don't need it" (要らん, 2719580)
    let words = best_path_words(
        "この時点ではイラン金融機関は合衆国の金融市場での直接の取引は禁止されたが、第三国を通じての取引は可能であった。",
    );
    let iran = words
        .iter()
        .find(|word| word["alternative"][0]["text"] == "イラン")
        .unwrap_or_else(|| panic!("no tied word イラン in {words:?}"));
    let mut seqs: Vec<i64> = iran["alternative"]
        .as_array()
        .expect("alternative")
        .iter()
        .filter_map(|alternative| alternative["seq"].as_i64())
        .collect();
    seqs.sort_unstable();
    assert_eq!(seqs, vec![1021980, 2826295]);
}

/// A katakana word of five or more kana still matches a kanji word, and a
/// refused katakana word is not cut into shorter dictionary words.
#[test]
fn long_katakana_match_is_kept_and_refused_word_stays_whole() {
    let path = best_path_text_and_seq(
        "2004年にはホッカイドウ競馬で認定厩舎制度を利用したコスモバルクが、中央3歳牡馬クラシック戦線へ有力馬の1頭として参戦し人気を集めた。",
    );
    assert!(has_run(&path, &[("ホッカイドウ", 1520810)]), "{path:?}");

    // without the whole-word rule: ヤマ (1302680) + ト
    let path = best_path_text_and_seq(
        "5世紀前半のヤマト以外の地に目を転ずると、日向、筑紫、吉備、毛野、丹後などでも大きな前方後円墳がつくられた。",
    );
    assert!(path.contains(&("ヤマト".to_string(), None)), "{path:?}");
}

/// Pronouns, adverbs, い-adjectives, one-kana particles and words usually
/// written in kana still match when spelled in katakana, as in ichiran.
#[test]
fn katakana_spelling_of_a_kana_word_still_matches() {
    let path = best_path_text_and_seq("確かにキミはキレイだよ でもオレは王子様じゃない");
    assert!(has_run(&path, &[("キミ", 1247250)]), "{path:?}");

    let path = best_path_text_and_seq("その人たちははココに新しいペットをあげようとしました。");
    assert!(has_run(&path, &[("ココ", 1288810)]), "{path:?}");

    let path = best_path_text_and_seq("クシナ 全てをナルト アナタにたくして死んだの アナタをーーー");
    assert_eq!(count_words(&path, "アナタ", 1223615), 2, "{path:?}");

    let path = best_path_text_and_seq("スウィニー・トッドを 発表会でやってもイイ?");
    assert!(has_run(&path, &[("イイ", 2820690)]), "{path:?}");

    // katakana prose: ノ, ヲ, ニ are particles
    let path = best_path_text_and_seq(
        "旧著作権法は「数多ノ著作物ヲ適法ニ編輯シタル者ハ著作者ト看做シ其ノ編輯物全部ニ付テノミ著作権ヲ有ス但シ各部ノ著作権ハ其ノ著作者ニ属ス」と規定しており、非著作物を素材とする編集物が編集著作物となるか疑義があった。",
    );
    assert!(count_words(&path, "ノ", 1469800) >= 1, "{path:?}");
    assert!(count_words(&path, "ヲ", 2029010) >= 1, "{path:?}");
}

/// Every entry offered for the word `text` on the best path.
fn seqs_of_word(words: &[Value], text: &str) -> Vec<i64> {
    let word = words
        .iter()
        .find(|word| word["text"] == text || word["alternative"][0]["text"] == text)
        .unwrap_or_else(|| panic!("no word {text:?} in {words:?}"));
    match word["alternative"].as_array() {
        Some(alternatives) => alternatives
            .iter()
            .filter_map(|alternative| alternative["seq"].as_i64())
            .collect(),
        None => word["seq"].as_i64().into_iter().collect(),
    }
}

/// する, って, ない, 言う and 君 are kept after unknown text.
#[test]
fn word_after_unknown_text_is_kept() {
    // ichiran: メアリーって is one unknown word
    let path = best_path_text_and_seq("トムとメアリーってまだ職場にいるの?");
    assert!(has_run(&path, &[("って", 2086960)]), "{path:?}");

    // トム and ススメ are unknown text here
    let path = best_path_text_and_seq("僕もトムって名前だよ。");
    assert!(has_run(&path, &[("って", 2086960)]), "{path:?}");

    let path = best_path_text_and_seq("高年収を狙いたい人は是非登録をおススメします。");
    assert!(path.iter().any(|(text, _seq)| text == "します"), "{path:?}");

    // ichiran: 君 is きみ (1247250) only; くん is 1247260
    let words = best_path_words("ケーシ君を路地に連れて行け！");
    assert!(seqs_of_word(&words, "君").contains(&1247260), "{words:?}");
}

/// 君 at the very start of a chunk is still not the honorific.
#[test]
fn honorific_kun_does_not_start_a_chunk() {
    let words = best_path_words("君が多くを 語る事は無いだろう... だが ジェフ君は 克服した... エリオットが─");
    assert_eq!(seqs_of_word(&words, "君"), vec![1247250]);
}

/// True when words spelled `expected` stand next to each other in `path`.
fn has_text_run(path: &[(String, Option<i64>)], expected: &[&str]) -> bool {
    path.windows(expected.len()).any(|window| {
        window
            .iter()
            .zip(expected)
            .all(|((text, _seq), expected_text)| text == expected_text)
    })
}

/// True when some path of `sentence` within beam limit 5, best or not, has
/// a word spelled `text` that offers entry `seq`.
fn some_path_offers(sentence: &str, text: &str, seq: i64) -> bool {
    let ctx = crate::test_support::shared_ctx();
    let segments = romanize_star_(&ctx, sentence, KaniRomanizeMethod::Kana, Some(5), |_, _| ())
        .expect("romanize_star_");
    for segment in segments {
        let RomanizeStarSegment::Word(alternatives) = segment else {
            continue;
        };
        for (path, _score) in alternatives {
            for (_romanized, word_info, _prop) in path {
                let word = word_info_gloss_json(&ctx, &word_info, false).expect("word_info_gloss_json");
                let entries = match word["alternative"].as_array() {
                    Some(alternatives) => alternatives.clone(),
                    None => vec![word],
                };
                if entries
                    .iter()
                    .any(|entry| entry["text"] == text && entry["seq"].as_i64() == Some(seq))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// With よ no longer an adjective stem, よ + め is not built from the
/// particle, and 嫁 (1191680) is offered for よめ.
#[test]
fn yome_is_offered_and_the_particle_yo_builds_no_compound() {
    // ichiran: よめ is よ (particle, "Adjective Stem of いい") + め and nothing else
    let words = best_path_words("うつくしい花よめは、王子の胸にあたまをのせて、休んでいました。");
    assert!(seqs_of_word(&words, "よめ").contains(&1191680), "{words:?}");
    let yome = words
        .iter()
        .find(|word| word["alternative"][0]["text"] == "よめ")
        .unwrap_or_else(|| panic!("no tied word よめ in {words:?}"));
    for alternative in yome["alternative"].as_array().expect("alternative") {
        assert!(!component_seqs(alternative).contains(&2029090), "{alternative:?}");
    }
}

/// しか + な gets no bonus for a negative form: classical なりしかな ends in
/// the particle かな.
#[test]
fn shika_before_the_particle_na_gets_no_negative_bonus() {
    // ichiran: なり / しか / な
    let path = best_path_text_and_seq("子供なりしかな。");
    assert!(has_run(&path, &[("かな", 1002940)]), "{path:?}");
}

/// The stem of a real adjective keeps its conjugation.
#[test]
fn real_adjective_stem_keeps_its_conjugation() {
    let words = best_path_words("高そうな服だな");
    let stem = &word_with_text(&words, "高そう")["components"][0];
    assert_eq!(stem["text"], json!("高"));
    assert_eq!(stem["conj"][0]["prop"][0]["type"], json!("Adjective Stem"));
    assert_eq!(stem["conj"][0]["prop"][0]["pos"], json!("adj-i"));
}

/// ものの "although" after an い-adjective and after な, and at a clause
/// end that is a closing bracket or the end of the text.
#[test]
fn mono_no_although_after_adjectives_and_at_other_clause_ends() {
    let path = best_path_text_and_seq(
        "性能は必殺技よりも高いものの、残り体力やゲージなど、一定の条件を満たす必要がある。",
    );
    assert!(has_run(&path, &[("高い", 1283190), ("ものの", 2029030)]), "{path:?}");

    // the same words as 代表的なもののひとつ, with the clause ending after ものの
    let path = best_path_text_and_seq(
        "その編集ツールは基本的なものの、Adobe InDesignは通信資料作成という難しいタスクで援助する素晴らしい出版ツールです。",
    );
    assert!(has_run(&path, &[("な", 2029110), ("ものの", 2029030)]), "{path:?}");

    let path = best_path_text_and_seq(
        "これは、ユーザーがこのような機能を好むかどうかにかかわらず、(完璧とは言えないものの)この技術が有効かつ安価であることを実証しています。",
    );
    assert!(has_run(&path, &[("ものの", 2029030)]), "{path:?}");

    let path = best_path_text_and_seq("結局オークションで探してやっと手頃なのを見つけて買ったものの。");
    assert!(has_run(&path, &[("ものの", 2029030)]), "{path:?}");
}

/// もの before となる is the noun, and と stays its own word.
#[test]
fn mono_before_to_naru_is_the_noun() {
    // ichiran: もの tied between the noun and the particle / となりました
    let path = best_path_text_and_seq("単調なミーティングは過去のものとなりました。");
    assert!(has_run(&path, &[("もの", 1502390), ("と", 1008490)]), "{path:?}");
}

/// The particle after ます, and after んだ.
#[test]
fn mono_after_masu_or_n_da_stays_the_particle() {
    let path = best_path_text_and_seq("小説の題の事だったのでございますもの。");
    assert!(has_run(&path, &[("ございます", 1612690), ("もの", 2780660)]), "{path:?}");

    let path = best_path_text_and_seq("あなたを 育てていたんだもの");
    assert!(has_run(&path, &[("だ", 2089020), ("もの", 2780660)]), "{path:?}");
}

/// The もん spelling is not filtered: the particle is still offered after
/// a plain form.
#[test]
fn mon_spelling_still_offers_the_particle() {
    let words = best_path_words("トムは僕に嘘をつかないもん。");
    assert!(seqs_of_word(&words, "もん").contains(&2780660), "{words:?}");

    let words = best_path_words("父娘なんだもん。");
    assert!(seqs_of_word(&words, "もん").contains(&2780660), "{words:?}");
}

/// なー and よー after a word are the lengthened particles, and えーっと is
/// one word.
#[test]
fn lengthened_particles_follow_a_word() {
    let path = best_path_text_and_seq("ブルーのベルベットの内張りもステキだなー");
    assert!(has_run(&path, &[("だ", 2089020), ("なー", 2029110)]), "{path:?}");

    let path = best_path_text_and_seq("頭はもうパンパンだよー。");
    assert!(has_run(&path, &[("だ", 2089020), ("よー", 2853599)]), "{path:?}");

    // ichiran: えーっと (unknown)
    let path = best_path_text_and_seq("えーっと それは謝ります");
    assert!(has_run(&path, &[("えーっと", 1001150)]), "{path:?}");
}

/// Plural ら attaches to a noun written in three or more katakana.
#[test]
fn plural_ra_attaches_to_katakana_nouns() {
    // ichiran: ムスリム + ら (unknown)
    let words = best_path_words(
        "そのため、ムスリムらの固有法がシャーリアであったのに対して、正教徒らはローマ法が固有の法であった。",
    );
    assert_eq!(component_seqs(word_with_text(&words, "ムスリムら")), vec![2099300, 2067770]);
}

/// Pronoun + らしく is not pronoun + plural ら + しく.
#[test]
fn rashii_after_a_pronoun_is_not_plural_ra() {
    // ichiran: あなたら (あなた + ら) / しく
    let path = best_path_text_and_seq("あなたらしく");
    assert!(has_text_run(&path, &["あなた", "らしく"]), "{path:?}");
    assert_eq!(path[0].1, Some(1223615), "{path:?}");

    // ichiran: 私ら (私 + ら) / しく
    let path = best_path_text_and_seq("私は私らしく神を求めた。");
    assert!(has_text_run(&path, &["私", "らしく", "神"]), "{path:?}");
}

/// A pronoun plural that is a dictionary word stays that word.
#[test]
fn dictionary_plural_pronoun_is_unchanged() {
    let path = best_path_text_and_seq("彼女らは喜びで満ち溢れていた。");
    assert!(has_run(&path, &[("彼女ら", 2008530), ("は", 2028920)]), "{path:?}");
}

/// 彼のせいで is 彼 + のせいで.
#[test]
fn kare_no_sei_de_starts_with_kare() {
    // ichiran: 彼の (あの / かの) / せい / で
    let path = best_path_text_and_seq("彼のせいで家族が死んだ");
    assert!(has_run(&path, &[("彼", 1483070), ("のせいで", 2724560)]), "{path:?}");
}

/// 彼の as あの / かの is still offered on a lower-ranked path.
#[test]
fn kare_no_as_one_word_stays_among_the_lower_ranked_paths() {
    assert!(some_path_offers("彼の話は本題からそれた。", "彼の", 1000420));
    assert!(some_path_offers("彼の話は本題からそれた。", "彼の", 2845746));
}

/// Other rare kanji spellings of usually-kana words are untouched: 此の is
/// この.
#[test]
fn kono_in_kanji_stays_one_word() {
    let path = best_path_text_and_seq("彼は此の男を捉へて来たことを悔恨した。");
    assert!(has_run(&path, &[("此の", 1582920), ("男", 1419990)]), "{path:?}");
}

/// A katakana run that the dictionary cannot read from end to end is one
/// unknown word: the words inside it and at its edges are not picked out.
#[test]
fn katakana_run_with_an_unknown_piece_is_one_unknown_word() {
    // ichiran: ミ (unknown) / ショー "show" / ン (unknown)
    let path = best_path_text_and_seq("- ミショーンの案さ");
    assert!(path.contains(&("ミショーン".to_string(), None)), "{path:?}");
    assert!(has_run(&path, &[("の", 1469800), ("案", 1154770)]), "{path:?}");

    // ichiran: メアリ "merely" / ー (unknown)
    let path = best_path_text_and_seq("いいや メアリー 僕は心を決めたんだ");
    assert!(path.contains(&("メアリー".to_string(), None)), "{path:?}");

    // ichiran: ナビ / スコ (unknown) / カップ; the word at the edge goes
    // into the unknown word too
    let path = best_path_text_and_seq(
        "しかし、ナビスコカップを勝ち上がったことによる過密日程やアマラオの負傷欠場によって、終盤には4連敗を喫してJ1昇格圏外へ追い込まれた。",
    );
    assert!(has_run(&path, &[("しかし", 1505990)]), "{path:?}");
    assert_eq!(path[1], ("ナビスコカップ".to_string(), None), "{path:?}");
    assert_eq!(path[2], ("を".to_string(), Some(2029010)), "{path:?}");

    // ichiran: ヒッチ / コック "cook"
    let path = best_path_text_and_seq(
        "ヒッチコックも自身初の監督賞にノミネートされ、作品はほかにも9部門でノミネートされた。",
    );
    assert_eq!(path[0], ("ヒッチコック".to_string(), None), "{path:?}");
    assert_eq!(path[1], ("も".to_string(), Some(2028940)), "{path:?}");
}

/// A katakana run that dictionary words cover from end to end stays as it
/// is, and so does a word that takes in the run and more.
#[test]
fn katakana_run_that_words_cover_is_unchanged() {
    // ソフトウェアドライバ is no entry; its two words are
    let path = best_path_text_and_seq(
        "コントローラはすべての主要な画像の獲得のパッケージとまた互換性があり、いろいろソフトウェアドライバおよびプログラミングの例と来ます。",
    );
    assert!(has_run(&path, &[("ソフトウェア", 1075510), ("ドライバ", 1088560)]), "{path:?}");

    // サボ is no word; サボって is a form of サボる
    let path = best_path_text_and_seq("いつも授業をサボって友人に代返を頼むような人は嫌いです。");
    assert!(has_text_run(&path, &["授業", "を", "サボって", "友人"]), "{path:?}");

    // a run that is an entry
    let path = best_path_text_and_seq("私は彼のフランス語を日本語に通訳した。");
    assert!(has_text_run(&path, &["の", "フランス語", "を"]), "{path:?}");
}

/// ー in front of a katakana word is a dash, not part of the word: the word
/// after it is still read.
#[test]
fn dash_before_a_katakana_word_does_not_make_it_unknown() {
    let path = best_path_text_and_seq("ースペインにいたとはな ー派手なスーツだな");
    assert_eq!(path[0], ("ー".to_string(), None), "{path:?}");
    assert_eq!(path[1], ("スペイン".to_string(), Some(1766800)), "{path:?}");

    let path = best_path_text_and_seq("ーママでいいんじゃない?");
    assert_eq!(path[0], ("ー".to_string(), None), "{path:?}");
    assert_eq!(path[1], ("ママ".to_string(), Some(1129240)), "{path:?}");
}

/// それは is それ + は; ichiran reads it as one word, "very; extremely".
#[test]
fn sore_wa_is_two_words() {
    // at the start of a sentence (findings 14-035, 11-012), after a comma
    // (18-007) and after another word (11-011)
    for sentence in [
        "それは影だよ。",
        "それは致命的かもね",
        "今から考えると、それは無駄な覚え方でした。",
        "その後釈迦と謁見、経典を授かるもそれは無字の経典だった。",
    ] {
        let path = best_path_text_and_seq(sentence);
        assert!(has_run(&path, &[("それ", 1006970), ("は", 2028920)]), "{sentence}: {path:?}");
    }
}

/// The longer set phrases that start with それは, and そりゃ / そりゃあ of
/// the same entry, stay one word.
#[test]
fn sore_wa_set_phrases_and_other_spellings_stay_one_word() {
    for (sentence, text, seq) in [
        ("それはそうと、この辺にいい食堂を知らないかね。", "それはそうと", 1982230),
        ("それはそれは寒い日でした。", "それはそれは", 2261800),
        ("それはないわね", "それはない", 2848309),
        ("そりゃまた滅茶苦茶だな。", "そりゃ", 2134680),
        ("みんなは、そりゃあすばらしいほど、りっぱになるんだよ。", "そりゃあ", 2134680),
    ] {
        let path = best_path_text_and_seq(sentence);
        assert!(has_run(&path, &[(text, seq)]), "{sentence}: {path:?}");
    }
}

/// A katakana run that is itself a dictionary word is not cut in two.
#[test]
fn katakana_run_that_is_a_word_stays_whole() {
    // ichiran: コント + ローラ, フロント + デスク, ハイ + テンション, クラシック + カー
    // (findings 11-048, 11-041, 16-041, 18-045)
    for (sentence, text, seq) in [
        (
            "コントローラはすべての主要な画像の獲得のパッケージとまた互換性があり、いろいろソフトウェアドライバおよびプログラミングの例と来ます。",
            "コントローラ",
            1052820,
        ),
        ("フロントデスクで鍵を求めてから、私は自分の階までエレベーターに乗った。", "フロントデスク", 2003710),
        ("それでも、やっぱり結婚式独特のハイテンションで、会えば思い出話に花が咲きます。", "ハイテンション", 2229390),
        ("どんなに高くてもあのクラシックカーを手に入れたい。", "クラシックカー", 1044030),
    ] {
        let path = best_path_text_and_seq(sentence);
        assert!(has_run(&path, &[(text, seq)]), "{sentence}: {path:?}");
    }
}

/// The rule leaves alone a run that is not a dictionary word, and a word
/// that takes in the whole run and more.
#[test]
fn katakana_runs_outside_the_whole_word_rule_are_unchanged() {
    // マイクロコントローラ is not an entry: cut as in ichiran (finding 17-031)
    let path = best_path_text_and_seq("これが68000CPUコアを使用した最初のマイクロコントローラだった。");
    assert!(
        has_run(&path, &[("マイクロ", 1126600), ("コント", 1052740), ("ローラ", 2870232)]),
        "{path:?}"
    );

    // ソフトウェアドライバ is not an entry: two words, as in ichiran
    let path = best_path_text_and_seq(
        "コントローラはすべての主要な画像の獲得のパッケージとまた互換性があり、いろいろソフトウェアドライバおよびプログラミングの例と来ます。",
    );
    assert!(has_run(&path, &[("ソフトウェア", 1075510), ("ドライバ", 1088560)]), "{path:?}");

    // ビール is an entry, and 生ビール takes in the run and more
    let path = best_path_text_and_seq("生ビールが安い。");
    assert!(has_run(&path, &[("生ビール", 1378780)]), "{path:?}");

    // a verb written with katakana and hiragana
    let path = best_path_text_and_seq("いつも授業をサボって友人に代返を頼むような人は嫌いです。");
    assert!(has_text_run(&path, &["を", "サボって", "友人"]), "{path:?}");
}

/// A word that covers part of a whole-word run and reaches outside it goes
/// with the pieces.
#[test]
fn word_reaching_out_of_a_katakana_word_goes_with_the_pieces() {
    // ichiran: アダルト + ゲーム業界
    let path = best_path_text_and_seq(
        "アダルトゲーム業界のクリエイターについては、後に他の様々な分野でクリエイターとしてシーンに登場するケースが見られる。",
    );
    assert!(has_run(&path, &[("アダルトゲーム", 2425340), ("業界", 1239380)]), "{path:?}");

    // ichiran: タイム + スリップした; the する form is now built on the whole word
    let path = best_path_text_and_seq("天文21年にタイムスリップしたかさねの前に現れたのは、");
    assert!(has_text_run(&path, &["に", "タイムスリップした", "かさね"]), "{path:?}");

    // ichiran: 電子メール + アドレス, which reads better; メールアドレス is an
    // entry, so 電子メール goes
    let path = best_path_text_and_seq("ログイン情報をお忘れの場合は、下記に電子メールアドレスを入力して下さい。");
    assert!(has_run(&path, &[("電子", 1443320), ("メールアドレス", 2017400)]), "{path:?}");
}

/// ～ between two kana lengthens the word, which is found as the word it
/// stretches.
#[test]
fn stretch_mark_between_kana_lengthens_the_word() {
    // ichiran: いただき + ま + す
    let path = best_path_text_and_seq("「いただきま~す」");
    assert!(has_run(&path, &[("いただきまーす", 1410800)]), "{path:?}");

    // ichiran: な + ん + だ
    let path = best_path_text_and_seq("な~んだ。");
    assert!(has_run(&path, &[("なーんだ", 2119750)]), "{path:?}");

    // ichiran: ず (unknown) + っと (unknown)
    let path = best_path_text_and_seq("私がRDを始めてから、ず〜っと見ています。");
    assert!(has_run(&path, &[("ずーっと", 1006380)]), "{path:?}");

    // a short katakana word; ichiran: ガ + ン
    let path = best_path_text_and_seq("確かに、入らない申請をされるのってガ~ンって感じですよね。");
    assert!(has_run(&path, &[("ガーン", 2207790)]), "{path:?}");

    // a word the dictionary spells with ー; ichiran: ふ (unknown) + ん
    let path = best_path_text_and_seq(
        "ふ~ん、ひどい話だな。まあでも珍しいことではないのかな。あまり思い詰めるなとしか言えんね。",
    );
    assert!(has_run(&path, &[("ふーん", 1632520)]), "{path:?}");
}

/// ー inside a hiragana word stands for nothing or for the vowel it
/// stretches.
#[test]
fn long_vowel_mark_inside_a_hiragana_word_is_dropped_or_its_vowel() {
    // どうも; ichiran: どー (unknown) + も
    let path = best_path_text_and_seq(
        "当初は犬の体や境遇に戸惑うことも多かったため「まいったな、どーも」が口グセに。",
    );
    assert!(has_run(&path, &[("どーも", 1009000)]), "{path:?}");

    // たまに; ichiran: たま + に
    let path = best_path_text_and_seq("今ミクシィは全然やってないな。たま〜にアプリで遊ぶくらい。");
    assert!(has_run(&path, &[("たまーに", 1634500)]), "{path:?}");

    // おじさん; ichiran: おじ + さーん (unknown)
    let path = best_path_text_and_seq("- リンクおじさーん！");
    assert!(has_run(&path, &[("おじさーん", 2261490)]), "{path:?}");

    // ふつう, ー at the end of the word; ichiran: ふつー (unknown)
    let path = best_path_text_and_seq(
        "つまり、ふつーのorg-modeとして使えるわけで、公開や下書きを保存しなくともローカルにファイルとして保存しておくこともできます。",
    );
    assert!(has_run(&path, &[("ふつー", 1497190)]), "{path:?}");
}

/// ー at the end of a word joins it, a word with kanji included.
#[test]
fn long_vowel_mark_after_a_word_joins_it() {
    // ichiran: 届いた + ー (unknown)
    let path = best_path_text_and_seq("PSVita届いたー！");
    assert!(has_run(&path, &[("届いたー", 10253799)]), "{path:?}");

    // ichiran: 歩いて + ー (unknown)
    let path = best_path_text_and_seq("奴は5人を射殺して昏睡状態 俺は歩いてー");
    assert!(has_run(&path, &[("俺", 1576870), ("は", 2028920), ("歩いてー", 10586640)]), "{path:?}");

    // a particle; ichiran: よ + ねー
    let path = best_path_text_and_seq("じゃないよねー");
    assert!(has_run(&path, &[("じゃない", 10019840), ("よねー", 2667510)]), "{path:?}");

    // かねぇ is itself found through another spelling and keeps its score;
    // scored as that spelling, で + すかねぇー (空く) won; ichiran: かねぇ + ー
    let path = best_path_text_and_seq("ほんとですかねぇー。");
    assert!(has_run(&path, &[("です", 1628500), ("かねぇー", 10484018)]), "{path:?}");
}

/// ー at the end of a word that a grammar rule builds joins the whole word,
/// not its last part.
#[test]
fn long_vowel_mark_after_a_compound_joins_the_compound() {
    // without it: 持って + ますー (鱒, trout); ichiran: 持ってます + ー
    let path = best_path_text_and_seq("これ持ってますー！");
    assert!(has_text_run(&path, &["これ", "持ってますー"]), "{path:?}");

    // without it: 食べ + とけー (時計, clock); ichiran: 食べとけ + ー
    let path = best_path_text_and_seq("まだまだ成長するから、好きなもの食べとけー");
    assert!(has_text_run(&path, &["もの", "食べとけー"]), "{path:?}");
}

/// ー after a particle at the end of a word is never read as a vowel.
#[test]
fn stretched_particle_at_the_end_is_not_read_as_a_vowel() {
    // read as a vowel: 早 + くくれよー (くくれよう); ichiran: 早く + くれ + よー
    let path = best_path_text_and_seq(
        "疲れたー 9連勤もあと1時間半で終わりだぜー 給料早くくれよー",
    );
    assert!(has_text_run(&path, &["給料", "早く", "くれ", "よー"]), "{path:?}");
}

/// A mark that separates two words is left alone: after a longer katakana
/// word, after kanji, after a small vowel.
#[test]
fn stretch_mark_that_separates_words_is_left_alone() {
    let path = best_path_text_and_seq(
        "また、プロローグでは「パストラール〜カタストロフ」は使用されず、「王城」と「戦い」に変更された。",
    );
    assert!(has_text_run(&path, &["パストラール", "カタストロフ"]), "{path:?}");

    let path = best_path_text_and_seq("HPを見ると1500円〜となっていますが、1500円とはお猪口の事。");
    assert!(has_text_run(&path, &["1500円", "となっています"]), "{path:?}");

    // joined, なぁー is unknown before って
    let path = best_path_text_and_seq(
        "スーツケースを持って合流される先生や先輩がかっこいいなぁ〜って、憧れたものでした。",
    );
    assert!(has_run(&path, &[("なぁ", 2029110), ("って", 2086960)]), "{path:?}");
}

/// Under the match_ichiran setting a stretched word is cut as ichiran cuts
/// it.
#[test]
fn stretched_words_are_cut_as_ichiran_cuts_them_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let texts = |sentence: &str| -> Vec<String> {
        best_path_words_with(&ctx, sentence)
            .iter()
            .map(|word| word["text"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(texts("「いただきま~す」"), ["いただき", "ま", "す"]);
    assert_eq!(texts("これ持ってますー！"), ["これ", "持ってます", "ー"]);
    assert_eq!(texts("私がRDを始めてから、ず〜っと見ています。")[5..7], ["ず", "っと"]);
}

/// A kanji suffix right after a noun takes its suffix reading: 帰国後
/// is 後 (ご), 終了時 is 時 (じ).
#[test]
fn kanji_suffix_after_a_noun_takes_the_suffix_reading() {
    // ichiran: 後 (あと, 1269320)
    let path = best_path_text_and_seq(
        "帰国後に日本人として初の物理学教授になった後に東京帝国大学(東京大学の前身)に登用された。",
    );
    assert!(has_run(&path, &[("帰国", 1221330), ("後", 2147630)]), "{path:?}");

    // ichiran: 時 (とき, 1315840)
    let path = best_path_text_and_seq("Kile の終了時に記号のリストをクリアする(C)");
    assert!(has_run(&path, &[("終了", 1333040), ("時", 2020680)]), "{path:?}");

    // ichiran: 者 (もの, 1322990)
    let path = best_path_text_and_seq(
        "石油は天の恵みであるだけでなく災いのもとでもある、とその生態学者は私たちに警告した。",
    );
    assert!(has_run(&path, &[("生態学", 1379290), ("者", 2153760)]), "{path:?}");

    // ichiran: 力 (ちから, 1554820)
    let path = best_path_text_and_seq(
        "フィット感や柔らかさは良いですが、サポート力は、あまり強くありません。",
    );
    assert!(has_run(&path, &[("サポート", 1057630), ("力", 1554840)]), "{path:?}");

    // ichiran: 外 (そと, 1203250)
    let path = best_path_text_and_seq(
        "営業日・営業時間外のメールの返信は翌営業日以降に順次対応させていただきます。",
    );
    assert!(has_run(&path, &[("営業時間", 1173450), ("外", 2227930)]), "{path:?}");
}

/// After a verb or の the same kanji keep their noun reading.
#[test]
fn kanji_after_a_verb_or_no_keeps_the_noun_reading() {
    let path = best_path_text_and_seq(
        "帰国後に日本人として初の物理学教授になった後に東京帝国大学(東京大学の前身)に登用された。",
    );
    let after_natta = path
        .iter()
        .position(|(text, _seq)| text == "なった")
        .map(|index| path[index + 1].clone());
    // 後 (あと, 1269320)
    assert_eq!(after_natta, Some(("後".to_string(), Some(1269320))), "{path:?}");

    // 仕事の後 keeps 後 (あと) as well
    let path = best_path_text_and_seq("普段、仕事の後は疲れて何もする気がしない。");
    assert!(has_run(&path, &[("の", 1469800), ("後", 1269320)]), "{path:?}");
}

/// 山 (さん), 島 (とう) and 波 (は) are suffixes after katakana only; after
/// kanji, where names have them, they stay やま, しま and なみ.
#[test]
fn san_tou_and_ha_are_suffixes_after_katakana_only() {
    for (sentence, before, kanji, seq) in [
        // ichiran: しま (1446760), なみ (1470970), やま (1302680) in every case
        ("同年6月にバリ島で結婚式を挙げ、招待客に祝福された。", "バリ", "島", 2085760),
        (
            "それはプラズマ中の荷電粒子のドリフトと密接に結びついているので、ドリフト波( drift wave )と呼ばれる。",
            "ドリフト",
            "波",
            2844141,
        ),
        (
            "さらに南のグレン・ハイウェイ22km地点にあるキング山州立レクリエーション・サイトにもキャンプ場があります。",
            "キング",
            "山",
            2085690,
        ),
        ("石垣島の南東百六十海里の沖に低気圧が発生して北西に進みつゝあると云ふのであった。", "石垣", "島", 1446760),
        ("1973年には立風書房で『池波正太郎自選傑作集』全5巻を刊行。", "池", "波", 1470970),
        ("なほ見たし花に明け行く神の顔(葛城山)", "葛城", "山", 1302680),
    ] {
        let path = best_path_text_and_seq(sentence);
        let after = path.windows(2).find(|pair| pair[0].0 == before && pair[1].0 == kanji).map(|pair| pair[1].1);
        assert_eq!(after, Some(Some(seq)), "{before}{kanji}: {path:?}");
    }
}

/// Under the match_ichiran setting 帰国後 keeps ichiran's 後 (あと).
#[test]
fn kanji_suffix_after_a_noun_keeps_ichiran_s_reading_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let path: Vec<(String, Option<i64>)> = best_path_words_with(
        &ctx,
        "帰国後に日本人として初の物理学教授になった後に東京帝国大学(東京大学の前身)に登用された。",
    )
    .iter()
    .map(|word| (word["text"].as_str().unwrap_or_default().to_owned(), word["seq"].as_i64()))
    .collect();
    assert!(has_run(&path, &[("帰国", 1221330), ("後", 1269320)]), "{path:?}");
}

/// The bonus needs a plain noun before the kanji; after a conjugated
/// verb or a noun + する form the kanji keeps its noun reading.
#[test]
fn kanji_suffix_bonus_skips_conjugated_words() {
    let path = best_path_text_and_seq("起訴された後は、当該事件との関係においては被告人と呼ばれる。");
    let after_kiso = path
        .iter()
        .position(|(text, _seq)| text == "起訴された")
        .map(|index| path[index + 1].clone());
    // 後 (あと, 1269320)
    assert_eq!(after_kiso, Some(("後".to_string(), Some(1269320))), "{path:?}");

    let path = best_path_text_and_seq(
        "今までなんとく知っていたけど来たことなかったシリ〜ズ、クタの丼呑(どんどん)ですが、そーいえばこの前バリベーカリーでお茶した時にディスカウントチケットをもらったんでした。",
    );
    let after_ocha = path
        .iter()
        .position(|(text, _seq)| text == "お茶した")
        .map(|index| path[index + 1].clone());
    // 時 (とき, 1315840)
    assert_eq!(after_ocha, Some(("時".to_string(), Some(1315840))), "{path:?}");
}

/// No bonus when the noun and the kanji are one dictionary word
/// together; the word stays whole.
#[test]
fn kanji_suffix_bonus_keeps_a_word_that_holds_the_kanji() {
    let path = best_path_text_and_seq(
        "ローレンス・ライトの調査によれば、アルカーイダは1988年8月11日に、ビン・ラーディン、アッザーム、およびジハード団の幹部数名による合意によって結成され",
    );
    assert!(has_run(&path, &[("幹部", 1212170), ("数名", 1373290)]), "{path:?}");

    let path = best_path_text_and_seq(
        "局長近藤勇、副長土方歳三、一番隊組長沖田総司ら新選組の代表者が天然理心流試衛館の剣客であった",
    );
    assert!(has_run(&path, &[("副長", 2013950)]), "{path:?}");

    let path = best_path_text_and_seq(
        "特にアクティブサスペンションはニューウェイの作りだすマシンの空力的に神経質な部分を補っていたため",
    );
    assert!(has_run(&path, &[("空力", 2832446), ("的", 1437260)]), "{path:?}");
}

/// Suffix entries with no common mark (物 ぶつ, 港 こう) stay
/// candidates past the cut of low-scoring words for the same text, so the
/// bonus can pick them after a noun; after a verb 港 stays みなと.
#[test]
fn kanji_suffix_entries_without_a_common_mark_are_offered() {
    let path = best_path_text_and_seq(
        "タンディッシュでは、溶鋼中の有害な非金属介在物を浮かび上がらせて除去する。",
    );
    // ichiran: 物 (もの, 1502390)
    assert!(has_run(&path, &[("介在", 1198080), ("物", 2095920)]), "{path:?}");

    let path = best_path_text_and_seq(
        "オフショア・レースはスタート港から出港し、ゴールに指定された港までの所要時間を競うレースで、10人上が乗る大型艇が主流。",
    );
    // ichiran: 港 (みなと, 1279990)
    assert!(has_run(&path, &[("スタート", 1069370), ("港", 2085750)]), "{path:?}");
    let after_shitei = path
        .iter()
        .position(|(text, _seq)| text == "指定された")
        .map(|index| path[index + 1].clone());
    assert_eq!(after_shitei, Some(("港".to_string(), Some(1279990))), "{path:?}");
}

/// 人 じん after a noun; a word ending in 人 stays whole.
#[test]
fn kanji_suffix_jin_after_a_noun() {
    let path = best_path_text_and_seq(
        "当事者であるパレスチナ人は「合意内容はイスラエルの主張寄りであり、パレスチナ人のためのものではなく、エジプトとイスラエルのための合意である」と合意に反対した。",
    );
    // ichiran: 人 (ひと, 1580640)
    assert!(has_run(&path, &[("パレスチナ", 1102940), ("人", 1366410)]), "{path:?}");

    let path = best_path_text_and_seq("狩人は犬を放ち、それについていくようにと空海に告げた。");
    assert!(has_run(&path, &[("狩人", 1328750), ("は", 2028920)]), "{path:?}");
}

/// No bonus when the noun is a word of two or more characters
/// followed by the start of a word that ends with the kanji: 日本 + 国内
/// stays, not 日本国 + 内.
#[test]
fn kanji_suffix_bonus_leaves_a_word_across_the_boundary() {
    let path = best_path_text_and_seq(
        "なお、北朝鮮による人工衛星の打ち上げは、国際社会から事実上の弾道ミサイル発射実験と見なされており、国際連合安全保障理事会決議1718と1874と2087でも禁止されているため、特に日本国内においては、人工衛星打ち上げであってもロケットではなくミサイルと報道されている。",
    );
    assert!(has_text_run(&path, &["日本", "国内", "において"]), "{path:?}");

    let path = best_path_text_and_seq(
        "銚子市長の岡野俊昭氏は、「『桃太郎電鉄』ラッピング電車で銚子電鉄を全国にPRできることに感謝しています。",
    );
    assert!(has_text_run(&path, &["銚子", "市長", "の"]), "{path:?}");

    let path = best_path_text_and_seq(
        "2018年6月に探査目標であるリュウグウに到着、2018年9〜10月に探査機器を表面に下ろしたほか、2019年2月には第1回タッチダウン、2019年7月には第2回のタッチダウンを実施、サンプル採取を試みた。",
    );
    assert!(has_text_run(&path, &["探査", "機器", "を"]), "{path:?}");

    let path = best_path_text_and_seq("- 開始日時：9月19日午前0時");
    assert!(has_text_run(&path, &["開始", "日時"]), "{path:?}");
}

/// The particle も is not cut off a following の-word or って:
/// 引き締める + もの + です, 過半数 + を + もって; も before a word that
/// does not start with の stays.
#[test]
fn particle_mo_is_not_cut_off_mono_or_motte() {
    let path = best_path_text_and_seq(
        "これは、マシンによってインナーマッスルを強制的に運動させることで緩みを引き締めるものです。",
    );
    // ichiran: 引き締める / も / のです
    assert!(!has_text_run(&path, &["も", "のです"]), "{path:?}");
    assert!(path.iter().any(|(text, _seq)| text.starts_with("もの")), "{path:?}");

    let path = best_path_text_and_seq("大統領は投票の過半数をもって選ばれる。");
    // ichiran: を / も / って
    assert!(!has_text_run(&path, &["も", "って"]), "{path:?}");

    let path = best_path_text_and_seq("旦那の給料も多いほうではないのに、もっと計画性をもってほしかった私。");
    assert!(has_text_run(&path, &["給料", "も", "多い"]), "{path:?}");
}

/// X側から is 側 (がわ) + から after a noun, not the expression
/// 側から (そばから).
#[test]
fn side_after_a_noun_is_gawa() {
    let path = best_path_text_and_seq(
        "非決定性は、解が唯一とは限らない場合、処理系側から見てひとつの解に決定できない場合、外部からの選択の余地を与える。",
    );
    // ichiran: 側から (そばから, 2128130)
    assert!(has_run(&path, &[("側", 1581310), ("から", 1002980)]), "{path:?}");
}

/// No suffix bonus after a hiragana-only noun (まま + 人 stays ひと)
/// or for 人 (じん) after a numeral (数百人, 数万人); 星 is not in the list
/// (5つ星 stays ほし).
#[test]
fn kanji_suffix_bonus_skips_hiragana_nouns_numerals_and_hoshi() {
    let path = best_path_text_and_seq("ことばは神であられるまま人となられ、私たちの間に住まわれました。");
    assert!(has_run(&path, &[("まま", 1585410), ("人", 1580640)]), "{path:?}");

    // with the bonus: 数万 + 人 (じん)
    let path = best_path_text_and_seq("少なくとも数百人が死亡、数万人が家を失い住む場所をうしなっている。");
    assert!(has_run(&path, &[("数", 1580825), ("万人", 1584500)]), "{path:?}");

    let path = best_path_text_and_seq("5つ星ホテルに泊まるつもりなんだ。");
    assert!(has_run(&path, &[("星", 1376310), ("ホテル", 1122650)]), "{path:?}");
}

/// A one-kanji prefix before a noun of two or more characters takes
/// its prefix reading: 高エネルギー 高 (こう), 要注目 要 (よう), 小部隊 小
/// (しょう); 高橋 (a one-kanji second part) keeps 高 (たか).
#[test]
fn kanji_prefix_before_a_noun_takes_the_prefix_reading() {
    let path = best_path_text_and_seq(
        "しかし、アスタチン211は細胞殺傷性の高エネルギーのα線を放出するため、癌の治療という用途に期待されている。",
    );
    // ichiran: 高 (たか, 1633260)
    assert!(has_run(&path, &[("高", 2183260), ("エネルギー", 1029430)]), "{path:?}");

    let path = best_path_text_and_seq(
        "どちらのジョッキーにしても夏季の小倉競馬では要注目のジョッキーです。",
    );
    // ichiran: 要 (かなめ, 1609600)
    assert!(has_run(&path, &[("要", 2188720), ("注目", 1426670)]), "{path:?}");

    let path = best_path_text_and_seq(
        "射場決定から発射までの所要時間は、4 - 6時間程度で、機動性の高い小部隊で、一度も敵空軍に捕捉されたことはなかった。",
    );
    assert!(has_run(&path, &[("小", 2083540), ("部隊", 1499430)]), "{path:?}");

    let path = best_path_text_and_seq(
        "(高橋太郎・鈴木泰・工藤真由美らは「対象語」と同じ文の成分を、主語・述語が表す事柄の組み立てを明示するために、その成り立ちに参加する物を補うという文中における機能の観点から、「補語」と呼んでいる。",
    );
    assert!(has_run(&path, &[("高", 1633260), ("橋", 1237410)]), "{path:?}");
}

/// No 物 (ぶつ) bonus after a katakana word: スポーツ物 and セレブ物
/// (genres) keep もの; 介在物 after a kanji noun still takes ぶつ.
#[test]
fn kanji_suffix_butsu_skips_katakana_genre_words() {
    let path = best_path_text_and_seq(
        "一方、百合要素のあるスポーツ物では1997年のアニメに「バトルアスリーテス大運動会」が存在していたが、少女漫画でも2004年に『ちゃお』でギャグ物の『スパーク!",
    );
    assert!(has_run(&path, &[("スポーツ", 1073210), ("物", 1502390)]), "{path:?}");

    let path = best_path_text_and_seq(
        "少女漫画では1970年代後半より外国を舞台とした作品が減少していき、代わりにセレブ物の『有閑倶楽部』が登場して人気となった。",
    );
    assert!(has_run(&path, &[("セレブ", 2080790), ("物", 1502390), ("の", 1469800)]), "{path:?}");

    let path = best_path_text_and_seq("ゴム状あるいはセラミックス状の介在物が生じる。");
    assert!(has_run(&path, &[("介在", 1198080), ("物", 2095920)]), "{path:?}");
}

/// Hiragana words that lost to two shorter kana words by a few points
/// get a bonus: もと, ないし (after a character that is not hiragana), よい,
/// わが, とおり. ないし after hiragana stays ない + し (少なくないし,
/// よくないし).
#[test]
fn kana_word_bonus_keeps_whole_hiragana_words() {
    // ichiran: も + と
    let path = best_path_text_and_seq("もとの場所に戻して下さい。");
    assert!(has_text_run(&path, &["もと", "の", "場所"]), "{path:?}");

    // ichiran: ない + し
    let path = best_path_text_and_seq(
        "金銭証書などで間違いを防ぐため「漆」ないし「柒」を用いることがある。",
    );
    assert!(has_text_run(&path, &["漆", "ないし", "柒"]), "{path:?}");

    // ichiran: よ + いか
    let path = best_path_text_and_seq("彼は何を答えてよいか考えた。");
    assert!(has_text_run(&path, &["答えて", "よい", "か"]), "{path:?}");

    let path = best_path_text_and_seq("またわが許から慈愛と清純な心を授けた。");
    assert!(has_run(&path, &[("わが", 1606620)]), "{path:?}");

    // ichiran: と + おり
    let path = best_path_text_and_seq("お前は思ったとおりだ");
    assert!(has_text_run(&path, &["思った", "とおり", "だ"]), "{path:?}");

    let path = best_path_text_and_seq(
        "博物館や美術館、無料のところが少なくないし、有料であってもたいしたことはない。",
    );
    assert!(!has_text_run(&path, &["ないし"]), "{path:?}");
    let path = best_path_text_and_seq("それもよくないし");
    assert!(has_run(&path, &[("よくない", 10124367), ("し", 2086640)]), "{path:?}");

    // no もと bonus after か: かも + と
    let path = best_path_text_and_seq("協力要請をするかもと言ったね");
    assert!(has_run(&path, &[("かも", 2143350), ("と", 1008490)]), "{path:?}");
    let path = best_path_text_and_seq(
        "アフガン公共事業庁の監督のもと、ウズベキスタン国境の貨物駅Hayratanからマザーリシャリーフまでの鉄道建設が進み、2011年8月20 - 21日に開業した。",
    );
    assert!(has_run(&path, &[("の", 1469800), ("もと", 1260670)]), "{path:?}");
}

/// 中 after a verb in its plain form is なか ("amid"): ボイコットする中で,
/// 遂行する中、 (ichiran: ちゅう). 授業中 stays one word.
#[test]
fn naka_after_a_plain_verb() {
    let path = best_path_text_and_seq(
        "1992年、ボスニア政府はセルビア人がボイコットする中で国民投票(英語版)を強行し、独立を決定した。",
    );
    // ichiran: 中 (ちゅう, 1620400)
    assert!(has_run(&path, &[("中", 1423310), ("で", 2028980)]), "{path:?}");

    let path = best_path_text_and_seq(
        "他の部隊が順調に作戦を遂行する中、東岸への上陸を担当していた堀江支隊は兵員の揚陸に困難を極めていた。",
    );
    assert!(has_text_run(&path, &["遂行する", "中"]), "{path:?}");
    assert!(has_run(&path, &[("中", 1423310)]), "{path:?}");

    let path = best_path_text_and_seq("授業中、ふと時計を見るとあと5分で終了だった。");
    assert!(has_run(&path, &[("授業中", 1885500)]), "{path:?}");
}

/// 土 is ど (Saturday) alone between punctuation, (土) and 土・日, and
/// before a noun: 土休日 (ichiran: つち). 土地 stays one word.
#[test]
fn do_for_saturday_and_before_a_noun() {
    let path = best_path_text_and_seq("土・日に働くという考え方は好きじゃない。");
    // ichiran: 土 (つち, 1445270)
    assert!(has_run(&path, &[("土", 2248580)]), "{path:?}");

    let path = best_path_text_and_seq(
        "いよいよ、第1回入学試験が、10/1(土)に近づいてまいりました！",
    );
    assert!(has_run(&path, &[("土", 2248580)]), "{path:?}");

    let path = best_path_text_and_seq("土休日は9時頃から19時頃まですべて4両編成が組まれる。");
    assert!(has_run(&path, &[("土", 2248580), ("休日", 1228040)]), "{path:?}");

    let path = best_path_text_and_seq("その土地は川に向かって緩やかに傾斜している。");
    assert!(has_run(&path, &[("土地", 1445470)]), "{path:?}");

    // 土 (ど) as a prefix only before a day word: 土主体 is つち
    let path = best_path_text_and_seq(
        "「アメリカ型の土主体のダートコースに戻すべき」",
    );
    assert!(has_run(&path, &[("土", 1445270), ("主体", 1325840)]), "{path:?}");
    let path = best_path_text_and_seq("土祝日のみ運行");
    assert!(has_run(&path, &[("土", 2248580), ("祝日", 1337500)]), "{path:?}");
}

/// 末 after a word ending in 年, 月, 代, 週, 期 or 紀 is まつ, not the
/// expression 末に (すえに): 古代末に, 同年末に. 熟考の末に keeps 末に and
/// 幕末 stays one word. 種 after a noun is しゅ (海産種); 畑に種 stays たね.
#[test]
fn matsu_after_a_time_word_and_shu_after_a_noun() {
    let path = best_path_text_and_seq("古代末にはアテネも衰退していく。");
    // ichiran: 末に (すえに, 1525280)
    assert!(has_run(&path, &[("古代", 1265760), ("末", 1525260)]), "{path:?}");

    let path = best_path_text_and_seq("同年末にフィッカデンティが退任。");
    assert!(has_run(&path, &[("同年", 1453220), ("末", 1525260), ("に", 2028990)]), "{path:?}");

    let path = best_path_text_and_seq(
        "しかし熟考の末にこの説に賛成する科学者は恐らく一人もないであろう。",
    );
    assert!(has_run(&path, &[("の", 1469800), ("末に", 1525280)]), "{path:?}");

    let path = best_path_text_and_seq(
        "幕末には嘉永6年(1853年)にアメリカ艦隊司令長官マシュー・ペリーが日本との通商を求めて来航し、翌嘉永7年1月には下田・函館両港が開港する。",
    );
    assert!(has_run(&path, &[("幕末", 1607460)]), "{path:?}");

    let path = best_path_text_and_seq("ネズミギス科・サバヒー科は海産種である。");
    // ichiran: 種 (たね, 1328820)
    assert!(has_run(&path, &[("海産", 1773010), ("種", 1328810)]), "{path:?}");

    let path = best_path_text_and_seq("農夫が畑に種を蒔いている。");
    assert!(has_run(&path, &[("に", 2028990), ("種", 1328820)]), "{path:?}");
}

/// 入り after に is はいり (作業に入り; ichiran: the noun 入り いり);
/// お気に入り stays one word. Kana 言う after は or と is not cut into はい
/// / とい + the rest: とはいっても, 天使はいいました.
#[test]
fn hairi_after_ni_and_kana_iu_after_wa() {
    let path = best_path_text_and_seq(
        "翌週から監督は絵コンテ作業に入り、メインスタッフたちも本格的な制作準備に入った。",
    );
    // ichiran: 入り (いり, 1465410)
    assert!(has_run(&path, &[("に", 2028990), ("入り", 10124014)]), "{path:?}");

    let path = best_path_text_and_seq("太郎はお母さんのお気に入りだ。");
    assert!(has_run(&path, &[("お気に入り", 1610620)]), "{path:?}");

    // ichiran: と + はい + って + も
    let path = best_path_text_and_seq("とはいってもちゃんと理由も有ります！");
    assert!(has_text_run(&path, &["とは", "いっても", "ちゃんと"]), "{path:?}");

    let path = best_path_text_and_seq("」と、天使はいいました。");
    assert!(has_run(&path, &[("は", 2028920), ("いいました", 10114858)]), "{path:?}");
}

/// A multi-word entry whose meaning does not fit the text
/// around it gives way to its pieces: すると inside a clause, とも before a
/// verb of saying, になると before a verb of saying, となり before a new
/// clause. Where the meaning fits they stay: すると starting a chunk, 2人とも,
/// になると "when it comes to", のとなり.
#[test]
fn entry_context_suruto_tomo_ninaruto_tonari() {
    // ichiran: 辞職 / を / すると / 言った
    let path = best_path_text_and_seq("スミスが選ばれたら、彼は辞職をすると言った。");
    assert!(has_run(&path, &[("を", 2029010), ("する", 1157170), ("と", 1008490)]), "{path:?}");
    let path = best_path_text_and_seq("すると、その2人の人間関係ができます。");
    assert!(has_run(&path, &[("すると", 1006280)]), "{path:?}");

    // ichiran: 法 / とも / 呼ばれる
    let path = best_path_text_and_seq(
        "彼らの名前の文字からKKR法と呼ばれるが、計算手法の基礎にグリーン関数が用いられることからグリーン関数法とも呼ばれる。",
    );
    assert!(has_run(&path, &[("法", 1517150), ("と", 1008490), ("も", 2028940)]), "{path:?}");
    let path = best_path_text_and_seq("彼の兄弟は2人とも知らない。");
    assert!(has_text_run(&path, &["2人", "とも", "知らない"]), "{path:?}");

    // ichiran: 時代 / になると / いわれた
    let path = best_path_text_and_seq(
        "引き続き年5%-7%の高い経済成長が見込まれ、21世紀は日本の時代になるといわれた(ジャパン・アズ・ナンバーワン)。",
    );
    assert!(has_run(&path, &[("時代", 1316300), ("に", 2028990), ("なる", 1375610)]), "{path:?}");
    let path = best_path_text_and_seq("夏になると、ここは雨が多く降りやすいんです。");
    assert!(has_run(&path, &[("夏", 1191320), ("になると", 2084000)]), "{path:?}");

    // ichiran: 不可能 / となり (隣)
    let path = best_path_text_and_seq(
        "そのため、病状が悪化すると自力で立つことが不可能となり、最終的には死へ到る。",
    );
    assert!(has_run(&path, &[("不可能", 1491520), ("と", 1008490), ("なり", 2029070)]), "{path:?}");
    let path = best_path_text_and_seq(
        "場所は、名古屋駅からレジャックの交差点を左に折れてかに本家のとなりです。",
    );
    assert!(has_run(&path, &[("の", 1469800), ("となり", 1555830), ("です", 1628500)]), "{path:?}");
}

/// とは before a word of difference is と + は (君のとは違う)
/// and stays before 何か; ので before ある as a copula is の + で (ないので
/// ある) and stays before ある程度; 物の "a mere" only before a number.
#[test]
fn entry_context_towa_node_mono_no() {
    // ichiran: の / とは / 違う
    let path = best_path_text_and_seq("私の計画は君のとは違う。");
    assert!(has_run(&path, &[("と", 1008490), ("は", 2028920), ("違う", 1158880)]), "{path:?}");
    let path = best_path_text_and_seq(")、「人間とは何か」(Was ist der Mensch?");
    assert!(has_run(&path, &[("人間", 1366770), ("とは", 2028950), ("何か", 1188270)]), "{path:?}");

    // ichiran: ない / ので / ある
    let path = best_path_text_and_seq("かれの外に，あなたがたに神はないのである。");
    assert!(has_run(&path, &[("の", 1469800), ("で", 2028980), ("ある", 1296400)]), "{path:?}");
    let path = best_path_text_and_seq(
        "画像も公開できますがデータ容量が大きいとエラーになりますのである程度縮小してから添付してください。",
    );
    assert!(has_run(&path, &[("ので", 1009970), ("ある程度", 1981700)]), "{path:?}");

    // ichiran: あらゆる / 物の / 価格
    let path = best_path_text_and_seq(
        "シニックと言うのは何だ?あらゆる物の価格を知って、いかなる物の価値を知らぬ人間である。",
    );
    assert!(has_run(&path, &[("あらゆる", 1586780), ("物", 1502390), ("の", 1469800)]), "{path:?}");
}

/// そこで "so" after a particle is そこ + で; ことから before
/// 始める is こと + から; ものになる after a modifier is もの + に + なる;
/// のく "to step aside" before に is の + くに.
#[test]
fn entry_context_sokode_kotokara_mononinaru_noku() {
    // ichiran: は / そこで / 終わり
    let path = best_path_text_and_seq("恋はそこで終わりではありません。");
    assert!(has_run(&path, &[("そこ", 1006670), ("で", 2028980)]), "{path:?}");

    // ichiran: 試す / ことから / 始めました
    let path = best_path_text_and_seq(
        "全身に使用可能とのことでしたが、私が重点的に使いたかったのは顔だったため、まずはサンプルをもらってきて試すことから始めました。",
    );
    assert!(has_run(&path, &[("こと", 1313580), ("から", 1002980)]), "{path:?}");
    // ことから before a comma stays
    let path = best_path_text_and_seq(
        "県北部は粟が多く収穫されたことから「粟国」(あわのくに)、県南部は「長国」(ながのくに)であったが、後に統合され、令制国では阿波国(あわのくに)と呼ばれていた。",
    );
    assert!(has_run(&path, &[("ことから", 2026620)]), "{path:?}");
    // ichiran: あわ / のく / に
    assert!(has_run(&path, &[("の", 1469800), ("くに", 1592250)]), "{path:?}");

    // ichiran: 不明瞭 / な / ものになっている
    let path = best_path_text_and_seq(
        "式に余分の変数を加えたことによって、この実験結果は不明瞭なものになっている。",
    );
    assert!(has_text_run(&path, &["な", "もの", "に", "なっている"]), "{path:?}");
}

/// Under the match_ichiran setting the multi-word entries keep ichiran's
/// choice.
#[test]
fn entry_context_is_off_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "スミスが選ばれたら、彼は辞職をすると言った。");
    assert_eq!(word_with_text(&words, "すると")["seq"], json!(1006280));
    // とは comes with two alternatives: the entry and と + は as one word
    let words = best_path_words_with(&ctx, "私の計画は君のとは違う。");
    let towa = words
        .iter()
        .find(|word| word["alternative"][0]["text"] == "とは")
        .unwrap_or_else(|| panic!("no word とは in {words:?}"));
    assert_eq!(towa["alternative"][0]["seq"], json!(2028950));
}

/// 一人で and 自分で before ある as a copula are X + で (一人
/// である) and stay before a verb; あるとき after a particle is ある + とき
/// and stays at the start; ところへ after の is ところ + へ and stays after a
/// verb; この節 before a particle is この + 節.
#[test]
fn entry_context_de_copula_arutoki_tokoroe_konosetsu() {
    // ichiran: の / 一人で / ある
    let path = best_path_text_and_seq("音楽に関しては、彼は最も有名な批評家の一人である。");
    assert!(has_run(&path, &[("一人", 1576150), ("で", 2028980), ("ある", 1296400)]), "{path:?}");
    let path = best_path_text_and_seq("一人で森の奥に入っちゃだめだ");
    assert!(has_run(&path, &[("一人で", 1163700)]), "{path:?}");
    // ichiran: 続ける / 自分で / ありたい
    let path = best_path_text_and_seq("理想を追い求め、努力し続ける自分でありたい。");
    assert!(has_text_run(&path, &["自分", "で", "ありたい"]), "{path:?}");
    let path = best_path_text_and_seq("問題がなんであれ");
    assert!(has_text_run(&path, &["が", "なんで", "あれ"]), "{path:?}");

    // ichiran: が / あるとき / は
    let path = best_path_text_and_seq("時間があるときは今でもたまに一緒に来てくれるのがうれしいです。");
    assert!(has_run(&path, &[("が", 2028930), ("ある", 1296400), ("とき", 1315840)]), "{path:?}");
    let path = best_path_text_and_seq("左全域的かつ右全域的であるときに限って対応と呼ぶこともある。");
    assert!(has_run(&path, &[("で", 2028980), ("ある", 1296400), ("とき", 1315840)]), "{path:?}");
    let path = best_path_text_and_seq("あるときアポローンとポセイドーンはゼウスに対する反乱をくわだてた。");
    assert!(has_run(&path, &[("あるとき", 1153610)]), "{path:?}");

    // ichiran: の / ところへ / ブドウ酒
    let path = best_path_text_and_seq("わたしのところへブドウ酒を回して下さい。");
    assert!(has_run(&path, &[("の", 1469800), ("ところ", 1343100), ("へ", 2029000)]), "{path:?}");
    let path = best_path_text_and_seq("仕事に出かけようとしているところへ電話が鳴った。");
    assert!(has_run(&path, &[("ところへ", 2097010), ("電話", 1443840)]), "{path:?}");

    // ichiran: この節 / では
    let path = best_path_text_and_seq("この節では、ゲーム本編内で語られる設定を中心に記述する。");
    assert!(has_run(&path, &[("この", 1582920), ("節", 1386140)]), "{path:?}");
}

/// そうですね and と言って only start a chunk (好きだそうですね
/// is そう + です + ね); a word left over once とも, すると or とは is dropped
/// does not take its place (よいとも言われ is よい + と + も, 薬だったりする
/// is だったり + する, 物質のときとは is とき + と + は).
#[test]
fn entry_context_soudesune_toitte_and_left_over_words() {
    // ichiran: だ / そうですね
    let path = best_path_text_and_seq("あなた方アメリカ人はあちこち引っ越すのが好きだそうですね。");
    assert!(has_run(&path, &[("そう", 1006610), ("です", 1628500), ("ね", 2029080)]), "{path:?}");
    let path = best_path_text_and_seq("そうですね、部屋を掃除したりします。");
    assert!(has_run(&path, &[("そうですね", 2008670)]), "{path:?}");
    // ichiran: だ / と言って / よ
    let path = best_path_text_and_seq("私が魔女だと言ってよ。");
    assert!(has_text_run(&path, &["だ", "と", "言って", "よ"]), "{path:?}");

    // ichiran: よい / とも / 言われていた
    let path = best_path_text_and_seq("また、中国では、庚申の日には、菜食するのがよいとも言われていた。");
    assert!(has_run(&path, &[("よい", 1605820), ("と", 1008490), ("も", 2028940)]), "{path:?}");
    // before: だった / りする / と
    let path = best_path_text_and_seq("肌が元々敏感肌だったりするとインパクトが強すぎることがあるようです。");
    assert!(has_run(&path, &[("だったり", 10535346), ("する", 1157170), ("と", 1008490)]), "{path:?}");
    // before: だった / りする / とき; ichiran: だったり / すると / きも
    let path = best_path_text_and_seq(
        "痛み止めとか、内科で別の病気でもらうのと同じ薬だったりするときもありますが、なんか歯科のが安いイメージ。",
    );
    assert!(has_run(&path, &[("だったり", 10535346), ("する", 1157170), ("とき", 1315840)]), "{path:?}");
    // だ before する stays out: からだして is から + だして
    let path = best_path_text_and_seq(
        "丁寧な対応、のしも綺麗に仕上げていただき、ダンボールからだして、そのままお渡しできました。",
    );
    assert!(has_run(&path, &[("から", 1002980), ("だして", 10357419)]), "{path:?}");
    // ichiran: とき / とは
    let path = best_path_text_and_seq(
        "ただし純物質のときとは違って、大抵の場合は沸騰し続けるうちに溶液の温度が少しずつ上昇していく。",
    );
    assert!(has_run(&path, &[("とき", 1315840), ("と", 1008490), ("は", 2028920)]), "{path:?}");
}

/// Under the match_ichiran setting だったり is followed by ichiran's すると
/// and あるとき stays after a particle.
#[test]
fn entry_context_step_two_is_off_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(
        &ctx,
        "痛み止めとか、内科で別の病気でもらうのと同じ薬だったりするときもありますが、なんか歯科のが安いイメージ。",
    );
    assert_eq!(word_with_text(&words, "だったり")["seq"], json!(10535346));
    assert_eq!(word_with_text(&words, "すると")["seq"], json!(1006280));
    let words = best_path_words_with(&ctx, "時間があるときは今でもたまに一緒に来てくれるのがうれしいです。");
    assert_eq!(word_with_text(&words, "あるとき")["seq"], json!(1153610));
}

/// のです does not follow the particle も, so 製造されたもの
/// です is もの + です; も before other の-words stays (何年ものちに).
#[test]
fn particle_mo_is_not_followed_by_nodesu() {
    // ichiran: 製造された / も / のです
    for sentence in [
        "この飛行機はフランスで製造されたものです。",
        "品質管理が徹底されているアイテムを選ぶように心がけたいものです。",
        "それぞれ、丸・電球・チェックボックス・帽子をデザインしたものです。",
    ] {
        let path = best_path_text_and_seq(sentence);
        assert!(has_run(&path, &[("もの", 1502390), ("です", 1628500)]), "{sentence} {path:?}");
    }
    let path = best_path_text_and_seq("そして何年ものちに再び男の子は、戻ってきた。");
    assert!(has_text_run(&path, &["何年", "も", "のち"]), "{path:?}");

    // under the match_ichiran setting も + のです stays
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "この飛行機はフランスで製造されたものです。");
    assert_eq!(word_with_text(&words, "のです")["seq"], json!(2087820));
}

/// A one-kanji word does not cut a common two-kanji word
/// after a head word of two or more characters (経済学 + 科 is 経済 + 学科);
/// a one-kanji head (冷戦 + 中) stays, and number words are not its: 1990年代
/// is 1990 + 年代 (kani_counter_after_number).
#[test]
fn one_kanji_word_does_not_cut_a_two_kanji_word() {
    // ichiran: 経済学 / 科
    let path = best_path_text_and_seq("近畿大学商経学部経済学科を卒業後上京し、ライター・編集業に携わる。");
    assert!(has_run(&path, &[("経済", 1251320), ("学科", 1206590)]), "{path:?}");
    // ichiran: 雲南市 / 民
    let path = best_path_text_and_seq("雲南市民の足となって走っているのが『雲南市民バス』です。");
    assert!(has_run(&path, &[("雲南", 12317523), ("市民", 1308690), ("の", 1469800)]), "{path:?}");
    // ichiran: 生理学 / 会
    let path = best_path_text_and_seq("日本生理学会では体の基本的な機能と仕組みを解き明かそうとしています。");
    assert!(has_run(&path, &[("生理", 1379580), ("学会", 1206610)]), "{path:?}");

    let path = best_path_text_and_seq(
        "冷戦中だったため、西側の状況は国家にとっても国民にとっても指標であったが、東ドイツは西ドイツの経済成長の速度に、端から追いついておらず、このことは国民を怒らせた。",
    );
    assert!(has_run(&path, &[("冷戦", 1557060), ("中", 1620400)]), "{path:?}");
    let path = best_path_text_and_seq(
        "自動改札機は、1990年代初頭からの各駅への本格導入以前にも1974年頃から有楽町線銀座一丁目駅とともに試験的に設置されていた。",
    );
    assert!(has_text_run(&path, &["1990", "年代", "初頭"]), "{path:?}");

    // under the match_ichiran setting 経済学 + 科 stays
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "近畿大学商経学部経済学科を卒業後上京し、ライター・編集業に携わる。");
    assert_eq!(word_with_text(&words, "経済学")["seq"], json!(1251380));
    assert_eq!(word_with_text(&words, "科")["seq"], json!(1192680));
}

/// Expression entries in a context their meaning does not
/// fit are their parts: ということは inside a chunk, 死に after の, 無いと,
/// と + よばれた, なか after a verb, その上 before の, どうした + って at the
/// end, ように + して before a new verb, とは before an adverb and a word of
/// difference.
#[test]
fn expression_entries_split_where_the_text_has_their_parts() {
    // ichiran: だ / ということは / 明らか
    let path = best_path_text_and_seq("彼女が病気だということは明らかだ。");
    assert!(has_run(&path, &[("という", 1922760), ("こと", 1313580), ("は", 2028920)]), "{path:?}");
    let path = best_path_text_and_seq("ということは、それだけ認知度が低いいう証拠である。");
    assert!(has_run(&path, &[("ということは", 2136300)]), "{path:?}");

    // ichiran: の / 死に / 落胆している
    let path = best_path_text_and_seq("彼は妻の死に落胆している。");
    assert!(has_run(&path, &[("の", 1469800), ("死", 1310720), ("に", 2028990)]), "{path:?}");
    // ichiran: が / 無いと / 出来ない
    let path = best_path_text_and_seq("これは、よほどこの商品に自信が無いと出来ないと思います。");
    assert!(has_run(&path, &[("無い", 1529520), ("と", 1008490)]), "{path:?}");
    // ichiran: と / よ / ばれた
    let path = best_path_text_and_seq("丙号ボギー客車とよばれた。");
    assert!(has_text_run(&path, &["と", "よばれた"]), "{path:?}");
    // ichiran: 発売する / な / か
    let path = best_path_text_and_seq(
        "他社がセミプロ用のハイエンド機種を発売するなか、小型化を追求したデジタルムービーを発表。",
    );
    assert!(has_run(&path, &[("なか", 1423310)]), "{path:?}");
    let path = best_path_text_and_seq(
        "映画の上映が終了し、観客の拍手が鳴り響くなか、スタッフが舞台上で楽器のセッティングを始めると場内は期待でざわついた。",
    );
    assert!(has_run(&path, &[("なか", 1423310)]), "{path:?}");
    // ichiran: その上 / の
    let path = best_path_text_and_seq("その上のデータを回復します。");
    assert!(has_text_run(&path, &["その", "上", "の"]), "{path:?}");
    // ichiran: が / どうしたって
    let path = best_path_text_and_seq("ディスコ -サンタがどうしたって?");
    assert!(has_text_run(&path, &["どうした", "って"]), "{path:?}");
    // ichiran: 描く / ようにして / 連なる
    let path = best_path_text_and_seq(
        "アメリカ合衆国のフロリダ半島南端、および、メキシコのユカタン半島東端から、ベネズエラの北西部沿岸にかけて、少なくとも7000の島、小島、岩礁、珊瑚礁がカーブを描くようにして連なる。",
    );
    assert!(has_text_run(&path, &["ように", "して", "連なる"]), "{path:?}");
    let path = best_path_text_and_seq("テープには日が当たらないようにして下さい。");
    assert!(has_text_run(&path, &["ようにして", "下さい"]), "{path:?}");
    // ichiran: と / とは / 全く / 異なる
    let path = best_path_text_and_seq("このため睡眠と意識障害とは全く異なるものである。");
    assert!(has_text_run(&path, &["と", "は", "全く", "異なる"]), "{path:?}");
    let path = best_path_text_and_seq("いいから黙って。");
    assert!(has_run(&path, &[("いいから", 2209490)]), "{path:?}");
    // the words left once ようにして and ということは are dropped
    let path = best_path_text_and_seq("そのようにして、彼はその大学に入学した。");
    assert!(has_run(&path, &[("その", 1006830), ("ように", 1013110)]), "{path:?}");
    let path = best_path_text_and_seq(
        "彼女が都市に住んでいるか、それとも田舎に住んでいるかということは、どうでも良いことだ。",
    );
    assert!(has_text_run(&path, &["か", "という", "こと", "は"]), "{path:?}");
    // ichiran: ヒギンソン / のだ; のだ after a katakana adjective stays
    let path = best_path_text_and_seq("ヒギンソンのだ 特殊部隊でもらっただろ");
    assert!(has_text_run(&path, &["ヒギンソン", "の", "だ"]), "{path:?}");
    let path = best_path_text_and_seq("これがまた、とってもカワイイのだ」と紹介されている。");
    assert!(has_run(&path, &[("カワイイ", 1577200), ("のだ", 2849387)]), "{path:?}");

    // under the match_ichiran setting ということは stays
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "彼女が病気だということは明らかだ。");
    let toiukotowa = words
        .iter()
        .find(|word| word["text"] == "ということは" || word["alternative"][0]["text"] == "ということは")
        .unwrap_or_else(|| panic!("no word ということは in {words:?}"));
    assert!(toiukotowa.to_string().contains("2136300"), "{toiukotowa}");
}

/// ことがある, ものがある and their families are こと /
/// もの "a thing" + が + ある where something modifies こと or もの: a want
/// (言いたいこと), a word of kind (いろんなこと, ようなもの), の, an adjective
/// outside the present forms (不愉快なことはない), or a bare verb after 何も
/// or 他に (何もすることがない). もので and ものですか after の are もの +
/// で / です.
#[test]
fn koto_and_mono_expressions_after_a_modifier_are_their_parts() {
    // ichiran: な / ことはない
    let path = best_path_text_and_seq("これ以上に不愉快なことはない。");
    assert!(has_run(&path, &[("な", 2029110), ("こと", 1313580), ("は", 2028920)]), "{path:?}");
    assert!(has_text_run(&path, &["こと", "は", "ない"]), "{path:?}");
    // ichiran: やる / ことがある
    let path = best_path_text_and_seq("他にやることがあるの。");
    assert!(has_run(&path, &[("やる", 1012980), ("こと", 1313580), ("が", 2028930)]), "{path:?}");
    // ichiran: する / ことがない
    let path = best_path_text_and_seq("今日は何もすることがない。");
    assert!(has_run(&path, &[("する", 1157170), ("こと", 1313580), ("が", 2028930)]), "{path:?}");
    // ichiran: ような / ものがある
    let path = best_path_text_and_seq("脇の下にゴリゴリしたしこりのようなものがある。");
    assert!(has_run(&path, &[("ような", 2409180), ("もの", 1502390), ("が", 2028930)]), "{path:?}");
    // ichiran: ような / もので
    let path = best_path_text_and_seq("歴史は量子物理学のようなもので、観測者が観測した事象に影響してしまう。");
    assert!(has_run(&path, &[("もの", 1502390), ("で", 2028980)]), "{path:?}");
    // ichiran: の / ものですか
    let path = best_path_text_and_seq("この本は健夫のものですか。");
    assert!(has_run(&path, &[("もの", 1502390), ("です", 1628500), ("か", 2028970)]), "{path:?}");

    // after a past verb, after a verb in the present, after an adjective in
    // the present: the expression stays
    let path = best_path_text_and_seq("私はオーストラリアへ3度行ったことがある。");
    assert!(has_run(&path, &[("ことがある", 1004540)]), "{path:?}");
    let path = best_path_text_and_seq("天才は時として態度が粗野なことがある。");
    assert!(has_run(&path, &[("ことがある", 1004540)]), "{path:?}");
    let path = best_path_text_and_seq("現在、両国の不信感は根深いものがある。");
    assert!(has_run(&path, &[("根深い", 1290200), ("ものがある", 2179460)]), "{path:?}");

    // under the match_ichiran setting ことはない stays
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "これ以上に不愉快なことはない。");
    assert_eq!(word_with_text(&words, "ことはない")["seq"], json!(2585230));
}

/// ところで, ところが, そこで and ときには inside a chunk
/// are their parts (きわどいところで, こんなところが, そしてそこで, 家に
/// 着いた時には); at the start of a chunk they stay. ころ after と is the
/// end of ところ (40歳になるところ, not になると + ころ).
#[test]
fn tokoro_soko_toki_expressions_inside_a_chunk_are_their_parts() {
    // ichiran: きわどい / ところで
    let path = best_path_text_and_seq("きわどいところで終電に間に合った。");
    assert!(has_run(&path, &[("ところ", 1343100), ("で", 2028980)]), "{path:?}");
    // ichiran: こんな / ところが
    let path = best_path_text_and_seq("こんなところが本当にあるなんて、嘘みたい。");
    assert!(has_run(&path, &[("ところ", 1343100), ("が", 2028930)]), "{path:?}");
    // ichiran: そして / そこで
    let path = best_path_text_and_seq("そしてそこで旧友に会った。");
    assert!(has_run(&path, &[("そこ", 1006670), ("で", 2028980)]), "{path:?}");
    // ichiran: 着いた / 時には
    let path = best_path_text_and_seq("家に着いた時にはもう暗かった。");
    assert!(has_run(&path, &[("時", 1315840), ("には", 2215430)]), "{path:?}");
    // ichiran: になると / ころ
    let path = best_path_text_and_seq("当時彼は40歳になるところだった。");
    assert!(has_run(&path, &[("に", 2028990), ("なる", 1375610), ("ところ", 1343100)]), "{path:?}");
    // after a particle, at the start of a chunk: the expression stays
    let path = best_path_text_and_seq("良さそうにみえる馬でも時には弱ることもある。");
    assert!(has_run(&path, &[("でも", 1008460), ("時には", 1315860)]), "{path:?}");
    let path = best_path_text_and_seq("ところで、明日は暇?");
    assert!(has_run(&path, &[("ところで", 1343110)]), "{path:?}");

    // under the match_ichiran setting 時には stays
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "家に着いた時にはもう暗かった。");
    assert_eq!(word_with_text(&words, "時には")["seq"], json!(1315860));
}

/// のに is の + に where に goes with the word after
/// (研究するのに値する, 失敗したのには驚いた); かと is か + と (割ったのかと
/// 彼にたずねると, 行こうかと思っています); 本の in kanji is 本 + の
/// unless a small amount follows.
#[test]
fn noni_kato_honno_split_where_the_text_has_their_parts() {
    // ichiran: 研究する / のに / 値する
    let path = best_path_text_and_seq("その論文は注意深く研究するのに値する。");
    assert!(has_run(&path, &[("の", 1469800), ("に", 2028990), ("値する", 1609040)]), "{path:?}");
    // ichiran: 失敗した / のに / は / 驚いた
    let path = best_path_text_and_seq("彼が失敗したのには驚いた。");
    assert!(has_run(&path, &[("の", 1469800), ("には", 2215430)]), "{path:?}");
    // ichiran: から / な / のに / 気がついた
    let path = best_path_text_and_seq("鳥かごがからなのに気がついた。");
    assert!(has_text_run(&path, &["な", "の", "に", "気がついた"]), "{path:?}");
    // ichiran: 割った / の / かと
    let path = best_path_text_and_seq("誰が窓ガラスを割ったのかと彼にたずねると、少年達は皆自分ではないという顔をした。");
    assert!(has_run(&path, &[("のか", 2527710), ("と", 1008490)]), "{path:?}");
    // ichiran: 本の / 最初
    let path = best_path_text_and_seq("その本の最初の数ページは飛ばしたんだ。");
    assert!(has_run(&path, &[("本", 1522150), ("の", 1469800), ("最初", 1293990)]), "{path:?}");
    // "for" before は after a present verb, "although", 本の少し: the
    // entries stay
    let path = best_path_text_and_seq("泳ぐのにはうってつけの場所です。");
    assert!(has_run(&path, &[("のに", 1009980), ("は", 2028920)]), "{path:?}");
    let path = best_path_text_and_seq("5分前バッグをここにおいといたのにもうなくなっている。");
    assert!(has_run(&path, &[("のに", 1009980), ("もう", 1012480)]), "{path:?}");
    let path = best_path_text_and_seq("私は山へ行こうかと思っています。");
    assert!(has_run(&path, &[("行こう", 10352958), ("かと", 2871200)]), "{path:?}");
    // 何かと "in various ways" is its own entry and stays
    let path = best_path_text_and_seq("ウエットティッシュは携帯しておくと何かと便利ですよ。");
    assert!(has_run(&path, &[("何かと", 1189280), ("便利", 1512610)]), "{path:?}");

    // under the match_ichiran setting のに stays
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "その論文は注意深く研究するのに値する。");
    assert_eq!(word_with_text(&words, "のに")["seq"], json!(1009980));
}

/// Particle pairs and phrase entries (とも, だって, よって, さえない, 自分で,
/// 帽子を取る, 人がいい, その実, この通り, そう言う, 全体に, につけて, それに,
/// ある人, かの) are their parts where the text means the parts.
#[test]
fn particle_pairs_and_phrase_entries_split_where_the_text_has_their_parts() {
    // ichiran: 未来 / とも / 関係
    let path = best_path_text_and_seq("われわれはみんな、現在はもちろん過去や未来とも関係がある。");
    assert!(has_run(&path, &[("未来", 1528060), ("と", 1008490), ("も", 2028940), ("関係", 1215810)]), "{path:?}");
    // ichiran: 画家 / だって / 知ってる
    let path = best_path_text_and_seq("トムが画家だって知ってるよ。");
    assert!(has_run(&path, &[("だ", 2089020), ("って", 2086960)]), "{path:?}");
    // ichiran: じっとしてない / よって / 言われます
    let path = best_path_text_and_seq("こんなにじっとしてないよって言われますけど、皆どんな感じなんですかね。");
    assert!(has_run(&path, &[("よ", 2029090), ("って", 2086960)]), "{path:?}");
    // ichiran: こと / さえない
    let path = best_path_text_and_seq("メアリーはデートに誘われたことさえないんだ。");
    assert!(has_run(&path, &[("さえ", 1005120), ("ない", 10475311)]), "{path:?}");
    // ichiran: 自分で / は / ない
    let path = best_path_text_and_seq("少年達は皆自分ではないという顔をした。");
    assert!(has_run(&path, &[("自分", 1318610), ("ではない", 10019840)]), "{path:?}");
    // ichiran: 彼 / の / 帽子を取ろうとした
    let path = best_path_text_and_seq("彼女は彼の帽子を取ろうとした。");
    assert!(has_text_run(&path, &["帽子", "を", "取ろうとした"]), "{path:?}");
    // ichiran: 町を通っていく
    let path = best_path_text_and_seq("町を通っていく。");
    assert!(has_text_run(&path, &["町", "を", "通っていく"]), "{path:?}");
    // ichiran: 面白い / 人がいい / な
    let path = best_path_text_and_seq("面白い人がいいな。");
    assert!(has_run(&path, &[("人", 1580640), ("が", 2028930), ("いい", 2820690)]), "{path:?}");
    // ichiran: 耳 / が / いいって言う
    let path = best_path_text_and_seq("犬は人間より耳がいいって言うけど、ホントかな?");
    assert!(has_run(&path, &[("いい", 2820690), ("って", 2086960), ("言う", 1587040)]), "{path:?}");
    // ichiran: 眺め / が / いいって言ってた
    let path = best_path_text_and_seq("コラル オーシャンビューの 眺めがいいって言ってたけど... これ程とは思わなかったろ？");
    assert!(has_text_run(&path, &["眺め", "が", "いい", "って", "言ってた"]), "{path:?}");
    // ichiran: の / 人が良い / かな
    let path = best_path_text_and_seq(
        "血液型占いでは、その人の性格だけでなく、どの血液型の人と相性が良いのか、恋愛をするならどの血液型の人が良いかなども占ってくれるのです。",
    );
    assert!(has_text_run(&path, &["の", "人", "が", "良い"]), "{path:?}");
    // ichiran: 現象 / とい / って
    let path = best_path_text_and_seq("これは「光浸現象」といって、明るい光が暗い方に飛び出して見える現象です。");
    assert!(has_text_run(&path, &["現象", "と", "いって"]), "{path:?}");
    // ichiran: いい目をみ / せる
    let path = best_path_text_and_seq("私はもっといい目をみせることができる。");
    assert!(has_run(&path, &[("いい目", 2855598), ("を", 2029010), ("みせる", 1259210)]), "{path:?}");
    // ichiran: その実 / で
    let path = best_path_text_and_seq("木はその実で分かる。");
    assert!(has_text_run(&path, &["その", "実", "で"]), "{path:?}");
    // ichiran: この通り / の / 向こう
    let path = best_path_text_and_seq("彼の家はこの通りの向こうにあります。");
    assert!(has_text_run(&path, &["この", "通り", "の"]), "{path:?}");
    // ichiran: その結果 / を
    let path = best_path_text_and_seq("君はその結果を説明しなければならない。");
    assert!(has_run(&path, &[("その", 1006830), ("結果", 1254690), ("を", 2029010)]), "{path:?}");
    // ichiran: それが何か / 知っています
    let path = best_path_text_and_seq("あなたはそれが何か知っていますか。");
    assert!(has_run(&path, &[("それ", 1006970), ("が", 2028930), ("何か", 1188270)]), "{path:?}");
    // ichiran: そう言う / の
    let path = best_path_text_and_seq("そう言うのももっともだ。");
    assert!(has_run(&path, &[("言う", 1587040), ("の", 1469800)]), "{path:?}");
    // ichiran: の / ご親切に / は
    let path = best_path_text_and_seq("あなたのご親切にはお礼の申し上げようもありません。");
    assert!(has_run(&path, &[("ご", 1270190), ("親切", 1365250), ("には", 2215430)]), "{path:?}");
    // ichiran: 思想 / 全体に / 及んでいる
    let path = best_path_text_and_seq("アウグスティヌスの思想的影響はキリスト教にとどまらず、西洋思想全体に及んでいるといっても過言ではない。");
    assert!(has_run(&path, &[("全体", 1395660), ("に", 2028990)]), "{path:?}");
    // ichiran: 地面 / につけて / いなさい
    let path = best_path_text_and_seq("両足をしっかりと地面につけていなさい。");
    assert!(has_text_run(&path, &["地面", "に", "つけて"]), "{path:?}");
    // ichiran: それに / 驕らず
    let path = best_path_text_and_seq("君の実力なら楽勝だとは思うが、それに驕らず、まずはクラスのみんなと切磋琢磨していって欲しい。");
    assert!(has_run(&path, &[("それ", 1006970), ("に", 2028990)]), "{path:?}");
    // ichiran: に / ある人 / は
    let path = best_path_text_and_seq("この世にある人は誰でも多くの困難に対処しなければならない。");
    assert!(has_run(&path, &[("人", 1580640), ("は", 2028920), ("誰でも", 1416850)]), "{path:?}");
    // ichiran: お兄さん / かの
    let path = best_path_text_and_seq("君が君のお兄さんかの、どちらかが間違っている。");
    assert!(has_run(&path, &[("お兄さん", 1001830), ("か", 2028970), ("の", 1469800)]), "{path:?}");

    // the entries stay where they fit: とも "both", 俺だって, 人がいい after
    // は, ご親切に, この通りです, それが何か?, そう言う人, 全体に at the
    // start, 見るにつけ, それに, ある人が, かの有名
    let path = best_path_text_and_seq("出会いを求める気持ちは男女とも同じはず。");
    assert!(has_run(&path, &[("男女", 1420110), ("とも", 1632180)]), "{path:?}");
    let path = best_path_text_and_seq("俺だって分かるよ");
    assert!(has_run(&path, &[("だって", 2643970), ("分かる", 1606560)]), "{path:?}");
    let path = best_path_text_and_seq("彼女は人がいい。");
    assert!(has_run(&path, &[("人がいい", 2250200)]), "{path:?}");
    let path = best_path_text_and_seq("ご親切にありがとう。");
    assert!(has_run(&path, &[("ご親切に", 2772620)]), "{path:?}");
    let path = best_path_text_and_seq("この通りです。");
    assert!(has_run(&path, &[("この通り", 2233930)]), "{path:?}");
    let path = best_path_text_and_seq("それが何か?");
    assert!(has_run(&path, &[("それが何か", 2850515)]), "{path:?}");
    let path = best_path_text_and_seq("そう言う人もいるでしょう。");
    assert!(has_run(&path, &[("そう言う", 1394680), ("人", 1580640)]), "{path:?}");
    let path = best_path_text_and_seq("全体に柔らかで水気の多い草。");
    assert!(has_run(&path, &[("全体に", 1395690)]), "{path:?}");
    let path = best_path_text_and_seq("パリで撮った妻の写真を見るにつけ、あの時の楽しかった旅行を思い出す。");
    assert!(has_run(&path, &[("見る", 1259290), ("につけ", 2840365)]), "{path:?}");
    let path = best_path_text_and_seq("それに、車も多い。");
    assert!(has_run(&path, &[("それに", 1007040)]), "{path:?}");
    let path = best_path_text_and_seq("ある人が昨日私に会いに来た。");
    assert!(has_run(&path, &[("ある人", 1153620)]), "{path:?}");
    let path = best_path_text_and_seq("かの有名なアルゼンチン・タンゴはこの街のボカ地区で育った。");
    assert!(has_run(&path, &[("かの", 2845746)]), "{path:?}");

    // under the match_ichiran setting the entries stay
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let words = best_path_words_with(&ctx, "トムが画家だって知ってるよ。");
    assert_eq!(word_with_text(&words, "だって")["seq"], json!(2643970));
    let words = best_path_words_with(&ctx, "君はその結果を説明しなければならない。");
    assert_eq!(word_with_text(&words, "その結果")["seq"], json!(2851217));
}

/// Under the match_ichiran setting the phrase entries stay whole.
#[test]
fn phrase_entry_rules_are_off_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let cases: &[(&str, &[&str])] = &[
        ("また、中国では、庚申の日には、菜食するのがよいとも言われていた。", &["よい", "とも", "言われていた"]),
        (
            "ただし純物質のときとは違って、大抵の場合は沸騰し続けるうちに溶液の温度が少しずつ上昇していく。",
            &["とき", "とは", "違って"],
        ),
        ("これは「光浸現象」といって、明るい光が暗い方に飛び出して見える現象です。", &["現象", "とい", "って"]),
        ("ディスコ -サンタがどうしたって?", &["が", "どうしたって"]),
        ("ヒギンソンのだ 特殊部隊でもらっただろ", &["ヒギンソン", "のだ"]),
        ("こんなにじっとしてないよって言われますけど、皆どんな感じなんですかね。", &["よって", "言われます"]),
        ("メアリーはデートに誘われたことさえないんだ。", &["こと", "さえない"]),
        ("彼女は彼の帽子を取ろうとした。", &["帽子を取ろうとした"]),
        ("町を通っていく。", &["町を通っていく"]),
        ("面白い人がいいな。", &["面白い", "人がいい"]),
        ("犬は人間より耳がいいって言うけど、ホントかな?", &["が", "いいって言う"]),
        ("私はもっといい目をみせることができる。", &["いい目をみ", "せる"]),
        ("木はその実で分かる。", &["その実", "で"]),
        ("あなたはそれが何か知っていますか。", &["それが何か", "知っています"]),
        ("あなたのご親切にはお礼の申し上げようもありません。", &["の", "ご親切に", "は"]),
    ];
    for (sentence, expected) in cases {
        let path: Vec<(String, Option<i64>)> = best_path_words_with(&ctx, sentence)
            .iter()
            .map(|word| {
                let entry = word.get("alternative").map_or(word, |alternatives| &alternatives[0]);
                (entry["text"].as_str().unwrap_or_default().to_owned(), entry["seq"].as_i64())
            })
            .collect();
        assert!(has_text_run(&path, expected), "{sentence}: {path:?}");
    }
}

/// Under the match_ichiran setting the suffix, prefix, kana word and particle
/// rules leave ichiran's words.
#[test]
fn affix_and_particle_rules_are_off_under_match_ichiran() {
    let ctx = crate::test_support::shared_match_ichiran_ctx();
    let cases: &[(&str, &[(&str, i64)])] = &[
        (
            "しかし、アスタチン211は細胞殺傷性の高エネルギーのα線を放出するため、癌の治療という用途に期待されている。",
            &[("高", 1633260), ("エネルギー", 1029430)],
        ),
        ("もとの場所に戻して下さい。", &[("も", 2028940), ("と", 1008490), ("の", 1469800)]),
        ("土・日に働くという考え方は好きじゃない。", &[("土", 1445270)]),
        (
            "1992年、ボスニア政府はセルビア人がボイコットする中で国民投票(英語版)を強行し、独立を決定した。",
            &[("中", 1620400), ("で", 2028980)],
        ),
        ("古代末にはアテネも衰退していく。", &[("末に", 1525280)]),
        (
            "翌週から監督は絵コンテ作業に入り、メインスタッフたちも本格的な制作準備に入った。",
            &[("に", 2028990), ("入り", 1465410)],
        ),
        ("とはいってもちゃんと理由も有ります！", &[("はい", 1010080), ("って", 2086960)]),
        (
            "これは、マシンによってインナーマッスルを強制的に運動させることで緩みを引き締めるものです。",
            &[("も", 2028940), ("のです", 2087820)],
        ),
        (
            "非決定性は、解が唯一とは限らない場合、処理系側から見てひとつの解に決定できない場合、外部からの選択の余地を与える。",
            &[("側から", 2128130)],
        ),
    ];
    for (sentence, expected) in cases {
        let path: Vec<(String, Option<i64>)> = best_path_words_with(&ctx, sentence)
            .iter()
            .map(|word| {
                let entry = word.get("alternative").map_or(word, |alternatives| &alternatives[0]);
                (entry["text"].as_str().unwrap_or_default().to_owned(), entry["seq"].as_i64())
            })
            .collect();
        assert!(has_run(&path, expected), "{sentence}: {path:?}");
    }
}
