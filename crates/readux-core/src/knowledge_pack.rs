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
    pub summary: PackSummary,
    pub section_digests: KnowledgeSectionDigests,
    pub frontend_bundle_json: String,
}

static ACTIVE_PACK: OnceLock<RwLock<Option<Arc<ActiveKnowledgePack>>>> = OnceLock::new();

fn active_slot() -> &'static RwLock<Option<Arc<ActiveKnowledgePack>>> {
    ACTIVE_PACK.get_or_init(|| RwLock::new(None))
}

/// 读取当前已安装的 `.rkpack` 状态快照。
pub fn active_pack() -> Option<Arc<ActiveKnowledgePack>> {
    active_slot().read().unwrap().as_ref().map(Arc::clone)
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
    install_parsed_knowledge_pack(&pack, origin, source_path)
}

/// 从本地 `.rkpack` 文件装载知识包（桌面端与 CLI）。
#[cfg(not(target_arch = "wasm32"))]
pub fn install_knowledge_pack_file(
    path: &Path,
    policy: VerifyPolicy,
    origin: &str,
) -> Result<PackSummary, String> {
    let archive = PackArchive::from_file(path, policy).map_err(|e| e.to_string())?;
    let pack = archive.into_knowledge().map_err(|e| e.to_string())?;
    install_parsed_knowledge_pack(&pack, origin, Some(path.to_string_lossy().into_owned()))
}

fn install_parsed_knowledge_pack(
    pack: &KnowledgePack,
    origin: &str,
    source_path: Option<String>,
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

    // 2. 先校验前端展示段 JSON 语法合法性，组装前端水合包。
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

    // 3. 按 L4 -> L7 -> L9 -> Storage 顺序热装载各层规则运行时。
    readux_nlp::morphology_config::reload_morphology_from_msgpack(
        &l4_bytes,
        Some(digests.l4_morphology.clone()),
    )?;
    readux_nlp::lexicon::reload_lexicon_from_msgpack(&l7_bytes)?;
    readux_construction::construction::reload_catalog_from_msgpack(&l9m_bytes)?;

    #[cfg(feature = "desktop")]
    {
        readux_storage::grammar_catalog::reload_grammar_catalog_from_msgpack(
            &gc_bytes,
            Some(digests.grammar_catalog.clone()),
        )?;
        // 同步刷新 legacy language_rules 缓存（从同段解码 Value）
        if let Ok(packed_val) = rmp_serde::from_slice::<Value>(&gc_bytes) {
            if let Some(cat_val) = packed_val.get("catalog") {
                let _ = readux_storage::language_rules::reload_grammar_from_value(cat_val);
            }
        }
        if let Some(raw_expr) = expr_bytes {
            readux_storage::expression_catalog::reload_expression_catalog_from_msgpack(
                &raw_expr,
                Some(digests.expression_patterns.clone()),
            )?;
            if let Ok(expr_val) = rmp_serde::from_slice::<Value>(&raw_expr) {
                let _ = readux_storage::language_rules::reload_expressions_from_value(&expr_val);
            }
        }
    }

    let active = Arc::new(ActiveKnowledgePack {
        origin: origin.to_owned(),
        source_path,
        summary: summary.clone(),
        section_digests: digests,
        frontend_bundle_json,
    });
    *active_slot().write().unwrap() = Some(active);
    Ok(summary)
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
    // 避免同一路径重复装载
    if let Some(current) = active_pack() {
        if current.source_path.as_deref() == Some(path.to_string_lossy().as_ref()) {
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
/// - 若已装载 `.rkpack`，直接返回包内缓存的前端水合包；
/// - 否则在原生桌面端按当前运行目录/编译期资产组装同构水合包，保证过渡期开箱可用。
pub fn export_frontend_knowledge_bundle_json() -> Result<String, String> {
    if let Some(pack) = active_pack() {
        return Ok(pack.frontend_bundle_json.clone());
    }
    build_fallback_frontend_bundle_json()
}

#[cfg(not(target_arch = "wasm32"))]
fn read_dev_or_fallback(rel: &str, embedded: &str) -> Result<Value, String> {
    #[cfg(debug_assertions)]
    {
        let path = std::env::var_os("READUX_REPO_ROOT")
            .map(|root| PathBuf::from(root).join(rel))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join(rel)
            });
        if path.is_file() {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("读取前端知识回退文件 {} 失败：{e}", path.display()))?;
            return serde_json::from_str(&text)
                .map_err(|e| format!("解析前端知识回退文件 {} 失败：{e}", path.display()));
        }
    }
    serde_json::from_str(embedded).map_err(|e| format!("解析内嵌前端知识回退 {rel} 失败：{e}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn build_fallback_frontend_bundle_json() -> Result<String, String> {
    let entries_val = read_dev_or_fallback(
        "configs/unidic-nlp/constructions/compiled/construction_entries.json",
        include_str!(
            "../../../configs/unidic-nlp/constructions/compiled/construction_entries.json"
        ),
    )?;
    let morph_full: Value =
        serde_json::from_str(readux_nlp::morphology_config::source()).map_err(|e| e.to_string())?;
    let morph_front = project_morphology_frontend(&morph_full);

    let particles = read_dev_or_fallback(
        "configs/grammar/particles.json",
        include_str!("../../../configs/grammar/particles.json"),
    )?;
    let auxiliaries = read_dev_or_fallback(
        "configs/grammar/auxiliaries.json",
        include_str!("../../../configs/grammar/auxiliaries.json"),
    )?;
    let te_migrations = read_dev_or_fallback(
        "configs/grammar/migrations/te_construction_ids.json",
        include_str!("../../../configs/grammar/migrations/te_construction_ids.json"),
    )?;

    #[cfg(feature = "desktop")]
    let explanations: Value = {
        let items: Vec<Value> = readux_storage::grammar_catalog::all_explanations()
            .into_iter()
            .map(|item| {
                json!({
                    "explanation_id": item.explanation_id,
                    "concept_id": item.concept_id,
                    "title": item.title,
                    "compact_summary": item.compact_summary,
                    "function_summary": item.function_summary,
                    "connection": item.connection,
                    "formation": item.formation,
                    "usage_notes": item.usage_notes,
                    "examples": item.examples,
                    "body_blocks": item.body_blocks,
                })
            })
            .collect();
        Value::Array(items)
    };
    #[cfg(not(feature = "desktop"))]
    let explanations = Value::Array(Vec::new());

    let digests = active_section_digests();
    let bundle = json!({
        "schema": FRONTEND_KNOWLEDGE_PACK_SCHEMA,
        "origin": "development_fallback",
        "pack_summary": Value::Null,
        "section_digests": digests,
        "construction_entries": entries_val,
        "morphology_frontend": morph_front,
        "grammar_frontend": {
            "schema": "readux.grammar-frontend.v1",
            "particles": particles,
            "auxiliaries": auxiliaries,
            "te_migrations": te_migrations,
            "explanations": explanations,
        },
    });
    serde_json::to_string(&bundle).map_err(|e| format!("序列化回退前端知识包失败：{e}"))
}

#[cfg(target_arch = "wasm32")]
fn build_fallback_frontend_bundle_json() -> Result<String, String> {
    // WASM 端不将 1.7 MB+ 大 JSON 静态内嵌进 `.wasm`，要求先通过 `load_knowledge_pack` 加载 `.rkpack`。
    Err("WASM 运行时尚未装载 .rkpack 知识包，请先调用 load_knowledge_pack".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn project_morphology_frontend(morph: &Value) -> Value {
    let mut ops_out = serde_json::Map::new();
    if let Some(ops) = morph.get("operators").and_then(Value::as_object) {
        for (kind, op) in ops {
            let mut slim = serde_json::Map::new();
            for k in ["label", "title", "prototype"] {
                slim.insert(k.into(), op.get(k).cloned().unwrap_or_else(|| json!("")));
            }
            for opt in [
                "normalized",
                "support",
                "connector",
                "connector_alternatives",
            ] {
                if let Some(v) = op.get(opt) {
                    if !v.is_null() {
                        slim.insert(opt.into(), v.clone());
                    }
                }
            }
            ops_out.insert(kind.clone(), Value::Object(slim));
        }
    }
    json!({
        "schema": morph.get("schema").cloned().unwrap_or_else(|| json!("readux.morphology-config.v1")),
        "intrinsic_features": morph.get("intrinsic_features").cloned().unwrap_or_else(|| json!([])),
        "presentation": morph.get("presentation").cloned().unwrap_or_else(|| json!({})),
        "operators": Value::Object(ops_out),
        "entity_classes": morph.get("entity_classes").cloned().unwrap_or_else(|| json!({})),
        "rule_tree": morph.get("rule_tree").cloned().unwrap_or_else(|| json!([])),
        "connection_rules": morph.get("connection_rules").cloned().unwrap_or_else(|| json!({})),
        "connection_types": morph.get("connection_types").cloned().unwrap_or_else(|| json!({})),
    })
}
