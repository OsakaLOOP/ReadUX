//! 统一运行期知识包（`.rkpack`）装配器（桌面端与 WASM 共用）。
//!
//! 职责：
//! 1. 调用 `readux-pack` 解包、校验 Ed25519 签名、检查逐层 `min_engine_abi` 与段 SHA-256；
//! 2. 原子装配至 L4（`morphology_config`）、L7（`lexicon`）、L9（`construction`）及桌面端语法存储层；
//! 3. 缓存前端展示段水合包 JSON（`l9_entries` + `morphology_frontend` + `grammar_frontend`）供 Tauri / WASM 下发；
//! 4. 维护当前激活包摘要与分段摘要，支撑正交缓存失效域。

use readux_pack::{KnowledgePack, KnowledgeSectionDigests, PackArchive, PackSummary, VerifyPolicy};
use serde_json::{json, Value};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

pub const FRONTEND_KNOWLEDGE_PACK_SCHEMA: &str = "readux.frontend-knowledge-pack.v1";

#[derive(Debug, Clone)]
pub struct ActiveKnowledgePack {
    pub origin: String,
    pub source_path: Option<String>,
    pub source_fingerprint: Option<(u64, u128)>,
    pub summary: PackSummary,
    pub section_digests: KnowledgeSectionDigests,
    pub frontend_bundle_json: String,
}

static ACTIVE_PACK: OnceLock<RwLock<Option<Arc<ActiveKnowledgePack>>>> = OnceLock::new();

fn active_slot() -> &'static RwLock<Option<Arc<ActiveKnowledgePack>>> {
    ACTIVE_PACK.get_or_init(|| RwLock::new(None))
}

#[cfg(not(target_arch = "wasm32"))]
fn file_fingerprint(path: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    let nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), nanos))
}

/// 读取当前已安装的 `.rkpack` 状态快照。
pub fn active_pack() -> Option<Arc<ActiveKnowledgePack>> {
    active_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(Arc::clone)
}

/// 读取当前激活包摘要（未安装外部包时返回 `None`）。
pub fn active_pack_summary() -> Option<PackSummary> {
    active_pack().map(|p| p.summary.clone())
}

/// 返回当前运行时生效的分段摘要（优先取已安装 `.rkpack` 的段摘要，否则实时读取各层当前摘要）。
pub fn active_section_digests() -> KnowledgeSectionDigests {
    if let Some(pack) = active_pack() {
        return pack.section_digests.clone();
    }
    KnowledgeSectionDigests {
        l4_morphology: readux_nlp::morphology_config::l4_config_digest(),
        l7_lexicon: readux_nlp::lexicon::l7_lexicon_digest(),
        l9_matcher: readux_construction::construction::l9_matcher_digest(),
        l9_entries: String::new(),
        #[cfg(feature = "desktop")]
        grammar_catalog: readux_storage::grammar_catalog::grammar_catalog_digest(),
        #[cfg(not(feature = "desktop"))]
        grammar_catalog: String::new(),
        #[cfg(feature = "desktop")]
        expression_patterns: readux_storage::expression_catalog::expression_catalog_digest(),
        #[cfg(not(feature = "desktop"))]
        expression_patterns: String::new(),
        morphology_frontend: String::new(),
        grammar_frontend: String::new(),
    }
}

/// 从内存字节流解析、验签并原子装载 `.rkpack` 至全部语言分析子系统。
pub fn install_knowledge_pack_bytes(
    bytes: impl Into<Vec<u8>>,
    policy: VerifyPolicy,
    origin: &str,
    source_path: Option<String>,
) -> Result<PackSummary, String> {
    let archive = PackArchive::from_bytes(bytes, policy).map_err(|e| e.to_string())?;
    let pack = archive.into_knowledge().map_err(|e| e.to_string())?;
    install_parsed_knowledge_pack(&pack, origin, source_path, None)
}

/// 从本地 `.rkpack` 文件装载知识包（桌面端与 CLI）。
#[cfg(not(target_arch = "wasm32"))]
pub fn install_knowledge_pack_file(
    path: &Path,
    policy: VerifyPolicy,
    origin: &str,
) -> Result<PackSummary, String> {
    let fingerprint = file_fingerprint(path);
    let archive = PackArchive::from_file(path, policy).map_err(|e| e.to_string())?;
    let pack = archive.into_knowledge().map_err(|e| e.to_string())?;
    install_parsed_knowledge_pack(
        &pack,
        origin,
        Some(path.to_string_lossy().into_owned()),
        fingerprint,
    )
}

fn install_parsed_knowledge_pack(
    pack: &KnowledgePack,
    origin: &str,
    source_path: Option<String>,
    source_fingerprint: Option<(u64, u128)>,
) -> Result<PackSummary, String> {
    // 1. 先全部读取并校验 SHA-256，确保任何段损坏都在修改全局状态前提前报错。
    let l4_bytes = pack.read_l4_morphology_bytes().map_err(|e| e.to_string())?;
    let l7_bytes = pack.read_l7_lexicon_bytes().map_err(|e| e.to_string())?;
    let l9m_bytes = pack.read_l9_matcher_bytes().map_err(|e| e.to_string())?;
    let l9e_bytes = pack.read_l9_entries_bytes().map_err(|e| e.to_string())?;
    #[cfg(feature = "desktop")]
    let gc_bytes = pack
        .read_grammar_catalog_bytes()
        .map_err(|e| e.to_string())?;
    #[cfg(feature = "desktop")]
    let expr_bytes = pack
        .read_expression_patterns_bytes()
        .map_err(|e| e.to_string())?;
    let morph_front_bytes = pack
        .read_morphology_frontend_bytes()
        .map_err(|e| e.to_string())?;
    let grammar_front_bytes = pack
        .read_grammar_frontend_bytes()
        .map_err(|e| e.to_string())?;

    let digests = pack.section_digests();
    let summary = pack.summary();

    // 2. 校验前端展示段 JSON 语法合法性，组装前端水合包。
    let l9_entries_val: Value =
        serde_json::from_slice(&l9e_bytes).map_err(|e| format!("l9_entries JSON 解析失败：{e}"))?;
    let morphology_frontend_val: Value = match morph_front_bytes {
        Some(raw) => serde_json::from_slice(&raw)
            .map_err(|e| format!("morphology_frontend JSON 解析失败：{e}"))?,
        None => Value::Null,
    };
    let grammar_frontend_val: Value = match grammar_front_bytes {
        Some(raw) => serde_json::from_slice(&raw)
            .map_err(|e| format!("grammar_frontend JSON 解析失败：{e}"))?,
        None => Value::Null,
    };

    let frontend_bundle = json!({
        "schema": FRONTEND_KNOWLEDGE_PACK_SCHEMA,
        "origin": origin,
        "pack_summary": &summary,
        "section_digests": &digests,
        "construction_entries": l9_entries_val,
        "morphology_frontend": morphology_frontend_val,
        "grammar_frontend": grammar_frontend_val,
    });
    let frontend_bundle_json = serde_json::to_string(&frontend_bundle)
        .map_err(|e| format!("前端知识包序列化失败：{e}"))?;

    // 3. 预解析与预编译所有分析子系统（任何解码/编译失败都在写入全局状态前中止，保证原子性）。
    let prepared_l4 = readux_nlp::morphology_config::prepare_morphology_from_msgpack(
        &l4_bytes,
        Some(digests.l4_morphology.clone()),
    )?;
    let prepared_l7 = readux_nlp::lexicon::prepare_lexicon_from_msgpack(&l7_bytes)?;
    let prepared_l9 = readux_construction::construction::prepare_catalog_from_msgpack(&l9m_bytes)?;

    #[cfg(feature = "desktop")]
    let prepared_desktop = {
        let prepared_gc = readux_storage::grammar_catalog::prepare_grammar_catalog_from_msgpack(
            &gc_bytes,
            Some(digests.grammar_catalog.clone()),
        )?;
        let prepared_legacy_grammar = match rmp_serde::from_slice::<Value>(&gc_bytes) {
            Ok(packed_val) => packed_val.get("catalog").and_then(|cat_val| {
                match readux_storage::language_rules::prepare_grammar_from_value(cat_val) {
                    Ok(rules) => Some(rules),
                    Err(err) => {
                        log::warn!("刷新 legacy 语法规则缓存失败（保留旧值）：{err}");
                        None
                    }
                }
            }),
            Err(err) => {
                log::warn!("解码 grammar_catalog Value 失败（跳过 legacy 刷新）：{err}");
                None
            }
        };
        let prepared_expr = match expr_bytes {
            Some(raw_expr) => {
                let catalog =
                    readux_storage::expression_catalog::prepare_expression_catalog_from_msgpack(
                        &raw_expr,
                        Some(digests.expression_patterns.clone()),
                    )?;
                let legacy_expr = match rmp_serde::from_slice::<Value>(&raw_expr) {
                    Ok(expr_val) => {
                        match readux_storage::language_rules::prepare_expressions_from_value(&expr_val) {
                            Ok(rules) => Some(rules),
                            Err(err) => {
                                log::warn!("刷新 legacy 表达规则缓存失败（保留旧值）：{err}");
                                None
                            }
                        }
                    }
                    Err(err) => {
                        log::warn!("解码 expression_patterns Value 失败（跳过 legacy 刷新）：{err}");
                        None
                    }
                };
                Some((catalog, legacy_expr))
            }
            None => None,
        };
        (prepared_gc, prepared_legacy_grammar, prepared_expr)
    };

    let active = Arc::new(ActiveKnowledgePack {
        origin: origin.to_owned(),
        source_path,
        source_fingerprint,
        summary: summary.clone(),
        section_digests: digests,
        frontend_bundle_json,
    });

    // 4. 全部准备就绪后，统一提交全局状态指针（此阶段不可失败）。
    readux_nlp::morphology_config::commit_prepared_morphology(prepared_l4);
    readux_nlp::lexicon::commit_prepared_lexicon(prepared_l7);
    readux_construction::construction::commit_prepared_catalog(prepared_l9);

    #[cfg(feature = "desktop")]
    {
        let (prepared_gc, prepared_legacy_grammar, prepared_expr) = prepared_desktop;
        readux_storage::grammar_catalog::commit_prepared_grammar_catalog(prepared_gc);
        if let Some(rules) = prepared_legacy_grammar {
            readux_storage::language_rules::commit_prepared_grammar(rules);
        }
        if let Some((catalog, legacy_expr)) = prepared_expr {
            readux_storage::expression_catalog::commit_prepared_expression_catalog(catalog);
            if let Some(rules) = legacy_expr {
                readux_storage::language_rules::commit_prepared_expressions(rules);
            }
        }
    }

    *active_slot().write().unwrap_or_else(|e| e.into_inner()) = Some(active);
    Ok(summary)
}

/// 恢复至进程默认基线知识包（环境变量覆盖或内嵌 `packs/free.rkpack`）。
pub fn reset_to_default_knowledge_pack() -> Result<PackSummary, String> {
    let pack = readux_pack::default_knowledge_pack()?;
    let (origin, source_path) = readux_pack::default_knowledge_pack_origin()?;
    #[cfg(not(target_arch = "wasm32"))]
    let fp = source_path.as_deref().and_then(|p| file_fingerprint(Path::new(p)));
    #[cfg(target_arch = "wasm32")]
    let fp = None;
    install_parsed_knowledge_pack(&pack, origin, source_path, fp)
}

/// 按四级发现链自动查找并装载 `.rkpack`（桌面端与 CLI 启动入口）。
///
/// 优先级：
/// 1. `READUX_KNOWLEDGE_PACK` 环境变量
/// 2. `$APP_DATA/packs/active.rkpack`
/// 3. `<resource_dir>/packs/{official,default,free}.rkpack`
/// 4. 未找到时返回 `Ok(None)`，由调用方保留默认内置/开发态配置。
#[cfg(not(target_arch = "wasm32"))]
pub fn discover_and_install_knowledge_pack(
    app_data_dir: Option<&Path>,
    resource_dirs: &[PathBuf],
    policy: VerifyPolicy,
) -> Result<Option<PackSummary>, String> {
    let Some((origin, path)) =
        readux_pack::discover_knowledge_pack_file(app_data_dir, resource_dirs)?
    else {
        return Ok(None);
    };
    let current_fp = file_fingerprint(&path);
    // 仅当路径与磁盘文件指纹均未变化时跳过重复装载
    if let Some(current) = active_pack() {
        if current.source_path.as_deref() == Some(path.to_string_lossy().as_ref())
            && current_fp.is_some()
            && current.source_fingerprint == current_fp
        {
            return Ok(Some(current.summary.clone()));
        }
    }
    let summary = install_knowledge_pack_file(&path, policy, origin.label())?;
    Ok(Some(summary))
}

/// 仅当设置了 `READUX_KNOWLEDGE_PACK` 时按环境变量装载（供测试、CLI 与 `AnalysisEngine::new` 自动感知）。
#[cfg(not(target_arch = "wasm32"))]
pub fn ensure_env_knowledge_pack_installed() -> Result<Option<PackSummary>, String> {
    if std::env::var_os(readux_pack::ENV_KNOWLEDGE_PACK)
        .filter(|v| !v.is_empty())
        .is_none()
    {
        return Ok(None);
    }
    discover_and_install_knowledge_pack(None, &[], VerifyPolicy::AllowUnsignedCustom)
}

/// 导出供前端（Tauri WebView / 浏览器主线程）水合的完整展示段 JSON。
///
/// - 若已显式装载外部 `.rkpack`，直接返回包内缓存的前端水合包；
/// - 否则从 `readux-pack` 进程默认知识包（`READUX_KNOWLEDGE_PACK` 或内嵌 `packs/free.rkpack`）构建同构水合包。
pub fn export_frontend_knowledge_bundle_json() -> Result<String, String> {
    if let Some(pack) = active_pack() {
        return Ok(pack.frontend_bundle_json.clone());
    }
    build_default_frontend_bundle_json()
}

fn build_default_frontend_bundle_json() -> Result<String, String> {
    let pack = readux_pack::default_knowledge_pack()?;
    let (origin, _) = readux_pack::default_knowledge_pack_origin()?;
    let l9e_bytes = pack.read_l9_entries_bytes().map_err(|e| e.to_string())?;
    let morph_front_bytes = pack
        .read_morphology_frontend_bytes()
        .map_err(|e| e.to_string())?;
    let grammar_front_bytes = pack
        .read_grammar_frontend_bytes()
        .map_err(|e| e.to_string())?;

    let l9_entries_val: Value =
        serde_json::from_slice(&l9e_bytes).map_err(|e| format!("l9_entries JSON 解析失败：{e}"))?;
    let morphology_frontend_val: Value = match morph_front_bytes {
        Some(raw) => serde_json::from_slice(&raw)
            .map_err(|e| format!("morphology_frontend JSON 解析失败：{e}"))?,
        None => Value::Null,
    };
    let grammar_frontend_val: Value = match grammar_front_bytes {
        Some(raw) => serde_json::from_slice(&raw)
            .map_err(|e| format!("grammar_frontend JSON 解析失败：{e}"))?,
        None => Value::Null,
    };

    let digests = pack.section_digests();
    let summary = pack.summary();
    let bundle = json!({
        "schema": FRONTEND_KNOWLEDGE_PACK_SCHEMA,
        "origin": origin,
        "pack_summary": summary,
        "section_digests": digests,
        "construction_entries": l9_entries_val,
        "morphology_frontend": morphology_frontend_val,
        "grammar_frontend": grammar_frontend_val,
    });
    serde_json::to_string(&bundle).map_err(|e| format!("序列化默认前端知识包失败：{e}"))
}
