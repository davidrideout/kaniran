//! Sentence-level tests for output kaniran changed on purpose. Each
//! sentence comes from the 2026-12-05 segmenter review; the comment on a
//! case shows what ichiran produces for it.

use crate::core::kani_romanize_method::KaniRomanizeMethod;
use crate::core::romanize::{romanize_star_, RomanizeStarSegment};
use crate::dict::word_info_str::word_info_gloss_json;
use serde_json::{json, Value};

/// The v1 word objects of the top-scoring path for `sentence`, at beam
/// limit 5, punctuation dropped.
pub(super) fn best_path_words(sentence: &str) -> Vec<Value> {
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
