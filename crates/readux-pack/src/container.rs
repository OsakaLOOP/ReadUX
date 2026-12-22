//! 标准 ZIP 容器读写、分段 SHA-256 校验与 Ed25519 验签内核。

use crate::loaders::{GuidePack, KnowledgePack, ModelPack, TypedPack};
use crate::manifest::{
    EngineAbiCapabilities, EngineAbiRequirements, EntryFormat, PackEntryMeta, PackKind,
    PackManifest, PackTier, MANIFEST_FILE_NAME, MANIFEST_SCHEMA, SIGNATURE_FILE_NAME,
};
use crate::PackError;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::Arc;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// 各类条目的解压安全上限，防止恶意 ZIP 炸弹与伪造头长度导致的 OOM。
pub const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_SIGNATURE_BYTES: u64 = 4 * 1024;
pub const MAX_KNOWLEDGE_SECTION_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_GUIDE_SECTION_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_MODEL_ASSET_BYTES: u64 = 512 * 1024 * 1024;
const INITIAL_READ_CAPACITY_CAP: usize = 1024 * 1024;

const fn parse_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

const fn parse_official_pubkey_hex(raw: Option<&str>) -> Option<[u8; 32]> {
    let Some(s) = raw else {
        return None;
    };
    let bytes = s.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        let (Some(hi), Some(lo)) = (parse_hex_nibble(bytes[i * 2]), parse_hex_nibble(bytes[i * 2 + 1])) else {
            return None;
        };
        out[i] = (hi << 4) | lo;
        i += 1;
    }
    Some(out)
}

/// 内置官方发布公钥（Ed25519，32 字节）。
/// 支持构建期通过 `READUX_OFFICIAL_PUBLIC_KEY_HEX` 注入；未配置时为 `None`。
pub const OFFICIAL_PUBLIC_KEY: Option<[u8; 32]> =
    parse_official_pubkey_hex(option_env!("READUX_OFFICIAL_PUBLIC_KEY_HEX"));

fn max_entry_bytes_for_kind(kind: PackKind) -> u64 {
    match kind {
        PackKind::Knowledge => MAX_KNOWLEDGE_SECTION_BYTES,
        PackKind::Guide => MAX_GUIDE_SECTION_BYTES,
        PackKind::Model => MAX_MODEL_ASSET_BYTES,
    }
}

/// 签名验证策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyPolicy {
    /// 强制要求存在有效的官方公钥签名。
    RequireOfficial,
    /// 使用调用方指定的 Ed25519 公钥强制验签。
    TrustPublicKey([u8; 32]),
    /// `tier == Custom` 且无 `manifest.sig` 时放行；存在签名或非 Custom 包则按官方公钥校验（若已配置公钥）。
    AllowUnsignedCustom,
    /// 显式放行未签名包（用于开发态本地自编译包或单测；若存在 `manifest.sig` 且配置了公钥仍会校验）。
    AllowUnsignedAny,
}

/// 签名验证结果状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureStatus {
    VerifiedOfficial,
    VerifiedCustomKey,
    UnsignedAllowed,
    Skipped,
}

/// 计算原始字节的 SHA-256 小写十六进制字符串。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// 使用 32 字节 Ed25519 私钥种子对 `manifest.json` 原始字节签名，返回 64 字节原始签名。
pub fn sign_manifest_bytes(seed: &[u8; 32], manifest_bytes: &[u8]) -> [u8; 64] {
    let signing_key = SigningKey::from_bytes(seed);
    signing_key.sign(manifest_bytes).to_bytes()
}

/// 使用 32 字节 Ed25519 公钥验证 `manifest.json` 原始字节与 64 字节签名。
pub fn verify_manifest_signature(
    public_key: &[u8; 32],
    manifest_bytes: &[u8],
    sig_bytes: &[u8],
) -> Result<(), PackError> {
    if sig_bytes.len() != 64 {
        return Err(PackError::SignatureInvalid(format!(
            "manifest.sig 长度必须为 64 字节，实际 {} 字节",
            sig_bytes.len()
        )));
    }
    let verifying_key = VerifyingKey::from_bytes(public_key)
        .map_err(|e| PackError::SignatureInvalid(format!("无效的 Ed25519 公钥：{e}")))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| PackError::SignatureInvalid("签名长度非法".into()))?;
    let signature = Signature::from_bytes(&sig_arr);
    verifying_key
        .verify(manifest_bytes, &signature)
        .map_err(|e| PackError::SignatureInvalid(format!("Ed25519 验签失败：{e}")))
}

/// 解析签名文件：兼容 64 字节原始二进制或 128 字符十六进制文本。
fn decode_signature_bytes(raw: &[u8]) -> Result<Vec<u8>, PackError> {
    if raw.len() == 64 {
        return Ok(raw.to_vec());
    }
    if let Ok(text) = std::str::from_utf8(raw) {
        let trimmed = text.trim();
        if trimmed.len() == 128 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut decoded = Vec::with_capacity(64);
            for i in (0..128).step_by(2) {
                let byte = u8::from_str_radix(&trimmed[i..i + 2], 16).map_err(|e| {
                    PackError::SignatureInvalid(format!("十六进制签名解析失败：{e}"))
                })?;
                decoded.push(byte);
            }
            return Ok(decoded);
        }
    }
    Err(PackError::SignatureInvalid(format!(
        "无法识别的 manifest.sig 格式（{} 字节）",
        raw.len()
    )))
}

/// 标准 ZIP 资产包只读句柄，供三类包（`.rkpack` / `.rmpack` / `.rgpack`）共用。
#[derive(Debug, Clone)]
pub struct PackArchive {
    bytes: Arc<[u8]>,
    manifest: PackManifest,
    manifest_raw: Vec<u8>,
    signature_raw: Option<Vec<u8>>,
    signature_status: SignatureStatus,
}

impl PackArchive {
    /// 从内存字节流打开并解析标准 ZIP 资产包，同时执行清单 Schema 校验与 Ed25519 验签。
    pub fn from_bytes(bytes: impl Into<Vec<u8>>, policy: VerifyPolicy) -> Result<Self, PackError> {
        let owned: Vec<u8> = bytes.into();
        let bytes: Arc<[u8]> = Arc::from(owned.into_boxed_slice());
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_ref()))
            .map_err(|e| PackError::Zip(e.to_string()))?;

        let manifest_raw = read_zip_member(&mut archive, MANIFEST_FILE_NAME, MAX_MANIFEST_BYTES)?
            .ok_or_else(|| PackError::MissingEntry(MANIFEST_FILE_NAME.into()))?;
        let manifest: PackManifest = serde_json::from_slice(&manifest_raw)
            .map_err(|e| PackError::ManifestParse(e.to_string()))?;
        if manifest.schema != MANIFEST_SCHEMA {
            return Err(PackError::UnsupportedSchema(manifest.schema.clone()));
        }
        validate_manifest_integrity(&manifest)?;

        let signature_raw = read_zip_member(&mut archive, SIGNATURE_FILE_NAME, MAX_SIGNATURE_BYTES)?;
        let signature_status =
            evaluate_signature(&manifest, &manifest_raw, signature_raw.as_deref(), policy)?;

        Ok(Self {
            bytes,
            manifest,
            manifest_raw,
            signature_raw,
            signature_status,
        })
    }

    /// 从本地文件路径打开资产包（桌面/CLI 端）。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_file(path: impl AsRef<Path>, policy: VerifyPolicy) -> Result<Self, PackError> {
        let bytes = std::fs::read(path.as_ref())?;
        Self::from_bytes(bytes, policy)
    }

    pub fn manifest(&self) -> &PackManifest {
        &self.manifest
    }

    pub fn manifest_raw_bytes(&self) -> &[u8] {
        &self.manifest_raw
    }

    pub fn signature_bytes(&self) -> Option<&[u8]> {
        self.signature_raw.as_deref()
    }

    pub fn signature_status(&self) -> SignatureStatus {
        self.signature_status
    }

    pub fn raw_archive_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// 校验当前运行引擎 ABI 兼容性。
    pub fn check_abi(&self, capabilities: &EngineAbiCapabilities) -> Result<(), PackError> {
        capabilities.check_compatible(self.manifest.kind, &self.manifest.min_engine_abi)
    }

    /// 校验清单中登记的全部条目：检查必需段存在性、解压后字节长度与 SHA-256 摘要。
    pub fn verify_all_entries(&self) -> Result<(), PackError> {
        let mut archive = ZipArchive::new(Cursor::new(self.bytes.as_ref()))
            .map_err(|e| PackError::Zip(e.to_string()))?;
        let kind_limit = max_entry_bytes_for_kind(self.manifest.kind);
        for entry in &self.manifest.entries {
            let limit = kind_limit.min(entry.raw_len);
            match read_zip_member(&mut archive, &entry.path, limit)? {
                Some(raw) => verify_entry_payload(entry, &raw)?,
                None if entry.required => {
                    return Err(PackError::MissingEntry(entry.name.clone()));
                }
                None => {}
            }
        }
        Ok(())
    }

    /// 按逻辑段名读取条目原始字节，并实时校验长度与 SHA-256 摘要。
    pub fn read_entry_bytes(&self, name: &str) -> Result<Vec<u8>, PackError> {
        self.read_optional_entry_bytes(name)?
            .ok_or_else(|| PackError::MissingEntry(name.into()))
    }

    /// 按逻辑段名读取可选条目原始字节；存在时同样校验长度与 SHA-256。
    pub fn read_optional_entry_bytes(&self, name: &str) -> Result<Option<Vec<u8>>, PackError> {
        let Some(meta) = self.manifest.find_entry(name) else {
            return Ok(None);
        };
        let mut archive = ZipArchive::new(Cursor::new(self.bytes.as_ref()))
            .map_err(|e| PackError::Zip(e.to_string()))?;
        let limit = max_entry_bytes_for_kind(self.manifest.kind).min(meta.raw_len);
        let Some(raw) = read_zip_member(&mut archive, &meta.path, limit)? else {
            if meta.required {
                return Err(PackError::MissingEntry(name.into()));
            }
            return Ok(None);
        };
        verify_entry_payload(meta, &raw)?;
        Ok(Some(raw))
    }

    /// 读取并反序列化 JSON 段。
    pub fn read_entry_json<T: DeserializeOwned>(&self, name: &str) -> Result<T, PackError> {
        let raw = self.read_entry_bytes(name)?;
        serde_json::from_slice(&raw).map_err(|e| PackError::PayloadDecode {
            name: name.into(),
            reason: e.to_string(),
        })
    }

    /// 读取并反序列化 MessagePack 段。
    pub fn read_entry_msgpack<T: DeserializeOwned>(&self, name: &str) -> Result<T, PackError> {
        let raw = self.read_entry_bytes(name)?;
        rmp_serde::from_slice(&raw).map_err(|e| PackError::PayloadDecode {
            name: name.into(),
            reason: e.to_string(),
        })
    }

    /// 依据 `manifest.json` 的 `kind` 分发至对应的类型化加载器，并校验当前引擎 ABI。
    pub fn into_typed(self) -> Result<TypedPack, PackError> {
        self.into_typed_with_capabilities(&EngineAbiCapabilities::current())
    }

    pub fn into_typed_with_capabilities(
        self,
        capabilities: &EngineAbiCapabilities,
    ) -> Result<TypedPack, PackError> {
        self.check_abi(capabilities)?;
        match self.manifest.kind {
            PackKind::Knowledge => Ok(TypedPack::Knowledge(KnowledgePack::from_archive(
                self,
                capabilities,
            )?)),
            PackKind::Model => Ok(TypedPack::Model(ModelPack::from_archive(
                self,
                capabilities,
            )?)),
            PackKind::Guide => Ok(TypedPack::Guide(GuidePack::from_archive(
                self,
                capabilities,
            )?)),
        }
    }

    /// 显式打开语言知识与规则包（`.rkpack`）。
    pub fn into_knowledge(self) -> Result<KnowledgePack, PackError> {
        KnowledgePack::from_archive(self, &EngineAbiCapabilities::current())
    }

    /// 显式打开 System 1 模型包（`.rmpack`）。
    pub fn into_model(self) -> Result<ModelPack, PackError> {
        ModelPack::from_archive(self, &EngineAbiCapabilities::current())
    }

    /// 显式打开语法指南课程包（`.rgpack`）。
    pub fn into_guide(self) -> Result<GuidePack, PackError> {
        GuidePack::from_archive(self, &EngineAbiCapabilities::current())
    }
}

fn validate_manifest_integrity(manifest: &PackManifest) -> Result<(), PackError> {
    use std::collections::HashSet;
    let mut seen_names = HashSet::with_capacity(manifest.entries.len());
    let mut seen_paths = HashSet::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        if !seen_names.insert(entry.name.as_str()) {
            return Err(PackError::ManifestParse(format!(
                "entries 中存在重复段名：{}",
                entry.name
            )));
        }
        if !seen_paths.insert(entry.path.as_str()) {
            return Err(PackError::ManifestParse(format!(
                "entries 中存在重复路径：{}",
                entry.path
            )));
        }
        if let Some(digest) = manifest.section_digests.get(&entry.name) {
            if !digest.eq_ignore_ascii_case(&entry.sha256) {
                return Err(PackError::EntryDigestMismatch {
                    name: entry.name.clone(),
                    expected: digest.clone(),
                    actual: entry.sha256.clone(),
                });
            }
        }
    }
    for name in manifest.section_digests.keys() {
        if !seen_names.contains(name.as_str()) {
            return Err(PackError::ManifestParse(format!(
                "section_digests 包含未在 entries 中登记的段：{name}"
            )));
        }
    }
    Ok(())
}

fn read_zip_member(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    path: &str,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, PackError> {
    match archive.by_name(path) {
        Ok(mut file) => {
            let cap = (file.size().min(max_bytes) as usize).min(INITIAL_READ_CAPACITY_CAP);
            let mut buf = Vec::with_capacity(cap);
            let mut limited = (&mut file).take(max_bytes.saturating_add(1));
            limited.read_to_end(&mut buf)?;
            if (buf.len() as u64) > max_bytes {
                return Err(PackError::EntryTooLarge {
                    name: path.to_owned(),
                    limit: max_bytes,
                });
            }
            Ok(Some(buf))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(err) => Err(PackError::Zip(err.to_string())),
    }
}

fn verify_entry_payload(meta: &PackEntryMeta, raw: &[u8]) -> Result<(), PackError> {
    let actual_len = raw.len() as u64;
    if actual_len != meta.raw_len {
        return Err(PackError::EntryLengthMismatch {
            name: meta.name.clone(),
            expected: meta.raw_len,
            actual: actual_len,
        });
    }
    let actual_sha = sha256_hex(raw);
    if !actual_sha.eq_ignore_ascii_case(&meta.sha256) {
        return Err(PackError::EntryDigestMismatch {
            name: meta.name.clone(),
            expected: meta.sha256.clone(),
            actual: actual_sha,
        });
    }
    Ok(())
}

fn evaluate_signature(
    manifest: &PackManifest,
    manifest_raw: &[u8],
    sig_raw: Option<&[u8]>,
    policy: VerifyPolicy,
) -> Result<SignatureStatus, PackError> {
    match policy {
        VerifyPolicy::TrustPublicKey(pub_key) => {
            let raw =
                sig_raw.ok_or_else(|| PackError::SignatureInvalid("缺少 manifest.sig".into()))?;
            let decoded = decode_signature_bytes(raw)?;
            verify_manifest_signature(&pub_key, manifest_raw, &decoded)?;
            Ok(SignatureStatus::VerifiedCustomKey)
        }
        VerifyPolicy::RequireOfficial => {
            let pub_key = OFFICIAL_PUBLIC_KEY
                .ok_or_else(|| PackError::SignatureInvalid("当前构建未内置官方公钥".into()))?;
            let raw =
                sig_raw.ok_or_else(|| PackError::SignatureInvalid("缺少 manifest.sig".into()))?;
            let decoded = decode_signature_bytes(raw)?;
            verify_manifest_signature(&pub_key, manifest_raw, &decoded)?;
            Ok(SignatureStatus::VerifiedOfficial)
        }
        VerifyPolicy::AllowUnsignedCustom => {
            if let Some(raw) = sig_raw {
                if let Some(pub_key) = OFFICIAL_PUBLIC_KEY {
                    let decoded = decode_signature_bytes(raw)?;
                    verify_manifest_signature(&pub_key, manifest_raw, &decoded)?;
                    return Ok(SignatureStatus::VerifiedOfficial);
                }
                // 尚未内置官方公钥时仅校验签名格式合法性。
                let _ = decode_signature_bytes(raw)?;
                return Ok(SignatureStatus::Skipped);
            }
            if manifest.tier == PackTier::Custom || OFFICIAL_PUBLIC_KEY.is_none() {
                Ok(SignatureStatus::UnsignedAllowed)
            } else {
                Err(PackError::SignatureInvalid(format!(
                    "{} 层资产包缺少官方签名 manifest.sig",
                    manifest.tier.as_str()
                )))
            }
        }
        VerifyPolicy::AllowUnsignedAny => {
            if let Some(raw) = sig_raw {
                if let Some(pub_key) = OFFICIAL_PUBLIC_KEY {
                    let decoded = decode_signature_bytes(raw)?;
                    verify_manifest_signature(&pub_key, manifest_raw, &decoded)?;
                    return Ok(SignatureStatus::VerifiedOfficial);
                }
                let _ = decode_signature_bytes(raw)?;
                return Ok(SignatureStatus::Skipped);
            }
            Ok(SignatureStatus::UnsignedAllowed)
        }
    }
}

struct PendingEntry {
    meta: PackEntryMeta,
    bytes: Vec<u8>,
    compress: bool,
}

/// 标准 ZIP 资产包构建器（供 Rust 单测与工具链生成 `.rkpack` / `.rmpack` / `.rgpack`）。
pub struct PackBuilder {
    kind: PackKind,
    pack_id: String,
    tier: PackTier,
    pack_version: String,
    min_engine_abi: EngineAbiRequirements,
    generated_at: String,
    content_license_notice: String,
    metadata: BTreeMap<String, serde_json::Value>,
    entries: Vec<PendingEntry>,
}

impl PackBuilder {
    pub fn new(kind: PackKind, pack_id: impl Into<String>) -> Self {
        let min_engine_abi = match kind {
            PackKind::Knowledge => EngineAbiRequirements::knowledge_default(),
            PackKind::Model => EngineAbiRequirements::model_default(),
            PackKind::Guide => EngineAbiRequirements::guide_default(),
        };
        Self {
            kind,
            pack_id: pack_id.into(),
            tier: PackTier::Custom,
            pack_version: "0.1.0".into(),
            min_engine_abi,
            generated_at: "1970-01-01T00:00:00Z".into(),
            content_license_notice: String::new(),
            metadata: BTreeMap::new(),
            entries: Vec::new(),
        }
    }

    pub fn tier(mut self, tier: PackTier) -> Self {
        self.tier = tier;
        self
    }

    pub fn pack_version(mut self, version: impl Into<String>) -> Self {
        self.pack_version = version.into();
        self
    }

    pub fn min_engine_abi(mut self, abi: EngineAbiRequirements) -> Self {
        self.min_engine_abi = abi;
        self
    }

    pub fn generated_at(mut self, ts: impl Into<String>) -> Self {
        self.generated_at = ts.into();
        self
    }

    pub fn license_notice(mut self, notice: impl Into<String>) -> Self {
        self.content_license_notice = notice.into();
        self
    }

    pub fn metadata(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    /// 添加一个段载荷（自动计算原始长度与 SHA-256 摘要）。
    pub fn add_entry(
        mut self,
        name: impl Into<String>,
        path: impl Into<String>,
        format: EntryFormat,
        bytes: Vec<u8>,
        compress: bool,
        required: bool,
    ) -> Self {
        let sha256 = sha256_hex(&bytes);
        let raw_len = bytes.len() as u64;
        self.entries.push(PendingEntry {
            meta: PackEntryMeta {
                name: name.into(),
                path: path.into(),
                raw_len,
                sha256,
                format,
                required,
            },
            bytes,
            compress,
        });
        self
    }

    /// 构建标准 ZIP 字节流；传入 32 字节 Ed25519 私钥种子时同步写入根部 `manifest.sig`。
    pub fn finish(self, signing_seed: Option<&[u8; 32]>) -> Result<Vec<u8>, PackError> {
        let mut section_digests = BTreeMap::new();
        let mut entry_metas = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            section_digests.insert(entry.meta.name.clone(), entry.meta.sha256.clone());
            entry_metas.push(entry.meta.clone());
        }
        let manifest = PackManifest {
            schema: MANIFEST_SCHEMA.into(),
            kind: self.kind,
            pack_id: self.pack_id,
            tier: self.tier,
            pack_version: self.pack_version,
            min_engine_abi: self.min_engine_abi,
            generated_at: self.generated_at,
            content_license_notice: self.content_license_notice,
            section_digests,
            entries: entry_metas,
            metadata: self.metadata,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| PackError::ManifestParse(e.to_string()))?;

        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            let deflated =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            writer
                .start_file(MANIFEST_FILE_NAME, stored)
                .map_err(|e| PackError::Zip(e.to_string()))?;
            writer.write_all(&manifest_bytes)?;

            if let Some(seed) = signing_seed {
                let sig = sign_manifest_bytes(seed, &manifest_bytes);
                writer
                    .start_file(SIGNATURE_FILE_NAME, stored)
                    .map_err(|e| PackError::Zip(e.to_string()))?;
                writer.write_all(&sig)?;
            }

            for entry in &self.entries {
                let opts = if entry.compress { deflated } else { stored };
                writer
                    .start_file(&entry.meta.path, opts)
                    .map_err(|e| PackError::Zip(e.to_string()))?;
                writer.write_all(&entry.bytes)?;
            }

            writer.finish().map_err(|e| PackError::Zip(e.to_string()))?;
        }
        Ok(cursor.into_inner())
    }
}
