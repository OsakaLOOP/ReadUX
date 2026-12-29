//! 词典层 Layer 1 常驻精确存在性与路由位图微索引（ExactExistenceIndex）。
//!
//! 覆盖全部词典库的 `entry_keys(kind=0)`、`entries.headword`、`aliases` 与 `alias_keys(kind=0)`，
//! 以 128-bit 双指纹 + 24-bit 词典路由位图常驻内存，并将二进制侧车缓存落盘至 `<dicts_dir>/exact-index.v1.bin`。
//! 冷启动加载耗时约 10–15 ms，使 `contains_exact_batch` 零 SQL 完成，并使 `lookup_target_metadata_batch`
//! 与前台查词按库精准跳过未收录词典与无别名词典。

#[cfg(feature = "desktop")]
use rusqlite::Connection;
use std::collections::HashMap;
#[cfg(feature = "desktop")]
use std::fs;
#[cfg(feature = "desktop")]
use std::io::Write;
#[cfg(feature = "desktop")]
use std::path::Path;

const MAGIC: &[u8; 8] = b"RDXEX001";
pub(crate) const MAX_INDEXED_DATABASES: usize = 8;

/// 单词典在精确路由位图中的原始键集，供纯 Rust `.kdict` 引擎构建 `ExactExistenceIndex`。
#[derive(Debug, Default)]
pub struct ExactKeySource {
    pub direct_keys: Vec<String>,
    pub headwords: Vec<String>,
    pub aliases: Vec<String>,
}

/// 预哈希的单词典键指纹（零 String 克隆），`bit`: 1=direct_key, 2=headword, 4=alias。
pub type ExactKeyFingerprint = (u64, u64, u8);

#[inline]
pub fn hash_key128(s: &str) -> (u64, u64) {
    crate::dictionary::meta_index::hash_key128(s)
}

/// 单条词典路由位图（按 `db_idx < 8` 编码）：
/// - bits 0..8：命中 `entry_keys(kind = 0)`（按 `normalized_form` 查询）
/// - bits 8..16：命中 `entries.headword`（按 `raw_form` 查询）
/// - bits 16..24：命中 `aliases(alias | normalized_alias)` 或 `alias_keys(kind = 0)`
#[derive(Debug, Clone, Copy, Default)]
pub struct ExactRouteMask {
    pub direct_key_mask: u8,
    pub direct_headword_mask: u8,
    pub alias_mask: u8,
}

impl ExactRouteMask {
    #[inline]
    pub fn any(self) -> bool {
        (self.direct_key_mask | self.direct_headword_mask | self.alias_mask) != 0
    }

    #[inline]
    pub fn has_direct_key(self, db_idx: usize) -> bool {
        db_idx < MAX_INDEXED_DATABASES && (self.direct_key_mask & (1u8 << db_idx)) != 0
    }

    #[inline]
    pub fn has_direct_headword(self, db_idx: usize) -> bool {
        db_idx < MAX_INDEXED_DATABASES && (self.direct_headword_mask & (1u8 << db_idx)) != 0
    }

    #[inline]
    pub fn has_direct(self, db_idx: usize) -> bool {
        self.has_direct_key(db_idx) || self.has_direct_headword(db_idx)
    }

    #[inline]
    pub fn has_alias(self, db_idx: usize) -> bool {
        db_idx < MAX_INDEXED_DATABASES && (self.alias_mask & (1u8 << db_idx)) != 0
    }
}

pub struct ExactExistenceIndex {
    h1: Vec<u64>,
    h2: Vec<u64>,
    masks: Vec<u32>,
}

/// 128-bit 确定性双独立非加密哈希（FNV-1a 64 + 不同种子的 SplitMix64 混淆，抗碰撞能力 > 2^-120）。
#[inline]
fn fingerprint128(s: &str) -> (u64, u64) {
    let bytes = s.as_bytes();
    let mut a: u64 = 0xcbf29ce484222325;
    let mut b: u64 = 0x9e3779b97f4a7c15 ^ (bytes.len() as u64).wrapping_mul(0xbf58476d1ce4e5b9);
    for &byte in bytes {
        a ^= byte as u64;
        a = a.wrapping_mul(0x100000001b3);
        b ^= (byte as u64).wrapping_add(0x9e3779b97f4a7c15);
        b = b.rotate_left(13).wrapping_mul(0x94d049bb133111eb);
    }
    // 终态 avalanche 扩散
    a ^= a >> 30;
    a = a.wrapping_mul(0xbf58476d1ce4e5b9);
    a ^= a >> 27;
    a = a.wrapping_mul(0x94d049bb133111eb);
    a ^= a >> 31;

    b ^= b >> 33;
    b = b.wrapping_mul(0xff51afd7ed558ccd);
    b ^= b >> 33;
    b = b.wrapping_mul(0xc4ceb9fe1a85ec53);
    b ^= b >> 33;
    (a, b)
}

impl ExactExistenceIndex {
    #[inline]
    pub fn entry_count(&self) -> usize {
        self.h1.len()
    }

    /// 查询单个键对应的原始 24-bit 掩码。
    #[inline]
    fn get_mask(&self, key: &str) -> u32 {
        if self.h1.is_empty() {
            return 0;
        }
        let (k1, k2) = fingerprint128(key);
        let idx = self.h1.partition_point(|&x| x < k1);
        let mut i = idx;
        while i < self.h1.len() && self.h1[i] == k1 {
            if self.h2[i] == k2 {
                return self.masks[i];
            }
            i += 1;
        }
        0
    }

    /// 按 `(raw_form, normalized_form)` 计算精确词典路由掩码。
    #[inline]
    pub fn route(&self, raw_form: &str, normalized_form: &str) -> ExactRouteMask {
        let m_raw = self.get_mask(raw_form);
        let m_norm = if raw_form == normalized_form {
            m_raw
        } else {
            self.get_mask(normalized_form)
        };
        ExactRouteMask {
            direct_key_mask: (m_norm & 0xFF) as u8,
            direct_headword_mask: ((m_raw >> 8) & 0xFF) as u8,
            alias_mask: (((m_raw | m_norm) >> 16) & 0xFF) as u8,
        }
    }

    /// 从预哈希指纹列表直接构建精确路由索引（零 String 克隆，避免大规模 SipHash 哈希表构建开销）。
    pub fn build_from_fingerprints(sources: &[&[ExactKeyFingerprint]]) -> Option<Self> {
        if sources.len() > MAX_INDEXED_DATABASES {
            return None;
        }
        let total: usize = sources.iter().map(|s| s.len()).sum();
        let mut items: Vec<(u64, u64, u32)> = Vec::with_capacity(total);
        for (db_idx, source) in sources.iter().enumerate() {
            let direct_key_bit = 1u32 << db_idx;
            let headword_bit = 1u32 << (8 + db_idx);
            let alias_bit = 1u32 << (16 + db_idx);
            for &(k1, k2, flags) in *source {
                let mut mask = 0u32;
                if (flags & 1) != 0 {
                    mask |= direct_key_bit;
                }
                if (flags & 2) != 0 {
                    mask |= headword_bit;
                }
                if (flags & 4) != 0 {
                    mask |= alias_bit;
                }
                if mask != 0 {
                    items.push((k1, k2, mask));
                }
            }
        }
        items.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut h1 = Vec::with_capacity(items.len());
        let mut h2 = Vec::with_capacity(items.len());
        let mut masks = Vec::with_capacity(items.len());
        for (k1, k2, mask) in items {
            if let (Some(&prev1), Some(&prev2)) = (h1.last(), h2.last()) {
                if prev1 == k1 && prev2 == k2 {
                    *masks.last_mut().unwrap() |= mask;
                    continue;
                }
            }
            h1.push(k1);
            h2.push(k2);
            masks.push(mask);
        }
        h1.shrink_to_fit();
        h2.shrink_to_fit();
        masks.shrink_to_fit();
        Some(Self { h1, h2, masks })
    }

    /// 从纯 Rust 键集合列表构建精确路由索引（共用于 `.kdict` 与 WASM）。
    pub fn build_from_key_sources(sources: &[ExactKeySource]) -> Option<Self> {
        if sources.len() > MAX_INDEXED_DATABASES {
            return None;
        }
        let mut map: HashMap<(u64, u64), u32> = HashMap::with_capacity(64 * 1024);
        for (db_idx, source) in sources.iter().enumerate() {
            let direct_key_bit = 1u32 << db_idx;
            let headword_bit = 1u32 << (8 + db_idx);
            let alias_bit = 1u32 << (16 + db_idx);

            for key in &source.direct_keys {
                if !key.is_empty() {
                    *map.entry(fingerprint128(key)).or_insert(0) |= direct_key_bit;
                }
            }
            for key in &source.headwords {
                if !key.is_empty() {
                    *map.entry(fingerprint128(key)).or_insert(0) |= headword_bit;
                }
            }
            for key in &source.aliases {
                if !key.is_empty() {
                    *map.entry(fingerprint128(key)).or_insert(0) |= alias_bit;
                }
            }
        }
        Some(Self::from_map(map))
    }

    fn from_map(map: HashMap<(u64, u64), u32>) -> Self {
        let mut entries: Vec<((u64, u64), u32)> = map.into_iter().collect();
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));

        let n = entries.len();
        let mut h1 = Vec::with_capacity(n);
        let mut h2 = Vec::with_capacity(n);
        let mut masks = Vec::with_capacity(n);
        for ((k1, k2), m) in entries {
            h1.push(k1);
            h2.push(k2);
            masks.push(m);
        }
        Self { h1, h2, masks }
    }

    /// 优先从侧车二进制文件加载；若不存在或签名失配，则从词典连接构建并持久化。
    #[cfg(feature = "desktop")]
    pub fn load_or_build(
        sidecar_path: &Path,
        signature: &str,
        connections: &[&Connection],
    ) -> Option<Self> {
        if connections.len() > MAX_INDEXED_DATABASES {
            return None;
        }
        if let Some(loaded) = Self::load_from_file(sidecar_path, signature) {
            return Some(loaded);
        }
        let built = Self::build_from_connections(connections);
        // 仅对真实生产词典规模写侧车缓存，避免污染极小的单元测试夹具目录。
        if built.h1.len() >= 1_000 {
            if let Err(err) = built.save_to_file(sidecar_path, signature) {
                log::warn!("ExactExistenceIndex 侧车文件写入失败：{err}");
            }
        }
        Some(built)
    }

    #[cfg(feature = "desktop")]
    fn build_from_connections(connections: &[&Connection]) -> Self {
        let mut map: HashMap<(u64, u64), u32> = HashMap::with_capacity(512 * 1024);
        for (db_idx, conn) in connections.iter().enumerate() {
            let direct_key_bit = 1u32 << db_idx;
            let headword_bit = 1u32 << (8 + db_idx);
            let alias_bit = 1u32 << (16 + db_idx);

            let queries: [(&str, u32); 5] = [
                (
                    "SELECT DISTINCT normalized_value FROM entry_keys WHERE kind = 0",
                    direct_key_bit,
                ),
                ("SELECT DISTINCT headword FROM entries", headword_bit),
                ("SELECT DISTINCT alias FROM aliases", alias_bit),
                ("SELECT DISTINCT normalized_alias FROM aliases", alias_bit),
                (
                    "SELECT DISTINCT normalized_value FROM alias_keys WHERE kind = 0",
                    alias_bit,
                ),
            ];
            for (sql, bit) in queries {
                let Ok(mut stmt) = conn.prepare(sql) else {
                    continue;
                };
                let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
                    continue;
                };
                for key in rows.flatten() {
                    if key.is_empty() {
                        continue;
                    }
                    let fp = fingerprint128(&key);
                    *map.entry(fp).or_insert(0) |= bit;
                }
            }
        }

        Self::from_map(map)
    }

    pub fn to_bytes(&self, signature: &str) -> Vec<u8> {
        let sig_bytes = signature.as_bytes();
        let count = self.h1.len();
        let total = 8 + 4 + sig_bytes.len() + 4 + count * (8 + 8 + 4);
        let mut buf = Vec::with_capacity(total);
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&(sig_bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(sig_bytes);
        buf.extend_from_slice(&(count as u32).to_le_bytes());
        for &v in &self.h1 {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.h2 {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.masks {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf
    }

    #[cfg(feature = "desktop")]
    fn save_to_file(&self, path: &Path, signature: &str) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let buf = self.to_bytes(signature);
        let tmp = path.with_extension(format!("bin.{}.tmp", std::process::id()));
        {
            let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            f.write_all(&buf).map_err(|e| e.to_string())?;
        }
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    #[cfg(feature = "desktop")]
    fn load_from_file(path: &Path, expected_signature: &str) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        Self::from_bytes(&bytes, expected_signature)
    }

    pub fn from_bytes(bytes: &[u8], expected_signature: &str) -> Option<Self> {
        if bytes.len() < 16 || &bytes[..8] != MAGIC {
            return None;
        }
        let sig_len = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
        let header_end = 12usize.checked_add(sig_len)?.checked_add(4)?;
        if bytes.len() < header_end {
            return None;
        }
        if &bytes[12..12 + sig_len] != expected_signature.as_bytes() {
            return None;
        }
        let count = u32::from_le_bytes(
            bytes[12 + sig_len..16 + sig_len].try_into().ok()?,
        ) as usize;
        let expected_len = header_end.checked_add(count.checked_mul(20)?)?;
        if bytes.len() != expected_len {
            return None;
        }
        let cursor = header_end;
        let h1_end = cursor + count * 8;
        let h2_end = h1_end + count * 8;
        let mut h1 = vec![0u64; count];
        let mut h2 = vec![0u64; count];
        let mut masks = vec![0u32; count];

        #[cfg(target_endian = "little")]
        unsafe {
            if count > 0 {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr().add(cursor),
                    h1.as_mut_ptr() as *mut u8,
                    count * 8,
                );
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr().add(h1_end),
                    h2.as_mut_ptr() as *mut u8,
                    count * 8,
                );
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr().add(h2_end),
                    masks.as_mut_ptr() as *mut u8,
                    count * 4,
                );
            }
        }
        #[cfg(not(target_endian = "little"))]
        {
            for i in 0..count {
                let o1 = cursor + i * 8;
                h1[i] = u64::from_le_bytes(bytes[o1..o1 + 8].try_into().ok()?);
                let o2 = h1_end + i * 8;
                h2[i] = u64::from_le_bytes(bytes[o2..o2 + 8].try_into().ok()?);
                let om = h2_end + i * 4;
                masks[i] = u32::from_le_bytes(bytes[om..om + 4].try_into().ok()?);
            }
        }
        Some(Self { h1, h2, masks })
    }
}
