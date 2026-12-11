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
        RelationRuleSpec, RelationTargetKind,
    },
    model::{MorphemeToken, ProviderToken},
    morphology::MorphologyArtifact,
    phrase::{
        BasicArgumentRole, BasicCaseMarkerKind, ModificationMethod, NormalizedBunsetsu,
        PhraseArtifact, UdPos,
    },
};
use std::collections::{HashMap, HashSet};


mod builders;
mod lexicon;
mod rule_eval;
#[cfg(test)]
mod tests;

use lexicon::classify_particle_layer;

/// 为 L7 中的所有有意义句法边生成 L9 子域 B/D `RelationExplanation` 列表。
///
/// 匹配与语义分支优先由已编译的 R1/R2 声明式规则清单（`rules`，已按优先级降序排列）驱动。
pub(crate) fn build_relation_explanations(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    occurrences: &[ConstructionOccurrence],
    rules: &[RelationRuleSpec],
) -> Vec<RelationExplanation> {
    let helper = RelContext::new(text, source_tokens, morphemes, morphology, phrase, occurrences, rules);
    let mut out: Vec<RelationExplanation> = Vec::new();
    let mut covered_bunsetsu_edges: HashSet<(String, String)> = HashSet::new();

    // 1. 格关系（含单格助词细类、助词叠加栈、零标记时间/数量与复合格助词关联）
    for cr in &phrase.case_relations {
        if let Some(rel) = helper.explain_case_relation(cr) {
            if let Some(pred_id) = &cr.predicate_bunsetsu_id {
                covered_bunsetsu_edges.insert((cr.argument_bunsetsu_id.clone(), pred_id.clone()));
            }
            out.push(rel);
        }
    }

    // 2. 修饰与从句关系（含状修细化、连用细化、の连体、格连体、连体句内外关系、副修、限定等）
    for mr in &phrase.modifications {
        if let Some(rel) = helper.explain_modification(mr) {
            covered_bunsetsu_edges.insert((mr.modifier_id.clone(), mr.head_id.clone()));
            out.push(rel);
        }
    }

    // 3. 并列关系
    for co in &phrase.coordinations {
        if let Some(rel) = helper.explain_coordination(co) {
            covered_bunsetsu_edges.insert((co.left_bunsetsu_id.clone(), co.right_bunsetsu_id.clone()));
            out.push(rel);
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
        if let Some(rel) = helper.explain_bunsetsu_dep(b, target_id) {
            out.push(rel);
        }
    }

    out.sort_by_key(|r| (r.source_range[0], r.representative_range[0], r.target_range[0]));
    out
}

// ============================================================================
// 三、上下文索引与公共辅助
// ============================================================================

struct RelContext<'a> {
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
        ops.iter().any(|k| k.contains("negative"))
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

    /// 判断 L7 句法边是否完全落入同一非 G7 构式的连续骨架内部（内部碎片边应予排除）。
    pub(super) fn is_inside_same_construction_skeleton(
        &self,
        src_b: &NormalizedBunsetsu,
        tgt_b: &NormalizedBunsetsu,
    ) -> bool {
        let src_hr = src_b.head_morpheme_range;
        let tgt_hr = tgt_b.head_morpheme_range;
        self.occurrences.iter().any(|occ| {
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
                && spans.iter().any(|sr| overlaps(*sr, rep_range)))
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

    /// 通用多层助词叠加栈拆解：识别连续功能助词并标明各层语法职能（跳过非助词成分）。
    fn decompose_particle_stack(&self, indices: &[usize], is_quote_context: bool) -> Vec<ParticleStackLayer> {
        let mut layers: Vec<ParticleStackLayer> = Vec::new();
        for &m in indices {
            let Some(tok) = self.morphemes.get(m) else {
                continue;
            };
            let surf = tok.surface.as_str();
            let lem = self.lemma(m);
            let pos0 = tok.pos[0].as_deref().unwrap_or("");
            let pos1 = tok.pos[1].as_deref().unwrap_or("");
            if pos0 == "補助記号" || pos0 == "記号" {
                continue;
            }
            let Some((role, role_label, entry_id)) =
                classify_particle_layer(surf, lem, pos0, pos1, is_quote_context)
            else {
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
