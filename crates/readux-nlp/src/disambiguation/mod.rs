mod attachment;
pub mod schema;
use crate::{
    external::FastHasher128,
    model::MorphemeToken,
    phrase::{
        clause, ClauseKind, LogicalSentence, NormalizedBunsetsu, QuoteScope, SyntacticClause,
        TokenIdentity, UdPos,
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
    fn wants_bidirectional_all(&self) -> bool {
        false
    }
}

pub struct NoOpDisambiguationEngine;
impl DisambiguationEngine for NoOpDisambiguationEngine {
    fn resolve(&mut self, _: &SentenceInput, _: &[DecisionPoint]) -> Vec<DecisionOutcome> {
        Vec::new()
    }
}

pub struct Pipeline<'a> {
    pub engine: &'a mut dyn DisambiguationEngine,
    pub artifact: DisambiguationArtifact,
    /// 按句子索引惰性缓存的规范化句文本，仅在实际存在裁决点时计算。
    norm_sentences: Vec<Option<String>>,
    /// 同句内已分配的基础 `anchor_id` 计数，避免极端多规则同区间碰撞。
    anchor_counts: Vec<std::collections::HashMap<String, usize>>,
}

impl<'a> Pipeline<'a> {
    pub fn new(engine: &'a mut dyn DisambiguationEngine) -> Self {
        Self {
            engine,
            artifact: DisambiguationArtifact {
                schema: SCHEMA.into(),
                ..Default::default()
            },
            norm_sentences: Vec::new(),
            anchor_counts: Vec::new(),
        }
    }

    /// 从预构建的 Layer B1 句子与 L7 裁决快照恢复流水线，供 L9 单独重算复用。
    pub fn from_l7_snapshot(
        engine: &'a mut dyn DisambiguationEngine,
        sentences: Vec<SentenceInput>,
        l7_decisions: Vec<DecisionRecord>,
    ) -> Self {
        let len = sentences.len();
        let mut anchor_counts = vec![std::collections::HashMap::new(); len];
        for rec in &l7_decisions {
            if let Some(map) = anchor_counts.get_mut(rec.point.logical_sentence_idx) {
                if !rec.point.anchor_id.is_empty() {
                    let base = rec
                        .point
                        .anchor_id
                        .split('#')
                        .next()
                        .unwrap_or(&rec.point.anchor_id);
                    *map.entry(base.to_owned()).or_insert(0) += 1;
                }
            }
        }
        Self {
            engine,
            artifact: DisambiguationArtifact {
                schema: SCHEMA.into(),
                sentences,
                decisions: l7_decisions,
            },
            norm_sentences: vec![None; len],
            anchor_counts,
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
                    lemma: ms[j].lemma.clone(),
                    reading: ms[j].reading.clone(),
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
                sentence_char_start: s.char_range[0],
                prev_sentence: i.checked_sub(1).map(|k| extract(&sentences[k])),
                next_sentence: sentences.get(i + 1).map(extract),
                previous_tokens,
                next_tokens: Vec::new(),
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
            self.norm_sentences.push(None);
            self.anchor_counts.push(std::collections::HashMap::new());
            self.artifact.sentences.push(input);
        }
    }

    pub fn decide(&mut self, points: Vec<DecisionPoint>) -> std::ops::Range<usize> {
        self.decide_with_revisions(points, &|_| String::new())
    }

    pub fn decide_with_revisions(
        &mut self,
        mut points: Vec<DecisionPoint>,
        resolve_entry_revision: &dyn Fn(&str) -> String,
    ) -> std::ops::Range<usize> {
        let first = self.artifact.decisions.len();
        points.sort_by_key(|p| p.logical_sentence_idx);
        let mut option_indices: Vec<usize> = Vec::new();
        for batch in points.chunk_by_mut(|a, b| a.logical_sentence_idx == b.logical_sentence_idx) {
            let i = batch[0].logical_sentence_idx;
            let want_bidir = self.engine.wants_bidirectional_all()
                || batch
                    .iter()
                    .any(|p| needs_bidirectional_context(target_layer_and_category(&p.target).1));
            if want_bidir {
                if self.artifact.sentences[i].previous_tokens.is_empty() && i > 0 {
                    let prev_toks = &self.artifact.sentences[i - 1].tokens;
                    let tail = prev_toks[prev_toks.len().saturating_sub(32)..].to_vec();
                    self.artifact.sentences[i].previous_tokens = tail;
                }
                if self.artifact.sentences[i].next_tokens.is_empty()
                    && i + 1 < self.artifact.sentences.len()
                {
                    let next_toks = &self.artifact.sentences[i + 1].tokens;
                    let head = next_toks[..next_toks.len().min(32)].to_vec();
                    self.artifact.sentences[i].next_tokens = head;
                }
            }
            let input = &self.artifact.sentences[i];
            if self.norm_sentences.len() <= i {
                self.norm_sentences.resize(i + 1, None);
            }
            if self.anchor_counts.len() <= i {
                self.anchor_counts
                    .resize_with(i + 1, std::collections::HashMap::new);
            }
            let norm_sent = self.norm_sentences[i]
                .get_or_insert_with(|| normalize_sentence_key(&input.sentence_text));
            let sent_start = if input.sentence_char_start > 0 {
                input.sentence_char_start
            } else {
                input.tokens.first().map_or(0, |t| t.char_range[0])
            };
            let counts = &mut self.anchor_counts[i];
            for p in batch.iter_mut() {
                p.quote_depth = input
                    .tokens
                    .get(p.dep_morpheme_range[0].saturating_sub(input.morpheme_start))
                    .map_or(0, |t| t.quote_depth);
                option_indices.clear();
                option_indices.extend(0..p.options.len());
                option_indices.sort_by_key(|&idx| p.options[idx].option_id.as_str());

                let (layer, category) = target_layer_and_category(&p.target);
                let base_anchor = compute_anchor_id_normalized(
                    norm_sent,
                    sent_start,
                    p.target_char_range,
                    layer,
                    category,
                );
                let seen = counts.entry(base_anchor.clone()).or_insert(0);
                *seen += 1;
                p.anchor_id = if *seen == 1 {
                    base_anchor
                } else {
                    format!("{base_anchor}#{}", *seen)
                };

                let entry_rev = target_entry_revision(&p.target, resolve_entry_revision);
                p.analysis_sig = compute_analysis_sig_with_order(
                    &entry_rev,
                    p,
                    &option_indices,
                );

                // decision_id 脱离全局 catalog_revision，仅随稳定 anchor_id、单条目修订号与候选项集合变化。
                let mut hash = FastHasher128::new();
                hash.update_str("decision.v2");
                hash.update_str(&p.anchor_id);
                hash.update_str(&entry_rev);
                hash.update_usize(option_indices.len());
                for &idx in &option_indices {
                    hash.update_str(&p.options[idx].option_id);
                }
                p.decision_id = hash.finish_hex();
            }
            batch.sort_by_key(|p| p.routing != DecisionRouting::RuntimeDisambiguate);
            let runtime = batch.partition_point(|p| p.routing == DecisionRouting::RuntimeDisambiguate);
            let mut outcomes = if runtime == 0 {
                Vec::new()
            } else {
                self.engine.resolve(input, &batch[..runtime])
            };
            for point in batch.iter() {
                if point.routing != DecisionRouting::RuntimeDisambiguate {
                    let outcome = point.options.iter().find(|o| o.is_fallback).map(|o| DecisionOutcome {
                        decision_id: point.decision_id.clone(),
                        selected_option_id: o.option_id.clone(),
                        confidence: 1.0,
                        option_scores: Vec::new(),
                        resolved_by: if point.routing == DecisionRouting::RuleObserved {
                            "l9_rule"
                        } else {
                            "l9_construction"
                        }.into(),
                    });
                    self.artifact.decisions.push(DecisionRecord {
                        point: point.clone(),
                        tier: point.initial_tier,
                        outcome,
                        applied: false,
                    });
                    continue;
                }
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
                    DecisionKind::SelectSense => HIGH_CONFIDENCE_THRESHOLD,
                    DecisionKind::RepairAttachment => 0.90,
                };
                let qualified = outcome.as_ref().is_some_and(|o| {
                    if o.confidence < threshold {
                        return false;
                    }
                    if point.kind != DecisionKind::SelectSense || o.selected_option_id == "literal_split" {
                        return true;
                    }
                    if o.option_scores.len() < 2 {
                        return true;
                    }
                    // 在全候选空间（含 literal_split）校验 Top-1 与 Top-2 最小概率间隔，防止双峰竞争误折叠。
                    let mut top1 = f32::NEG_INFINITY;
                    let mut top2 = f32::NEG_INFINITY;
                    for &(_, s) in &o.option_scores {
                        if s >= top1 {
                            top2 = top1;
                            top1 = s;
                        } else if s > top2 {
                            top2 = s;
                        }
                    }
                    top1 >= threshold && (top1 - top2) >= HIGH_CONFIDENCE_MIN_MARGIN
                });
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

/// 规范化句文本：压缩连续空白为单个空格，与数据集句级去重口径一致。
pub fn normalize_sentence_key(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 返回裁决目标对应的逻辑层名与分类标识。
pub fn target_layer_and_category(target: &DecisionTarget) -> (&'static str, &str) {
    match target {
        DecisionTarget::L7Attachment { pattern, .. } => ("attachment", pattern.as_str()),
        DecisionTarget::L9Relation { entry_id, .. } => ("relation", entry_id.as_str()),
        DecisionTarget::L9Construction { entry_id, .. } => ("construction", entry_id.as_str()),
        DecisionTarget::L9MorphologyGroup { entry_id, .. } => ("group", entry_id.as_str()),
        DecisionTarget::L4Operator { .. } => ("voice", "passive_potential"),
    }
}

/// 计算稳定业务主键 `anchor_id`：仅依赖规范化句文本、句内相对字符区间、层级与词条分类。
/// 明确排除规则目录修订号、候选项集合、依存头坐标与规则 ID，避免规则更新引发主键雪崩。
pub fn compute_anchor_id(
    sentence_text: &str,
    sentence_char_start: usize,
    target_char_range: [usize; 2],
    layer: &str,
    category: &str,
) -> String {
    let norm = normalize_sentence_key(sentence_text);
    compute_anchor_id_normalized(&norm, sentence_char_start, target_char_range, layer, category)
}

fn compute_anchor_id_normalized(
    norm_sentence: &str,
    sentence_char_start: usize,
    target_char_range: [usize; 2],
    layer: &str,
    category: &str,
) -> String {
    let rel_start = target_char_range[0].saturating_sub(sentence_char_start);
    let rel_end = target_char_range[1].saturating_sub(sentence_char_start);
    let mut h = FastHasher128::new();
    h.update_str("anchor.v1");
    h.update_str(norm_sentence);
    h.update_usize(rel_start);
    h.update_usize(rel_end);
    h.update_str(layer);
    h.update_str(category);
    h.finish_hex()
}

/// 计算分析快照指纹 `analysis_sig`：记录单条目修订号、规则/分支标识、依存头与候选项摘要。
pub fn compute_analysis_sig(entry_rev: &str, point: &DecisionPoint) -> String {
    let mut option_indices: Vec<usize> = (0..point.options.len()).collect();
    option_indices.sort_by_key(|&idx| point.options[idx].option_id.as_str());
    compute_analysis_sig_with_order(entry_rev, point, &option_indices)
}

fn compute_analysis_sig_with_order(
    entry_rev: &str,
    point: &DecisionPoint,
    option_indices: &[usize],
) -> String {
    let mut h = FastHasher128::new();
    h.update_str("sig.v1");
    h.update_str(entry_rev);
    let rule_id = match &point.target {
        DecisionTarget::L9Relation { rule_id, .. }
        | DecisionTarget::L9Construction { rule_id, .. }
        | DecisionTarget::L9MorphologyGroup { rule_id, .. } => Some(rule_id.as_str()),
        _ => None,
    };
    hash_opt_str(&mut h, rule_id);
    hash_opt_str(&mut h, point.branch_id.as_deref());
    hash_opt_range(&mut h, point.head_char_range);
    hash_candidate_heads(&mut h, &point.candidate_heads);
    h.update_usize(option_indices.len());
    for &idx in option_indices {
        h.update_str(&point.options[idx].option_id);
    }
    h.finish_hex()
}

fn target_entry_revision(
    target: &DecisionTarget,
    resolve_entry_revision: &dyn Fn(&str) -> String,
) -> String {
    match target {
        DecisionTarget::L9Relation { entry_id, .. }
        | DecisionTarget::L9Construction { entry_id, .. }
        | DecisionTarget::L9MorphologyGroup { entry_id, .. } => resolve_entry_revision(entry_id),
        DecisionTarget::L7Attachment { pattern, .. } => {
            format!("l7:{}:{}", crate::phrase::ALGORITHM_REVISION, pattern)
        }
        DecisionTarget::L4Operator { .. } => "l4:passive_potential:v1".into(),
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
            sentence_char_start: 0,
            prev_sentence: None,
            next_sentence: None,
            previous_tokens: Vec::new(),
            next_tokens: Vec::new(),
            morpheme_start: 0,
            tokens: vec![InputToken {
                surface: text.into(),
                char_range: [0, text.chars().count()],
                upos: 1,
                deprel: 1,
                quote_depth: 0,
                lemma: None,
                reading: None,
            }],
            pred_absent: false,
            nested_coordination: false,
        }
    }

    fn sample_point(idx: usize, option_order: [&str; 2]) -> DecisionPoint {
        DecisionPoint {
            routing: Default::default(),
            decision_id: String::new(),
            anchor_id: String::new(),
            analysis_sig: String::new(),
            branch_id: None,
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
        pipeline.norm_sentences = vec![None, None];
        pipeline.anchor_counts = vec![Default::default(), Default::default()];

        // 空裁决列表不触发任何句子规范化。
        let empty = pipeline.decide(Vec::new());
        assert!(empty.is_empty());
        assert!(pipeline.norm_sentences.iter().all(Option::is_none));

        // 仅对存在裁决点的句子 1 计算指纹，句子 0 保持惰性未计算。
        let r1 = pipeline.decide(vec![sample_point(1, ["opt_b", "opt_a"])]);
        assert!(pipeline.norm_sentences[0].is_none());
        assert!(pipeline.norm_sentences[1].is_some());
        let p1 = pipeline.artifact.decisions[r1.start].point.clone();
        assert_eq!(p1.decision_id.len(), 32);
        assert_eq!(p1.anchor_id.len(), 32);
        assert_eq!(p1.analysis_sig.len(), 32);

        // 重建独立流水线验证：选项顺序不同但集合一致时，anchor_id / analysis_sig / decision_id 均一致。
        let mut engine2 = NoOpDisambiguationEngine;
        let mut pipeline2 = Pipeline::new(&mut engine2);
        pipeline2.artifact.sentences = vec![
            sample_sentence(0, "静かな朝。"),
            sample_sentence(1, "家で読む。"),
        ];
        let r2 = pipeline2.decide(vec![sample_point(1, ["opt_a", "opt_b"])]);
        let p2 = &pipeline2.artifact.decisions[r2.start].point;
        assert_eq!(p1.anchor_id, p2.anchor_id);
        assert_eq!(p1.analysis_sig, p2.analysis_sig);
        assert_eq!(p1.decision_id, p2.decision_id);

        // 候选选项集合或依存头变化时：anchor_id 保持绝对稳定，analysis_sig 与 decision_id 同步变化。
        let mut engine3 = NoOpDisambiguationEngine;
        let mut pipeline3 = Pipeline::new(&mut engine3);
        pipeline3.artifact.sentences = vec![
            sample_sentence(0, "静かな朝。"),
            sample_sentence(1, "家で読む。"),
        ];
        let mut changed = sample_point(1, ["opt_a", "opt_c"]);
        changed.head_char_range = Some([2, 4]);
        let r3 = pipeline3.decide(vec![changed]);
        let p3 = &pipeline3.artifact.decisions[r3.start].point;
        assert_eq!(p1.anchor_id, p3.anchor_id);
        assert_ne!(p1.analysis_sig, p3.analysis_sig);
        assert_ne!(p1.decision_id, p3.decision_id);
    }
}

/// 强跨句语篇依赖条目：无论本句长度，一律启用双向局部上下文窗 `[prev, curr, next]`。
pub fn needs_bidirectional_context(category: &str) -> bool {
    matches!(
        category,
        "relation.case.ha" | "relation.case.mo" | "passive_potential" | "L4.passive_potential"
    ) || category.starts_with("mgroup.")
}
