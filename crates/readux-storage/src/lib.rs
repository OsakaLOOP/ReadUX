//! ReadUX 桌面端持久化存储、书库索引、阅读状态、性能采样与规则目录。

pub mod analysis_cache;
pub mod expression_catalog;
pub mod grammar_catalog;
pub mod language_rules;
pub mod library;
pub mod performance;
pub mod reader_state;
pub mod rule_store;
pub mod sqlite_pool;
