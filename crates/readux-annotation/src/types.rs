//! 消歧标注工作台公共参数与缓存结构定义。
use readux_import::document_plan::DocumentPlan;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

pub(super) const DEFAULT_PAGE_SIZE: usize = 40;
pub(super) const MAX_PAGE_SIZE: usize = 2000;
pub(super) const RECENT_PLANS_LIMIT: usize = 6;

pub(super) type FileStamp = (Option<u128>, u64);

pub(super) struct CachedBookPlan {
    pub(super) plan: Arc<DocumentPlan>,
    pub(super) chapters: Option<Value>,
    pub(super) stamp: Option<FileStamp>,
}

/// 刷新或持久化对账的作用域：全量或限定到特定层级与词条集合。
#[derive(Debug, Clone, Default)]
pub enum RefreshScope {
    #[default]
    All,
    Filter {
        layer: Option<String>,
        categories: HashSet<String>,
    },
}

impl RefreshScope {
    pub fn from_layer_and_category(layer: &str, category: &str) -> Self {
        let l = layer.trim();
        let c = category.trim();
        if l.is_empty() && c.is_empty() {
            return Self::All;
        }
        let mut categories = HashSet::new();
        if !c.is_empty() {
            categories.insert(c.to_owned());
        }
        Self::Filter {
            layer: (!l.is_empty()).then(|| l.to_owned()),
            categories,
        }
    }

    pub fn matches(&self, layer: &str, category: &str) -> bool {
        match self {
            Self::All => true,
            Self::Filter {
                layer: want_layer,
                categories,
            } => {
                let layer_ok = want_layer.as_deref().is_none_or(|l| l == layer);
                let cat_ok = categories.is_empty() || categories.contains(category);
                layer_ok && cat_ok
            }
        }
    }

    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }
}

/// 数据库跨分支/多 worktree 写保护状态。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum WriteProtectionStatus {
    Writable,
    ReadOnlyProtected {
        db_catalog_generated_at: u64,
        current_catalog_generated_at: u64,
        db_catalog_revision: Option<String>,
        last_writer_repo: Option<String>,
        reason: String,
    },
}

/// 服务端分页与筛选查询参数。
#[derive(Debug, Clone, Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub chapter_start: Option<usize>,
    #[serde(default)]
    pub chapter_end: Option<usize>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub matching_categories: Vec<String>,
    #[serde(default)]
    pub sort_mode: String,
    #[serde(default)]
    pub random_seed: u64,
    #[serde(default)]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default = "default_true")]
    pub include_details: bool,
    #[serde(default)]
    pub exclude_stale_2: bool,
    #[serde(default)]
    pub model_sha: String,
    #[serde(default)]
    pub compare_sha: String,
    #[serde(default)]
    pub model_filter: String,
    #[serde(default)]
    pub model_threshold: Option<f64>,
}

impl Default for PageQuery {
    fn default() -> Self {
        Self {
            layer: String::new(),
            category: String::new(),
            status: String::new(),
            chapter_start: None,
            chapter_end: None,
            query: String::new(),
            matching_categories: Vec::new(),
            sort_mode: String::new(),
            random_seed: 0,
            page: 0,
            page_size: DEFAULT_PAGE_SIZE,
            include_details: true,
            exclude_stale_2: false,
            model_sha: String::new(),
            compare_sha: String::new(),
            model_filter: String::new(),
            model_threshold: None,
        }
    }
}

fn default_page_size() -> usize {
    DEFAULT_PAGE_SIZE
}

fn default_true() -> bool {
    true
}
