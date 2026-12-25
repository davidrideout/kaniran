//! Not in ichiran. Multi-word dictionary entries whose meaning does not fit
//! the text around them: すると "then" inside a clause (勉強をすると is する
//! + と), とも before a verb of saying (などとも呼ばれる is と + も), となり
//! "next door" before a new clause (可能となり、 is と + なり).
//!
//! kaniran drops such a word from the words found for a chunk, so the path
//! search takes the shorter words. The context is the chunk's text before
//! and after the word. Off under the `match_ichiran` setting.

use crate::characters::kani_char_kinds::{kani_is_digit, kani_is_hiragana, kani_is_katakana, kani_is_numeral};
use crate::kanji::kani_furigana::kani_is_kanji;

/// One entry and the context its meaning needs. The rule holds for every
/// word with the text: once とも (1632180) is dropped before 呼ばれる, とも
/// "friend" (1539980) would take its place.
struct KaniEntryContextRule {
    /// The word's text; a prefix of it when `prefix` is set (ものになる and
    /// its forms).
    text: &'static str,
    prefix: bool,
    /// True when the meaning fits: the chunk's characters before and after
    /// the word.
    fits: fn(&[char], &[char]) -> bool,
}

/// The entries and their contexts.
const KANI_ENTRY_CONTEXT_RULES: &[KaniEntryContextRule] = &[
    // すると "then": 勉強をすると is する + と
    KaniEntryContextRule { text: "すると", prefix: false, fits: kani_starts_chunk },
    // とも "both; even if": とも呼ばれる and 未来とも関係がある are と + も
    KaniEntryContextRule { text: "とも", prefix: false, fits: kani_tomo_fits },
    // になると "when it comes to": になると言われる is に + なる + と
    KaniEntryContextRule { text: "になると", prefix: false, fits: kani_not_before_saying },
    // いとも "extremely": without とも, よいとも言われ would be よ + いとも
    KaniEntryContextRule { text: "いとも", prefix: false, fits: kani_not_before_saying },
    // となり "next door": 可能となり、 is と + なり
    KaniEntryContextRule { text: "となり", prefix: false, fits: kani_tonari_fits },
    // とは "as for": とは異なる is と + は
    KaniEntryContextRule { text: "とは", prefix: false, fits: kani_not_before_relation },
    // ので "because", 一人で "alone", 自分で "by oneself": のである, 一人である,
    // 自分ではない are X + で. 何で and なんで have no rule: 何 + で would show
    // なに first, and なんであれ would be な + ん + であれ.
    KaniEntryContextRule { text: "ので", prefix: false, fits: kani_not_before_copula_aru },
    KaniEntryContextRule { text: "一人で", prefix: false, fits: kani_hitoride_fits },
    KaniEntryContextRule { text: "自分で", prefix: false, fits: kani_hitoride_fits },
    // あるとき "once": 時間があるとき is ある + とき
    KaniEntryContextRule { text: "あるとき", prefix: false, fits: kani_arutoki_fits },
    // ところへ "just when": あなたのところへ is ところ + へ
    KaniEntryContextRule { text: "ところへ", prefix: false, fits: kani_tokoroe_fits },
    // この節 "nowadays": この節では is この + 節 "section"
    KaniEntryContextRule { text: "この節", prefix: false, fits: kani_konosetsu_fits },
    // そうですね "that's right": なりそうですね is そう + です + ね
    KaniEntryContextRule { text: "そうですね", prefix: false, fits: kani_starts_chunk },
    // と言って "but": 魔女だと言って is と + 言って
    KaniEntryContextRule { text: "と言って", prefix: false, fits: kani_starts_chunk },
    KaniEntryContextRule { text: "といって", prefix: false, fits: kani_starts_chunk },
    // 物の "a mere": 物の5分, but 物の上 is 物 + の
    KaniEntryContextRule { text: "物の", prefix: false, fits: kani_before_number },
    // そこで "so": そこでの訓練, 彼はそこで are そこ + で
    KaniEntryContextRule { text: "そこで", prefix: false, fits: kani_sokode_fits },
    // ところで "by the way; even if": きわどいところで is ところ + で
    KaniEntryContextRule { text: "ところで", prefix: false, fits: kani_tokorode_fits },
    KaniEntryContextRule { text: "所で", prefix: false, fits: kani_tokorode_fits },
    // ところが "however": 刺されたところが痒い is ところ + が
    KaniEntryContextRule { text: "ところが", prefix: false, fits: kani_starts_chunk },
    KaniEntryContextRule { text: "所が", prefix: false, fits: kani_starts_chunk },
    // ときには "at times": 家にいるときには is とき + には
    KaniEntryContextRule { text: "ときには", prefix: false, fits: kani_tokiniwa_fits },
    KaniEntryContextRule { text: "時には", prefix: false, fits: kani_tokiniwa_fits },
    // 頃, 衣 (ころも): the ころ of ところ. Without ところが, によるところが
    // would be によると + ころ + が.
    KaniEntryContextRule { text: "ころ", prefix: true, fits: kani_not_after_to },
    // ことから "from the fact that": 考えることから始めたい is こと + から
    KaniEntryContextRule { text: "ことから", prefix: false, fits: kani_kotokara_fits },
    // 退く in kana: あわのくに is の + くに
    KaniEntryContextRule { text: "のく", prefix: false, fits: kani_noku_fits },
    // ものになる "to amount to something": 安心できるものになっている is もの +
    // に + なって
    KaniEntryContextRule { text: "ものにな", prefix: true, fits: kani_mononinaru_fits },
    // 利する in kana: the り of だったり. Without すると, 状況だったりすると
    // would be だった + りする + と.
    KaniEntryContextRule { text: "りす", prefix: true, fits: kani_not_after_ta },
    KaniEntryContextRule { text: "りし", prefix: true, fits: kani_not_after_ta },
    // 帰途 in kana: the きと of ときと. Without とは, 読んだときとは would be と +
    // きと + は.
    KaniEntryContextRule { text: "きと", prefix: false, fits: kani_kito_fits },
    // ということは "that means": 投資するということは is という + こと + は
    KaniEntryContextRule { text: "ということは", prefix: false, fits: kani_starts_chunk },
    // 死に, a form of 死ぬ: 彼の死に関与 is 死 + に
    KaniEntryContextRule { text: "死に", prefix: false, fits: kani_not_after_no },
    // 無いと "must": 銃が無いと is 無い + と
    KaniEntryContextRule { text: "無いと", prefix: false, fits: kani_never_fits },
    // いいこと "good thing", いいから "listen up": 中力粉がいいことが and
    // 見とおしがいいから are いい + こと / から
    KaniEntryContextRule { text: "いいこと", prefix: false, fits: kani_not_after_ga },
    KaniEntryContextRule { text: "良いこと", prefix: false, fits: kani_not_after_ga },
    KaniEntryContextRule { text: "いいから", prefix: false, fits: kani_not_after_ga },
    KaniEntryContextRule { text: "良いから", prefix: false, fits: kani_not_after_ga },
    // ばれる "to come out": the ばれ of よばれる "to be called"
    KaniEntryContextRule { text: "ばれ", prefix: true, fits: kani_bare_fits },
    // な "don't": 難航するなか、 is なか "amid"
    KaniEntryContextRule { text: "な", prefix: false, fits: kani_na_fits },
    // その上 "moreover": その上の内積 is その + 上
    KaniEntryContextRule { text: "その上", prefix: false, fits: kani_not_before_no },
    // のだ "it is that": ゲラーのだ is の "one's" + だ
    KaniEntryContextRule { text: "のだ", prefix: false, fits: kani_noda_fits },
    // どうしたって "no matter what": サンタがどうしたって? is どうした + って
    KaniEntryContextRule { text: "どうしたって", prefix: false, fits: kani_not_at_chunk_end },
    // ようにして "to make sure": 追うようにして始まった is ように + して.
    // Without it, ようにし + て and そのよう + に + して would take its place.
    KaniEntryContextRule { text: "ようにして", prefix: false, fits: kani_youni_shite_fits },
    KaniEntryContextRule { text: "ようにし", prefix: false, fits: kani_youni_shi_fits },
    KaniEntryContextRule { text: "そのよう", prefix: false, fits: kani_not_before_ni_shite },
    KaniEntryContextRule { text: "あのよう", prefix: false, fits: kani_not_before_ni_shite },
    KaniEntryContextRule { text: "どのよう", prefix: false, fits: kani_not_before_ni_shite },
    KaniEntryContextRule { text: "このよう", prefix: false, fits: kani_not_before_ni_shite },
    // かと "I figured": 割ったのかと彼にたずねると is か + と
    KaniEntryContextRule { text: "かと", prefix: false, fits: kani_kato_fits },
    // のに and なのに "although; for": 失敗したのには驚いた is の + に
    KaniEntryContextRule { text: "のに", prefix: false, fits: kani_noni_fits },
    KaniEntryContextRule { text: "なのに", prefix: false, fits: kani_noni_fits },
    // 本の (ほんの) "mere": その本の最初の数ページ is 本 + の
    KaniEntryContextRule { text: "本の", prefix: false, fits: kani_honno_fits },
    // もので "because": 量子物理学のようなもので is もの + で
    KaniEntryContextRule { text: "もので", prefix: false, fits: kani_mono_de_fits },
    // ものですか "as if": 健夫のものですか is もの + です + か
    KaniEntryContextRule { text: "ものですか", prefix: false, fits: kani_monodesuka_fits },
    // だって "even; because": 画家だって知ってる is だ + って
    KaniEntryContextRule { text: "だって", prefix: false, fits: kani_datte_fits },
    // よって, a form of 依る: いいことなんだよって言った is よ + って
    KaniEntryContextRule { text: "よって", prefix: false, fits: kani_yotte_fits },
    // さえない "dull": 誘われたことさえない is さえ + ない
    KaniEntryContextRule { text: "さえない", prefix: false, fits: kani_never_fits },
    // 帽子を取る, 町を通る, 人がいい "good-natured": 彼の帽子を取ろうとした and
    // 面白い人がいい are their parts
    KaniEntryContextRule { text: "帽子を取", prefix: true, fits: kani_not_after_modifier },
    KaniEntryContextRule { text: "町を通", prefix: true, fits: kani_never_fits },
    KaniEntryContextRule { text: "人がい", prefix: true, fits: kani_hitogaii_fits },
    KaniEntryContextRule { text: "人が良", prefix: true, fits: kani_hitogaii_fits },
    // いいって言う "to say something is all right": 耳がいいって言う is いい +
    // って + 言う. Without it, 眺めがいいって言ってた would be 眺めがい + いって.
    KaniEntryContextRule { text: "いいって言", prefix: true, fits: kani_not_after_ga },
    KaniEntryContextRule { text: "眺めがい", prefix: false, fits: kani_never_fits },
    // いい目をみる "to have a good time": いい目をみせる is いい目 + を + みせる
    KaniEntryContextRule { text: "いい目をみ", prefix: true, fits: kani_never_fits },
    // その実 "in fact": その実で分かる is その + 実 "fruit"
    KaniEntryContextRule { text: "その実", prefix: false, fits: kani_sonojitsu_fits },
    // この通り "like this", その結果 "as a result": この通りの向こう and その結果を
    // 説明 are この + 通り "street" and その + 結果
    KaniEntryContextRule { text: "この通り", prefix: false, fits: kani_not_before_case_particle },
    KaniEntryContextRule { text: "その結果", prefix: false, fits: kani_not_before_case_particle },
    // それが何か "so what?": それが何か知っていますか is それ + が + 何か
    KaniEntryContextRule { text: "それが何か", prefix: false, fits: kani_at_chunk_end },
    // そう言う, そう言った "such": そう言うのももっともだ is そう + 言う
    KaniEntryContextRule { text: "そう言う", prefix: false, fits: kani_souiu_fits },
    KaniEntryContextRule { text: "そう言った", prefix: false, fits: kani_souiu_fits },
    // ご親切に "how kind of you": あなたのご親切には is ご + 親切 + には
    KaniEntryContextRule { text: "ご親切に", prefix: false, fits: kani_goshinsetsuni_fits },
    // 全体に "generally": 西洋思想全体に is 全体 + に
    KaniEntryContextRule { text: "全体に", prefix: false, fits: kani_zentaini_fits },
    // につけて "whenever", につける "to cook hard": 地面につけて is に + つけて
    KaniEntryContextRule { text: "につけ", prefix: true, fits: kani_after_present_verb_fits },
    // それに "besides": それに対応する is それ + に
    KaniEntryContextRule { text: "それに", prefix: false, fits: kani_soreni_fits },
    // ある人 "a certain person": 経験がある人 is ある + 人
    KaniEntryContextRule { text: "ある人", prefix: false, fits: kani_aruhito_fits },
    // かの "that well-known": お兄さんかの、 is か + の
    KaniEntryContextRule { text: "かの", prefix: false, fits: kani_kano_fits },
    // 見るも "to look at": without ものがある, 生物と見るものがあった would be
    // 見るも + の
    KaniEntryContextRule { text: "見るも", prefix: false, fits: kani_not_before_no },
];

/// A family of entries, by the text their forms start with, and the context
/// their meaning needs; the check also sees the word's own text, so one
/// rule can treat the forms apart (ことがある against ことがあった).
struct KaniEntryFormRule {
    /// Texts the word starts with: ことがあ covers ことがある, ことがあった,
    /// ことがあります and the rest.
    prefixes: &'static [&'static str],
    /// True when the meaning fits: the chunk's characters before the word,
    /// the word, and the characters after it.
    fits: fn(&[char], &[char], &[char]) -> bool,
}

/// The entry families and their contexts.
const KANI_ENTRY_FORM_RULES: &[KaniEntryFormRule] = &[
    // ことがある "to have done", ことがない, ことはない "no need to": 言いたい
    // ことがある and 不愉快なことはない are こと "a thing" + が / は + ある / ない
    KaniEntryFormRule {
        prefixes: &["ことがあ", "ことがな", "ことはな", "事があ", "事がな", "事はな"],
        fits: kani_koto_aru_fits,
    },
    // ものがある "to be the case that": 以下のようなものがある is もの "a
    // thing" + が + ある
    KaniEntryFormRule {
        prefixes: &["ものがあ", "ものがな", "ものはな", "物があ", "物がな", "物はな"],
        fits: kani_mono_aru_fits,
    },
];

/// Endings before こと where こと is "a thing": wanting (言いたい, 欲しい),
/// duty (すべき, しなければならない), の, and words of kind (そんな, いろんな,
/// ような).
const KANI_KOTO_THING_ENDINGS: &[&str] = &[
    "たい", "欲しい", "ほしい", "べき", "の", "そんな", "こんな", "あんな", "どんな", "いろんな",
    "ろくな", "ような", "みたいな", "そういう", "こういう", "ああいう", "どういう", "ばならない",
    "はならない", "ばいけない", "はいけない", "ゃいけない", "ゃならない",
];

/// Verbs that, bare, take こと "a thing (to do, to say)": 何もすることが
/// ない, 他にやることがある, 何か言うことはありますか.
const KANI_BARE_VERBS: &[&str] = &[
    "する", "やる", "言う", "いう", "話す", "聞く", "書く", "できる", "出来る", "食べる", "飲む",
    "見る", "読む", "教える", "伝える", "手伝う",
];

/// Words before a bare verb of [`KANI_BARE_VERBS`] that make こと "a
/// thing": 何も, 他に, 私には.
const KANI_INDEFINITE_ENDINGS: &[&str] = &[
    "何か", "何も", "なにか", "なにも", "他に", "ほかに", "他にも", "ほかにも", "には", "にも",
    "もう", "特に", "別に",
];

/// Verbs of impression before ものがある "to be the case that": 胸に迫る
/// ものがある, 通じるものがある.
const KANI_IMPRESSION_VERBS: &[&str] = &[
    "迫る", "通じる", "通ずる", "見張る", "感じる", "感じさせる", "訴える", "響く", "打つ",
    "思わせる", "惹かれる", "惹きつける", "引きつける",
];

/// Verbs of saying, naming, thinking and writing, by the text they start
/// with: とも呼ばれる, とも言える, になると思う.
const KANI_SAYING_STEMS: &[&str] = &[
    "呼ば", "呼ぶ", "呼べ", "呼ん", "呼び", "呼称", "よば", "よぶ", "よべ", "よん",
    "言わ", "言え", "言い", "言う", "言っ", "いわ", "いえる", "いえま", "いえよ", "いう",
    "考え", "思われ", "思わな", "思え", "思い", "思う", "思っ",
    "おもわれ", "おもわな", "おもえ", "おもい", "おもう", "おもっ",
    "表記", "表さ", "表す", "表せ", "表現", "述べ", "称さ", "称し", "称す", "称せ",
    "語っ", "語ら", "語り", "語る", "評さ", "評し", "評す", "訳さ", "訳し", "訳す",
    "伝え", "伝わ", "書か", "書く", "書い", "書け", "記さ", "記し", "記す", "解釈",
    "感じ", "主張", "推測", "推定", "見ら", "見な", "見做", "みな", "発言", "報じ",
    "説明", "略さ", "略し", "略す", "読ま", "読む", "読め", "読ん", "綴", "指摘",
    "名付", "名乗", "通称", "俗称", "別称", "総称", "異称", "愛称", "噂", "形容",
];

/// Words of difference or relation that take と "with": とは異なる,
/// とは無関係, とは別に.
const KANI_RELATION_STEMS: &[&str] = &[
    "異な", "違う", "違い", "違っ", "違わ", "ちが", "別の", "別に", "別個", "別物", "別人",
    "対照", "無関", "関係", "関連", "関わ", "区別", "独立", "逆に", "逆の", "一線", "無縁",
    "裏腹", "比べ", "比較", "正反", "反対", "一致", "矛盾", "互換", "距離", "離れ", "似",
];

/// Adverbs that can stand between とは and a word of difference: とは全然
/// 似てない, とは全く異なる.
const KANI_DEGREE_ADVERBS: &[&str] = &[
    "全然", "全く", "まったく", "少し", "少々", "やや", "かなり", "大きく", "明らかに", "若干",
    "根本的に", "本質的に", "明確に", "完全に", "微妙に", "まるで", "多少", "大分", "随分", "ずいぶん",
];

/// Helping verbs and requests that ようにして "to make sure" goes before:
/// ようにして下さい, ようにしてほしい, ようにしてみて, ようにしています.
const KANI_YOUNI_SHITE_FOLLOWERS: &[&str] = &[
    "下さ", "くだ", "ほし", "欲し", "み", "あげ", "くれ", "もら", "いた", "頂", "いる", "いま", "おく",
    "おき", "おい", "置", "ね", "よ", "な",
];

/// True when `word` is `text`, or starts with it when `prefix` is set.
fn kani_word_matches(word: &[char], text: &str, prefix: bool) -> bool {
    let mut characters = word.iter();
    text.chars().all(|expected| characters.next() == Some(&expected)) && (prefix || characters.next().is_none())
}

/// True when `after` starts with one of `stems`.
fn kani_starts_with_any(after: &[char], stems: &[&str]) -> bool {
    stems.iter().any(|stem| {
        let mut characters = after.iter();
        stem.chars().all(|expected| characters.next() == Some(&expected))
    })
}

/// True when `before` ends with one of `endings`.
fn kani_ends_with_any(before: &[char], endings: &[&str]) -> bool {
    endings.iter().any(|ending| {
        let length = ending.chars().count();
        before.len() >= length && ending.chars().eq(before[before.len() - length..].iter().copied())
    })
}

/// True when `word` is one of `texts`.
fn kani_is_any(word: &[char], texts: &[&str]) -> bool {
    texts.iter().any(|text| text.chars().eq(word.iter().copied()))
}

/// The word starts its chunk.
fn kani_starts_chunk(before: &[char], _after: &[char]) -> bool {
    before.is_empty()
}

/// The word is not followed by a verb of saying.
fn kani_not_before_saying(_before: &[char], after: &[char]) -> bool {
    !kani_starts_with_any(after, KANI_SAYING_STEMS)
}

/// とも after a word and not before a verb of saying.
fn kani_tomo_fits(before: &[char], after: &[char]) -> bool {
    let relation = kani_starts_with_any(after, KANI_RELATION_STEMS) || kani_starts_with_any(after, KANI_INTERACTION_STEMS);
    // 送信・受信とも同じ速度: "both" after a bare noun
    let both_reading = kani_starts_with_any(after, KANI_TOMO_SAMENESS_STEMS)
        && !before.iter().any(|character| kani_is_hiragana(*character));
    let with_reading = relation && !both_reading && !kani_tomo_both(before);
    !before.is_empty() && kani_not_before_saying(before, after) && !with_reading
}

/// Words of sameness or difference: 受信とも同じ, 沸点とも異なる.
const KANI_TOMO_SAMENESS_STEMS: &[&str] = &["異な", "違", "ちが", "同じ", "同一", "同様", "共通", "一致", "似"];

/// とも is "both, all" after a number or 各 in the last four characters (3社
/// とも, 各局とも) or after a pair or a word for a group (男女とも, 両者とも).
fn kani_tomo_both(before: &[char]) -> bool {
    let tail = &before[before.len().saturating_sub(4)..];
    tail.iter()
        .any(|character| kani_is_digit(*character) || "一二三四五六七八九十両各全".contains(*character))
        || kani_ends_with_any(
        before,
        &["人", "者", "方", "男女", "東西", "南北", "上下", "左右", "前後", "内外", "上り", "下り", "双方"],
    )
}

/// Words of dealing with someone that take と "with": とも交流, とも親交,
/// とも密接に.
const KANI_INTERACTION_STEMS: &[&str] = &[
    "交流", "親交", "密接", "共通", "相互", "協力", "連携", "提携", "交際", "対立", "対戦", "協議",
    "交渉", "結婚", "接して", "接する", "接し", "同様", "同じ", "同一",
];

/// 一人で and 自分で not before ある as a copula ([`kani_not_before_copula_aru`])
/// and not before はない, はなく, はなかった or はありません.
fn kani_hitoride_fits(before: &[char], after: &[char]) -> bool {
    kani_not_before_copula_aru(before, after) && !kani_starts_with_any(after, &["はない", "はなく", "はなかっ", "はありま"])
}

/// Verbs of saying and knowing after which だって is だ + って quoting.
const KANI_QUOTE_VERBS: &[&str] = &[
    "知っ", "知ら", "知る", "知れ", "しっ", "しら", "聞い", "聞か", "聞く", "聞け", "きい", "分か",
    "わか", "解っ", "判っ", "気づ", "気付", "いった", "いって",
];

/// Words for a person: 俺だって "even I".
const KANI_PERSON_ENDINGS: &[&str] = &[
    "私", "僕", "俺", "君", "お前", "彼", "彼女", "あなた", "あんた", "達", "たち", "彼ら", "自分",
    "皆", "みんな", "人", "子", "親", "母", "父", "者",
];

/// だって not before a verb of saying or knowing, unless 誰 comes before, or
/// a person not marked by が or は.
fn kani_datte_fits(before: &[char], after: &[char]) -> bool {
    let quoting = kani_starts_with_any(after, KANI_SAYING_STEMS) || kani_starts_with_any(after, KANI_QUOTE_VERBS);
    if !quoting || kani_ends_with_any(before, &["誰"]) {
        return true;
    }
    KANI_PERSON_ENDINGS.iter().any(|person| {
        let person: Vec<char> = person.chars().collect();
        before.ends_with(&person) && !before[..before.len() - person.len()].last().is_some_and(|last| "がは".contains(*last))
    })
}

/// よって not right after the end of a predicate (だ, です, a verb, an
/// adjective, ん, な, わ).
fn kani_yotte_fits(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| "だいるたすんなわくうつむぶぐぬ".contains(*last))
}

/// The word does not follow の or an adjective (い other than ない, or な).
fn kani_not_after_modifier(before: &[char], _after: &[char]) -> bool {
    before.last() != Some(&'の') && !kani_after_adjective(before)
}

/// 人がいい at the start of a chunk or after は or も (彼女は人がいい).
fn kani_hitogaii_fits(before: &[char], _after: &[char]) -> bool {
    before.last().is_none_or(|last| "はも".contains(*last))
}

/// The word is not followed by は, を, に, で, の, が, も, へ, や or から;
/// です and でした after it are fine (この通りです).
fn kani_not_before_case_particle(_before: &[char], after: &[char]) -> bool {
    if kani_starts_with_any(after, &["です", "でし", "でご"]) {
        return true;
    }
    !after.first().is_some_and(|first| "はをにでのがもへや".contains(*first)) && !kani_starts_with_any(after, &["から"])
}

/// The word ends its chunk.
fn kani_at_chunk_end(_before: &[char], after: &[char]) -> bool {
    after.is_empty()
}

/// そう言う before a kanji or katakana word or before こと, もの, ところ, ふう,
/// わけ, やつ or とき; it also stays after a verb stem or で, where そう would
/// join the word before (手を取りそう, でそう).
fn kani_souiu_fits(before: &[char], after: &[char]) -> bool {
    after.first().is_some_and(|first| !kani_is_hiragana(*first))
        || kani_starts_with_any(after, &["こと", "もの", "ところ", "ふう", "わけ", "やつ", "とき"])
        || before.last().is_some_and(|last| "りきしちびみぎいえけせねめれべげで".contains(*last))
}

/// その実 not before で, を, や, が, の or も (その実で分かる); before は and
/// に it stays, where その + 実は, その + 実に would take its place.
fn kani_sonojitsu_fits(_before: &[char], after: &[char]) -> bool {
    !after.first().is_some_and(|first| "でをやがのも".contains(*first))
}

/// ご親切に not after の and not before は.
fn kani_goshinsetsuni_fits(before: &[char], after: &[char]) -> bool {
    before.last() != Some(&'の') && after.first() != Some(&'は')
}

/// 全体に not after の or a kanji, katakana or ー.
fn kani_zentaini_fits(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| *last == 'の' || kani_is_kanji(*last) || kani_is_katakana(*last))
}

/// The word follows a verb in the present (見るにつけ).
fn kani_after_present_verb_fits(before: &[char], _after: &[char]) -> bool {
    kani_after_present_verb(before)
}

/// Words that take それに as their object: それに対応する, それに伴う,
/// それにより.
const KANI_SORENI_OBJECT_STEMS: &[&str] = &[
    "より", "よっ", "よる", "伴", "続", "近", "対", "関", "合わせ", "応", "準", "付随", "相当", "比べ",
    "比較", "就", "ついて", "従", "基", "驚", "驕", "加わ", "似", "反", "向", "影響", "依存", "答え",
    "気づ", "気付", "気が", "由来", "匹敵", "該当", "沿", "倣", "賛成", "同意", "抗議", "属", "頼",
    "因", "拠", "当た", "当て", "満足", "慣れ", "飽き", "耐え", "乗", "参加", "注目", "集中", "等し",
    "起因", "備え", "見合",
];

/// それに at the start of a chunk, not before one of
/// [`KANI_SORENI_OBJECT_STEMS`].
fn kani_soreni_fits(before: &[char], after: &[char]) -> bool {
    before.is_empty() && !kani_starts_with_any(after, KANI_SORENI_OBJECT_STEMS)
}

/// ある人 not after で, が, に, の, を or も.
fn kani_aruhito_fits(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| "でがにのをも".contains(*last))
}

/// かの at the start of a chunk or after は, が, を, に, で, と, も, へ or て.
fn kani_kano_fits(before: &[char], _after: &[char]) -> bool {
    before.last().is_none_or(|last| "はがをにでともへて".contains(*last))
}

/// となり (隣) before の, で, を, が, は, へ, も, or before に that does not
/// start にくい.
fn kani_tonari_fits(_before: &[char], after: &[char]) -> bool {
    match after {
        ['に', 'く', ..] => false,
        [first, ..] => "のでをがはへもに".contains(*first),
        [] => false,
    }
}

/// The word is not followed by a word of difference or relation, right away
/// or after one of [`KANI_DEGREE_ADVERBS`].
fn kani_not_before_relation(_before: &[char], after: &[char]) -> bool {
    if kani_starts_with_any(after, KANI_RELATION_STEMS) {
        return false;
    }
    !KANI_DEGREE_ADVERBS.iter().any(|adverb| {
        let length = adverb.chars().count();
        kani_starts_with_any(after, &[adverb])
            && after.get(length..).is_some_and(|rest| kani_starts_with_any(rest, KANI_RELATION_STEMS))
    })
}

/// The word does not follow の.
fn kani_not_after_no(before: &[char], _after: &[char]) -> bool {
    before.last() != Some(&'の')
}

/// The word does not follow と.
fn kani_not_after_to(before: &[char], _after: &[char]) -> bool {
    before.last() != Some(&'と')
}

/// The word does not follow が.
fn kani_not_after_ga(before: &[char], _after: &[char]) -> bool {
    before.last() != Some(&'が')
}

/// The word never fits: its text is always its parts.
fn kani_never_fits(_before: &[char], _after: &[char]) -> bool {
    false
}

/// ばれる not after the よ of よばれる: よ at the start of the chunk or after
/// と, も, に, を or で.
fn kani_bare_fits(before: &[char], _after: &[char]) -> bool {
    !matches!(before, ['よ'] | [.., 'と' | 'も' | 'に' | 'を' | 'で', 'よ'])
}

/// な "don't" not between a verb or adjective ending and か + the end of the
/// chunk or a particle (するなか、, 高まるなかで, 厳しいなか).
fn kani_na_fits(before: &[char], after: &[char]) -> bool {
    let after_verb = before.last().is_some_and(|last| "るたうくすつぬむぶぐい".contains(*last));
    let naka = match after {
        ['か'] => true,
        ['か', next, ..] => !kani_is_hiragana(*next) || "でにをもはがへ".contains(*next),
        _ => false,
    };
    !(after_verb && naka)
}

/// The word is not followed by にして.
fn kani_not_before_ni_shite(_before: &[char], after: &[char]) -> bool {
    !kani_starts_with_any(after, &["にして"])
}

/// かと at the end of a chunk or before 思う, 考える or 存じる (かと思います,
/// かとは思います).
fn kani_kato_fits(_before: &[char], after: &[char]) -> bool {
    after.is_empty() || kani_starts_with_any(after, &["思", "おも", "考", "存じ", "は思", "も思"])
}

/// Words that take a clause + の + に as their object, whatever the form of
/// the clause: のに気づいた, のには驚いた, のに値する.
const KANI_NO_NI_OBJECT_WORDS: &[&str] = &[
    "気づ", "気付", "気がつ", "気が付", "驚", "値", "夢中", "専念", "熱中", "びっくり", "がっかり",
    "呆れ", "あきれ", "感心", "閉口",
];

/// Words that take a clause in the present + の + に as their object
/// (するのに慣れる, 作るのに成功した); after a past form のに is "although"
/// (頑張ったのに失敗した).
const KANI_NO_NI_PRESENT_OBJECT_WORDS: &[&str] = &["慣れ", "成功", "失敗", "飽き", "反対", "賛成", "同意"];

/// Adverbs that can stand between のに and the word that takes it: のにふと
/// 気がついた.
const KANI_NO_NI_ADVERBS: &[&str] = &[
    "ふと", "すぐに", "すぐ", "やっと", "ようやく", "初めて", "急に", "突然", "まったく", "全く",
    "少しも", "ちっとも", "とても", "大いに", "非常に", "大変", "もう",
];

/// The present form of a verb ends with one of these: する, 泳ぐ, 作る.
fn kani_after_present_verb(before: &[char]) -> bool {
    before.last().is_some_and(|last| "うくすつぬむぶぐる".contains(*last))
}

/// のに not before a word of [`KANI_NO_NI_OBJECT_WORDS`] (after は or も
/// and one adverb at most), not before one of
/// [`KANI_NO_NI_PRESENT_OBJECT_WORDS`] after a present verb, and not before
/// the particle は or も unless a present verb comes before ("for": 泳ぐのに
/// はうってつけ; 失敗したのには驚いた, 部屋のにはね are の + には). は or も
/// before hiragana other than ね, よ, な or さ is taken as the start of a word
/// (のにもう, のにはげてる).
fn kani_noni_fits(before: &[char], after: &[char]) -> bool {
    let (topic, rest) = match after {
        ['は' | 'も', rest @ ..] => {
            (rest.first().is_none_or(|next| !kani_is_hiragana(*next) || "ねよなさ".contains(*next)), rest)
        }
        _ => (false, after),
    };
    let rest = KANI_NO_NI_ADVERBS
        .iter()
        .find(|adverb| kani_starts_with_any(rest, &[adverb]))
        .map_or(rest, |adverb| &rest[adverb.chars().count()..]);
    if kani_starts_with_any(rest, KANI_NO_NI_OBJECT_WORDS) {
        return false;
    }
    let present = kani_after_present_verb(before);
    if present && kani_starts_with_any(rest, KANI_NO_NI_PRESENT_OBJECT_WORDS) {
        return false;
    }
    !topic || present
}

/// 本の only before 少し, 僅か, わずか, ちょっと, 一寸, 一瞬 or 気持ち.
fn kani_honno_fits(_before: &[char], after: &[char]) -> bool {
    kani_starts_with_any(after, &["少", "僅", "わずか", "ちょっと", "一寸", "一瞬", "気持ち"])
}

/// The word is not followed by の.
fn kani_not_before_no(_before: &[char], after: &[char]) -> bool {
    after.first() != Some(&'の')
}

/// のだ not after a kanji or katakana character, other than the イ of an
/// adjective in katakana (カワイイのだ).
fn kani_noda_fits(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| *last != 'イ' && (kani_is_kanji(*last) || kani_is_katakana(*last)))
}

/// The word does not end its chunk.
fn kani_not_at_chunk_end(_before: &[char], after: &[char]) -> bool {
    !after.is_empty()
}

/// ようにして only before one of [`KANI_YOUNI_SHITE_FOLLOWERS`]; at the end
/// of a chunk it is "in this way" (このようにして、).
fn kani_youni_shite_fits(_before: &[char], after: &[char]) -> bool {
    kani_starts_with_any(after, KANI_YOUNI_SHITE_FOLLOWERS)
}

/// ようにし before て as [`kani_youni_shite_fits`] has it for ようにして;
/// before anything else it stays (ようにします).
fn kani_youni_shi_fits(before: &[char], after: &[char]) -> bool {
    match after {
        ['て', rest @ ..] => kani_youni_shite_fits(before, rest),
        _ => true,
    }
}

/// The word is not followed by ある as a copula: ある at the end or before a
/// hiragana other than い (のである, のであるが; not ある程度, あるいは), あろ,
/// あった, あって, あり at the end or before ま, た, な or つ (であります,
/// でありたい; not ありがたい, ありえない), あれ at the end or before ば.
fn kani_not_before_copula_aru(_before: &[char], after: &[char]) -> bool {
    let copula = match after {
        ['あ', 'る'] | ['あ', 'り'] | ['あ', 'れ'] => true,
        ['あ', 'る', next, ..] => kani_is_hiragana(*next) && *next != 'い',
        ['あ', 'り', next, ..] => "またなつ".contains(*next),
        ['あ', 'ろ', ..] | ['あ', 'っ', 'た', ..] | ['あ', 'っ', 'て', ..] | ['あ', 'れ', 'ば', ..] => true,
        _ => false,
    };
    !copula
}

/// あるとき not after で, が, に, の or を, where ある is a verb (元であるとき,
/// 時間があるとき).
fn kani_arutoki_fits(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| "でがにのを".contains(*last))
}

/// ところへ not after の or な, where ところ is a place (あなたのところへ).
fn kani_tokoroe_fits(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| "のな".contains(*last))
}

/// この節 not before は, で, の, に, を, が, も or へ (この節では).
fn kani_konosetsu_fits(_before: &[char], after: &[char]) -> bool {
    !after.first().is_some_and(|first| "はでのにをがもへ".contains(*first))
}

/// The word is followed by a digit or a numeral kanji.
fn kani_before_number(_before: &[char], after: &[char]) -> bool {
    after.first().is_some_and(|first| kani_is_numeral(*first))
}

/// そこで not before の, は or も, and inside a chunk only after a polite
/// sentence end (現状です そこで、).
fn kani_sokode_fits(before: &[char], after: &[char]) -> bool {
    let locative_after = after.first().is_some_and(|first| "のはも".contains(*first));
    let sentence_end = before.is_empty() || kani_ends_with_any(before, &["です", "ます", "ません", "でした", "ました"]);
    !locative_after && sentence_end
}

/// ところで at the start of a chunk, or after a past form (た, だ) when ある
/// does not follow.
fn kani_tokorode_fits(before: &[char], after: &[char]) -> bool {
    if before.is_empty() {
        return true;
    }
    let copula = matches!(after, ['あ', 'る' | 'り' | 'っ' | 'ろ', ..]);
    before.last().is_some_and(|last| "ただ".contains(*last)) && !copula
}

/// ときには at the start of a chunk, after は, も, が, を, に, で, や, と or
/// か, or after a form that goes on to the next clause (て, し, り, み, ら:
/// こととなり時には, しかしながら時には).
fn kani_tokiniwa_fits(before: &[char], _after: &[char]) -> bool {
    before.last().is_none_or(|last| "はもがをにでやとかてしりみら".contains(*last))
}

/// ことから not before 始 (始める, 始まる).
fn kani_kotokara_fits(_before: &[char], after: &[char]) -> bool {
    after.first() != Some(&'始')
}

/// のく not before に.
fn kani_noku_fits(_before: &[char], after: &[char]) -> bool {
    after.first() != Some(&'に')
}

/// The word does not follow た or だ.
fn kani_not_after_ta(before: &[char], _after: &[char]) -> bool {
    !before.last().is_some_and(|last| "ただ".contains(*last))
}

/// きと does not follow と.
fn kani_kito_fits(before: &[char], _after: &[char]) -> bool {
    before.last() != Some(&'と')
}

/// ものになる at the start of a chunk or after は, が, も, を or ば (君は
/// ものにならん, 仕込めばものになる).
fn kani_mononinaru_fits(before: &[char], _after: &[char]) -> bool {
    before.last().is_none_or(|last| "はがもをば".contains(*last))
}

/// The text before ends with an adjective: い other than that of ない
/// (嬉しい, 見えにくい), or な (不愉快な, 粗野な).
fn kani_after_adjective(before: &[char]) -> bool {
    match before {
        [.., previous, 'い'] => *previous != 'な',
        [.., 'な'] => true,
        _ => false,
    }
}

/// The text before ends with a bare verb of [`KANI_BARE_VERBS`] that
/// follows one of [`KANI_INDEFINITE_ENDINGS`] (何もする, 他にやる).
fn kani_after_indefinite_bare_verb(before: &[char]) -> bool {
    KANI_BARE_VERBS.iter().any(|verb| {
        let length = verb.chars().count();
        before.len() >= length
            && verb.chars().eq(before[before.len() - length..].iter().copied())
            && kani_ends_with_any(&before[..before.len() - length], KANI_INDEFINITE_ENDINGS)
    })
}

/// ことがある and its family: not after one of [`KANI_KOTO_THING_ENDINGS`]
/// or a bare verb after 何も, 他に and the like; after an adjective only the
/// present forms ことがある, ことがあります, ことがあり (粗野なことがある "is
/// sometimes rude", but 嬉しいことがあった, 不愉快なことはない).
fn kani_koto_aru_fits(before: &[char], word: &[char], _after: &[char]) -> bool {
    if kani_ends_with_any(before, KANI_KOTO_THING_ENDINGS) || kani_after_indefinite_bare_verb(before) {
        return false;
    }
    let present = kani_is_any(word, &["ことがある", "ことがあります", "ことがあり", "事がある", "事があります", "事があり"]);
    present || !kani_after_adjective(before)
}

/// ものがある and its forms only at the start of a chunk, after an
/// adjective in い other than ない, たい and 欲しい (目覚ましいものがある), or
/// after a verb of impression (胸に迫るものがある); the negative forms
/// (ものがない) never.
fn kani_mono_aru_fits(before: &[char], word: &[char], _after: &[char]) -> bool {
    let negative = word
        .iter()
        .position(|character| matches!(character, 'が' | 'は'))
        .and_then(|position| word.get(position + 1))
        == Some(&'な');
    if negative {
        return false;
    }
    if before.is_empty() || kani_ends_with_any(before, KANI_IMPRESSION_VERBS) {
        return true;
    }
    matches!(before, [.., previous, 'い'] if !"なた".contains(*previous))
        && !kani_ends_with_any(before, &["欲しい", "ほしい"])
}

/// もので "because" not after の, ような or みたいな: のようなもので、 is もの
/// + で.
fn kani_mono_de_fits(before: &[char], _after: &[char]) -> bool {
    !kani_ends_with_any(before, &["の", "ような", "みたいな"])
}

/// ものですか "as if" not after の, な or a past form: 健夫のものですか and
/// メアリーが書いたものですか are もの + です + か.
fn kani_monodesuka_fits(before: &[char], _after: &[char]) -> bool {
    !kani_ends_with_any(before, &["の", "な", "た", "だ"])
}

/// False when the word over `characters[start..end]` is one of
/// [`KANI_ENTRY_CONTEXT_RULES`] in a context its meaning does not fit; true
/// for every other word.
pub(crate) fn kani_entry_fits_context(characters: &[char], start: usize, end: usize) -> bool {
    let (Some(word), Some(before), Some(after)) =
        (characters.get(start..end), characters.get(..start), characters.get(end..))
    else {
        return true;
    };
    for rule in KANI_ENTRY_CONTEXT_RULES {
        if kani_word_matches(word, rule.text, rule.prefix) && !(rule.fits)(before, after) {
            return false;
        }
    }
    for rule in KANI_ENTRY_FORM_RULES {
        if rule.prefixes.iter().any(|prefix| kani_word_matches(word, prefix, true)) && !(rule.fits)(before, word, after) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the word `word`, found first in `chunk`, is kept.
    fn kept(chunk: &str, word: &str) -> bool {
        let characters: Vec<char> = chunk.chars().collect();
        let byte = chunk.find(word).expect("word in chunk");
        let start = chunk[..byte].chars().count();
        kani_entry_fits_context(&characters, start, start + word.chars().count())
    }

    #[test]
    fn a_rule_takes_a_whole_word_or_its_start() {
        for (word, text, prefix, expected) in [
            ("とも", "とも", false, true),
            ("ともに", "とも", false, false),
            ("と", "とも", false, false),
            ("帽子を取ろうとした", "帽子を取", true, true),
            ("帽子を取", "帽子を取", true, true),
            ("帽子", "帽子を取", true, false),
            ("新しい", "帽子を取", true, false),
        ] {
            let characters: Vec<char> = word.chars().collect();
            assert_eq!(kani_word_matches(&characters, text, prefix), expected, "{word} against {text}");
        }
    }

    #[test]
    fn suruto_only_at_the_start_of_a_chunk() {
        assert!(kept("すると", "すると"));
        assert!(!kept("勉強をすると約束しました", "すると"));
    }

    #[test]
    fn tomo_before_a_verb_of_saying_or_at_the_start() {
        assert!(!kept("グリーン関数法とも呼ばれる", "とも"));
        assert!(!kept("とも呼ばれる", "とも"));
        assert!(kept("2人とも知らない", "とも"));
        assert!(kept("何の理由があろうとも", "とも"));
    }

    #[test]
    fn tonari_only_before_a_particle() {
        assert!(!kept("可能となり", "となり"));
        assert!(!kept("ボトルネックとなりにくい", "となり"));
        assert!(kept("あのビルのとなりです", "となり"));
        assert!(kept("となりの部屋まで", "となり"));
    }

    #[test]
    fn de_words_not_before_the_copula_aru() {
        assert!(!kept("続くのである", "ので"));
        assert!(!kept("続くのであろう", "ので"));
        assert!(!kept("同意したのであった", "ので"));
        assert!(!kept("変わったのであり", "ので"));
        assert!(!kept("帰るのでありました", "ので"));
        assert!(kept("縮小しますのである程度", "ので"));
        assert!(kept("ありませんのであしからず", "ので"));
        assert!(kept("できるのでありがたい", "ので"));
        assert!(kept("近いので", "ので"));
        assert!(!kept("三大天使の一人であると", "一人で"));
        assert!(!kept("指揮官の一人であった", "一人で"));
        assert!(kept("一人で森の奥に", "一人で"));
        assert!(kept("重要なことは何であるか", "何で"));
        assert!(kept("問題がなんであれ", "なんで"));
        assert!(!kept("努力し続ける自分でありたい", "自分で"));
        assert!(kept("自分で作った", "自分で"));
    }

    #[test]
    fn arutoki_tokoroe_konosetsu_soudesune_toitte() {
        assert!(!kept("元であるとき", "あるとき"));
        assert!(!kept("時間があるときは", "あるとき"));
        assert!(kept("あるときアポローンと", "あるとき"));
        assert!(kept("クラプトンはあるとき", "あるとき"));
        assert!(!kept("あなたのところへ飛んでいく", "ところへ"));
        assert!(!kept("安全なところへ", "ところへ"));
        assert!(kept("出かけようとしているところへ電話が", "ところへ"));
        assert!(!kept("この節では主題歌など", "この節"));
        assert!(kept("この節", "この節"));
        assert!(!kept("楽しみになりそうですね", "そうですね"));
        assert!(kept("そうですね", "そうですね"));
        assert!(!kept("私が魔女だと言ってよ", "と言って"));
        assert!(kept("と言って", "と言って"));
        assert!(!kept("何といっていいか", "といって"));
    }

    #[test]
    fn words_left_over_once_an_entry_is_dropped() {
        assert!(!kept("菜食するのがよいとも言われていた", "いとも"));
        assert!(kept("いとも簡単に", "いとも"));
        assert!(!kept("状況だったりすると", "りする"));
        assert!(!kept("あったりして", "りして"));
        assert!(!kept("読んだときとは違った", "きと"));
        // 思わず "involuntarily" is no verb of saying
        assert!(kept("ファンならずとも思わず唸って", "とも"));
        assert!(!kept("異常とも思われる", "とも"));
    }

    #[test]
    fn the_other_entries_in_and_out_of_context() {
        assert!(!kept("熱流量とは矛盾しない", "とは"));
        assert!(kept("猫とは何か", "とは"));
        assert!(!kept("スキンケアになると言います", "になると"));
        assert!(kept("夏になると毎日", "になると"));
        assert!(kept("物の5分で終わった", "物の"));
        assert!(!kept("多くの物の上で", "物の"));
        assert!(!kept("そこでの訓練には", "そこで"));
        assert!(!kept("彼女はそこで手と膝をついて", "そこで"));
        assert!(kept("そこで今回", "そこで"));
        assert!(!kept("どうしてそこで食べたくないのか", "そこで"));
        assert!(!kept("そしてそこで旧友に会った", "そこで"));
        assert!(kept("十分至っていないのが現状ですそこで", "そこで"));
        assert!(!kept("考えることから始めたい", "ことから"));
        assert!(kept("呼ばれることから", "ことから"));
        assert!(!kept("やましろのくに", "のく"));
        assert!(!kept("安心できるものになっている", "ものになっている"));
        assert!(kept("君はものにならん", "ものにならん"));
        assert!(kept("ものになる", "ものになる"));
    }

    #[test]
    fn toiukotowa_shini_naito_iikoto() {
        assert!(!kept("外国に投資するということは", "ということは"));
        assert!(kept("ということは", "ということは"));
        assert!(!kept("彼の死に関与してない", "死に"));
        assert!(kept("人が死に", "死に"));
        assert!(!kept("銃が無いと遣られる", "無いと"));
        assert!(!kept("見とおしがいいから", "いいから"));
        assert!(kept("いいから早く", "いいから"));
        assert!(kept("そんなことはいいから", "いいから"));
        assert!(!kept("中力粉がいいことがわかった", "いいこと"));
        assert!(kept("それはいいことだ", "いいこと"));
        assert!(!kept("健康が良いこと", "良いこと"));
        assert!(!kept("そしてサポート体制が良いから", "良いから"));
        assert!(kept("良いから事件の話を", "良いから"));
    }

    #[test]
    fn bare_na_sonoue_noda_doushitatte_youni_shite() {
        assert!(!kept("日向過渡期世界論とよばれた", "ばれた"));
        assert!(!kept("よばれて", "ばれて"));
        assert!(kept("秘密がばれた", "ばれた"));
        assert!(kept("そうだよばれた", "ばれた"));
        assert!(!kept("交渉が難航するなか", "な"));
        assert!(!kept("緊張関係が高まるなかで", "な"));
        assert!(kept("するなかれ", "な"));
        assert!(kept("重要なかたち", "な"));
        assert!(!kept("集合を台に持ちその上の内積", "その上"));
        assert!(kept("その上に", "その上"));
        assert!(!kept("ゲラーのだ", "のだ"));
        assert!(!kept("私のだ", "のだ"));
        assert!(kept("行くのだ", "のだ"));
        assert!(kept("とってもカワイイのだ", "のだ"));
        assert!(!kept("ローリがどうしたって", "どうしたって"));
        assert!(kept("どうしたって無理", "どうしたって"));
        assert!(!kept("によってのようにして", "ようにして"));
        assert!(!kept("追うようにして始まった", "ようにして"));
        assert!(kept("入れるようにして下さい", "ようにして"));
        assert!(kept("忘れないようにしています", "ようにして"));
        assert!(!kept("このようにして", "ようにして"));
        assert!(!kept("そのようにして", "そのよう"));
        assert!(kept("そのような", "そのよう"));
        assert!(kept("そのように見える", "そのよう"));
        assert!(!kept("あのようにして", "あのよう"));
        assert!(kept("もう一度あのような興奮を味わってみたいです", "あのよう"));
        assert!(!kept("どのようにしてここに来たのですか", "どのよう"));
        assert!(kept("どのような不都合が起こるのでしょうか", "どのよう"));
        assert!(!kept("このようにして彼はその仕事に成功した", "このよう"));
        assert!(kept("このような評議会の設立は", "このよう"));
        assert!(!kept("どの曲かということは", "かと"));
        // 何かと "in various ways" is its own entry; the かと inside it is
        // dropped before 便利 as before any word but a verb of thinking
        assert!(!kept("何かと便利", "かと"));
        assert!(!kept("カーブを描くようにして連なる", "ようにし"));
        assert!(kept("入れるようにして下さい", "ようにし"));
        assert!(kept("毎日歩くようにします", "ようにし"));
    }

    #[test]
    fn koto_ga_aru_after_a_modifier_of_koto() {
        // wanting, duty, の, words of kind
        assert!(!kept("言いたいことがあるならはっきり言ってよ", "ことがある"));
        assert!(!kept("他にもすべきことがある", "ことがある"));
        assert!(!kept("よほどのことがない限り", "ことがない"));
        assert!(!kept("いろんなことがあった", "ことがあった"));
        assert!(!kept("ですが 一つ 忘れてはならないことがある", "ことがある"));
        assert!(!kept("また、知りたい事がある", "事がある"));
        // a bare verb after 何も, 他に, には
        assert!(!kept("他にやることがあるの", "ことがある"));
        assert!(!kept("今日は何もすることがない", "ことがない"));
        assert!(!kept("私には何も言うことがありません", "ことがありません"));
        // after an adjective: every form but the present ones
        assert!(!kept("これ以上に不愉快なことはない", "ことはない"));
        assert!(!kept("難しいことを簡単に説明することほど難しいことはない", "ことはない"));
        assert!(kept("天才は時として態度が粗野なことがある", "ことがある"));
        assert!(kept("地上の障害物のため通信しにくいことがある", "ことがある"));
        // left alone: after a verb, after ない
        assert!(kept("私はオーストラリアへ3度行ったことがある", "ことがある"));
        assert!(kept("臨時列車が運転される場合のみ特急の通過待ちをすることがある", "ことがある"));
        assert!(kept("気にすることはない", "ことはない"));
        assert!(kept("どうしても忘れられないことがあるの", "ことがある"));
    }

    #[test]
    fn mono_ga_aru_mono_de_mono_desu_ka() {
        assert!(!kept("方式には以下のようなものがある", "ものがある"));
        assert!(!kept("渡したいものがある", "ものがある"));
        assert!(!kept("どこかおしゃれで便利なものがないか見て回っています", "ものがない"));
        assert!(!kept("化石を過去の生物と見るものがあったが", "ものがあった"));
        assert!(kept("両国の不信感は根深いものがある", "ものがある"));
        assert!(kept("通じるものがありますね", "ものがあります"));
        assert!(kept("胸に迫るものがあります", "ものがあります"));
        assert!(!kept("歴史は量子物理学のようなもので", "もので"));
        assert!(kept("その矢は彼がヘーラクレースから譲り受けたもので", "もので"));
        assert!(kept("今しがた戻ったもので", "もので"));
        assert!(!kept("この本は健夫のものですか", "ものですか"));
        assert!(!kept("この手紙はメアリーが書いたものですか", "ものですか"));
        // 見るも before の once ものがあった is dropped
        assert!(!kept("化石を過去の生物と見るものがあったが", "見るも"));
        assert!(kept("見るも無残なドロドロの姿に", "見るも"));
    }

    #[test]
    fn tokorode_tokoroga_tokiniwa_inside_a_chunk() {
        assert!(!kept("きわどいところで終電に間に合った", "ところで"));
        assert!(!kept("こんな所で誰がするかよ", "所で"));
        // after a past form ある makes it ところ + で + ある
        assert!(!kept("四つ角は二つの道が十字に交わった所である", "所で"));
        assert!(kept("ヒンズー教の神が暴れまくったところで誰も気にしないので問題ないです", "ところで"));
        assert!(kept("ところで", "ところで"));
        assert!(!kept("こんなところが本当にあるなんて", "ところが"));
        assert!(!kept("上着は肩の所がうまく合わない", "所が"));
        assert!(kept("ところが", "ところが"));
        assert!(!kept("集計するときには", "ときには"));
        assert!(!kept("私たちは子供が家にいるときには騒音にはずい分我慢しなければならない", "ときには"));
        assert!(!kept("家に着いた時にはもう暗かった", "時には"));
        assert!(kept("時には人生が辛くて難しい", "時には"));
        assert!(kept("良さそうにみえる馬でも時には弱ることもある", "時には"));
        assert!(kept("しかしながら時には", "時には"));
        assert!(kept("やはり時には洗濯", "時には"));
    }

    #[test]
    fn koro_after_to_is_the_end_of_tokoro() {
        assert!(!kept("誤解によるところもある", "ころも"));
        assert!(!kept("当時彼は40歳になるところだった", "ころ"));
        assert!(!kept("何とかしたいと思うところ", "ころ"));
        assert!(kept("子供のころ", "ころ"));
    }

    #[test]
    fn noni_where_ni_goes_with_the_word_after() {
        assert!(!kept("彼が失敗したのには驚いた", "のに"));
        assert!(!kept("その論文は注意深く研究するのに値する", "のに"));
        assert!(!kept("サイフがないのにふと気がついた", "のに"));
        assert!(!kept("人前で話すのに慣れていないんだ", "のに"));
        assert!(!kept("自分の部屋のにはね", "のに"));
        assert!(!kept("自分が部屋に1人なのに気がついた", "なのに"));
        // "for" before は after a present verb, "although" before a clause
        assert!(kept("泳ぐのにはうってつけの場所です", "のに"));
        assert!(kept("その水は飲むのに不適当だ", "のに"));
        assert!(kept("5分前バッグをここにおいといたのにもうなくなっている", "のに"));
        assert!(kept("かさぶたが出来なくなったのにはげてる", "のに"));
        assert!(kept("全部あってるつもりなのにできない人はたぶんコレかと", "のに"));
    }

    #[test]
    fn kato_only_before_a_verb_of_thinking_and_honno_before_a_small_amount() {
        assert!(!kept("誰が窓ガラスを割ったのかと彼にたずねると", "かと"));
        assert!(!kept("あした雨が降るんじゃないかと心配だ", "かと"));
        assert!(!kept("彼女がどうしてその犯罪に及んだかという動機については", "かと"));
        assert!(kept("私は山へ行こうかと思っています", "かと"));
        assert!(kept("全部あってるつもりなのにできない人はたぶんコレかと", "かと"));
        assert!(!kept("その本の最初の数ページは飛ばしたんだ", "本の"));
        assert!(!kept("本の30ページを開いてください", "本の"));
        assert!(kept("本の少しだけど", "本の"));
    }

    #[test]
    fn towa_before_an_adverb_and_a_word_of_difference() {
        assert!(!kept("私たちとは全然似てない", "とは"));
        assert!(!kept("これとは全く異なる", "とは"));
        assert!(kept("人間とは全く不思議だ", "とは"));
    }

    #[test]
    fn tomo_datte_yotte_saenai_where_the_text_has_their_parts() {
        // とも before a word of relation is と + も
        assert!(!kept("現在はもちろん過去や未来とも関係がある", "とも"));
        assert!(!kept("微分作用素なども上記の幾何学とも関係しながら研究が進められた", "とも"));
        assert!(!kept("これはのちに開業する東北新幹線設置駅とも同様であり", "とも"));
        // とも "both": after a number, a pair, or a bare noun before a word of
        // sameness
        assert!(kept("その結果を見る限りTimer0の値以外は3つとも共通しているので問題ないんじゃないかと思います", "とも"));
        assert!(kept("出会いを求める気持ちは男女とも同じはず", "とも"));
        assert!(kept("下りとも同一のメロディとなっている", "とも"));
        assert!(kept("受信とも同じ速度の対称型DSLである", "とも"));
        // だって before a verb of knowing or saying is だ + って, also after a
        // person marked by が or は
        assert!(!kept("トムが画家だって知ってるよ", "だって"));
        assert!(!kept("その男が僕だって知ってますか", "だって"));
        assert!(!kept("あいつらは俺だって言うけど", "だって"));
        assert!(kept("そんなの誰だって知ってるよ", "だって"));
        assert!(kept("俺だって分かるよ", "だって"));
        assert!(kept("不倫をした人にだけ原因がないという場合だってあるのです", "だって"));
        // よって after the end of a sentence is よ + って
        assert!(!kept("こんなにじっとしてないよって言われますけど", "よって"));
        assert!(!kept("通り過ぎてますよケーキこっちですよって言っちゃってた", "よって"));
        assert!(kept("ウイルスによっては", "よって"));
        // さえない is さえ + ない
        assert!(!kept("メアリーはデートに誘われたことさえないんだ", "さえない"));
        assert!(!kept("コンビニさえない", "さえない"));
        // 自分で before はない
        assert!(!kept("少年達は皆自分ではないという顔をした", "自分で"));
        assert!(kept("自分ではなかなかできないものです", "自分で"));
    }

    #[test]
    fn phrase_entries_where_the_text_has_their_parts() {
        assert!(!kept("彼女は彼の帽子を取ろうとした", "帽子を取ろうとした"));
        assert!(kept("帽子を取りなさい", "帽子を取り"));
        assert!(!kept("町を通っていく", "町を通っていく"));
        assert!(!kept("面白い人がいいな", "人がいい"));
        assert!(kept("彼女は人がいい", "人がいい"));
        assert!(!kept("恋愛をするならどの血液型の人が良いかなども", "人が良い"));
        assert!(!kept("犬は人間より耳がいいって言うけど", "いいって言う"));
        assert!(kept("いいって言うまで目つぶってて", "いいって言う"));
        assert!(!kept("眺めがいいって言ってたけど", "眺めがい"));
        assert!(!kept("私はもっといい目をみせることができる", "いい目をみ"));
        assert!(!kept("木はその実で分かる", "その実"));
        assert!(kept("その実", "その実"));
        assert!(!kept("彼の家はこの通りの向こうにあります", "この通り"));
        assert!(kept("この通りです", "この通り"));
        assert!(!kept("君はその結果を説明しなければならない", "その結果"));
        assert!(kept("その結果", "その結果"));
        assert!(!kept("あなたはそれが何か知っていますか", "それが何か"));
        assert!(kept("それが何か", "それが何か"));
        assert!(!kept("そう言うのももっともだ", "そう言う"));
        assert!(!kept("誰がそう言ったにせよ", "そう言った"));
        assert!(kept("そう言う人もいるでしょう", "そう言う"));
        assert!(kept("君が僕の手を取りそう言った", "そう言った"));
        assert!(!kept("あなたのご親切にはお礼の申し上げようもありません", "ご親切に"));
        assert!(kept("ご親切にありがとう", "ご親切に"));
        assert!(!kept("西洋思想全体に及んでいるといっても過言ではない", "全体に"));
        assert!(kept("全体に柔らかで水気の多い草", "全体に"));
        assert!(!kept("両足をしっかりと地面につけていなさい", "につけて"));
        assert!(!kept("彼女はもっと良い仕事につけるように英語を練習しています", "につける"));
        assert!(kept("パリで撮った妻の写真を見るにつけ", "につけ"));
        assert!(!kept("それに驕らず", "それに"));
        assert!(!kept("元号とそれに続く年数によって年を表現する", "それに"));
        assert!(kept("それに", "それに"));
        assert!(!kept("この世にある人は誰でも多くの困難に対処しなければならない", "ある人"));
        assert!(kept("ある人が昨日私に会いに来た", "ある人"));
        assert!(!kept("君が君のお兄さんかの", "かの"));
        assert!(kept("かの有名なアルゼンチン", "かの"));
        assert!(kept("高速回転でかの有名な甲高い音を立てます", "かの"));
    }
}
