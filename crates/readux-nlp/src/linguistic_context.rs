//! 活用与构词共用的 GiNZA 来源引用及局部关系查询。
//! 底层委托给 L7.0 统一来源对齐索引 SourceAlignmentIndex。
use crate::{
    external::{NodeKind, SourceArtifact, SourceNode},
    model::MorphemeToken,
    source_alignment::SourceAlignmentIndex,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceEvidence {
    pub provider: String,
    pub node_id: Option<String>,
    pub relation_id: Option<String>,
    pub reason: String,
}

pub enum AlignmentRef<'a> {
    Owned(SourceAlignmentIndex),
    Borrowed(&'a SourceAlignmentIndex),
}

impl<'a> std::ops::Deref for AlignmentRef<'a> {
    type Target = SourceAlignmentIndex;
    fn deref(&self) -> &Self::Target {
        match self {
            AlignmentRef::Owned(idx) => idx,
            AlignmentRef::Borrowed(idx) => idx,
        }
    }
}

pub struct Context<'a> {
    pub ginza: Option<&'a SourceArtifact>,
    pub alignment: AlignmentRef<'a>,
}

impl<'a> Context<'a> {
    pub fn new(sources: &'a [SourceArtifact]) -> Self {
        Self::with_morphemes(sources, &[])
    }

    pub fn with_morphemes(sources: &'a [SourceArtifact], morphemes: &[MorphemeToken]) -> Self {
        Self {
            ginza: sources.iter().find(|s| s.provider.id == "ginza"),
            alignment: AlignmentRef::Owned(SourceAlignmentIndex::build(morphemes, sources)),
        }
    }

    pub fn with_alignment(
        sources: &'a [SourceArtifact],
        alignment: &'a SourceAlignmentIndex,
    ) -> Self {
        Self {
            ginza: sources.iter().find(|s| s.provider.id == "ginza"),
            alignment: AlignmentRef::Borrowed(alignment),
        }
    }

    pub fn tokens(&self, range: [usize; 2]) -> Vec<&'a SourceNode> {
        self.ginza
            .into_iter()
            .flat_map(|s| &s.nodes)
            .filter(|n| {
                n.kind == NodeKind::Token
                    && n.text_ranges.len() == 1
                    && n.text_ranges[0][0] < range[1]
                    && range[0] < n.text_ranges[0][1]
            })
            .collect()
    }

    pub fn evidence(&self, range: [usize; 2]) -> Vec<SourceEvidence> {
        self.alignment
            .tokens_overlapping_range(range)
            .into_iter()
            .map(|token| SourceEvidence {
                provider: "ginza".into(),
                node_id: Some(token.id.clone()),
                relation_id: None,
                reason: "formal_token".into(),
            })
            .collect()
    }

    pub fn relation(
        &self,
        left: [usize; 2],
        right: [usize; 2],
        labels: &[&str],
    ) -> Option<SourceEvidence> {
        let edge = self.alignment.relation_between_ranges(left, right, labels)?;
        Some(SourceEvidence {
            provider: "ginza".into(),
            node_id: None,
            relation_id: Some(edge.relation_id.clone()),
            reason: edge.label.clone(),
        })
    }

    pub fn depends_on(
        &self,
        dependent: [usize; 2],
        head: [usize; 2],
        labels: &[&str],
    ) -> Option<SourceEvidence> {
        let edge = self
            .alignment
            .depends_on_ranges(dependent, head, labels)?;
        Some(SourceEvidence {
            provider: "ginza".into(),
            node_id: None,
            relation_id: Some(edge.relation_id.clone()),
            reason: edge.label.clone(),
        })
    }

    pub fn confirms_inserted_support(
        &self,
        predicate: [usize; 2],
        connector: [usize; 2],
        inserted: &[[usize; 2]],
        support: [usize; 2],
    ) -> bool {
        self.depends_on(connector, predicate, &["mark"]).is_some()
            && self
                .depends_on(support, predicate, &["advcl", "aux", "xcomp"])
                .is_some()
            && inserted.iter().all(|range| {
                self.depends_on(*range, predicate, &["case", "mark"])
                    .is_some()
            })
    }

    pub fn same_word(&self, left: [usize; 2], right: [usize; 2]) -> bool {
        self.alignment
            .tokens_overlapping_range(left)
            .into_iter()
            .any(|token| {
                token.text_ranges.len() == 1
                    && token.char_range[0] <= left[0]
                    && right[1] <= token.char_range[1]
            })
    }

    pub fn same_bunsetsu(&self, left: [usize; 2], right: [usize; 2]) -> bool {
        self.alignment.bunsetsu.iter().any(|span| {
            span.text_ranges.len() == 1
                && span.text_ranges[0][0] <= left[0]
                && right[1] <= span.text_ranges[0][1]
        })
    }

    pub fn auxiliary(&self, range: [usize; 2]) -> bool {
        self.alignment
            .tokens_overlapping_range(range)
            .into_iter()
            .any(|token| token.pos.as_deref() == Some("AUX"))
    }

    pub fn tag(&self, range: [usize; 2]) -> Option<&str> {
        self.alignment
            .tokens_overlapping_range(range)
            .into_iter()
            .find(|token| token.text_ranges.len() == 1 && token.char_range == range)
            .and_then(|token| token.tag.as_deref())
    }

    pub fn inflection(&self, range: [usize; 2]) -> Option<&str> {
        self.alignment
            .tokens_overlapping_range(range)
            .into_iter()
            .find(|token| token.text_ranges.len() == 1 && token.char_range == range)
            .and_then(|token| token.inflection.as_deref())
    }

    pub fn functional_position(&self, range: [usize; 2]) -> bool {
        self.alignment
            .tokens_overlapping_range(range)
            .into_iter()
            .any(|token| {
                matches!(
                    token.bunsetu_position.as_deref(),
                    Some("SYN_HEAD" | "FUNC")
                )
            })
    }

    /// 检查给定范围是否由 GiNZA 标注为独立话语接续词（CCONJ + cc，或属于其 fixed 群组）。
    pub fn is_discourse_conjunction(&self, range: [usize; 2]) -> bool {
        self.alignment
            .tokens_overlapping_range(range)
            .into_iter()
            .any(|token| {
                if token.pos.as_deref() == Some("CCONJ")
                    && token
                        .outgoing_dep
                        .as_ref()
                        .is_some_and(|edge| edge.label == "cc")
                {
                    return true;
                }
                if let Some((head_idx, _)) = self.alignment.fixed_group_for_token(token.index) {
                    if let Some(head) = self.alignment.tokens.get(head_idx) {
                        return head.pos.as_deref() == Some("CCONJ")
                            && head
                                .outgoing_dep
                                .as_ref()
                                .is_some_and(|edge| edge.label == "cc");
                    }
                }
                false
            })
    }

    pub fn verb_core(&self, range: [usize; 2], prefix: &str) -> Option<&'a SourceNode> {
        self.tokens(range).into_iter().find(|node| {
            node.text_ranges[0] == range
                && node.features["pos"].as_str() == Some("VERB")
                && node.features["tag"]
                    .as_str()
                    .is_some_and(|tag| tag.starts_with("動詞-"))
                && node.features["lemma"]
                    .as_str()
                    .is_some_and(|lemma| lemma.starts_with(prefix))
                && node.features["morph"]["Inflection"]
                    .as_str()
                    .and_then(|inflection| inflection.split_once(';'))
                    .is_some()
        })
    }

    /// 来源词界与统一成员都完整时，正式词元可以确认一个复合词主体成员列表。
    pub fn core_members(&self, morphemes: &[MorphemeToken], start: usize) -> Vec<usize> {
        let range = morphemes[start].char_range;
        for token in self.alignment.tokens_overlapping_range(range) {
            if token.text_ranges.len() != 1 {
                continue;
            }
            let [a, b] = token.char_range;
            if a != range[0] {
                continue;
            }
            let members: Vec<_> = (start..morphemes.len())
                .take_while(|&i| morphemes[i].char_range[0] < b)
                .collect();
            if members.len() < 2 || morphemes[*members.last().unwrap()].char_range[1] != b {
                continue;
            }
            if members
                .windows(2)
                .any(|p| morphemes[p[0]].char_range[1] != morphemes[p[1]].char_range[0])
            {
                continue;
            }
            if members.iter().all(|&i| {
                matches!(
                    morphemes[i].pos[0].as_deref(),
                    Some("名詞" | "動詞" | "形容詞" | "形状詞" | "接頭辞" | "接尾辞")
                )
            }) {
                return members;
            }
        }
        vec![start]
    }
}
