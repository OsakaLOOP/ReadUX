//! L9 · 基于 UD 与 UniDic 的固定语法构式与搭配识别引擎（3-Pass 拓扑分层单向管线）。
//!
//! 设计原则：
//! - 有限局部片段提取：满足必要充分局部条件即命中，不要求整句完整接续，不设 Pending 状态。
//! - 容忍 UD 粗标签与骨架内部依存方向波动：骨架内部以词素邻接与局部连通为准，外部使用容错 DepClass。
//! - 内部扁平非递归：构式内部仅记录扁平组成元素（constituents），尾部 1 层复用 L4 活用链。
//! - 三层单向管线：Pass 1（局部紧邻核心） -> Pass 2（跨文节接续与格搭配） -> Pass 3（非连续呼应框架）。

pub mod schema;
mod clause_relations;
mod collocation_pass;
mod context;
mod correlative_pass;
pub(crate) mod expr;
pub(crate) mod inflection;
mod local_pass;

pub use schema::*;

use crate::{
    model::{MorphemeToken, ProviderToken},
    morphology::MorphologyArtifact,
    phrase::PhraseArtifact,
    source_alignment::SourceAlignmentIndex,
};
use clause_relations::build_clause_relations;
use collocation_pass::run_collocation_pass;
use context::{EvalContext, RawCandidate};
use correlative_pass::run_correlative_pass;
use local_pass::run_local_pass;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// 对单个已对齐文档执行 3-Pass 构式提取，返回完整对象与多维索引。
pub fn analyze(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    alignment: &SourceAlignmentIndex,
) -> ConstructionArtifact {
    analyze_with_pipeline(text, source_tokens, morphemes, morphology, phrase, alignment, None)
}

pub(crate) fn analyze_with_pipeline(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    alignment: &SourceAlignmentIndex,
    mut pipeline: Option<&mut crate::disambiguation::Pipeline<'_>>,
) -> ConstructionArtifact {
    let cat = catalog();
    let ctx = EvalContext::build(text, source_tokens, morphemes, morphology, phrase, alignment);
    let mut diagnostics = Vec::new();

    let mut hard_occ_ids: HashSet<String> = HashSet::new();
    let collect_hard = |cands: &[RawCandidate], set: &mut HashSet<String>| {
        for c in cands {
            if c.sense_resolution == Some(BranchResolution::Hard) {
                set.insert(c.occurrence.id.clone());
            }
        }
    };

    // ---------------- Pass 1: 局部紧邻与核心谓语层 ----------------
    let p1_raw = run_local_pass(&ctx, &cat, ExtractionPass::Pass1LocalCore, &HashSet::new(), &mut diagnostics);
    collect_hard(&p1_raw, &mut hard_occ_ids);
    let mut occurrences = resolve_same_pass_conflicts(p1_raw, &mut diagnostics);

    // 收集 Pass 1 占用的骨架词元与已被 G1 吸收的文节
    let mut pass1_skeleton_morphemes: HashSet<usize> = HashSet::new();
    let mut pass1_g1_bunsetsu: HashSet<usize> = HashSet::new();
    for occ in &occurrences {
        for c in &occ.constituents {
            for &m in &c.morpheme_indices {
                pass1_skeleton_morphemes.insert(m);
            }
        }
        if occ.category == ConstructionCategory::CompoundPostposition {
            for s in &occ.slots {
                if s.role == "argument" {
                    for &m in &s.morpheme_indices {
                        if let Some(bi) = ctx.morpheme_to_bunsetsu[m] {
                            pass1_g1_bunsetsu.insert(bi);
                        }
                    }
                }
            }
        }
    }

    // ---------------- Pass 2: 跨文节接续与格框架搭配层 ----------------
    let mut p2_raw = run_local_pass(
        &ctx,
        &cat,
        ExtractionPass::Pass2CrossBunsetsu,
        &pass1_skeleton_morphemes,
        &mut diagnostics,
    );
    let p2_collocs = run_collocation_pass(
        &ctx,
        &cat,
        &pass1_g1_bunsetsu,
        &pass1_skeleton_morphemes,
        &mut diagnostics,
    );
    p2_raw.extend(p2_collocs);
    collect_hard(&p2_raw, &mut hard_occ_ids);
    let mut p2_resolved = resolve_same_pass_conflicts(p2_raw, &mut diagnostics);

    // 建立 Pass 2 与 Pass 1 的双向平级关联（如 導入しようとしていた [Pass 1] <-> 矢先に [Pass 2]）
    let mut reverse_p1_links: Vec<(usize, String)> = Vec::new();
    for p2 in &mut p2_resolved {
        for s in &p2.slots {
            if s.role == "argument" {
                for (p1_idx, p1) in occurrences.iter().enumerate() {
                    if p1.full_span_range[0] >= s.char_range[0]
                        && p1.full_span_range[1] <= s.char_range[1]
                        && !p2.related_occurrence_ids.contains(&p1.id)
                    {
                        p2.related_occurrence_ids.push(p1.id.clone());
                        reverse_p1_links.push((p1_idx, p2.id.clone()));
                    }
                }
            }
        }
    }
    for (p1_idx, p2_id) in reverse_p1_links {
        if !occurrences[p1_idx].related_occurrence_ids.contains(&p2_id) {
            occurrences[p1_idx].related_occurrence_ids.push(p2_id);
        }
    }
    occurrences.extend(p2_resolved);

    // ---------------- Pass 3: 跨文节/跨小句非连续呼应框架层 ----------------
    let p3_raw = run_correlative_pass(&ctx, &cat, &occurrences, &mut diagnostics);
    collect_hard(&p3_raw, &mut hard_occ_ids);
    let p3_resolved = resolve_same_pass_conflicts(p3_raw, &mut diagnostics);

    // 反向标注被 Pass 3 升级覆盖的单端构式，以及非覆盖态的双向关联构式（如 決して〜ない <-> わけではない）
    let mut superseded_map: HashMap<String, String> = HashMap::new();
    let mut related_from_p3: HashMap<String, Vec<String>> = HashMap::new();
    for p3 in &p3_resolved {
        for sid in &p3.supersedes_occurrence_ids {
            superseded_map.insert(sid.clone(), p3.id.clone());
        }
        for rid in &p3.related_occurrence_ids {
            if !p3.supersedes_occurrence_ids.contains(rid) {
                related_from_p3.entry(rid.clone()).or_default().push(p3.id.clone());
            }
        }
    }
    for occ in &mut occurrences {
        if let Some(by_id) = superseded_map.get(&occ.id) {
            occ.superseded_by_occurrence_id = Some(by_id.clone());
        }
        if let Some(p3_ids) = related_from_p3.get(&occ.id) {
            for pid in p3_ids {
                if !occ.related_occurrence_ids.contains(pid) {
                    occ.related_occurrence_ids.push(pid.clone());
                }
            }
        }
    }
    occurrences.extend(p3_resolved);

    // 按全文起始坐标 + Pass 排序并赋予稳定 ID
    occurrences.sort_by_key(|o| (o.full_span_range[0], o.pass, o.skeleton_ranges[0][0]));

    // ---------------- 初始化构式候选池并构建子域 B 关系（含可拆分构式的休眠回退） ----------------
    for occ in &mut occurrences {
        let Some(rule) = cat.rules.iter().find(|r| r.id == occ.rule_id) else { continue };
        let hard = hard_occ_ids.contains(&occ.id)
            || rule.disambiguation_pool.as_ref().is_some_and(|pool|
                pool.hard_branches.iter().any(|w| w.strip_prefix("variant:")
                    .is_some_and(|v| occ.variant_ids.iter().any(|id| id == v))));
        let parallel = rule.display_mode.as_deref() == Some("parallel");
        if parallel && !hard {
            occ.resolved_sense_id = None;
        }
        if parallel || rule.deterministic || hard {
            occ.status = crate::phrase::AnalysisStatus::Observed;
            occ.candidate_sense_ids.clear();
            occ.resolution_kind = if parallel && !hard {
                crate::disambiguation::SenseResolutionKind::UnscoredAmbiguous
            } else if hard || (rule.deterministic && occ.resolved_sense_id.is_some()) {
                crate::disambiguation::SenseResolutionKind::RuleDeterministic
            } else {
                crate::disambiguation::SenseResolutionKind::Monosemous
            };
            if let Some(pool) = &rule.disambiguation_pool {
                occ.sense_scores = pool.unscored_visible_scores(occ.resolved_sense_id.as_deref());
            }
        } else if let Some(pool) = &rule.disambiguation_pool {
            occ.candidate_sense_ids = pool.candidates(&mut occ.resolved_sense_id);
            occ.status = crate::phrase::AnalysisStatus::Candidate;
            occ.resolution_kind = crate::disambiguation::SenseResolutionKind::UnscoredAmbiguous;
            occ.sense_scores = pool.unscored_visible_scores(occ.resolved_sense_id.as_deref());
        } else {
            occ.resolution_kind = crate::disambiguation::SenseResolutionKind::Monosemous;
        }
    }
    let policies: HashMap<_, _> = cat.rules.iter().filter_map(|rule| {
        let policy = rule.internal_relations.as_ref()?;
        policy.expose_underlying_relations.then_some((rule.id.as_str(), policy))
    }).collect();
    let (mut relation_explanations, dormant_relations, mut suppressed_relations, mut internal) =
        crate::construction_relations::build_relation_explanations_with_dormant(
            text,
            source_tokens,
            morphemes,
            morphology,
            phrase,
            &occurrences,
            &cat.relation_rules,
            &policies,
        );
    let pools: HashMap<&str, &crate::disambiguation::DisambiguationPool> = cat
        .rules
        .iter()
        .filter_map(|r| Some((r.id.as_str(), r.disambiguation_pool.as_ref()?)))
        .chain(
            cat.relation_rules
                .iter()
                .filter_map(|r| Some((r.id.as_str(), r.disambiguation_pool.as_ref()?))),
        )
        .chain(
            cat.morphology_group_rules
                .iter()
                .filter_map(|r| Some((r.id.as_str(), r.disambiguation_pool.as_ref()?))),
        )
        .collect();
    if let Some(pipeline) = pipeline.as_deref_mut() {
        let split_occ_ids = crate::disambiguation::select_construction_senses(
            pipeline,
            morphemes,
            &pools,
            &mut occurrences,
            &mut relation_explanations,
        );
        if !split_occ_ids.is_empty() {
            let split_entries: HashMap<&str, &str> = occurrences
                .iter()
                .filter(|o| split_occ_ids.iter().any(|sid| sid == &o.id))
                .map(|o| (o.id.as_str(), o.entry_id.as_str()))
                .collect();
            relation_explanations.retain(|r| {
                let Some(rid) = r.related_occurrence_id.as_deref() else {
                    return true;
                };
                !split_entries
                    .get(rid)
                    .is_some_and(|&entry_id| entry_id == r.entry_id)
            });
            for r in &mut relation_explanations {
                if let Some(rid) = r.related_occurrence_id.as_deref() {
                    if split_entries.contains_key(rid) {
                        r.related_occurrence_id = None;
                    }
                }
            }
            for (occ_id, rel) in dormant_relations {
                if split_entries.contains_key(occ_id.as_str())
                    && !relation_explanations.iter().any(|existing| existing.id == rel.id)
                {
                    relation_explanations.push(rel);
                }
            }
            relation_explanations.sort_by_key(|r| {
                (
                    r.source_range[0],
                    r.representative_range[0],
                    r.target_range[0],
                )
            });
        }
    }

    // ---------------- 构建多维查询索引与连续活用分组 ----------------
    let mut morpheme_index: BTreeMap<usize, Vec<MorphemeConstructionRef>> = BTreeMap::new();
    let mut category_index: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut shadowed_set: BTreeSet<String> = BTreeSet::new();

    for occ in &occurrences {
        if occ.superseded_by_occurrence_id.as_deref() == Some("split:literal") {
            continue;
        }
        category_index
            .entry(occ.category.code().to_string())
            .or_default()
            .push(occ.id.clone());

        for op_id in &occ.shadowed_l4_operator_ids {
            shadowed_set.insert(op_id.clone());
        }

        let mut skel_ms: HashSet<usize> = HashSet::new();
        for c in &occ.constituents {
            for &m in &c.morpheme_indices {
                skel_ms.insert(m);
            }
        }
        let mut tail_ms: HashSet<usize> = HashSet::new();
        if let Some(ti) = &occ.tail_inflection {
            for &m in &ti.morpheme_indices {
                tail_ms.insert(m);
            }
        }
        let mut arg_ms: HashSet<usize> = HashSet::new();
        for s in &occ.slots {
            if s.role == "argument" || s.role == "consequent" {
                for &m in &s.morpheme_indices {
                    if !skel_ms.contains(&m) && !tail_ms.contains(&m) {
                        arg_ms.insert(m);
                    }
                }
            }
        }

        for m in skel_ms {
            morpheme_index.entry(m).or_default().push(MorphemeConstructionRef {
                occurrence_id: occ.id.clone(),
                rule_id: occ.rule_id.clone(),
                category: occ.category,
                hit_role: ConstructionHitRole::Skeleton,
            });
        }
        for m in tail_ms {
            morpheme_index.entry(m).or_default().push(MorphemeConstructionRef {
                occurrence_id: occ.id.clone(),
                rule_id: occ.rule_id.clone(),
                category: occ.category,
                hit_role: ConstructionHitRole::TailInflection,
            });
        }
        for m in arg_ms {
            morpheme_index.entry(m).or_default().push(MorphemeConstructionRef {
                occurrence_id: occ.id.clone(),
                rule_id: occ.rule_id.clone(),
                category: occ.category,
                hit_role: ConstructionHitRole::Argument,
            });
        }
    }

    let shadowed_l4_set: HashSet<String> = shadowed_set.iter().cloned().collect();
    let mut morphology_groups = crate::construction_morphology_groups::build_morphology_groups(
        text,
        source_tokens,
        morphemes,
        morphology,
        &cat.morphology_group_rules,
        &shadowed_l4_set,
    );
    if let Some(pipeline) = pipeline {
        let sentences = &pipeline.artifact.sentences;
        relation_explanations.retain(|r| {
            if r.related_occurrence_id.is_some() || r.candidate_sense_ids.is_empty() {
                return true;
            }
            let start = r.representative_range[0];
            let i = sentences.partition_point(|s| s.sentence_char_start <= start);
            let Some(reason) = sentences.get(i.saturating_sub(1)).and_then(|s| {
                crate::disambiguation::case_suppression(&r.entry_id, r.representative_range, s)
            }) else {
                return true;
            };
            let Some(rule) = r.evidence.iter().find_map(|s| s.strip_prefix("rule:")) else {
                return true;
            };
            suppressed_relations.push(SuppressedRelationDiagnostic {
                l7_ref_id: r.l7_ref_id.clone(),
                rule_id: rule.into(),
                entry_id: r.entry_id.clone(),
                suppressed_by: reason.into(),
                divert_to: None,
                representative_range: r.representative_range,
                representative_surface: r.representative_surface.clone(),
            });
            false
        });
        internal.retain(|(_, inner)| !relation_explanations.iter().any(|r|
            r.entry_id == inner.entry_id && r.representative_range == inner.representative_range
        ));
        crate::disambiguation::select_remaining_senses(
            pipeline,
            morphemes,
            morphology,
            &pools,
            &mut relation_explanations,
            &mut morphology_groups,
            &internal,
        );
    }
    let clause_relations = build_clause_relations(&ctx, &occurrences);
    let grammar_index = build_unified_grammar_index(
        &occurrences,
        &relation_explanations,
        &morphology_groups,
    );

    ConstructionArtifact {
        schema: SCHEMA.into(),
        occurrences,
        relation_explanations,
        suppressed_relations,
        morphology_groups,
        clause_relations,
        morpheme_index,
        grammar_index,
        category_index,
        shadowed_l4_operator_ids: shadowed_set.into_iter().collect(),
        diagnostics,
    }
}

/// 汇总构式、句法关系与连续活用三类对象，按「代表 > 活用 > 组成」构建统一词元索引。
fn build_unified_grammar_index(
    occurrences: &[ConstructionOccurrence],
    relation_explanations: &[RelationExplanation],
    morphology_groups: &[MorphologyGroupExplanation],
) -> BTreeMap<usize, Vec<MorphemeGrammarRef>> {
    let mut index: BTreeMap<usize, Vec<MorphemeGrammarRef>> = BTreeMap::new();

    for occ in occurrences {
        if occ.superseded_by_occurrence_id.is_some() {
            continue;
        }
        let short_label = occ
            .refined_role
            .clone()
            .unwrap_or_else(|| occ.category.zh_label().into());
        let mut rep_ms: HashSet<usize> = HashSet::new();
        for c in &occ.constituents {
            for &m in &c.morpheme_indices {
                rep_ms.insert(m);
            }
        }
        if let Some(ti) = &occ.tail_inflection {
            for &m in &ti.morpheme_indices {
                rep_ms.insert(m);
            }
        }
        let mut comp_ms: HashSet<usize> = HashSet::new();
        for s in &occ.slots {
            if s.role == "argument" || s.role == "consequent" {
                for &m in &s.morpheme_indices {
                    if !rep_ms.contains(&m) {
                        comp_ms.insert(m);
                    }
                }
            }
        }
        for m in rep_ms {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::Construction,
                target_id: occ.id.clone(),
                entry_id: occ.entry_id.clone(),
                hit_role: GrammarHitRole::Representative,
                short_label: short_label.clone(),
            });
        }
        for m in comp_ms {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::Construction,
                target_id: occ.id.clone(),
                entry_id: occ.entry_id.clone(),
                hit_role: GrammarHitRole::Composition,
                short_label: short_label.clone(),
            });
        }
    }

    for rel in relation_explanations {
        let mut rep_ms: HashSet<usize> = rel.representative_morpheme_indices.iter().copied().collect();
        for &m in &rep_ms {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::Relation,
                target_id: rel.id.clone(),
                entry_id: rel.entry_id.clone(),
                hit_role: GrammarHitRole::Representative,
                short_label: rel.short_label.clone(),
            });
        }
        for &m in rel
            .source_morpheme_indices
            .iter()
            .chain(rel.target_morpheme_indices.iter())
        {
            if rep_ms.insert(m) {
                index.entry(m).or_default().push(MorphemeGrammarRef {
                    target_kind: GrammarRefKind::Relation,
                    target_id: rel.id.clone(),
                    entry_id: rel.entry_id.clone(),
                    hit_role: GrammarHitRole::Composition,
                    short_label: rel.short_label.clone(),
                });
            }
        }
    }

    for mg in morphology_groups {
        for &m in &mg.morpheme_indices {
            index.entry(m).or_default().push(MorphemeGrammarRef {
                target_kind: GrammarRefKind::MorphologyGroup,
                target_id: mg.id.clone(),
                entry_id: mg.entry_id.clone(),
                hit_role: GrammarHitRole::MorphologyGroup,
                short_label: mg.row_label.clone(),
            });
        }
    }

    for refs in index.values_mut() {
        refs.sort_by(|a, b| a.hit_role.cmp(&b.hit_role).then_with(|| a.target_id.cmp(&b.target_id)));
    }
    index
}

// ============================================================================
// 九、冲突消解与轻量分支判定
// ============================================================================

fn resolve_same_pass_conflicts(
    mut candidates: Vec<RawCandidate>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<ConstructionOccurrence> {
    // 按优先级降序 -> 骨架总跨度降序 -> 起始位置升序
    candidates.sort_by(|a, b| {
        let span_a: usize = a
            .occurrence
            .skeleton_ranges
            .iter()
            .map(|r| r[1].saturating_sub(r[0]))
            .sum();
        let span_b: usize = b
            .occurrence
            .skeleton_ranges
            .iter()
            .map(|r| r[1].saturating_sub(r[0]))
            .sum();
        b.priority
            .cmp(&a.priority)
            .then_with(|| span_b.cmp(&span_a))
            .then_with(|| {
                a.occurrence.skeleton_ranges[0][0].cmp(&b.occurrence.skeleton_ranges[0][0])
            })
    });

    let mut accepted: Vec<ConstructionOccurrence> = Vec::new();
    for cand in candidates {
        let overlaps = accepted.iter().any(|acc| {
            cand.occurrence.skeleton_ranges.iter().any(|cr| {
                acc.skeleton_ranges
                    .iter()
                    .any(|ar| cr[0] < ar[1] && ar[0] < cr[1])
            })
        });
        if overlaps {
            diagnostics.push(ConstructionDiagnostic {
                rule_id: cand.occurrence.rule_id.clone(),
                pass: cand.occurrence.pass,
                outcome: "superseded".into(),
                char_range: cand.occurrence.skeleton_ranges[0],
                surface: cand.occurrence.actual_surface.clone(),
                reason: "同层骨架区间存在更高优先级构式，已消解".into(),
            });
            continue;
        }
        accepted.push(cand.occurrence);
    }
    accepted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FeatureField, FIELD_LABELS, FIELD_NAMES};
    use crate::phrase::{
        AnalysisStatus, BunsetsuAttachments, GrammaticalIdentity, NormalizedBunsetsu,
        SyntacticClause, TokenIdentity, UdPos,
    };

    fn make_token(
        idx: usize,
        surface: &str,
        start: usize,
        pos1: &str,
        lemma: &str,
        cform: &str,
    ) -> (ProviderToken, MorphemeToken) {
        let end = start + surface.chars().count();
        let mut fields: Vec<FeatureField> = (0..29)
            .map(|i| FeatureField {
                index: i,
                name: FIELD_NAMES[i].into(),
                label: FIELD_LABELS[i].into(),
                raw: None,
                value: None,
            })
            .collect();
        fields[0].value = Some(pos1.into());
        fields[5].value = Some(cform.into());
        fields[7].value = Some(lemma.into());
        let pt = ProviderToken {
            index: idx,
            surface: surface.into(),
            char_range: [start, end],
            byte_range: [0, 0],
            lexicon_type: "test".into(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields,
        };
        let mt = MorphemeToken {
            id: format!("m{idx}"),
            source_index: idx,
            surface: surface.into(),
            char_range: [start, end],
            pos: [Some(pos1.into()), None, None, None],
            lemma: Some(lemma.into()),
            reading: None,
            query_forms: Vec::new(),
        };
        (pt, mt)
    }

    fn make_identity(m_idx: usize, range: [usize; 2], ud_pos: UdPos) -> TokenIdentity {
        TokenIdentity {
            morpheme_index: m_idx,
            ginza_token_id: None,
            char_range: range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity {
                ud_pos,
                subkind: None,
                fixed_group: None,
                entity_label: None,
                evidence: Vec::new(),
                candidate_identities: Vec::new(),
                status: AnalysisStatus::Observed,
            },
        }
    }

    #[test]
    fn compiled_catalog_loads_all_seven_categories_and_revision() {
        let cat = catalog();
        assert!(!cat.rules.is_empty(), "构式目录规则集不能为空");
        assert!(!catalog_revision().is_empty(), "catalog_revision 不能为空");
        for rule in &cat.rules {
            assert!(
                rule.entry_id.starts_with("construction."),
                "规则 {} 的 entry_id 格式无效：{}",
                rule.id,
                rule.entry_id
            );
            if let MatcherSpec::LocalSkeleton { anchors, .. } = &rule.matcher {
                let count = anchors.fixed_surfaces.len()
                    + anchors.lemmas.len()
                    + anchors.surfaces.len()
                    + anchors.l4_operators.len();
                assert!(count > 0, "规则 {} 缺少编译期锚点", rule.id);
            }
        }
        if readux_pack::is_full_tier_active() {
            assert!(
                cat.rules.len() >= 220,
                "正式构式目录应包含完整扩展规则集（当前 {} 条）",
                cat.rules.len()
            );
            let cats: HashSet<ConstructionCategory> =
                cat.rules.iter().map(|r| r.category).collect();
            assert_eq!(cats.len(), 7, "应完整覆盖 G1-G7 七大构式类别");
        }
    }

    #[test]
    fn matches_local_skeleton_variant_and_exclusions() {
        if !readux_pack::is_full_tier_active() {
            return;
        }
        // 正例：「環境問題についての調査」-> g1.ni_tsuite + variant_id = adnominal
        let text = "環境問題についての調査";
        let specs = [
            ("環境問題", "名詞", "環境問題", "", UdPos::Noun),
            ("に", "助詞", "に", "", UdPos::Adp),
            ("つい", "動詞", "つく", "連用形", UdPos::Verb),
            ("て", "助詞", "て", "", UdPos::Sconj),
            ("の", "助詞", "の", "", UdPos::Adp),
            ("調査", "名詞", "調査", "", UdPos::Noun),
        ];
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut cursor = 0usize;
        for (i, (surf, pos1, lem, cform, ud)) in specs.iter().enumerate() {
            let (pt, mt) = make_token(i, surf, cursor, pos1, lem, cform);
            tis.push(make_identity(i, mt.char_range, *ud));
            cursor = mt.char_range[1];
            pts.push(pt);
            mts.push(mt);
        }
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![
                NormalizedBunsetsu {
                    id: "b0".into(),
                    char_range: [0, 9],
                    morpheme_indices: vec![0, 1, 2, 3, 4],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [0, 4],
                    head_morpheme_indices: vec![0],
                    head_chain_id: None,
                    head_identity: make_identity(0, [0, 4], UdPos::Noun).identity,
                    attachments: BunsetsuAttachments::default(),
                    is_predicate: false,
                    dep_target_bunsetsu_id: Some("b1".into()),
                    dep_label: Some("nmod".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
                NormalizedBunsetsu {
                    id: "b1".into(),
                    char_range: [9, 11],
                    morpheme_indices: vec![5],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [9, 11],
                    head_morpheme_indices: vec![5],
                    head_chain_id: None,
                    head_identity: make_identity(5, [9, 11], UdPos::Noun).identity,
                    attachments: BunsetsuAttachments::default(),
                    is_predicate: false,
                    dep_target_bunsetsu_id: None,
                    dep_label: Some("root".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
            ],
            clauses: vec![SyntacticClause {
                id: "cl0".into(),
                kind: crate::phrase::ClauseKind::Main,
                logical_sentence_id: None,
                quote_scope_id: None,
                parent_clause_id: None,
                head_bunsetsu_id: "b1".into(),
                member_bunsetsu_ids: vec!["b0".into(), "b1".into()],
                text_ranges: vec![[0, 11]],
                connective_surface: None,
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        };
        let align = SourceAlignmentIndex::build(&mts, &[]);

        let artifact = analyze(text, &pts, &mts, &morph, &phrase, &align);
        assert_eq!(artifact.schema, SCHEMA);
        let hit = artifact
            .occurrences
            .iter()
            .find(|o| o.rule_id == "g1.ni_tsuite")
            .expect("应命中 g1.ni_tsuite");
        assert_eq!(hit.entry_id, "construction.ni_tsuite");
        assert_eq!(hit.variant_ids, vec!["adnominal".to_string()]);
        assert_eq!(hit.matched_connection_id.as_deref(), Some("nom_no"));
        assert_eq!(hit.refined_role.as_deref(), Some("主题对象"));
        assert_eq!(hit.actual_surface, "についての");
    }

    #[test]
    fn excludes_numeric_ijou_counter_example() {
        // 反例：「5人以上」-> g2.ijou 应被 exclude_antecedent_pos:NUM 拦截
        let text = "5人以上";
        let specs = [
            ("5", "名詞", "5", "", UdPos::Num),
            ("人", "接尾辞", "人", "", UdPos::Noun),
            ("以上", "名詞", "以上", "", UdPos::Noun),
        ];
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut cursor = 0usize;
        for (i, (surf, pos1, lem, cform, ud)) in specs.iter().enumerate() {
            let (pt, mt) = make_token(i, surf, cursor, pos1, lem, cform);
            tis.push(make_identity(i, mt.char_range, *ud));
            cursor = mt.char_range[1];
            pts.push(pt);
            mts.push(mt);
        }
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![NormalizedBunsetsu {
                id: "b0".into(),
                char_range: [0, 4],
                morpheme_indices: vec![0, 1, 2],
                ginza_token_ids: Vec::new(),
                head_morpheme_range: [0, 2],
                head_morpheme_indices: vec![0, 1],
                head_chain_id: None,
                head_identity: make_identity(1, [1, 2], UdPos::Noun).identity,
                attachments: BunsetsuAttachments::default(),
                is_predicate: false,
                dep_target_bunsetsu_id: None,
                dep_label: Some("root".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        };
        let align = SourceAlignmentIndex::build(&mts, &[]);

        let artifact = analyze(text, &pts, &mts, &morph, &phrase, &align);
        assert!(
            !artifact.occurrences.iter().any(|o| o.rule_id == "g2.ijou"),
            "数量基准「5人以上」不得误报 g2.ijou"
        );
    }

    #[test]
    fn quotative_tte_interrupts_cross_boundary_correlative_and_g2_host() {
        if !readux_pack::is_full_tier_active() {
            return;
        }
        // 1. 「彼女ほど……って、誰も知らない。」：引述「って」必须阻断 G4 跨界配对 g4.hodo_nai
        let text1 = "彼女ほど……って、誰も知らない。";
        let specs1 = [
            ("彼女", "代名詞", "彼女", "", UdPos::Pron),
            ("ほど", "助詞", "ほど", "", UdPos::Adp),
            ("…", "補助記号", "…", "", UdPos::Punct),
            ("…", "補助記号", "…", "", UdPos::Punct),
            ("って", "助詞", "って", "", UdPos::Adp),
            ("、", "補助記号", "、", "", UdPos::Punct),
            ("誰", "代名詞", "誰", "", UdPos::Pron),
            ("も", "助詞", "も", "", UdPos::Adp),
            ("知ら", "動詞", "知る", "未然形", UdPos::Verb),
            ("ない", "助動詞", "ない", "終止形", UdPos::Aux),
            ("。", "補助記号", "。", "", UdPos::Punct),
        ];
        let mut pts1 = Vec::new();
        let mut mts1 = Vec::new();
        let mut tis1 = Vec::new();
        let mut cursor1 = 0usize;
        for (i, (surf, pos0, lem, cform, ud)) in specs1.iter().enumerate() {
            let (pt, mt) = make_token(i, surf, cursor1, pos0, lem, cform);
            tis1.push(make_identity(i, mt.char_range, *ud));
            cursor1 = mt.char_range[1];
            pts1.push(pt);
            mts1.push(mt);
        }
        let phrase1 = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis1,
            bunsetsu: vec![
                NormalizedBunsetsu {
                    id: "b0".into(),
                    char_range: [0, 9],
                    morpheme_indices: vec![0, 1, 2, 3, 4, 5],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [0, 2],
                    head_morpheme_indices: vec![0],
                    head_chain_id: None,
                    head_identity: make_identity(0, [0, 2], UdPos::Pron).identity,
                    attachments: BunsetsuAttachments {
                        case_morpheme_indices: vec![1, 4],
                        punctuation_indices: vec![2, 3, 5],
                        ..Default::default()
                    },
                    is_predicate: false,
                    dep_target_bunsetsu_id: Some("b2".into()),
                    dep_label: Some("obl".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
                NormalizedBunsetsu {
                    id: "b1".into(),
                    char_range: [9, 11],
                    morpheme_indices: vec![6, 7],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [9, 10],
                    head_morpheme_indices: vec![6],
                    head_chain_id: None,
                    head_identity: make_identity(6, [9, 10], UdPos::Pron).identity,
                    attachments: BunsetsuAttachments {
                        case_morpheme_indices: vec![7],
                        ..Default::default()
                    },
                    is_predicate: false,
                    dep_target_bunsetsu_id: Some("b2".into()),
                    dep_label: Some("nsubj".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
                NormalizedBunsetsu {
                    id: "b2".into(),
                    char_range: [11, 16],
                    morpheme_indices: vec![8, 9, 10],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [11, 13],
                    head_morpheme_indices: vec![8],
                    head_chain_id: None,
                    head_identity: make_identity(8, [11, 13], UdPos::Verb).identity,
                    attachments: BunsetsuAttachments {
                        auxiliary_morpheme_indices: vec![9],
                        punctuation_indices: vec![10],
                        ..Default::default()
                    },
                    is_predicate: true,
                    dep_target_bunsetsu_id: None,
                    dep_label: Some("ROOT".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
            ],
            clauses: vec![SyntacticClause {
                id: "cl0".into(),
                kind: crate::phrase::ClauseKind::Main,
                logical_sentence_id: Some("ls0".into()),
                quote_scope_id: None,
                parent_clause_id: None,
                head_bunsetsu_id: "b2".into(),
                member_bunsetsu_ids: vec!["b0".into(), "b1".into(), "b2".into()],
                text_ranges: vec![[0, 16]],
                connective_surface: None,
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };
        let empty_morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        };
        let align1 = SourceAlignmentIndex::build(&mts1, &[]);
        let art1 = analyze(text1, &pts1, &mts1, &empty_morph, &phrase1, &align1);
        assert!(
            !art1.occurrences.iter().any(|o| o.rule_id == "g4.hodo_nai"),
            "引述「って」存在时不得跨边界识别 g4.hodo_nai：{:?}",
            art1.occurrences
        );

        // 2. 「高いとはいえ……って、思える」：g2.towa_ie 可识别片段，但不得跨「って」绑定外层 host_clause 与 ClauseRelationRef
        let text2 = "高いとはいえ……って、思える";
        let specs2 = [
            ("高い", "形容詞", "高い", "終止形", UdPos::Adj),
            ("と", "助詞", "と", "", UdPos::Adp),
            ("は", "助詞", "は", "", UdPos::Adp),
            ("いえ", "動詞", "言う", "已然形", UdPos::Verb),
            ("…", "補助記号", "…", "", UdPos::Punct),
            ("…", "補助記号", "…", "", UdPos::Punct),
            ("って", "助詞", "って", "", UdPos::Adp),
            ("、", "補助記号", "、", "", UdPos::Punct),
            ("思える", "動詞", "思う", "終止形", UdPos::Verb),
        ];
        let mut pts2 = Vec::new();
        let mut mts2 = Vec::new();
        let mut tis2 = Vec::new();
        let mut cursor2 = 0usize;
        for (i, (surf, pos0, lem, cform, ud)) in specs2.iter().enumerate() {
            let (pt, mt) = make_token(i, surf, cursor2, pos0, lem, cform);
            tis2.push(make_identity(i, mt.char_range, *ud));
            cursor2 = mt.char_range[1];
            pts2.push(pt);
            mts2.push(mt);
        }
        let phrase2 = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis2,
            bunsetsu: vec![
                NormalizedBunsetsu {
                    id: "b0".into(),
                    char_range: [0, 11],
                    morpheme_indices: vec![0, 1, 2, 3, 4, 5, 6, 7],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [0, 2],
                    head_morpheme_indices: vec![0],
                    head_chain_id: None,
                    head_identity: make_identity(0, [0, 2], UdPos::Adj).identity,
                    attachments: BunsetsuAttachments {
                        case_morpheme_indices: vec![1, 2, 3, 6],
                        punctuation_indices: vec![4, 5, 7],
                        ..Default::default()
                    },
                    is_predicate: true,
                    dep_target_bunsetsu_id: Some("b1".into()),
                    dep_label: Some("advcl".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
                NormalizedBunsetsu {
                    id: "b1".into(),
                    char_range: [11, 14],
                    morpheme_indices: vec![8],
                    ginza_token_ids: Vec::new(),
                    head_morpheme_range: [11, 14],
                    head_morpheme_indices: vec![8],
                    head_chain_id: None,
                    head_identity: make_identity(8, [11, 14], UdPos::Verb).identity,
                    attachments: BunsetsuAttachments::default(),
                    is_predicate: true,
                    dep_target_bunsetsu_id: None,
                    dep_label: Some("ROOT".into()),
                    adjustments: Vec::new(),
                    status: AnalysisStatus::Observed,
                },
            ],
            clauses: vec![
                SyntacticClause {
                    id: "cl0".into(),
                    kind: crate::phrase::ClauseKind::ComplementQuote,
                    logical_sentence_id: Some("ls0".into()),
                    quote_scope_id: None,
                    parent_clause_id: Some("cl1".into()),
                    head_bunsetsu_id: "b0".into(),
                    member_bunsetsu_ids: vec!["b0".into()],
                    text_ranges: vec![[0, 11]],
                    connective_surface: Some("って".into()),
                    status: AnalysisStatus::Observed,
                },
                SyntacticClause {
                    id: "cl1".into(),
                    kind: crate::phrase::ClauseKind::Main,
                    logical_sentence_id: Some("ls0".into()),
                    quote_scope_id: None,
                    parent_clause_id: None,
                    head_bunsetsu_id: "b1".into(),
                    member_bunsetsu_ids: vec!["b1".into()],
                    text_ranges: vec![[11, 14]],
                    connective_surface: None,
                    status: AnalysisStatus::Observed,
                },
            ],
            ..PhraseArtifact::default()
        };
        let align2 = SourceAlignmentIndex::build(&mts2, &[]);
        let art2 = analyze(text2, &pts2, &mts2, &empty_morph, &phrase2, &align2);
        let towa_ie = art2
            .occurrences
            .iter()
            .find(|o| o.rule_id == "g2.towa_ie")
            .expect("引语内部仍应识别 g2.towa_ie");
        assert!(
            !towa_ie.slots.iter().any(|s| s.role == "host_clause"),
            "g2.towa_ie 不得跨「って」绑定外层 host_clause：{:?}",
            towa_ie.slots
        );
        assert!(
            art2.clause_relations.is_empty(),
            "跨「って」不得生成 ClauseRelationRef：{:?}",
            art2.clause_relations
        );
    }
}
