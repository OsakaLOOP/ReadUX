//! 资产包清单（`manifest.json`）Schema 与按层独立的引擎 ABI 版本协商。

use crate::PackError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MANIFEST_SCHEMA: &str = "readux.pack-manifest.v1";
pub const MANIFEST_FILE_NAME: &str = "manifest.json";
pub const SIGNATURE_FILE_NAME: &str = "manifest.sig";

/// 当前引擎各层独立 ABI 版本号。
/// 单层规则结构发生不兼容演进时仅递增对应层版本号，不连带阻塞其余层。
pub const ENGINE_ABI_L4: u32 = 1;
pub const ENGINE_ABI_L7_LEX: u32 = 1;
pub const ENGINE_ABI_L9_MATCHER: u32 = 3;
pub const ENGINE_ABI_L9_ENTRIES: u32 = 3;
pub const ENGINE_ABI_GRAMMAR_CATALOG: u32 = 1;
pub const ENGINE_ABI_MODEL: u32 = 1;
pub const ENGINE_ABI_GUIDE: u32 = 1;

/// 三类资产包分发标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackKind {
    /// `.rkpack`：语言知识与规则包（L4/L7/L9/语法讲解与前端投影）。
    Knowledge,
    /// `.rmpack`：System 1 消歧 ONNX 模型与词表包。
    Model,
    /// `.rgpack`：语法指南课节与预编译快照包。
    Guide,
}

impl PackKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Knowledge => "knowledge",
            Self::Model => "model",
            Self::Guide => "guide",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Knowledge => "rkpack",
            Self::Model => "rmpack",
            Self::Guide => "rgpack",
        }
    }
}

/// 资产包层级分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackTier {
    Free,
    Full,
    #[default]
    Custom,
}

impl PackTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Full => "full",
            Self::Custom => "custom",
        }
    }
}

/// 载荷编码格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryFormat {
    Msgpack,
    Json,
    #[default]
    Binary,
    Onnx,
}

/// 资产包对引擎各层的最低 ABI 要求（字段均带 `#[serde(default)]`，0 表示该层不做约束）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineAbiRequirements {
    pub l4: u32,
    pub l7_lex: u32,
    pub l9_matcher: u32,
    pub l9_entries: u32,
    pub grammar_catalog: u32,
    pub model: u32,
    pub guide: u32,
}

impl EngineAbiRequirements {
    pub fn knowledge_default() -> Self {
        Self {
            l4: ENGINE_ABI_L4,
            l7_lex: ENGINE_ABI_L7_LEX,
            l9_matcher: ENGINE_ABI_L9_MATCHER,
            l9_entries: ENGINE_ABI_L9_ENTRIES,
            grammar_catalog: ENGINE_ABI_GRAMMAR_CATALOG,
            model: 0,
            guide: 0,
        }
    }

    pub fn model_default() -> Self {
        Self {
            model: ENGINE_ABI_MODEL,
            ..Self::default()
        }
    }

    pub fn guide_default() -> Self {
        Self {
            guide: ENGINE_ABI_GUIDE,
            ..Self::default()
        }
    }
}

/// 当前运行引擎各层支持的 ABI 能力上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineAbiCapabilities {
    pub l4: u32,
    pub l7_lex: u32,
    pub l9_matcher: u32,
    pub l9_entries: u32,
    pub grammar_catalog: u32,
    pub model: u32,
    pub guide: u32,
}

impl Default for EngineAbiCapabilities {
    fn default() -> Self {
        Self::current()
    }
}

impl EngineAbiCapabilities {
    pub const fn current() -> Self {
        Self {
            l4: ENGINE_ABI_L4,
            l7_lex: ENGINE_ABI_L7_LEX,
            l9_matcher: ENGINE_ABI_L9_MATCHER,
            l9_entries: ENGINE_ABI_L9_ENTRIES,
            grammar_catalog: ENGINE_ABI_GRAMMAR_CATALOG,
            model: ENGINE_ABI_MODEL,
            guide: ENGINE_ABI_GUIDE,
        }
    }

    /// 按包类型逐层校验最低 ABI 要求。
    pub fn check_compatible(
        &self,
        kind: PackKind,
        req: &EngineAbiRequirements,
    ) -> Result<(), PackError> {
        let checks: &[(&'static str, u32, u32)] = match kind {
            PackKind::Knowledge => &[
                ("l4", req.l4, self.l4),
                ("l7_lex", req.l7_lex, self.l7_lex),
                ("l9_matcher", req.l9_matcher, self.l9_matcher),
                ("l9_entries", req.l9_entries, self.l9_entries),
                ("grammar_catalog", req.grammar_catalog, self.grammar_catalog),
            ],
            PackKind::Model => &[("model", req.model, self.model)],
            PackKind::Guide => &[("guide", req.guide, self.guide)],
        };
        for &(layer, required, current) in checks {
            if required > current {
                return Err(PackError::AbiIncompatible {
                    layer,
                    required,
                    current,
                });
            }
        }
        Ok(())
    }
}

fn default_true() -> bool {
    true
}

/// 单个容器内部载荷的清单描述项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackEntryMeta {
    /// 逻辑段名（如 `l4_morphology`、`l9_matcher`、`tokenizer`）。
    pub name: String,
    /// ZIP 归档内部路径（统一正斜杠，如 `sections/l4_morphology.msgpack`）。
    pub path: String,
    /// 解压后的原始字节长度。
    #[serde(default)]
    pub raw_len: u64,
    /// 解压后原始内容的 SHA-256 小写十六进制摘要。
    pub sha256: String,
    /// 载荷格式标识。
    #[serde(default)]
    pub format: EntryFormat,
    /// 是否为必需段。
    #[serde(default = "default_true")]
    pub required: bool,
}

/// 标准 ZIP 根部 `manifest.json` 完整清单结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackManifest {
    pub schema: String,
    pub kind: PackKind,
    pub pack_id: String,
    #[serde(default)]
    pub tier: PackTier,
    #[serde(default)]
    pub pack_version: String,
    #[serde(default)]
    pub min_engine_abi: EngineAbiRequirements,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub content_license_notice: String,
    #[serde(default)]
    pub section_digests: BTreeMap<String, String>,
    #[serde(default)]
    pub entries: Vec<PackEntryMeta>,
    /// 附加元数据槽位（保持跨仓向后兼容扩展能力）。
    #[serde(default)]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

impl PackManifest {
    pub fn find_entry(&self, name: &str) -> Option<&PackEntryMeta> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    pub fn section_digest(&self, name: &str) -> Option<&str> {
        self.section_digests
            .get(name)
            .map(String::as_str)
            .or_else(|| self.find_entry(name).map(|entry| entry.sha256.as_str()))
    }
}
