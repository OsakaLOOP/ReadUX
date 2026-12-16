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
        } else if let Some(cond) = m.condition.as_deref() {
            if !self.eval_condition(cond, eval) {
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
            let hit = if let Some(compiled) = &sup.compiled_when {
                self.eval_compiled_expr(compiled, eval)
            } else {
                self.eval_condition(&sup.when, eval)
            };
            if hit {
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
            AtomPredicate::True => true,
            AtomPredicate::PredLemma(m) => Self::match_value(m, &eval.head_lemma),
            AtomPredicate::ArgLemma(m) => Self::match_value(m, &eval.arg_lemma),
            AtomPredicate::ArgSurface(m) => Self::match_value(m, eval.source_surface),
            AtomPredicate::ArgSurfaceEndsWithLexicon(name) => {
                crate::lexicon::ends_with_semantic(name, eval.source_surface)
            }
            AtomPredicate::ArgSurfaceContainsLexicon(name) => {
                crate::lexicon::contains_semantic(name, eval.source_surface)
            }
            AtomPredicate::ArgPos(m) => {
                let ud = format!("{:?}", eval.arg_b.head_identity.ud_pos);
                Self::match_value(m, &ud)
                    || eval.arg_b.head_morpheme_indices.iter().any(|&idx| {
                        self.morphemes[idx]
                            .pos[0]
                            .as_deref()
                            .is_some_and(|p| Self::match_value(m, p))
                    })
            }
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
            AtomPredicate::ArgIsQuantifier => self.eval_atomic_condition("arg_quantifier_to", eval),
            AtomPredicate::ArgIsPredicate => eval.arg_b.is_predicate,
            AtomPredicate::PredIsNegative => {
                eval.head_b.is_some_and(|hb| self.bunsetsu_is_negative(hb))
            }
            AtomPredicate::PredIsPast => eval.head_b.is_some_and(|hb| self.bunsetsu_is_past(hb)),
            AtomPredicate::PredIsPredicate => eval.head_b.is_some_and(|hb| hb.is_predicate),
            AtomPredicate::PredIsAbsent => eval.head_b.is_none(),
            AtomPredicate::NextBunsetsuHeadLemma(m) => self
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.char_range[0] >= eval.arg_b.char_range[1])
                .is_some_and(|nb| {
                    let hl = self.bunsetsu_head_lemma(nb);
                    Self::match_value(m, &hl)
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
            AtomPredicate::Legacy(name) => self.eval_atomic_condition(name, eval),
        }
    }

    fn eval_condition(&self, expr: &str, eval: &RelEvalInput<'_>) -> bool {
        let trimmed = expr.trim();
        if trimmed.is_empty() || trimmed == "default" {
            return true;
        }
        // 支持 `|` 与 `&` 及 `!` 逻辑组合（`|` 优先级低于 `&`）
        if trimmed.contains('|') {
            return trimmed.split('|').any(|part| self.eval_condition(part, eval));
        }
        if trimmed.contains('&') {
            return trimmed.split('&').all(|part| self.eval_condition(part, eval));
        }
        if let Some(inner) = trimmed.strip_prefix('!') {
            return !self.eval_atomic_condition(inner.trim(), eval);
        }
        self.eval_atomic_condition(trimmed, eval)
    }

    fn eval_atomic_condition(&self, cond: &str, eval: &RelEvalInput<'_>) -> bool {
        match cond {
            "arg_animate" => {
                eval.arg_entity
                    .is_some_and(|e| e.starts_with("Person") || e.starts_with("Organization"))
                    || eval.arg_b.head_identity.ud_pos == UdPos::Pron
            }
            "arg_person_entity" => eval.arg_entity.is_some_and(|e| e.starts_with("Person")),
            "arg_pron" => eval.arg_b.head_identity.ud_pos == UdPos::Pron,
            "arg_location_entity" => eval.arg_entity.is_some_and(|e| {
                e.starts_with("City")
                    || e.starts_with("Province")
                    || e.starts_with("Country")
                    || e.starts_with("Facility")
                    || e.starts_with("Location")
            }),
            "arg_org_entity" => eval.arg_entity.is_some_and(|e| e.starts_with("Organization")),
            "arg_time_entity_or_hint" => {
                eval.arg_entity
                    .is_some_and(|e| e.starts_with("Date") || e.starts_with("Time") || e.starts_with("Era"))
                    || crate::lexicon::ends_with_semantic("time_noun_hints", eval.source_surface)
                    || crate::lexicon::in_semantic("time_noun_hints", &eval.arg_lemma)
                    || eval.arg_b.head_morpheme_indices.iter().any(|&m| {
                        self.pos_sub2(m) == "副詞可能"
                            && crate::lexicon::ends_with_semantic("time_noun_hints", self.lemma(m))
                    })
            }
            "arg_time_location_entity" => {
                eval.arg_entity.is_some_and(|e| {
                    e.starts_with("Date")
                        || e.starts_with("Time")
                        || e.starts_with("City")
                        || e.starts_with("Province")
                        || e.starts_with("Country")
                        || e.starts_with("Location")
                }) || crate::lexicon::ends_with_semantic("time_noun_hints", eval.source_surface)
            }
            "arg_verb_continuative" => {
                eval.arg_b.head_identity.ud_pos == UdPos::Verb
                    && eval
                        .arg_b
                        .head_morpheme_indices
                        .iter()
                        .any(|&m| self.cform(m).starts_with("連用形"))
            }
            "arg_continuative_form" => eval
                .arg_b
                .head_morpheme_indices
                .iter()
                .chain(eval.arg_b.attachments.auxiliary_morpheme_indices.iter())
                .any(|&m| self.cform(m).starts_with("連用形")),
            "arg_adj" => eval.arg_b.head_identity.ud_pos == UdPos::Adj,
            "arg_adj_or_keiyoushi_noun" => {
                eval.arg_b.head_identity.ud_pos == UdPos::Adj
                    || eval
                        .arg_b
                        .head_morpheme_indices
                        .iter()
                        .any(|&m| self.pos_sub2(m) == "形状詞可能")
            }
            "arg_adverb_manner" => is_manner_ni_argument(
                self,
                eval.arg_b,
                eval.source_surface,
                &eval.arg_lemma,
                eval.arg_entity,
                &eval.head_lemma,
            ),
            "arg_clause_like" => eval.arg_b.head_identity.ud_pos.is_inflectable_predicate(),
            "arg_has_wh" => crate::lexicon::contains_semantic("wh_hint_words", eval.source_surface),
            "arg_means_tool" => {
                eval.arg_entity.is_some_and(|e| {
                    e.starts_with("Product") || e.starts_with("Vehicle") || e.starts_with("Language")
                })
            }
            "arg_scope_limit" => {
                eval.arg_entity.is_some_and(|e| {
                    e.starts_with("Numex") || e.starts_with("Money") || e.starts_with("Period")
                })
            }
            "arg_negative" => self.bunsetsu_is_negative(eval.arg_b),
            "arg_not_verb" => eval.arg_b.head_identity.ud_pos != UdPos::Verb,
            "mod_has_comma" => eval
                .arg_b
                .attachments
                .punctuation_indices
                .iter()
                .any(|&m| matches!(self.morphemes[m].surface.as_str(), "、" | "，")),
            "role_quote_complement" => eval.cr_role == Some(BasicArgumentRole::QuoteComplement),
            "pred_passive_or_causative" => {
                eval.pred_ops.iter().any(|k| {
                    matches!(
                        *k,
                        "passive_potential" | "passive" | "causative" | "causative_passive"
                    )
                }) || matches!(eval.head_lemma.as_str(), "もらう" | "いただく")
            }
            "pred_state_object_ga" => {
                crate::lexicon::in_semantic("state_object_ga", &eval.head_lemma)
                    || eval
                        .pred_ops
                        .iter()
                        .any(|k| matches!(*k, "passive_potential" | "potential" | "desire_tai"))
            }
            "pred_wo_departure" => crate::lexicon::in_semantic("wo_departure", &eval.head_lemma),
            "pred_wo_traversal" => crate::lexicon::in_semantic("wo_traversal", &eval.head_lemma),
            "pred_motion_purpose" => crate::lexicon::in_semantic("motion_purpose", &eval.head_lemma),
            "pred_change_result" => crate::lexicon::in_semantic("change_result", &eval.head_lemma),
            "pred_comparison_to" => {
                if crate::lexicon::in_semantic("comparison_base_to", &eval.head_lemma) {
                    return true;
                }
                let direct_target_lemma = eval
                    .arg_b
                    .dep_target_bunsetsu_id
                    .as_deref()
                    .and_then(|id| self.bunsetsu_by_id.get(id).copied())
                    .map(|b| self.bunsetsu_head_lemma(b));
                if direct_target_lemma
                    .as_deref()
                    .is_some_and(|l| crate::lexicon::in_semantic("comparison_base_to", l))
                {
                    return true;
                }
                // 诸如「棚とすれすれの高さ」中直接依存被跳至体言/空目标，顺检紧邻下一文节
                if eval.head_b.is_none()
                    || eval
                        .head_b
                        .is_some_and(|hb| !hb.is_predicate || hb.head_identity.ud_pos.is_nominal())
                {
                    if let Some(next_b) = self
                        .phrase
                        .bunsetsu
                        .iter()
                        .find(|b| b.char_range[0] >= eval.arg_b.char_range[1])
                    {
                        let next_lemma = self.bunsetsu_head_lemma(next_b);
                        if crate::lexicon::in_semantic("comparison_base_to_adj_hints", &next_lemma) {
                            return true;
                        }
                    }
                }
                false
            }
            "pred_result_to" => {
                let hl = eval.head_lemma.as_str();
                if !crate::lexicon::in_semantic("result_identity_to", hl) {
                    return false;
                }
                if matches!(hl, "する" | "為る") {
                    if let Some(hb) = eval.head_b {
                        let has_intervening_wo = self.phrase.bunsetsu.iter().any(|b| {
                            b.char_range[0] >= eval.arg_b.char_range[1]
                                && b.char_range[1] <= hb.char_range[0]
                                && b.attachments
                                    .case_morpheme_indices
                                    .iter()
                                    .any(|&m| self.morphemes[m].surface == "を")
                        });
                        if has_intervening_wo {
                            return false;
                        }
                    }
                }
                true
            }
            "pred_quote_to" => {
                let hl = eval.head_lemma.as_str();
                if crate::lexicon::in_semantic("quote_predicate_to", hl) {
                    return true;
                }
                // 句末 CompoundCase（「という」「と云う」「と言う」「と謂う」及其过去形）因整体并入前项附件，
                // 导致目标谓语缺失（head_b=None）或仅余判断/名词化外包装；由内部引述动词词元直接归入 quote_content。
                if eval.marker_kind == Some(BasicCaseMarkerKind::CompoundCase)
                    && (eval.head_b.is_none() || matches!(hl, "だ" | "です" | "である" | "の" | "ん"))
                {
                    let case_surf: String = eval
                        .arg_b
                        .attachments
                        .case_morpheme_indices
                        .iter()
                        .map(|&m| self.morphemes[m].surface.as_str())
                        .collect();
                    if crate::phrase::is_toiu_appositive_surface(&case_surf) {
                        return true;
                    }
                }
                if matches!(hl, "ある" | "有る") {
                    let arg_ends_ka_or_sourou = eval
                        .arg_b
                        .morpheme_indices
                        .iter()
                        .rev()
                        .find(|&&m| {
                            !eval.arg_b.attachments.case_morpheme_indices.contains(&m)
                                && !eval.arg_b.attachments.punctuation_indices.contains(&m)
                        })
                        .is_some_and(|&m| {
                            matches!(self.morphemes[m].surface.as_str(), "か" | "候")
                        });
                    return eval.arg_b.is_predicate
                        || eval.arg_b.head_identity.ud_pos.is_inflectable_predicate()
                        || arg_ends_ka_or_sourou;
                }
                false
            }
            "arg_quantifier_to" => {
                if eval.arg_b.head_identity.ud_pos == UdPos::Num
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
                {
                    return true;
                }
                false
            }
            "pred_existential_static" => {
                crate::lexicon::in_semantic("existential_static", &eval.head_lemma)
            }
            "pred_motion_goal" => crate::lexicon::in_semantic("motion_goal", &eval.head_lemma),
            "pred_interpersonal" => {
                crate::lexicon::in_semantic("interpersonal_target", &eval.head_lemma)
            }
            "pred_utility_noni" => crate::lexicon::in_semantic("utility_noni", &eval.head_lemma),
            "pred_negative" => eval.head_b.is_some_and(|hb| self.bunsetsu_is_negative(hb)),
            "next_bunsetsu_is_naku" => self
                .phrase
                .bunsetsu
                .iter()
                .find(|b| b.char_range[0] >= eval.arg_b.char_range[1])
                .is_some_and(|nb| {
                    nb.head_morpheme_indices.iter().any(|&m| {
                        self.morphemes[m].surface == "なく"
                            && matches!(self.morphemes[m].lemma.as_deref(), Some("ない" | "無い"))
                    })
                }),
            "pred_past" => eval.head_b.is_some_and(|hb| self.bunsetsu_is_past(hb)),
            "pred_is_predicate" => eval.head_b.is_some_and(|hb| hb.is_predicate),
            "pred_absent" => eval.head_b.is_none(),
            "pred_present" => eval.head_b.is_some(),
            "dep_is_root_or_cop" => matches!(eval.dep_label, Some("root" | "ROOT" | "cop" | "dep")),
            "marker_is_copula_de" => {
                eval.eff_marker == "で"
                    && (eval.arg_ops.contains(&"copula_de")
                        || eval.arg_b.attachments.auxiliary_morpheme_indices.iter().any(|&m| {
                            self.morphemes[m].surface == "で"
                                && self.morphemes[m].pos[0].as_deref() == Some("助動詞")
                        })
                        || eval.arg_b.attachments.case_morpheme_indices.iter().any(|&m| {
                            self.morphemes[m].surface == "で"
                                && self.morphemes[m].pos[0].as_deref() == Some("助動詞")
                        }))
            }
            "sentence_final" => {
                let mut cursor = eval
                    .arg_b
                    .morpheme_indices
                    .last()
                    .copied()
                    .map(|m| m + 1)
                    .unwrap_or(self.morphemes.len());
                let mut at_end = true;
                while let Some(tok) = self.morphemes.get(cursor) {
                    let pos0 = tok.pos[0].as_deref().unwrap_or("");
                    let surf = tok.surface.as_str();
                    if pos0 == "助詞"
                        && matches!(surf, "よ" | "ね" | "ねえ" | "ねぇ" | "さ" | "な" | "わ" | "ぞ" | "ぜ" | "か" | "かな")
                    {
                        cursor += 1;
                        continue;
                    }
                    at_end = matches!(surf, "。" | "！" | "？" | "!" | "?" | "」" | "』" | "）" | ")");
                    break;
                }
                at_end
            }
            "head_person_entity" => eval.head_entity.is_some_and(|e| e.starts_with("Person")),
            "head_outer_adnominal_noun" => {
                crate::lexicon::in_semantic("outer_adnominal_head_nouns", &eval.head_lemma)
                    || crate::lexicon::in_semantic("outer_adnominal_head_nouns", eval.target_surface)
            }
            "marker_is_kara" => eval.eff_marker == "から",
            "marker_is_nara" => eval.eff_marker == "なら",
            "marker_is_tewa_dewa" => matches!(eval.eff_marker.as_str(), "ては" | "では"),
            "marker_ends_mo" => eval.eff_marker.ends_with('も'),
            "stack_inner_kara" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "から"),
            "stack_inner_made" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "まで"),
            "stack_inner_yori" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "より"),
            "stack_inner_he" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "へ"),
            "stack_outer_topic" => eval
                .stack
                .last()
                .is_some_and(|l| l.role == "topic_contrast"),
            "stack_outer_additive" => eval.stack.last().is_some_and(|l| l.role == "additive"),
            "stack_outer_limitative" => eval.stack.last().is_some_and(|l| l.role == "limitative"),
            "stack_outer_emphatic" => eval.stack.last().is_some_and(|l| l.role == "emphatic"),
            "stack_outer_focus" => eval.stack.last().is_some_and(|l| {
                matches!(
                    l.role.as_str(),
                    "topic_contrast" | "additive" | "limitative" | "emphatic"
                )
            }),
            "stack_outer_case_or_focus" => eval.stack.last().is_some_and(|l| {
                matches!(l.role.as_str(), "case" | "topic_contrast" | "additive")
            }),
            "stack_len_eq_2" => eval.stack.len() == 2,
            "stack_surface_no_ha" => eval.eff_marker == "のは",
            "stack_surface_no_ga" => eval.eff_marker == "のが",
            "stack_surface_no_wo" => eval.eff_marker == "のを",
            "stack_surface_no_mo" => eval.eff_marker == "のも",
            "stack_has_valid_case_anchor" => eval
                .stack
                .iter()
                .any(|l| matches!(l.role.as_str(), "case" | "nominalizer")),
            "stack_has_quotative" => eval.stack.iter().any(|l| l.role == "quotative"),
            "has_marker" => !eval.eff_marker.is_empty(),
            "arg_has_sentence_ending" => {
                !eval.arg_b.attachments.final_particle_indices.is_empty()
                    || eval.arg_b.attachments.auxiliary_morpheme_indices.iter().any(|&m| {
                        matches!(
                            self.morphemes[m].surface.as_str(),
                            "だろ" | "だろう" | "でしょう" | "だ" | "です" | "じゃん"
                        )
                    })
            }
            "arg_adverbial_ni_or_adv" => {
                let first_m = eval
                    .arg_b
                    .attachments
                    .case_morpheme_indices
                    .first()
                    .copied();
                let preceded_by_adv_ni = first_m.is_some_and(|fm| {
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
                            || (prev_pos0 == "副詞"
                                || eval.arg_b.head_identity.ud_pos == UdPos::Adv)
                            || (prev_pos0 == "形容詞"
                                && prev.surface.ends_with('く')
                                && !matches!(
                                    eval.head_lemma.as_str(),
                                    "ある" | "有る" | "ない" | "無い" | "おる" | "居る" | "ござる"
                                ))
                    }
                });
                preceded_by_adv_ni || eval.arg_b.head_identity.ud_pos == UdPos::Adv
            }
            "arg_pred_insertion" => {
                eval.arg_ops.contains(&"insertion")
                    && matches!(
                        eval.head_lemma.as_str(),
                        "ある"
                            | "有る"
                            | "する"
                            | "為る"
                            | "おる"
                            | "居る"
                            | "ござる"
                            | "いたす"
                            | "致す"
                    )
            }
            "arg_ends_in_continuative" => {
                let last_non_punct = eval
                    .arg_b
                    .morpheme_indices
                    .iter()
                    .rev()
                    .copied()
                    .find(|&m| !matches!(self.morphemes[m].pos[0].as_deref(), Some("補助記号" | "記号")));
                last_non_punct.is_some_and(|m| {
                    self.cform(m).starts_with("連用形")
                        || (self.morphemes[m].pos[0].as_deref() == Some("形容詞")
                            && self.morphemes[m].surface.ends_with('く'))
                })
            }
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
            let cond_ok = if let Some(compiled) = &branch.compiled_when {
                self.eval_compiled_expr(compiled, eval)
            } else {
                branch
                    .when
                    .as_deref()
                    .is_none_or(|c| self.eval_condition(c, eval))
            };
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

        if let Some(pool) = &rule.disambiguation_pool {
            if hard {
                candidate_sense_ids.clear();
                status = AnalysisStatus::Observed;
            } else {
                candidate_sense_ids = pool.candidates(&mut resolved_sense_id);
                status = AnalysisStatus::Candidate;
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
