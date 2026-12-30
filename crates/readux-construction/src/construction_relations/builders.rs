//! L9 格助词、修饰、并列与文节依存关系解释构建器（子域 B1 / B2 / D）。

use super::lexicon::*;
use super::{RelContext, RelEvalInput};
use crate::{
    construction::{
        ConstructionCategory, ConstructionOccurrence, RelationExplanation, RelationTargetKind,
    },
    phrase::{
        BasicArgumentRole, BasicCaseMarkerKind, BasicCaseRelation,
        ModificationMethod, ModificationRelation, NormalizedBunsetsu,
    },
};

impl<'a> RelContext<'a> {
    /// 由主导该句法边的子域 A 构式直接构建精化 `RelationExplanation`。
    #[allow(clippy::too_many_arguments)]
    fn build_governed_relation_explanation(
        &self,
        id: String,
        target_kind: RelationTargetKind,
        l7_ref_id: String,
        occ: &ConstructionOccurrence,
        eff_occ: &ConstructionOccurrence,
        default_short: &str,
        default_title: &str,
        rep_range: [usize; 2],
        rep_ms: Vec<usize>,
        source_surface: String,
        source_range: [usize; 2],
        source_morpheme_indices: Vec<usize>,
        target_surface: String,
        target_range: [usize; 2],
        target_morpheme_indices: Vec<usize>,
        evidence_tag: String,
    ) -> RelationExplanation {
        let short_label = compact_short_label(occ.refined_role.as_deref().unwrap_or(default_short));
        RelationExplanation {
            id,
            target_kind,
            l7_ref_id,
            entry_id: eff_occ.entry_id.clone(),
            short_label,
            refined_role_title: occ
                .refined_role
                .clone()
                .unwrap_or_else(|| default_title.into()),
            preserves_l7_label: false,
            status: eff_occ.status,
            resolved_sense_id: eff_occ.resolved_sense_id.clone(),
            matched_branch_id: eff_occ.resolved_sense_id.clone(),
            candidate_sense_ids: eff_occ.candidate_sense_ids.clone(),
            resolution_kind: eff_occ.resolution_kind,
            confidence: eff_occ.confidence,
            sense_scores: eff_occ.sense_scores.clone(),
            representative_surface: occ.actual_surface.clone(),
            representative_range: occ.skeleton_ranges.first().copied().unwrap_or(rep_range),
            representative_morpheme_indices: rep_ms,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            particle_stack: Vec::new(),
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: Some(eff_occ.id.clone()),
            clause_relation_kind: eff_occ.clause_relation_kind.or(occ.clause_relation_kind),
            evidence: vec![evidence_tag],
        }
    }

    // ========================================================================
    // 五、格助词与助词叠加栈解释（子域 B1 / B2）
    // ========================================================================

    pub(super) fn explain_case_relation_with_dormant(
        &self,
        cr: &BasicCaseRelation,
    ) -> (Option<RelationExplanation>, Option<(String, RelationExplanation)>) {
        let (rel, owner) = self.explain_case_relation_inner(cr, true);
        let fallback = owner
            .filter(|occ| Self::is_splittable_occurrence(occ) || self.internal_owners.contains(occ.id.as_str()))
            .and_then(|occ| {
                let mut base;
                let underlying = if self.internal_owners.contains(occ.id.as_str())
                    && !Self::is_splittable_occurrence(occ)
                    && cr.marker_kind == BasicCaseMarkerKind::CompoundCase
                    && cr.marker_morpheme_indices.first().is_some_and(|&m|
                        self.morphemes[m].pos[1].as_deref() == Some("格助詞"))
                {
                    base = cr.clone();
                    base.marker_morpheme_indices.truncate(1);
                    base.marker_surface = self.morphemes[base.marker_morpheme_indices[0]].surface.clone();
                    base.marker_kind = BasicCaseMarkerKind::SimpleCase;
                    &base
                } else {
                    cr
                };
                self.explain_case_relation_inner(underlying, false)
                    .0
                    .map(|fb| (occ.id.clone(), fb))
            });
        (rel, fallback)
    }

    fn explain_case_relation_inner(
        &self,
        cr: &BasicCaseRelation,
        allow_constructions: bool,
    ) -> (Option<RelationExplanation>, Option<&'a ConstructionOccurrence>) {
        let Some(arg_b) = self.bunsetsu_by_id.get(cr.argument_bunsetsu_id.as_str()).copied() else {
            return (None, None);
        };
        let pred_b = cr
            .predicate_bunsetsu_id
            .as_deref()
            .and_then(|id| self.bunsetsu_by_id.get(id).copied());
        if allow_constructions {
            if let Some(pb) = pred_b {
                if let Some(occ) = self.find_skeleton_suppressing_occurrence(arg_b, pb) {
                    return (None, Some(occ));
                }
            }
        }

        let mut source_range = cr.argument_char_range;
        let mut source_morpheme_indices = arg_b.head_morpheme_indices.clone();

        let (target_range, target_surface, target_morpheme_indices) = if let Some(pb) = pred_b {
            (
                pb.head_morpheme_range,
                self.slice(pb.head_morpheme_range),
                pb.head_morpheme_indices.clone(),
            )
        } else {
            ([source_range[1], source_range[1]], String::new(), Vec::new())
        };

        // 收集论元文节末尾所有格/附属助词（以完整捕获助词叠加栈），但禁止跨越括号/引号/换行/省略号/实词拼接。
        let mut marker_ms = cr.marker_morpheme_indices.clone();
        if marker_ms.is_empty() {
            marker_ms = arg_b.attachments.case_morpheme_indices.clone();
        } else if allow_constructions || cr.marker_kind != BasicCaseMarkerKind::SimpleCase {
            marker_ms.sort_unstable();
            marker_ms.dedup();
            let mut last_m = *marker_ms.last().unwrap_or(&0);
            for &m in &arg_b.attachments.case_morpheme_indices {
                if m > last_m && !marker_ms.contains(&m) {
                    if self.has_stack_barrier_between(last_m, m) {
                        break;
                    }
                    marker_ms.push(m);
                    last_m = m;
                }
            }
            marker_ms.sort_unstable();
            marker_ms.dedup();
        }
        if cr.marker_kind != BasicCaseMarkerKind::CompoundCase && marker_ms.len() > 1 {
            marker_ms = self.trim_contiguous_marker_prefix(&marker_ms);
        }

        // 名词后「では」中的「で」若被 UniDic 标为「助動詞 だ」，且后接非否定/非判断谓语时还原为 [で, は] 栈
        let mut aux_de_recovered = false;
        if arg_b.head_identity.ud_pos.is_nominal()
            && arg_b.attachments.connective_morpheme_indices.is_empty()
            && arg_b.attachments.auxiliary_morpheme_indices.len() == 1
            && pred_b.is_none_or(|pb| {
                pb.head_identity.ud_pos != crate::phrase::UdPos::Aux
                    && !matches!(
                        self.bunsetsu_head_lemma(pb).as_str(),
                        "ない" | "無い" | "ある" | "有る" | "だ" | "です" | "である" | "ござる"
                    )
            })
        {
            if let Some(&fm) = marker_ms.first() {
                if fm > 0
                    && !marker_ms.contains(&(fm - 1))
                    && self.morphemes[fm].surface == "は"
                    && arg_b.attachments.auxiliary_morpheme_indices.contains(&(fm - 1))
                    && self.morphemes[fm - 1].surface == "で"
                    && self.morphemes[fm - 1].pos[0].as_deref() == Some("助動詞")
                    && self.lemma(fm - 1) == "だ"
                {
                    marker_ms.insert(0, fm - 1);
                    aux_de_recovered = true;
                    let de_start = self.morphemes[fm - 1].char_range[0];
                    if source_range[1] > de_start {
                        source_range[1] = de_start;
                        source_morpheme_indices.retain(|&m| m != fm - 1);
                    }
                }
            }
        }

        let mut rep_range = if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            source_range
        };
        // 若源区间与助词标记之间存在同文节连续词尾/活用附件，补齐连续范围以免跳词截断
        if cr.argument_phrase_id.is_none()
            && !marker_ms.is_empty()
            && rep_range[0] > source_range[1]
        {
            let mut ext_end = source_range[1];
            for &m in &arg_b.morpheme_indices {
                if marker_ms.contains(&m) {
                    continue;
                }
                let tok = &self.morphemes[m];
                if matches!(tok.pos[0].as_deref(), Some("補助記号" | "記号")) {
                    continue;
                }
                if tok.char_range[0] >= source_range[1] && tok.char_range[1] <= rep_range[0] {
                    ext_end = ext_end.max(tok.char_range[1]);
                    if !source_morpheme_indices.contains(&m) {
                        source_morpheme_indices.push(m);
                    }
                }
            }
            source_range[1] = ext_end;
            source_morpheme_indices.sort_unstable();
        }
        let source_surface = self.slice(source_range);
        let mut rep_surface = if !marker_ms.is_empty() {
            self.slice(rep_range)
        } else {
            cr.marker_surface.clone()
        };

        if allow_constructions {
            // 标记区间落入非 G7 构式骨架内部（且无目标谓语或谓语亦在同骨架内，如「取れん事はない」「猫には相違ない」）
            if cr.marker_kind != BasicCaseMarkerKind::ZeroMarked {
                if let Some(occ) = self.find_marker_inside_construction_skeleton(rep_range, pred_b) {
                    return (None, Some(occ));
                }
            }

            if let Some(pb) = pred_b {
                // G4 g4.niwa_ga_same_lemma 内部跨越 spans[0] -> spans[1] 的「には」碎片边直接抑制
                if let Some(occ) = self.find_niwa_same_lemma_internal_owner(arg_b, pb, rep_range) {
                    return (None, Some(occ));
                }

                // G4 g4.hodo_nai 覆盖位于 head 与否定存在 tail 之间且指向 tail 的「は」论元边
                if rep_surface == "は" {
                    if let Some(occ) = self.find_hodo_nai_topic_owner(pb, rep_range) {
                        let rel = self.build_governed_relation_explanation(
                            format!("rel:{}", cr.id),
                            RelationTargetKind::CaseRelation,
                            cr.id.clone(),
                            occ,
                            occ,
                            "比较否定",
                            "比较否定",
                            rep_range,
                            marker_ms,
                            source_surface,
                            source_range,
                            source_morpheme_indices,
                            target_surface,
                            target_range,
                            target_morpheme_indices,
                            format!("governed_by:{}", occ.rule_id),
                        );
                        return (Some(rel), Some(occ));
                    }
                }

                // G7 惯用搭配（论元 → 搭配谓语）直接归属对应构式
                if let Some(occ) = self.find_collocation_owner(arg_b, pb) {
                    let rel = self.build_governed_relation_explanation(
                        format!("rel:{}", cr.id),
                        RelationTargetKind::CaseRelation,
                        cr.id.clone(),
                        occ,
                        occ,
                        "惯用搭配",
                        "惯用搭配",
                        rep_range,
                        marker_ms,
                        source_surface,
                        source_range,
                        source_morpheme_indices,
                        target_surface,
                        target_range,
                        target_morpheme_indices,
                        format!("governed_by:{}", occ.rule_id),
                    );
                    return (Some(rel), Some(occ));
                }
            }

            // 若该格标记已被子域 A（G1/G2/G5/G3/G6）吸收，直接关联该构式；外部 QuoteComplement 引述出边不被内部 G2/G3 劫持
            let marker_inside_non_g7_skeleton = rep_range[1] > rep_range[0]
                && self.occurrences.iter().any(|o| {
                    o.superseded_by_occurrence_id.is_none()
                        && matches!(
                            o.category,
                            ConstructionCategory::CompoundPostposition
                                | ConstructionCategory::ClausalConnective
                                | ConstructionCategory::AdnominalQuotation
                                | ConstructionCategory::FunctionalPredicate
                                | ConstructionCategory::DiscourseConnective
                        )
                        && Self::contiguous_skeleton_spans(o)
                            .iter()
                            .any(|sr| sr[0] < rep_range[1] && rep_range[0] < sr[1])
                });
            if cr.role != BasicArgumentRole::QuoteComplement || marker_inside_non_g7_skeleton {
                let cats = [
                    ConstructionCategory::CompoundPostposition,
                    ConstructionCategory::ClausalConnective,
                    ConstructionCategory::AdnominalQuotation,
                    ConstructionCategory::FunctionalPredicate,
                    ConstructionCategory::DiscourseConnective,
                ];
                let governed = if cr.marker_kind == BasicCaseMarkerKind::CompoundCase
                    || cr.role == BasicArgumentRole::CompoundOblique
                {
                    self.find_outgoing_governing_occurrence(arg_b, pred_b, rep_range, &cats)
                } else {
                    // 非复合标记仅当标记区间落入 G1/G2/G5/G6/G3 骨架，或紧邻同文节 G1/G2 骨架之后（如「為には」）时升级
                    self.find_outgoing_governing_occurrence(
                        arg_b,
                        pred_b,
                        rep_range,
                        &cats,
                    )
                    .filter(|(occ, _)| {
                        let same_skel_hit = Self::contiguous_skeleton_spans(occ).iter().any(|sr| {
                            (sr[0] < rep_range[1] && rep_range[0] < sr[1])
                                || (matches!(
                                    occ.category,
                                    ConstructionCategory::CompoundPostposition
                                        | ConstructionCategory::ClausalConnective
                                ) && sr[1] == rep_range[0]
                                    && rep_range[0] >= arg_b.char_range[0]
                                    && rep_range[1] <= arg_b.char_range[1])
                        });
                        let quote_ok = cr.role != BasicArgumentRole::QuoteComplement
                            || Self::contiguous_skeleton_spans(occ)
                                .iter()
                                .any(|sr| sr[0] < rep_range[1] && rep_range[0] < sr[1]);
                        rep_range[1] > rep_range[0] && same_skel_hit && quote_ok
                    })
                };
                if let Some((occ, eff_occ)) = governed {
                    let rel = self.build_governed_relation_explanation(
                        format!("rel:{}", cr.id),
                        RelationTargetKind::CaseRelation,
                        cr.id.clone(),
                        occ,
                        eff_occ,
                        "复合格",
                        "复合格助词",
                        rep_range,
                        marker_ms,
                        source_surface,
                        source_range,
                        source_morpheme_indices,
                        target_surface,
                        target_range,
                        target_morpheme_indices,
                        format!("governed_by:{}", occ.rule_id),
                    );
                    return (Some(rel), Some(eff_occ));
                }
            }
        }

        let is_quote_context = cr.role == BasicArgumentRole::QuoteComplement;
        let stack = if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked || rep_surface.is_empty() {
            rep_surface = source_surface.clone();
            rep_range = source_range;
            marker_ms = source_morpheme_indices.clone();
            Vec::new()
        } else {
            let s = self.decompose_particle_stack_with_aux_de(
                &marker_ms,
                is_quote_context,
                aux_de_recovered,
            );
            // 非复合格标记若因跨界阻隔截断了助词栈，同步收敛代表区间与词素集合，避免把插叙片段卷入表面区间。
            if !s.is_empty() && cr.marker_kind != BasicCaseMarkerKind::CompoundCase {
                let stack_ms: Vec<usize> = s
                    .iter()
                    .flat_map(|l| l.morpheme_indices.iter().copied())
                    .collect();
                if stack_ms != marker_ms {
                    marker_ms = stack_ms;
                    rep_range = self.range_of_morphemes(&marker_ms);
                    rep_surface = self.slice(rep_range);
                }
            }
            s
        };

        let eff_marker = if !stack.is_empty() {
            stack.iter().map(|l| l.surface.as_str()).collect::<String>()
        } else if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked {
            String::new()
        } else {
            rep_surface.clone()
        };
        let primary_particle = if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked {
            None
        } else {
            stack
                .first()
                .map(|l| l.surface.clone())
                .or_else(|| (!rep_surface.is_empty()).then(|| rep_surface.clone()))
        };

        let head_lemma = pred_b.map(|pb| self.bunsetsu_head_lemma(pb)).unwrap_or_default();
        let pred_ops = pred_b.map(|pb| self.bunsetsu_l4_op_kinds(pb)).unwrap_or_default();
        let arg_ops = self.bunsetsu_l4_op_kinds(arg_b);
        let arg_entity = cr
            .entity_label
            .as_deref()
            .or_else(|| self.entity_label_for_bunsetsu(arg_b));
        let arg_lemma = self.bunsetsu_head_lemma(arg_b);

        let eval = RelEvalInput {
            target_kind: RelationTargetKind::CaseRelation,
            arg_b,
            head_b: pred_b,
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma,
            head_lemma,
            arg_entity,
            head_entity: pred_b.and_then(|pb| self.entity_label_for_bunsetsu(pb)),
            pred_ops,
            arg_ops,
            cr_role: Some(cr.role),
            marker_kind: Some(cr.marker_kind),
            method: None,
            eff_marker,
            primary_particle,
            stack: &stack,
            dep_label: arg_b.dep_label.as_deref(),
        };

        if let Some(rule) = self.select_rule(&eval) {
            // Stage 1: 显式声明式抑制/分流检查，命中则记录诊断并跳过格关系与消歧队列输出
            if let Some(sup) = self.check_suppressions(rule, &eval) {
                if sup.expose_internal && allow_constructions {
                    let mut inner = self.build_explanation_from_rule(
                        rule, &eval, format!("rel:{}", cr.id), cr.id.clone(),
                        rep_surface.clone(), rep_range, marker_ms, source_range,
                        source_morpheme_indices, target_range, target_morpheme_indices,
                        stack.len() >= 2,
                    );
                    if !inner.candidate_sense_ids.is_empty() {
                        inner.resolved_sense_id = None;
                    }
                    self.chain_internal.borrow_mut().push((sup.id.clone(), inner));
                }
                self.suppressed
                    .borrow_mut()
                    .push(crate::construction::SuppressedRelationDiagnostic {
                        l7_ref_id: cr.id.clone(),
                        rule_id: rule.id.clone(),
                        entry_id: rule.entry_id.clone(),
                        suppressed_by: sup.id.clone(),
                        divert_to: sup.divert_to.clone(),
                        representative_range: rep_range,
                        representative_surface: rep_surface,
                    });
                return (None, None);
            }
            let mut rel = self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:{}", cr.id),
                cr.id.clone(),
                rep_surface.clone(),
                rep_range,
                marker_ms,
                source_range,
                source_morpheme_indices,
                target_range,
                target_morpheme_indices,
                stack.len() >= 2,
            );
            // 防止 `CompoundCase` 整串引用动词（「という／と云う／と言う／と云った」等）作为自由格助词「と」进入消歧池：
            // 仅句末/判断句且由硬分支裁定为引用的情形保留，并将代表区间收敛到助词「と」本身；其余情形一律抑制。
            if rule.entry_id == "relation.case.to"
                && cr.marker_kind == BasicCaseMarkerKind::CompoundCase
                && matches!(
                    rep_surface.as_str(),
                    "という" | "と云う" | "と言う" | "と謂う" | "といった" | "と云った" | "と言った"
                )
            {
                let pred_is_final_or_copula = pred_b.is_none()
                    || matches!(eval.head_lemma.as_str(), "だ" | "です" | "である" | "の" | "ん");
                if rel.status == crate::phrase::AnalysisStatus::Candidate || !pred_is_final_or_copula
                {
                    self.suppressed.borrow_mut().push(
                        crate::construction::SuppressedRelationDiagnostic {
                            l7_ref_id: cr.id.clone(),
                            rule_id: rule.id.clone(),
                            entry_id: rule.entry_id.clone(),
                            suppressed_by: "case.compound_toiu".into(),
                            divert_to: None,
                            representative_range: rep_range,
                            representative_surface: rep_surface,
                        },
                    );
                    return (None, None);
                }
                if let Some(first_layer) = stack.first() {
                    rel.representative_range = first_layer.char_range;
                    rel.representative_surface = first_layer.surface.clone();
                    rel.representative_morpheme_indices = first_layer.morpheme_indices.clone();
                }
            }
            if allow_constructions && rel.related_occurrence_id.is_none() {
                if let Some(occ) = self
                    .find_correlative_relation_owner(arg_b, pred_b, false)
                    .or_else(|| {
                        self.find_governing_occurrence(
                            rel.representative_range,
                            &[ConstructionCategory::CorrelativeFrame],
                        )
                    })
                {
                    rel.related_occurrence_id = Some(occ.id.clone());
                }
            }
            return (Some(rel), None);
        }

        (None, None)
    }

    // ========================================================================
    // 六、修饰与从句关系解释（子域 B3 & 子域 D）
    // ========================================================================

    pub(super) fn explain_modification_with_dormant(
        &self,
        mr: &ModificationRelation,
    ) -> (Option<RelationExplanation>, Option<(String, RelationExplanation)>) {
        let (rel, owner) = self.explain_modification_inner(mr, true);
        let fallback = owner
            .filter(|occ| Self::is_splittable_occurrence(occ) || self.internal_owners.contains(occ.id.as_str()))
            .and_then(|occ| {
                self.explain_modification_inner(mr, false)
                    .0
                    .map(|fb| (occ.id.clone(), fb))
            });
        (rel, fallback)
    }

    fn explain_modification_inner(
        &self,
        mr: &ModificationRelation,
        allow_constructions: bool,
    ) -> (Option<RelationExplanation>, Option<&'a ConstructionOccurrence>) {
        let Some(mod_b) = self.bunsetsu_by_id.get(mr.modifier_id.as_str()).copied() else {
            return (None, None);
        };
        let Some(head_b) = self.bunsetsu_by_id.get(mr.head_id.as_str()).copied() else {
            return (None, None);
        };
        if allow_constructions {
            if let Some(occ) = self.find_skeleton_suppressing_occurrence(mod_b, head_b) {
                return (None, Some(occ));
            }
            // 被 G4 呼应框架接管或替代的修饰边（含陈述副词的 副修/限定 及尾端 `し`/`が`/`の` 碎片），予以排除以免双层冲突
            if let Some(occ) = self.find_correlative_relation_owner(
                mod_b,
                Some(head_b),
                matches!(
                    mr.method,
                    ModificationMethod::AdverbialDirect | ModificationMethod::Determiner
                ),
            ) {
                return (None, Some(occ));
            }
            if let Some(occ) = self.find_correlative_tail_suppressing_owner(mod_b, head_b, mr.method) {
                return (None, Some(occ));
            }
        }

        let mut source_range = if mr.method == ModificationMethod::AdnominalClause {
            mr.modifier_constituent_ranges
                .iter()
                .find(|r| r[0] <= mr.modifier_range[0] && r[1] >= mr.modifier_range[1])
                .copied()
                .unwrap_or(mr.modifier_range)
        } else {
            mr.modifier_range
        };

        let mut marker_ms: Vec<usize> = Vec::new();
        marker_ms.extend_from_slice(&mod_b.attachments.connective_morpheme_indices);
        if marker_ms.is_empty() {
            marker_ms.extend_from_slice(&mod_b.attachments.case_morpheme_indices);
        } else if mr.method == ModificationMethod::ClausalAdverbial {
            let max_conn = *marker_ms.iter().max().unwrap_or(&0);
            for &m in &mod_b.attachments.case_morpheme_indices {
                if m > max_conn {
                    marker_ms.push(m);
                }
            }
        }
        if marker_ms.is_empty() && mr.method != ModificationMethod::ClausalAdverbial {
            if let Some(ms_surf) = mr
                .marker_surface
                .as_deref()
                .filter(|s| !s.is_empty())
            {
                let mut aux_ms: Vec<usize> = mod_b
                    .attachments
                    .auxiliary_morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| {
                        let s = self.morphemes[m].surface.as_str();
                        s == ms_surf || ms_surf.contains(s)
                    })
                    .collect();
                aux_ms.sort_unstable();
                if !aux_ms.is_empty() && self.slice(self.range_of_morphemes(&aux_ms)) == ms_surf {
                    marker_ms = aux_ms;
                }
            }
        }
        marker_ms.sort_unstable();
        marker_ms.dedup();
        if marker_ms.len() > 1 {
            if mr.method == ModificationMethod::ClausalAdverbial {
                marker_ms = self.trim_contiguous_marker_suffix(&marker_ms);
            } else if mr.method == ModificationMethod::CaseAttributive {
                marker_ms = self.trim_contiguous_marker_prefix(&marker_ms);
            }
        }

        // 剔除修辞末尾标点（如「取り込んだ、」中的顿号）
        let mod_non_punct_ms: Vec<usize> = mod_b
            .morpheme_indices
            .iter()
            .copied()
            .filter(|m| !mod_b.attachments.punctuation_indices.contains(m))
            .collect();
        let mod_non_punct_end = mod_non_punct_ms
            .last()
            .and_then(|&m| self.morphemes.get(m))
            .map(|m| m.char_range[1])
            .unwrap_or(mod_b.char_range[1]);
        if source_range[1] > mod_non_punct_end && source_range[1] == mr.modifier_range[1] {
            source_range[1] = mod_non_punct_end;
        }

        let target_range = mr.head_range;
        let target_surface = self.slice(target_range);
        let target_morpheme_indices = head_b.head_morpheme_indices.clone();

        let rep_range = if mr.method == ModificationMethod::AdnominalClause {
            if !mod_non_punct_ms.is_empty() {
                self.range_of_morphemes(&mod_non_punct_ms)
            } else {
                [mod_b.char_range[0], mod_non_punct_end]
            }
        } else if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            source_range
        };
        if mr.method != ModificationMethod::AdnominalClause
            && mr.method != ModificationMethod::Determiner
            && !marker_ms.is_empty()
            && rep_range[0] > source_range[0]
            && source_range[1] >= rep_range[1]
        {
            // 含显式助词/助动词标记时，将 source 收敛到标记之前，避免「[わたしの] ＋ [の]」「[静かな] ＋ [な]」重复
            source_range[1] = rep_range[0];
        }
        let source_morpheme_indices: Vec<usize> = if mr.method == ModificationMethod::AdnominalClause {
            let ms: Vec<usize> = (0..self.morphemes.len())
                .filter(|&i| {
                    let r = self.morphemes[i].char_range;
                    r[0] >= source_range[0]
                        && r[1] <= source_range[1]
                        && !matches!(self.morphemes[i].pos[0].as_deref(), Some("補助記号" | "記号"))
                })
                .collect();
            if ms.is_empty() {
                mod_b.head_morpheme_indices.clone()
            } else {
                ms
            }
        } else {
            let ms: Vec<usize> = mod_non_punct_ms
                .iter()
                .copied()
                .filter(|&m| self.morphemes[m].char_range[1] <= source_range[1])
                .collect();
            if ms.is_empty() {
                mod_b.head_morpheme_indices.clone()
            } else {
                ms
            }
        };
        let source_surface = self.slice(source_range);
        let rep_surface = if mr.method == ModificationMethod::AdnominalClause {
            self.slice(rep_range)
        } else {
            mr.marker_surface
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.slice(rep_range))
        };

        if allow_constructions {
            // 检查是否已由子域 A（G7 惯用搭配 或 G1/G2/G3/G5/G6 骨架出边）主导
            if let Some(occ) = self.find_collocation_owner(mod_b, head_b) {
                let rel = self.build_governed_relation_explanation(
                    format!("rel:{}", mr.id),
                    RelationTargetKind::Modification,
                    mr.id.clone(),
                    occ,
                    occ,
                    "惯用搭配",
                    "惯用搭配",
                    rep_range,
                    marker_ms,
                    source_surface,
                    source_range,
                    source_morpheme_indices,
                    target_surface,
                    target_range,
                    target_morpheme_indices,
                    format!("governed_by:{}", occ.rule_id),
                );
                return (Some(rel), Some(occ));
            }
            let mod_ends_with_quotative_tte = mod_b.attachments.case_morpheme_indices.last().is_some_and(|&m| {
                self.morphemes[m].surface == "って"
                    && self.phrase.token_identities[m].identity.ud_pos == crate::phrase::UdPos::Adp
                    && !self.phrase.token_identities[m].identity.has_subkind("appositive_tte")
                    && !self.phrase.token_identities[m].identity.has_subkind("topic_focus")
            });
            if !mod_ends_with_quotative_tte {
                if let Some((occ, eff_occ)) = self.find_outgoing_governing_occurrence(
                    mod_b,
                    Some(head_b),
                    rep_range,
                    &[
                        ConstructionCategory::CompoundPostposition,
                        ConstructionCategory::ClausalConnective,
                        ConstructionCategory::AdnominalQuotation,
                        ConstructionCategory::FunctionalPredicate,
                        ConstructionCategory::DiscourseConnective,
                    ],
                ) {
                    let rel = self.build_governed_relation_explanation(
                        format!("rel:{}", mr.id),
                        RelationTargetKind::Modification,
                        mr.id.clone(),
                        occ,
                        eff_occ,
                        default_mod_short_label(mr.method),
                        occ.category.zh_label(),
                        rep_range,
                        marker_ms,
                        source_surface,
                        source_range,
                        source_morpheme_indices,
                        target_surface,
                        target_range,
                        target_morpheme_indices,
                        format!("governed_by:{}", occ.rule_id),
                    );
                    return (Some(rel), Some(eff_occ));
                }
            }
            if let Some(occ) = self.find_inbound_skeleton_suppressing_occurrence(mod_b, head_b) {
                return (None, Some(occ));
            }
        }

        let tail_surface: String = marker_ms
            .iter()
            .map(|&m| self.morphemes[m].surface.as_str())
            .collect();
        let eff_marker = if !tail_surface.is_empty() {
            tail_surface
        } else {
            rep_surface.clone()
        };

        let needs_stack = matches!(
            mr.method,
            ModificationMethod::CaseAttributive | ModificationMethod::ClausalAdverbial
        );
        let stack = if needs_stack && !marker_ms.is_empty() {
            self.decompose_particle_stack(&marker_ms, false)
        } else {
            Vec::new()
        };

        let (eff_rep_surface, eff_rep_range, eff_rep_ms) = match mr.method {
            ModificationMethod::AdnominalClause => (
                rep_surface.clone(),
                rep_range,
                if mod_non_punct_ms.is_empty() {
                    mod_b.head_morpheme_indices.clone()
                } else {
                    mod_non_punct_ms
                },
            ),
            ModificationMethod::Determiner => (
                source_surface.clone(),
                source_range,
                source_morpheme_indices.clone(),
            ),
            _ if marker_ms.is_empty() => (
                source_surface.clone(),
                source_range,
                source_morpheme_indices.clone(),
            ),
            _ => (rep_surface, rep_range, marker_ms),
        };

        let head_lemma = self.bunsetsu_head_lemma(head_b);
        let arg_lemma = self.bunsetsu_head_lemma(mod_b);
        let pred_ops = self.bunsetsu_l4_op_kinds(head_b);
        let arg_ops = self.bunsetsu_l4_op_kinds(mod_b);

        let eval = RelEvalInput {
            target_kind: RelationTargetKind::Modification,
            arg_b: mod_b,
            head_b: Some(head_b),
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma,
            head_lemma,
            arg_entity: self.entity_label_for_bunsetsu(mod_b),
            head_entity: self.entity_label_for_bunsetsu(head_b),
            pred_ops,
            arg_ops,
            cr_role: None,
            marker_kind: None,
            method: Some(mr.method),
            eff_marker,
            primary_particle: None,
            stack: &stack,
            dep_label: mod_b.dep_label.as_deref(),
        };

        if let Some(rule) = self.select_rule(&eval) {
            // 排除形式名词「の」＋复合格助词「に対し／について／によると」等被误归为 `relation.mod.noni_clause`。
            if rule.entry_id == "relation.mod.noni_clause"
                && self.is_noni_followed_by_compound_postposition(eff_rep_range)
            {
                self.suppressed
                    .borrow_mut()
                    .push(crate::construction::SuppressedRelationDiagnostic {
                        l7_ref_id: mr.id.clone(),
                        rule_id: rule.id.clone(),
                        entry_id: rule.entry_id.clone(),
                        suppressed_by: "mod.noni_compound_postposition".into(),
                        divert_to: None,
                        representative_range: eff_rep_range,
                        representative_surface: eff_rep_surface,
                    });
                return (None, None);
            }
            if let Some(sup) = self.check_suppressions(rule, &eval) {
                self.suppressed
                    .borrow_mut()
                    .push(crate::construction::SuppressedRelationDiagnostic {
                        l7_ref_id: mr.id.clone(),
                        rule_id: rule.id.clone(),
                        entry_id: rule.entry_id.clone(),
                        suppressed_by: sup.id.clone(),
                        divert_to: sup.divert_to.clone(),
                        representative_range: eff_rep_range,
                        representative_surface: eff_rep_surface,
                    });
                return (None, None);
            }
            return (
                Some(self.build_explanation_from_rule(
                    rule,
                    &eval,
                    format!("rel:{}", mr.id),
                    mr.id.clone(),
                    eff_rep_surface,
                    eff_rep_range,
                    eff_rep_ms,
                    source_range,
                    source_morpheme_indices,
                    target_range,
                    target_morpheme_indices,
                    !stack.is_empty(),
                )),
                None,
            );
        }

        (None, None)
    }

    /// 判断 `のに` 后紧接的文本是否构成「形式名词 `の` ＋ 复合格助词（に対し／について／によると等）」而非逆接从句 `のに`。
    fn is_noni_followed_by_compound_postposition(&self, noni_range: [usize; 2]) -> bool {
        let after = self.slice([noni_range[1], (noni_range[1] + 6).min(self.chars.len())]);
        if [
            "対し",
            "対する",
            "よると",
            "よれば",
            "よって",
            "依ると",
            "依れば",
            "依って",
            "関し",
            "関する",
            "おいて",
            "於いて",
            "於て",
            "基づ",
            "基い",
            "従って",
            "従つて",
            "反し",
            "際し",
        ]
        .iter()
        .any(|p| after.starts_with(p))
        {
            return true;
        }
        // 「について」排除实义跟随动词「ついてくる／ついていく」。
        if ["ついて", "付いて", "就いて"]
            .iter()
            .any(|p| after.starts_with(p))
            && ![
                "ついてき",
                "ついてく",
                "ついて来",
                "ついて行",
                "ついてい",
                "付いてき",
                "付いてく",
                "付いて来",
                "付いて行",
                "付いてい",
            ]
            .iter()
            .any(|ex| after.starts_with(ex))
        {
            return true;
        }
        false
    }

    pub(super) fn explain_coordination_with_dormant(
        &self,
        co: &crate::phrase::CoordinationLink,
    ) -> (Option<RelationExplanation>, Option<(String, RelationExplanation)>) {
        let (rel, owner) = self.explain_coordination_inner(co, true);
        let fallback = owner
            .filter(|occ| Self::is_splittable_occurrence(occ) || self.internal_owners.contains(occ.id.as_str()))
            .and_then(|occ| {
                self.explain_coordination_inner(co, false)
                    .0
                    .map(|fb| (occ.id.clone(), fb))
            });
        (rel, fallback)
    }

    fn explain_coordination_inner(
        &self,
        co: &crate::phrase::CoordinationLink,
        allow_constructions: bool,
    ) -> (Option<RelationExplanation>, Option<&'a ConstructionOccurrence>) {
        let Some(left_b) = self.bunsetsu_by_id.get(co.left_bunsetsu_id.as_str()).copied() else {
            return (None, None);
        };
        let Some(right_b) = self.bunsetsu_by_id.get(co.right_bunsetsu_id.as_str()).copied() else {
            return (None, None);
        };
        if allow_constructions {
            if let Some(occ) = self
                .find_skeleton_suppressing_occurrence(left_b, right_b)
                .or_else(|| self.find_correlative_relation_owner(left_b, Some(right_b), false))
            {
                return (None, Some(occ));
            }
        }
        let marker_ms = left_b.attachments.case_morpheme_indices.clone();
        let rep_range = if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            left_b.head_morpheme_range
        };
        let rep_surface = co
            .marker_surface
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.slice(rep_range));
        let source_surface = self.slice(left_b.head_morpheme_range);
        let target_surface = self.slice(right_b.head_morpheme_range);

        let eval = RelEvalInput {
            target_kind: RelationTargetKind::Coordination,
            arg_b: left_b,
            head_b: Some(right_b),
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma: self.bunsetsu_head_lemma(left_b),
            head_lemma: self.bunsetsu_head_lemma(right_b),
            arg_entity: self.entity_label_for_bunsetsu(left_b),
            head_entity: self.entity_label_for_bunsetsu(right_b),
            pred_ops: self.bunsetsu_l4_op_kinds(right_b),
            arg_ops: self.bunsetsu_l4_op_kinds(left_b),
            cr_role: None,
            marker_kind: None,
            method: None,
            eff_marker: rep_surface.clone(),
            primary_particle: None,
            stack: &[],
            dep_label: left_b.dep_label.as_deref(),
        };

        if let Some(rule) = self.select_rule(&eval) {
            if let Some(sup) = self.check_suppressions(rule, &eval) {
                self.suppressed
                    .borrow_mut()
                    .push(crate::construction::SuppressedRelationDiagnostic {
                        l7_ref_id: co.id.clone(),
                        rule_id: rule.id.clone(),
                        entry_id: rule.entry_id.clone(),
                        suppressed_by: sup.id.clone(),
                        divert_to: sup.divert_to.clone(),
                        representative_range: rep_range,
                        representative_surface: rep_surface,
                    });
                return (None, None);
            }
            let mut rel = self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:{}", co.id),
                co.id.clone(),
                rep_surface,
                rep_range,
                marker_ms,
                left_b.head_morpheme_range,
                left_b.head_morpheme_indices.clone(),
                right_b.head_morpheme_range,
                right_b.head_morpheme_indices.clone(),
                false,
            );
            rel.status = co.status;
            return (Some(rel), None);
        }

        (None, None)
    }

    pub(super) fn explain_bunsetsu_dep_with_dormant(
        &self,
        src_b: &NormalizedBunsetsu,
        target_id: &str,
    ) -> (Option<RelationExplanation>, Option<(String, RelationExplanation)>) {
        let (rel, owner) = self.explain_bunsetsu_dep_inner(src_b, target_id, true);
        let fallback = owner
            .filter(|occ| Self::is_splittable_occurrence(occ) || self.internal_owners.contains(occ.id.as_str()))
            .and_then(|occ| {
                self.explain_bunsetsu_dep_inner(src_b, target_id, false)
                    .0
                    .map(|fb| (occ.id.clone(), fb))
            });
        (rel, fallback)
    }

    fn explain_bunsetsu_dep_inner(
        &self,
        src_b: &NormalizedBunsetsu,
        target_id: &str,
        allow_constructions: bool,
    ) -> (Option<RelationExplanation>, Option<&'a ConstructionOccurrence>) {
        let Some(tgt_b) = self.bunsetsu_by_id.get(target_id).copied() else {
            return (None, None);
        };
        if allow_constructions {
            if let Some(occ) = self
                .find_skeleton_suppressing_occurrence(src_b, tgt_b)
                .or_else(|| {
                    self.find_correlative_relation_owner(
                        src_b,
                        Some(tgt_b),
                        src_b.dep_label.as_deref() == Some("advmod"),
                    )
                })
                .or_else(|| {
                    self.find_correlative_tail_suppressing_owner(
                        src_b,
                        tgt_b,
                        if src_b.dep_label.as_deref() == Some("nmod") {
                            ModificationMethod::NoAttributive
                        } else if src_b.dep_label.as_deref() == Some("acl") {
                            ModificationMethod::AdnominalClause
                        } else {
                            ModificationMethod::ClausalAdverbial
                        },
                    )
                })
            {
                return (None, Some(occ));
            }
        }
        let source_range = src_b.head_morpheme_range;
        let source_surface = self.slice(source_range);
        let target_range = tgt_b.head_morpheme_range;
        let target_surface = self.slice(target_range);

        if allow_constructions {
            // 若该文节命中了子域 A（G7 惯用搭配 或 G6/G1/G2/G5/G3 骨架出边），直接关联
            if let Some(occ) = self.find_collocation_owner(src_b, tgt_b) {
                let rel = self.build_governed_relation_explanation(
                    format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
                    RelationTargetKind::BunsetsuDep,
                    format!("bdep:{}->{}", src_b.id, tgt_b.id),
                    occ,
                    occ,
                    "惯用搭配",
                    "惯用搭配",
                    src_b.char_range,
                    src_b.head_morpheme_indices.clone(),
                    source_surface,
                    source_range,
                    src_b.head_morpheme_indices.clone(),
                    target_surface,
                    target_range,
                    tgt_b.head_morpheme_indices.clone(),
                    format!("bunsetsu_dep:governed_by:{}", occ.rule_id),
                );
                return (Some(rel), Some(occ));
            }
            if let Some((occ, eff_occ)) = self.find_outgoing_governing_occurrence(
                src_b,
                Some(tgt_b),
                src_b.char_range,
                &[
                    ConstructionCategory::DiscourseConnective,
                    ConstructionCategory::CompoundPostposition,
                    ConstructionCategory::ClausalConnective,
                    ConstructionCategory::AdnominalQuotation,
                    ConstructionCategory::FunctionalPredicate,
                ],
            ) {
                let rel = self.build_governed_relation_explanation(
                    format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
                    RelationTargetKind::BunsetsuDep,
                    format!("bdep:{}->{}", src_b.id, tgt_b.id),
                    occ,
                    eff_occ,
                    "衔接",
                    "话语接续",
                    src_b.char_range,
                    src_b.head_morpheme_indices.clone(),
                    source_surface,
                    source_range,
                    src_b.head_morpheme_indices.clone(),
                    target_surface,
                    target_range,
                    tgt_b.head_morpheme_indices.clone(),
                    format!("bunsetsu_dep:governed_by:{}", occ.rule_id),
                );
                return (Some(rel), Some(eff_occ));
            }
            if let Some(occ) = self.find_inbound_skeleton_suppressing_occurrence(src_b, tgt_b) {
                return (None, Some(occ));
            }
        }

        let dep = src_b.dep_label.as_deref().unwrap_or("");
        let eval = RelEvalInput {
            target_kind: RelationTargetKind::BunsetsuDep,
            arg_b: src_b,
            head_b: Some(tgt_b),
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma: self.bunsetsu_head_lemma(src_b),
            head_lemma: self.bunsetsu_head_lemma(tgt_b),
            arg_entity: self.entity_label_for_bunsetsu(src_b),
            head_entity: self.entity_label_for_bunsetsu(tgt_b),
            pred_ops: self.bunsetsu_l4_op_kinds(tgt_b),
            arg_ops: self.bunsetsu_l4_op_kinds(src_b),
            cr_role: None,
            marker_kind: None,
            method: None,
            eff_marker: dep.to_string(),
            primary_particle: None,
            stack: &[],
            dep_label: Some(dep),
        };

        if let Some(rule) = self.select_rule(&eval) {
            if let Some(sup) = self.check_suppressions(rule, &eval) {
                self.suppressed
                    .borrow_mut()
                    .push(crate::construction::SuppressedRelationDiagnostic {
                        l7_ref_id: format!("bdep:{}->{}", src_b.id, tgt_b.id),
                        rule_id: rule.id.clone(),
                        entry_id: rule.entry_id.clone(),
                        suppressed_by: sup.id.clone(),
                        divert_to: sup.divert_to.clone(),
                        representative_range: source_range,
                        representative_surface: source_surface,
                    });
                return (None, None);
            }
            return (
                Some(self.build_explanation_from_rule(
                    rule,
                    &eval,
                    format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
                    format!("bdep:{}->{}", src_b.id, tgt_b.id),
                    source_surface.clone(),
                    source_range,
                    src_b.head_morpheme_indices.clone(),
                    source_range,
                    src_b.head_morpheme_indices.clone(),
                    target_range,
                    tgt_b.head_morpheme_indices.clone(),
                    false,
                )),
                None,
            );
        }

        (None, None)
    }
}

#[cfg(test)]
mod unit_tests {
    use super::super::build_relation_explanations_with_dormant;
    use crate::model::{FeatureField, MorphemeToken, ProviderToken, FIELD_LABELS, FIELD_NAMES};
    use crate::morphology::{
        MorphologyArtifact, MorphologyChain, MorphologyOperator, MorphologyRole, MorphologyState,
    };
    use crate::phrase::{
        AnalysisStatus, BasicArgumentRole, BasicCaseMarkerKind, BasicCaseRelation,
        BunsetsuAttachments, GrammaticalIdentity, ModificationMethod, ModificationRelation,
        NormalizedBunsetsu, PhraseArtifact, TokenIdentity, UdPos,
    };
    use std::collections::HashMap;

    fn mk_tokens(
        specs: &[(&str, &str, &str, &str, UdPos)],
    ) -> (Vec<ProviderToken>, Vec<MorphemeToken>, Vec<TokenIdentity>) {
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut c = 0usize;
        for (i, &(surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
            let end = c + surf.chars().count();
            let mut fields: Vec<FeatureField> = (0..29)
                .map(|idx| FeatureField {
                    index: idx,
                    name: FIELD_NAMES[idx].into(),
                    label: FIELD_LABELS[idx].into(),
                    raw: None,
                    value: None,
                })
                .collect();
            fields[0].value = Some(p0.into());
            fields[1].value = Some(p1.into());
            fields[7].value = Some(lem.into());
            pts.push(ProviderToken {
                index: i,
                surface: surf.into(),
                char_range: [c, end],
                byte_range: [0, 0],
                lexicon_type: "test".into(),
                left_id: 0,
                right_id: 0,
                word_cost: 0,
                total_cost: 0,
                raw_feature: String::new(),
                fields,
            });
            mts.push(MorphemeToken {
                id: format!("m{i}"),
                source_index: i,
                surface: surf.into(),
                char_range: [c, end],
                pos: [Some(p0.into()), Some(p1.into()), None, None],
                lemma: Some(lem.into()),
                reading: None,
                query_forms: Vec::new(),
            });
            tis.push(TokenIdentity {
                morpheme_index: i,
                ginza_token_id: None,
                char_range: [c, end],
                bunsetu_position: None,
                bunsetu_bi_label: None,
                norm_form: None,
                identity: GrammaticalIdentity::observed(ud, None, vec![]),
            });
            c = end;
        }
        (pts, mts, tis)
    }

    #[test]
    fn particle_stack_does_not_bridge_across_brackets_ellipsis_or_content_words() {
        // 「東京に（当時）は住む」：括号+名词插叙不得拼成 relation.stack.ni_ha 或跨界区间「に（当時）は」
        let text = "東京に（当時）は住む";
        let (pts, mts, tis) = mk_tokens(&[
            ("東京", "名詞", "固有名詞", "東京", UdPos::Propn),
            ("に", "助詞", "格助詞", "に", UdPos::Adp),
            ("（", "補助記号", "括弧開", "（", UdPos::Punct),
            ("当時", "名詞", "普通名詞", "当時", UdPos::Noun),
            ("）", "補助記号", "括弧閉", "）", UdPos::Punct),
            ("は", "助詞", "係助詞", "は", UdPos::Adp),
            ("住む", "動詞", "一般", "住む", UdPos::Verb),
        ]);
        let b0 = NormalizedBunsetsu {
            id: "b0".into(),
            char_range: [0, 8],
            morpheme_indices: vec![0, 1, 2, 3, 4, 5],
            ginza_token_ids: vec![],
            head_morpheme_range: [0, 2],
            head_morpheme_indices: vec![0],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Propn, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![1, 5],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b1".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [8, 10],
            morpheme_indices: vec![6],
            ginza_token_ids: vec![],
            head_morpheme_range: [8, 10],
            head_morpheme_indices: vec![6],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![b0, b1],
            case_relations: vec![BasicCaseRelation {
                id: "cr0".into(),
                argument_bunsetsu_id: "b0".into(),
                argument_phrase_id: None,
                argument_char_range: [0, 2],
                marker_kind: BasicCaseMarkerKind::TopicFocus,
                marker_surface: "に（当時）は".into(),
                marker_morpheme_indices: vec![1, 5],
                role: BasicArgumentRole::Oblique,
                predicate_bunsetsu_id: Some("b1".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![],
            occurrences: vec![],
            diagnostics: vec![],
        };
        let (rels, _, _, _) = build_relation_explanations_with_dormant(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            crate::construction::builtin_relation_rules(),
            &HashMap::new(),
        );
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].entry_id, "relation.case.ni");
        assert_eq!(rels[0].representative_surface, "に");
        assert_eq!(rels[0].representative_range, [2, 3]);
        assert_eq!(rels[0].representative_morpheme_indices, vec![1]);
    }

    #[test]
    fn noni_clause_excludes_nominal_no_plus_compound_postposition() {
        // 「提案したのに対し反対した」不得误归为 relation.mod.noni_clause
        let text = "提案したのに対し反対した";
        let (pts, mts, tis) = mk_tokens(&[
            ("提案", "名詞", "普通名詞", "提案", UdPos::Noun),
            ("し", "動詞", "非自立可能", "する", UdPos::Verb),
            ("た", "助動詞", "助動詞", "た", UdPos::Aux),
            ("の", "助詞", "準体助詞", "の", UdPos::Sconj),
            ("に", "助詞", "格助詞", "に", UdPos::Adp),
            ("対し", "動詞", "一般", "対する", UdPos::Verb),
            ("反対", "名詞", "普通名詞", "反対", UdPos::Noun),
            ("し", "動詞", "非自立可能", "する", UdPos::Verb),
            ("た", "助動詞", "助動詞", "た", UdPos::Aux),
        ]);
        let b0 = NormalizedBunsetsu {
            id: "b0".into(),
            char_range: [0, 6],
            morpheme_indices: vec![0, 1, 2, 3, 4],
            ginza_token_ids: vec![],
            head_morpheme_range: [0, 3],
            head_morpheme_indices: vec![0, 1],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments {
                auxiliary_morpheme_indices: vec![2],
                case_morpheme_indices: vec![3, 4],
                ..Default::default()
            },
            is_predicate: true,
            dep_target_bunsetsu_id: Some("b1".into()),
            dep_label: Some("advcl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [6, 12],
            morpheme_indices: vec![5, 6, 7, 8],
            ginza_token_ids: vec![],
            head_morpheme_range: [8, 11],
            head_morpheme_indices: vec![6, 7],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![b0, b1],
            modifications: vec![ModificationRelation {
                id: "mod0".into(),
                modifier_id: "b0".into(),
                head_id: "b1".into(),
                modifier_range: [0, 6],
                modifier_constituent_ranges: vec![[0, 6]],
                head_range: [8, 11],
                method: ModificationMethod::ClausalAdverbial,
                marker_surface: Some("のに".into()),
                evidence: vec![],
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![],
            occurrences: vec![],
            diagnostics: vec![],
        };
        let rules = crate::construction::builtin_relation_rules();
        let has_noni_rule = rules.iter().any(|r| r.id == "r2.mod.noni_clause");
        let (rels, _, suppressed, _) = build_relation_explanations_with_dormant(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            rules,
            &HashMap::new(),
        );
        assert!(rels.iter().all(|r| r.entry_id != "relation.mod.noni_clause"));
        if has_noni_rule {
            assert!(suppressed
                .iter()
                .any(|s| s.suppressed_by == "mod.noni_compound_postposition"));
        }
    }

    #[test]
    fn compound_toiu_does_not_leak_verb_surface_into_free_to_pool() {
        // 1) 非句末「夢と云った話」CompoundCase 抑制，不得进入自由 relation.case.to 池
        let text = "夢と云った話を聞く";
        let (pts, mts, tis) = mk_tokens(&[
            ("夢", "名詞", "普通名詞", "夢", UdPos::Noun),
            ("と", "助詞", "格助詞", "と", UdPos::Adp),
            ("云っ", "動詞", "一般", "言う", UdPos::Verb),
            ("た", "助動詞", "助動詞", "た", UdPos::Aux),
            ("話", "名詞", "普通名詞", "話", UdPos::Noun),
            ("を", "助詞", "格助詞", "を", UdPos::Adp),
            ("聞く", "動詞", "一般", "聞く", UdPos::Verb),
        ]);
        let b0 = NormalizedBunsetsu {
            id: "b0".into(),
            char_range: [0, 5],
            morpheme_indices: vec![0, 1, 2, 3],
            ginza_token_ids: vec![],
            head_morpheme_range: [0, 1],
            head_morpheme_indices: vec![0],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![1, 2, 3],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b1".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [5, 9],
            morpheme_indices: vec![4, 5, 6],
            ginza_token_ids: vec![],
            head_morpheme_range: [7, 9],
            head_morpheme_indices: vec![6],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![b0, b1],
            case_relations: vec![BasicCaseRelation {
                id: "cr_toitta".into(),
                argument_bunsetsu_id: "b0".into(),
                argument_phrase_id: None,
                argument_char_range: [0, 1],
                marker_kind: BasicCaseMarkerKind::CompoundCase,
                marker_surface: "と云った".into(),
                marker_morpheme_indices: vec![1, 2, 3],
                role: BasicArgumentRole::CompoundOblique,
                predicate_bunsetsu_id: Some("b1".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![],
            occurrences: vec![],
            diagnostics: vec![],
        };
        let (rels, _, suppressed, _) = build_relation_explanations_with_dormant(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            crate::construction::builtin_relation_rules(),
            &HashMap::new(),
        );
        assert!(rels.iter().all(|r| r.entry_id != "relation.case.to"));
        assert!(suppressed
            .iter()
            .any(|s| s.suppressed_by == "case.compound_toiu"));
    }

    #[test]
    fn bunsetsu_l4_op_kinds_collects_insertion_on_case_slot() {
        let text = "行きはしない";
        let (pts, mts, tis) = mk_tokens(&[
            ("行き", "動詞", "一般", "行く", UdPos::Verb),
            ("は", "助詞", "係助詞", "は", UdPos::Adp),
            ("し", "動詞", "非自立可能", "する", UdPos::Verb),
            ("ない", "助動詞", "助動詞", "ない", UdPos::Aux),
        ]);
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![MorphologyChain {
                adverb_capabilities: None,
                chain_id: "c0".into(),
                anchor_morpheme: 0,
                anchor_range: [0, 2],
                morpheme_range: [0, 2],
                char_range: [0, 3],
                role: MorphologyRole::Lexical,
                base_lexeme: "行く".into(),
                surface_form: "行きは".into(),
                dictionary_form: "行く".into(),
                lemma_form: "行く".into(),
                lookup_form: "行く".into(),
                display_form: "行く".into(),
                parent_chain_id: None,
                source_ranges: vec![[0, 3]],
                operators: vec![MorphologyOperator {
                    operator_id: "c0:ins".into(),
                    kind: "insertion".into(),
                    source_morpheme_range: [1, 2],
                    char_range: [2, 3],
                    output_state: String::new(),
                    input_state: String::new(),
                    concept_id: "insertion".into(),
                    confidence: 1.0,
                    evidence: vec![],
                    candidates: vec![],
                    label: "插入".into(),
                    description: String::new(),
                    state_before: MorphologyState::default(),
                    state_after: MorphologyState::default(),
                    normalized_form: None,
                    stage: String::new(),
                    executor: "insertion".into(),
                    rule_group: String::new(),
                    input_category: String::new(),
                    output_category: String::new(),
                    terminal_mode: String::new(),
                    order_rank: 0,
                    connection: None,
                    resolution_kind: None,
                    resolved_sense_id: None,
                    sense_scores: Vec::new(),
                }],
                connection_forms: vec![],
                evidence: vec![],
                morpheme_indices: vec![0, 1],
                final_state: MorphologyState::default(),
                core_morpheme_indices: vec![0],
                query_forms: vec![],
                source_evidence: vec![],
                status: "observed".into(),
                terminal: false,
            }],
            occurrences: vec![],
            diagnostics: vec![],
        };
        // head_chain_id 留空，验证仅通过 case_morpheme_indices 也能收集到 insertion 算子
        let b0 = NormalizedBunsetsu {
            id: "b0".into(),
            char_range: [0, 3],
            morpheme_indices: vec![0, 1],
            ginza_token_ids: vec![],
            head_morpheme_range: [0, 2],
            head_morpheme_indices: vec![0],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![1],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b1".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [3, 6],
            morpheme_indices: vec![2, 3],
            ginza_token_ids: vec![],
            head_morpheme_range: [3, 4],
            head_morpheme_indices: vec![2],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments {
                auxiliary_morpheme_indices: vec![3],
                ..Default::default()
            },
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![b0, b1],
            case_relations: vec![BasicCaseRelation {
                id: "cr_ha".into(),
                argument_bunsetsu_id: "b0".into(),
                argument_phrase_id: None,
                argument_char_range: [0, 2],
                marker_kind: BasicCaseMarkerKind::TopicFocus,
                marker_surface: "は".into(),
                marker_morpheme_indices: vec![1],
                role: BasicArgumentRole::Topic,
                predicate_bunsetsu_id: Some("b1".into()),
                clause_id: None,
                entity_label: None,
                evidence: vec![],
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let ctx = super::super::RelContext::new(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            crate::construction::builtin_relation_rules(),
        );
        let ops = ctx.bunsetsu_l4_op_kinds(&phrase.bunsetsu[0]);
        assert!(ops.contains(&"insertion"));
    }
}
