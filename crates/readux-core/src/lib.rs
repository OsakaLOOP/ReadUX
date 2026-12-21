#[cfg(feature = "desktop")]
pub mod analysis;
#[cfg(feature = "desktop")]
pub mod analysis_engine;
#[cfg(feature = "desktop")]
pub mod cache_v2;
#[cfg(feature = "desktop")]
pub mod document_session;
#[cfg(feature = "desktop")]
pub mod external_provider;
#[cfg(feature = "desktop")]
pub mod frozen_sources;
pub mod knowledge_pack;
#[cfg(feature = "desktop")]
pub mod language_analysis;
#[cfg(feature = "desktop")]
pub mod providers;
pub mod session_projection;

pub use readux_dictionary::{dictionary, output};
pub use readux_import::{document_plan, fingerprint, import, reader_markdown, text_language};
pub use readux_pack;
#[cfg(feature = "desktop")]
pub use readux_storage::{
    analysis_cache, expression_catalog, grammar_catalog, language_rules, library, performance,
    reader_state, rule_store, sqlite_pool,
};
#[cfg(feature = "desktop")]
pub use readux_system1 as disambiguation;
