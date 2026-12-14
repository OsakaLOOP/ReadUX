mod attachment;
pub mod schema;
mod sense;
use crate::{
    model::MorphemeToken,
    phrase::{
        clause, AnalysisStatus, ClauseKind, LogicalSentence, NormalizedBunsetsu, QuoteScope,
        SyntacticClause, TokenIdentity, UdPos,
    },
};
pub use schema::*;
use sha2::{Digest, Sha256};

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
    keys: Vec<Vec<u8>>,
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
            let key =
                serde_json::to_vec(&(SCHEMA, crate::construction::catalog_revision(), &input))
                    .unwrap();
            self.keys.push(Sha256::digest(key).to_vec());
            self.artifact.sentences.push(input);
        }
    }

    pub fn decide(&mut self, mut points: Vec<DecisionPoint>) -> std::ops::Range<usize> {
        let first = self.artifact.decisions.len();
        points.sort_by_key(|p| p.logical_sentence_idx);
        for batch in points.chunk_by_mut(|a, b| a.logical_sentence_idx == b.logical_sentence_idx) {
            let i = batch[0].logical_sentence_idx;
            let input = &self.artifact.sentences[i];
            for p in batch.iter_mut() {
                p.quote_depth = input
                    .tokens
                    .get(p.dep_morpheme_range[0].saturating_sub(input.morpheme_start))
                    .map_or(0, |t| t.quote_depth);
                let mut keys = p
                    .options
                    .iter()
                    .map(|o| o.option_id.as_str())
                    .collect::<Vec<_>>();
                keys.sort_unstable();
                let mut hash = Sha256::new();
                hash.update(&self.keys[i]);
                hash.update(
                    serde_json::to_vec(&(
                        &p.target,
                        p.target_char_range,
                        p.head_char_range,
                        p.dep_morpheme_range,
                        p.head_morpheme_range,
                        &p.candidate_heads,
                        keys,
                    ))
                    .unwrap(),
                );
                p.decision_id = format!("{:x}", hash.finalize());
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
