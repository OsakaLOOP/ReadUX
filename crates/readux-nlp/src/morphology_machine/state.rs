//! 形态连接状态构造与输入/终止约束判定。

use super::executors::ClassicalConjugationExecutor;
use crate::{
    adverb::{self, Capabilities},
    model::ProviderToken,
    morphology::*,
    morphology_config::{self as config, field},
};

pub(crate) fn state(t: &ProviderToken) -> MorphologyState {
    let morph = config::current();
    let raw = field(t, 5);
    let classical = field(t, 4).starts_with("文語")
        || morph.classical_paradigm_form(t).is_some()
        || morph.classical_auxiliary(t).is_some();
    let form = if classical {
        config::classical_connection_form(raw)
    } else {
        None
    }
    .unwrap_or_else(|| {
        morph
            .config
            .forms
            .iter()
            .find(|rule| rule.prefixes.iter().any(|prefix| raw.starts_with(prefix)))
            .map(|rule| rule.form.clone())
            .unwrap_or_else(|| {
                if raw.is_empty() {
                    ConnectionForm::Stem
                } else {
                    ConnectionForm::Other
                }
            })
    });
    let category = if classical {
        "文語用言"
    } else if field(t, 0) == "接尾辞" {
        match field(t, 1) {
            "名詞的" => "名詞",
            "形状詞的" => "形状詞",
            _ => field(t, 0),
        }
    } else {
        field(t, 0)
    };
    MorphologyState {
        category: category.into(),
        form,
        conjugation_type: field(t, 4).into(),
        conjugation_form: raw.into(),
        entity_class: if category == "形状詞" || category == "副詞"
            && adverb::for_token(t).is_some_and(|flags| flags.has(Capabilities::NA_DA | Capabilities::TARI)) {
            "ナ形容词判断类"
        } else if classical {
            "文言活用类"
        } else {
            config::entity_class_for_token(t)
        }
        .into(),
    }
}

pub(super) fn semantic(t: &ProviderToken) -> Vec<String> {
    config::features(t)
}

/// 连接条件读取紧邻的语法步骤；插入语保持原接续许可。
pub(super) fn follows_operator(previous: &MorphologyChain, kinds: &[String]) -> bool {
    previous
        .operators
        .iter()
        .rev()
        .find(|op| op.executor != "insertion" || kinds.contains(&op.kind))
        .is_some_and(|op| kinds.contains(&op.kind))
}

pub(super) fn terminal_mode(kind: &str) -> String {
    config::current()
        .rule_metadata(kind)
        .map_or_else(|| "continue".to_owned(), |metadata| metadata.terminal_mode.clone())
}

pub(super) fn may_stop(kind: &str, state: &MorphologyState) -> bool {
    let morph = config::current();
    if morph.rule_metadata(kind).is_some_and(|metadata| {
        matches!(
            metadata.executor.as_str(),
            "classical_conjugation" | "na_adjective_judgement"
        )
    }) {
        return matches!(
            state.form,
            ConnectionForm::Terminal
                | ConnectionForm::Attributive
                | ConnectionForm::Conditional
                | ConnectionForm::Imperative
                | ConnectionForm::Continuative
        ) || kind == "negative_zuni" && state.form == ConnectionForm::Other;
    }
    matches!(
        terminal_mode(kind).as_str(),
        "sentence_or_pause" | "pause_or_continue"
    )
}

/// 词干保留原词性；判断兼容用于执行条件，图示采用显式的词性分支。
pub(super) fn accepts_category(state: &MorphologyState, categories: &[String]) -> bool {
    categories.contains(&state.category)
        || state.category == "副詞"
            && state.entity_class == "ナ形容词判断类"
            && state.form == ConnectionForm::Stem
            && categories.iter().any(|category| category == "形状詞")
        || matches!(state.category.as_str(), "名詞" | "代名詞")
            && state.entity_class == "ナ形容词判断类"
            && state.form != ConnectionForm::Stem
            && categories.iter().any(|category| category == "形状詞")
}

pub(super) fn accepts_input(state: &MorphologyState, metadata: &config::RuleMetadata) -> bool {
    let accepted_category = match metadata.input_category_mode {
        config::InputCategoryMode::Any => true,
        config::InputCategoryMode::Exact => metadata.input_categories.contains(&state.category),
        config::InputCategoryMode::JudgementCompatible => {
            accepts_category(state, &metadata.input_categories)
        }
    };
    accepted_category
        && (metadata.input_forms.is_empty() || metadata.input_forms.contains(&state.form))
        && !metadata
            .exclude_input_ctypes
            .iter()
            .any(|ctype| state.conjugation_type == *ctype)
}

pub(super) enum Transition {
    Core,
    Attach(Vec<String>),
    Support(String),
    Insert(String),
    Boundary,
    Stop,
}

pub(super) fn declared_output(previous: &MorphologyChain, atom: &mut MorphologyChain, kind: &str) {
    let morph = config::current();
    let Some(rule) = morph.rule_metadata(kind) else {
        return;
    };
    if rule.preserve_state {
        atom.final_state = previous.final_state.clone();
    }
    if let Some(form) = &rule.output_form {
        atom.final_state.form = form.clone();
    }
}

/// 动词循环类执行器：只接受动词范畴内的有限转移，词性转换交给其他执行器。

pub(super) fn operator(
    chain: &MorphologyChain,
    atom: &MorphologyChain,
    kind: String,
    token: &ProviderToken,
) -> MorphologyOperator {
    let morph = config::current();
    let metadata = morph.rule_metadata(&kind);
    let label = feature_label(&kind);
    let mut operator = MorphologyOperator {
        operator_id: format!("morphology:{}:{kind}", atom.anchor_morpheme),
        source_morpheme_range: atom.morpheme_range,
        char_range: atom.char_range,
        input_state: chain.surface_form.clone(),
        output_state: format!("{}{}", chain.surface_form, atom.surface_form),
        state_before: chain.final_state.clone(),
        state_after: atom.final_state.clone(),
        normalized_form: morph.display_form(&kind, &atom.surface_form, token),
        concept_id: morph
            .concept(&kind, token)
            .map(str::to_owned)
            .unwrap_or_else(|| feature_concept(&kind)),
        confidence: 1.0,
        evidence: atom.evidence.clone(),
        candidates: morph
            .definition(&kind)
            .map_or_else(Vec::new, |entry| entry.candidates.clone()),
        description: format!("{label}：{}", atom.surface_form),
        label,
        kind,
        stage: metadata.map_or_else(String::new, |m| m.stage.clone()),
        executor: metadata.map_or_else(String::new, |m| m.executor.clone()),
        rule_group: metadata.map_or_else(String::new, |m| m.rule_group.clone()),
        input_category: metadata.map_or_else(String::new, |m| m.input_label.clone()),
        output_category: metadata.map_or_else(String::new, |m| m.output_category.clone()),
        terminal_mode: metadata.map_or_else(String::new, |m| m.terminal_mode.clone()),
        order_rank: metadata.map_or(0, |m| m.order_rank),
        connection: None,
        resolution_kind: None,
        resolved_sense_id: None,
        sense_scores: Vec::new(),
    };
    ClassicalConjugationExecutor::project_composition(chain, &mut operator);
    operator
}


pub(super) fn set_field(token: &mut ProviderToken, index: usize, value: &str) {
    if let Some(field) = token.fields.get_mut(index) {
        field.value = Some(value.to_owned());
    }
}
