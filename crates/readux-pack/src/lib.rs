//! ReadUX 统一运行期资产包容器内核（`.rkpack` / `.rmpack` / `.rgpack`）。
//!
//! 所有三类包共享同一套标准 ZIP 容器布局、SHA-256 段完整性校验与 Ed25519 签名验证：
//! - 根部存放未压缩（Stored）的 `manifest.json` 与可选 `manifest.sig`；
//! - 内部载荷按需使用 Deflate 或 Stored 存放 `.msgpack` / `.json` / `.onnx` 等文件；
//! - 依据 `manifest.json` 中的 `kind`（`knowledge` / `model` / `guide`）分发至对应类型加载器。

pub mod container;
#[cfg(not(target_arch = "wasm32"))]
pub mod discovery;
pub mod embedded;
pub mod loaders;
pub mod manifest;

pub use container::{
    sha256_hex, sign_manifest_bytes, verify_manifest_signature, PackArchive, PackBuilder,
    SignatureStatus, VerifyPolicy,
};
#[cfg(not(target_arch = "wasm32"))]
pub use discovery::{discover_knowledge_pack_file, PackDiscoveryOrigin, ENV_KNOWLEDGE_PACK};
pub use embedded::{
    default_knowledge_pack, default_knowledge_pack_origin, embedded_free_pack_bytes,
    is_full_tier_active, register_embedded_free_pack,
};
pub use loaders::{
    GuidePack, KnowledgePack, KnowledgeSectionDigests, ModelPack, PackSummary, TypedPack,
    SECTION_EXPRESSION_PATTERNS, SECTION_GRAMMAR_CATALOG, SECTION_GRAMMAR_FRONTEND,
    SECTION_L4_MORPHOLOGY, SECTION_L7_LEXICON, SECTION_L9_ENTRIES, SECTION_L9_MATCHER,
    SECTION_MORPHOLOGY_FRONTEND,
};
pub use manifest::{
    EngineAbiCapabilities, EngineAbiRequirements, EntryFormat, PackEntryMeta, PackKind,
    PackManifest, PackTier, ENGINE_ABI_GRAMMAR_CATALOG, ENGINE_ABI_GUIDE, ENGINE_ABI_L4,
    ENGINE_ABI_L7_LEX, ENGINE_ABI_L9_ENTRIES, ENGINE_ABI_L9_MATCHER, ENGINE_ABI_MODEL,
    MANIFEST_FILE_NAME, MANIFEST_SCHEMA, SIGNATURE_FILE_NAME,
};

use thiserror::Error;

/// 容器读写、验签、完整性与 ABI 协商错误。
#[derive(Debug, Error)]
pub enum PackError {
    #[error("ZIP 容器读取或写入失败：{0}")]
    Zip(String),
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("清单 JSON 解析失败：{0}")]
    ManifestParse(String),
    #[error("不支持的清单 Schema：{0}")]
    UnsupportedSchema(String),
    #[error("资产包类型不匹配：期望 {expected}，实际 {actual}")]
    KindMismatch { expected: String, actual: String },
    #[error("引擎 ABI 版本不兼容：{layer} 要求 >= {required}，当前引擎支持 {current}")]
    AbiIncompatible {
        layer: &'static str,
        required: u32,
        current: u32,
    },
    #[error("签名校验失败：{0}")]
    SignatureInvalid(String),
    #[error("缺少必需段：{0}")]
    MissingEntry(String),
    #[error("段 {name} 长度不匹配：清单声明 {expected} 字节，实际 {actual} 字节")]
    EntryLengthMismatch {
        name: String,
        expected: u64,
        actual: u64,
    },
    #[error("段 {name} 解压后体积超过上限（最大允许 {limit} 字节）")]
    EntryTooLarge { name: String, limit: u64 },
    #[error("段 {name} SHA-256 校验失败：期望 {expected}，实际 {actual}")]
    EntryDigestMismatch {
        name: String,
        expected: String,
        actual: String,
    },
    #[error("段 {name} 反序列化失败：{reason}")]
    PayloadDecode { name: String, reason: String },
}
