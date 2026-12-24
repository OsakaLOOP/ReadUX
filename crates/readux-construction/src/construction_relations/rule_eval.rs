//! L9 声明式关系规则评估器。

use super::lexicon::*;
use super::{RelContext, RelEvalInput};
use crate::{
    construction::{
        expr::{AtomPredicate, CompiledExpr, ValueMatcher},
        BranchResolution, RelationExplanation, RelationMatchSpec, RelationRuleSpec,
        RelationSuppressionSpec, RelationTargetKind,
    },
    phrase::{AnalysisStatus, BasicArgumentRole, BasicCaseMarkerKind, UdPos},
};

impl<'a> RelContext<'a> {
    // ========================================================================
    // 四、声明式规则评估器
    // ========================================================================

    pub(super) fn select_rule(&self, eval: &RelEvalInput<'_>) -> Option<&'a RelationRuleSpec> {
        self.rules
            .iter()
            .find(|rule| rule.target_kind == eval.target_kind && self.rule_matches(&rule.r#match, eval))
    }

    fn rule_matches(&self, m: &RelationMatchSpec, eval: &RelEvalInput<'_>) -> bool {
        if let Some(tk) = m.target_kind.as_deref() {
            let expected = match tk {
                "case_relation" => Some(RelationTargetKind::CaseRelation),
                "modification" => Some(RelationTargetKind::Modification),
                "coordination" => Some(RelationTargetKind::Coordination),
                "clause_link" => Some(RelationTargetKind::ClauseLink),
                "bunsetsu_dep" => Some(RelationTargetKind::BunsetsuDep),
                _ => None,
            };
            if expected != Some(eval.target_kind) {
                return false;
            }
        }
        if let Some(mk) = m.marker_kind.as_deref() {
            let matches_mk = match mk {
                "zero_marked" => {
                    eval.marker_kind == Some(BasicCaseMarkerKind::ZeroMarked)
                        || eval.eff_marker.is_empty()
                }
                "simple_case" => eval.marker_kind == Some(BasicCaseMarkerKind::SimpleCase),
                "topic_focus" => eval.marker_kind == Some(BasicCaseMarkerKind::TopicFocus),
                "compound_case" => eval.marker_kind == Some(BasicCaseMarkerKind::CompoundCase),
                _ => false,
            };
            if !matches_mk {
                return false;
            }
        }

        if let Some(min_l) = m.min_layers {
            if eval.stack.len() < min_l {
                return false;
            }
        }

        if let Some(surf) = m.stack_surface.as_deref() {
            if eval.eff_marker != surf {
                return false;
            }
        }

        if let Some(pref) = m.stack_prefix.as_deref() {
            if !eval.eff_marker.starts_with(pref) {
                return false;
            }
        }

        if let Some(suf) = m.stack_suffix.as_deref() {
            if !eval.eff_marker.ends_with(suf) {
                return false;
            }
        }

        if let Some(pp) = m.primary_particle.as_deref() {
            if eval.stack.len() >= 2 {
                return false;
            }
            if eval.primary_particle.as_deref() != Some(pp) {
                return false;
            }
        }

        if let Some(method_str) = m.method.as_deref() {
            let cur_method = eval.method.map(mod_method_name);
            if cur_method != Some(method_str) {
                return false;
            }
        }

        if !m.markers.is_empty() || !m.l4_op_kinds.is_empty() {
            let marker_hit = !m.markers.is_empty()
                && m.markers.iter().any(|pat| {
                    match m.marker_mode.as_deref().unwrap_or("exact") {
                        "suffix" => eval.eff_marker.ends_with(pat.as_str()),
                        "prefix" => eval.eff_marker.starts_with(pat.as_str()),
                        "contains" => eval.eff_marker.contains(pat.as_str()),
                        _ => eval.eff_marker == pat.as_str(),
                    }
                });
            let op_hit = !m.l4_op_kinds.is_empty()
                && eval
                    .arg_ops
                    .iter()
                    .any(|op| m.l4_op_kinds.iter().any(|req| op == req || (req.ends_with('*') && op.contains(req.trim_end_matches('*')))));
            if !marker_hit && !op_hit {
                return false;
            }
        }

        if !m.dep_labels.is_empty() {
            let Some(dl) = eval.dep_label else {
                return false;
            };
            if !m.dep_labels.iter().any(|d| d == dl) {
                return false;
            }
        }

        if let Some(compiled) = &m.compiled_condition {
            if !self.eval_compiled_expr(compiled, eval) {
                return false;
            }
        }

        true
    }

    /// L9 阶段一：求值规则声明的 `suppressions`，命中首条时返回对应抑制规格（含 `id` 与可选 `divert_to`）。
    pub(super) fn check_suppressions<'r>(
        &self,
        rule: &'r RelationRuleSpec,
        eval: &RelEvalInput<'_>,
    ) -> Option<&'r RelationSuppressionSpec> {
        for sup in &rule.suppressions {
            if sup
                .compiled_when
                .as_ref()
                .is_some_and(|compiled| self.eval_compiled_expr(compiled, eval))
            {
                return Some(sup);
            }
        }
        None
    }

    fn match_value(matcher: &ValueMatcher, value: &str) -> bool {
        match matcher {
            ValueMatcher::Equals(expected) => value == expected,
            ValueMatcher::InList(list) => list.iter().any(|x| x == value),
            ValueMatcher::InLexicon(name) => crate::lexicon::in_any_set(name, value),
        }
    }

    fn match_prefix(matcher: &ValueMatcher, value: &str) -> bool {
        match matcher {
            ValueMatcher::Equals(expected) => value.starts_with(expected.as_str()),
            ValueMatcher::InList(list) => list.iter().any(|x| value.starts_with(x.as_str())),
            ValueMatcher::InLexicon(name) => crate::lexicon::in_any_set(name, value),
        }
    }

    pub(super) fn eval_compiled_expr(&self, expr: &CompiledExpr, eval: &RelEvalInput<'_>) -> bool {
        match expr {
            CompiledExpr::True => true,
            CompiledExpr::Not(inner) => !self.eval_compiled_expr(inner, eval),
            CompiledExpr::And(items) => items.iter().all(|e| self.eval_compiled_expr(e, eval)),
            CompiledExpr::Or(items) => items.iter().any(|e| self.eval_compiled_expr(e, eval)),
            CompiledExpr::Atom(atom) => self.eval_atom_predicate(atom, eval),
        }
    }

    fn eval_atom_predicate(&self, atom: &AtomPredicate, eval: &RelEvalInput<'_>) -> bool {
        match atom {
            AtomPredicate::Role(m) => eval.cr_role.is_some_and(|r| {
                let rname = match r {
                    BasicArgumentRole::Subject => "subject",
                    BasicArgumentRole::Topic => "topic",
                    BasicArgumentRole::DirectObject => "direct_object",
                    BasicArgumentRole::IndirectTarget => "indirect_target",
                    BasicArgumentRole::Oblique => "oblique",
                    BasicArgumentRole::QuoteComplement => "quote_complement",
                    BasicArgumentRole::CompoundOblique => "compound_oblique",
                };
                Self::match_value(m, rname)
            }),
            AtomPredicate::MarkerIsEmpty => eval.eff_marker.is_empty(),
            AtomPredicate::MarkerKind(m) => eval.marker_kind.is_some_and(|mk| {
                let kname = match mk {
                    BasicCaseMarkerKind::ZeroMarked => "zero_marked",
                    BasicCaseMarkerKind::SimpleCase => "simple_case",
                    BasicCaseMarkerKind::TopicFocus => "topic_focus",
                    BasicCaseMarkerKind::CompoundCase => "compound_case",
                };
                Self::match_value(m, kname)
            }),
            AtomPredicate::MarkerSurface(m) => Self::match_value(m, &eval.eff_marker),
            AtomPredicate::MarkerSurfaceEndsWith(suf) => eval.eff_marker.ends_with(suf.as_str()),
            AtomPredicate::MarkerIsToiuAppositive => {
                let case_surf: String = eval
                    .arg_b
                    .attachments
                    .case_morpheme_indices
                    .iter()
                    .map(|&m| self.morphemes[m].surface.as_str())
                    .collect();
                crate::phrase::is_toiu_appositive_surface(&case_surf)
            }
            AtomPredicate::StackLenEq(n) => eval.stack.len() == *n,
            AtomPredicate::StackOuterRole(m) => eval
                .stack
                .last()
                .is_some_and(|l| Self::match_value(m, &l.role)),
            AtomPredicate::StackHasRole(role) => {
                eval.stack.iter().any(|l| l.role == role.as_str())
            }
            AtomPredicate::PredLemma(m) => Self::match_value(m, &eval.head_lemma),
            AtomPredicate::PredSurface(m) => Self::match_value(m, eval.target_surface),
            AtomPredicate::PredEntityPrefix(m) => {
                eval.head_entity.is_some_and(|ent| Self::match_prefix(m, ent))
            }
            AtomPredicate::PredL4HasOp(m) => eval
                .pred_ops
                .iter()
                .any(|op| Self::match_value(m, op)),
            AtomPredicate::DepTargetLemma(m) => eval
                .arg_b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| self.bunsetsu_by_id.get(id).copied())
                .map(|b| self.bunsetsu_head_lemma(b))
                .is_some_and(|l| Self::match_value(m, &l)),
            AtomPredicate::ArgLemma(m) => Self::match_value(m, &eval.arg_lemma),
            AtomPredicate::ArgLemmaEndsWithLexicon(name) => {
                crate::lexicon::ends_with_semantic(name, &eval.arg_lemma)
                    || eval
                        .arg_b
                        .head_morpheme_indices
                        .iter()
                        .any(|&idx| crate::lexicon::ends_with_semantic(name, self.lemma(idx)))
            }
            AtomPredicate::ArgSurface(m) => Self::match_value(m, eval.source_surface),
            AtomPredicate::ArgSurfaceStartsWith(m) => match m {
                ValueMatcher::Equals(p) => eval.source_surface.starts_with(p.as_str()),
                ValueMatcher::InList(list) => {
                    list.iter().any(|p| eval.source_surface.starts_with(p.as_str()))
                }
                ValueMatcher::InLexicon(name) => {
                    crate::lexicon::in_any_set(name, eval.source_surface)
                }
            },
            AtomPredicate::ArgSurfaceEndsWithLexicon(name) => {
                crate::lexicon::ends_with_semantic(name, eval.source_surface)
            }
            AtomPredicate::ArgSurfaceContainsLexicon(name) => {
                crate::lexicon::contains_semantic(name, eval.source_surface)
            }
            AtomPredicate::ArgPos(m) => {
                let ud = format!("{:?}", eval.arg_b.head_identity.ud_pos);
                let ud_upper = ud.to_ascii_uppercase();
                Self::match_value(m, &ud)
                    || Self::match_value(m, &ud_upper)
                    || eval.arg_b.head_morpheme_indices.iter().any(|&idx| {
                        self.morphemes[idx]
                            .pos[0]
                            .as_deref()
                            .is_some_and(|p| Self::match_value(m, p))
                    })
            }
            AtomPredicate::ArgPosSub1(m) => eval.arg_b.head_morpheme_indices.iter().any(|&idx| {
                self.morphemes[idx]
                    .pos[1]
                    .as_deref()
                    .is_some_and(|p| Self::match_value(m, p))
            }),
            AtomPredicate::ArgPosSub2(m) => eval
                .arg_b
                .head_morpheme_indices
                .iter()
                .any(|&idx| Self::match_value(m, self.pos_sub2(idx))),
            AtomPredicate::ArgDepLabel(m) => {
                eval.dep_label.is_some_and(|dl| Self::match_value(m, dl))
            }
            AtomPredicate::ArgEntityPrefix(m) => {
                eval.arg_entity.is_some_and(|ent| Self::match_prefix(m, ent))
            }
            AtomPredicate::ArgEntity(m) => {
                eval.arg_entity.is_some_and(|ent| Self::match_value(m, ent))
            }
            AtomPredicate::ArgHeadCformPrefix(m) => eval
                .arg_b
                .head_morpheme_indices
                .iter()
                .any(|&idx| Self::match_prefix(m, self.cform(idx))),
            AtomPredicate::ArgLastCformPrefix(m) => {
                let last_non_punct = eval
                    .arg_b
                    .morpheme_indices
                    .iter()
                    .rev()
                    .copied()
                    .find(|&idx| {
                        !matches!(self.morphemes[idx].pos[0].as_deref(), Some("補助記号" | "記号"))
                    });
                last_non_punct.is_some_and(|idx| Self::match_prefix(m, self.cform(idx)))
            }
            AtomPredicate::ArgLastPos(m) => {
                let last_non_punct = eval
                    .arg_b
                    .morpheme_indices
                    .iter()
                    .rev()
                    .copied()
                    .find(|&idx| {
                        !matches!(self.morphemes[idx].pos[0].as_deref(), Some("補助記号" | "記号"))
                    });
                last_non_punct.is_some_and(|idx| {
                    self.morphemes[idx]
                        .pos[0]
                        .as_deref()
                        .is_some_and(|p| Self::match_value(m, p))
                })
            }
            AtomPredicate::ArgLastSurfaceEndsWith(suf) => {
                let last_non_punct = eval
                    .arg_b
                    .morpheme_indices
                    .iter()
                    .rev()
                    .copied()
                    .find(|&idx| {
                        !matches!(self.morphemes[idx].pos[0].as_deref(), Some("補助記号" | "記号"))
                    });
                last_non_punct.is_some_and(|idx| self.morphemes[idx].surface.ends_with(suf.as_str()))
            }
            AtomPredicate::ArgEndsContent(m) => eval
                .arg_b
                .morpheme_indices
                .iter()
                .rev()
                .find(|&&idx| {
                    !eval.arg_b.attachments.case_morpheme_indices.contains(&idx)
                        && !eval.arg_b.attachments.punctuation_indices.contains(&idx)
                })
                .is_some_and(|&idx| Self::match_value(m, &self.morphemes[idx].surface)),
            AtomPredicate::ArgL4HasOp(op) => eval.arg_ops.iter().any(|k| *k == op.as_str()),
            AtomPredicate::ArgL4HasInsertion(surf) => {
                let Some(chain_id) = eval.arg_b.head_chain_id.as_deref() else {
                    return false;
                };
                self.chain_by_id
                    .get(chain_id)
                    .and_then(|&idx| self.morphology.chains.get(idx))
                    .is_some_and(|ch| {
                        ch.operators.iter().any(|op| {
                            (op.kind == "insertion" || op.executor == "insertion")
                                && (op.source_morpheme_range[0]..op.source_morpheme_range[1])
                                    .any(|m| {
                                        self.morphemes
                                            .get(m)
                                            .is_some_and(|tok| tok.surface == *surf)
                                    })
                        })
                    })
            }
            AtomPredicate::ArgHasFollowingAux => {
                let last_case_m = eval.arg_b.attachments.case_morpheme_indices.iter().copied().max();
                eval.arg_b
                    .attachments
                    .auxiliary_morpheme_indices
                    .iter()
                    .any(|&am| last_case_m.is_some_and(|cm| am > cm))
            }
            AtomPredicate::ArgHasAux => {
                !eval.arg_b.attachments.auxiliary_morpheme_indices.is_empty()
            }
            AtomPredicate::ArgHasFinalParticle => {
                !eval.arg_b.attachments.final_particle_indices.is_empty()
            }
            AtomPredicate::ArgHasAuxSurface(m) => eval
                .arg_b
                .attachments
                .auxiliary_morpheme_indices
                .iter()
                .any(|&idx| Self::match_value(m, &self.morphemes[idx].surface)),
            AtomPredicate::ArgHasPunct(m) => eval
                .arg_b
                .attachments
                .punctuation_indices
                .iter()
                .any(|&idx| Self::match_value(m, &self.morphemes[idx].surface)),
            AtomPredicate::ArgIsQuantifier => {
                eval.arg_b.head_identity.ud_pos == UdPos::Num
                    || eval.arg_entity.is_some_and(|e| {
                        e.starts_with("Numex")
                            || e.starts_with("Money")
                            || e.starts_with("Period")
                            || e.starts_with("N_")
                            || e == "Frequency"
                    })
                    || eval.arg_b.head_morpheme_indices.iter().any(|&m| {
                        self.morphemes[m].pos[1].as_deref() == Some("数詞")
                            || self.morphemes[m].pos[2].as_deref() == Some("助数詞可能")
                    })
                    || eval.source_surface.starts_with('幾')
                    || eval.source_surface.starts_with("いく")
                    || matches!(
                        eval.source_surface,
                        "二度" | "二度目" | "二つ" | "一つ" | "一人" | "ひとり"
                    )
            }
            AtomPredicate::ArgIsPredicate => eval.arg_b.is_predicate,
            AtomPredicate::ArgIsInflectablePredicate => {
                eval.arg_b.head_identity.ud_pos.is_inflectable_predicate()
            }
            AtomPredicate::ArgIsNegative => self.bunsetsu_is_negative(eval.arg_b),
            AtomPredicate::ArgIsMannerNi => is_manner_ni_argument(
                self,
                eval.arg_b,
                eval.source_surface,
                &eval.arg_lemma,
                eval.arg_entity,
                &eval.head_lemma,
            ),
            AtomPredicate::ArgIsAdverbialNi => {
                let first_m = eval
                    .arg_b
                    .attachments
                    .case_morpheme_indices
                    .first()
                    .copied();
                first_m.is_some_and(|fm| {
                    fm > 0 && {
                        let prev = &self.morphemes[fm - 1];
                        let prev_pos0 = prev.pos[0].as_deref().unwrap_or("");
                        let prev_lemma = prev.lemma.as_deref().unwrap_or("");
                        (prev.surface == "に"
                            && prev_pos0 == "助動詞"
                            && matches!(prev_lemma, "だ" | "ようだ")
                            && (eval.arg_b.head_identity.ud_pos == UdPos::Adj
                                || eval.arg_b.head_morpheme_indices.iter().any(|&hm| {
                                    matches!(
                                        self.morphemes[hm].pos[0].as_deref(),
                                        Some("形状詞")
                                    ) || matches!(
                                        self.morphemes[hm].pos[2].as_deref(),
                                        Some("形状詞可能" | "副詞可能")
                                    ) || matches!(
                                        self.morphemes[hm].surface.as_str(),
                                        "よう" | "様" | "そう"
                                    )
                                })))
                            || prev_pos0 == "副詞"
                            || eval.arg_b.head_identity.ud_pos == UdPos::Adv
                            || (prev_pos0 == "形容詞"
                                && prev.surface.ends_with('く')
                                && !matches!(
                                    eval.head_lemma.as_str(),
                                    "ある" | "有る" | "ない" | "無い" | "おる" | "居る" | "ござる"
                                ))
                    }
                })
            }
            AtomPredicate::PredIsNegative => {
                eval.head_b.is_some_and(|hb| self.bunsetsu_is_negative(hb))
            }
            AtomPredicate::PredIsPast => eval.head_b.is_some_and(|hb| self.bunsetsu_is_past(hb)),
            AtomPredicate::PredIsPredicate => eval.head_b.is_some_and(|hb| hb.is_predicate),
            AtomPredicate::PredIsNominal => eval
                .head_b
                .is_some_and(|hb| hb.head_identity.ud_pos.is_nominal()),
            AtomPredicate::PredIsAbsent => eval.head_b.is_none(),
            AtomPredicate::PredIsStativeShitaOrShite => eval.head_b.is_some_and(|hb| {
                hb.head_morpheme_indices.iter().any(|&hm| {
                    matches!(self.morphemes[hm].lemma.as_deref(), Some("する" | "為る"))
                        && self.morphemes[hm].surface == "し"
                }) && hb.morpheme_indices.iter().any(|&m_idx| {
                    matches!(
                        self.morphemes[m_idx].surface.as_str(),
                        "た" | "だ" | "て" | "で"
                    )
                })
            }),
            AtomPredicate::PredHasWoObject => {
                let has_wo_in_b = |b: &crate::phrase::NormalizedBunsetsu| -> bool {
                    (b.dep_label.as_deref() == Some("obj")
                        || b.attachments
                            .case_morpheme_indices
                            .iter()
                            .any(|&m| self.morphemes[m].surface == "を"))
                        && !b.attachments.case_morpheme_indices.iter().any(|&m| {
                            self.phrase
                                .token_identities
                                .get(m)
                                .is_some_and(|ti| ti.identity.has_subkind("compound_case_head"))
                        })
                };
                let direct_wo = eval.head_b.is_some_and(|hb| {
                    self.phrase.bunsetsu.iter().any(|b| {
                        b.dep_target_bunsetsu_id.as_deref() == Some(hb.id.as_str())
                            && has_wo_in_b(b)
                    })
                });
                if direct_wo {
                    true
                } else if let Some(hb) = eval.head_b {
                    let arg_pos = self
                        .phrase
                        .bunsetsu
                        .iter()
                        .position(|b| b.id == eval.arg_b.id);
                    let arg_sent = self.phrase.logical_sentences.iter().position(|ls| {
                        ls.bunsetsu_ids.iter().any(|id| id == &eval.arg_b.id)
                    });
                    let head_sent = self
                        .phrase
                        .logical_sentences
                        .iter()
                        .position(|ls| ls.bunsetsu_ids.iter().any(|id| id == &hb.id));
                    arg_sent.is_some()
                        && arg_sent == head_sent
                        && arg_pos.is_some_and(|pos| {
                            (0..pos)
                                .rev()
                                .take_while(|&i| {
                                    let bi = &self.phrase.bunsetsu[i];
                                    !bi.is_predicate
                                        && self.phrase.logical_sentences[arg_sent.unwrap()]
                                            .bunsetsu_ids
                                            .iter()
                                            .any(|id| id == &bi.id)
                                })
                                .any(|i| has_wo_in_b(&self.phrase.bunsetsu[i]))
                        })
                } else {
                    false
                }
            }
            AtomPredicate::NextBunsetsuHeadLemma(m) => self
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.char_range[0] >= eval.arg_b.char_range[1])
                .is_some_and(|nb| {
                    let hl = self.bunsetsu_head_lemma(nb);
                    Self::match_value(m, &hl)
                }),
            AtomPredicate::NextBunsetsuHeadSurface(m) => self
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.char_range[0] >= eval.arg_b.char_range[1])
                .is_some_and(|nb| {
                    nb.head_morpheme_indices
                        .iter()
                        .any(|&idx| Self::match_value(m, &self.morphemes[idx].surface))
                }),
            AtomPredicate::NextBunsetsuSurface(m) => self
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.char_range[0] >= eval.arg_b.char_range[1])
                .is_some_and(|nb| {
                    let s = self.slice(nb.char_range);
                    Self::match_value(m, &s)
                }),
            AtomPredicate::ClauseHasInterveningParticle(particle) => {
                eval.head_b.is_some_and(|hb| {
                    self.phrase.bunsetsu.iter().any(|b| {
                        b.char_range[0] >= eval.arg_b.char_range[1]
                            && b.char_range[1] <= hb.char_range[0]
                            && b.attachments
                                .case_morpheme_indices
                                .iter()
                                .any(|&m| self.morphemes[m].surface == *particle)
                    })
                })
            }
            AtomPredicate::InQuoteScope => self
                .phrase
                .quote_scopes
                .iter()
                .any(|q| q.char_range[0] <= eval.arg_b.char_range[0] && eval.arg_b.char_range[1] <= q.char_range[1]),
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_explanation_from_rule(
        &self,
        rule: &RelationRuleSpec,
        eval: &RelEvalInput<'_>,
        id: String,
        l7_ref_id: String,
        representative_surface: String,
        representative_range: [usize; 2],
        representative_morpheme_indices: Vec<usize>,
        source_range: [usize; 2],
        source_morpheme_indices: Vec<usize>,
        target_range: [usize; 2],
        target_morpheme_indices: Vec<usize>,
        include_stack: bool,
    ) -> RelationExplanation {
        let particle_stack = if include_stack {
            eval.stack.to_vec()
        } else {
            Vec::new()
        };
        let mut short_label = rule.short_label.clone();
        let mut refined_role_title = rule.refined_role_title.clone();
        let mut preserves_l7_label = rule.preserves_l7_label;
        let mut clause_relation_kind = rule.clause_relation_kind;
        let mut resolved_sense_id = rule.default_sense_id.clone();
        let mut candidate_sense_ids: Vec<String> = Vec::new();
        let mut status = AnalysisStatus::Observed;
        let mut matched_branch_tag: Option<String> = None;
        let mut matched_branch_id: Option<String> = None;

        let mut hard = false;
        for branch in &rule.sense_branches {
            let cond_ok = branch
                .compiled_when
                .as_ref()
                .is_none_or(|compiled| self.eval_compiled_expr(compiled, eval));
            if cond_ok {
                hard = match branch.resolution {
                    Some(BranchResolution::Hard) => true,
                    Some(BranchResolution::Candidate) => false,
                    None => rule.disambiguation_pool.as_ref().is_some_and(|pool| {
                        branch
                            .when
                            .as_ref()
                            .is_some_and(|w| pool.hard_branches.contains(w))
                    }),
                };
                matched_branch_id = branch
                    .id
                    .clone()
                    .or_else(|| branch.sense_id.clone());
                if let Some(dyn_lbl) = branch.dynamic_short_label.as_deref() {
                    if let Some(resolved_lbl) = resolve_dynamic_short_label(dyn_lbl, eval, &rule.short_label) {
                        short_label = resolved_lbl;
                    }
                }
                if let Some(sl) = &branch.short_label {
                    short_label = sl.clone();
                }
                if let Some(rt) = &branch.refined_role_title {
                    refined_role_title = rt.clone();
                }
                if let Some(pres) = branch.preserves_l7_label {
                    preserves_l7_label = pres;
                }
                if let Some(crk) = branch.clause_relation_kind {
                    clause_relation_kind = Some(crk);
                }
                if branch.sense_id.is_some() {
                    resolved_sense_id = branch.sense_id.clone();
                }
                if !branch.candidate_sense_ids.is_empty() {
                    candidate_sense_ids = branch.candidate_sense_ids.clone();
                }
                if let Some(st) = branch.status {
                    status = st;
                } else if !candidate_sense_ids.is_empty() {
                    status = AnalysisStatus::Candidate;
                }
                matched_branch_tag = branch.sense_id.clone().or_else(|| branch.when.clone());
                break;
            }
        }

        let parallel = rule.display_mode.as_deref() == Some("parallel");
        if parallel && !hard {
            resolved_sense_id = None;
        }
        let mut resolution_kind = crate::disambiguation::SenseResolutionKind::Monosemous;
        let mut sense_scores = Vec::new();
        if parallel || rule.deterministic {
            candidate_sense_ids.clear();
            status = AnalysisStatus::Observed;
            resolution_kind = if parallel && !hard {
                crate::disambiguation::SenseResolutionKind::UnscoredAmbiguous
            } else if hard || (rule.deterministic && resolved_sense_id.is_some()) {
                crate::disambiguation::SenseResolutionKind::RuleDeterministic
            } else {
                crate::disambiguation::SenseResolutionKind::Monosemous
            };
        } else if let Some(pool) = &rule.disambiguation_pool {
            if hard {
                candidate_sense_ids.clear();
                status = AnalysisStatus::Observed;
                resolution_kind = crate::disambiguation::SenseResolutionKind::RuleDeterministic;
                sense_scores = pool.unscored_visible_scores(resolved_sense_id.as_deref());
            } else {
                candidate_sense_ids = pool.candidates(&mut resolved_sense_id);
                status = AnalysisStatus::Candidate;
                resolution_kind = crate::disambiguation::SenseResolutionKind::UnscoredAmbiguous;
                sense_scores = pool.unscored_visible_scores(resolved_sense_id.as_deref());
            }
        }
        let related_l4_operator_ids =
            self.collect_related_l4_ops(&eval.arg_b.morpheme_indices, &rule.related_l4_ops);

        let mut evidence = vec![format!("rule:{}", rule.id)];
        if let Some(tag) = matched_branch_tag {
            evidence.push(format!("branch:{tag}"));
        }
        if !particle_stack.is_empty() {
            let layer_summary = particle_stack
                .iter()
                .map(|l| format!("{}({})", l.surface, l.role))
                .collect::<Vec<_>>()
                .join("+");
            evidence.push(format!("particle_stack:{layer_summary}"));
        }

        RelationExplanation {
            id,
            target_kind: rule.target_kind,
            l7_ref_id,
            entry_id: rule.entry_id.clone(),
            short_label,
            refined_role_title,
            preserves_l7_label,
            status,
            resolved_sense_id,
            matched_branch_id,
            candidate_sense_ids,
            resolution_kind,
            confidence: None,
            sense_scores,
            representative_surface,
            representative_range,
            representative_morpheme_indices,
            source_surface: eval.source_surface.to_string(),
            source_range,
            source_morpheme_indices,
            target_surface: eval.target_surface.to_string(),
            target_range,
            target_morpheme_indices,
            particle_stack,
            related_l4_operator_ids,
            related_occurrence_id: None,
            clause_relation_kind,
            evidence,
        }
    }
}
