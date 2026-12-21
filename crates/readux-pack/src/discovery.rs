//! 桌面端与 CLI 四级知识包发现链。
//!
//! 优先级顺序：
//! 1. 环境变量 `READUX_KNOWLEDGE_PACK`
//! 2. 用户已激活包 `$APP_DATA/packs/active.rkpack`
//! 3. 发行随附包 `<resource_dir>/packs/official.rkpack`（或 `default.rkpack`）
//! 4. 编译期内嵌基线包或回退（由调用方决定）

use std::path::{Path, PathBuf};

pub const ENV_KNOWLEDGE_PACK: &str = "READUX_KNOWLEDGE_PACK";

/// 知识包发现来源分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackDiscoveryOrigin {
    EnvOverride(PathBuf),
    UserActive(PathBuf),
    BundledOfficial(PathBuf),
    EmbeddedBaseline,
    DevelopmentFallback,
}

impl PackDiscoveryOrigin {
    pub fn label(&self) -> &'static str {
        match self {
            Self::EnvOverride(_) => "env_override",
            Self::UserActive(_) => "user_active",
            Self::BundledOfficial(_) => "bundled_official",
            Self::EmbeddedBaseline => "embedded_baseline",
            Self::DevelopmentFallback => "development_fallback",
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::EnvOverride(p) | Self::UserActive(p) | Self::BundledOfficial(p) => Some(p),
            Self::EmbeddedBaseline | Self::DevelopmentFallback => None,
        }
    }
}

/// 按前三级文件系统优先级发现 `.rkpack` 路径。
///
/// 若 `READUX_KNOWLEDGE_PACK` 已设置但路径无效，返回 `Err` 避免静默回退掩盖显式配置错误。
pub fn discover_knowledge_pack_file(
    app_data_dir: Option<&Path>,
    resource_dirs: &[PathBuf],
) -> Result<Option<(PackDiscoveryOrigin, PathBuf)>, String> {
    if let Some(env_val) = std::env::var_os(ENV_KNOWLEDGE_PACK) {
        let env_path = PathBuf::from(env_val);
        if !env_path.as_os_str().is_empty() {
            if env_path.is_file() {
                return Ok(Some((
                    PackDiscoveryOrigin::EnvOverride(env_path.clone()),
                    env_path,
                )));
            }
            return Err(format!(
                "环境变量 {ENV_KNOWLEDGE_PACK} 指定的知识包不存在：{}",
                env_path.display()
            ));
        }
    }

    if let Some(app_data) = app_data_dir {
        let active = app_data.join("packs").join("active.rkpack");
        if active.is_file() {
            return Ok(Some((
                PackDiscoveryOrigin::UserActive(active.clone()),
                active,
            )));
        }
    }

    for dir in resource_dirs {
        for candidate in [
            dir.join("packs").join("official.rkpack"),
            dir.join("packs").join("default.rkpack"),
            dir.join("packs").join("free.rkpack"),
        ] {
            if candidate.is_file() {
                return Ok(Some((
                    PackDiscoveryOrigin::BundledOfficial(candidate.clone()),
                    candidate,
                )));
            }
        }
    }

    Ok(None)
}
