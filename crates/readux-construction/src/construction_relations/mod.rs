//! L9 子域 B & D：UD 句法关系、格助词语义细分、助词叠加栈解析与形态—句法接口桥接引擎。
//!
//! 设计原则：
//! - 直接绑定到 L7 的有意义句法边（`case_relations`、`modifications`、`coordinations` 与有效兜底 `bunsetsu` 依存），
//!   实现「图上精化/保留短标签 + 右侧可展开完整词条」双层结构。
//! - 格助词与助词叠加栈按语言学层级（名词化 / 格 / 举例 / 限定 / 强调 / 主题对比 / 追加 / 接续 / 句末语气）通用分解，
//!   避免针对特定样本做硬编码覆盖。
//! - 子域 D 仅通过 `related_l4_operator_ids` 建立形态—句法桥接，绝不屏蔽底层 L4 算子。

use crate::{
    construction::{
        ConstructionCategory, ConstructionOccurrence, ParticleStackLayer, RelationExplanation,
        RelationRuleSpec, RelationTargetKind, SuppressedRelationDiagnostic,
    },
    model::{MorphemeToken, ProviderToken},
    morphology::MorphologyArtifact,
    phrase::{
        BasicArgumentRole, BasicCaseMarkerKind, ModificationMethod, NormalizedBunsetsu,
        PhraseArtifact, UdPos,
    },
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};


mod builders;
mod lexicon;
mod rule_eval;
#[cfg(test)]
mod tests;

use lexicon::classify_particle_layer;

/// 为 L7 中的所有有意义句法边生成 L9 子域 B/D `RelationExplanation` 列表，并为可拆分构式记录休眠回退边。
///
/// 匹配与语义分支优先由已编译的 R1/R2 声明式规则清单（`rules`，已按优先级降序排列）驱动。
pub(crate) fn build_relation_explanations_with_dormant(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    occurrences: &[ConstructionOccurrence],
    rules: &[RelationRuleSpec],
    policies: &HashMap<&str, &crate::construction::InternalRelationPolicy>,
) -> (
    Vec<RelationExplanation>,
    Vec<(String, RelationExplanation)>,
    Vec<SuppressedRelationDiagnostic>,
    Vec<(String, RelationExplanation)>,
) {
    let mut helper = RelContext::new(text, source_tokens, morphemes, morphology, phrase, occurrences, rules);
    helper.internal_owners.extend(occurrences.iter()
        .filter(|o| policies.contains_key(o.rule_id.as_str()))
        .map(|o| o.id.as_str()));
    let mut out: Vec<RelationExplanation> = Vec::new();
    let mut dormant: Vec<(String, RelationExplanation)> = Vec::new();
    let mut covered_bunsetsu_edges: HashSet<(String, String)> = HashSet::new();
    let mut dormant_covered_edges: HashSet<(String, String)> = HashSet::new();

    // 1. 格关系（含单格助词细类、助词叠加栈、零标记时间/数量与复合格助词关联）
    for cr in &phrase.case_relations {
        let (rel_opt, fb_opt) = helper.explain_case_relation_with_dormant(cr);
        if let Some(rel) = rel_opt {
            if let Some(pred_id) = &cr.predicate_bunsetsu_id {
                covered_bunsetsu_edges.insert((cr.argument_bunsetsu_id.clone(), pred_id.clone()));
            }
            out.push(rel);
        }
        if let Some((occ_id, fb)) = fb_opt {
            if let Some(pred_id) = &cr.predicate_bunsetsu_id {
                dormant_covered_edges.insert((cr.argument_bunsetsu_id.clone(), pred_id.clone()));
            }
            dormant.push((occ_id, fb));
        }
    }

    // 2. 修饰与从句关系（含状修细化、连用细化、の连体、格连体、连体句内外关系、副修、限定等）
    for mr in &phrase.modifications {
        let (rel_opt, fb_opt) = helper.explain_modification_with_dormant(mr);
        if let Some(rel) = rel_opt {
            covered_bunsetsu_edges.insert((mr.modifier_id.clone(), mr.head_id.clone()));
            out.push(rel);
        }
        if let Some((occ_id, fb)) = fb_opt {
            dormant_covered_edges.insert((mr.modifier_id.clone(), mr.head_id.clone()));
            dormant.push((occ_id, fb));
        }
    }

    // 3. 并列关系
    for co in &phrase.coordinations {
        let (rel_opt, fb_opt) = helper.explain_coordination_with_dormant(co);
        if let Some(rel) = rel_opt {
            covered_bunsetsu_edges.insert((co.left_bunsetsu_id.clone(), co.right_bunsetsu_id.clone()));
            out.push(rel);
        }
        if let Some((occ_id, fb)) = fb_opt {
            dormant_covered_edges.insert((co.left_bunsetsu_id.clone(), co.right_bunsetsu_id.clone()));
            dormant.push((occ_id, fb));
        }
    }

    // 4. 其余有意义的文节兜底依存（排除根、标点、独立感叹语以及已由上述三类覆盖的边）
    for b in &phrase.bunsetsu {
        let Some(target_id) = &b.dep_target_bunsetsu_id else {
            continue;
        };
        if covered_bunsetsu_edges.contains(&(b.id.clone(), target_id.clone())) {
            continue;
        }
        if matches!(
            b.dep_label.as_deref(),
            Some("root") | Some("punct") | Some("fixed") | Some("aux") | Some("case") | Some("mark")
        ) {
            continue;
        }
        if matches!(b.head_identity.ud_pos, UdPos::Punct | UdPos::Intj | UdPos::Sym) {
            continue;
        }
        let (rel_opt, fb_opt) = helper.explain_bunsetsu_dep_with_dormant(b, target_id);
        if let Some(rel) = rel_opt {
            out.push(rel);
        }
        if let Some((occ_id, fb)) = fb_opt {
            if !dormant_covered_edges.contains(&(b.id.clone(), target_id.clone())) {
                dormant.push((occ_id, fb));
            }
        }
    }

    out.sort_by_key(|r| (r.source_range[0], r.representative_range[0], r.target_range[0]));
    let suppressed = helper.suppressed.into_inner();
    let mut internal = helper.chain_internal.into_inner();
    dormant.retain(|(id, rel)| {
        let Some(owner) = occurrences.iter().find(|o| o.id == *id) else { return false };
        if let Some(policy) = policies.get(owner.rule_id.as_str()) {
            if policy.entry_ids.is_empty() || policy.entry_ids.contains(&rel.entry_id) {
                let mut inner = rel.clone();
                if let Some(sense) = policy.sense_overrides.get(&rel.entry_id) {
                    inner.resolved_sense_id = Some(sense.clone());
                } else if !inner.candidate_sense_ids.is_empty() {
                    inner.resolved_sense_id = None;
                }
                internal.push((id.clone(), inner));
            }
        }
        RelContext::is_splittable_occurrence(owner)
    });
    (out, dormant, suppressed, internal)
}

/// 为 L7 中的所有有意义句法边生成 L9 子域 B/D `RelationExplanation` 列表。
#[allow(dead_code)]
pub(crate) fn build_relation_explanations(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    occurrences: &[ConstructionOccurrence],
    rules: &[RelationRuleSpec],
) -> Vec<RelationExplanation> {
    build_relation_explanations_with_dormant(
        text,
        source_tokens,
        morphemes,
        morphology,
        phrase,
        occurrences,
        rules,
        &HashMap::new(),
    )
    .0
}

// ============================================================================
// 三、上下文索引与公共辅助
// ============================================================================

struct RelContext<'a> {
    chain_internal: RefCell<Vec<(String, RelationExplanation)>>,
    internal_owners: HashSet<&'a str>,
    chars: Vec<char>,
    source_tokens: &'a [ProviderToken],
    morphemes: &'a [MorphemeToken],
    morphology: &'a MorphologyArtifact,
    phrase: &'a PhraseArtifact,
    occurrences: &'a [ConstructionOccurrence],
    rules: &'a [RelationRuleSpec],
    bunsetsu_by_id: HashMap<&'a str, &'a NormalizedBunsetsu>,
    chain_by_id: HashMap<&'a str, usize>,
    morpheme_to_l4_ops: HashMap<usize, Vec<(String, String)>>, // morpheme_idx -> [(op_id, op_kind)]
    suppressed: RefCell<Vec<SuppressedRelationDiagnostic>>,
}

struct RelEvalInput<'a> {
    target_kind: RelationTargetKind,
    arg_b: &'a NormalizedBunsetsu,
    head_b: Option<&'a NormalizedBunsetsu>,
    source_surface: &'a str,
    target_surface: &'a str,
    arg_lemma: String,
    head_lemma: String,
    arg_entity: Option<&'a str>,
    head_entity: Option<&'a str>,
    pred_ops: Vec<&'a str>,
    arg_ops: Vec<&'a str>,
    cr_role: Option<BasicArgumentRole>,
    marker_kind: Option<BasicCaseMarkerKind>,
    method: Option<ModificationMethod>,
    eff_marker: String,
    primary_particle: Option<String>,
    stack: &'a [ParticleStackLayer],
    dep_label: Option<&'a str>,
}

impl<'a> RelContext<'a> {
    fn new(
        text: &'a str,
        source_tokens: &'a [ProviderToken],
        morphemes: &'a [MorphemeToken],
        morphology: &'a MorphologyArtifact,
        phrase: &'a PhraseArtifact,
        occurrences: &'a [ConstructionOccurrence],
        rules: &'a [RelationRuleSpec],
    ) -> Self {
        let bunsetsu_by_id = phrase
            .bunsetsu
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect();
        let chain_by_id = morphology
            .chains
            .iter()
            .enumerate()
            .map(|(idx, c)| (c.chain_id.as_str(), idx))
            .collect();
        let mut morpheme_to_l4_ops: HashMap<usize, Vec<(String, String)>> = HashMap::new();
        for chain in &morphology.chains {
            for op in &chain.operators {
                let [s, e] = op.source_morpheme_range;
                for m in s..e {
                    morpheme_to_l4_ops
                        .entry(m)
                        .or_default()
                        .push((op.operator_id.clone(), op.kind.clone()));
                }
            }
        }
        Self {
            chars: text.chars().collect(),
            source_tokens,
            morphemes,
            morphology,
            phrase,
            occurrences,
            rules,
            bunsetsu_by_id,
            chain_by_id,
            morpheme_to_l4_ops,
            internal_owners: HashSet::new(),
            chain_internal: RefCell::new(Vec::new()),
            suppressed: RefCell::new(Vec::new()),
        }
    }

    fn slice(&self, range: [usize; 2]) -> String {
        let s = range[0].min(self.chars.len());
        let e = range[1].min(self.chars.len());
        if s >= e {
            return String::new();
        }
        self.chars[s..e].iter().collect()
    }

    fn lemma(&self, m_idx: usize) -> &str {
        self.morphemes
            .get(m_idx)
            .and_then(|m| m.lemma.as_deref())
            .or_else(|| self.morphemes.get(m_idx).map(|m| m.surface.as_str()))
            .unwrap_or("")
    }

    fn cform(&self, m_idx: usize) -> &str {
        self.source_tokens
            .get(m_idx)
            .and_then(|t| t.fields.get(5))
            .and_then(|f| f.value.as_deref())
            .unwrap_or("")
    }

    fn pos_sub2(&self, m_idx: usize) -> &str {
        self.morphemes
            .get(m_idx)
            .and_then(|m| m.pos[2].as_deref())
            .unwrap_or("")
    }

    fn entity_label_for_bunsetsu(&self, b: &'a NormalizedBunsetsu) -> Option<&'a str> {
        if let Some(lbl) = b.head_identity.entity_label.as_deref() {
            return Some(lbl);
        }
        for &m in &b.head_morpheme_indices {
            if let Some(ti) = self.phrase.token_identities.get(m) {
                if let Some(lbl) = ti.identity.entity_label.as_deref() {
                    return Some(lbl);
                }
            }
        }
        None
    }

    fn bunsetsu_head_lemma(&self, b: &NormalizedBunsetsu) -> String {
        if let Some(cid) = b.head_chain_id.as_deref() {
            if let Some(&cidx) = self.chain_by_id.get(cid) {
                let c = &self.morphology.chains[cidx];
                if !c.dictionary_form.is_empty() {
                    return c.dictionary_form.clone();
                }
                if !c.lemma_form.is_empty() {
                    return c.lemma_form.clone();
                }
            }
        }
        for &m in b.head_morpheme_indices.iter().rev() {
            let lem = self.lemma(m);
            if !lem.is_empty() {
                return lem.to_string();
            }
        }
        self.slice(b.head_morpheme_range)
    }

    fn bunsetsu_l4_op_kinds(&self, b: &NormalizedBunsetsu) -> Vec<&str> {
        let mut out = Vec::new();
        if let Some(cid) = b.head_chain_id.as_deref() {
            if let Some(&cidx) = self.chain_by_id.get(cid) {
                for op in &self.morphology.chains[cidx].operators {
                    out.push(op.kind.as_str());
                }
            }
        }
        // 同步收集同文节补助链、接续链与格助词槽上的 L4 算子（如「〜てもらう」「〜ていただくが」「〜たい」与「は」槽位上的 `insertion`），供构式/格关系规则匹配。
        for &m_idx in b
            .attachments
            .auxiliary_morpheme_indices
            .iter()
            .chain(&b.attachments.connective_morpheme_indices)
            .chain(&b.attachments.case_morpheme_indices)
        {
            if let Some(ops) = self.morpheme_to_l4_ops.get(&m_idx) {
                for (_, kind) in ops {
                    if !out.contains(&kind.as_str()) {
                        out.push(kind.as_str());
                    }
                }
            }
        }
        out
    }

    fn bunsetsu_is_past(&self, b: &NormalizedBunsetsu) -> bool {
        let ops = self.bunsetsu_l4_op_kinds(b);
        if ops
            .iter()
            .any(|k| matches!(*k, "past" | "copula_past" | "polite_past"))
        {
            return true;
        }
        b.morpheme_indices.iter().any(|&m| {
            let surf = self.morphemes[m].surface.as_str();
            let pos0 = self.morphemes[m].pos[0].as_deref().unwrap_or("");
            pos0 == "助動詞" && matches!(surf, "た" | "だ" | "まし" | "でし")
        })
    }

    fn bunsetsu_is_negative(&self, b: &NormalizedBunsetsu) -> bool {
        let ops = self.bunsetsu_l4_op_kinds(b);
        if ops.iter().any(|k| k.contains("negative")) {
            return true;
        }
        b.morpheme_indices.iter().any(|&m| {
            matches!(
                self.morphemes[m].lemma.as_deref(),
                Some("ない" | "無い" | "ぬ" | "ず" | "まい")
            )
        })
    }

    fn find_governing_occurrence(
        &self,
        marker_range: [usize; 2],
        categories: &[ConstructionCategory],
    ) -> Option<&'a ConstructionOccurrence> {
        if marker_range[1] <= marker_range[0] {
            return None;
        }
        self.occurrences.iter().find(|occ| {
            occ.superseded_by_occurrence_id.is_none()
                && categories.contains(&occ.category)
                && occ
                    .skeleton_ranges
                    .iter()
                    .any(|sr| sr[0] < marker_range[1] && marker_range[0] < sr[1])
        })
    }

    /// 展开构式的连续骨架区间集合（末段包含尾活用外延）。
    pub(super) fn contiguous_skeleton_spans(occ: &ConstructionOccurrence) -> Vec<[usize; 2]> {
        occ.skeleton_ranges
            .iter()
            .enumerate()
            .map(|(idx, &sr)| {
                if idx + 1 == occ.skeleton_ranges.len() {
                    if let Some(ti) = &occ.tail_inflection {
                        return [sr[0], sr[1].max(ti.char_range[1])];
                    }
                }
                sr
            })
            .collect()
    }

    /// 若构式被 Pass 3 呼应框架覆盖，沿链解析最终生效构式。
    pub(super) fn resolve_effective_occurrence(
        &self,
        occ: &'a ConstructionOccurrence,
    ) -> &'a ConstructionOccurrence {
        let mut cur = occ;
        for _ in 0..4 {
            let Some(next_id) = cur.superseded_by_occurrence_id.as_deref() else {
                break;
            };
            let Some(next) = self.occurrences.iter().find(|o| o.id == next_id) else {
                break;
            };
            cur = next;
        }
        cur
    }

    pub(super) fn is_splittable_occurrence(occ: &ConstructionOccurrence) -> bool {
        occ.superseded_by_occurrence_id.is_none()
            && occ.candidate_sense_ids.iter().any(|s| s == "literal_split")
    }

    /// 判断 L7 句法边是否完全落入同一非 G7 构式的连续骨架内部，并返回抑制该边的构式实例。
    pub(super) fn find_skeleton_suppressing_occurrence(
        &self,
        src_b: &NormalizedBunsetsu,
        tgt_b: &NormalizedBunsetsu,
    ) -> Option<&'a ConstructionOccurrence> {
        let src_hr = src_b.head_morpheme_range;
        let tgt_hr = tgt_b.head_morpheme_range;
        self.occurrences.iter().find(|occ| {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.category == ConstructionCategory::IdiomaticCollocation
            {
                return false;
            }
            Self::contiguous_skeleton_spans(occ).into_iter().any(|sr| {
                src_hr[0] >= sr[0]
                    && src_hr[1] <= sr[1]
                    && tgt_hr[0] >= sr[0]
                    && tgt_hr[1] <= sr[1]
            })
        })
    }

    /// 判断论元标记区间（及无目标谓语或谓语在同骨架内时）是否落入非 G7 构式骨架内部，避免碎片泄漏。
    pub(super) fn find_marker_inside_construction_skeleton(
        &self,
        rep_range: [usize; 2],
        pred_b: Option<&NormalizedBunsetsu>,
    ) -> Option<&'a ConstructionOccurrence> {
        if rep_range[1] <= rep_range[0] {
            return None;
        }
        self.occurrences.iter().find(|occ| {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.category == ConstructionCategory::IdiomaticCollocation
            {
                return false;
            }
            Self::contiguous_skeleton_spans(occ).into_iter().any(|sr| {
                let marker_is_covered = rep_range[0] >= sr[0] && rep_range[1] <= sr[1];
                let predicate_is_covered = pred_b.is_none_or(|pb| {
                    pb.head_morpheme_range[0] >= sr[0] && pb.head_morpheme_range[1] <= sr[1]
                });
                marker_is_covered
                    && (predicate_is_covered
                        // 接续构式开头的助词属于构式，其依存目标常在后续主句。
                        || (occ.category == ConstructionCategory::ClausalConnective
                            && rep_range[0] == sr[0]
                            && rep_range[1] < sr[1])
                        || matches!(
                            occ.category,
                            ConstructionCategory::CorrelativeFrame
                                | ConstructionCategory::DiscourseConnective
                        ))
            })
        })
    }

    /// 检查 L7 边是否属于 `g4.niwa_ga_same_lemma` 内部跨越 `spans[0] -> spans[1]` 的 `には` 碎片边。
    pub(super) fn find_niwa_same_lemma_internal_owner(
        &self,
        arg_b: &NormalizedBunsetsu,
        pred_b: &NormalizedBunsetsu,
        rep_range: [usize; 2],
    ) -> Option<&'a ConstructionOccurrence> {
        if rep_range[1] <= rep_range[0] {
            return None;
        }
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        self.occurrences.iter().find(|occ| {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.rule_id != "g4.niwa_ga_same_lemma"
                || occ.skeleton_ranges.len() < 2
            {
                return false;
            }
            let spans = Self::contiguous_skeleton_spans(occ);
            let head_r = spans[0];
            let tail_r = *spans.last().unwrap();
            overlaps(arg_b.head_morpheme_range, head_r)
                && overlaps(pred_b.head_morpheme_range, tail_r)
                && rep_range[0] >= head_r[0]
                && rep_range[1] <= head_r[1]
        })
    }

    /// 检查 `g4.hodo_nai` 命中时位于其 `head` 与否定存在 `tail` 之间且指向 `tail` 的 `は` 论元边。
    pub(super) fn find_hodo_nai_topic_owner(
        &self,
        pred_b: &NormalizedBunsetsu,
        rep_range: [usize; 2],
    ) -> Option<&'a ConstructionOccurrence> {
        if rep_range[1] <= rep_range[0] {
            return None;
        }
        let pred_lemma = self.bunsetsu_head_lemma(pred_b);
        if !matches!(
            pred_lemma.as_str(),
            "ない" | "無い" | "ある" | "有る" | "いる" | "居る" | "おる" | "ござる"
        ) {
            return None;
        }
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        self.occurrences.iter().find(|occ| {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.rule_id != "g4.hodo_nai"
                || occ.skeleton_ranges.len() < 2
            {
                return false;
            }
            let spans = Self::contiguous_skeleton_spans(occ);
            let head_r = spans[0];
            let tail_r = *spans.last().unwrap();
            rep_range[0] >= head_r[1]
                && rep_range[1] <= tail_r[0]
                && overlaps(pred_b.head_morpheme_range, tail_r)
        })
    }

    /// 检查 L7 边是否属于 G4 呼应框架的头尾连接（含陈述副词的误挂载修饰边）。
    pub(super) fn find_correlative_relation_owner(
        &self,
        src_b: &NormalizedBunsetsu,
        tgt_b: Option<&NormalizedBunsetsu>,
        is_advmod: bool,
    ) -> Option<&'a ConstructionOccurrence> {
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        for occ in self.occurrences {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.category != ConstructionCategory::CorrelativeFrame
                || occ.skeleton_ranges.len() < 2
            {
                continue;
            }
            let spans = Self::contiguous_skeleton_spans(occ);
            let head_r = spans[0];
            let tail_r = *spans.last().unwrap();
            let src_hits_head = (overlaps(src_b.head_morpheme_range, head_r)
                || (head_r[0] >= src_b.char_range[0] && head_r[1] <= src_b.char_range[1]))
                && !overlaps(src_b.head_morpheme_range, tail_r);
            if !src_hits_head {
                continue;
            }
            if let Some(tb) = tgt_b {
                if tb.id != src_b.id
                    && (overlaps(tb.head_morpheme_range, tail_r)
                        || overlaps(tb.char_range, tail_r))
                {
                    return Some(occ);
                }
            }
            if is_advmod
                && src_b.head_morpheme_range[0] >= head_r[0]
                && src_b.head_morpheme_range[1] <= head_r[1]
                && src_b.attachments.case_morpheme_indices.is_empty()
                && src_b.attachments.connective_morpheme_indices.is_empty()
            {
                return Some(occ);
            }
        }
        None
    }

    /// 检查 L7 修饰边是否为 G4 呼应框尾端已吸收的接续或定语修饰碎片（如 `g4.shi_shi` 尾端 `し`、`g4.niwa_ga_same_lemma` 尾端 `が/けど`、`g4.yori_hou_ga` `の`）。
    pub(super) fn find_correlative_tail_suppressing_owner(
        &self,
        src_b: &NormalizedBunsetsu,
        tgt_b: &NormalizedBunsetsu,
        method: ModificationMethod,
    ) -> Option<&'a ConstructionOccurrence> {
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        for occ in self.occurrences {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.category != ConstructionCategory::CorrelativeFrame
                || occ.skeleton_ranges.len() < 2
            {
                continue;
            }
            let spans = Self::contiguous_skeleton_spans(occ);
            let tail_r = *spans.last().unwrap();
            match occ.rule_id.as_str() {
                "g4.shi_shi" if method == ModificationMethod::ClausalAdverbial => {
                    let has_shi = src_b.attachments.connective_morpheme_indices.iter().any(|&m| {
                        self.morphemes[m].surface == "し"
                    }) || src_b.attachments.case_morpheme_indices.iter().any(|&m| {
                        self.morphemes[m].surface == "し"
                    });
                    if has_shi && (overlaps(src_b.head_morpheme_range, tail_r) || overlaps(src_b.head_morpheme_range, spans[0])) {
                        return Some(occ);
                    }
                }
                "g4.niwa_ga_same_lemma" if method == ModificationMethod::ClausalAdverbial => {
                    let has_ga_kedo = src_b.attachments.connective_morpheme_indices.iter().any(|&m| {
                        matches!(self.morphemes[m].surface.as_str(), "が" | "けど" | "けれど" | "けれども")
                    });
                    if has_ga_kedo && overlaps(src_b.head_morpheme_range, tail_r) {
                        return Some(occ);
                    }
                }
                "g4.yori_hou_ga" if method == ModificationMethod::NoAttributive => {
                    if overlaps(tgt_b.head_morpheme_range, tail_r) {
                        return Some(occ);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// 检查 L7 修饰边是否指向非 G7 构式骨架内部且被该构式的骨架或前接槽位（antecedent）吸收。
    pub(super) fn find_inbound_skeleton_suppressing_occurrence(
        &self,
        mod_b: &NormalizedBunsetsu,
        head_b: &NormalizedBunsetsu,
    ) -> Option<&'a ConstructionOccurrence> {
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        self.occurrences.iter().find(|occ| {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.category == ConstructionCategory::IdiomaticCollocation
            {
                return false;
            }
            let spans = Self::contiguous_skeleton_spans(occ);
            if !spans.iter().any(|sr| overlaps(head_b.head_morpheme_range, *sr)) {
                return false;
            }
            // 多文节构式骨架内部连用修饰（如 `ように -> している`）
            let mod_hits_skeleton = spans.iter().any(|sr| {
                overlaps(mod_b.head_morpheme_range, *sr) || overlaps(mod_b.char_range, *sr)
            });
            if mod_hits_skeleton {
                return true;
            }
            // 前接槽位（antecedent）入向修饰构式骨架（如 `雨が降る -> 恐れ`、`健康の -> ため`、`鳴るが -> 早いか`）
            let mod_in_argument = occ.slots.iter().any(|s| {
                s.role == "argument"
                    && overlaps(mod_b.head_morpheme_range, s.char_range)
                    && mod_b.char_range[1] <= occ.skeleton_ranges[0][0]
            });
            if mod_in_argument {
                return true;
            }
            // 被 G4 分裂/定义框架覆盖的尾端 G2/G3（如 `読書とは知識を深めることだ` 中的 `知識を深める -> こと`）
            if occ.category == ConstructionCategory::CorrelativeFrame && occ.skeleton_ranges.len() >= 2 {
                let tail_r = *spans.last().unwrap();
                if overlaps(head_b.head_morpheme_range, tail_r) {
                    let in_superseded_tail_arg = self.occurrences.iter().any(|sub| {
                        sub.superseded_by_occurrence_id.as_deref() == Some(occ.id.as_str())
                            && sub.slots.iter().any(|s| {
                                s.role == "argument"
                                    && overlaps(mod_b.head_morpheme_range, s.char_range)
                            })
                    });
                    if in_superseded_tail_arg {
                        return true;
                    }
                }
            }
            false
        })
    }

    /// 查找主导「构式骨架 → 外层目标」出向关系的子域 A 构式（优先活跃构式，其次关联至外层呼应框架）。
    pub(super) fn find_outgoing_governing_occurrence(
        &self,
        src_b: &NormalizedBunsetsu,
        tgt_b: Option<&NormalizedBunsetsu>,
        rep_range: [usize; 2],
        categories: &[ConstructionCategory],
    ) -> Option<(&'a ConstructionOccurrence, &'a ConstructionOccurrence)> {
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        let matches_occ = |occ: &ConstructionOccurrence| -> bool {
            if !categories.contains(&occ.category) {
                return false;
            }
            let spans = Self::contiguous_skeleton_spans(occ);
            let src_in_skel = (rep_range[1] > rep_range[0]
                && spans.iter().any(|sr| {
                    overlaps(*sr, rep_range)
                        || (matches!(
                            occ.category,
                            ConstructionCategory::CompoundPostposition
                                | ConstructionCategory::ClausalConnective
                        ) && sr[1] == rep_range[0]
                            && rep_range[0] >= src_b.char_range[0]
                            && rep_range[1] <= src_b.char_range[1])
                }))
                || spans
                    .iter()
                    .any(|sr| overlaps(*sr, src_b.head_morpheme_range));
            if !src_in_skel {
                return false;
            }
            if let Some(tb) = tgt_b {
                if spans.iter().any(|sr| overlaps(*sr, tb.head_morpheme_range)) {
                    return false;
                }
            }
            true
        };

        if let Some(occ) = self
            .occurrences
            .iter()
            .find(|occ| occ.superseded_by_occurrence_id.is_none() && matches_occ(occ))
        {
            return Some((occ, occ));
        }
        if let Some(occ) = self
            .occurrences
            .iter()
            .find(|occ| occ.superseded_by_occurrence_id.is_some() && matches_occ(occ))
        {
            return Some((occ, self.resolve_effective_occurrence(occ)));
        }
        None
    }

    /// 查找主导「论元 → 谓语」搭配边的 G7 惯用搭配构式。
    pub(super) fn find_collocation_owner(
        &self,
        src_b: &NormalizedBunsetsu,
        tgt_b: &NormalizedBunsetsu,
    ) -> Option<&'a ConstructionOccurrence> {
        let overlaps = |a: [usize; 2], b: [usize; 2]| a[0] < b[1] && b[0] < a[1];
        self.occurrences.iter().find(|occ| {
            if occ.superseded_by_occurrence_id.is_some()
                || occ.category != ConstructionCategory::IdiomaticCollocation
            {
                return false;
            }
            let arg_slot = occ.slots.iter().find(|s| s.name == "arg");
            let pred_slot = occ.slots.iter().find(|s| s.name == "pred");
            match (arg_slot, pred_slot) {
                (Some(a), Some(p)) => {
                    overlaps(src_b.head_morpheme_range, a.char_range)
                        && overlaps(tgt_b.head_morpheme_range, p.char_range)
                }
                _ => false,
            }
        })
    }

    fn collect_related_l4_ops(&self, morpheme_indices: &[usize], kinds: &[String]) -> Vec<String> {
        let mut ids = Vec::new();
        if kinds.is_empty() {
            return ids;
        }
        for &m in morpheme_indices {
            if let Some(ops) = self.morpheme_to_l4_ops.get(&m) {
                for (op_id, op_kind) in ops {
                    if kinds.iter().any(|k| k == op_kind) && !ids.contains(op_id) {
                        ids.push(op_id.clone());
                    }
                }
            }
        }
        ids
    }

    fn range_of_morphemes(&self, indices: &[usize]) -> [usize; 2] {
        let Some(&first) = indices.first() else {
            return [0, 0];
        };
        let Some(&last) = indices.last() else {
            return [0, 0];
        };
        let start = self.morphemes.get(first).map(|m| m.char_range[0]).unwrap_or(0);
        let end = self.morphemes.get(last).map(|m| m.char_range[1]).unwrap_or(start);
        [start, end]
    }

    /// 判断文本片段是否包含禁止助词栈跨界拼接的边界符号（括号、引号、书名号、换行符或省略号）。
    fn contains_stack_barrier_text(text: &str) -> bool {
        text.contains("...")
            || text.chars().any(|c| {
                matches!(
                    c,
                    '（' | '）'
                        | '('
                        | ')'
                        | '「'
                        | '」'
                        | '『'
                        | '』'
                        | '［'
                        | '］'
                        | '['
                        | ']'
                        | '《'
                        | '》'
                        | '〈'
                        | '〉'
                        | '【'
                        | '】'
                        | '\n'
                        | '\r'
                        | '…'
                        | '⋯'
                )
            })
    }

    /// 判断词素索引 `left_m` 与 `right_m` 之间是否存在禁止助词栈跨界拼接的阻隔（括号/引号/书名号、换行、省略号或实词插入片段）。
    pub(super) fn has_stack_barrier_between(&self, left_m: usize, right_m: usize) -> bool {
        if right_m <= left_m {
            return false;
        }
        let Some(left_tok) = self.morphemes.get(left_m) else {
            return true;
        };
        let Some(right_tok) = self.morphemes.get(right_m) else {
            return true;
        };
        if right_tok.char_range[0] > left_tok.char_range[1] {
            let gap = self.slice([left_tok.char_range[1], right_tok.char_range[0]]);
            if Self::contains_stack_barrier_text(&gap) {
                return true;
            }
        }
        for k in (left_m + 1)..right_m {
            let Some(mid) = self.morphemes.get(k) else {
                return true;
            };
            if Self::contains_stack_barrier_text(&mid.surface) {
                return true;
            }
            let pos0 = mid.pos[0].as_deref().unwrap_or("");
            if matches!(
                pos0,
                "名詞"
                    | "代名詞"
                    | "動詞"
                    | "形容詞"
                    | "形状詞"
                    | "副詞"
                    | "連体詞"
                    | "感動詞"
                    | "接頭辞"
                    | "接尾辞"
            ) {
                return true;
            }
        }
        false
    }

    /// 截取有序词素索引中首段无跨界阻隔的连续前缀（用于格关系与格连体助词标记区间）。
    pub(super) fn trim_contiguous_marker_prefix(&self, indices: &[usize]) -> Vec<usize> {
        let mut out = Vec::with_capacity(indices.len());
        for &m in indices {
            if let Some(&prev) = out.last() {
                if self.has_stack_barrier_between(prev, m) {
                    break;
                }
            }
            out.push(m);
        }
        out
    }

    /// 截取有序词素索引中末段无跨界阻隔的连续后缀（用于状语从句末尾接续助词标记区间）。
    pub(super) fn trim_contiguous_marker_suffix(&self, indices: &[usize]) -> Vec<usize> {
        let Some(&last) = indices.last() else {
            return Vec::new();
        };
        let mut start = indices.len() - 1;
        let mut cur = last;
        while start > 0 {
            let prev = indices[start - 1];
            if self.has_stack_barrier_between(prev, cur) {
                break;
            }
            cur = prev;
            start -= 1;
        }
        indices[start..].to_vec()
    }

    /// 通用多层助词叠加栈拆解：识别连续功能助词并标明各层语法职能（跳过非助词成分，遇跨界阻隔即中止拼接）。
    fn decompose_particle_stack(&self, indices: &[usize], is_quote_context: bool) -> Vec<ParticleStackLayer> {
        self.decompose_particle_stack_with_aux_de(indices, is_quote_context, false)
    }

    /// 通用多层助词叠加栈拆解；当 `allow_aux_de` 为真时，将作为格标记还原的 `助動詞 で` 视为格层 `で`。
    pub(super) fn decompose_particle_stack_with_aux_de(
        &self,
        indices: &[usize],
        is_quote_context: bool,
        allow_aux_de: bool,
    ) -> Vec<ParticleStackLayer> {
        let mut layers: Vec<ParticleStackLayer> = Vec::new();
        for &m in indices {
            if let Some(prev) = layers.last() {
                if let Some(&prev_m) = prev.morpheme_indices.last() {
                    if self.has_stack_barrier_between(prev_m, m) {
                        break;
                    }
                }
            }
            let Some(tok) = self.morphemes.get(m) else {
                continue;
            };
            let surf = tok.surface.as_str();
            let lem = self.lemma(m);
            let pos0 = tok.pos[0].as_deref().unwrap_or("");
            let pos1 = tok.pos[1].as_deref().unwrap_or("");
            if pos0 == "補助記号" || pos0 == "記号" {
                if !layers.is_empty() && Self::contains_stack_barrier_text(surf) {
                    break;
                }
                continue;
            }
            let classified = if allow_aux_de && surf == "で" && pos0 == "助動詞" && lem == "だ" {
                Some(("case", "格关系", Some("relation.case.de")))
            } else {
                classify_particle_layer(surf, lem, pos0, pos1, is_quote_context)
            };
            let Some((role, role_label, entry_id)) = classified else {
                continue;
            };
            layers.push(ParticleStackLayer {
                surface: surf.to_string(),
                lemma: lem.to_string(),
                role: role.to_string(),
                role_label: role_label.to_string(),
                entry_id: entry_id.map(ToOwned::to_owned),
                char_range: tok.char_range,
                morpheme_indices: vec![m],
            });
        }
        layers
    }
}
