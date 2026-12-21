//! 按 `manifest.kind` 分发的三类资产包加载器（`.rkpack` / `.rmpack` / `.rgpack`）。

use crate::container::{PackArchive, SignatureStatus};
use crate::manifest::{EngineAbiCapabilities, PackKind, PackManifest, PackTier};
use crate::PackError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `.rkpack` 标准段逻辑名常量。
pub const SECTION_L4_MORPHOLOGY: &str = "l4_morphology";
pub const SECTION_L7_LEXICON: &str = "l7_lexicon";
pub const SECTION_L9_MATCHER: &str = "l9_matcher";
pub const SECTION_L9_ENTRIES: &str = "l9_entries";
pub const SECTION_GRAMMAR_CATALOG: &str = "grammar_catalog";
pub const SECTION_EXPRESSION_PATTERNS: &str = "expression_patterns";
pub const SECTION_MORPHOLOGY_FRONTEND: &str = "morphology_frontend";
pub const SECTION_GRAMMAR_FRONTEND: &str = "grammar_frontend";

/// 资产包状态摘要（供诊断、设置界面与缓存调试输出）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSummary {
    pub kind: PackKind,
    pub pack_id: String,
    pub tier: PackTier,
    pub pack_version: String,
    pub generated_at: String,
    pub signature_status: SignatureStatus,
    pub section_digests: BTreeMap<String, String>,
}

/// 分段摘要集合，用于驱动 `CacheV2Store` / IDB 精准正交失效域。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeSectionDigests {
    pub l4_morphology: String,
    pub l7_lexicon: String,
    pub l9_matcher: String,
    pub l9_entries: String,
    pub grammar_catalog: String,
    pub expression_patterns: String,
    pub morphology_frontend: String,
    pub grammar_frontend: String,
}

/// 按 `manifest.kind` 分发后的统一类型化包枚举。
#[derive(Debug, Clone)]
pub enum TypedPack {
    Knowledge(KnowledgePack),
    Model(ModelPack),
    Guide(GuidePack),
}

/// 语言知识与规则包（`.rkpack`）加载器。
#[derive(Debug, Clone)]
pub struct KnowledgePack {
    archive: PackArchive,
}

impl KnowledgePack {
    pub fn from_archive(
        archive: PackArchive,
        capabilities: &EngineAbiCapabilities,
    ) -> Result<Self, PackError> {
        if archive.manifest().kind != PackKind::Knowledge {
            return Err(PackError::KindMismatch {
                expected: PackKind::Knowledge.as_str().into(),
                actual: archive.manifest().kind.as_str().into(),
            });
        }
        archive.check_abi(capabilities)?;
        // 核对核心必需段均已登记
        for required in [
            SECTION_L4_MORPHOLOGY,
            SECTION_L7_LEXICON,
            SECTION_L9_MATCHER,
            SECTION_L9_ENTRIES,
            SECTION_GRAMMAR_CATALOG,
        ] {
            if archive.manifest().find_entry(required).is_none() {
                return Err(PackError::MissingEntry(required.into()));
            }
        }
        Ok(Self { archive })
    }

    pub fn archive(&self) -> &PackArchive {
        &self.archive
    }

    pub fn manifest(&self) -> &PackManifest {
        self.archive.manifest()
    }

    pub fn summary(&self) -> PackSummary {
        let m = self.manifest();
        PackSummary {
            kind: m.kind,
            pack_id: m.pack_id.clone(),
            tier: m.tier,
            pack_version: m.pack_version.clone(),
            generated_at: m.generated_at.clone(),
            signature_status: self.archive.signature_status(),
            section_digests: m.section_digests.clone(),
        }
    }

    pub fn section_digests(&self) -> KnowledgeSectionDigests {
        let m = self.manifest();
        let get = |k: &str| m.section_digest(k).unwrap_or_default().to_string();
        KnowledgeSectionDigests {
            l4_morphology: get(SECTION_L4_MORPHOLOGY),
            l7_lexicon: get(SECTION_L7_LEXICON),
            l9_matcher: get(SECTION_L9_MATCHER),
            l9_entries: get(SECTION_L9_ENTRIES),
            grammar_catalog: get(SECTION_GRAMMAR_CATALOG),
            expression_patterns: get(SECTION_EXPRESSION_PATTERNS),
            morphology_frontend: get(SECTION_MORPHOLOGY_FRONTEND),
            grammar_frontend: get(SECTION_GRAMMAR_FRONTEND),
        }
    }

    pub fn verify_all(&self) -> Result<(), PackError> {
        self.archive.verify_all_entries()
    }

    pub fn read_l4_morphology_bytes(&self) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(SECTION_L4_MORPHOLOGY)
    }

    pub fn read_l7_lexicon_bytes(&self) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(SECTION_L7_LEXICON)
    }

    pub fn read_l9_matcher_bytes(&self) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(SECTION_L9_MATCHER)
    }

    pub fn read_l9_entries_bytes(&self) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(SECTION_L9_ENTRIES)
    }

    pub fn read_grammar_catalog_bytes(&self) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(SECTION_GRAMMAR_CATALOG)
    }

    pub fn read_expression_patterns_bytes(&self) -> Result<Option<Vec<u8>>, PackError> {
        self.archive
            .read_optional_entry_bytes(SECTION_EXPRESSION_PATTERNS)
    }

    pub fn read_morphology_frontend_bytes(&self) -> Result<Option<Vec<u8>>, PackError> {
        self.archive
            .read_optional_entry_bytes(SECTION_MORPHOLOGY_FRONTEND)
    }

    pub fn read_grammar_frontend_bytes(&self) -> Result<Option<Vec<u8>>, PackError> {
        self.archive
            .read_optional_entry_bytes(SECTION_GRAMMAR_FRONTEND)
    }
}

/// System 1 消歧模型包（`.rmpack`）加载器，与 `.rkpack` 共用底层容器与验签内核。
#[derive(Debug, Clone)]
pub struct ModelPack {
    archive: PackArchive,
}

impl ModelPack {
    pub fn from_archive(
        archive: PackArchive,
        capabilities: &EngineAbiCapabilities,
    ) -> Result<Self, PackError> {
        if archive.manifest().kind != PackKind::Model {
            return Err(PackError::KindMismatch {
                expected: PackKind::Model.as_str().into(),
                actual: archive.manifest().kind.as_str().into(),
            });
        }
        archive.check_abi(capabilities)?;
        Ok(Self { archive })
    }

    pub fn archive(&self) -> &PackArchive {
        &self.archive
    }

    pub fn manifest(&self) -> &PackManifest {
        self.archive.manifest()
    }

    pub fn read_asset(&self, name: &str) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(name)
    }

    pub fn read_optional_asset(&self, name: &str) -> Result<Option<Vec<u8>>, PackError> {
        self.archive.read_optional_entry_bytes(name)
    }
}

/// 语法指南课程包（`.rgpack`）加载器，与 `.rkpack` 共用底层容器与验签内核。
#[derive(Debug, Clone)]
pub struct GuidePack {
    archive: PackArchive,
}

impl GuidePack {
    pub fn from_archive(
        archive: PackArchive,
        capabilities: &EngineAbiCapabilities,
    ) -> Result<Self, PackError> {
        if archive.manifest().kind != PackKind::Guide {
            return Err(PackError::KindMismatch {
                expected: PackKind::Guide.as_str().into(),
                actual: archive.manifest().kind.as_str().into(),
            });
        }
        archive.check_abi(capabilities)?;
        Ok(Self { archive })
    }

    pub fn archive(&self) -> &PackArchive {
        &self.archive
    }

    pub fn manifest(&self) -> &PackManifest {
        self.archive.manifest()
    }

    pub fn read_lesson(&self, name: &str) -> Result<Vec<u8>, PackError> {
        self.archive.read_entry_bytes(name)
    }

    pub fn read_optional_lesson(&self, name: &str) -> Result<Option<Vec<u8>>, PackError> {
        self.archive.read_optional_entry_bytes(name)
    }
}
