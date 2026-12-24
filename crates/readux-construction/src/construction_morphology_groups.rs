//! L9 子域 C：连续活用整行分组与整体解释引擎（包含而非替代 L4）。
//!
//! 基于编译后的声明式算子序列规则（`e1_morphology_groups.json`），在每条 L4 `MorphologyChain`
//! 的算子序列上提取具有整体语法/语用意义的连续区间，产出 `MorphologyGroupExplanation`。
//! 所有命中的 L4 算子仅记录于 `encloses_operator_ids`，绝不写入 `shadowed_l4_operator_ids`。

use crate::{
    construction::{
        inflection::build_profile_from_l4_slice, ConstructionInflectionSpec,
        MorphologyGroupBranchSpec, MorphologyGroupExplanation, MorphologyGroupRuleSpec,
        MorphologyGroupStepSpec,
    },
    model::{MorphemeToken, ProviderToken},
    morphology::{MorphologyArtifact, MorphologyChain, MorphologyOperator},
    phrase::AnalysisStatus,
};
use std::collections::HashSet;

struct GroupCandidate {
    rule_idx: usize,
    priority: i32,
    start_op: usize,
    end_op: usize, // exclusive
    core_ops_count: usize,
    matched_count: usize,
}

fn is_group_boundary_stop(kind: &str, accept_ops: &[String]) -> bool {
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

fn extend_group_ops(
    chain: &MorphologyChain,
    start_op: usize,
    base_end_op: usize,
    inf_spec: &ConstructionInflectionSpec,
    shadowed: &HashSet<String>,
) -> usize {
    let mut end_op = base_end_op;
    while end_op < chain.operators.len() {
        let op = &chain.operators[end_op];
        if shadowed.contains(&op.operator_id) {
            break;
        }
        if inf_spec.exclude_ops.iter().any(|k| k == &op.kind) {
            break;
        }
        if !inf_spec.accept_ops.is_empty() && !inf_spec.accept_ops.iter().any(|k| k == &op.kind) {
            break;
        }
        if is_group_boundary_stop(&op.kind, &inf_spec.accept_ops) {
            break;
        }
        if op.kind == "nominalization" {
            let has_cop = chain.operators.get(end_op + 1).is_some_and(|next_op| {
                matches!(
                    next_op.kind.as_str(),
                    "copula" | "copula_past" | "politeness_desu"
                )
            });
            if !has_cop {
                break;
            }
        }
        end_op += 1;
    }
    while end_op > base_end_op
        && chain
            .operators
            .get(end_op - 1)
            .is_some_and(|op| op.kind == "insertion")
    {
        end_op -= 1;
    }
    let _ = start_op;
    end_op
}

/// 在全量 L4 活用链上运行声明式算子序列匹配，产出无重叠的连续活用整行分组列表。
pub(crate) fn build_morphology_groups(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    rules: &[MorphologyGroupRuleSpec],
    shadowed_l4_operator_ids: &HashSet<String>,
) -> Vec<MorphologyGroupExplanation> {
    if rules.is_empty() || morphology.chains.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<MorphologyGroupExplanation> = Vec::new();

    for chain in &morphology.chains {
        if chain.operators.is_empty() {
            continue;
        }
        let mut candidates: Vec<GroupCandidate> = Vec::new();
        for (rule_idx, rule) in rules.iter().enumerate() {
            if !rule.require_chain_pos.is_empty() {
                let chain_pos = morphemes
                    .get(chain.anchor_morpheme)
                    .and_then(|m| m.pos[0].as_deref())
                    .unwrap_or("");
                if !rule.require_chain_pos.iter().any(|p| p == chain_pos) {
                    continue;
                }
            }
            for start_op in 0..chain.operators.len() {
                if let Some((end_op, matched_count)) =
                    match_rule_at(chain, start_op, rule, &chars, shadowed_l4_operator_ids)
                {
                    if let Some(inf_spec) = &rule.inflection {
                        let ext_end =
                            extend_group_ops(chain, start_op, end_op, inf_spec, shadowed_l4_operator_ids);
                        if ext_end > end_op {
                            candidates.push(GroupCandidate {
                                rule_idx,
                                priority: rule.priority,
                                start_op,
                                end_op: ext_end,
                                core_ops_count: end_op - start_op,
                                matched_count: matched_count + (ext_end - end_op),
                            });
                        }
                    }
                    candidates.push(GroupCandidate {
                        rule_idx,
                        priority: rule.priority,
                        start_op,
                        end_op,
                        core_ops_count: end_op - start_op,
                        matched_count,
                    });
                }
            }
        }

        // 同链内冲突消解：优先级高 > 覆盖算子多 > 起始靠前
        candidates.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| b.matched_count.cmp(&a.matched_count))
                .then_with(|| a.start_op.cmp(&b.start_op))
        });

        let mut used_ops: Vec<bool> = vec![false; chain.operators.len()];
        for cand in candidates {
            if (cand.start_op..cand.end_op).any(|i| used_ops[i]) {
                continue;
            }
            for i in cand.start_op..cand.end_op {
                used_ops[i] = true;
            }
            let rule = &rules[cand.rule_idx];
            let slice_ops = &chain.operators[cand.start_op..cand.end_op];
            let encloses_operator_ids: Vec<String> =
                slice_ops.iter().map(|op| op.operator_id.clone()).collect();
            let char_start = slice_ops.iter().map(|op| op.char_range[0]).min().unwrap_or(0);
            let char_end = slice_ops.iter().map(|op| op.char_range[1]).max().unwrap_or(char_start);
            let surface: String = chars[char_start.min(chars.len())..char_end.min(chars.len())]
                .iter()
                .collect();

            let mut morpheme_indices: Vec<usize> = Vec::new();
            for op in slice_ops {
                let [ms, me] = op.source_morpheme_range;
                for m in ms..me {
                    if !morpheme_indices.contains(&m) {
                        morpheme_indices.push(m);
                    }
                }
            }
            morpheme_indices.sort_unstable();

            let last_op = slice_ops.last();
            let last_op_kind = last_op.map(|o| o.kind.as_str()).unwrap_or("");
            let last_m = morpheme_indices.last().copied();
            let last_cform = last_m
                .and_then(|m| source_tokens.get(m))
                .and_then(|t| t.fields.get(5))
                .and_then(|f| f.value.as_deref())
                .unwrap_or("");
            let is_sentence_final = last_m.is_some_and(|m| is_at_sentence_end(morphemes, m));

            let mut row_label = rule.row_label.clone();
            let mut entry_id = rule.entry_id.clone();
            let mut resolved_sense_id = rule.default_sense_id.clone();
            for branch in &rule.sense_branches {
                if branch_matches(branch, last_op_kind, last_cform, is_sentence_final) {
                    if let Some(rl) = &branch.row_label {
                        row_label = rl.clone();
                    }
                    if let Some(eid) = &branch.entry_id {
                        entry_id = eid.clone();
                    }
                    if branch.sense_id.is_some() {
                        resolved_sense_id = branch.sense_id.clone();
                    }
                    break;
                }
            }

            let first_m = slice_ops
                .first()
                .map(|op| op.source_morpheme_range[0])
                .or_else(|| morpheme_indices.first().copied());
            let anchor_cform = first_m
                .and_then(|m| source_tokens.get(m))
                .and_then(|t| t.fields.get(5))
                .and_then(|f| f.value.as_deref())
                .unwrap_or("");
            let slice_refs: Vec<&MorphologyOperator> = slice_ops.iter().collect();
            let inflection = rule.inflection.as_ref().and_then(|inf_spec| {
                build_profile_from_l4_slice(
                    &chars,
                    inf_spec,
                    cand.core_ops_count,
                    &slice_refs,
                    anchor_cform,
                    &surface,
                )
            });

            if rule.inflection.is_some() && inflection.is_none() {
                continue;
            }

            let (candidates, resolution_kind, sense_scores) =
                if let Some(pool) = rule.disambiguation_pool.as_ref() {
                    let cands = pool.candidates(&mut resolved_sense_id);
                    let scores = pool.unscored_visible_scores(resolved_sense_id.as_deref());
                    (
                        cands,
                        crate::disambiguation::SenseResolutionKind::UnscoredAmbiguous,
                        scores,
                    )
                } else {
                    let kind = if resolved_sense_id.is_some() && !rule.sense_branches.is_empty() {
                        crate::disambiguation::SenseResolutionKind::RuleDeterministic
                    } else {
                        crate::disambiguation::SenseResolutionKind::Monosemous
                    };
                    (Vec::new(), kind, Vec::new())
                };
            out.push(MorphologyGroupExplanation {
                id: format!("mgrp:{}:{}:{}", chain.chain_id, cand.start_op, cand.end_op),
                rule_id: rule.id.clone(),
                chain_id: chain.chain_id.clone(),
                encloses_operator_ids,
                char_range: [char_start, char_end],
                morpheme_indices,
                surface,
                entry_id,
                group_kind: rule.group_kind.clone(),
                row_label,
                status: if candidates.is_empty() { AnalysisStatus::Observed } else { AnalysisStatus::Candidate },
                resolved_sense_id,
                candidate_sense_ids: candidates,
                resolution_kind,
                confidence: None,
                sense_scores,
                inflection,
                evidence: vec![format!(
                    "mgroup_seq:{}",
                    slice_ops
                        .iter()
                        .map(|o| o.kind.as_str())
                        .collect::<Vec<_>>()
                        .join("+")
                )],
            });
        }
    }

    out.sort_by_key(|g| (g.char_range[0], g.char_range[1]));
    out
}

fn is_at_sentence_end(morphemes: &[MorphemeToken], last_m: usize) -> bool {
    let mut cursor = last_m + 1;
    while let Some(tok) = morphemes.get(cursor) {
        let pos0 = tok.pos[0].as_deref().unwrap_or("");
        let surf = tok.surface.as_str();
        if pos0 == "助詞" && matches!(surf, "よ" | "ね" | "ねえ" | "ねぇ" | "さ" | "な" | "わ" | "ぞ" | "ぜ" | "か" | "かな") {
            cursor += 1;
            continue;
        }
        return matches!(surf, "。" | "！" | "？" | "!" | "?" | "」" | "』" | "）" | ")");
    }
    true
}

fn branch_matches(
    branch: &MorphologyGroupBranchSpec,
    last_op_kind: &str,
    last_cform: &str,
    is_sentence_final: bool,
) -> bool {
    if !branch.last_op_kinds.is_empty() && !branch.last_op_kinds.iter().any(|k| k == last_op_kind) {
        return false;
    }
    if !branch.last_cforms.is_empty()
        && !branch.last_cforms.iter().any(|cf| last_cform.starts_with(cf.as_str()))
    {
        return false;
    }
    if let Some(req_sf) = branch.sentence_final {
        if req_sf != is_sentence_final {
            return false;
        }
    }
    true
}

fn match_rule_at(
    chain: &MorphologyChain,
    start_op: usize,
    rule: &MorphologyGroupRuleSpec,
    chars: &[char],
    shadowed: &HashSet<String>,
) -> Option<(usize, usize)> {
    let mut op_idx = start_op;
    let mut matched_count = 0usize;
    let mut matched_first = false;

    for step in &rule.sequence {
        if op_idx < chain.operators.len() {
            let op = &chain.operators[op_idx];
            if !shadowed.contains(&op.operator_id) && op_matches_step(op, step, chars) {
                op_idx += 1;
                matched_count += 1;
                matched_first = true;
                continue;
            }
        }
        if step.optional {
            // 若尚未匹配任何算子且首个可选步失败，允许跳过但起点仍须至少命中首个非跳过算子
            continue;
        }
        return None;
    }

    if !matched_first || matched_count < rule.min_matched_ops || op_idx <= start_op {
        return None;
    }
    Some((op_idx, matched_count))
}

fn op_matches_step(
    op: &MorphologyOperator,
    step: &MorphologyGroupStepSpec,
    chars: &[char],
) -> bool {
    if !step.kinds.is_empty() && !step.kinds.iter().any(|k| k == &op.kind) {
        return false;
    }
    if !step.concept_ids.is_empty() && !step.concept_ids.iter().any(|c| c == &op.concept_id) {
        return false;
    }
    if !step.normalized_forms.is_empty() {
        let nf = op.normalized_form.as_deref().unwrap_or("");
        if !step.normalized_forms.iter().any(|f| f == nf) {
            return false;
        }
    }
    if !step.surfaces.is_empty() {
        let s = op.char_range[0].min(chars.len());
        let e = op.char_range[1].min(chars.len());
        let surf: String = chars[s..e].iter().collect();
        if !step.surfaces.iter().any(|f| f == &surf) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morphology::{MorphologyRole, MorphologyState};

    fn make_op(id: &str, kind: &str, m_range: [usize; 2], c_range: [usize; 2]) -> MorphologyOperator {
        MorphologyOperator {
            operator_id: id.into(),
            kind: kind.into(),
            source_morpheme_range: m_range,
            char_range: c_range,
            output_state: String::new(),
            input_state: String::new(),
            concept_id: kind.into(),
            confidence: 1.0,
            evidence: vec![],
            candidates: vec![],
            label: kind.into(),
            description: String::new(),
            state_before: MorphologyState::default(),
            state_after: MorphologyState::default(),
            normalized_form: None,
            stage: String::new(),
            executor: String::new(),
            rule_group: String::new(),
            input_category: String::new(),
            output_category: String::new(),
            terminal_mode: String::new(),
            order_rank: 0,
            connection: None,
            resolution_kind: None,
            resolved_sense_id: None,
            sense_scores: Vec::new(),
        }
    }

    #[test]
    fn matches_causative_passive_teiru_without_shadowing_l4() {
        let text = "書かせられている";
        let chain = MorphologyChain {
            adverb_capabilities: None,
            chain_id: "c0".into(),
            anchor_morpheme: 0,
            anchor_range: [0, 2],
            morpheme_range: [0, 5],
            char_range: [0, 8],
            role: MorphologyRole::Lexical,
            base_lexeme: "書く".into(),
            surface_form: text.into(),
            dictionary_form: "書く".into(),
            lemma_form: "書く".into(),
            lookup_form: "書く".into(),
            display_form: "書く".into(),
            parent_chain_id: None,
            source_ranges: vec![[0, 8]],
            operators: vec![
                make_op("c0:op1", "causative", [1, 2], [2, 4]),
                make_op("c0:op2", "passive_potential", [2, 3], [4, 6]),
                make_op("c0:op3", "te_connection", [3, 4], [6, 7]),
                make_op("c0:op4", "te_iru", [4, 5], [7, 8]),
            ],
            connection_forms: vec![],
            evidence: vec![],
            morpheme_indices: vec![0, 1, 2, 3, 4],
            final_state: MorphologyState::default(),
            core_morpheme_indices: vec![0],
            query_forms: vec![],
            source_evidence: vec![],
            status: "observed".into(),
            terminal: true,
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![chain],
            occurrences: vec![],
            diagnostics: vec![],
        };
        let rules = vec![MorphologyGroupRuleSpec {
            id: "e1.causative_passive_teiru".into(),
            disambiguation_pool: None,
            entry_id: "mgroup.causative_passive_teiru".into(),
            group_kind: "voice_compound".into(),
            row_label: "使役被动持续".into(),
            priority: 150,
            min_matched_ops: 3,
            require_chain_pos: vec![],
            default_sense_id: None,
            sense_branches: vec![],
            inflection: None,
            sequence: vec![
                MorphologyGroupStepSpec { kinds: vec!["causative".into()], concept_ids: vec![], surfaces: vec![], normalized_forms: vec![], optional: false },
                MorphologyGroupStepSpec { kinds: vec!["passive_potential".into()], concept_ids: vec![], surfaces: vec![], normalized_forms: vec![], optional: false },
                MorphologyGroupStepSpec { kinds: vec!["te_connection".into()], concept_ids: vec![], surfaces: vec![], normalized_forms: vec![], optional: true },
                MorphologyGroupStepSpec { kinds: vec!["te_iru".into()], concept_ids: vec![], surfaces: vec![], normalized_forms: vec![], optional: false },
            ],
        }];

        let groups = build_morphology_groups(text, &[], &[], &morph, &rules, &HashSet::new());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].rule_id, "e1.causative_passive_teiru");
        assert_eq!(
            groups[0].encloses_operator_ids,
            vec!["c0:op1", "c0:op2", "c0:op3", "c0:op4"]
        );
        assert_eq!(groups[0].surface, "せられている");
    }
}
