use super::*;
use std::collections::HashMap;

struct AttachmentCandidateGenerator<'a, 's> {
    bs: &'a [NormalizedBunsetsu],
    ms: &'a [MorphemeToken],
    scopes: &'a [QuoteScope],
    scope_ids: Vec<Option<&'s str>>,
    index: HashMap<&'a str, usize>,
    parents: Vec<Option<usize>>,
    clauses: &'a [SyntacticClause],
}

fn acyclic(parents: &[Option<usize>], dep: usize, mut head: usize) -> bool {
    for _ in 0..parents.len() {
        if head == dep {
            return false;
        }
        let Some(next) = parents[head] else {
            return true;
        };
        head = next;
    }
    false
}

impl AttachmentCandidateGenerator<'_, '_> {
    fn generate(&self, s: usize, sentence: &LogicalSentence) -> Vec<DecisionPoint> {
        let bs = self.bs;
        let mut members = sentence
            .bunsetsu_ids
            .iter()
            .filter_map(|id| self.index.get(id.as_str()).copied())
            .collect::<Vec<_>>();
        members.sort_unstable();
        let predicates = members
            .iter()
            .copied()
            .filter(|&i| bs[i].is_predicate)
            .collect::<Vec<_>>();
        let has = |i: usize, forms: &[&str]| {
            bs[i]
                .morpheme_indices
                .iter()
                .any(|&m| forms.contains(&self.ms[m].surface.as_str()))
        };
        let nominal = |i: usize| {
            matches!(
                bs[i].head_identity.ud_pos,
                UdPos::Noun | UdPos::Propn | UdPos::Pron
            )
        };
        let mut points = Vec::new();
        for &d in &members {
            let b = &bs[d];
            let Some(&orig) = b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| self.index.get(id))
            else {
                continue;
            };
            if !members.contains(&orig) || b.ginza_token_ids.is_empty() {
                continue;
            }
            let Some(&dep) = b.head_morpheme_indices.first() else {
                continue;
            };
            let label = b.dep_label.as_deref().unwrap_or("dep");
            let mut pairs = Vec::new();
            if matches!(label, "acl" | "amod") || b.head_identity.ud_pos == UdPos::Adj {
                for w in members.windows(2) {
                    if d < w[0] && nominal(w[0]) && nominal(w[1]) && has(w[0], &["の"]) {
                        pairs.push(("adnominal_no", w[0], w[1]));
                    }
                }
            }
            if let Some(scope) = self.scope_ids[d] {
                let inside = predicates
                    .iter()
                    .rev()
                    .copied()
                    .find(|&i| self.scope_ids[i] == Some(scope));
                if let Some(a) = inside.filter(|&a| a > d) {
                    let quote = self.scopes.iter().find(|q| q.id == scope).unwrap();
                    if let Some(z) = predicates
                        .iter()
                        .copied()
                        .find(|&i| bs[i].head_morpheme_range[0] >= quote.char_range[1])
                    {
                        if has(a, &["と", "って"])
                            || members
                                .iter()
                                .any(|&i| i > a && i <= z && has(i, &["と", "って"]))
                            || self.scope_ids[orig] != Some(scope)
                            || members.iter().copied().find(|&i| i > d) == Some(a)
                        {
                            pairs.push(("quote", a, z));
                        }
                    }
                }
            }
            if let Some(&near) = predicates.iter().find(|&&i| i > d) {
                let temporal = b.head_identity.entity_label.as_deref().is_some_and(|v| {
                    v.starts_with("Time") || v.starts_with("Date") || v.starts_with("Location")
                }) || b
                    .head_morpheme_indices
                    .iter()
                    .any(|&m| self.ms[m].pos[2].as_deref() == Some("副詞可能"));
                if near == orig && (has(d, &["は", "も"]) || temporal) {
                    if let Some(c) = self
                        .clauses
                        .iter()
                        .find(|c| c.head_bunsetsu_id == bs[near].id && c.kind != ClauseKind::Main)
                    {
                        let parent = self
                            .clauses
                            .iter()
                            .find(|p| Some(&p.id) == c.parent_clause_id.as_ref())
                            .map(|p| &p.head_bunsetsu_id)
                            .or(sentence.root_bunsetsu_id.as_ref());
                        if let Some(&outer) = parent
                            .and_then(|id| self.index.get(id.as_str()))
                            .filter(|&&i| i > near && bs[i].is_predicate)
                        {
                            pairs.push(("cross_clause", near, outer));
                        }
                    }
                }
                if (b.head_identity.ud_pos == UdPos::Adv
                    || has(d, &["が", "を", "に", "で", "から", "へ", "と", "は", "も"]))
                    && bs[near].morpheme_indices.iter().any(|&m| {
                        let surf = self.ms[m].surface.as_str();
                        let pos0 = ids_pos(&self.ms[m]);
                        match surf {
                            "て" | "し" | "たり" => matches!(pos0, "助詞" | "助動詞"),
                            "で" => {
                                pos0 == "助動詞"
                                    || (pos0 == "助詞"
                                        && self.ms[m].pos[1].as_deref() != Some("格助詞"))
                            }
                            _ => false,
                        }
                    })
                {
                    if let Some(&after) = predicates.iter().find(|&&i| i > near) {
                        pairs.push(("coordination", near, after));
                    }
                }
            }
            let mut heads = vec![orig];
            let mut pattern = "";
            for (name, a, z) in pairs {
                if a != orig && z != orig {
                    continue;
                }
                let other = if orig == a { z } else { a };
                if !heads.contains(&other)
                    && members.contains(&other)
                    && clause::is_compatible_scope_target(
                        self.scope_ids[d],
                        self.scope_ids[other],
                        self.scopes,
                    )
                    && acyclic(&self.parents, d, other)
                {
                    if pattern.is_empty() {
                        pattern = name
                    }
                    heads.push(other);
                    if heads.len() == 3 {
                        break;
                    }
                }
            }
            if heads.len() < 2
                || !clause::is_compatible_scope_target(
                    self.scope_ids[d],
                    self.scope_ids[orig],
                    self.scopes,
                )
                || !acyclic(&self.parents, d, orig)
            {
                continue;
            }
            let mut candidate_heads = Vec::new();
            let mut options = Vec::new();
            for h in heads {
                let Some(&m) = bs[h].head_morpheme_indices.first() else {
                    continue;
                };
                let option_id = format!("head_b:{h}:{label}");
                candidate_heads.push(CandidateHeadOption {
                    option_id: option_id.clone(),
                    target_bunsetsu_idx: h,
                    head_morpheme_idx: m,
                    head_char_range: self.ms[m].char_range,
                    deprel: label.into(),
                    is_original: h == orig,
                });
                options.push(DecisionOption {
                    option_id,
                    global_slot_key: None,
                    label: self.ms[m].surface.clone(),
                    gloss: String::new(),
                    is_fallback: h == orig,
                });
            }
            if candidate_heads.len() < 2 || !candidate_heads[0].is_original {
                continue;
            }
            let m = candidate_heads[0].head_morpheme_idx;
            points.push(DecisionPoint {
                routing: Default::default(),
                decision_id: String::new(),
                anchor_id: String::new(),
                analysis_sig: String::new(),
                branch_id: None,
                kind: DecisionKind::RepairAttachment,
                target: DecisionTarget::L7Attachment {
                    bunsetsu_id: b.id.clone(),
                    bunsetsu_idx: d,
                    dep_head_morpheme_idx: dep,
                    current_head_bunsetsu_idx: orig,
                    current_head_morpheme_idx: m,
                    pattern: pattern.into(),
                },
                initial_tier: DecisionTier::FastLocal,
                logical_sentence_idx: s,
                dep_morpheme_range: [dep, dep + 1],
                head_morpheme_range: Some([m, m + 1]),
                target_char_range: self.ms[dep].char_range,
                head_char_range: Some(self.ms[m].char_range),
                candidate_heads,
                quote_depth: 0,
                options,
            });
        }
        points
    }
}

fn ids_pos(m: &MorphemeToken) -> &str {
    m.pos[0].as_deref().unwrap_or("")
}

impl Pipeline<'_> {
    pub fn repair_attachments(
        &mut self,
        ms: &[MorphemeToken],
        ids: &[TokenIdentity],
        bs: &mut [NormalizedBunsetsu],
        scopes: &[QuoteScope],
        sentences: &[LogicalSentence],
        clauses: &[SyntacticClause],
    ) -> bool {
        let index: HashMap<&str, usize> = bs
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let parents: Vec<Option<usize>> = bs
            .iter()
            .map(|b| {
                b.dep_target_bunsetsu_id
                    .as_deref()
                    .and_then(|id| index.get(id).copied())
            })
            .collect();
        let generator = AttachmentCandidateGenerator {
            bs,
            ms,
            scopes,
            clauses,
            scope_ids: bs
                .iter()
                .map(|b| clause::effective_quote_scope(b, scopes, ms, ids).map(|q| q.id.as_str()))
                .collect(),
            index,
            parents,
        };
        let points = sentences
            .iter()
            .enumerate()
            .flat_map(|(i, s)| generator.generate(i, s))
            .collect();
        let range = self.decide(points);
        if !self.engine.repair_enabled() {
            return false;
        }
        let AttachmentCandidateGenerator {
            scope_ids,
            mut parents,
            ..
        } = generator;
        let mut changed = false;
        for record in &mut self.artifact.decisions[range] {
            let p = &record.point;
            let DecisionTarget::L7Attachment {
                bunsetsu_idx: d, ..
            } = p.target
            else {
                continue;
            };
            let Some(out) = record.outcome.as_ref().filter(|o| o.confidence >= 0.90) else {
                continue;
            };
            let Some(head) = p
                .candidate_heads
                .iter()
                .find(|h| h.option_id == out.selected_option_id && !h.is_original)
            else {
                continue;
            };
            let h = head.target_bunsetsu_idx;
            let members = &sentences[p.logical_sentence_idx].bunsetsu_ids;
            if members.contains(&bs[d].id)
                && members.contains(&bs[h].id)
                && clause::is_compatible_scope_target(scope_ids[d], scope_ids[h], scopes)
                && acyclic(&parents, d, h)
            {
                parents[d] = Some(h);
                bs[d].dep_target_bunsetsu_id = Some(bs[h].id.clone());
                bs[d].adjustments.push(format!("l10:{}", p.decision_id));
                record.applied = true;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phrase::{AnalysisStatus, BunsetsuAttachments, GrammaticalIdentity};

    #[test]
    fn coordination_supports_voiced_de_continuative() {
        let ms = vec![
            MorphemeToken {
                id: "m0".into(),
                source_index: 0,
                surface: "本".into(),
                char_range: [0, 1],
                pos: [Some("名詞".into()), None, None, None],
                lemma: Some("本".into()),
                reading: None,
                query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m1".into(),
                source_index: 1,
                surface: "を".into(),
                char_range: [1, 2],
                pos: [Some("助詞".into()), Some("格助詞".into()), None, None],
                lemma: Some("を".into()),
                reading: None,
                query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m2".into(),
                source_index: 2,
                surface: "読ん".into(),
                char_range: [2, 4],
                pos: [Some("動詞".into()), None, None, None],
                lemma: Some("読む".into()),
                reading: None,
                query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m3".into(),
                source_index: 3,
                surface: "で".into(),
                char_range: [4, 5],
                pos: [Some("助詞".into()), Some("接続助詞".into()), None, None],
                lemma: Some("て".into()),
                reading: None,
                query_forms: Vec::new(),
            },
            MorphemeToken {
                id: "m4".into(),
                source_index: 4,
                surface: "寝た".into(),
                char_range: [5, 7],
                pos: [Some("動詞".into()), None, None, None],
                lemma: Some("寝る".into()),
                reading: None,
                query_forms: Vec::new(),
            },
        ];
        let bs = vec![
            NormalizedBunsetsu {
                id: "nb0".into(),
                char_range: [0, 2],
                morpheme_indices: vec![0, 1],
                ginza_token_ids: vec!["t0".into()],
                head_morpheme_range: [0, 1],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, Vec::new()),
                attachments: BunsetsuAttachments::default(),
                is_predicate: false,
                dep_target_bunsetsu_id: Some("nb1".into()),
                dep_label: Some("obj".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "nb1".into(),
                char_range: [2, 5],
                morpheme_indices: vec![2, 3],
                ginza_token_ids: vec!["t2".into()],
                head_morpheme_range: [2, 4],
                head_morpheme_indices: vec![2],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, Vec::new()),
                attachments: BunsetsuAttachments::default(),
                is_predicate: true,
                dep_target_bunsetsu_id: Some("nb2".into()),
                dep_label: Some("advcl".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "nb2".into(),
                char_range: [5, 7],
                morpheme_indices: vec![4],
                ginza_token_ids: vec!["t4".into()],
                head_morpheme_range: [5, 7],
                head_morpheme_indices: vec![4],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, Vec::new()),
                attachments: BunsetsuAttachments::default(),
                is_predicate: true,
                dep_target_bunsetsu_id: None,
                dep_label: Some("ROOT".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            },
        ];
        let sentence = LogicalSentence {
            id: "ls0".into(),
            char_range: [0, 7],
            text_ranges: vec![[0, 7]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into()],
            root_bunsetsu_id: Some("nb2".into()),
            reconstructed: false,
            diagnostics: Vec::new(),
        };
        let index: HashMap<&str, usize> = bs
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let generator = AttachmentCandidateGenerator {
            bs: &bs,
            ms: &ms,
            scopes: &[],
            clauses: &[],
            scope_ids: vec![None, None, None],
            index,
            parents: vec![Some(1), Some(2), None],
        };
        let points = generator.generate(0, &sentence);
        assert_eq!(points.len(), 1);
        match &points[0].target {
            DecisionTarget::L7Attachment { pattern, .. } => assert_eq!(pattern, "coordination"),
            other => panic!("unexpected target: {other:?}"),
        }
    }
}
