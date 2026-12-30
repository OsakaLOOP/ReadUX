//! 单本词典只读元数据索引（`DictMetaIndex` / `<name>.kmeta.bin`）。
//!
//! 同时承担：
//! 1. Stage 2 查词目标合并判定：`Check(form, reading) -> (has_any_hint, has_lexical)`；
//! 2. Stage 3 前台点词路由：`route(raw_form, norm_form) -> DictRouteFlags`。
//!
//! 二进制格式（魔数 `RDXKMT01`，小端紧凑布局，无结构体填充与字符串堆分配）：
//! - Header:
//!   - `magic: [u8; 8] = b"RDXKMT01"`
//!   - `format_version: u32 = 1`
//!   - `meta_schema_version: u32 = 1`
//!   - `bundle_id_len: u32` + `bundle_id: [u8; bundle_id_len]`
//!   - `key_count: u32`
//!   - `slot_count: u32`
//! - 区域 1（排序键桶表，按 `(h1, h2)` 升序，每键 23 字节）：
//!   - `h1: [u64; key_count]`
//!   - `h2: [u64; key_count]`
//!   - `key_route: [u8; key_count]`
//!   - `slot_start: [u32; key_count]`
//!   - `slot_count: [u16; key_count]`
//! - 区域 2（定长槽位表，SoA，每槽 17 字节）：
//!   - `slot_flags: [u8; slot_count]`
//!   - `slot_aux_fp: [u64; slot_count]`
//!   - `slot_reading_lookup_fp: [u64; slot_count]`

use crate::dictionary::{
    kdict::MountedKdict,
    lookup_state,
    model::DictionaryLookupTiming,
    presentation,
    target_source::{
        is_kana_query, is_substantive, normalize_form, presentations_to_dict_entries,
        target_meta_from_dict_entry,
    },
};
use flate2::read::ZlibDecoder;
#[cfg(feature = "desktop")]
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet};
#[cfg(feature = "desktop")]
use std::fs;
use std::io::Read;
#[cfg(feature = "desktop")]
use std::io::Write;
#[cfg(feature = "desktop")]
use std::path::Path;
use std::sync::Arc;

pub const KMETA_MAGIC: &[u8; 8] = b"RDXKMT01";
pub const KMETA_FORMAT_VERSION: u32 = 1;
pub const KMETA_SCHEMA_VERSION: u32 = 2;

// `key_route` 位定义（Stage 3 跳库路由）
pub const ROUTE_DIRECT_KEY: u8 = 1 << 0;
pub const ROUTE_DIRECT_HEADWORD: u8 = 1 << 1;
pub const ROUTE_ALIAS: u8 = 1 << 2;

// `slot_flags` 位定义（Stage 2 合并判定）
pub const SLOT_LEXICAL: u8 = 1 << 0;
pub const SLOT_EXPLICIT_ALIAS: u8 = 1 << 1;
pub const SLOT_VIA_RAW: u8 = 1 << 2;
pub const SLOT_VIA_NORM: u8 = 1 << 3;
const SLOT_CHANNEL_MASK: u8 = SLOT_VIA_RAW | SLOT_VIA_NORM;

/// 128-bit 确定性双独立非加密哈希（FNV-1a 64 + SplitMix64 终态扩散）。
#[inline]
pub fn hash_key128(s: &str) -> (u64, u64) {
    let bytes = s.as_bytes();
    let mut a: u64 = 0xcbf29ce484222325;
    let mut b: u64 = 0x9e3779b97f4a7c15 ^ (bytes.len() as u64).wrapping_mul(0xbf58476d1ce4e5b9);
    for &byte in bytes {
        a ^= byte as u64;
        a = a.wrapping_mul(0x100000001b3);
        b ^= (byte as u64).wrapping_add(0x9e3779b97f4a7c15);
        b = b.rotate_left(13).wrapping_mul(0x94d049bb133111eb);
    }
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

/// 生成非零 64-bit 指纹，`0` 保留给“缺失 / 通配读音”。
#[inline]
pub fn fp64_nz(s: &str) -> u64 {
    let h = hash_key128(s).0;
    if h == 0 {
        1
    } else {
        h
    }
}

/// 单本词典针对 `(raw_form, norm_form)` 的路由位。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DictRouteFlags {
    pub has_direct_key: bool,
    pub has_direct_headword: bool,
    pub has_alias: bool,
}

impl DictRouteFlags {
    #[inline]
    pub fn has_direct(self) -> bool {
        self.has_direct_key || self.has_direct_headword
    }

    #[inline]
    pub fn any(self) -> bool {
        self.has_direct_key || self.has_direct_headword || self.has_alias
    }
}

/// 单个待归并槽位（用于构建期去重、通道合并与支配裁剪）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawSlot {
    flags: u8,
    aux_fp: u64,
    reading_lookup_fp: u64,
}

/// 预计算的单个查询词指纹集合，供跨多本词典共享避免重复规范化与哈希。
pub struct PreparedFormCheck {
    raw_h1: u64,
    raw_h2: u64,
    norm_h1: u64,
    norm_h2: u64,
    same_raw_norm: bool,
    target_form_fp: u64,
    alias_reading_fp: Option<u64>,
    requested_reading_fp: Option<u64>,
}

impl PreparedFormCheck {
    pub fn new(form: &str, reading: Option<&str>) -> Self {
        let norm = normalize_form(form);
        let (raw_h1, raw_h2) = hash_key128(form);
        let same_raw_norm = form == norm;
        let (norm_h1, norm_h2) = if same_raw_norm {
            (raw_h1, raw_h2)
        } else {
            hash_key128(&norm)
        };
        let target_form_fp = fp64_nz(&lookup_state::normalize_form_identity(form));
        let clean_reading = reading.filter(|v| !v.is_empty() && *v != "*");
        let alias_reading_fp = clean_reading
            .or_else(|| is_kana_query(form).then_some(form))
            .map(|v| fp64_nz(&lookup_state::normalize_reading_identity(v)));
        let requested_reading_fp =
            clean_reading.map(|v| fp64_nz(&lookup_state::normalize_reading_identity(v)));
        Self {
            raw_h1,
            raw_h2,
            norm_h1,
            norm_h2,
            same_raw_norm,
            target_form_fp,
            alias_reading_fp,
            requested_reading_fp,
        }
    }
}

/// 单本词典只读元数据索引。
pub struct DictMetaIndex {
    pub bundle_id: String,
    h1: Vec<u64>,
    h2: Vec<u64>,
    key_route: Vec<u8>,
    slot_start: Vec<u32>,
    slot_count: Vec<u16>,
    slot_flags: Vec<u8>,
    slot_aux_fp: Vec<u64>,
    slot_reading_lookup_fp: Vec<u64>,
}

/// 单词典内单条词条解析后的可复用元信息（用于构建期避免重复解码定义块）。
#[derive(Debug, Clone)]
struct EntryMetaCompact {
    lexical: bool,
    match_form_fps: Vec<u64>,
    reading_lookup_fp: u64,
    reading_identity_fp: u64,
}

/// 增量式元数据索引构建器（按 `(h1, h2)` 聚合路由位与槽位）。
pub struct DictMetaBuilder {
    bundle_id: String,
    keys: HashMap<(u64, u64), (u8, Vec<RawSlot>)>,
}

impl DictMetaBuilder {
    pub fn new(bundle_id: impl Into<String>) -> Self {
        Self {
            bundle_id: bundle_id.into(),
            keys: HashMap::with_capacity(64 * 1024),
        }
    }

    pub fn with_capacity(bundle_id: impl Into<String>, expected_keys: usize) -> Self {
        Self {
            bundle_id: bundle_id.into(),
            keys: HashMap::with_capacity(expected_keys),
        }
    }

    #[inline]
    pub fn add_route_key(&mut self, key: &str, route_bit: u8) {
        if key.is_empty() {
            return;
        }
        let fp = hash_key128(key);
        self.keys
            .entry(fp)
            .or_insert_with(|| (0, Vec::new()))
            .0 |= route_bit;
    }

    #[inline]
    fn add_entry_meta_slots(&mut self, key: &str, route_bit: u8, channel_bit: u8, is_alias: bool, metas: &[EntryMetaCompact]) {
        if key.is_empty() {
            return;
        }
        let fp = hash_key128(key);
        let entry = self.keys.entry(fp).or_insert_with(|| (0, Vec::new()));
        entry.0 |= route_bit;
        for m in metas {
            let mut base_flags = channel_bit;
            if m.lexical {
                base_flags |= SLOT_LEXICAL;
            }
            if is_alias {
                base_flags |= SLOT_EXPLICIT_ALIAS;
                entry.1.push(RawSlot {
                    flags: base_flags,
                    aux_fp: m.reading_identity_fp,
                    reading_lookup_fp: m.reading_lookup_fp,
                });
            } else {
                for &form_fp in &m.match_form_fps {
                    entry.1.push(RawSlot {
                        flags: base_flags,
                        aux_fp: form_fp,
                        reading_lookup_fp: m.reading_lookup_fp,
                    });
                }
            }
        }
    }

    /// 执行同键去重、通道合并、支配裁剪并产出紧凑只读 `DictMetaIndex`。
    pub fn finish(self) -> Result<DictMetaIndex, String> {
        let mut items: Vec<((u64, u64), u8, Vec<RawSlot>)> = self
            .keys
            .into_iter()
            .map(|(fp, (route, slots))| (fp, route, slots))
            .collect();
        items.sort_unstable_by(|a, b| a.0.cmp(&b.0));

        let key_count = items.len();
        let mut h1 = Vec::with_capacity(key_count);
        let mut h2 = Vec::with_capacity(key_count);
        let mut key_route = Vec::with_capacity(key_count);
        let mut slot_start = Vec::with_capacity(key_count);
        let mut slot_count = Vec::with_capacity(key_count);

        let mut slot_flags = Vec::new();
        let mut slot_aux_fp = Vec::new();
        let mut slot_reading_lookup_fp = Vec::new();

        for ((k1, k2), route, mut slots) in items {
            prune_and_merge_slots(&mut slots);
            let start = u32::try_from(slot_flags.len())
                .map_err(|_| "DictMetaIndex 槽位总数超出 u32 上限")?;
            let count = u16::try_from(slots.len())
                .map_err(|_| format!("DictMetaIndex 单键槽位数超出 u16 上限：{}", slots.len()))?;
            h1.push(k1);
            h2.push(k2);
            key_route.push(route);
            slot_start.push(start);
            slot_count.push(count);
            for s in slots {
                slot_flags.push(s.flags);
                slot_aux_fp.push(s.aux_fp);
                slot_reading_lookup_fp.push(s.reading_lookup_fp);
            }
        }

        h1.shrink_to_fit();
        h2.shrink_to_fit();
        key_route.shrink_to_fit();
        slot_start.shrink_to_fit();
        slot_count.shrink_to_fit();
        slot_flags.shrink_to_fit();
        slot_aux_fp.shrink_to_fit();
        slot_reading_lookup_fp.shrink_to_fit();

        Ok(DictMetaIndex {
            bundle_id: self.bundle_id,
            h1,
            h2,
            key_route,
            slot_start,
            slot_count,
            slot_flags,
            slot_aux_fp,
            slot_reading_lookup_fp,
        })
    }
}

/// 同键槽位合并与无损支配裁剪：
/// 1. 相同 `(is_lexical, is_explicit_alias, aux_fp, reading_lookup_fp)` 归并通道位；
/// 2. 若槽位 A 与 B 同 `is_explicit_alias` 且同 `aux_fp`，A 的通道覆盖 B、读音覆盖 B（同值或 A=0 通配）且 `(A.lexical || !B.lexical)`，移除 B。
fn prune_and_merge_slots(slots: &mut Vec<RawSlot>) {
    if slots.len() <= 1 {
        return;
    }
    // 排序后先按非通道字段归并，使相同项紧邻。
    slots.sort_unstable_by_key(|s| {
        let non_ch = s.flags & !SLOT_CHANNEL_MASK;
        (
            (s.flags & SLOT_EXPLICIT_ALIAS) != 0,
            s.aux_fp,
            s.reading_lookup_fp,
            (non_ch & SLOT_LEXICAL) == 0, // lexical 排前
        )
    });

    // 第一遍：归并完全相同的 (lexical, is_alias, aux_fp, reading_lookup_fp) 通道位。
    let mut merged: Vec<RawSlot> = Vec::with_capacity(slots.len());
    for s in slots.drain(..) {
        if let Some(last) = merged.last_mut() {
            if (last.flags & !SLOT_CHANNEL_MASK) == (s.flags & !SLOT_CHANNEL_MASK)
                && last.aux_fp == s.aux_fp
                && last.reading_lookup_fp == s.reading_lookup_fp
            {
                last.flags |= s.flags & SLOT_CHANNEL_MASK;
                continue;
            }
        }
        merged.push(s);
    }

    // 第二遍：在相同 (is_alias, aux_fp) 分组内执行支配裁剪。
    // 大多数键仅有 1–4 个槽位；对极端多槽位键也限制为分组内 O(g^2)。
    let mut keep = vec![true; merged.len()];
    let mut g_start = 0usize;
    while g_start < merged.len() {
        let g_alias = merged[g_start].flags & SLOT_EXPLICIT_ALIAS;
        let g_aux = merged[g_start].aux_fp;
        let mut g_end = g_start + 1;
        while g_end < merged.len()
            && (merged[g_end].flags & SLOT_EXPLICIT_ALIAS) == g_alias
            && merged[g_end].aux_fp == g_aux
        {
            g_end += 1;
        }
        for i in g_start..g_end {
            if !keep[i] {
                continue;
            }
            let a = merged[i];
            let a_lex = (a.flags & SLOT_LEXICAL) != 0;
            let a_ch = a.flags & SLOT_CHANNEL_MASK;
            for j in g_start..g_end {
                if i == j || !keep[j] {
                    continue;
                }
                let b = merged[j];
                let b_lex = (b.flags & SLOT_LEXICAL) != 0;
                let b_ch = b.flags & SLOT_CHANNEL_MASK;
                let ch_covers = (a_ch & b_ch) == b_ch;
                let reading_covers = a.reading_lookup_fp == 0 || a.reading_lookup_fp == b.reading_lookup_fp;
                let lex_covers = a_lex || !b_lex;
                if ch_covers && reading_covers && lex_covers {
                    // 只有 A 严格优于 B，或索引 i < j 时移除 B（避免互删）。
                    let identical = a_ch == b_ch && a.reading_lookup_fp == b.reading_lookup_fp && a_lex == b_lex;
                    if !identical || i < j {
                        keep[j] = false;
                    }
                }
            }
        }
        g_start = g_end;
    }

    for (slot, kept) in merged.into_iter().zip(keep) {
        if kept {
            slots.push(slot);
        }
    }
}

fn entry_metas_from_presentations(
    dict_name: &str,
    entry_id: i64,
    indexed_headword: &str,
    structured_reading: Option<&str>,
    presentations: Vec<presentation::DictionaryPresentation>,
) -> Vec<EntryMetaCompact> {
    let mut out = Vec::with_capacity(presentations.len());
    for pres in presentations {
        let entries = presentations_to_dict_entries(
            dict_name,
            entry_id,
            indexed_headword,
            "",
            structured_reading,
            "exact_form",
            true,
            vec![pres],
        );
        for entry in entries {
            if !is_substantive(&entry) {
                continue;
            }
            let meta = target_meta_from_dict_entry(&entry, false);
            let mut match_form_fps: Vec<u64> = meta
                .normalized_match_forms
                .iter()
                .filter(|f| !f.is_empty())
                .map(|f| fp64_nz(f))
                .collect();
            match_form_fps.sort_unstable();
            match_form_fps.dedup();
            let reading_identity_fp = meta
                .normalized_reading_identity
                .as_deref()
                .map(fp64_nz)
                .unwrap_or(0);
            let reading_lookup_fp = reading_identity_fp;
            out.push(EntryMetaCompact {
                lexical: meta.lexical,
                match_form_fps,
                reading_lookup_fp,
                reading_identity_fp,
            });
        }
    }
    out
}

/// 合并同一词条在不同发生项下的元信息列表，避免空结果占用额外向量。
fn merge_metas(target: &mut Vec<EntryMetaCompact>, incoming: &[EntryMetaCompact]) {
    for m in incoming {
        if !target.iter().any(|existing| {
            existing.lexical == m.lexical
                && existing.reading_lookup_fp == m.reading_lookup_fp
                && existing.reading_identity_fp == m.reading_identity_fp
                && existing.match_form_fps == m.match_form_fps
        }) {
            target.push(m.clone());
        }
    }
}

impl DictMetaIndex {
    pub fn empty(bundle_id: impl Into<String>) -> Self {
        Self {
            bundle_id: bundle_id.into(),
            h1: Vec::new(),
            h2: Vec::new(),
            key_route: Vec::new(),
            slot_start: Vec::new(),
            slot_count: Vec::new(),
            slot_flags: Vec::new(),
            slot_aux_fp: Vec::new(),
            slot_reading_lookup_fp: Vec::new(),
        }
    }

    #[inline]
    pub fn key_count(&self) -> usize {
        self.h1.len()
    }

    #[inline]
    pub fn slot_count(&self) -> usize {
        self.slot_flags.len()
    }

    /// 估算内存占用字节数（仅统计主数组元素，不含 Vec 容量余量）。
    pub fn estimated_bytes(&self) -> usize {
        self.bundle_id.len() + self.h1.len() * 23 + self.slot_flags.len() * 17
    }

    #[inline]
    fn find_key(&self, k1: u64, k2: u64) -> Option<usize> {
        if self.h1.is_empty() {
            return None;
        }
        let mut i = self.h1.partition_point(|&x| x < k1);
        while i < self.h1.len() && self.h1[i] == k1 {
            if self.h2[i] == k2 {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Stage 3 路由判定。
    #[inline]
    pub fn route(&self, raw_form: &str, normalized_form: &str) -> DictRouteFlags {
        let (rh1, rh2) = hash_key128(raw_form);
        let m_raw = self.find_key(rh1, rh2).map_or(0, |i| self.key_route[i]);
        let m_norm = if raw_form == normalized_form {
            m_raw
        } else {
            let (nh1, nh2) = hash_key128(normalized_form);
            self.find_key(nh1, nh2).map_or(0, |i| self.key_route[i])
        };
        DictRouteFlags {
            has_direct_key: (m_norm & ROUTE_DIRECT_KEY) != 0,
            has_direct_headword: (m_raw & ROUTE_DIRECT_HEADWORD) != 0,
            has_alias: ((m_raw | m_norm) & ROUTE_ALIAS) != 0,
        }
    }

    #[inline]
    fn check_bucket_slots(
        &self,
        key_idx: usize,
        channel_bit: u8,
        prep: &PreparedFormCheck,
        has_any: &mut bool,
    ) -> bool {
        let start = self.slot_start[key_idx] as usize;
        let end = start + self.slot_count[key_idx] as usize;
        for s in start..end {
            let flags = self.slot_flags[s];
            if (flags & channel_bit) == 0 {
                continue;
            }
            let aux = self.slot_aux_fp[s];
            if (flags & SLOT_EXPLICIT_ALIAS) != 0 {
                if let Some(req) = prep.alias_reading_fp {
                    if aux != 0 && req != aux {
                        continue;
                    }
                }
            } else if aux != prep.target_form_fp {
                continue;
            }
            let r_fp = self.slot_reading_lookup_fp[s];
            if let Some(req) = prep.requested_reading_fp {
                if r_fp != 0 && req != r_fp {
                    continue;
                }
            }
            *has_any = true;
            if (flags & SLOT_LEXICAL) != 0 {
                return true;
            }
        }
        false
    }

    /// Stage 2 单本词典判定：返回 `(has_any_hint, has_lexical)`。
    #[inline]
    pub fn check_prepared(&self, prep: &PreparedFormCheck) -> (bool, bool) {
        let mut has_any = false;
        if prep.same_raw_norm {
            if let Some(idx) = self.find_key(prep.raw_h1, prep.raw_h2) {
                if self.check_bucket_slots(idx, SLOT_CHANNEL_MASK, prep, &mut has_any) {
                    return (true, true);
                }
            }
        } else {
            if let Some(idx) = self.find_key(prep.norm_h1, prep.norm_h2) {
                if self.check_bucket_slots(idx, SLOT_VIA_NORM, prep, &mut has_any) {
                    return (true, true);
                }
            }
            if let Some(idx) = self.find_key(prep.raw_h1, prep.raw_h2) {
                if self.check_bucket_slots(idx, SLOT_VIA_RAW, prep, &mut has_any) {
                    return (true, true);
                }
            }
        }
        (has_any, false)
    }

    #[inline]
    pub fn check_form(&self, form: &str, reading: Option<&str>) -> (bool, bool) {
        let prep = PreparedFormCheck::new(form, reading);
        self.check_prepared(&prep)
    }

    /// 序列化为 `RDXKMT01` 二进制字节流。
    pub fn to_bytes(&self) -> Vec<u8> {
        let bid = self.bundle_id.as_bytes();
        let kc = self.h1.len();
        let sc = self.slot_flags.len();
        let total = 8 + 4 + 4 + 4 + bid.len() + 4 + 4 + kc * 23 + sc * 17;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(KMETA_MAGIC);
        out.extend_from_slice(&KMETA_FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&KMETA_SCHEMA_VERSION.to_le_bytes());
        out.extend_from_slice(&(bid.len() as u32).to_le_bytes());
        out.extend_from_slice(bid);
        out.extend_from_slice(&(kc as u32).to_le_bytes());
        out.extend_from_slice(&(sc as u32).to_le_bytes());
        write_pod_slice(&mut out, &self.h1);
        write_pod_slice(&mut out, &self.h2);
        out.extend_from_slice(&self.key_route);
        write_pod_slice(&mut out, &self.slot_start);
        write_pod_slice(&mut out, &self.slot_count);
        out.extend_from_slice(&self.slot_flags);
        write_pod_slice(&mut out, &self.slot_aux_fp);
        write_pod_slice(&mut out, &self.slot_reading_lookup_fp);
        out
    }

    /// 从 `RDXKMT01` 二进制字节流反序列化（兼容可选 `expected_bundle_id` 校验）。
    pub fn from_bytes(bytes: &[u8], expected_bundle_id: Option<&str>) -> Result<Self, String> {
        if bytes.len() < 28 {
            return Err("kmeta 数据长度不足".into());
        }
        if &bytes[..8] != KMETA_MAGIC {
            return Err("kmeta 魔数不匹配".into());
        }
        let format_version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let schema_version = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        if format_version != KMETA_FORMAT_VERSION || schema_version != KMETA_SCHEMA_VERSION {
            return Err(format!(
                "kmeta 版本不兼容：format={format_version} schema={schema_version}"
            ));
        }
        let bid_len = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
        let bid_end = 20usize.checked_add(bid_len).ok_or("kmeta bundle_id 长度溢出")?;
        let counts_end = bid_end.checked_add(8).ok_or("kmeta 头部长度溢出")?;
        if bytes.len() < counts_end {
            return Err("kmeta 头部不完整".into());
        }
        let bundle_id = std::str::from_utf8(&bytes[20..bid_end])
            .map_err(|e| format!("kmeta bundle_id UTF-8 无效：{e}"))?
            .to_string();
        if let Some(expected) = expected_bundle_id {
            if bundle_id != expected {
                return Err(format!(
                    "kmeta bundle_id 不匹配：expected={expected} actual={bundle_id}"
                ));
            }
        }
        let kc = u32::from_le_bytes(bytes[bid_end..bid_end + 4].try_into().unwrap()) as usize;
        let sc = u32::from_le_bytes(bytes[bid_end + 4..counts_end].try_into().unwrap()) as usize;
        let expected_len = counts_end
            .checked_add(kc.checked_mul(23).ok_or("kmeta 键区长度溢出")?)
            .and_then(|v| v.checked_add(sc.checked_mul(17).ok_or("kmeta 槽位区长度溢出").ok()?))
            .ok_or("kmeta 总长度溢出")?;
        if bytes.len() != expected_len {
            return Err(format!(
                "kmeta 长度不一致：expected={expected_len} actual={}",
                bytes.len()
            ));
        }

        let mut cursor = counts_end;
        let h1: Vec<u64> = read_pod_vec(bytes, &mut cursor, kc);
        let h2: Vec<u64> = read_pod_vec(bytes, &mut cursor, kc);
        let key_route = bytes[cursor..cursor + kc].to_vec();
        cursor += kc;
        let slot_start: Vec<u32> = read_pod_vec(bytes, &mut cursor, kc);
        let slot_count: Vec<u16> = read_pod_vec(bytes, &mut cursor, kc);
        let slot_flags = bytes[cursor..cursor + sc].to_vec();
        cursor += sc;
        let slot_aux_fp: Vec<u64> = read_pod_vec(bytes, &mut cursor, sc);
        let slot_reading_lookup_fp: Vec<u64> = read_pod_vec(bytes, &mut cursor, sc);

        // 校验槽位切片不越界，防止损坏文件导致 panic。
        for i in 0..kc {
            let end = (slot_start[i] as usize)
                .checked_add(slot_count[i] as usize)
                .ok_or("kmeta 槽位区间溢出")?;
            if end > sc {
                return Err("kmeta 槽位区间越界".into());
            }
        }

        Ok(Self {
            bundle_id,
            h1,
            h2,
            key_route,
            slot_start,
            slot_count,
            slot_flags,
            slot_aux_fp,
            slot_reading_lookup_fp,
        })
    }

    #[cfg(feature = "desktop")]
    pub fn load_from_file(path: &Path, expected_bundle_id: Option<&str>) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("读取 kmeta 文件失败：{e}"))?;
        Self::from_bytes(&bytes, expected_bundle_id)
    }

    #[cfg(feature = "desktop")]
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = self.to_bytes();
        let tmp = path.with_extension(format!("bin.{}.tmp", std::process::id()));
        {
            let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            f.write_all(&bytes).map_err(|e| e.to_string())?;
            f.flush().map_err(|e| e.to_string())?;
        }
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// 从已挂载的 `.kdict` 与块读取回调流式按块构建 `DictMetaIndex`（调用 `present_for_meta`）。
    pub fn build_from_kdict_reader<F>(
        dict: &MountedKdict,
        mut read_compressed_block: F,
    ) -> Result<Self, String>
    where
        F: FnMut(u64, u32) -> Result<Vec<u8>, String>,
    {
        let entry_count = dict.entries.len();
        let mut entry_to_display_forms: Vec<Vec<String>> = vec![Vec::new(); entry_count];
        for kb in &dict.by_form_key.keys {
            let norm_key = dict.arena.get(kb.key);
            let start = kb.head as usize;
            let end = start + kb.count as usize;
            for key_ref in &dict.by_form_key.values[start..end] {
                let disp = dict.arena.get_opt(key_ref.display_form).unwrap_or(norm_key);
                let forms = &mut entry_to_display_forms[key_ref.entry_idx as usize];
                if !forms.iter().any(|f| f == disp) {
                    forms.push(disp.to_string());
                }
            }
        }
        for (idx, forms) in entry_to_display_forms.iter_mut().enumerate() {
            if forms.is_empty() {
                let primary = dict.arena.get(dict.entries[idx].primary_form);
                forms.push(primary.to_string());
            }
        }

        // 按 (block_id, entry_idx) 分组顺序解压定义块，每个块仅解压 1 次。
        let mut entries_by_block: HashMap<u32, Vec<usize>> = HashMap::new();
        for (idx, rec) in dict.entries.iter().enumerate() {
            entries_by_block.entry(rec.block_id).or_default().push(idx);
        }
        let mut block_ids: Vec<u32> = entries_by_block.keys().copied().collect();
        block_ids.sort_unstable();

        // 缓存 (entry_idx, display_form) -> Vec<EntryMetaCompact> 供直查与别名解析共享。
        let mut entry_form_metas: HashMap<(u32, String), Vec<EntryMetaCompact>> =
            HashMap::with_capacity(entry_count);
        let mut entry_primary_metas: Vec<Vec<EntryMetaCompact>> = vec![Vec::new(); entry_count];

        for block_id in block_ids {
            let Some(span) = dict.block_span(block_id) else {
                continue;
            };
            let compressed = read_compressed_block(span.file_offset, span.compressed_size)?;
            let mut decoder = ZlibDecoder::new(compressed.as_slice());
            let mut decoded = Vec::with_capacity(span.uncompressed_size as usize);
            decoder
                .read_to_end(&mut decoded)
                .map_err(|e| format!("解压定义块 {block_id} 失败：{e}"))?;
            if decoded.len() != span.uncompressed_size as usize {
                return Err(format!("定义块 {block_id} 解压长度不一致"));
            }
            for entry_idx in entries_by_block.remove(&block_id).unwrap_or_default() {
                let rec = &dict.entries[entry_idx];
                let start = rec.offset as usize;
                let Some(end) = start.checked_add(rec.length as usize) else {
                    continue;
                };
                let Some(slice) = decoded.get(start..end) else {
                    continue;
                };
                let Ok(definition) = std::str::from_utf8(slice) else {
                    continue;
                };
                let raw_headword = dict.arena.get(rec.headword);
                let primary_form = dict.arena.get(rec.primary_form);
                let structured_reading = dict.arena.get_opt(rec.primary_reading);
                let entry_id = (entry_idx as i64) + 1;

                // 提前为该词条计算所有涉及的 display_form（含 primary_form）。
                let mut forms_to_eval = entry_to_display_forms[entry_idx].clone();
                if !forms_to_eval.iter().any(|f| f == primary_form) {
                    forms_to_eval.push(primary_form.to_string());
                }
                for disp in forms_to_eval {
                    let pres_list = presentation::present_for_meta(
                        &dict.display_name,
                        &disp,
                        raw_headword,
                        structured_reading,
                        definition,
                    );
                    let metas = entry_metas_from_presentations(
                        &dict.display_name,
                        entry_id,
                        &disp,
                        structured_reading,
                        pres_list,
                    );
                    if disp == primary_form {
                        entry_primary_metas[entry_idx] = metas.clone();
                    }
                    if !metas.is_empty() {
                        entry_form_metas.insert((entry_idx as u32, disp), metas);
                    }
                }
            }
        }

        let estimated_keys = dict.by_form_key.keys.len()
            + dict.by_headword.keys.len()
            + dict.aliases.keys.len()
            + dict.aliases_norm.keys.len()
            + dict.alias_keys_norm.keys.len();
        let mut builder = DictMetaBuilder::with_capacity(dict.header.bundle_id.clone(), estimated_keys);

        // 1. direct_key (`by_form_key`, channel = VIA_NORM)
        for kb in &dict.by_form_key.keys {
            let norm_key = dict.arena.get(kb.key);
            if norm_key.is_empty() {
                continue;
            }
            builder.add_route_key(norm_key, ROUTE_DIRECT_KEY);
            let start = kb.head as usize;
            let end = start + kb.count as usize;
            for key_ref in &dict.by_form_key.values[start..end] {
                let disp = dict.arena.get_opt(key_ref.display_form).unwrap_or(norm_key);
                if let Some(metas) = entry_form_metas.get(&(key_ref.entry_idx, disp.to_string())) {
                    builder.add_entry_meta_slots(norm_key, ROUTE_DIRECT_KEY, SLOT_VIA_NORM, false, metas);
                }
            }
        }

        // 2. direct_headword (`by_headword`, channel = VIA_RAW)
        for kb in &dict.by_headword.keys {
            let hw = dict.arena.get(kb.key);
            if hw.is_empty() {
                continue;
            }
            builder.add_route_key(hw, ROUTE_DIRECT_HEADWORD);
            let start = kb.head as usize;
            let end = start + kb.count as usize;
            for &entry_idx in &dict.by_headword.values[start..end] {
                let metas = &entry_primary_metas[entry_idx as usize];
                if !metas.is_empty() {
                    builder.add_entry_meta_slots(hw, ROUTE_DIRECT_HEADWORD, SLOT_VIA_RAW, false, metas);
                }
            }
        }

        // 解析 alias target 的元数据（与 KdictEngine::resolve_exact_refs_in_dict 保持一致）。
        let mut target_metas_cache: HashMap<String, Vec<EntryMetaCompact>> = HashMap::new();
        let resolve_target = |target: &str, cache: &mut HashMap<String, Vec<EntryMetaCompact>>| -> Vec<EntryMetaCompact> {
            if let Some(hit) = cache.get(target) {
                return hit.clone();
            }
            let mut merged = Vec::new();
            let bracketed = target.contains('【') || target.contains('〖');
            let mut used_bracketed = false;
            if bracketed {
                let h = hash_key128(target).0;
                let idxs = dict.by_headword.get(&dict.arena, target, h);
                if !idxs.is_empty() {
                    used_bracketed = true;
                    for &entry_idx in idxs {
                        merge_metas(&mut merged, &entry_primary_metas[entry_idx as usize]);
                    }
                }
            }
            if !used_bracketed {
                let norm = normalize_form(target);
                let fh = hash_key128(&norm).0;
                let refs = dict.by_form_key.get(&dict.arena, &norm, fh);
                if !refs.is_empty() {
                    for key_ref in refs {
                        let disp = dict.arena.get_opt(key_ref.display_form).unwrap_or(&norm);
                        if let Some(metas) = entry_form_metas.get(&(key_ref.entry_idx, disp.to_string())) {
                            merge_metas(&mut merged, metas);
                        }
                    }
                } else {
                    let hh = hash_key128(target).0;
                    for &entry_idx in dict.by_headword.get(&dict.arena, target, hh) {
                        merge_metas(&mut merged, &entry_primary_metas[entry_idx as usize]);
                    }
                }
            }
            cache.insert(target.to_string(), merged.clone());
            merged
        };

        // 3. aliases (`VIA_RAW`), aliases_norm (`VIA_NORM`), alias_keys_norm (`VIA_NORM`)
        let alias_maps = [
            (&dict.aliases, SLOT_VIA_RAW),
            (&dict.aliases_norm, SLOT_VIA_NORM),
            (&dict.alias_keys_norm, SLOT_VIA_NORM),
        ];
        for (map, channel_bit) in alias_maps {
            for kb in &map.keys {
                let key = dict.arena.get(kb.key);
                if key.is_empty() {
                    continue;
                }
                builder.add_route_key(key, ROUTE_ALIAS);
                let start = kb.head as usize;
                let end = start + kb.count as usize;
                let mut seen_targets = HashSet::new();
                for &target_span in &map.values[start..end] {
                    let target = dict.arena.get(target_span);
                    if !seen_targets.insert(target) {
                        continue;
                    }
                    let metas = resolve_target(target, &mut target_metas_cache);
                    if !metas.is_empty() {
                        builder.add_entry_meta_slots(key, ROUTE_ALIAS, channel_bit, true, &metas);
                    }
                }
            }
        }

        let _ = DictionaryLookupTiming::default();
        builder.finish()
    }

    /// 从桌面端 SQLite `.db` 构建 `DictMetaIndex`（顺序扫表读取 `entry_previews` / `entries` / `entry_keys` / `aliases` / `alias_keys`）。
    #[cfg(feature = "desktop")]
    pub fn build_from_sqlite(db_path: &Path) -> Result<Self, String> {
        let conn = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("打开词典数据库失败（{}）：{e}", db_path.display()))?;
        Self::build_from_sqlite_conn(&conn)
    }

    #[cfg(feature = "desktop")]
    pub fn build_from_sqlite_conn(conn: &Connection) -> Result<Self, String> {
        let (bundle_id, dict_name): (String, String) = conn
            .query_row(
                "SELECT bundle_id, source_name FROM metadata WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| format!("读取词典 metadata 失败：{e}"))?;

        let mut builder = DictMetaBuilder::with_capacity(bundle_id, 128 * 1024);

        // 预加载每条 entry 的主读音（rank 最小）。
        let mut entry_readings: HashMap<i64, String> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT entry_id, COALESCE(display_value, normalized_value) FROM entry_keys WHERE kind = 1 ORDER BY entry_id, rank")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                entry_readings.entry(row.0).or_insert(row.1);
            }
        }

        // 预加载 entry_id -> (primary_headword, metas)。
        // 仅当 `entry_preview_meta.version` 与当前 `PREVIEW_SCHEMA_VERSION` 一致时复用 `entry_previews`，
        // 否则实时解压 `definition_blocks` 走最新适配器，避免旧版预览导致元数据陈旧。
        let preview_version_current = conn
            .query_row(
                "SELECT version FROM entry_preview_meta LIMIT 1",
                [],
                |row| row.get::<_, u32>(0),
            )
            .ok()
            == Some(crate::dictionary::bundle::PREVIEW_SCHEMA_VERSION);
        let mut entry_primary_hw: HashMap<i64, String> = HashMap::new();
        let mut entry_metas: HashMap<i64, Vec<EntryMetaCompact>> = HashMap::new();
        let mut missing_preview_ids: Vec<(i64, String, i64, usize, usize)> = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT e.id, e.headword, p.data, e.definition_block_id, e.definition_offset, e.definition_length \
                     FROM entries e LEFT JOIN entry_previews p ON p.entry_id = e.id ORDER BY e.id",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<Vec<u8>>>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, usize>(4)?,
                        row.get::<_, usize>(5)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                let (eid, hw, preview_bytes, block_id, offset, length) = row;
                entry_primary_hw.insert(eid, hw.clone());
                let fallback_r = entry_readings.get(&eid).map(String::as_str);
                if preview_version_current {
                    if let Some(bytes) = preview_bytes {
                        if let Some(metas) = parse_preview_metas(&bytes, &hw, fallback_r) {
                            if !metas.is_empty() {
                                entry_metas.insert(eid, metas);
                            }
                            continue;
                        }
                    }
                }
                missing_preview_ids.push((eid, hw, block_id, offset, length));
            }
        }

        if !missing_preview_ids.is_empty() {
            missing_preview_ids.sort_unstable_by_key(|x| (x.2, x.3));
            let mut block_stmt = conn
                .prepare_cached("SELECT uncompressed_size, data FROM definition_blocks WHERE id = ?1")
                .map_err(|e| e.to_string())?;
            let mut cur_block_id = -1i64;
            let mut cur_block = Vec::new();
            for (eid, hw, block_id, offset, length) in missing_preview_ids {
                if block_id != cur_block_id {
                    cur_block_id = block_id;
                    cur_block.clear();
                    if let Ok((expected, compressed)) = block_stmt.query_row([block_id], |r| {
                        Ok((r.get::<_, usize>(0)?, r.get::<_, Vec<u8>>(1)?))
                    }) {
                        let mut dec = ZlibDecoder::new(compressed.as_slice());
                        let mut decoded = Vec::with_capacity(expected);
                        if dec.read_to_end(&mut decoded).is_ok() && decoded.len() == expected {
                            cur_block = decoded;
                        }
                    }
                }
                let Some(end) = offset.checked_add(length) else {
                    continue;
                };
                let Some(slice) = cur_block.get(offset..end) else {
                    continue;
                };
                let Ok(def) = std::str::from_utf8(slice) else {
                    continue;
                };
                let r = entry_readings.get(&eid).map(String::as_str);
                let pres = presentation::present_for_meta(&dict_name, &hw, &hw, r, def);
                let metas = entry_metas_from_presentations(&dict_name, eid, &hw, r, pres);
                if !metas.is_empty() {
                    entry_metas.insert(eid, metas);
                }
            }
        }

        // 建立 headword -> Vec<entry_id> 与 normalized_form -> Vec<entry_id> 映射以解析别名 target。
        let mut by_headword: HashMap<String, Vec<i64>> = HashMap::with_capacity(entry_primary_hw.len());
        for (&eid, hw) in &entry_primary_hw {
            builder.add_route_key(hw, ROUTE_DIRECT_HEADWORD);
            if let Some(metas) = entry_metas.get(&eid) {
                builder.add_entry_meta_slots(hw, ROUTE_DIRECT_HEADWORD, SLOT_VIA_RAW, false, metas);
            }
            by_headword.entry(hw.clone()).or_default().push(eid);
        }

        let mut by_form_key: HashMap<String, Vec<i64>> = HashMap::with_capacity(entry_primary_hw.len());
        {
            let mut stmt = conn
                .prepare("SELECT entry_id, normalized_value FROM entry_keys WHERE kind = 0")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                let (eid, norm_val) = row;
                if norm_val.is_empty() {
                    continue;
                }
                builder.add_route_key(&norm_val, ROUTE_DIRECT_KEY);
                if let Some(metas) = entry_metas.get(&eid) {
                    builder.add_entry_meta_slots(&norm_val, ROUTE_DIRECT_KEY, SLOT_VIA_NORM, false, metas);
                }
                by_form_key.entry(norm_val).or_default().push(eid);
            }
        }

        // 解析别名 target 的元信息。
        let resolve_alias_target = |target: &str| -> Vec<EntryMetaCompact> {
            let mut merged = Vec::new();
            let bracketed = target.contains('【') || target.contains('〖');
            let mut hit_bracketed = false;
            if bracketed {
                if let Some(eids) = by_headword.get(target) {
                    hit_bracketed = true;
                    for eid in eids {
                        if let Some(metas) = entry_metas.get(eid) {
                            merge_metas(&mut merged, metas);
                        }
                    }
                }
            }
            if !hit_bracketed {
                let norm = normalize_form(target);
                if let Some(eids) = by_form_key.get(&norm) {
                    for eid in eids {
                        if let Some(metas) = entry_metas.get(eid) {
                            merge_metas(&mut merged, metas);
                        }
                    }
                } else if let Some(eids) = by_headword.get(target) {
                    for eid in eids {
                        if let Some(metas) = entry_metas.get(eid) {
                            merge_metas(&mut merged, metas);
                        }
                    }
                }
            }
            merged
        };
        let mut target_cache: HashMap<String, Vec<EntryMetaCompact>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT alias, normalized_alias, target FROM aliases")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                let (alias, norm_alias, target) = row;
                let metas = target_cache
                    .entry(target.clone())
                    .or_insert_with(|| resolve_alias_target(&target));
                if !alias.is_empty() {
                    builder.add_route_key(&alias, ROUTE_ALIAS);
                    if !metas.is_empty() {
                        builder.add_entry_meta_slots(&alias, ROUTE_ALIAS, SLOT_VIA_RAW, true, metas);
                    }
                }
                if let Some(norm) = norm_alias.filter(|s| !s.is_empty()) {
                    builder.add_route_key(&norm, ROUTE_ALIAS);
                    if !metas.is_empty() {
                        builder.add_entry_meta_slots(&norm, ROUTE_ALIAS, SLOT_VIA_NORM, true, metas);
                    }
                }
            }
        }
        {
            let mut stmt = conn
                .prepare("SELECT normalized_value, target FROM alias_keys WHERE kind = 0")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                let (norm_val, target) = row;
                if norm_val.is_empty() {
                    continue;
                }
                builder.add_route_key(&norm_val, ROUTE_ALIAS);
                let metas = target_cache
                    .entry(target.clone())
                    .or_insert_with(|| resolve_alias_target(&target));
                if !metas.is_empty() {
                    builder.add_entry_meta_slots(&norm_val, ROUTE_ALIAS, SLOT_VIA_NORM, true, metas);
                }
            }
        }

        builder.finish()
    }
}

/// 跨多本词典执行 Stage 2 判定：任意词典命中 `lexical == true` 立即短路返回 `(true, true)`。
#[inline]
pub fn check_form_across_metas(
    metas: &[Arc<DictMetaIndex>],
    form: &str,
    reading: Option<&str>,
) -> (bool, bool) {
    if metas.is_empty() {
        return (false, false);
    }
    let prep = PreparedFormCheck::new(form, reading);
    let mut has_any = false;
    for meta in metas {
        let (any, lex) = meta.check_prepared(&prep);
        if lex {
            return (true, true);
        }
        has_any |= any;
    }
    (has_any, false)
}

#[cfg(feature = "desktop")]
#[derive(serde::Deserialize)]
struct PreviewEntry {
    #[serde(default)]
    entry_kind: String,
    #[serde(default)]
    header: PreviewHeader,
    #[serde(default)]
    has_definition: bool,
    #[serde(default)]
    metadata_pos_tags: Vec<PreviewTag>,
}

#[cfg(feature = "desktop")]
#[derive(Default, serde::Deserialize)]
struct PreviewHeader {
    #[serde(default)]
    display_form: String,
    #[serde(default)]
    reading: Option<String>,
    #[serde(default)]
    scoped_forms: Vec<PreviewForm>,
    #[serde(default)]
    pos_tags: Vec<PreviewTag>,
}

#[cfg(feature = "desktop")]
#[derive(Default, serde::Deserialize)]
struct PreviewForm {
    #[serde(default)]
    form: String,
    #[serde(default)]
    kind: String,
}

#[cfg(feature = "desktop")]
#[derive(Default, serde::Deserialize)]
struct PreviewTag {
    #[serde(default)]
    label: String,
}

#[cfg(feature = "desktop")]
fn parse_preview_metas(
    preview_bytes: &[u8],
    fallback_headword: &str,
    fallback_reading: Option<&str>,
) -> Option<Vec<EntryMetaCompact>> {
    let previews = serde_json::from_slice::<Vec<PreviewEntry>>(preview_bytes).ok()?;
    if previews.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(previews.len());
    for preview in previews {
        let substantive =
            !matches!(preview.entry_kind.as_str(), "navigation" | "redirect") && preview.has_definition;
        if !substantive {
            continue;
        }
        let functional = preview
            .header
            .pos_tags
            .iter()
            .chain(preview.metadata_pos_tags.iter())
            .any(|tag| tag.label.contains("助動") || tag.label.contains("助詞"));
        let component = preview
            .header
            .pos_tags
            .iter()
            .chain(preview.metadata_pos_tags.iter())
            .any(|tag| tag.label.contains("接尾") || tag.label.contains("接頭"))
            || matches!(
                preview.entry_kind.as_str(),
                "prefix" | "suffix" | "bound_morpheme" | "kanji"
            );
        let lexical = !functional && !component && substantive;
        let headword = if preview.header.display_form.is_empty() {
            fallback_headword
        } else {
            preview.header.display_form.as_str()
        };
        let reading_ref = preview.header.reading.as_deref().or(fallback_reading);
        let mut match_form_fps: Vec<u64> = lookup_state::compute_normalized_match_forms(
            headword,
            &preview.header.display_form,
            preview
                .header
                .scoped_forms
                .iter()
                .map(|f| (f.kind.as_str(), f.form.as_str())),
        )
        .into_iter()
        .filter(|f| !f.is_empty())
        .map(|f| fp64_nz(&f))
        .collect();
        match_form_fps.sort_unstable();
        match_form_fps.dedup();
        let reading_identity_fp = reading_ref
            .map(|r| fp64_nz(&lookup_state::normalize_reading_identity(r)))
            .unwrap_or(0);
        out.push(EntryMetaCompact {
            lexical,
            match_form_fps,
            reading_lookup_fp: reading_identity_fp,
            reading_identity_fp,
        });
    }
    Some(out)
}

fn write_pod_slice<T: Copy>(out: &mut Vec<u8>, slice: &[T]) {
    let byte_len = slice.len() * std::mem::size_of::<T>();
    if byte_len == 0 {
        return;
    }
    #[cfg(target_endian = "little")]
    unsafe {
        let raw = std::slice::from_raw_parts(slice.as_ptr() as *const u8, byte_len);
        out.extend_from_slice(raw);
    }
    #[cfg(not(target_endian = "little"))]
    {
        compile_error!("DictMetaIndex 二进制格式仅支持小端目标平台");
    }
}

fn read_pod_vec<T: Copy>(bytes: &[u8], cursor: &mut usize, count: usize) -> Vec<T> {
    let byte_len = count * std::mem::size_of::<T>();
    let mut out = Vec::with_capacity(count);
    if byte_len > 0 {
        #[cfg(target_endian = "little")]
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr().add(*cursor),
                out.as_mut_ptr() as *mut u8,
                byte_len,
            );
            out.set_len(count);
        }
        #[cfg(not(target_endian = "little"))]
        {
            compile_error!("DictMetaIndex 二进制格式仅支持小端目标平台");
        }
    }
    *cursor += byte_len;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_domination_pruning() {
        let mut builder = DictMetaBuilder::new("test-bundle-1");
        builder.add_route_key("走る", ROUTE_DIRECT_KEY | ROUTE_DIRECT_HEADWORD);
        let form_fp = fp64_nz(&lookup_state::normalize_form_identity("走る"));
        let r_id_fp = fp64_nz(&lookup_state::normalize_reading_identity("はしる"));
        let r_fp = r_id_fp;
        // 放入一条非实词特定读音 + 一条实词通配读音，裁剪后仅留实词通配。
        builder.add_entry_meta_slots(
            "走る",
            ROUTE_DIRECT_KEY,
            SLOT_VIA_NORM,
            false,
            &[
                EntryMetaCompact {
                    lexical: false,
                    match_form_fps: vec![form_fp],
                    reading_lookup_fp: r_fp,
                    reading_identity_fp: r_id_fp,
                },
                EntryMetaCompact {
                    lexical: true,
                    match_form_fps: vec![form_fp],
                    reading_lookup_fp: 0,
                    reading_identity_fp: 0,
                },
            ],
        );
        // 仅含导航/重定向的路由键也须保留（slot_count = 0）。
        builder.add_route_key("ナビ", ROUTE_ALIAS);

        let index = builder.finish().expect("finish meta index");
        assert_eq!(index.key_count(), 2);
        assert_eq!(index.slot_count(), 1);
        let bytes = index.to_bytes();
        let decoded = DictMetaIndex::from_bytes(&bytes, Some("test-bundle-1")).expect("decode");
        assert_eq!(decoded.key_count(), 2);
        assert_eq!(decoded.slot_count(), 1);
        assert_eq!(decoded.check_form("走る", Some("はしる")), (true, true));
        assert_eq!(decoded.check_form("走る", Some("ほかの")), (true, true));
        assert_eq!(decoded.check_form("走る", None), (true, true));
        assert_eq!(
            decoded.route("ナビ", "ナビ"),
            DictRouteFlags {
                has_direct_key: false,
                has_direct_headword: false,
                has_alias: true,
            }
        );
        assert_eq!(decoded.check_form("ナビ", None), (false, false));
        assert!(DictMetaIndex::from_bytes(&bytes, Some("wrong-id")).is_err());
    }

    #[test]
    fn alias_channel_matching() {
        let mut builder = DictMetaBuilder::new("alias-bundle");
        let r_id_fp = fp64_nz(&lookup_state::normalize_reading_identity("なれる"));
        let r_fp = r_id_fp;
        builder.add_entry_meta_slots(
            "なれる",
            ROUTE_ALIAS,
            SLOT_VIA_NORM,
            true,
            &[EntryMetaCompact {
                lexical: true,
                match_form_fps: Vec::new(),
                reading_lookup_fp: r_fp,
                reading_identity_fp: r_id_fp,
            }],
        );
        let index = builder.finish().unwrap();
        assert_eq!(index.check_form("なれる", Some("ナレル")), (true, true));
        assert_eq!(index.check_form("なれる", Some("ウレル")), (false, false));
        assert_eq!(index.check_form("なれる", None), (true, true));
    }
}
