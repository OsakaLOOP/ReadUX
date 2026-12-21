use crate::{
    construction::*,
    model::MorphemeToken,
    morphology::MorphologyArtifact,
    phrase::AnalysisStatus,
};
pub use readux_nlp::disambiguation::*;
use serde::Deserialize;
use std::collections::HashMap;

mod case;
pub(crate) use case::case_suppression;

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SenseDisplay {
    pub label: String,
    pub gloss: String,
    pub short_label: Option<String>,
    pub refined_role_title: Option<String>,
    pub preserves_l7_label: Option<bool>,
    pub row_label: Option<String>,
    pub clause_relation_kind: Option<ClauseRelationKind>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct DisambiguationPool {
    pub default_tier: DecisionTier,
    pub default_sense_id: String,
    pub candidate_pool: Vec<String>,
    pub hard_branches: Vec<String>,
    pub sense_display_map: std::collections::BTreeMap<String, SenseDisplay>,
}

impl DisambiguationPool {
    pub fn candidates(&self, selected: &mut Option<String>) -> Vec<String> {
        if !selected
            .as_ref()
            .is_some_and(|s| self.candidate_pool.contains(s))
        {
            *selected = Some(self.default_sense_id.clone());
        }
        self.candidate_pool
            .iter()
            .filter(|s| Some(*s) != selected.as_ref())
            .cloned()
            .collect()
    }
}

fn span(indices: &[usize]) -> Option<[usize; 2]> {
    Some([*indices.iter().min()?, *indices.iter().max()? + 1])
}

fn push_decision_point(
    pipeline: &Pipeline<'_>,
    points: &mut Vec<DecisionPoint>,
    ms: &[MorphemeToken],
    pools: &HashMap<&str, &DisambiguationPool>,
    target: DecisionTarget,
    dep: [usize; 2],
    head: Option<[usize; 2]>,
    range: [usize; 2],
    fallback: Option<&str>,
    branch_id: Option<String>,
    routing: DecisionRouting,
) {
    let Some((i, _)) = pipeline.artifact.sentences.iter().enumerate().find(|(_, s)| {
        dep[0] >= s.morpheme_start && dep[1] <= s.morpheme_start + s.tokens.len()
    }) else {
        return;
    };
        let (initial_tier, options) = match &target {
            DecisionTarget::L9Relation {
                entry_id, rule_id, ..
            }
            | DecisionTarget::L9Construction {
                entry_id, rule_id, ..
            }
            | DecisionTarget::L9MorphologyGroup {
                entry_id, rule_id, ..
            } => {
                let Some(pool) = pools.get(rule_id.as_str()) else { return };
                if routing == DecisionRouting::RuleObserved
                    && !pool.candidate_pool.iter().any(|id| Some(id.as_str()) == fallback)
                {
                    return;
                }
                let choices = pool
                    .candidate_pool
                    .iter()
                    .map(|id| {
                        let display = &pool.sense_display_map[id];
                        DecisionOption {
                            option_id: id.clone(),
                            global_slot_key: Some(format!("{entry_id}::{id}")),
                            label: display.label.clone(),
                            gloss: display.gloss.clone(),
                            is_fallback: Some(id.as_str()) == fallback,
                        }
                    })
                    .collect();
                (pool.default_tier, choices)
            }
            DecisionTarget::L4Operator { .. } => (
                DecisionTier::FastLocal,
                VOICE
                    .iter()
                    .map(|&(id, label, gloss)| DecisionOption {
                        option_id: id.into(),
                        global_slot_key: Some(format!("L4.passive_potential::{id}")),
                        label: label.into(),
                        gloss: gloss.into(),
                        is_fallback: false,
                    })
                    .collect(),
            ),
            _ => return,
        };
        points.push(DecisionPoint {
            routing,
            decision_id: String::new(),
            anchor_id: String::new(),
            analysis_sig: String::new(),
            branch_id,
            kind: DecisionKind::SelectSense,
            target,
            initial_tier,
            logical_sentence_idx: i,
            dep_morpheme_range: dep,
            head_morpheme_range: head,
            target_char_range: range,
            head_char_range: head.map(|[a, b]| [ms[a].char_range[0], ms[b - 1].char_range[1]]),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options,
        });
    }

    pub(crate) fn select_construction_senses(
        pipeline: &mut Pipeline<'_>,
        ms: &[MorphemeToken],
        pools: &HashMap<&str, &DisambiguationPool>,
        occ: &mut [ConstructionOccurrence],
        rels: &mut [RelationExplanation],
    ) -> Vec<String> {
        let mut points = Vec::new();
        for o in occ.iter().filter(|o| {
            o.superseded_by_occurrence_id.is_none()
                && (!o.candidate_sense_ids.is_empty() || o.status == AnalysisStatus::Observed)
                && pools.contains_key(o.rule_id.as_str())
        }) {
            let Some(dep) = span(
                &o.constituents
                    .iter()
                    .flat_map(|c| c.morpheme_indices.iter().copied())
                    .collect::<Vec<_>>(),
            )
            .or_else(|| span(&o.morpheme_indices)) else {
                continue;
            };
            let head = o.slots.iter().find_map(|s| span(&s.morpheme_indices));
            push_decision_point(
                pipeline,
                &mut points,
                ms,
                pools,
                DecisionTarget::L9Construction {
                    occurrence_id: o.id.clone(),
                    rule_id: o.rule_id.clone(),
                    entry_id: o.entry_id.clone(),
                },
                dep,
                head,
                o.full_span_range,
                o.resolved_sense_id.as_deref(),
                o.resolved_sense_id.clone(),
                if o.candidate_sense_ids.is_empty() { DecisionRouting::RuleObserved } else { DecisionRouting::RuntimeDisambiguate },
            );
        }

        let range = pipeline.decide_with_revisions(points, &entry_revision);
        let mut split_occ_ids = Vec::new();
        for record in pipeline.artifact.decisions[range].iter().filter(|r| r.applied) {
            let out = record.outcome.as_ref().unwrap();
            let id = &out.selected_option_id;
            let evidence = format!("{}:{id}", out.resolved_by);
            if let DecisionTarget::L9Construction {
                occurrence_id,
                rule_id,
                ..
            } = &record.point.target
            {
                let o = occ.iter_mut().find(|o| &o.id == occurrence_id).unwrap();
                if id == "literal_split" {
                    o.superseded_by_occurrence_id = Some("split:literal".into());
                    o.resolved_sense_id = Some("literal_split".into());
                    o.candidate_sense_ids.clear();
                    o.status = AnalysisStatus::Observed;
                    o.evidence.push(evidence);
                    split_occ_ids.push(occurrence_id.clone());
                } else {
                    let display = &pools[rule_id.as_str()].sense_display_map[id];
                    o.status = AnalysisStatus::Observed;
                    o.resolved_sense_id = Some(id.clone());
                    o.candidate_sense_ids.clear();
                    o.refined_role = Some(display.label.clone());
                    o.clause_relation_kind =
                        display.clause_relation_kind.or(o.clause_relation_kind);
                    o.evidence.push(evidence);
                    for r in rels.iter_mut().filter(|r| {
                        r.related_occurrence_id.as_ref() == Some(occurrence_id)
                            && r.entry_id == o.entry_id
                    }) {
                        r.status = o.status;
                        r.resolved_sense_id = o.resolved_sense_id.clone();
                        r.candidate_sense_ids.clear();
                        r.short_label = display.label.chars().take(4).collect();
                        r.refined_role_title = display.label.clone();
                        r.clause_relation_kind = o.clause_relation_kind;
                    }
                }
            }
        }
        split_occ_ids
    }

    pub(crate) fn select_remaining_senses(
        pipeline: &mut Pipeline<'_>,
        ms: &[MorphemeToken],
        morph: &MorphologyArtifact,
        pools: &HashMap<&str, &DisambiguationPool>,
        rels: &mut [RelationExplanation],
        groups: &mut [MorphologyGroupExplanation],
        internal: &[(String, RelationExplanation)],
    ) {
        let mut points = Vec::new();
        for (r, routing) in rels
            .iter()
            .filter(|r| r.related_occurrence_id.is_none())
            .filter_map(|r| {
                if !r.candidate_sense_ids.is_empty() {
                    Some((r, DecisionRouting::RuntimeDisambiguate))
                } else if r.status == AnalysisStatus::Observed {
                    Some((r, DecisionRouting::RuleObserved))
                } else {
                    None
                }
            })
            .chain(internal.iter().map(|(_, r)| (r, DecisionRouting::ConstructionInternal)))
        {
            let Some(rule_id) = r
                .evidence
                .iter()
                .find_map(|s| s.strip_prefix("rule:"))
                .filter(|id| pools.contains_key(id))
            else {
                continue;
            };
            let Some(dep) = span(&r.source_morpheme_indices)
                .or_else(|| span(&r.representative_morpheme_indices))
            else {
                continue;
            };
            push_decision_point(
                pipeline,
                &mut points,
                ms,
                pools,
                DecisionTarget::L9Relation {
                    relation_id: r.id.clone(),
                    l7_ref_id: r.l7_ref_id.clone(),
                    rule_id: rule_id.into(),
                    entry_id: r.entry_id.clone(),
                },
                dep,
                span(&r.target_morpheme_indices),
                r.representative_range,
                r.resolved_sense_id.as_deref(),
                r.matched_branch_id.clone(),
                routing,
            );
        }
        for g in groups.iter().filter(|g| !g.candidate_sense_ids.is_empty() || g.status == AnalysisStatus::Observed) {
            let Some(dep) = span(&g.morpheme_indices) else {
                continue;
            };
            let head = morph
                .chains
                .iter()
                .find(|c| c.chain_id == g.chain_id)
                .map(|c| [c.anchor_morpheme, c.anchor_morpheme + 1]);
            push_decision_point(
                pipeline,
                &mut points,
                ms,
                pools,
                DecisionTarget::L9MorphologyGroup {
                    group_id: g.id.clone(),
                    chain_id: g.chain_id.clone(),
                    rule_id: g.rule_id.clone(),
                    entry_id: g.entry_id.clone(),
                },
                dep,
                head,
                g.char_range,
                g.resolved_sense_id.as_deref(),
                g.resolved_sense_id.clone(),
                if g.candidate_sense_ids.is_empty() { DecisionRouting::RuleObserved } else { DecisionRouting::RuntimeDisambiguate },
            );
        }
        for c in &morph.chains {
            for op in c
                .operators
                .iter()
                .filter(|op| op.kind == "passive_potential")
            {
                push_decision_point(
                    pipeline,
                    &mut points,
                    ms,
                    pools,
                    DecisionTarget::L4Operator {
                        chain_id: c.chain_id.clone(),
                        operator_id: op.operator_id.clone(),
                    },
                    op.source_morpheme_range,
                    Some([c.anchor_morpheme, c.anchor_morpheme + 1]),
                    op.char_range,
                    None,
                    None,
                    DecisionRouting::RuntimeDisambiguate,
                );
            }
        }
        let range = pipeline.decide_with_revisions(points, &entry_revision);
        for record in pipeline.artifact.decisions[range].iter().filter(|r| r.applied) {
            let out = record.outcome.as_ref().unwrap();
            let id = &out.selected_option_id;
            let evidence = format!("{}:{id}", out.resolved_by);
            match &record.point.target {
                DecisionTarget::L9Relation {
                    relation_id,
                    rule_id,
                    ..
                } => {
                    let r = rels.iter_mut().find(|r| &r.id == relation_id).unwrap();
                    let d = &pools[rule_id.as_str()].sense_display_map[id];
                    r.status = AnalysisStatus::Observed;
                    r.resolved_sense_id = Some(id.clone());
                    r.candidate_sense_ids.clear();
                    r.short_label = d.short_label.clone().unwrap_or_else(|| d.label.clone());
                    r.refined_role_title = d
                        .refined_role_title
                        .clone()
                        .unwrap_or_else(|| d.label.clone());
                    r.preserves_l7_label = d.preserves_l7_label.unwrap_or(false);
                    r.clause_relation_kind = d.clause_relation_kind;
                    r.evidence.push(evidence);
                }
                DecisionTarget::L9MorphologyGroup {
                    group_id, rule_id, ..
                } => {
                    let g = groups.iter_mut().find(|g| &g.id == group_id).unwrap();
                    let d = &pools[rule_id.as_str()].sense_display_map[id];
                    g.status = AnalysisStatus::Observed;
                    g.resolved_sense_id = Some(id.clone());
                    g.candidate_sense_ids.clear();
                    g.row_label = d.row_label.clone().unwrap_or_else(|| d.label.clone());
                    g.evidence.push(evidence);
                }
                _ => {}
            }
        }
    }

    pub fn apply_voice(pipeline: &Pipeline<'_>, morph: &mut MorphologyArtifact) {
        for record in &pipeline.artifact.decisions {
            let DecisionTarget::L4Operator {
                chain_id,
                operator_id,
            } = &record.point.target
            else {
                continue;
            };
            let Some(op) = morph
                .chains
                .iter_mut()
                .find(|c| &c.chain_id == chain_id)
                .and_then(|c| {
                    c.operators
                        .iter_mut()
                        .find(|o| &o.operator_id == operator_id)
                })
            else {
                continue;
            };
            if let Some(out) = record.outcome.as_ref().filter(|_| record.applied) {
                let v = record
                    .point
                    .options
                    .iter()
                    .find(|o| o.option_id == out.selected_option_id)
                    .unwrap();
                op.label = v.label.clone();
                op.description = v.gloss.clone();
                op.confidence = out.confidence;
                op.candidates = vec![v.option_id.clone()];
                op.evidence
                    .push(format!("{}:{}", out.resolved_by, v.option_id));
            } else {
                op.candidates = record
                    .point
                    .options
                    .iter()
                    .map(|v| v.option_id.clone())
                    .collect();
            }
            for hit in morph.occurrences.iter_mut().filter(|h| {
                &h.chain_id == chain_id && h.kind == op.kind && h.operator_ids.contains(operator_id)
            }) {
                hit.candidates = op.candidates.clone();
                hit.status = if record.applied {
                    "observed"
                } else {
                    "candidate"
                }
                .into();
            }
        }
    }
