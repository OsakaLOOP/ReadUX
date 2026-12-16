use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "readux.disambiguation.v1";
pub const SLOT_COUNT: usize = 256;
pub const VOICE: [(&str, &str, &str); 4] = [
    ("passive", "被动", "主语承受他人的动作或受到影响。"),
    ("potential", "可能", "表示具有能力或条件允许。"),
    ("honorific", "尊敬", "对动作主体表示敬意。"),
    ("spontaneous", "自发", "表示自然产生的感觉或想法。"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "layer", rename_all = "snake_case")]
pub enum DecisionTarget {
    L7Attachment {
        bunsetsu_id: String,
        bunsetsu_idx: usize,
        dep_head_morpheme_idx: usize,
        current_head_bunsetsu_idx: usize,
        current_head_morpheme_idx: usize,
        pattern: String,
    },
    L9Relation {
        relation_id: String,
        l7_ref_id: String,
        rule_id: String,
        entry_id: String,
    },
    L9Construction {
        occurrence_id: String,
        rule_id: String,
        entry_id: String,
    },
    L9MorphologyGroup {
        group_id: String,
        chain_id: String,
        rule_id: String,
        entry_id: String,
    },
    L4Operator {
        chain_id: String,
        operator_id: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DecisionKind {
    SelectSense,
    RepairAttachment,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DecisionTier {
    FastLocal,
    DeepReasoning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateHeadOption {
    pub option_id: String,
    pub target_bunsetsu_idx: usize,
    pub head_morpheme_idx: usize,
    pub head_char_range: [usize; 2],
    pub deprel: String,
    pub is_original: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionOption {
    pub option_id: String,
    pub global_slot_key: Option<String>,
    pub label: String,
    pub gloss: String,
    pub is_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputToken {
    pub surface: String,
    pub char_range: [usize; 2],
    pub upos: u8,
    pub deprel: u8,
    pub quote_depth: u8,
}

/// 区间均为分析单元内的左闭右开区间。相邻句与词素表由句内全部裁决点共享。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentenceInput {
    pub logical_sentence_idx: usize,
    pub sentence_text: String,
    #[serde(default)]
    pub sentence_char_start: usize,
    pub prev_sentence: Option<String>,
    pub next_sentence: Option<String>,
    pub previous_tokens: Vec<InputToken>,
    pub morpheme_start: usize,
    pub tokens: Vec<InputToken>,
    pub pred_absent: bool,
    pub nested_coordination: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionPoint {
    pub decision_id: String,
    #[serde(default)]
    pub anchor_id: String,
    #[serde(default)]
    pub analysis_sig: String,
    #[serde(default)]
    pub branch_id: Option<String>,
    pub target: DecisionTarget,
    pub kind: DecisionKind,
    pub initial_tier: DecisionTier,
    pub logical_sentence_idx: usize,
    pub dep_morpheme_range: [usize; 2],
    pub head_morpheme_range: Option<[usize; 2]>,
    pub target_char_range: [usize; 2],
    pub head_char_range: Option<[usize; 2]>,
    pub candidate_heads: Vec<CandidateHeadOption>,
    pub quote_depth: u8,
    pub options: Vec<DecisionOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionOutcome {
    pub decision_id: String,
    pub selected_option_id: String,
    pub confidence: f32,
    pub option_scores: Vec<(String, f32)>,
    pub resolved_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionRecord {
    pub point: DecisionPoint,
    pub outcome: Option<DecisionOutcome>,
    pub tier: DecisionTier,
    pub applied: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DisambiguationArtifact {
    pub schema: String,
    pub sentences: Vec<SentenceInput>,
    pub decisions: Vec<DecisionRecord>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SenseDisplay {
    pub label: String,
    pub gloss: String,
    pub short_label: Option<String>,
    pub refined_role_title: Option<String>,
    pub preserves_l7_label: Option<bool>,
    pub row_label: Option<String>,
    pub clause_relation_kind: Option<crate::construction::ClauseRelationKind>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct DisambiguationPool {
    pub default_tier: DecisionTier,
    pub default_sense_id: String,
    pub candidate_pool: Vec<String>,
    pub hard_branches: Vec<String>,
    pub sense_display_map: std::collections::BTreeMap<String, SenseDisplay>,
}

impl DisambiguationPool {
    pub fn candidates(&self, selected: &mut Option<String>) -> Vec<String> {
        if !selected
            .as_ref()
            .is_some_and(|s| self.candidate_pool.contains(s))
        {
            *selected = Some(self.default_sense_id.clone());
        }
        self.candidate_pool
            .iter()
            .filter(|s| Some(*s) != selected.as_ref())
            .cloned()
            .collect()
    }
}
