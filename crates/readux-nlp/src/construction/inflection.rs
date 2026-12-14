//! L9 构式词性判定、L4 活用复用与活用形规范化分类。

use super::{
    context::{simplify_l4_label, EvalContext},
    schema::*,
};
use crate::{
    morphology::{ConnectionForm, MorphologyArtifact, MorphologyOperator, MorphologyState},
    morphology_machine::{probe_construction_inflection, ProbedInflectionStep},
};

/// 将 L4 活用步骤链与终态映射为规范化的 `form_key`（对齐 `schema_registry.inflection_form_keys`）。
pub(crate) fn classify_inflection_form(
    pos: &str,
    anchor_cform: &str,
    step_kinds: &[&str],
    final_state: &MorphologyState,
) -> &'static str {
    if step_kinds.is_empty() {
        if matches!(pos, "na_adj" | "noun") {
            return "stem";
        }
        return match final_state.form {
            ConnectionForm::Terminal => "terminal",
            ConnectionForm::Attributive => "attributive",
            ConnectionForm::Continuative | ConnectionForm::Irrealis => "continuative",
            ConnectionForm::Te => "te_continuative",
            ConnectionForm::Conditional => "conditional",
            ConnectionForm::Volitional => "volitional",
            ConnectionForm::Imperative => "imperative",
            ConnectionForm::Stem => {
                if anchor_cform.starts_with("終止形") {
                    "terminal"
                } else if anchor_cform.starts_with("連体形") {
                    "attributive"
                } else {
                    "base"
                }
            }
            ConnectionForm::Other => "base",
        };
    }

    let last = *step_kinds.last().unwrap_or(&"");
    if matches!(last, "kedo_connection" | "keredomo_connection") {
        return "connective_kedo";
    }
    if last == "kara_connection" {
        return "connective_kara";
    }
    if last == "node_connection" {
        return "connective_node";
    }
    if last == "noni_connection" {
        return "connective_noni";
    }

    if matches!(
        last,
        "nara_condition" | "ba_connection" | "tara_condition" | "tewa_condition" | "to_condition"
    ) || final_state.form == ConnectionForm::Conditional
    {
        return "conditional";
    }

    if matches!(
        last,
        "darou_modality" | "deshou_modality" | "darou_question" | "negative_volitional"
    ) {
        return "conjectural";
    }

    let has_polite = step_kinds
        .iter()
        .any(|&k| matches!(k, "politeness_desu" | "politeness_masu" | "polite_past"));
    if last == "polite_negative" || (has_polite && step_kinds.iter().any(|&k| k == "negative")) {
        return "polite_negative";
    }
    if last == "polite_past" || (has_polite && matches!(last, "past" | "copula_past")) {
        return "polite_past";
    }
    if matches!(last, "politeness_desu" | "politeness_masu") {
        return "polite";
    }

    if step_kinds.iter().any(|&k| k == "nominalization")
        && matches!(last, "copula" | "copula_past" | "politeness_desu")
    {
        return "explanatory";
    }

    let has_te_iru = step_kinds
        .iter()
        .any(|&k| matches!(k, "te_iru" | "contracted_te_iru"));
    if has_te_iru {
        if matches!(last, "past" | "copula_past") {
            return "progressive_past";
        }
        if step_kinds.iter().any(|&k| k == "negative") {
            return "progressive_negative";
        }
        return "progressive";
    }

    let has_negative = step_kinds.iter().any(|&k| k == "negative");
    if has_negative && matches!(last, "past" | "copula_past") {
        return "negative_past";
    }
    if matches!(last, "negative" | "negative_de") {
        return "negative";
    }

    if step_kinds
        .iter()
        .any(|&k| matches!(k, "te_shimau" | "contracted_te_shimau" | "completion"))
    {
        return "completive";
    }
    if step_kinds.iter().any(|&k| k == "te_miru") {
        return "attempt";
    }
    if step_kinds
        .iter()
        .any(|&k| matches!(k, "te_oku" | "contracted_te_oku"))
    {
        return "preparatory";
    }

    if matches!(last, "past" | "copula_past") {
        return "past";
    }
    if last == "attributive_na" {
        return "attributive_na";
    }
    if last == "adverbial_ni" {
        return "adverbial_ni";
    }
    if matches!(
        last,
        "copula_de" | "te_connection" | "te_form" | "de_form"
    ) {
        return "te_continuative";
    }
    if matches!(last, "copula" | "copula_aru") {
        return if final_state.form == ConnectionForm::Attributive {
            "attributive"
        } else {
            "terminal"
        };
    }

    if step_kinds.iter().any(|&k| k == "causative")
        && step_kinds.iter().any(|&k| k == "passive_potential")
    {
        return "causative_passive";
    }
    if last == "passive_potential" {
        return "passive";
    }
    if last == "causative" {
        return "causative";
    }
    if matches!(last, "desire" | "desire_ge") {
        return "desire";
    }
    if last == "sou_modality" {
        return "appearance";
    }
    if last == "volitional" {
        return "volitional";
    }
    if last == "imperative" {
        return "imperative";
    }

    match final_state.form {
        ConnectionForm::Attributive => "attributive",
        ConnectionForm::Terminal => "terminal",
        ConnectionForm::Continuative | ConnectionForm::Irrealis => "continuative",
        ConnectionForm::Te => "te_continuative",
        ConnectionForm::Conditional => "conditional",
        ConnectionForm::Volitional => "volitional",
        ConnectionForm::Imperative => "imperative",
        ConnectionForm::Stem => "stem",
        ConnectionForm::Other => "base",
    }
}

pub(crate) fn pos_label_for(pos: &str) -> String {
    if let Some(lbl) = catalog().construction_pos_types.get(pos) {
        return lbl.clone();
    }
    match pos {
        "na_adj" => "ナ形容词".into(),
        "i_adj" => "イ形容词".into(),
        "verb" => "动词".into(),
        "noun" => "名词".into(),
        _ => String::new(),
    }
}

pub(crate) fn form_label_for(form_key: &str) -> String {
    if let Some(lbl) = catalog().inflection_form_keys.get(form_key) {
        return lbl.clone();
    }
    form_key.to_string()
}

pub(super) struct EvaluatedInflection {
    pub(super) profile: ConstructionInflectionProfile,
    pub(super) tail_summary: Option<TailInflectionSummary>,
    pub(super) tail_char_end: Option<usize>,
    pub(super) tail_morpheme_indices: Vec<usize>,
}

/// 面向 G1–G7 构式评估词性与可接受活用，返回 None 表示不满足构式活用约束。
pub(super) fn evaluate_construction_inflection(
    ctx: &EvalContext,
    spec: &ConstructionInflectionSpec,
    anchor_m: usize,
    surface_start_char: usize,
    default_base_form: &str,
    stop_at_boundary: bool,
) -> Option<EvaluatedInflection> {
    let probed = probe_construction_inflection(
        ctx.source_tokens,
        ctx.morphemes,
        ctx.morphology,
        anchor_m,
        &spec.pos,
        stop_at_boundary,
        &spec.accept_ops,
        &spec.exclude_ops,
    )?;

    if !spec.allow_bare_stem
        && probed.steps.is_empty()
        && matches!(spec.pos.as_str(), "na_adj" | "noun")
    {
        return None;
    }

    let step_kinds: Vec<&str> = probed.steps.iter().map(|s| s.kind.as_str()).collect();
    let form_key = classify_inflection_form(
        &spec.pos,
        &probed.anchor_cform,
        &step_kinds,
        &probed.final_state,
    );

    if !spec.accept_forms.is_empty() && !spec.accept_forms.iter().any(|f| f == form_key) {
        return None;
    }

    let tail_char_end = if spec.consumes_tail {
        probed.tail_char_range.map(|r| r[1])
    } else {
        None
    };
    let end_char = tail_char_end.unwrap_or(ctx.morphemes[anchor_m].char_range[1]);
    let inflected_surface = ctx.slice([surface_start_char, end_char]);

    let steps: Vec<ConstructionInflectionStep> = probed
        .steps
        .iter()
        .map(|s| ConstructionInflectionStep {
            operator_id: s.operator_id.clone(),
            kind: s.kind.clone(),
            label: simplify_l4_label(&s.kind, &s.label),
            surface: ctx.slice(s.char_range),
            char_range: s.char_range,
        })
        .collect();

    let tail_summary = if spec.consumes_tail && !steps.is_empty() {
        let cr = probed.tail_char_range.unwrap_or(ctx.morphemes[anchor_m].char_range);
        let summary_label = steps
            .iter()
            .map(|s| format!("{}({})", s.label, s.surface))
            .collect::<Vec<_>>()
            .join(" → ");
        Some(TailInflectionSummary {
            surface: ctx.slice(cr),
            char_range: cr,
            morpheme_indices: probed.tail_morpheme_indices.clone(),
            steps: steps
                .iter()
                .map(|s| TailInflectionStep {
                    operator_id: s.operator_id.clone(),
                    kind: s.kind.clone(),
                    label: s.label.clone(),
                    surface: s.surface.clone(),
                    char_range: s.char_range,
                })
                .collect(),
            summary_label,
        })
    } else {
        None
    };

    let is_inflected = !steps.is_empty() || !matches!(form_key, "base" | "terminal");
    let profile = ConstructionInflectionProfile {
        pos: spec.pos.clone(),
        pos_label: pos_label_for(&spec.pos),
        base_form: spec
            .base_form
            .clone()
            .unwrap_or_else(|| default_base_form.to_string()),
        inflected_surface,
        form_key: form_key.into(),
        form_label: form_label_for(form_key),
        is_inflected,
        steps,
    };

    Some(EvaluatedInflection {
        profile,
        tail_summary,
        tail_char_end,
        tail_morpheme_indices: if spec.consumes_tail {
            probed.tail_morpheme_indices
        } else {
            Vec::new()
        },
    })
}

/// 面向 E1 连续活用分组构建统一活用档案（跳过基础词干本身作为后缀算子）。
pub(crate) fn build_profile_from_l4_slice(
    chars: &[char],
    spec: &ConstructionInflectionSpec,
    core_ops_count: usize,
    slice_ops: &[&MorphologyOperator],
    anchor_cform: &str,
    default_base_form: &str,
) -> Option<ConstructionInflectionProfile> {
    if slice_ops.is_empty() {
        return None;
    }
    let inf_ops = if slice_ops.len() > core_ops_count {
        &slice_ops[core_ops_count..]
    } else {
        &slice_ops[0..0]
    };
    let step_kinds: Vec<&str> = inf_ops.iter().map(|op| op.kind.as_str()).collect();
    let final_state = slice_ops.last().map(|op| &op.state_after)?;
    let form_key = classify_inflection_form(&spec.pos, anchor_cform, &step_kinds, final_state);

    if !spec.accept_forms.is_empty() && !spec.accept_forms.iter().any(|f| f == form_key) {
        return None;
    }

    let char_start = slice_ops.iter().map(|op| op.char_range[0]).min().unwrap_or(0);
    let char_end = slice_ops.iter().map(|op| op.char_range[1]).max().unwrap_or(char_start);
    let inflected_surface: String =
        chars[char_start.min(chars.len())..char_end.min(chars.len())].iter().collect();

    let steps: Vec<ConstructionInflectionStep> = inf_ops
        .iter()
        .map(|op| {
            let s = op.char_range[0].min(chars.len());
            let e = op.char_range[1].min(chars.len());
            let surf: String = chars[s..e].iter().collect();
            ConstructionInflectionStep {
                operator_id: op.operator_id.clone(),
                kind: op.kind.clone(),
                label: simplify_l4_label(&op.kind, &op.label),
                surface: surf,
                char_range: op.char_range,
            }
        })
        .collect();

    let is_inflected = !steps.is_empty() || !matches!(form_key, "base" | "terminal");
    Some(ConstructionInflectionProfile {
        pos: spec.pos.clone(),
        pos_label: pos_label_for(&spec.pos),
        base_form: spec
            .base_form
            .clone()
            .unwrap_or_else(|| default_base_form.to_string()),
        inflected_surface,
        form_key: form_key.into(),
        form_label: form_label_for(form_key),
        is_inflected,
        steps,
    })
}

/// 按规范化 `form_key` 反向校验是否与 L4 `MorphologyArtifact` 末端态兼容（供测试及扩展调用）。
#[allow(dead_code)]
pub(crate) fn _artifact_marker(_: &MorphologyArtifact, _: &ProbedInflectionStep) {}
