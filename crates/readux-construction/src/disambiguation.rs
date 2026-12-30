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

    /// 构造无模型评分时的可见义项列表（物理过滤内部 `literal_split`，按编撰默认序保留）。
    pub fn unscored_visible_scores(&self, rule_default: Option<&str>) -> Vec<SenseCandidateScore> {
        self.candidate_pool
            .iter()
            .filter(|sid| sid.as_str() != "literal_split")
            .map(|sid| SenseCandidateScore {
                sense_id: sid.clone(),
                score: None,
                is_rule_default: rule_default == Some(sid.as_str()),
            })
            .collect()
    }

    /// 构造带模型校准原始概率的可见义项列表（物理过滤内部 `literal_split`，不重归一化以诚实保留校准值）。
    pub fn scored_visible_scores(
        &self,
        out: &DecisionOutcome,
        rule_default: Option<&str>,
    ) -> Vec<SenseCandidateScore> {
        self.candidate_pool
            .iter()
            .filter(|sid| sid.as_str() != "literal_split")
            .map(|sid| {
                let score = out
                    .option_scores
                    .iter()
                    .find(|(k, _)| k == sid)
                    .map(|(_, s)| *s);
                SenseCandidateScore {
                    sense_id: sid.clone(),
                    score,
                    is_rule_default: rule_default == Some(sid.as_str()),
                }
            })
            .collect()
    }
}

fn max_visible_score(scores: &[SenseCandidateScore]) -> Option<f32> {
    scores
        .iter()
        .filter_map(|s| s.score)
        .fold(None, |acc, v| Some(acc.map_or(v, |a| a.max(v))))
}

fn voice_sense_scores(out: Option<&DecisionOutcome>) -> Vec<SenseCandidateScore> {
    VOICE
        .iter()
        .map(|&(id, _, _)| SenseCandidateScore {
            sense_id: id.into(),
            score: out.and_then(|o| {
                o.option_scores
                    .iter()
                    .find(|(k, _)| k == id)
                    .map(|(_, s)| *s)
            }),
            is_rule_default: false,
        })
        .collect()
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
        for record in &pipeline.artifact.decisions[range] {
            if record.point.routing != DecisionRouting::RuntimeDisambiguate {
                continue;
            }
            let DecisionTarget::L9Construction {
                occurrence_id,
                rule_id,
                ..
            } = &record.point.target
            else {
                continue;
            };
            let Some(o) = occ.iter_mut().find(|o| &o.id == occurrence_id) else {
                continue;
            };
            let pool = &pools[rule_id.as_str()];
            let rule_default = o.resolved_sense_id.clone();

            if record.applied {
                let out = record.outcome.as_ref().unwrap();
                let id = &out.selected_option_id;
                let evidence = format!("{}:{id}", out.resolved_by);
                if id == "literal_split" {
                    o.superseded_by_occurrence_id = Some("split:literal".into());
                    o.resolved_sense_id = Some("literal_split".into());
                    o.candidate_sense_ids.clear();
                    o.resolution_kind = SenseResolutionKind::ModelHighConfidence;
                    o.confidence = Some(out.confidence);
                    o.sense_scores.clear();
                    o.status = AnalysisStatus::Observed;
                    o.evidence.push(evidence);
                    split_occ_ids.push(occurrence_id.clone());
                } else {
                    let display = &pool.sense_display_map[id];
                    let scores = pool.scored_visible_scores(out, rule_default.as_deref());
                    o.status = AnalysisStatus::Observed;
                    o.resolved_sense_id = Some(id.clone());
                    o.candidate_sense_ids.clear();
                    o.resolution_kind = SenseResolutionKind::ModelHighConfidence;
                    o.confidence = Some(out.confidence);
                    o.sense_scores = scores.clone();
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
                        r.resolution_kind = o.resolution_kind;
                        r.confidence = o.confidence;
                        r.sense_scores = scores.clone();
                        r.short_label = display.label.chars().take(4).collect();
                        r.refined_role_title = display.label.clone();
                        r.clause_relation_kind = o.clause_relation_kind;
                    }
                }
            } else if let Some(out) = record
                .outcome
                .as_ref()
                .filter(|o| !o.option_scores.is_empty())
            {
                // 模型已评分但未达高置信双条件（含 literal_split 竞争未拆分局），无损保留可见校准分布。
                let scores = pool.scored_visible_scores(out, rule_default.as_deref());
                let top_vis = max_visible_score(&scores);
                o.resolution_kind = SenseResolutionKind::ModelAmbiguous;
                o.confidence = top_vis;
                o.sense_scores = scores.clone();
                if o.resolved_sense_id.as_deref() == Some("literal_split") {
                    o.resolved_sense_id = None;
                }
                for r in rels.iter_mut().filter(|r| {
                    r.related_occurrence_id.as_ref() == Some(occurrence_id)
                        && r.entry_id == o.entry_id
                }) {
                    r.resolution_kind = o.resolution_kind;
                    r.confidence = o.confidence;
                    r.sense_scores = scores.clone();
                }
            } else {
                // 未加载模型或该条目未激活受训槽位：保持无伪概率多义态。
                let scores = pool.unscored_visible_scores(rule_default.as_deref());
                o.resolution_kind = SenseResolutionKind::UnscoredAmbiguous;
                o.confidence = None;
                o.sense_scores = scores.clone();
                for r in rels.iter_mut().filter(|r| {
                    r.related_occurrence_id.as_ref() == Some(occurrence_id)
                        && r.entry_id == o.entry_id
                }) {
                    r.resolution_kind = o.resolution_kind;
                    r.confidence = None;
                    r.sense_scores = scores.clone();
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
        for record in &pipeline.artifact.decisions[range] {
            if record.point.routing != DecisionRouting::RuntimeDisambiguate {
                continue;
            }
            match &record.point.target {
                DecisionTarget::L9Relation {
                    relation_id,
                    rule_id,
                    ..
                } => {
                    let Some(r) = rels.iter_mut().find(|r| &r.id == relation_id) else {
                        continue;
                    };
                    let pool = &pools[rule_id.as_str()];
                    let rule_default = r.resolved_sense_id.clone();
                    if record.applied {
                        let out = record.outcome.as_ref().unwrap();
                        let id = &out.selected_option_id;
                        let d = &pool.sense_display_map[id];
                        let evidence = format!("{}:{id}", out.resolved_by);
                        r.status = AnalysisStatus::Observed;
                        r.resolved_sense_id = Some(id.clone());
                        r.candidate_sense_ids.clear();
                        r.resolution_kind = SenseResolutionKind::ModelHighConfidence;
                        r.confidence = Some(out.confidence);
                        r.sense_scores = pool.scored_visible_scores(out, rule_default.as_deref());
                        r.short_label = d.short_label.clone().unwrap_or_else(|| d.label.clone());
                        r.refined_role_title = d
                            .refined_role_title
                            .clone()
                            .unwrap_or_else(|| d.label.clone());
                        r.preserves_l7_label = d.preserves_l7_label.unwrap_or(false);
                        r.clause_relation_kind = d.clause_relation_kind;
                        r.evidence.push(evidence);
                    } else if let Some(out) = record
                        .outcome
                        .as_ref()
                        .filter(|o| !o.option_scores.is_empty())
                    {
                        let scores = pool.scored_visible_scores(out, rule_default.as_deref());
                        r.resolution_kind = SenseResolutionKind::ModelAmbiguous;
                        r.confidence = max_visible_score(&scores);
                        r.sense_scores = scores;
                    } else {
                        r.resolution_kind = SenseResolutionKind::UnscoredAmbiguous;
                        r.confidence = None;
                        r.sense_scores = pool.unscored_visible_scores(rule_default.as_deref());
                    }
                }
                DecisionTarget::L9MorphologyGroup {
                    group_id, rule_id, ..
                } => {
                    let Some(g) = groups.iter_mut().find(|g| &g.id == group_id) else {
                        continue;
                    };
                    let pool = &pools[rule_id.as_str()];
                    let rule_default = g.resolved_sense_id.clone();
                    if record.applied {
                        let out = record.outcome.as_ref().unwrap();
                        let id = &out.selected_option_id;
                        let d = &pool.sense_display_map[id];
                        let evidence = format!("{}:{id}", out.resolved_by);
                        g.status = AnalysisStatus::Observed;
                        g.resolved_sense_id = Some(id.clone());
                        g.candidate_sense_ids.clear();
                        g.resolution_kind = SenseResolutionKind::ModelHighConfidence;
                        g.confidence = Some(out.confidence);
                        g.sense_scores = pool.scored_visible_scores(out, rule_default.as_deref());
                        g.row_label = d.row_label.clone().unwrap_or_else(|| d.label.clone());
                        g.evidence.push(evidence);
                    } else if let Some(out) = record
                        .outcome
                        .as_ref()
                        .filter(|o| !o.option_scores.is_empty())
                    {
                        let scores = pool.scored_visible_scores(out, rule_default.as_deref());
                        g.resolution_kind = SenseResolutionKind::ModelAmbiguous;
                        g.confidence = max_visible_score(&scores);
                        g.sense_scores = scores;
                    } else {
                        g.resolution_kind = SenseResolutionKind::UnscoredAmbiguous;
                        g.confidence = None;
                        g.sense_scores = pool.unscored_visible_scores(rule_default.as_deref());
                    }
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
                op.resolution_kind = Some(SenseResolutionKind::ModelHighConfidence);
                op.resolved_sense_id = Some(v.option_id.clone());
                op.sense_scores = voice_sense_scores(Some(out));
                op.evidence
                    .push(format!("{}:{}", out.resolved_by, v.option_id));
            } else if let Some(out) = record
                .outcome
                .as_ref()
                .filter(|o| !o.option_scores.is_empty())
            {
                let scores = voice_sense_scores(Some(out));
                op.confidence = max_visible_score(&scores).unwrap_or(out.confidence);
                op.candidates = record
                    .point
                    .options
                    .iter()
                    .map(|v| v.option_id.clone())
                    .collect();
                op.resolution_kind = Some(SenseResolutionKind::ModelAmbiguous);
                op.resolved_sense_id = None;
                op.sense_scores = scores;
            } else {
                op.candidates = record
                    .point
                    .options
                    .iter()
                    .map(|v| v.option_id.clone())
                    .collect();
                op.resolution_kind = Some(SenseResolutionKind::UnscoredAmbiguous);
                op.resolved_sense_id = None;
                op.sense_scores = voice_sense_scores(None);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MorphemeToken;
    use crate::morphology::{
        MorphologyArtifact, MorphologyChain, MorphologyOperator, MorphologyRole, MorphologyState,
    };
    use std::collections::BTreeMap;

    struct StubEngine {
        scores: Vec<(String, f32)>,
    }

    impl DisambiguationEngine for StubEngine {
        fn resolve(&mut self, _s: &SentenceInput, points: &[DecisionPoint]) -> Vec<DecisionOutcome> {
            if self.scores.is_empty() {
                return Vec::new();
            }
            points
                .iter()
                .map(|p| {
                    let (selected, confidence) = self
                        .scores
                        .iter()
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .unwrap()
                        .clone();
                    DecisionOutcome {
                        decision_id: p.decision_id.clone(),
                        selected_option_id: selected,
                        confidence,
                        option_scores: self.scores.clone(),
                        resolved_by: "sys1:stub".into(),
                    }
                })
                .collect()
        }
    }

    fn make_sentence_pipeline(engine: &mut dyn DisambiguationEngine) -> (Pipeline<'_>, Vec<MorphemeToken>) {
        let sentence = SentenceInput {
            logical_sentence_idx: 0,
            sentence_text: "ためだ".into(),
            sentence_char_start: 0,
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: vec![],
            next_tokens: vec![],
            morpheme_start: 0,
            tokens: vec![InputToken {
                surface: "ため".into(),
                char_range: [0, 2],
                upos: 0,
                deprel: 0,
                quote_depth: 0,
                lemma: Some("ため".into()),
                reading: Some("タメ".into()),
            }],
            pred_absent: false,
            nested_coordination: false,
        };
        let ms = vec![MorphemeToken {
            id: "m0".into(),
            source_index: 0,
            surface: "ため".into(),
            char_range: [0, 2],
            pos: [Some("名詞".into()), None, None, None],
            lemma: Some("ため".into()),
            reading: Some("タメ".into()),
            query_forms: vec![],
        }];
        (Pipeline::from_l7_snapshot(engine, vec![sentence], vec![]), ms)
    }

    fn tame_pool() -> DisambiguationPool {
        let mut map = BTreeMap::new();
        for (k, lbl) in [
            ("cause", "客观原因"),
            ("purpose", "行为目的"),
            ("literal_split", "非构式拆分"),
        ] {
            map.insert(
                k.into(),
                SenseDisplay {
                    label: lbl.into(),
                    gloss: lbl.into(),
                    short_label: None,
                    refined_role_title: None,
                    preserves_l7_label: None,
                    row_label: None,
                    clause_relation_kind: None,
                },
            );
        }
        DisambiguationPool {
            default_tier: DecisionTier::FastLocal,
            default_sense_id: "purpose".into(),
            candidate_pool: vec!["cause".into(), "purpose".into(), "literal_split".into()],
            hard_branches: vec![],
            sense_display_map: map,
        }
    }

    fn make_tame_occ() -> ConstructionOccurrence {
        ConstructionOccurrence {
            id: "occ:tame:0".into(),
            rule_id: "g2.tame".into(),
            entry_id: "construction.tame".into(),
            pass: ExtractionPass::Pass1LocalCore,
            category: ConstructionCategory::ClausalConnective,
            status: AnalysisStatus::Candidate,
            actual_surface: "ため".into(),
            skeleton_ranges: vec![[0, 2]],
            full_span_range: [0, 2],
            morpheme_indices: vec![0],
            constituents: vec![],
            slots: vec![],
            variant_ids: vec![],
            tail_inflection: None,
            inflection: None,
            matched_connection_id: None,
            resolved_sense_id: Some("purpose".into()),
            candidate_sense_ids: vec!["cause".into(), "literal_split".into()],
            resolution_kind: SenseResolutionKind::UnscoredAmbiguous,
            confidence: None,
            sense_scores: vec![],
            related_occurrence_ids: vec![],
            supersedes_occurrence_ids: vec![],
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: vec![],
            clause_folding_hint: None,
            refined_role: None,
            clause_relation_kind: None,
            evidence: vec![],
        }
    }

    #[test]
    fn literal_split_boundary_uses_raw_probability_and_strips_split_from_sense_scores() {
        let pool = tame_pool();
        let pools: HashMap<&str, &DisambiguationPool> = HashMap::from([("g2.tame", &pool)]);

        // 1) p(purpose)=0.48, p(literal_split)=0.48, p(cause)=0.04 -> 不可重归一化误判高置信
        let mut engine = StubEngine {
            scores: vec![
                ("cause".into(), 0.04),
                ("purpose".into(), 0.48),
                ("literal_split".into(), 0.48),
            ],
        };
        let (mut pipeline, ms) = make_sentence_pipeline(&mut engine);
        let mut occs = vec![make_tame_occ()];
        let splits = select_construction_senses(&mut pipeline, &ms, &pools, &mut occs, &mut []);
        assert!(splits.is_empty());
        assert_eq!(occs[0].resolution_kind, SenseResolutionKind::ModelAmbiguous);
        assert!(occs[0].sense_scores.iter().all(|s| s.sense_id != "literal_split"));
        assert_eq!(occs[0].sense_scores.len(), 2);
        assert!((occs[0].confidence.unwrap() - 0.48).abs() < 1e-5);

        // 2) p(purpose)=0.91 -> ModelHighConfidence 且保留全部可见候选分数
        let mut engine2 = StubEngine {
            scores: vec![
                ("cause".into(), 0.06),
                ("purpose".into(), 0.91),
                ("literal_split".into(), 0.03),
            ],
        };
        let (mut pipeline2, ms2) = make_sentence_pipeline(&mut engine2);
        let mut occs2 = vec![make_tame_occ()];
        let splits2 = select_construction_senses(&mut pipeline2, &ms2, &pools, &mut occs2, &mut []);
        assert!(splits2.is_empty());
        assert_eq!(occs2[0].resolution_kind, SenseResolutionKind::ModelHighConfidence);
        assert_eq!(occs2[0].resolved_sense_id.as_deref(), Some("purpose"));
        assert_eq!(occs2[0].sense_scores.len(), 2);
        assert!(occs2[0].sense_scores.iter().all(|s| s.sense_id != "literal_split"));

        // 3) p(literal_split)=0.88 -> 触发拆分回流
        let mut engine3 = StubEngine {
            scores: vec![
                ("cause".into(), 0.05),
                ("purpose".into(), 0.07),
                ("literal_split".into(), 0.88),
            ],
        };
        let (mut pipeline3, ms3) = make_sentence_pipeline(&mut engine3);
        let mut occs3 = vec![make_tame_occ()];
        let splits3 = select_construction_senses(&mut pipeline3, &ms3, &pools, &mut occs3, &mut []);
        assert_eq!(splits3, vec!["occ:tame:0".to_string()]);
        assert_eq!(occs3[0].superseded_by_occurrence_id.as_deref(), Some("split:literal"));

        // 4) 未激活/无模型输出 -> UnscoredAmbiguous 且无伪概率
        let mut engine4 = StubEngine { scores: vec![] };
        let (mut pipeline4, ms4) = make_sentence_pipeline(&mut engine4);
        let mut occs4 = vec![make_tame_occ()];
        select_construction_senses(&mut pipeline4, &ms4, &pools, &mut occs4, &mut []);
        assert_eq!(occs4[0].resolution_kind, SenseResolutionKind::UnscoredAmbiguous);
        assert!(occs4[0].confidence.is_none());
        assert!(occs4[0].sense_scores.iter().all(|s| s.score.is_none()));
    }

    #[test]
    fn apply_voice_preserves_all_four_scores_for_high_and_ambiguous_states() {
        let mut engine = StubEngine {
            scores: vec![
                ("passive".into(), 0.54),
                ("potential".into(), 0.36),
                ("honorific".into(), 0.07),
                ("spontaneous".into(), 0.03),
            ],
        };
        let (mut pipeline, ms) = make_sentence_pipeline(&mut engine);
        let mut morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![MorphologyChain {
                adverb_capabilities: None,
                chain_id: "c0".into(),
                anchor_morpheme: 0,
                anchor_range: [0, 2],
                morpheme_range: [0, 1],
                char_range: [0, 2],
                role: MorphologyRole::Lexical,
                base_lexeme: "見る".into(),
                surface_form: "見られる".into(),
                dictionary_form: "見る".into(),
                lemma_form: "見る".into(),
                lookup_form: "見る".into(),
                display_form: "見る".into(),
                parent_chain_id: None,
                source_ranges: vec![[0, 2]],
                operators: vec![MorphologyOperator {
                    operator_id: "op0".into(),
                    kind: "passive_potential".into(),
                    source_morpheme_range: [0, 1],
                    char_range: [0, 2],
                    output_state: String::new(),
                    input_state: String::new(),
                    concept_id: "grammar.voice.passive_potential".into(),
                    confidence: 1.0,
                    evidence: vec![],
                    candidates: vec![],
                    label: "被动・可能・尊敬・自发".into(),
                    description: String::new(),
                    state_before: MorphologyState::default(),
                    state_after: MorphologyState::default(),
                    normalized_form: Some("られる".into()),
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
                    sense_scores: vec![],
                }],
                connection_forms: vec![],
                evidence: vec![],
                morpheme_indices: vec![0],
                final_state: MorphologyState::default(),
                core_morpheme_indices: vec![0],
                query_forms: vec![],
                source_evidence: vec![],
                status: "observed".into(),
                terminal: true,
            }],
            occurrences: vec![],
            diagnostics: vec![],
        };
        let pools: HashMap<&str, &DisambiguationPool> = HashMap::new();
        select_remaining_senses(&mut pipeline, &ms, &morph, &pools, &mut [], &mut [], &[]);
        apply_voice(&pipeline, &mut morph);
        let op = &morph.chains[0].operators[0];
        assert_eq!(op.resolution_kind, Some(SenseResolutionKind::ModelAmbiguous));
        assert!(op.resolved_sense_id.is_none());
        assert_eq!(op.sense_scores.len(), 4);
        assert!((op.sense_scores[0].score.unwrap() - 0.54).abs() < 1e-5);
        assert!((op.sense_scores[1].score.unwrap() - 0.36).abs() < 1e-5);
    }
}
