//! L9 格助词、修饰、并列与文节依存关系解释构建器（子域 B1 / B2 / D）。

use super::lexicon::*;
use super::{RelContext, RelEvalInput};
use crate::{
    construction::{ConstructionCategory, RelationExplanation, RelationTargetKind},
    phrase::{
        AnalysisStatus, BasicArgumentRole, BasicCaseMarkerKind, BasicCaseRelation,
        ModificationMethod, ModificationRelation, NormalizedBunsetsu,
    },
};

impl<'a> RelContext<'a> {
    // ========================================================================
    // 五、格助词与助词叠加栈解释（子域 B1 / B2）
    // ========================================================================

    pub(super) fn explain_case_relation(&self, cr: &BasicCaseRelation) -> Option<RelationExplanation> {
        let arg_b = self.bunsetsu_by_id.get(cr.argument_bunsetsu_id.as_str()).copied()?;
        let pred_b = cr
            .predicate_bunsetsu_id
            .as_deref()
            .and_then(|id| self.bunsetsu_by_id.get(id).copied());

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

        // 收集论元文节末尾所有格/附属助词（以完整捕获助词叠加栈）
        let mut marker_ms = cr.marker_morpheme_indices.clone();
        if marker_ms.is_empty() {
            marker_ms = arg_b.attachments.case_morpheme_indices.clone();
        } else {
            let max_m = *marker_ms.iter().max().unwrap_or(&0);
            for &m in &arg_b.attachments.case_morpheme_indices {
                if m > max_m && !marker_ms.contains(&m) {
                    marker_ms.push(m);
                }
            }
            marker_ms.sort_unstable();
            marker_ms.dedup();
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

        // 若该格标记已被子域 A 复合格助词（G1）吸收，直接关联该构式
        if cr.marker_kind == BasicCaseMarkerKind::CompoundCase
            || cr.role == BasicArgumentRole::CompoundOblique
        {
            if let Some(occ) = self.find_governing_occurrence(
                rep_range,
                &[ConstructionCategory::CompoundPostposition],
            ) {
                let short_label = compact_short_label(
                    occ.refined_role.as_deref().unwrap_or("复合格"),
                );
                return Some(RelationExplanation {
                    id: format!("rel:{}", cr.id),
                    target_kind: RelationTargetKind::CaseRelation,
                    l7_ref_id: cr.id.clone(),
                    entry_id: occ.entry_id.clone(),
                    short_label,
                    refined_role_title: occ
                        .refined_role
                        .clone()
                        .unwrap_or_else(|| "复合格助词".into()),
                    preserves_l7_label: false,
                    status: occ.status,
                    resolved_sense_id: occ.resolved_sense_id.clone(),
                    candidate_sense_ids: occ.candidate_sense_ids.clone(),
                    representative_surface: occ.actual_surface.clone(),
                    representative_range: occ.skeleton_ranges.first().copied().unwrap_or(rep_range),
                    representative_morpheme_indices: marker_ms,
                    source_surface,
                    source_range,
                    source_morpheme_indices,
                    target_surface,
                    target_range,
                    target_morpheme_indices,
                    particle_stack: Vec::new(),
                    related_l4_operator_ids: Vec::new(),
                    related_occurrence_id: Some(occ.id.clone()),
                    clause_relation_kind: occ.clause_relation_kind,
                    evidence: vec![format!("governed_by:{}", occ.rule_id)],
                });
            }
        }

        let stack = if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked || rep_surface.is_empty() {
            rep_surface = source_surface.clone();
            rep_range = source_range;
            marker_ms = source_morpheme_indices.clone();
            Vec::new()
        } else {
            self.decompose_particle_stack(&marker_ms)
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
            let mut rel = self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:{}", cr.id),
                cr.id.clone(),
                rep_surface,
                rep_range,
                marker_ms,
                source_range,
                source_morpheme_indices,
                target_range,
                target_morpheme_indices,
                stack.len() >= 2,
            );
            if rel.related_occurrence_id.is_none() {
                if let Some(occ) = self.find_governing_occurrence(
                    rel.representative_range,
                    &[ConstructionCategory::CorrelativeFrame],
                ) {
                    rel.related_occurrence_id = Some(occ.id.clone());
                }
            }
            return Some(rel);
        }

        Some(RelationExplanation {
            id: format!("rel:{}", cr.id),
            target_kind: RelationTargetKind::CaseRelation,
            l7_ref_id: cr.id.clone(),
            entry_id: "relation.mod.general_dep".into(),
            short_label: "对象".into(),
            refined_role_title: "格成分关联".into(),
            preserves_l7_label: false,
            status: AnalysisStatus::Observed,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: rep_surface,
            representative_range: rep_range,
            representative_morpheme_indices: marker_ms,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            particle_stack: stack,
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec!["case_fallback".into()],
        })
    }

    // ========================================================================
    // 六、修饰与从句关系解释（子域 B3 & 子域 D）
    // ========================================================================

    pub(super) fn explain_modification(&self, mr: &ModificationRelation) -> Option<RelationExplanation> {
        let mod_b = self.bunsetsu_by_id.get(mr.modifier_id.as_str()).copied()?;
        let head_b = self.bunsetsu_by_id.get(mr.head_id.as_str()).copied()?;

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
        }
        if marker_ms.is_empty() {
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

        // 检查是否已由子域 A（G1/G2/G5）主导
        if let Some(occ) = self.find_governing_occurrence(
            rep_range,
            &[
                ConstructionCategory::CompoundPostposition,
                ConstructionCategory::ClausalConnective,
                ConstructionCategory::AdnominalQuotation,
            ],
        ) {
            let short_label = compact_short_label(
                occ.refined_role
                    .as_deref()
                    .unwrap_or_else(|| default_mod_short_label(mr.method)),
            );
            return Some(RelationExplanation {
                id: format!("rel:{}", mr.id),
                target_kind: RelationTargetKind::Modification,
                l7_ref_id: mr.id.clone(),
                entry_id: occ.entry_id.clone(),
                short_label,
                refined_role_title: occ
                    .refined_role
                    .clone()
                    .unwrap_or_else(|| occ.category.zh_label().into()),
                preserves_l7_label: false,
                status: occ.status,
                resolved_sense_id: occ.resolved_sense_id.clone(),
                candidate_sense_ids: occ.candidate_sense_ids.clone(),
                representative_surface: occ.actual_surface.clone(),
                representative_range: occ.skeleton_ranges.first().copied().unwrap_or(rep_range),
                representative_morpheme_indices: marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: Some(occ.id.clone()),
                clause_relation_kind: occ.clause_relation_kind,
                evidence: vec![format!("governed_by:{}", occ.rule_id)],
            });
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
            self.decompose_particle_stack(&marker_ms)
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
            return Some(self.build_explanation_from_rule(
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
            ));
        }

        Some(RelationExplanation {
            id: format!("rel:{}", mr.id),
            target_kind: RelationTargetKind::Modification,
            l7_ref_id: mr.id.clone(),
            entry_id: "relation.mod.general_dep".into(),
            short_label: default_mod_short_label(mr.method).into(),
            refined_role_title: "一般修饰关联".into(),
            preserves_l7_label: true,
            status: AnalysisStatus::Observed,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: eff_rep_surface,
            representative_range: eff_rep_range,
            representative_morpheme_indices: eff_rep_ms,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            particle_stack: stack,
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec!["mod_fallback".into()],
        })
    }

    pub(super) fn explain_coordination(
        &self,
        co: &crate::phrase::CoordinationLink,
    ) -> Option<RelationExplanation> {
        let left_b = self.bunsetsu_by_id.get(co.left_bunsetsu_id.as_str()).copied()?;
        let right_b = self.bunsetsu_by_id.get(co.right_bunsetsu_id.as_str()).copied()?;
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
            return Some(rel);
        }

        Some(RelationExplanation {
            id: format!("rel:{}", co.id),
            target_kind: RelationTargetKind::Coordination,
            l7_ref_id: co.id.clone(),
            entry_id: "relation.mod.coordination".into(),
            short_label: "并列".into(),
            refined_role_title: "成分并列".into(),
            preserves_l7_label: true,
            status: co.status,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: rep_surface,
            representative_range: rep_range,
            representative_morpheme_indices: marker_ms,
            source_surface,
            source_range: left_b.head_morpheme_range,
            source_morpheme_indices: left_b.head_morpheme_indices.clone(),
            target_surface,
            target_range: right_b.head_morpheme_range,
            target_morpheme_indices: right_b.head_morpheme_indices.clone(),
            particle_stack: Vec::new(),
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec!["coordination".into()],
        })
    }

    pub(super) fn explain_bunsetsu_dep(
        &self,
        src_b: &NormalizedBunsetsu,
        target_id: &str,
    ) -> Option<RelationExplanation> {
        let tgt_b = self.bunsetsu_by_id.get(target_id).copied()?;
        let source_range = src_b.head_morpheme_range;
        let source_surface = self.slice(source_range);
        let target_range = tgt_b.head_morpheme_range;
        let target_surface = self.slice(target_range);

        // 若该文节命中了子域 A 话语接续（G6），直接关联
        if let Some(occ) = self.find_governing_occurrence(
            src_b.char_range,
            &[ConstructionCategory::DiscourseConnective],
        ) {
            let slabel = compact_short_label(occ.refined_role.as_deref().unwrap_or("衔接"));
            return Some(RelationExplanation {
                id: format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
                target_kind: RelationTargetKind::BunsetsuDep,
                l7_ref_id: format!("bdep:{}->{}", src_b.id, tgt_b.id),
                entry_id: occ.entry_id.clone(),
                short_label: slabel,
                refined_role_title: occ
                    .refined_role
                    .clone()
                    .unwrap_or_else(|| "话语接续".into()),
                preserves_l7_label: false,
                status: occ.status,
                resolved_sense_id: occ.resolved_sense_id.clone(),
                candidate_sense_ids: occ.candidate_sense_ids.clone(),
                representative_surface: occ.actual_surface.clone(),
                representative_range: occ.skeleton_ranges.first().copied().unwrap_or(src_b.char_range),
                representative_morpheme_indices: src_b.head_morpheme_indices.clone(),
                source_surface,
                source_range,
                source_morpheme_indices: src_b.head_morpheme_indices.clone(),
                target_surface,
                target_range,
                target_morpheme_indices: tgt_b.head_morpheme_indices.clone(),
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: Some(occ.id.clone()),
                clause_relation_kind: occ.clause_relation_kind,
                evidence: vec![format!("bunsetsu_dep:governed_by:{}", occ.rule_id)],
            });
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
            return Some(self.build_explanation_from_rule(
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
            ));
        }

        Some(RelationExplanation {
            id: format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
            target_kind: RelationTargetKind::BunsetsuDep,
            l7_ref_id: format!("bdep:{}->{}", src_b.id, tgt_b.id),
            entry_id: "relation.mod.general_dep".into(),
            short_label: "限定".into(),
            refined_role_title: "一般句法关联".into(),
            preserves_l7_label: false,
            status: AnalysisStatus::Observed,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: source_surface.clone(),
            representative_range: source_range,
            representative_morpheme_indices: src_b.head_morpheme_indices.clone(),
            source_surface,
            source_range,
            source_morpheme_indices: src_b.head_morpheme_indices.clone(),
            target_surface,
            target_range,
            target_morpheme_indices: tgt_b.head_morpheme_indices.clone(),
            particle_stack: Vec::new(),
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec![format!("bunsetsu_dep:{dep}")],
        })
    }
}
