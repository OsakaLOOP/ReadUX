//! 内嵌基线知识包（`packs/free.rkpack`）与进程级默认知识包引导入口。
//!
//! 优先级：
//! 1. 原生端若设置了环境变量 `READUX_KNOWLEDGE_PACK`，优先装载该 `.rkpack` 文件；
//! 2. 否则装载编译期内嵌的 `packs/free.rkpack`（受 Cargo feature `embed-free-pack` 控制）。

use crate::{KnowledgePack, PackArchive, VerifyPolicy};
use std::sync::{Arc, OnceLock};

#[cfg(feature = "embed-free-pack")]
const EMBEDDED_FREE_PACK_BYTES: &[u8] = include_bytes!("../../../packs/free.rkpack");

static REGISTERED_FREE_PACK: OnceLock<&'static [u8]> = OnceLock::new();

/// 由顶层入口（`readux-pack-embedded`）注册编译期内嵌的 `packs/free.rkpack` 字节流。
pub fn register_embedded_free_pack(bytes: &'static [u8]) {
    let _ = REGISTERED_FREE_PACK.set(bytes);
}

/// 返回编译期内嵌的 `packs/free.rkpack` 原始字节流（未注册且未开启 `embed-free-pack` 时返回 `None`）。
pub fn embedded_free_pack_bytes() -> Option<&'static [u8]> {
    if let Some(bytes) = REGISTERED_FREE_PACK.get().copied() {
        return Some(bytes);
    }
    #[cfg(feature = "embed-free-pack")]
    {
        Some(EMBEDDED_FREE_PACK_BYTES)
    }
    #[cfg(not(feature = "embed-free-pack"))]
    {
        None
    }
}

struct DefaultPackState {
    origin: &'static str,
    source_path: Option<String>,
    pack: Arc<KnowledgePack>,
}

static DEFAULT_PACK: OnceLock<Result<DefaultPackState, String>> = OnceLock::new();

fn init_default_pack() -> Result<DefaultPackState, String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(env_val) = std::env::var_os(crate::ENV_KNOWLEDGE_PACK) {
        let path = std::path::PathBuf::from(env_val);
        if !path.as_os_str().is_empty() {
            let archive = PackArchive::from_file(&path, VerifyPolicy::AllowUnsignedCustom)
                .map_err(|e| format!("无法加载环境变量指定的知识包 {}: {e}", path.display()))?;
            let pack = archive.into_knowledge().map_err(|e| e.to_string())?;
            return Ok(DefaultPackState {
                origin: "env_override",
                source_path: Some(path.to_string_lossy().into_owned()),
                pack: Arc::new(pack),
            });
        }
    }

    let bytes = embedded_free_pack_bytes().ok_or_else(|| {
        "未启用 embed-free-pack 特性且未通过 READUX_KNOWLEDGE_PACK 指定外部 .rkpack".to_owned()
    })?;
    let archive = PackArchive::from_bytes(bytes.to_vec(), VerifyPolicy::AllowUnsignedCustom)
        .map_err(|e| format!("内嵌基线知识包 packs/free.rkpack 校验失败：{e}"))?;
    let pack = archive.into_knowledge().map_err(|e| e.to_string())?;
    Ok(DefaultPackState {
        origin: "embedded_baseline",
        source_path: None,
        pack: Arc::new(pack),
    })
}

/// 返回进程默认的只读 `KnowledgePack`（按 `READUX_KNOWLEDGE_PACK` > 内嵌 `packs/free.rkpack` 解析并缓存）。
pub fn default_knowledge_pack() -> Result<Arc<KnowledgePack>, String> {
    DEFAULT_PACK
        .get_or_init(init_default_pack)
        .as_ref()
        .map(|s| Arc::clone(&s.pack))
        .map_err(Clone::clone)
}

/// 返回进程默认知识包的来源标签与可选路径。
pub fn default_knowledge_pack_origin() -> Result<(&'static str, Option<String>), String> {
    DEFAULT_PACK
        .get_or_init(init_default_pack)
        .as_ref()
        .map(|s| (s.origin, s.source_path.clone()))
        .map_err(Clone::clone)
}

/// 判断当前进程默认知识包是否为完整版（`tier == Full`）。
///
/// 供公开仓与私有仓共用测试区分「通用算子 / Free 基线断言」与「全量私有规则回归断言」。
pub fn is_full_tier_active() -> bool {
    default_knowledge_pack().is_ok_and(|pack| pack.manifest().tier == crate::PackTier::Full)
}
