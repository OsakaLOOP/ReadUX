#[cfg(feature = "desktop")]
pub mod analysis;
#[cfg(feature = "desktop")]
pub mod annotation;
#[cfg(feature = "desktop")]
mod analysis_cache;
#[cfg(feature = "desktop")]
mod analysis_engine;
#[cfg(feature = "desktop")]
pub mod disambiguation;
#[cfg(feature = "desktop")]
pub mod cache_v2;
pub mod dictionary;
pub mod document_plan;
#[cfg(feature = "desktop")]
mod document_session;
#[cfg(feature = "desktop")]
pub mod expression_catalog;
#[cfg(feature = "desktop")]
pub mod external_provider;
pub mod fingerprint;
#[cfg(feature = "desktop")]
pub mod frozen_sources;
#[cfg(feature = "desktop")]
pub mod grammar_catalog;
pub mod import;
#[cfg(feature = "desktop")]
pub mod language_analysis;
pub mod language_rules;
#[cfg(feature = "desktop")]
pub mod library;
pub mod output;
#[cfg(feature = "desktop")]
pub mod performance;
#[cfg(feature = "desktop")]
pub mod providers;
pub mod reader_markdown;
pub mod session_projection;
#[cfg(feature = "desktop")]
pub mod reader_state;
#[cfg(feature = "desktop")]
pub mod rule_store;
#[cfg(feature = "desktop")]
mod sqlite_pool;
pub mod text_language;
