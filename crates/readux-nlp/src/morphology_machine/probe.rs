//! 面向 L9 构式的 L4 活用探测与接续复用模块。

use super::executors::{apply_rule_executor, transition, AuxiliaryVerbExecutor};
use super::insertion::{merge, suffix_sequence};
use super::state::{operator, state, Transition};
use crate::{
    linguistic_context::Context,
    model::{MorphemeToken, ProviderToken},
    morphology::{ConnectionForm, MorphologyArtifact, MorphologyChain, MorphologyRole, MorphologyState},
    morphology_config::{self as config, field},
};

#[derive(Debug, Clone)]
pub(crate) struct ProbedInflectionStep {
    pub(crate) operator_id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) char_range: [usize; 2],
    pub(crate) morpheme_indices: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct ProbedInflectionResult {
    pub(crate) steps: Vec<ProbedInflectionStep>,
    pub(crate) final_state: MorphologyState,
    pub(crate) anchor_cform: String,
    pub(crate) tail_char_range: Option<[usize; 2]>,
    pub(crate) tail_morpheme_indices: Vec<usize>,
}

fn is_boundary_stop_op(kind: &str, accept_ops: &[String]) -> bool {
    if accept_ops.iter().any(|k| k == kind) {
        return false;
    }
    matches!(
        kind,
        "ga_connection"
            | "node_connection"
            | "kara_connection"
            | "kedo_connection"
            | "keredomo_connection"
            | "noni_connection"
            | "tsutsu_connection"
            | "volitional_to_connection"
            | "exemplification"
            | "nominal_change_ni"
            | "adverb_to"
            | "adverb_suru"
            | "adverb_to_suru"
    )
}

fn op_allowed(
    kind: &str,
    stop_at_boundary: bool,
    accept_ops: &[String],
    exclude_ops: &[String],
) -> bool {
    if exclude_ops.iter().any(|k| k == kind) {
        return false;
    }
    if !accept_ops.is_empty() && !accept_ops.iter().any(|k| k == kind) {
        return false;
    }
    if stop_at_boundary && is_boundary_stop_op(kind, accept_ops) {
        return false;
    }
    true
}

fn seed_state_for_pos(pos: &str, anchor_token: &ProviderToken) -> MorphologyState {
    let base = state(anchor_token);
    match pos {
        "na_adj" => MorphologyState {
            category: "形状詞".into(),
            form: ConnectionForm::Stem,
            conjugation_type: String::new(),
            conjugation_form: "語幹-一般".into(),
            entity_class: "ナ形容词判断类".into(),
        },
        "i_adj" => MorphologyState {
            category: "形容詞".into(),
            form: if base.category == "形容詞" {
                base.form
            } else {
                ConnectionForm::Terminal
            },
            conjugation_type: base.conjugation_type,
            conjugation_form: base.conjugation_form,
            entity_class: "イ形容词转换类".into(),
        },
        "verb" => MorphologyState {
            category: "動詞".into(),
            form: if base.category == "動詞" {
                base.form
            } else {
                ConnectionForm::Terminal
            },
            conjugation_type: base.conjugation_type,
            conjugation_form: base.conjugation_form,
            entity_class: "动词循环类".into(),
        },
        _ => MorphologyState {
            category: "名詞".into(),
            form: ConnectionForm::Stem,
            conjugation_type: String::new(),
            conjugation_form: String::new(),
            entity_class: String::new(),
        },
    }
}

fn chain_matches_pos_at_anchor(
    chain: &MorphologyChain,
    anchor_m: usize,
    anchor_token: &ProviderToken,
    pos: &str,
) -> bool {
    let st = state(anchor_token);
    let anchor_op_cat = chain
        .operators
        .iter()
        .rev()
        .find(|op| {
            !config::is_inflection(&op.kind)
                && op.source_morpheme_range[0] <= anchor_m
                && anchor_m < op.source_morpheme_range[1]
        })
        .map(|op| (op.kind.as_str(), op.state_after.category.as_str()));

    match pos {
        "na_adj" => {
            st.category == "形状詞"
                || matches!(
                    anchor_op_cat,
                    Some((_, "形状詞")) | Some(("hazu_modality", _))
                )
        }
        "i_adj" => {
            st.category == "形容詞" || matches!(anchor_op_cat, Some((_, "形容詞")))
        }
        "verb" => {
            st.category == "動詞" || matches!(anchor_op_cat, Some((_, "動詞")))
        }
        "noun" => {
            st.category == "名詞" || matches!(anchor_op_cat, Some((_, "名詞")))
        }
        _ => false,
    }
}

fn make_atom(index: usize, token: &ProviderToken) -> MorphologyChain {
    MorphologyChain {
        adverb_capabilities: crate::adverb::for_token(token),
        chain_id: format!("probe:m{index}"),
        anchor_morpheme: index,
        anchor_range: token.char_range,
        morpheme_range: [index, index + 1],
        char_range: token.char_range,
        role: if field(token, 0) == "助動詞" {
            MorphologyRole::Functional
        } else {
            MorphologyRole::Lexical
        },
        base_lexeme: token.surface.clone(),
        surface_form: token.surface.clone(),
        dictionary_form: token.surface.clone(),
        lemma_form: token.surface.clone(),
        lookup_form: token.surface.clone(),
        display_form: token.surface.clone(),
        parent_chain_id: None,
        source_ranges: vec![token.char_range],
        operators: Vec::new(),
        connection_forms: Vec::new(),
        evidence: Vec::new(),
        morpheme_indices: vec![index],
        final_state: state(token),
        core_morpheme_indices: vec![index],
        query_forms: Vec::new(),
        source_evidence: Vec::new(),
        status: "resolved".into(),
        terminal: false,
    }
}

fn collect_from_existing_chains(
    morphology: &MorphologyArtifact,
    anchor_m: usize,
    anchor_token: &ProviderToken,
    pos: &str,
    stop_at_boundary: bool,
    accept_ops: &[String],
    exclude_ops: &[String],
) -> Option<ProbedInflectionResult> {
    let start_chain = morphology.chains.iter().find(|c| {
        c.morpheme_indices.contains(&anchor_m)
            && chain_matches_pos_at_anchor(c, anchor_m, anchor_token, pos)
    })?;

    let mut collected_ops = Vec::new();
    for op in &start_chain.operators {
        if config::is_inflection(&op.kind) || op.source_morpheme_range[0] <= anchor_m {
            continue;
        }
        collected_ops.push(op);
    }

    let mut cur_id = start_chain.chain_id.as_str();
    let mut visited = vec![cur_id.to_string()];
    while let Some(child) = morphology.chains.iter().find(|c| {
        c.parent_chain_id.as_deref() == Some(cur_id)
            && c.anchor_morpheme > anchor_m
            && !visited.iter().any(|v| v == &c.chain_id)
    }) {
        visited.push(child.chain_id.clone());
        for op in &child.operators {
            if config::is_inflection(&op.kind) {
                continue;
            }
            collected_ops.push(op);
        }
        cur_id = child.chain_id.as_str();
    }

    let mut steps = Vec::new();
    let mut final_state = start_chain
        .operators
        .iter()
        .rev()
        .find(|op| op.source_morpheme_range[0] <= anchor_m && anchor_m < op.source_morpheme_range[1])
        .map(|op| op.state_after.clone())
        .unwrap_or_else(|| seed_state_for_pos(pos, anchor_token));

    for (idx, op) in collected_ops.iter().enumerate() {
        if !op_allowed(&op.kind, stop_at_boundary, accept_ops, exclude_ops) {
            break;
        }
        if stop_at_boundary && op.kind == "nominalization" {
            let has_copula_after = collected_ops.get(idx + 1).is_some_and(|next_op| {
                matches!(
                    next_op.kind.as_str(),
                    "copula" | "copula_past" | "politeness_desu"
                )
            });
            if !has_copula_after {
                break;
            }
        }
        let ms: Vec<usize> = (op.source_morpheme_range[0]..op.source_morpheme_range[1]).collect();
        steps.push(ProbedInflectionStep {
            operator_id: op.operator_id.clone(),
            kind: op.kind.clone(),
            label: op.label.clone(),
            char_range: op.char_range,
            morpheme_indices: ms,
        });
        final_state = op.state_after.clone();
    }

    // 剔除悬空 insertion（无后续延续算子）
    while steps
        .last()
        .is_some_and(|s| s.kind == "insertion")
    {
        steps.pop();
    }

    let tail_char_range = if steps.is_empty() {
        None
    } else {
        Some([steps.first()?.char_range[0], steps.last()?.char_range[1]])
    };
    let mut tail_morpheme_indices: Vec<usize> = steps
        .iter()
        .flat_map(|s| s.morpheme_indices.iter().copied())
        .collect();
    tail_morpheme_indices.sort_unstable();
    tail_morpheme_indices.dedup();

    Some(ProbedInflectionResult {
        steps,
        final_state,
        anchor_cform: field(anchor_token, 5).to_string(),
        tail_char_range,
        tail_morpheme_indices,
    })
}

#[allow(clippy::too_many_arguments)]
fn simulate_from_pos(
    source: &[ProviderToken],
    morphemes: &[MorphemeToken],
    anchor_src_idx: usize,
    pos: &str,
    stop_at_boundary: bool,
    accept_ops: &[String],
    exclude_ops: &[String],
) -> ProbedInflectionResult {
    let anchor_token = &source[anchor_src_idx];
    let context = Context::with_morphemes(&[], morphemes);
    let mut cur_chain = make_atom(anchor_src_idx, anchor_token);
    cur_chain.final_state = seed_state_for_pos(pos, anchor_token);

    let mut steps: Vec<ProbedInflectionStep> = Vec::new();
    let mut diagnostics = Vec::new();
    let mut idx = anchor_src_idx + 1;
    let mut support_depth = 0usize;

    while idx < source.len() {
        let current = &source[idx];
        if cur_chain.char_range[1] != current.char_range[0]
            || cur_chain.morpheme_range[1] != idx
        {
            break;
        }
        let mut atom = make_atom(idx, current);
        let sequence = suffix_sequence(&cur_chain, idx, source, &context);
        let mut step_token_len = 1usize;
        if let Some(rule) = sequence {
            step_token_len = rule.tokens.len();
            for offset in 1..step_token_len {
                if let Some(tok) = source.get(idx + offset) {
                    merge(&mut atom, make_atom(idx + offset, tok), false);
                }
            }
            atom.operators.clear();
        }
        let rule_token = sequence.map_or(current, |rule| &source[idx + rule.head]);

        let local_step = sequence.map_or_else(
            || {
                let step = transition(&cur_chain, current, &context, source);
                // UniDic 对体言性构式词干（如「せい」「こと」）后的「ではない」常将「で」标作格助词，
                // 仅当后续紧邻焦点助词+否定/存在谓语时，按 na_adj 判断连用「copula_de」继续接续。
                if matches!(step, Transition::Boundary | Transition::Stop)
                    && cur_chain.final_state.category == "形状詞"
                    && cur_chain.final_state.form == ConnectionForm::Stem
                    && current.surface == "で"
                    && field(current, 0) == "助詞"
                    && source.get(idx + 1).is_some_and(|nt| {
                        current.char_range[1] == nt.char_range[0]
                            && matches!(nt.surface.as_str(), "は" | "も" | "さえ" | "こそ")
                            && source.get(idx + 2).is_some_and(|after| {
                                nt.char_range[1] == after.char_range[0]
                                    && matches!(after.surface.as_str(), "ない" | "なかっ" | "なく" | "ある" | "あり" | "いる")
                            })
                    })
                {
                    Transition::Attach(vec!["copula_de".into()])
                } else {
                    step
                }
            },
            |rule| {
                if config::definition(&rule.kind).is_some_and(|d| d.support.is_some()) {
                    Transition::Support(rule.kind.as_str())
                } else {
                    Transition::Attach(vec![rule.kind.clone()])
                }
            },
        );

        match local_step {
            Transition::Attach(mut kinds) => {
                if kinds.is_empty() {
                    kinds.push("auxiliary".into());
                }
                if kinds
                    .iter()
                    .any(|k| !op_allowed(k, stop_at_boundary, accept_ops, exclude_ops))
                {
                    break;
                }
                // 名词化「の/ん」仅在后续可构成「なのだ/なんだ」时纳入构式尾部
                if stop_at_boundary && kinds.iter().any(|k| k == "nominalization") {
                    let next_after = source.get(idx + step_token_len);
                    let followed_by_cop = next_after.is_some_and(|nt| {
                        current.char_range[1] == nt.char_range[0]
                            && matches!(field(nt, 4), "助動詞-ダ" | "助動詞-デス")
                            && !matches!(nt.surface.as_str(), "で" | "なら" | "な" | "に")
                    });
                    if !followed_by_cop {
                        break;
                    }
                }
                let mut rule_input = cur_chain.clone();
                for kind in kinds {
                    apply_rule_executor(
                        &rule_input,
                        &mut atom,
                        &kind,
                        rule_token,
                        &mut diagnostics,
                        idx,
                    );
                    let op = operator(&rule_input, &atom, kind.clone(), rule_token);
                    let ms: Vec<usize> =
                        (op.source_morpheme_range[0]..op.source_morpheme_range[1]).collect();
                    steps.push(ProbedInflectionStep {
                        operator_id: op.operator_id.clone(),
                        kind: op.kind.clone(),
                        label: op.label.clone(),
                        char_range: op.char_range,
                        morpheme_indices: ms,
                    });
                    cur_chain.operators.push(op);
                    rule_input.final_state = atom.final_state.clone();
                }
                merge(&mut cur_chain, atom, false);
                idx += step_token_len;
            }
            Transition::Support(kind) => {
                if !op_allowed(kind, stop_at_boundary, accept_ops, exclude_ops) {
                    break;
                }
                AuxiliaryVerbExecutor::apply(
                    &cur_chain,
                    &mut atom,
                    kind,
                    source,
                    idx,
                    support_depth,
                    &mut diagnostics,
                );
                let op = operator(&cur_chain, &atom, kind.into(), current);
                let ms: Vec<usize> =
                    (op.source_morpheme_range[0]..op.source_morpheme_range[1]).collect();
                steps.push(ProbedInflectionStep {
                    operator_id: op.operator_id.clone(),
                    kind: op.kind.clone(),
                    label: op.label.clone(),
                    char_range: op.char_range,
                    morpheme_indices: ms,
                });
                atom.operators.push(op);
                cur_chain = atom;
                support_depth += 1;
                idx += step_token_len;
            }
            Transition::Insert(_) => {
                if !op_allowed("insertion", stop_at_boundary, accept_ops, exclude_ops) {
                    break;
                }
                apply_rule_executor(
                    &cur_chain,
                    &mut atom,
                    "insertion",
                    current,
                    &mut diagnostics,
                    idx,
                );
                let op = operator(&cur_chain, &atom, "insertion".into(), current);
                let ms: Vec<usize> =
                    (op.source_morpheme_range[0]..op.source_morpheme_range[1]).collect();
                steps.push(ProbedInflectionStep {
                    operator_id: op.operator_id.clone(),
                    kind: op.kind.clone(),
                    label: op.label.clone(),
                    char_range: op.char_range,
                    morpheme_indices: ms,
                });
                cur_chain.operators.push(op);
                merge(&mut cur_chain, atom, false);
                idx += step_token_len;
            }
            Transition::Core | Transition::Boundary | Transition::Stop => break,
        }
    }

    while steps.last().is_some_and(|s| s.kind == "insertion") {
        steps.pop();
    }

    let tail_char_range = if steps.is_empty() {
        None
    } else {
        Some([steps.first().unwrap().char_range[0], steps.last().unwrap().char_range[1]])
    };
    let mut tail_morpheme_indices: Vec<usize> = steps
        .iter()
        .flat_map(|s| s.morpheme_indices.iter().copied())
        .collect();
    tail_morpheme_indices.sort_unstable();
    tail_morpheme_indices.dedup();

    ProbedInflectionResult {
        steps,
        final_state: cur_chain.final_state,
        anchor_cform: field(anchor_token, 5).to_string(),
        tail_char_range,
        tail_morpheme_indices,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_construction_inflection(
    source: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    anchor_m: usize,
    pos: &str,
    stop_at_boundary: bool,
    accept_ops: &[String],
    exclude_ops: &[String],
) -> Option<ProbedInflectionResult> {
    let target_range = morphemes.get(anchor_m)?.char_range;
    let anchor_src_idx = source
        .get(anchor_m)
        .filter(|t| t.char_range == target_range)
        .map(|t| t.index)
        .or_else(|| source.iter().position(|t| t.char_range == target_range))?;
    let anchor_token = source.get(anchor_src_idx)?;

    if let Some(existing) = collect_from_existing_chains(
        morphology,
        anchor_m,
        anchor_token,
        pos,
        stop_at_boundary,
        accept_ops,
        exclude_ops,
    ) {
        return Some(existing);
    }

    Some(simulate_from_pos(
        source,
        morphemes,
        anchor_src_idx,
        pos,
        stop_at_boundary,
        accept_ops,
        exclude_ops,
    ))
}
