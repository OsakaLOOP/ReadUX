//! 句法关系与助词叠加栈使用的语言学辅助函数（词表本体统一托管于 `crate::lexicon`）。

use super::{RelContext, RelEvalInput};
use crate::phrase::{ModificationMethod, NormalizedBunsetsu, UdPos};

// ============================================================================
// 一、辅助判断与助词分层识别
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
    _default_label: &str,
) -> Option<String> {
    match strategy {
        "no_case_suffix" => {
            let lbl = match eval.eff_marker.as_str() {
                "のは" => "主题",
                "のが" => "主语",
                "のを" => "直宾",
                "のも" => "追加",
                _ => "对象",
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
        || crate::lexicon::ends_with_semantic("time_noun_hints", arg_surface)
        || crate::lexicon::in_semantic("time_noun_hints", arg_lemma);
    if is_time_like {
        return false;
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
        && !crate::lexicon::in_semantic("existential_static", pred_lemma)
        && !crate::lexicon::in_semantic("motion_goal", pred_lemma)
        && !crate::lexicon::in_semantic("change_result", pred_lemma)
        && !crate::lexicon::in_semantic("interpersonal_target", pred_lemma)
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
        "か" if pos1 == "副助詞" => Some(("indeterminate", "不定助词", None)),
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
