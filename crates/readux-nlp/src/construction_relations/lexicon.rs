//! 句法关系与助词叠加栈使用的通用语言学词表及标签辅助函数。

use super::{RelContext, RelEvalInput};
use crate::phrase::{ModificationMethod, NormalizedBunsetsu, UdPos};

// ============================================================================
// 一、通用语言学词表（非样本特化，按现代日语教育语法格框分类）
// ============================================================================

pub(super) const EXISTENTIAL_STATIC_PREDICATES: &[&str] = &[
    "いる", "居る", "ある", "有る", "在る", "住む", "暮らす", "残る", "立つ", "座る", "並ぶ",
    "置く", "載る", "乗る", "泊まる", "勤める", "通う", "属する", "含まれる", "位置する",
];

pub(super) const MOTION_GOAL_PREDICATES: &[&str] = &[
    "行く", "いく", "来る", "くる", "帰る", "戻る", "着く", "到着", "入る", "向かう", "届く",
    "近づく", "寄る", "登る", "上がる", "下りる", "落ちる", "乗る", "出かける", "移る", "進む",
    "入れる", "運ぶ", "送る",
];

pub(super) const MOTION_PURPOSE_PREDICATES: &[&str] = &[
    "行く", "いく", "来る", "くる", "帰る", "戻る", "出かける", "寄る", "参る", "伺う", "立ち寄る",
];

pub(super) const CHANGE_RESULT_PREDICATES: &[&str] = &[
    "なる", "成る", "変わる", "変える", "する", "為る", "決める", "決まる", "分ける", "分かれる",
    "選ぶ", "仕立てる", "育つ", "化す", "転じる",
];

pub(super) const STATE_OBJECT_GA_PREDICATES: &[&str] = &[
    "好き", "嫌い", "得意", "苦手", "上手", "下手", "欲しい", "ほしい", "必要", "大切", "大事",
    "分かる", "わかる", "できる", "出来る", "見える", "聞こえる", "ある", "いる", "怖い", "こわい",
    "嬉しい", "悲しい", "楽しい", "羨ましい", "懐かしい", "気になる",
];

pub(super) const WO_TRAVERSAL_PREDICATES: &[&str] = &[
    "歩く", "走る", "渡る", "通る", "飛ぶ", "泳ぐ", "進む", "登る", "下る", "曲がる", "過ぎる",
    "越える", "巡る", "駆ける", "散歩", "通過", "横断",
];

pub(super) const WO_DEPARTURE_PREDICATES: &[&str] = &[
    "出る", "離れる", "降りる", "去る", "抜ける", "卒業", "出発", "退く", "降り",
];

pub(super) const INTERPERSONAL_TARGET_PREDICATES: &[&str] = &[
    "言う", "話す", "聞く", "尋ねる", "答える", "教える", "伝える", "渡す", "あげる", "やる",
    "くれる", "もらう", "いただく", "会う", "頼む", "謝る", "感謝", "連絡", "相談", "対する",
    "向ける", "勝つ", "負ける", "似る", "慣れる", "従う", "逆らう", "賛成", "反対",
];

pub(super) const UTILITY_NONI_PREDICATES: &[&str] = &[
    "使う", "用いる", "利用", "必要", "便利", "不便", "役立つ", "役に立つ", "適する", "向く",
    "いい", "良い", "よい", "かかる", "掛かる", "十分", "足りる", "欠かせない", "有効",
];

pub(super) const OUTER_ADNOMINAL_HEAD_NOUNS: &[&str] = &[
    "こと", "事", "もの", "物", "わけ", "訳", "ところ", "所", "はず", "筈", "つもり", "積もり",
    "話", "事実", "理由", "原因", "結果", "予定", "計画", "可能性", "記憶", "思い出", "気持ち",
    "気", "感じ", "感覚", "印象", "噂", "ニュース", "情報", "音", "声", "匂い", "臭い", "味",
    "姿", "様子", "光景", "場面", "瞬間", "時間", "場合", "状況", "条件", "目的", "方法", "意味",
    "考え", "意見", "主張", "証拠", "約束", "決意", "自信", "不安", "心配", "恐れ", "疑い",
];

pub(super) const TIME_NOUN_HINTS: &[&str] = &[
    "時", "とき", "分", "秒", "日", "月", "年", "週", "朝", "昼", "夜", "晩", "夕方", "深夜",
    "午前", "午後", "頃", "ころ", "際", "さい", "前", "後", "間", "春", "夏", "秋", "冬",
    "曜日", "週末", "休日", "平日", "当時", "翌日", "当日", "最初", "最後", "途中", "現在",
    "将来", "未来", "過去", "今", "昔", "同時", "瞬間",
];

pub(super) const MEANS_NOUN_HINTS: &[&str] = &[
    "手", "足", "目", "口", "声", "力", "頭", "心", "車", "電車", "バス", "自転車", "飛行機",
    "船", "徒歩", "電話", "メール", "手紙", "言葉", "日本語", "英語", "中国語", "方法", "手段",
    "道具", "機械", "ペン", "鉛筆", "パソコン", "スマホ", "お金", "現金", "カード", "水", "火",
    "木", "紙", "布", "鉄", "石", "塩",
];

pub(super) const CAUSE_NOUN_HINTS: &[&str] = &[
    "雨", "雪", "風", "台風", "地震", "火事", "事故", "病気", "風邪", "熱", "怪我", "疲れ",
    "仕事", "用事", "理由", "事情", "都合", "影響", "せい", "おかげ", "ショック", "驚き",
    "喜び", "悲しみ", "怒り", "緊張", "ストレス", "失敗", "ミス", "トラブル",
];

pub(super) const SCOPE_NOUN_HINTS: &[&str] = &[
    "中", "なか", "うち", "内", "全体", "全員", "みんな", "一人", "二人", "三人", "自分",
    "世界", "日本", "クラス", "チーム", "家族", "人生", "全部", "合計", "以上", "以下", "以内",
];

pub(super) const MANNER_NI_NOUN_HINTS: &[&str] = &[
    "後ろ手", "片手", "両手", "素手", "一足飛び", "大股", "小股", "横目", "斜め",
    "早足", "駆け足", "裸足", "素足", "丸腰", "無言", "無意識", "交互", "順番",
    "一緒", "別々", "勝手", "無理", "一直線", "一斉", "逆さ", "逆さま", "真っ二つ",
    "通り", "思い通り", "予定通り", "期待通り",
];

pub(super) const WH_HINT_WORDS: &[&str] = &["いくら", "どこ", "だれ", "誰", "なに", "何", "いつ", "どんな"];

// ============================================================================
// 二、公开入口
// ============================================================================

// ============================================================================
// 七、辅助判断与助词分层识别
// ============================================================================

pub(super) fn mod_method_name(method: ModificationMethod) -> &'static str {
    match method {
        ModificationMethod::NoAttributive => "no_attributive",
        ModificationMethod::CaseAttributive => "case_attributive",
        ModificationMethod::AdnominalClause => "adnominal_clause",
        ModificationMethod::CopulaAttributive => "copula_attributive",
        ModificationMethod::AppositiveToiu => "appositive_toiu",
        ModificationMethod::Determiner => "determiner",
        ModificationMethod::AdverbialDirect => "adverbial_direct",
        ModificationMethod::AdjectivalContinuative => "adjectival_continuative",
        ModificationMethod::ClausalAdverbial => "clausal_adverbial",
    }
}

pub(super) fn resolve_dynamic_short_label(
    strategy: &str,
    eval: &RelEvalInput<'_>,
    default_label: &str,
) -> Option<String> {
    match strategy {
        "no_case_suffix" => {
            let lbl = match eval.eff_marker.as_str() {
                "のは" => "主题",
                "のが" => "主语",
                "のを" => "直宾",
                _ => "内容",
            };
            Some(lbl.into())
        }
        "stack_role_inferred" => {
            let inner_role = eval.stack.first().map(|l| l.role.as_str()).unwrap_or("");
            let inner_case = eval.stack.iter().find(|l| l.role == "case").map(|l| l.surface.as_str());
            let outer_role = eval.stack.last().map(|l| l.role.as_str()).unwrap_or("");
            let lbl = match (inner_role, inner_case, outer_role) {
                ("quotative", _, "topic_contrast") => "对比",
                ("quotative", _, "limitative") => "限定",
                ("quotative", _, _) => "引用",
                (_, Some("から"), _) => "起点",
                (_, Some("まで"), _) => "终点",
                (_, Some("より"), _) => "基准",
                (_, Some("へ"), _) => "着点",
                (_, Some("と"), "topic_contrast") => "对比",
                (_, Some("に"), _) => "对象",
                (_, Some("で"), _) => "范围",
                (_, _, "topic_contrast") => "对比",
                (_, _, "additive") => "追加",
                (_, _, "limitative") => "限定",
                (_, _, "emphatic") => "强调",
                (_, _, "exemplification") => "列举",
                _ => default_label,
            };
            Some(lbl.into())
        }
        _ => None,
    }
}

pub(super) fn is_manner_ni_argument(
    ctx: &RelContext<'_>,
    arg_b: &NormalizedBunsetsu,
    arg_surface: &str,
    arg_lemma: &str,
    arg_entity: Option<&str>,
    pred_lemma: &str,
) -> bool {
    if arg_b.head_identity.ud_pos == UdPos::Adj
        || arg_b
            .head_morpheme_indices
            .iter()
            .any(|&m| ctx.pos_sub2(m) == "形状詞可能")
    {
        return true;
    }
    let is_time_like = arg_entity
        .is_some_and(|e| e.starts_with("Date") || e.starts_with("Time") || e.starts_with("Era"))
        || TIME_NOUN_HINTS
            .iter()
            .any(|h| arg_surface.ends_with(h) || arg_lemma == *h);
    if is_time_like {
        return false;
    }
    if MANNER_NI_NOUN_HINTS
        .iter()
        .any(|h| arg_surface.ends_with(h) || arg_lemma == *h)
    {
        return true;
    }
    if arg_b
        .head_morpheme_indices
        .iter()
        .any(|&m| ctx.pos_sub2(m) == "副詞可能")
    {
        return true;
    }
    if arg_b.head_morpheme_indices.iter().any(|&m| {
        ctx.source_tokens
            .get(m)
            .and_then(crate::adverb::for_token)
            .is_some()
    }) {
        return true;
    }
    if arg_entity.is_some_and(|e| e.starts_with("Animal_Part") || e.starts_with("Body_Part"))
        && !EXISTENTIAL_STATIC_PREDICATES.contains(&pred_lemma)
        && !MOTION_GOAL_PREDICATES.contains(&pred_lemma)
        && !CHANGE_RESULT_PREDICATES.contains(&pred_lemma)
        && !INTERPERSONAL_TARGET_PREDICATES.contains(&pred_lemma)
        && !matches!(
            pred_lemma,
            "取る" | "入る" | "入れる" | "置く" | "触る" | "触れる" | "乗る" | "載る"
        )
    {
        return true;
    }
    false
}

pub(super) fn classify_particle_layer(
    surface: &str,
    lemma: &str,
    pos0: &str,
    pos1: &str,
    is_quote_context: bool,
) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    // 严格限定助词（及个别以助动词解析的口语接续/引述/终助形式），绝不把一般助动词（如「だろ」「た」「ない」）误归为格关系
    let is_particle = pos0 == "助詞";
    let is_recognized_non_particle = matches!(surface, "って" | "じゃん" | "たら" | "なら" | "だり");
    if !is_particle && !is_recognized_non_particle {
        return None;
    }

    match surface {
        "が" => Some(("case", "格关系", Some("relation.case.ga"))),
        "を" => Some(("case", "格关系", Some("relation.case.wo"))),
        "に" => Some(("case", "格关系", Some("relation.case.ni"))),
        "で" => Some(("case", "格关系", Some("relation.case.de"))),
        "へ" => Some(("case", "格关系", Some("relation.case.he"))),
        "から" if pos1 != "接続助詞" => Some(("case", "格关系", Some("relation.case.kara"))),
        "まで" => Some(("case", "格关系", Some("relation.case.made"))),
        "より" => Some(("case", "格关系", Some("relation.case.yori"))),
        "と" if pos1 != "接続助詞" => {
            if is_quote_context {
                Some(("quotative", "引述标记", Some("relation.case.to")))
            } else {
                Some(("case", "格关系", Some("relation.case.to")))
            }
        }
        "の" | "ん" => Some(("nominalizer", "名词化", Some("relation.mod.nominalized_no"))),
        "は" => Some(("topic_contrast", "主题与对比", Some("relation.case.ha"))),
        "も" => Some(("additive", "同类追加", Some("relation.case.mo"))),
        "だけ" | "ばかり" | "しか" | "くらい" | "ぐらい" | "ほど" | "きり" | "のみ" => {
            Some(("limitative", "范围限定", None))
        }
        "こそ" | "さえ" | "すら" | "だって" => Some(("emphatic", "强调凸显", None)),
        "とか" | "など" | "なんか" | "なんて" | "やら" | "だの" => {
            Some(("exemplification", "举例列举", Some("relation.stack.toka")))
        }
        "って" => Some(("quotative", "引述标记", Some("relation.mod.tte_quote"))),
        "て" | "のに" | "けど" | "けれど" | "けれども" | "ながら" | "つつ" | "から" | "ので"
        | "ば" | "たら" | "なら" | "し" | "たり" | "だり" => {
            Some(("conjunctive", "分句接续", None))
        }
        "か" | "ね" | "よ" | "な" | "さ" | "わ" | "ぞ" | "ぜ" | "かな" | "よね" | "じゃん" => {
            Some(("sentence_final", "句末语气", None))
        }
        _ if is_particle && lemma == "の" => {
            Some(("nominalizer", "名词化", Some("relation.mod.nominalized_no")))
        }
        _ if is_particle && pos1 == "格助詞" => Some(("case", "格关系", None)),
        _ if is_particle && pos1 == "係助詞" => Some(("topic_contrast", "提示", None)),
        _ if is_particle && pos1 == "副助詞" => Some(("limitative", "副助限定", None)),
        _ if is_particle && pos1 == "接続助詞" => Some(("conjunctive", "分句接续", None)),
        _ if is_particle && pos1 == "終助詞" => Some(("sentence_final", "句末语气", None)),
        _ => None,
    }
}

pub(super) fn default_mod_short_label(method: ModificationMethod) -> &'static str {
    match method {
        ModificationMethod::NoAttributive => "の连体",
        ModificationMethod::CaseAttributive => "格连体",
        ModificationMethod::AdnominalClause => "连体句",
        ModificationMethod::CopulaAttributive => "な连体",
        ModificationMethod::AppositiveToiu => "同位",
        ModificationMethod::Determiner => "限定",
        ModificationMethod::AdverbialDirect => "副修",
        ModificationMethod::AdjectivalContinuative => "方式",
        ModificationMethod::ClausalAdverbial => "继起",
    }
}

pub(super) fn compact_short_label(label: &str) -> String {
    let chars: Vec<char> = label.chars().collect();
    if chars.len() <= 4 {
        label.to_string()
    } else {
        chars.into_iter().take(4).collect()
    }
}
