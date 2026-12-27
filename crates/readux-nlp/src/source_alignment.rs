//! L7.0 统一来源对齐索引。
//! 直接消费完整 SourceArtifact（不经过单段扁平投影），建立 UniDic 形态素与
//! GiNZA 正式词元、子词层级、文节主辞短语、依存边及命名实体的双向索引。
use crate::{
    external::{Endpoint, NodeKind, RelationKind, SourceArtifact, SourceNode},
    model::MorphemeToken,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// Sudachi A/B 级子词信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubTokenInfo {
    pub surface: String,
    pub lemma: Option<String>,
    pub reading: Option<String>,
    pub tag: Option<String>,
    pub inflection: Option<String>,
    pub norm: Option<String>,
    pub char_range: Option<[usize; 2]>,
}

/// 有向依存边（从属词元 -> 主辞词元）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyEdge {
    pub relation_id: String,
    pub dependent_index: usize,
    pub head_index: Option<usize>,
    pub label: String,
}

/// GiNZA 正式词元的索引视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignedGinzaToken {
    pub index: usize,
    pub id: String,
    pub surface: String,
    pub char_range: [usize; 2],
    pub text_ranges: Vec<[usize; 2]>,
    pub pos: Option<String>,
    pub tag: Option<String>,
    pub lemma: Option<String>,
    pub norm: Option<String>,
    pub reading_form: Option<String>,
    pub inflection: Option<String>,
    pub bunsetu_position: Option<String>,
    pub bunsetu_bi_label: Option<String>,
    pub clause_head_id: Option<String>,
    pub sub_tokens_a: Vec<SubTokenInfo>,
    pub sub_tokens_b: Vec<SubTokenInfo>,
    pub morpheme_indices: Vec<usize>,
    pub exact_morpheme_coverage: bool,
    pub bunsetsu_index: Option<usize>,
    pub basic_phrase_index: Option<usize>,
    pub entity_indices: Vec<usize>,
    pub outgoing_dep: Option<DependencyEdge>,
    pub incoming_deps: Vec<DependencyEdge>,
    pub fixed_head_index: Option<usize>,
    pub fixed_member_indices: Vec<usize>,
}

/// 原始结构跨度节点的索引视图（支持多段非连续区间）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignedSpanNode {
    pub id: String,
    pub surface: String,
    pub text_ranges: Vec<[usize; 2]>,
    pub head_token_index: Option<usize>,
    pub member_token_indices: Vec<usize>,
    pub morpheme_indices: Vec<usize>,
    pub label: Option<String>,
}

/// 面向分析层消费的双向来源对齐索引。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceAlignmentIndex {
    pub has_ginza: bool,
    pub morpheme_count: usize,
    pub tokens: Vec<AlignedGinzaToken>,
    pub token_by_id: HashMap<String, usize>,
    pub morpheme_to_tokens: Vec<Vec<usize>>,
    pub bunsetsu: Vec<AlignedSpanNode>,
    pub basic_phrases: Vec<AlignedSpanNode>,
    pub sentences: Vec<AlignedSpanNode>,
    pub clauses: Vec<AlignedSpanNode>,
    pub entities: Vec<AlignedSpanNode>,
}

impl SourceAlignmentIndex {
    /// 生成仅保留 L9 上下文读取字段的精简对齐视图，供 Layer B1 缓存序列化复用。
    pub fn to_l9_compact(&self) -> Self {
        let tokens = self
            .tokens
            .iter()
            .map(|t| AlignedGinzaToken {
                index: t.index,
                id: String::new(),
                surface: t.surface.clone(),
                char_range: t.char_range,
                text_ranges: t.text_ranges.clone(),
                pos: t.pos.clone(),
                tag: t.tag.clone(),
                lemma: t.lemma.clone(),
                norm: t.norm.clone(),
                reading_form: None,
                inflection: t.inflection.clone(),
                bunsetu_position: None,
                bunsetu_bi_label: None,
                clause_head_id: None,
                sub_tokens_a: Vec::new(),
                sub_tokens_b: Vec::new(),
                morpheme_indices: t.morpheme_indices.clone(),
                exact_morpheme_coverage: t.exact_morpheme_coverage,
                bunsetsu_index: t.bunsetsu_index,
                basic_phrase_index: t.basic_phrase_index,
                entity_indices: Vec::new(),
                outgoing_dep: t.outgoing_dep.clone(),
                incoming_deps: t.incoming_deps.clone(),
                fixed_head_index: t.fixed_head_index,
                fixed_member_indices: t.fixed_member_indices.clone(),
            })
            .collect();
        Self {
            has_ginza: self.has_ginza,
            morpheme_count: self.morpheme_count,
            tokens,
            token_by_id: HashMap::new(),
            morpheme_to_tokens: self.morpheme_to_tokens.clone(),
            bunsetsu: Vec::new(),
            basic_phrases: Vec::new(),
            sentences: Vec::new(),
            clauses: Vec::new(),
            entities: Vec::new(),
        }
    }
    /// 从统一形态素列表与完整外部来源构建双向索引。
    pub fn build(morphemes: &[MorphemeToken], sources: &[SourceArtifact]) -> Self {
        let mut index = Self {
            has_ginza: false,
            morpheme_count: morphemes.len(),
            tokens: Vec::new(),
            token_by_id: HashMap::new(),
            morpheme_to_tokens: vec![Vec::new(); morphemes.len()],
            bunsetsu: Vec::new(),
            basic_phrases: Vec::new(),
            sentences: Vec::new(),
            clauses: Vec::new(),
            entities: Vec::new(),
        };
        let Some(ginza) = sources.iter().find(|source| source.provider.id == "ginza") else {
            return index;
        };
        index.has_ginza = true;

        // 1. 收集并索引全部正式词元。
        let mut raw_tokens: Vec<&SourceNode> = ginza
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Token && !node.text_ranges.is_empty())
            .collect();
        raw_tokens.sort_by_key(|node| (node.text_ranges[0][0], node.text_ranges[0][1]));

        for (token_idx, node) in raw_tokens.iter().enumerate() {
            let char_range = bounding_range(&node.text_ranges);
            let matched_morphemes = overlapping_morphemes(morphemes, &node.text_ranges);
            let exact_morpheme_coverage = !matched_morphemes.is_empty()
                && node.text_ranges.len() == 1
                && morphemes[*matched_morphemes.first().unwrap()].char_range[0] == char_range[0]
                && morphemes[*matched_morphemes.last().unwrap()].char_range[1] == char_range[1];
            for &m_idx in &matched_morphemes {
                index.morpheme_to_tokens[m_idx].push(token_idx);
            }
            let (sub_tokens_a, sub_tokens_b) =
                parse_sub_tokens(&node.features["sub_tokens"], char_range, &node.surface);
            let aligned = AlignedGinzaToken {
                index: token_idx,
                id: node.id.clone(),
                surface: node.surface.clone(),
                char_range,
                text_ranges: node.text_ranges.clone(),
                pos: json_str(&node.features["pos"]),
                tag: json_str(&node.features["tag"]),
                lemma: json_str(&node.features["lemma"]),
                norm: json_str(&node.features["norm"]),
                reading_form: json_str(&node.features["reading_form"])
                    .or_else(|| json_str(&node.features["morph"]["Reading"])),
                inflection: json_str(&node.features["morph"]["Inflection"]),
                bunsetu_position: json_str(&node.features["bunsetu_position"]),
                bunsetu_bi_label: json_str(&node.features["bunsetu_bi_label"]),
                clause_head_id: json_str(&node.features["clause_head"]),
                sub_tokens_a,
                sub_tokens_b,
                morpheme_indices: matched_morphemes,
                exact_morpheme_coverage,
                bunsetsu_index: None,
                basic_phrase_index: None,
                entity_indices: Vec::new(),
                outgoing_dep: None,
                incoming_deps: Vec::new(),
                fixed_head_index: None,
                fixed_member_indices: Vec::new(),
            };
            index.token_by_id.insert(node.id.clone(), token_idx);
            index.tokens.push(aligned);
        }

        // 2. 索引有向依存边与 fixed 群组。
        for relation in &ginza.relations {
            if !matches!(relation.kind, RelationKind::Dependency) {
                continue;
            }
            let Endpoint::Node { id: source_id } = &relation.source else {
                continue;
            };
            let Some(&dep_idx) = index.token_by_id.get(source_id) else {
                continue;
            };
            let head_idx = match &relation.target {
                Endpoint::Node { id: target_id } => index.token_by_id.get(target_id).copied(),
                Endpoint::Root => None,
                Endpoint::Exophora { .. } => continue,
            };
            let edge = DependencyEdge {
                relation_id: relation.id.clone(),
                dependent_index: dep_idx,
                head_index: head_idx,
                label: relation.label.clone(),
            };
            index.tokens[dep_idx].outgoing_dep = Some(edge.clone());
            if let Some(h_idx) = head_idx {
                index.tokens[h_idx].incoming_deps.push(edge);
            }
        }

        // 建立 fixed 群组映射：以首词为键汇总其全部 fixed 成员。
        let mut fixed_groups: HashMap<usize, BTreeSet<usize>> = HashMap::new();
        for token in &index.tokens {
            if let Some(edge) = &token.outgoing_dep {
                if edge.label == "fixed" {
                    if let Some(head_idx) = edge.head_index {
                        let group = fixed_groups.entry(head_idx).or_default();
                        group.insert(head_idx);
                        group.insert(token.index);
                    }
                }
            }
        }
        for (head_idx, members_set) in fixed_groups {
            let members: Vec<usize> = members_set.into_iter().collect();
            for &member_idx in &members {
                index.tokens[member_idx].fixed_head_index = Some(head_idx);
            }
            index.tokens[head_idx].fixed_member_indices = members;
        }

        // 3. 索引原始文节、主辞短语、句子、小句与命名实体（保留多段区间）。
        for node in &ginza.nodes {
            if node.text_ranges.is_empty() {
                continue;
            }
            match node.kind {
                NodeKind::Bunsetsu => {
                    let span = build_span_node(node, &index.token_by_id, morphemes, None);
                    let idx = index.bunsetsu.len();
                    for &t_idx in &span.member_token_indices {
                        index.tokens[t_idx].bunsetsu_index = Some(idx);
                    }
                    index.bunsetsu.push(span);
                }
                NodeKind::BasicPhrase => {
                    let span = build_span_node(node, &index.token_by_id, morphemes, None);
                    let idx = index.basic_phrases.len();
                    for &t_idx in &span.member_token_indices {
                        index.tokens[t_idx].basic_phrase_index = Some(idx);
                    }
                    index.basic_phrases.push(span);
                }
                NodeKind::Sentence => {
                    let span = build_span_node(node, &index.token_by_id, morphemes, None);
                    index.sentences.push(span);
                }
                NodeKind::Clause => {
                    let span = build_span_node(node, &index.token_by_id, morphemes, None);
                    index.clauses.push(span);
                }
                NodeKind::Entity => {
                    let label = json_str(&node.features["label"]);
                    let span = build_span_node(node, &index.token_by_id, morphemes, label);
                    let idx = index.entities.len();
                    for &t_idx in &span.member_token_indices {
                        index.tokens[t_idx].entity_indices.push(idx);
                    }
                    index.entities.push(span);
                }
                _ => {}
            }
        }

        index.bunsetsu.sort_by_key(|span| bounding_range(&span.text_ranges));
        // 重建排序后的 bunsetsu_index 回指。
        for token in &mut index.tokens {
            token.bunsetsu_index = None;
        }
        for (b_idx, span) in index.bunsetsu.iter().enumerate() {
            for &t_idx in &span.member_token_indices {
                index.tokens[t_idx].bunsetsu_index = Some(b_idx);
            }
        }

        index
            .basic_phrases
            .sort_by_key(|span| bounding_range(&span.text_ranges));
        for token in &mut index.tokens {
            token.basic_phrase_index = None;
        }
        for (bp_idx, span) in index.basic_phrases.iter().enumerate() {
            for &t_idx in &span.member_token_indices {
                index.tokens[t_idx].basic_phrase_index = Some(bp_idx);
            }
        }

        index
            .sentences
            .sort_by_key(|span| bounding_range(&span.text_ranges));
        index
            .clauses
            .sort_by_key(|span| bounding_range(&span.text_ranges));

        index
    }

    /// 返回覆盖指定形态素的首个 GiNZA 词元。
    pub fn primary_token_for_morpheme(&self, morpheme_index: usize) -> Option<&AlignedGinzaToken> {
        self.morpheme_to_tokens
            .get(morpheme_index)
            .and_then(|indices| indices.first())
            .and_then(|&idx| self.tokens.get(idx))
    }

    /// 返回覆盖指定形态素的全部 GiNZA 词元。
    pub fn tokens_for_morpheme(&self, morpheme_index: usize) -> Vec<&AlignedGinzaToken> {
        self.morpheme_to_tokens
            .get(morpheme_index)
            .into_iter()
            .flatten()
            .filter_map(|&idx| self.tokens.get(idx))
            .collect()
    }

    /// 返回与给定正文字符范围相交的全部 GiNZA 词元（利用已排序区间二分剪枝）。
    pub fn tokens_overlapping_range(&self, range: [usize; 2]) -> Vec<&AlignedGinzaToken> {
        if self.tokens.is_empty() || range[0] >= range[1] {
            return Vec::new();
        }
        // tokens 按 bounding_range[0] 升序排列，起点 >= range[1] 的后缀不可能相交。
        let upper = self.tokens.partition_point(|token| {
            token
                .text_ranges
                .iter()
                .map(|r| r[0])
                .min()
                .unwrap_or(0)
                < range[1]
        });
        // 从 upper 往前线性回扫通常仅数个 token（极少跨长不连续 span），避免从 0 扫全表。
        let mut matched = Vec::new();
        for token in &self.tokens[..upper] {
            if token
                .text_ranges
                .iter()
                .any(|&[a, b]| a < range[1] && range[0] < b)
            {
                matched.push(token);
            }
        }
        matched
    }

    /// 返回覆盖指定形态素的全部 ENE 命名实体。
    pub fn entities_for_morpheme(&self, morpheme_index: usize) -> Vec<&AlignedSpanNode> {
        let mut seen = BTreeSet::new();
        for token in self.tokens_for_morpheme(morpheme_index) {
            for &e_idx in &token.entity_indices {
                seen.insert(e_idx);
            }
        }
        seen.into_iter()
            .filter_map(|idx| self.entities.get(idx))
            .collect()
    }

    /// 返回指定形态素所属的文节主辞短语（bunsetu_phrase_span）。
    pub fn basic_phrase_for_morpheme(&self, morpheme_index: usize) -> Option<&AlignedSpanNode> {
        self.primary_token_for_morpheme(morpheme_index)
            .and_then(|token| token.basic_phrase_index)
            .and_then(|idx| self.basic_phrases.get(idx))
    }

    /// 返回指定形态素所属的原始 GiNZA 文节。
    pub fn bunsetsu_for_morpheme(&self, morpheme_index: usize) -> Option<&AlignedSpanNode> {
        self.primary_token_for_morpheme(morpheme_index)
            .and_then(|token| token.bunsetsu_index)
            .and_then(|idx| self.bunsetsu.get(idx))
    }

    /// 检查 dependent 词元是否以指定标签之一直接依存于 head 词元。
    pub fn depends_on_tokens(
        &self,
        dependent_index: usize,
        head_index: usize,
        labels: &[&str],
    ) -> Option<&DependencyEdge> {
        let edge = self.tokens.get(dependent_index)?.outgoing_dep.as_ref()?;
        (edge.head_index == Some(head_index) && labels.contains(&edge.label.as_str()))
            .then_some(edge)
    }

    /// 检查 dependent 范围是否以指定标签之一直接依存于 head 范围。
    pub fn depends_on_ranges(
        &self,
        dependent: [usize; 2],
        head: [usize; 2],
        labels: &[&str],
    ) -> Option<&DependencyEdge> {
        let dependents = self.tokens_overlapping_range(dependent);
        let heads = self.tokens_overlapping_range(head);
        for dep in dependents {
            if let Some(edge) = &dep.outgoing_dep {
                if labels.contains(&edge.label.as_str())
                    && edge
                        .head_index
                        .is_some_and(|h_idx| heads.iter().any(|h| h.index == h_idx))
                {
                    return Some(edge);
                }
            }
        }
        None
    }

    /// 检查两范围之间是否存在任意方向的指定标签依存关系。
    pub fn relation_between_ranges(
        &self,
        left: [usize; 2],
        right: [usize; 2],
        labels: &[&str],
    ) -> Option<&DependencyEdge> {
        self.depends_on_ranges(left, right, labels)
            .or_else(|| self.depends_on_ranges(right, left, labels))
    }

    /// 返回指定词元所属的 fixed 群组（首词索引、全部成员索引）。
    pub fn fixed_group_for_token(&self, token_index: usize) -> Option<(usize, &[usize])> {
        let head_idx = self.tokens.get(token_index)?.fixed_head_index?;
        let head = self.tokens.get(head_idx)?;
        if head.fixed_member_indices.len() >= 2 {
            Some((head_idx, head.fixed_member_indices.as_slice()))
        } else {
            None
        }
    }

    /// 收集指向同一主辞词元的连续 compound 链成员（包含主辞自身）。
    pub fn compound_group_for_head(&self, head_index: usize) -> Vec<usize> {
        let mut members = BTreeSet::from([head_index]);
        loop {
            let before = members.len();
            let snapshot: Vec<usize> = members.iter().copied().collect();
            for m_idx in snapshot {
                if let Some(token) = self.tokens.get(m_idx) {
                    for edge in &token.incoming_deps {
                        if edge.label == "compound" {
                            members.insert(edge.dependent_index);
                        }
                    }
                }
            }
            if members.len() == before {
                break;
            }
        }
        members.into_iter().collect()
    }
}

fn json_str(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn bounding_range(ranges: &[[usize; 2]]) -> [usize; 2] {
    let start = ranges.iter().map(|r| r[0]).min().unwrap_or(0);
    let end = ranges.iter().map(|r| r[1]).max().unwrap_or(0);
    [start, end]
}

fn overlapping_morphemes(morphemes: &[MorphemeToken], ranges: &[[usize; 2]]) -> Vec<usize> {
    if ranges.is_empty() || morphemes.is_empty() {
        return Vec::new();
    }
    if ranges.len() == 1 {
        let [a, b] = ranges[0];
        let first = morphemes.partition_point(|m| m.char_range[1] <= a);
        let mut indices = Vec::new();
        for (m_idx, morpheme) in morphemes.iter().enumerate().skip(first) {
            if morpheme.char_range[0] >= b {
                break;
            }
            if a < morpheme.char_range[1] {
                indices.push(m_idx);
            }
        }
        return indices;
    }
    let min_start = ranges.iter().map(|r| r[0]).min().unwrap_or(0);
    let max_end = ranges.iter().map(|r| r[1]).max().unwrap_or(0);
    let first = morphemes.partition_point(|m| m.char_range[1] <= min_start);
    let mut indices = Vec::new();
    for (m_idx, morpheme) in morphemes.iter().enumerate().skip(first) {
        if morpheme.char_range[0] >= max_end {
            break;
        }
        if ranges
            .iter()
            .any(|&[a, b]| morpheme.char_range[0] < b && a < morpheme.char_range[1])
        {
            indices.push(m_idx);
        }
    }
    indices
}

fn build_span_node(
    node: &SourceNode,
    token_by_id: &HashMap<String, usize>,
    morphemes: &[MorphemeToken],
    label: Option<String>,
) -> AlignedSpanNode {
    let head_token_index = node
        .head
        .as_ref()
        .and_then(|id| token_by_id.get(id))
        .copied();
    let mut member_token_indices: Vec<usize> = node
        .members
        .iter()
        .filter_map(|id| token_by_id.get(id).copied())
        .collect();
    member_token_indices.sort_unstable();
    member_token_indices.dedup();
    let morpheme_indices = overlapping_morphemes(morphemes, &node.text_ranges);
    AlignedSpanNode {
        id: node.id.clone(),
        surface: node.surface.clone(),
        text_ranges: node.text_ranges.clone(),
        head_token_index,
        member_token_indices,
        morpheme_indices,
        label,
    }
}

fn parse_sub_tokens(
    value: &serde_json::Value,
    token_range: [usize; 2],
    token_surface: &str,
) -> (Vec<SubTokenInfo>, Vec<SubTokenInfo>) {
    let Some(modes) = value.as_array() else {
        return (Vec::new(), Vec::new());
    };
    let mode_a = modes
        .first()
        .and_then(|item| item.as_array())
        .map(|items| parse_sub_token_mode(items, token_range, token_surface))
        .unwrap_or_default();
    let mode_b = modes
        .get(1)
        .and_then(|item| item.as_array())
        .map(|items| parse_sub_token_mode(items, token_range, token_surface))
        .unwrap_or_default();
    (mode_a, mode_b)
}

fn parse_sub_token_mode(
    items: &[serde_json::Value],
    token_range: [usize; 2],
    token_surface: &str,
) -> Vec<SubTokenInfo> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(items.len());
    let mut combined = String::new();
    for item in items {
        let surface = item["surface"].as_str().unwrap_or_default().to_owned();
        combined.push_str(&surface);
        result.push(SubTokenInfo {
            surface,
            lemma: json_str(&item["lemma"]),
            reading: json_str(&item["reading"]),
            tag: json_str(&item["tag"]),
            inflection: json_str(&item["inf"]),
            norm: json_str(&item["norm"]),
            char_range: None,
        });
    }
    // 仅当子词拼接表面与正式词元完全一致且总字符数匹配时填充精确字符坐标。
    if combined == token_surface
        && combined.chars().count() == token_range[1].saturating_sub(token_range[0])
    {
        let mut cursor = token_range[0];
        for part in &mut result {
            let len = part.surface.chars().count();
            part.char_range = Some([cursor, cursor + len]);
            cursor += len;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external::{Manifest, SourceRelation};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn morpheme(index: usize, range: [usize; 2], surface: &str) -> MorphemeToken {
        MorphemeToken {
            id: format!("m{index}"),
            source_index: index,
            surface: surface.into(),
            char_range: range,
            pos: [Some("名詞".into()), None, None, None],
            lemma: Some(surface.into()),
            reading: None,
            query_forms: Vec::new(),
        }
    }

    #[test]
    fn builds_bidirectional_index_with_sub_tokens_basic_phrases_and_fixed_groups() {
        let morphemes = vec![
            morpheme(0, [0, 2], "線状"),
            morpheme(1, [2, 4], "降水"),
            morpheme(2, [4, 5], "帯"),
            morpheme(3, [5, 6], "に"),
            morpheme(4, [6, 8], "つい"),
            morpheme(5, [8, 9], "て"),
        ];
        let artifact = SourceArtifact {
            schema: crate::external::SCHEMA.into(),
            provider: Manifest {
                id: "ginza".into(),
                version: "5.2.1".into(),
                model: "ja_ginza".into(),
                model_version: "5.2.0".into(),
                versions: BTreeMap::new(),
                tasks: Vec::new(),
                capabilities: vec!["token".into(), "basic_phrase".into()],
                coordinate_system: "unicode_scalar".into(),
                resources: Vec::new(),
                resource_digest: String::new(),
                execution: BTreeMap::new(),
            },
            text_sha256: String::new(),
            text_characters: 9,
            normalized_text: "線状降水帯について".into(),
            normalization_map: (0..9).map(|i| [i, i + 1]).collect(),
            deleted_ranges: Vec::new(),
            nodes: vec![
                SourceNode {
                    id: "t0".into(),
                    kind: NodeKind::Token,
                    source_ranges: vec![[0, 5]],
                    source_surface: "線状降水帯".into(),
                    text_ranges: vec![[0, 5]],
                    surface: "線状降水帯".into(),
                    head: None,
                    members: Vec::new(),
                    features: json!({
                        "pos": "ADJ",
                        "tag": "名詞-普通名詞-一般",
                        "lemma": "線状降水帯",
                        "norm": "線状降水帯",
                        "reading_form": "センジョウコウスイタイ",
                        "bunsetu_position": "SEM_HEAD",
                        "bunsetu_bi_label": "B",
                        "sub_tokens": [
                            [
                                {"surface": "線状", "lemma": "線状", "reading": "センジョウ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "線状"},
                                {"surface": "降水", "lemma": "降水", "reading": "コウスイ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "降水"},
                                {"surface": "帯", "lemma": "帯", "reading": "タイ", "tag": "接尾辞-名詞的-一般", "inf": "", "norm": "帯"}
                            ],
                            [
                                {"surface": "線状", "lemma": "線状", "reading": "センジョウ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "線状"},
                                {"surface": "降水帯", "lemma": "降水帯", "reading": "コウスイタイ", "tag": "名詞-普通名詞-一般", "inf": "", "norm": "降水帯"}
                            ]
                        ]
                    }),
                },
                SourceNode {
                    id: "t1".into(),
                    kind: NodeKind::Token,
                    source_ranges: vec![[5, 6]],
                    source_surface: "に".into(),
                    text_ranges: vec![[5, 6]],
                    surface: "に".into(),
                    head: None,
                    members: Vec::new(),
                    features: json!({"pos": "ADP", "tag": "助詞-格助詞", "bunsetu_position": "SYN_HEAD"}),
                },
                SourceNode {
                    id: "t2".into(),
                    kind: NodeKind::Token,
                    source_ranges: vec![[6, 8]],
                    source_surface: "つい".into(),
                    text_ranges: vec![[6, 8]],
                    surface: "つい".into(),
                    head: None,
                    members: Vec::new(),
                    features: json!({"pos": "VERB", "tag": "動詞-一般", "bunsetu_position": "CONT"}),
                },
                SourceNode {
                    id: "t3".into(),
                    kind: NodeKind::Token,
                    source_ranges: vec![[8, 9]],
                    source_surface: "て".into(),
                    text_ranges: vec![[8, 9]],
                    surface: "て".into(),
                    head: None,
                    members: Vec::new(),
                    features: json!({"pos": "SCONJ", "tag": "助詞-接続助詞", "bunsetu_position": "SYN_HEAD"}),
                },
                SourceNode {
                    id: "bp0".into(),
                    kind: NodeKind::BasicPhrase,
                    source_ranges: vec![[0, 5]],
                    source_surface: "線状降水帯".into(),
                    text_ranges: vec![[0, 5]],
                    surface: "線状降水帯".into(),
                    head: Some("t0".into()),
                    members: vec!["t0".into()],
                    features: json!({}),
                },
            ],
            relations: vec![
                SourceRelation {
                    id: "r1".into(),
                    kind: RelationKind::Dependency,
                    source: Endpoint::Node { id: "t1".into() },
                    target: Endpoint::Node { id: "t0".into() },
                    label: "case".into(),
                    features: json!({}),
                },
                SourceRelation {
                    id: "r2".into(),
                    kind: RelationKind::Dependency,
                    source: Endpoint::Node { id: "t2".into() },
                    target: Endpoint::Node { id: "t1".into() },
                    label: "fixed".into(),
                    features: json!({}),
                },
                SourceRelation {
                    id: "r3".into(),
                    kind: RelationKind::Dependency,
                    source: Endpoint::Node { id: "t3".into() },
                    target: Endpoint::Node { id: "t1".into() },
                    label: "fixed".into(),
                    features: json!({}),
                },
            ],
            diagnostics: Vec::new(),
            raw: None,
            elapsed_ms: 0.0,
        };

        let index = SourceAlignmentIndex::build(&morphemes, &[artifact]);
        assert!(index.has_ginza);
        assert_eq!(index.tokens[0].morpheme_indices, vec![0, 1, 2]);
        assert!(index.tokens[0].exact_morpheme_coverage);
        assert_eq!(index.tokens[0].sub_tokens_a.len(), 3);
        assert_eq!(index.tokens[0].sub_tokens_a[2].char_range, Some([4, 5]));
        assert_eq!(index.tokens[0].sub_tokens_b.len(), 2);
        assert_eq!(index.tokens[0].sub_tokens_b[1].char_range, Some([2, 5]));
        assert_eq!(index.basic_phrase_for_morpheme(1).unwrap().id, "bp0");
        assert_eq!(index.fixed_group_for_token(2), Some((1, &[1, 2, 3][..])));
        assert_eq!(index.fixed_group_for_token(3), Some((1, &[1, 2, 3][..])));

        // 验证 to_l9_compact 保留 text_ranges、incoming_deps 与 fixed_member_indices，
        // 保证 Layer B1 缓存复用路径与全量路径在 L9 查询结果一致。
        let compact = index.to_l9_compact();
        assert_eq!(compact.tokens_overlapping_range([0, 5]).len(), 1);
        assert!(compact.depends_on_ranges([5, 6], [0, 5], &["case"]).is_some());
        assert_eq!(compact.fixed_group_for_token(2), Some((1, &[1, 2, 3][..])));
        assert_eq!(compact.tokens[0].incoming_deps.len(), 1);
        assert_eq!(compact.tokens[1].incoming_deps.len(), 2);
    }
}
