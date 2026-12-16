//! 消歧标注工作台公共参数与缓存结构定义。
use crate::document_plan::DocumentPlan;
use serde::Deserialize;
use serde_json::Value;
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
        }
    }
}

fn default_page_size() -> usize {
    DEFAULT_PAGE_SIZE
}

fn default_true() -> bool {
    true
}
