//! `.kdict` 二进制容器格式定义、字符串池、开放寻址多值索引与按块读取接口。

use crate::dictionary::exact_index::{hash_key128, ExactKeyFingerprint};
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

const KDICT_MAGIC: &[u8; 8] = b"KDICT\0\x01\0";
const KIDX_CACHE_MAGIC: &[u8; 8] = b"RDXKIDX1";
const SCHEMA_VERSION: u32 = 4;
const CANONICAL_ENTRY: u8 = 0;
const ALIAS_ENTRY: u8 = 1;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct KdictHeader {
    pub format_version: u32,
    pub schema_version: u32,
    pub source_name: String,
    pub bundle_id: String,
    pub canonical_count: usize,
    pub alias_count: usize,
    pub definition_block_count: usize,
    pub metadata_uncompressed_size: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kmeta_compressed_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kmeta_uncompressed_size: Option<u32>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct BlockSpan {
    pub file_offset: u64,
    pub uncompressed_size: u32,
    pub compressed_size: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StrSpan {
    pub off: u32,
    pub len: u32,
}

impl StrSpan {
    pub const NONE: Self = Self {
        off: 0,
        len: u32::MAX,
    };

    #[inline]
    pub fn is_some(self) -> bool {
        self.len != u32::MAX
    }
}

/// 连续 UTF-8 字符串池：以单块连续缓冲区存储词条头词、读音与索引键，消除百万级独立 `String` 堆分配。
pub(crate) struct StringArena {
    pub buf: String,
}

impl StringArena {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: String::with_capacity(cap),
        }
    }

    pub fn from_string(buf: String) -> Self {
        Self { buf }
    }

    #[inline]
    pub fn push(&mut self, value: &str) -> Result<StrSpan, String> {
        let off = u32::try_from(self.buf.len()).map_err(|_| "词典字符串池超出 4GiB 上限")?;
        let len = u32::try_from(value.len()).map_err(|_| "词典单个字符串过长")?;
        self.buf.push_str(value);
        Ok(StrSpan { off, len })
    }

    #[inline]
    pub fn push_opt(&mut self, value: Option<&str>) -> Result<StrSpan, String> {
        match value {
            Some(v) => self.push(v),
            None => Ok(StrSpan::NONE),
        }
    }

    #[inline]
    pub fn get(&self, span: StrSpan) -> &str {
        let start = span.off as usize;
        let end = start + span.len as usize;
        &self.buf[start..end]
    }

    #[inline]
    pub fn get_opt(&self, span: StrSpan) -> Option<&str> {
        span.is_some().then(|| self.get(span))
    }

    pub fn shrink_to_fit(&mut self) {
        self.buf.shrink_to_fit();
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct KeyBucket {
    pub hash: u64,
    pub key: StrSpan,
    pub head: u32,
    pub count: u32,
}

/// 基于字符串池与开放寻址哈希桶的只读一对多索引：构建期使用单向链表池追加，完成后压缩为紧凑 CSR 切片。
pub(crate) struct ArenaMultiMap<V: Copy> {
    pub buckets: Vec<u32>,
    pub keys: Vec<KeyBucket>,
    pub nodes: Vec<(V, u32)>,
    pub values: Vec<V>,
}

impl<V: Copy> ArenaMultiMap<V> {
    pub fn with_capacity(expected_keys: usize) -> Self {
        let target_buckets = ((expected_keys.max(16)) * 10 / 7).next_power_of_two();
        Self {
            buckets: vec![0; target_buckets],
            keys: Vec::with_capacity(expected_keys),
            nodes: Vec::with_capacity(expected_keys),
            values: Vec::new(),
        }
    }

    pub fn from_compacted(buckets: Vec<u32>, keys: Vec<KeyBucket>, values: Vec<V>) -> Self {
        Self {
            buckets,
            keys,
            nodes: Vec::new(),
            values,
        }
    }

    fn rehash(&mut self) {
        let new_len = (self.buckets.len().max(16) * 2).next_power_of_two();
        let mask = new_len - 1;
        let mut next = vec![0u32; new_len];
        for (i, kb) in self.keys.iter().enumerate() {
            let mut slot = (kb.hash as usize) & mask;
            while next[slot] != 0 {
                slot = (slot + 1) & mask;
            }
            next[slot] = (i + 1) as u32;
        }
        self.buckets = next;
    }

    pub fn insert(
        &mut self,
        arena: &mut StringArena,
        key: &str,
        hash: u64,
        value: V,
    ) -> Result<(), String> {
        if (self.keys.len() + 1) * 10 >= self.buckets.len() * 7 {
            self.rehash();
        }
        let mask = self.buckets.len() - 1;
        let mut slot = (hash as usize) & mask;
        loop {
            let idx = self.buckets[slot];
            if idx == 0 {
                let key_span = arena.push(key)?;
                let node_idx = self.nodes.len() as u32;
                self.nodes.push((value, u32::MAX));
                let key_idx = self.keys.len();
                self.keys.push(KeyBucket {
                    hash,
                    key: key_span,
                    head: node_idx,
                    count: 1,
                });
                self.buckets[slot] = (key_idx + 1) as u32;
                return Ok(());
            }
            let kb = &mut self.keys[(idx - 1) as usize];
            if kb.hash == hash && arena.get(kb.key) == key {
                let node_idx = self.nodes.len() as u32;
                self.nodes.push((value, kb.head));
                kb.head = node_idx;
                kb.count += 1;
                return Ok(());
            }
            slot = (slot + 1) & mask;
        }
    }

    pub fn compact_with_sort<F>(&mut self, mut sort_slice: Option<F>)
    where
        F: FnMut(&mut [V]),
    {
        self.values = Vec::with_capacity(self.nodes.len());
        for kb in &mut self.keys {
            let start = self.values.len();
            let mut cur = kb.head;
            while cur != u32::MAX {
                let (val, next) = self.nodes[cur as usize];
                self.values.push(val);
                cur = next;
            }
            let end = self.values.len();
            let slice = &mut self.values[start..end];
            if slice.len() > 1 {
                if let Some(ref mut sorter) = sort_slice {
                    sorter(slice);
                } else {
                    slice.reverse();
                }
            }
            kb.head = start as u32;
        }
        self.nodes = Vec::new();
        self.keys.shrink_to_fit();
        self.values.shrink_to_fit();
    }

    #[inline]
    pub fn get(&self, arena: &StringArena, key: &str, hash: u64) -> &[V] {
        if self.buckets.is_empty() || self.keys.is_empty() {
            return &[];
        }
        let mask = self.buckets.len() - 1;
        let mut slot = (hash as usize) & mask;
        loop {
            let idx = self.buckets[slot];
            if idx == 0 {
                return &[];
            }
            let kb = &self.keys[(idx - 1) as usize];
            if kb.hash == hash && arena.get(kb.key) == key {
                let start = kb.head as usize;
                let end = start + kb.count as usize;
                return &self.values[start..end];
            }
            slot = (slot + 1) & mask;
        }
    }

    #[inline]
    pub fn contains_key(&self, arena: &StringArena, key: &str, hash: u64) -> bool {
        !self.get(arena, key, hash).is_empty()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct KdictEntryRecord {
    pub headword: StrSpan,
    pub primary_form: StrSpan,
    pub primary_reading: StrSpan,
    pub block_id: u32,
    pub offset: u32,
    pub length: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct KdictKeyRef {
    pub entry_idx: u32,
    pub display_form: StrSpan,
    pub rank: u16,
    pub _pad: u16,
}

/// 抽象的压缩块读取器：可由整包内存切片或浏览器 OPFS `SyncAccessHandle` 回调实现。
pub trait KdictBlockReader: Send + Sync {
    fn read_compressed_block(
        &self,
        bundle_id: &str,
        file_offset: u64,
        compressed_size: u32,
    ) -> Result<Vec<u8>, String>;
}

/// 内存切片实现，适用于单元/一致性测试或小型开源词典回退包。
pub struct MemoryBlockReader {
    blobs: Mutex<HashMap<String, Arc<Vec<u8>>>>,
}

impl MemoryBlockReader {
    pub fn new() -> Self {
        Self {
            blobs: Mutex::new(HashMap::new()),
        }
    }

    pub fn insert(&self, bundle_id: String, bytes: Arc<Vec<u8>>) {
        self.blobs.lock().unwrap().insert(bundle_id, bytes);
    }

    pub fn remove(&self, bundle_id: &str) {
        self.blobs.lock().unwrap().remove(bundle_id);
    }
}

impl Default for MemoryBlockReader {
    fn default() -> Self {
        Self::new()
    }
}

impl KdictBlockReader for MemoryBlockReader {
    fn read_compressed_block(
        &self,
        bundle_id: &str,
        file_offset: u64,
        compressed_size: u32,
    ) -> Result<Vec<u8>, String> {
        let guard = self.blobs.lock().unwrap();
        let bytes = guard
            .get(bundle_id)
            .ok_or_else(|| format!("未找到词典数据：{bundle_id}"))?;
        let start = file_offset as usize;
        let end = start
            .checked_add(compressed_size as usize)
            .ok_or("词典块偏移溢出")?;
        bytes
            .get(start..end)
            .map(|slice| slice.to_vec())
            .ok_or_else(|| "词典块越界".to_string())
    }
}

/// 单个已挂载的 `.kdict` 索引（仅保留词条/键索引与块偏移，不常驻正文）。
pub struct MountedKdict {
    pub header: KdictHeader,
    pub display_name: String,
    pub(crate) arena: StringArena,
    pub(crate) entries: Vec<KdictEntryRecord>,
    pub(crate) blocks: Vec<BlockSpan>,
    /// `.kdict` format v2 内嵌的压缩 `.kmeta` 段位置（v1 为 `None`）。
    pub kmeta_span: Option<BlockSpan>,
    pub(crate) by_headword: ArenaMultiMap<u32>,
    pub(crate) by_form_key: ArenaMultiMap<KdictKeyRef>,
    pub(crate) by_reading_key: ArenaMultiMap<KdictKeyRef>,
    pub(crate) aliases: ArenaMultiMap<StrSpan>,
    pub(crate) aliases_norm: ArenaMultiMap<StrSpan>,
    pub(crate) alias_keys_norm: ArenaMultiMap<StrSpan>,
    /// 首次从 `.kdict` 解析时收集的指纹，构建完 `ExactExistenceIndex` 后通过 `clear_exact_fingerprints` 释放。
    exact_fingerprints: Mutex<Vec<ExactKeyFingerprint>>,
}

impl MountedKdict {
    /// 从任意 `Read + Seek` 源（如 OPFS 顺序扫描流或内存 `Cursor`）解析 `.kdict` 元数据与块表。
    pub fn parse_from_reader<R: Read + Seek>(
        reader: &mut R,
        display_name_override: Option<&str>,
    ) -> Result<Self, String> {
        let mut magic = [0u8; 8];
        reader
            .read_exact(&mut magic)
            .map_err(|e| format!("读取 .kdict 魔数失败：{e}"))?;
        if &magic != KDICT_MAGIC {
            return Err("不是有效的 ReadUX .kdict 词典源包".into());
        }
        let header_size = read_u32(reader)? as usize;
        let mut header_bytes = vec![0u8; header_size];
        reader
            .read_exact(&mut header_bytes)
            .map_err(|e| format!("读取 .kdict 头失败：{e}"))?;
        let header: KdictHeader = serde_json::from_slice(&header_bytes)
            .map_err(|e| format!("解析 .kdict 头失败：{e}"))?;
        if (header.format_version != 1 && header.format_version != 2)
            || header.schema_version != SCHEMA_VERSION
        {
            return Err(format!(
                "词典源包版本不兼容：format={} schema={}",
                header.format_version, header.schema_version
            ));
        }
        let metadata_size = read_u64(reader)? as usize;
        let compressed_size = read_u64(reader)? as usize;
        if metadata_size != header.metadata_uncompressed_size {
            return Err("词典源包 metadata 长度与 header 不一致".into());
        }
        let mut compressed = vec![0u8; compressed_size];
        reader
            .read_exact(&mut compressed)
            .map_err(|e| format!("读取 metadata 压缩流失败：{e}"))?;
        let mut decoder = ZlibDecoder::new(compressed.as_slice());
        let mut metadata = Vec::with_capacity(metadata_size);
        decoder
            .read_to_end(&mut metadata)
            .map_err(|e| format!("解压 metadata 失败：{e}"))?;
        drop(decoder);
        drop(compressed);
        if metadata.len() != metadata_size {
            return Err("词典源包 metadata 解压长度不一致".into());
        }

        let mut arena = StringArena::with_capacity((metadata_size / 2).max(1024));
        let mut entries = Vec::with_capacity(header.canonical_count);
        let mut by_headword = ArenaMultiMap::with_capacity(header.canonical_count);
        let mut by_form_key = ArenaMultiMap::with_capacity(header.canonical_count);
        let mut by_reading_key = ArenaMultiMap::with_capacity(header.canonical_count / 2 + 16);
        let mut aliases = ArenaMultiMap::with_capacity(header.alias_count);
        let mut aliases_norm = ArenaMultiMap::with_capacity(header.alias_count);
        let mut alias_keys_norm = ArenaMultiMap::with_capacity(header.alias_count * 2);
        let mut exact_fingerprints: Vec<ExactKeyFingerprint> =
            Vec::with_capacity(header.canonical_count * 3 + header.alias_count * 2);

        let mut cursor = MetadataCursor::new(&metadata);
        let mut alias_count = 0usize;
        while !cursor.is_empty() {
            match cursor.read_u8()? {
                CANONICAL_ENTRY => {
                    let entry_idx = entries.len() as u32;
                    let headword = cursor.read_str()?;
                    let block_id = cursor.read_u32()?;
                    let offset = cursor.read_u32()?;
                    let length = cursor.read_u32()?;
                    let headword_span = arena.push(headword)?;
                    let (hk1, hk2) = hash_key128(headword);
                    exact_fingerprints.push((hk1, hk2, 2));
                    by_headword.insert(&mut arena, headword, hk1, entry_idx)?;

                    let mut primary_form: Option<StrSpan> = None;
                    let mut best_form_rank = u16::MAX;
                    let form_count = cursor.read_u16()? as usize;
                    for _ in 0..form_count {
                        let norm_val = cursor.read_str()?;
                        let disp_val = cursor.read_optional_str()?;
                        let rank = cursor.read_u16()?;
                        let disp_span = arena.push_opt(disp_val)?;
                        let (fk1, fk2) = hash_key128(norm_val);
                        if !norm_val.is_empty() {
                            exact_fingerprints.push((fk1, fk2, 1));
                        }
                        if rank < best_form_rank {
                            best_form_rank = rank;
                            primary_form = Some(if disp_span.is_some() {
                                disp_span
                            } else {
                                arena.push(norm_val)?
                            });
                        }
                        by_form_key.insert(
                            &mut arena,
                            norm_val,
                            fk1,
                            KdictKeyRef {
                                entry_idx,
                                display_form: disp_span,
                                rank,
                                _pad: 0,
                            },
                        )?;
                    }

                    let mut primary_reading = StrSpan::NONE;
                    let mut best_reading_rank = u16::MAX;
                    let reading_count = cursor.read_u16()? as usize;
                    for _ in 0..reading_count {
                        let norm_val = cursor.read_str()?;
                        let disp_val = cursor.read_optional_str()?;
                        let rank = cursor.read_u16()?;
                        let disp_span = arena.push_opt(disp_val)?;
                        if rank < best_reading_rank {
                            best_reading_rank = rank;
                            primary_reading = if disp_span.is_some() {
                                disp_span
                            } else {
                                arena.push(norm_val)?
                            };
                        }
                        let rk1 = hash_key128(norm_val).0;
                        by_reading_key.insert(
                            &mut arena,
                            norm_val,
                            rk1,
                            KdictKeyRef {
                                entry_idx,
                                display_form: disp_span,
                                rank,
                                _pad: 0,
                            },
                        )?;
                    }

                    entries.push(KdictEntryRecord {
                        headword: headword_span,
                        primary_form: primary_form.unwrap_or(headword_span),
                        primary_reading,
                        block_id,
                        offset,
                        length,
                    });
                }
                ALIAS_ENTRY => {
                    alias_count += 1;
                    let alias = cursor.read_str()?;
                    let normalized_alias = cursor.read_optional_str()?;
                    let target = cursor.read_str()?;
                    let target_span = arena.push(target)?;
                    let (ak1, ak2) = hash_key128(alias);
                    if !alias.is_empty() {
                        exact_fingerprints.push((ak1, ak2, 4));
                    }
                    aliases.insert(&mut arena, alias, ak1, target_span)?;
                    if let Some(norm) = normalized_alias {
                        let (nk1, nk2) = hash_key128(norm);
                        if !norm.is_empty() {
                            exact_fingerprints.push((nk1, nk2, 4));
                        }
                        aliases_norm.insert(&mut arena, norm, nk1, target_span)?;
                    }
                    let ak0 = cursor.read_u16()? as usize;
                    for _ in 0..ak0 {
                        let norm_val = cursor.read_str()?;
                        let (vk1, vk2) = hash_key128(norm_val);
                        if !norm_val.is_empty() {
                            exact_fingerprints.push((vk1, vk2, 4));
                        }
                        alias_keys_norm.insert(&mut arena, norm_val, vk1, target_span)?;
                    }
                    let ak1_skip = cursor.read_u16()? as usize;
                    for _ in 0..ak1_skip {
                        let _ = cursor.read_str()?;
                    }
                }
                tag => return Err(format!("未知词典 metadata 记录类型：{tag}")),
            }
        }
        drop(metadata);

        if entries.len() != header.canonical_count || alias_count != header.alias_count {
            return Err("词典源包记录数量与 header 不一致".into());
        }

        let sort_key_refs = |list: &mut [KdictKeyRef]| {
            list.sort_unstable_by_key(|r| (r.rank, r.entry_idx));
        };
        by_headword.compact_with_sort(None::<fn(&mut [u32])>);
        by_form_key.compact_with_sort(Some(sort_key_refs));
        by_reading_key.compact_with_sort(Some(sort_key_refs));
        aliases.compact_with_sort(None::<fn(&mut [StrSpan])>);
        aliases_norm.compact_with_sort(None::<fn(&mut [StrSpan])>);
        alias_keys_norm.compact_with_sort(None::<fn(&mut [StrSpan])>);
        arena.shrink_to_fit();

        let block_count = read_u32(reader)? as usize;
        if block_count != header.definition_block_count {
            return Err("词典源包 definition block 数量不一致".into());
        }
        let mut blocks = Vec::with_capacity(block_count);
        for _ in 0..block_count {
            let mut hdr = [0u8; 8];
            reader
                .read_exact(&mut hdr)
                .map_err(|e| format!("读取块头失败：{e}"))?;
            let uncompressed_size = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
            let compressed_size = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
            let file_offset = reader
                .stream_position()
                .map_err(|e| format!("读取块位置失败：{e}"))?;
            reader
                .seek(SeekFrom::Current(compressed_size as i64))
                .map_err(|e| format!("跳过块数据失败：{e}"))?;
            blocks.push(BlockSpan {
                file_offset,
                uncompressed_size,
                compressed_size,
            });
        }

        let kmeta_span = match (header.kmeta_compressed_size, header.kmeta_uncompressed_size) {
            (Some(compressed_size), Some(uncompressed_size)) if compressed_size > 0 => {
                let file_offset = reader
                    .stream_position()
                    .map_err(|e| format!("读取 kmeta 位置失败：{e}"))?;
                Some(BlockSpan {
                    file_offset,
                    uncompressed_size,
                    compressed_size,
                })
            }
            _ => None,
        };

        let display_name = display_name_override
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| header.source_name.clone());

        Ok(Self {
            header,
            display_name,
            arena,
            entries,
            blocks,
            kmeta_span,
            by_headword,
            by_form_key,
            by_reading_key,
            aliases,
            aliases_norm,
            alias_keys_norm,
            exact_fingerprints: Mutex::new(exact_fingerprints),
        })
    }

    pub fn from_bytes(bytes: &[u8], display_name_override: Option<&str>) -> Result<Self, String> {
        let mut cursor = Cursor::new(bytes);
        Self::parse_from_reader(&mut cursor, display_name_override)
    }

    /// 将已构建并压缩的词典内存索引直接序列化为二进制侧车快照（`.kidx.bin`），
    /// 供浏览器 OPFS 二次冷启动直接 `memcpy` 恢复，跳过 Zlib 解压与全部哈希/CSR 构建。
    pub fn to_index_cache_bytes(&self, source_signature: &str) -> Result<Vec<u8>, String> {
        let sig_bytes = source_signature.as_bytes();
        let header_json =
            serde_json::to_vec(&self.header).map_err(|e| format!("序列化 header 失败：{e}"))?;
        let arena_bytes = self.arena.buf.as_bytes();
        let est = 8
            + 4
            + sig_bytes.len()
            + 4
            + header_json.len()
            + 4
            + arena_bytes.len()
            + 4
            + self.entries.len() * std::mem::size_of::<KdictEntryRecord>()
            + 4
            + self.blocks.len() * std::mem::size_of::<BlockSpan>()
            + 6 * 12
            + map_byte_size(&self.by_headword)
            + map_byte_size(&self.by_form_key)
            + map_byte_size(&self.by_reading_key)
            + map_byte_size(&self.aliases)
            + map_byte_size(&self.aliases_norm)
            + map_byte_size(&self.alias_keys_norm);
        let mut out = Vec::with_capacity(est);
        out.extend_from_slice(KIDX_CACHE_MAGIC);
        write_len_bytes(&mut out, sig_bytes);
        write_len_bytes(&mut out, &header_json);
        write_len_bytes(&mut out, arena_bytes);
        write_pod_slice(&mut out, &self.entries);
        write_pod_slice(&mut out, &self.blocks);
        write_arena_map(&mut out, &self.by_headword);
        write_arena_map(&mut out, &self.by_form_key);
        write_arena_map(&mut out, &self.by_reading_key);
        write_arena_map(&mut out, &self.aliases);
        write_arena_map(&mut out, &self.aliases_norm);
        write_arena_map(&mut out, &self.alias_keys_norm);
        Ok(out)
    }

    /// 从二进制侧车快照（`.kidx.bin`）直接恢复 `MountedKdict`。
    pub fn from_index_cache_bytes(
        bytes: &[u8],
        expected_signature: &str,
        display_name_override: Option<&str>,
    ) -> Result<Self, String> {
        let mut r = CacheReader::new(bytes);
        let magic = r.take(8)?;
        if magic != KIDX_CACHE_MAGIC {
            return Err("词典索引缓存魔数不匹配".into());
        }
        let sig = r.read_len_slice()?;
        if sig != expected_signature.as_bytes() {
            return Err("词典索引缓存签名过期".into());
        }
        let header_json = r.read_len_slice()?;
        let header: KdictHeader =
            serde_json::from_slice(header_json).map_err(|e| format!("解析缓存头失败：{e}"))?;
        if (header.format_version != 1 && header.format_version != 2)
            || header.schema_version != SCHEMA_VERSION
        {
            return Err("词典索引缓存版本不兼容".into());
        }
        let arena_raw = r.read_len_slice()?;
        let arena_str =
            std::str::from_utf8(arena_raw).map_err(|e| format!("缓存字符串池 UTF-8 无效：{e}"))?;
        let arena = StringArena::from_string(arena_str.to_string());
        let entries: Vec<KdictEntryRecord> = r.read_pod_vec()?;
        let blocks: Vec<BlockSpan> = r.read_pod_vec()?;
        let by_headword: ArenaMultiMap<u32> = r.read_arena_map()?;
        let by_form_key: ArenaMultiMap<KdictKeyRef> = r.read_arena_map()?;
        let by_reading_key: ArenaMultiMap<KdictKeyRef> = r.read_arena_map()?;
        let aliases: ArenaMultiMap<StrSpan> = r.read_arena_map()?;
        let aliases_norm: ArenaMultiMap<StrSpan> = r.read_arena_map()?;
        let alias_keys_norm: ArenaMultiMap<StrSpan> = r.read_arena_map()?;
        if !r.is_empty() {
            return Err("词典索引缓存存在尾随冗余字节".into());
        }
        if entries.len() != header.canonical_count || blocks.len() != header.definition_block_count
        {
            return Err("词典索引缓存条目数与头信息不一致".into());
        }

        let display_name = display_name_override
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| header.source_name.clone());

        Ok(Self {
            header,
            display_name,
            arena,
            entries,
            blocks,
            kmeta_span: None,
            by_headword,
            by_form_key,
            by_reading_key,
            aliases,
            aliases_norm,
            alias_keys_norm,
            exact_fingerprints: Mutex::new(Vec::new()),
        })
    }

    /// 释放已消费的 `exact_fingerprints` 临时向量，回收数千万级键对应的线性内存。
    pub fn clear_exact_fingerprints(&self) {
        if let Ok(mut guard) = self.exact_fingerprints.lock() {
            *guard = Vec::new();
        }
    }

    /// 提取用于构建 `ExactExistenceIndex` 的指纹列表；若此前已释放，则从紧凑键表按需重构。
    pub(super) fn collect_exact_fingerprints(&self) -> Vec<ExactKeyFingerprint> {
        if let Ok(guard) = self.exact_fingerprints.lock() {
            if !guard.is_empty() {
                return guard.clone();
            }
        }
        let estimated = self.by_form_key.keys.len()
            + self.by_headword.keys.len()
            + self.aliases.keys.len()
            + self.aliases_norm.keys.len()
            + self.alias_keys_norm.keys.len();
        let mut out = Vec::with_capacity(estimated);
        for kb in &self.by_form_key.keys {
            let s = self.arena.get(kb.key);
            if !s.is_empty() {
                let (k1, k2) = hash_key128(s);
                out.push((k1, k2, 1));
            }
        }
        for kb in &self.by_headword.keys {
            let s = self.arena.get(kb.key);
            if !s.is_empty() {
                let (k1, k2) = hash_key128(s);
                out.push((k1, k2, 2));
            }
        }
        for map in [&self.aliases, &self.aliases_norm, &self.alias_keys_norm] {
            for kb in &map.keys {
                let s = self.arena.get(kb.key);
                if !s.is_empty() {
                    let (k1, k2) = hash_key128(s);
                    out.push((k1, k2, 4));
                }
            }
        }
        out
    }

    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn block_span(&self, block_id: u32) -> Option<&BlockSpan> {
        block_id
            .checked_sub(1)
            .and_then(|idx| self.blocks.get(idx as usize))
    }

    /// 若 `.kdict` 为 Format v2 且内嵌了 `.kmeta`，经由 `block_reader` 解压并解码 `DictMetaIndex`。
    pub fn read_embedded_kmeta(
        &self,
        block_reader: &dyn KdictBlockReader,
    ) -> Result<Option<crate::dictionary::meta_index::DictMetaIndex>, String> {
        let Some(span) = self.kmeta_span else {
            return Ok(None);
        };
        let compressed = block_reader.read_compressed_block(
            &self.header.bundle_id,
            span.file_offset,
            span.compressed_size,
        )?;
        let meta = decode_kmeta_zlib(&compressed, span.uncompressed_size, &self.header.bundle_id)?;
        Ok(Some(meta))
    }
}

/// 解压 `.kdict` v2 尾部内嵌的 zlib 压缩 `RDXKMT01` 段。
pub fn decode_kmeta_zlib(
    compressed: &[u8],
    expected_uncompressed_size: u32,
    expected_bundle_id: &str,
) -> Result<crate::dictionary::meta_index::DictMetaIndex, String> {
    let mut decoder = ZlibDecoder::new(compressed);
    let mut decoded = Vec::with_capacity(expected_uncompressed_size as usize);
    decoder
        .read_to_end(&mut decoded)
        .map_err(|e| format!("解压内嵌 kmeta 失败：{e}"))?;
    if decoded.len() != expected_uncompressed_size as usize {
        return Err(format!(
            "内嵌 kmeta 解压长度不一致：expected={expected_uncompressed_size} actual={}",
            decoded.len()
        ));
    }
    crate::dictionary::meta_index::DictMetaIndex::from_bytes(&decoded, Some(expected_bundle_id))
}

/// 将任意 `.kdict`（v1 或 v2）打包写入为带内嵌 `.kmeta` 的 `.kdict` v2 输出流（保留全部原始定义块字节）。
pub fn write_kdict_v2_with_kmeta<R, W>(
    input: &mut R,
    output: &mut W,
) -> Result<crate::dictionary::meta_index::DictMetaIndex, String>
where
    R: Read + Seek,
    W: std::io::Write,
{
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;

    input
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("定位输入 .kdict 起点失败：{e}"))?;
    let mounted = MountedKdict::parse_from_reader(input, None)?;
    let meta = crate::dictionary::meta_index::DictMetaIndex::build_from_kdict_reader(
        &mounted,
        |file_offset, compressed_size| {
            input
                .seek(SeekFrom::Start(file_offset))
                .map_err(|e| format!("定位定义块失败：{e}"))?;
            let mut buf = vec![0u8; compressed_size as usize];
            input
                .read_exact(&mut buf)
                .map_err(|e| format!("读取定义块失败：{e}"))?;
            Ok(buf)
        },
    )?;
    let kmeta_raw = meta.to_bytes();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&kmeta_raw)
        .map_err(|e| format!("压缩 kmeta 失败：{e}"))?;
    let kmeta_compressed = encoder
        .finish()
        .map_err(|e| format!("完成 kmeta 压缩失败：{e}"))?;

    // 重新读取输入 header 之后、旧 kmeta 之前的主体字节（metadata + blocks）。
    input
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("重置输入 .kdict 失败：{e}"))?;
    let mut magic = [0u8; 8];
    input
        .read_exact(&mut magic)
        .map_err(|e| format!("读取魔数失败：{e}"))?;
    let old_header_size = read_u32(input)? as usize;
    let mut old_header_bytes = vec![0u8; old_header_size];
    input
        .read_exact(&mut old_header_bytes)
        .map_err(|e| format!("读取 header 失败：{e}"))?;
    let mut header: KdictHeader =
        serde_json::from_slice(&old_header_bytes).map_err(|e| format!("解析 header 失败：{e}"))?;
    let body_start = input
        .stream_position()
        .map_err(|e| format!("读取 body 起点失败：{e}"))?;
    let body_end = if let Some(span) = mounted.kmeta_span {
        span.file_offset
    } else {
        input
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("读取文件末尾失败：{e}"))?
    };
    let body_len = body_end
        .checked_sub(body_start)
        .ok_or("kdict 主体范围异常")?;

    header.format_version = 2;
    header.kmeta_uncompressed_size = Some(
        u32::try_from(kmeta_raw.len()).map_err(|_| "kmeta 未压缩体积超出 u32 上限")?,
    );
    header.kmeta_compressed_size = Some(
        u32::try_from(kmeta_compressed.len()).map_err(|_| "kmeta 压缩体积超出 u32 上限")?,
    );
    let new_header_bytes =
        serde_json::to_vec(&header).map_err(|e| format!("序列化 v2 header 失败：{e}"))?;

    output
        .write_all(KDICT_MAGIC)
        .map_err(|e| format!("写入魔数失败：{e}"))?;
    output
        .write_all(&(new_header_bytes.len() as u32).to_le_bytes())
        .map_err(|e| format!("写入 header 长度失败：{e}"))?;
    output
        .write_all(&new_header_bytes)
        .map_err(|e| format!("写入 header 失败：{e}"))?;

    input
        .seek(SeekFrom::Start(body_start))
        .map_err(|e| format!("定位 body 起点失败：{e}"))?;
    let mut limited = input.take(body_len);
    std::io::copy(&mut limited, output).map_err(|e| format!("复制词典主体失败：{e}"))?;
    output
        .write_all(&kmeta_compressed)
        .map_err(|e| format!("写入 kmeta 段失败：{e}"))?;
    output.flush().map_err(|e| format!("刷新输出失败：{e}"))?;
    Ok(meta)
}

fn map_byte_size<V: Copy>(map: &ArenaMultiMap<V>) -> usize {
    map.buckets.len() * std::mem::size_of::<u32>()
        + map.keys.len() * std::mem::size_of::<KeyBucket>()
        + map.values.len() * std::mem::size_of::<V>()
}

fn write_len_bytes(out: &mut Vec<u8>, slice: &[u8]) {
    out.extend_from_slice(&(slice.len() as u32).to_le_bytes());
    out.extend_from_slice(slice);
}

fn write_pod_slice<T: Copy>(out: &mut Vec<u8>, slice: &[T]) {
    out.extend_from_slice(&(slice.len() as u32).to_le_bytes());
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
        compile_error!("MountedKdict 二进制索引缓存仅支持小端目标平台");
    }
}

fn write_arena_map<V: Copy>(out: &mut Vec<u8>, map: &ArenaMultiMap<V>) {
    write_pod_slice(out, &map.buckets);
    write_pod_slice(out, &map.keys);
    write_pod_slice(out, &map.values);
}

struct CacheReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> CacheReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self.offset.checked_add(len).ok_or("缓存偏移溢出")?;
        if end > self.bytes.len() {
            return Err("词典索引缓存数据不完整".into());
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| "读取 u32 失败")?;
        Ok(u32::from_le_bytes(b))
    }

    fn read_len_slice(&mut self) -> Result<&'a [u8], String> {
        let len = self.read_u32()? as usize;
        self.take(len)
    }

    fn read_pod_vec<T: Copy>(&mut self) -> Result<Vec<T>, String> {
        let count = self.read_u32()? as usize;
        let byte_len = count
            .checked_mul(std::mem::size_of::<T>())
            .ok_or("缓存数组长度溢出")?;
        let raw = self.take(byte_len)?;
        let mut out: Vec<T> = Vec::with_capacity(count);
        #[cfg(target_endian = "little")]
        unsafe {
            if byte_len > 0 {
                std::ptr::copy_nonoverlapping(raw.as_ptr(), out.as_mut_ptr() as *mut u8, byte_len);
            }
            out.set_len(count);
        }
        #[cfg(not(target_endian = "little"))]
        {
            compile_error!("MountedKdict 二进制索引缓存仅支持小端目标平台");
        }
        Ok(out)
    }

    fn read_arena_map<V: Copy>(&mut self) -> Result<ArenaMultiMap<V>, String> {
        let buckets: Vec<u32> = self.read_pod_vec()?;
        if !buckets.is_empty() && !buckets.len().is_power_of_two() {
            return Err("词典索引缓存哈希桶长度无效".into());
        }
        let keys: Vec<KeyBucket> = self.read_pod_vec()?;
        let values: Vec<V> = self.read_pod_vec()?;
        Ok(ArenaMultiMap::from_compacted(buckets, keys, values))
    }
}

fn read_u32(reader: &mut impl Read) -> Result<u32, String> {
    let mut bytes = [0u8; 4];
    reader
        .read_exact(&mut bytes)
        .map_err(|e| format!("读取 u32 失败：{e}"))?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64(reader: &mut impl Read) -> Result<u64, String> {
    let mut bytes = [0u8; 8];
    reader
        .read_exact(&mut bytes)
        .map_err(|e| format!("读取 u64 失败：{e}"))?;
    Ok(u64::from_le_bytes(bytes))
}

struct MetadataCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> MetadataCursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }
    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn read_u16(&mut self) -> Result<u16, String> {
        let bytes: [u8; 2] = self.take(2)?.try_into().map_err(|_| "切片失败")?;
        Ok(u16::from_le_bytes(bytes))
    }
    fn read_u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| "切片失败")?;
        Ok(u32::from_le_bytes(bytes))
    }
    fn read_str(&mut self) -> Result<&'a str, String> {
        let size = self.read_u32()? as usize;
        std::str::from_utf8(self.take(size)?).map_err(|e| format!("UTF-8 解码失败：{e}"))
    }
    fn read_optional_str(&mut self) -> Result<Option<&'a str>, String> {
        let size = self.read_u32()?;
        if size == u32::MAX {
            return Ok(None);
        }
        std::str::from_utf8(self.take(size as usize)?)
            .map(Some)
            .map_err(|e| format!("UTF-8 解码失败：{e}"))
    }
    fn take(&mut self, size: usize) -> Result<&'a [u8], String> {
        let end = self.offset.checked_add(size).ok_or("metadata 长度溢出")?;
        if end > self.bytes.len() {
            return Err("metadata 提前结束".into());
        }
        let value = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(value)
    }
}
