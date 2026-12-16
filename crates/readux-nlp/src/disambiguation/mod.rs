mod attachment;
pub mod schema;
mod sense;
use crate::{
    external::FastHasher128,
    model::MorphemeToken,
    phrase::{
        clause, AnalysisStatus, ClauseKind, LogicalSentence, NormalizedBunsetsu, QuoteScope,
        SyntacticClause, TokenIdentity, UdPos,
    },
};
pub use schema::*;

/// 每次组装使用独立的推理上下文。两轮裁决共享同一句的编码。
pub trait DisambiguationEngine {
    fn resolve(
        &mut self,
        sentence: &SentenceInput,
        points: &[DecisionPoint],
    ) -> Vec<DecisionOutcome>;
    fn repair_enabled(&self) -> bool {
        false
    }
}

pub struct NoOpDisambiguationEngine;
impl DisambiguationEngine for NoOpDisambiguationEngine {
    fn resolve(&mut self, _: &SentenceInput, _: &[DecisionPoint]) -> Vec<DecisionOutcome> {
        Vec::new()
    }
}

pub(crate) struct Pipeline<'a> {
    pub engine: &'a mut dyn DisambiguationEngine,
    pub artifact: DisambiguationArtifact,
    /// 按句子索引惰性缓存的流式指纹状态，仅在实际存在裁决点时计算。
    keys: Vec<Option<FastHasher128>>,
    catalog_revision: Option<String>,
}

impl<'a> Pipeline<'a> {
    pub fn new(engine: &'a mut dyn DisambiguationEngine) -> Self {
        Self {
            engine,
            artifact: DisambiguationArtifact {
                schema: SCHEMA.into(),
                ..Default::default()
            },
            keys: Vec::new(),
            catalog_revision: None,
        }
    }

    pub fn prepare(
        &mut self,
        text: &str,
        ms: &[MorphemeToken],
        ids: &[TokenIdentity],
        bs: &[NormalizedBunsetsu],
        scopes: &[QuoteScope],
        sentences: &[LogicalSentence],
    ) {
        let chars: Vec<char> = text.chars().collect();
        let mut labels = vec![0; ms.len()];
        for b in bs {
            let dep = b
                .dep_label
                .as_deref()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("");
            let code = [
                "root",
                "nsubj",
                "obj",
                "iobj",
                "obl",
                "advmod",
                "advcl",
                "acl",
                "amod",
                "nmod",
                "nummod",
                "case",
                "mark",
                "aux",
                "cop",
                "conj",
                "cc",
                "ccomp",
                "xcomp",
                "compound",
                "discourse",
                "punct",
                "dep",
            ]
            .iter()
            .position(|x| x.eq_ignore_ascii_case(dep))
            .map_or(0, |i| i as u8 + 1);
            for &i in &b.head_morpheme_indices {
                labels[i] = code;
            }
        }
        let extract = |s: &LogicalSentence| {
            chars[s.char_range[0]..s.char_range[1]]
                .iter()
                .collect::<String>()
        };
        for (i, s) in sentences.iter().enumerate() {
            let start = ms.partition_point(|m| m.char_range[1] <= s.char_range[0]);
            let end = ms.partition_point(|m| m.char_range[0] < s.char_range[1]);
            let tokens = (start..end)
                .map(|j| InputToken {
                    surface: ms[j].surface.clone(),
                    char_range: ms[j].char_range,
                    upos: ids[j].identity.ud_pos as u8,
                    deprel: labels[j],
                    quote_depth: clause::innermost_scope_for_range(scopes, ms[j].char_range)
                        .map_or(0, |q| q.depth.min(4) as u8),
                })
                .collect::<Vec<_>>();
            let pred_absent = !bs
                .iter()
                .any(|b| b.is_predicate && s.bunsetsu_ids.contains(&b.id));
            let previous_tokens = if pred_absent || s.char_range[1] - s.char_range[0] < 15 {
                self.artifact
                    .sentences
                    .last()
                    .map(|p| p.tokens[p.tokens.len().saturating_sub(32)..].to_vec())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let input = SentenceInput {
                logical_sentence_idx: i,
                sentence_text: extract(s),
                prev_sentence: i.checked_sub(1).map(|k| extract(&sentences[k])),
                next_sentence: sentences.get(i + 1).map(extract),
                previous_tokens,
                morpheme_start: start,
                pred_absent,
                nested_coordination: tokens
                    .iter()
                    .filter(|t| {
                        matches!(t.deprel, 7 | 16 | 17)
                            || matches!(t.surface.as_str(), "て" | "たり" | "し")
                    })
                    .count()
                    >= 2,
                tokens,
            };
            self.keys.push(None);
            self.artifact.sentences.push(input);
        }
    }

    pub fn decide(&mut self, mut points: Vec<DecisionPoint>) -> std::ops::Range<usize> {
        let first = self.artifact.decisions.len();
        points.sort_by_key(|p| p.logical_sentence_idx);
        let mut option_indices: Vec<usize> = Vec::new();
        for batch in points.chunk_by_mut(|a, b| a.logical_sentence_idx == b.logical_sentence_idx) {
            let i = batch[0].logical_sentence_idx;
            let input = &self.artifact.sentences[i];
            let base_hasher = *self.keys[i].get_or_insert_with(|| {
                let rev = self
                    .catalog_revision
                    .get_or_insert_with(crate::construction::catalog_revision);
                hash_sentence_input(rev, input)
            });
            for p in batch.iter_mut() {
                p.quote_depth = input
                    .tokens
                    .get(p.dep_morpheme_range[0].saturating_sub(input.morpheme_start))
                    .map_or(0, |t| t.quote_depth);
                option_indices.clear();
                option_indices.extend(0..p.options.len());
                option_indices.sort_by_key(|&idx| p.options[idx].option_id.as_str());
                let mut hash = base_hasher;
                hash_decision_target(&mut hash, &p.target);
                hash_range(&mut hash, p.target_char_range);
                hash_opt_range(&mut hash, p.head_char_range);
                hash_range(&mut hash, p.dep_morpheme_range);
                hash_opt_range(&mut hash, p.head_morpheme_range);
                hash_candidate_heads(&mut hash, &p.candidate_heads);
                hash.update_usize(option_indices.len());
                for &idx in &option_indices {
                    hash.update_str(&p.options[idx].option_id);
                }
                p.decision_id = hash.finish_hex();
            }
            let mut outcomes = self.engine.resolve(input, batch);
            for point in batch.iter() {
                let outcome = outcomes
                    .iter()
                    .position(|o| {
                        o.decision_id == point.decision_id
                            && (0.0..=1.0).contains(&o.confidence)
                            && point
                                .options
                                .iter()
                                .any(|v| v.option_id == o.selected_option_id)
                    })
                    .map(|j| outcomes.swap_remove(j));
                let threshold = match point.kind {
                    DecisionKind::SelectSense => 0.85,
                    DecisionKind::RepairAttachment => 0.90,
                };
                let qualified = outcome.as_ref().is_some_and(|o| o.confidence >= threshold);
                let tier = if outcome.as_ref().is_some_and(|o| o.confidence < 0.85)
                    && (point.quote_depth >= 2
                        || input.pred_absent
                        || (input.tokens.len() > 64 && input.nested_coordination))
                {
                    DecisionTier::DeepReasoning
                } else {
                    point.initial_tier
                };
                let applied = qualified
                    && tier == DecisionTier::FastLocal
                    && point.kind == DecisionKind::SelectSense;
                self.artifact.decisions.push(DecisionRecord {
                    point: point.clone(),
                    tier,
                    outcome,
                    applied,
                });
            }
        }
        first..self.artifact.decisions.len()
    }
}

#[inline]
fn hash_opt_str(h: &mut FastHasher128, s: Option<&str>) {
    match s {
        Some(v) => {
            h.update(&[1]);
            h.update_str(v);
        }
        None => h.update(&[0]),
    }
}

#[inline]
fn hash_range(h: &mut FastHasher128, r: [usize; 2]) {
    h.update_usize(r[0]);
    h.update_usize(r[1]);
}

#[inline]
fn hash_opt_range(h: &mut FastHasher128, r: Option<[usize; 2]>) {
    match r {
        Some(v) => {
            h.update(&[1]);
            hash_range(h, v);
        }
        None => h.update(&[0]),
    }
}

fn hash_input_tokens(h: &mut FastHasher128, tokens: &[InputToken]) {
    h.update_usize(tokens.len());
    for t in tokens {
        h.update_str(&t.surface);
        hash_range(h, t.char_range);
        h.update(&[t.upos, t.deprel, t.quote_depth]);
    }
}

fn hash_sentence_input(catalog_revision: &str, input: &SentenceInput) -> FastHasher128 {
    let mut h = FastHasher128::new();
    h.update_str(SCHEMA);
    h.update_str(catalog_revision);
    h.update_usize(input.logical_sentence_idx);
    h.update_str(&input.sentence_text);
    hash_opt_str(&mut h, input.prev_sentence.as_deref());
    hash_opt_str(&mut h, input.next_sentence.as_deref());
    hash_input_tokens(&mut h, &input.previous_tokens);
    h.update_usize(input.morpheme_start);
    hash_input_tokens(&mut h, &input.tokens);
    h.update(&[input.pred_absent as u8, input.nested_coordination as u8]);
    h
}

fn hash_decision_target(h: &mut FastHasher128, target: &DecisionTarget) {
    match target {
        DecisionTarget::L7Attachment {
            bunsetsu_id,
            bunsetsu_idx,
            dep_head_morpheme_idx,
            current_head_bunsetsu_idx,
            current_head_morpheme_idx,
            pattern,
        } => {
            h.update(&[0]);
            h.update_str(bunsetsu_id);
            h.update_usize(*bunsetsu_idx);
            h.update_usize(*dep_head_morpheme_idx);
            h.update_usize(*current_head_bunsetsu_idx);
            h.update_usize(*current_head_morpheme_idx);
            h.update_str(pattern);
        }
        DecisionTarget::L9Relation {
            relation_id,
            l7_ref_id,
            rule_id,
            entry_id,
        } => {
            h.update(&[1]);
            h.update_str(relation_id);
            h.update_str(l7_ref_id);
            h.update_str(rule_id);
            h.update_str(entry_id);
        }
        DecisionTarget::L9Construction {
            occurrence_id,
            rule_id,
            entry_id,
        } => {
            h.update(&[2]);
            h.update_str(occurrence_id);
            h.update_str(rule_id);
            h.update_str(entry_id);
        }
        DecisionTarget::L9MorphologyGroup {
            group_id,
            chain_id,
            rule_id,
            entry_id,
        } => {
            h.update(&[3]);
            h.update_str(group_id);
            h.update_str(chain_id);
            h.update_str(rule_id);
            h.update_str(entry_id);
        }
        DecisionTarget::L4Operator {
            chain_id,
            operator_id,
        } => {
            h.update(&[4]);
            h.update_str(chain_id);
            h.update_str(operator_id);
        }
    }
}

fn hash_candidate_heads(h: &mut FastHasher128, heads: &[CandidateHeadOption]) {
    h.update_usize(heads.len());
    for head in heads {
        h.update_str(&head.option_id);
        h.update_usize(head.target_bunsetsu_idx);
        h.update_usize(head.head_morpheme_idx);
        hash_range(h, head.head_char_range);
        h.update_str(&head.deprel);
        h.update(&[head.is_original as u8]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_sentence(idx: usize, text: &str) -> SentenceInput {
        SentenceInput {
            logical_sentence_idx: idx,
            sentence_text: text.into(),
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
            morpheme_start: 0,
            tokens: vec![InputToken {
                surface: text.into(),
                char_range: [0, text.chars().count()],
                upos: 1,
                deprel: 1,
                quote_depth: 0,
            }],
            pred_absent: false,
            nested_coordination: false,
        }
    }

    fn sample_point(idx: usize, option_order: [&str; 2]) -> DecisionPoint {
        DecisionPoint {
            decision_id: String::new(),
            target: DecisionTarget::L9Relation {
                relation_id: "rel_1".into(),
                l7_ref_id: "l7_1".into(),
                rule_id: "rule_1".into(),
                entry_id: "entry_1".into(),
            },
            kind: DecisionKind::SelectSense,
            initial_tier: DecisionTier::FastLocal,
            logical_sentence_idx: idx,
            dep_morpheme_range: [0, 1],
            head_morpheme_range: Some([1, 2]),
            target_char_range: [0, 1],
            head_char_range: Some([1, 2]),
            candidate_heads: Vec::new(),
            quote_depth: 0,
            options: option_order
                .into_iter()
                .map(|id| DecisionOption {
                    option_id: id.into(),
                    global_slot_key: None,
                    label: id.into(),
                    gloss: String::new(),
                    is_fallback: false,
                })
                .collect(),
        }
    }

    #[test]
    fn lazy_sentence_hash_skips_sentences_without_points_and_is_order_invariant() {
        let mut engine = NoOpDisambiguationEngine;
        let mut pipeline = Pipeline::new(&mut engine);
        pipeline.artifact.sentences = vec![
            sample_sentence(0, "静かな朝。"),
            sample_sentence(1, "家で読む。"),
        ];
        pipeline.keys = vec![None, None];

        // 空裁决列表不触发任何句子哈希计算。
        let empty = pipeline.decide(Vec::new());
        assert!(empty.is_empty());
        assert!(pipeline.keys.iter().all(Option::is_none));

        // 仅对存在裁决点的句子 1 计算指纹，句子 0 保持惰性未计算。
        let r1 = pipeline.decide(vec![sample_point(1, ["opt_b", "opt_a"])]);
        assert!(pipeline.keys[0].is_none());
        assert!(pipeline.keys[1].is_some());
        let id1 = pipeline.artifact.decisions[r1.start]
            .point
            .decision_id
            .clone();
        assert_eq!(id1.len(), 32);

        // 选项顺序不同但集合一致时，decision_id 保持确定性一致。
        let r2 = pipeline.decide(vec![sample_point(1, ["opt_a", "opt_b"])]);
        let id2 = &pipeline.artifact.decisions[r2.start].point.decision_id;
        assert_eq!(&id1, id2);

        // 候选选项集合变化时，decision_id 应变化。
        let r3 = pipeline.decide(vec![sample_point(1, ["opt_a", "opt_c"])]);
        let id3 = &pipeline.artifact.decisions[r3.start].point.decision_id;
        assert_ne!(&id1, id3);
    }
}
