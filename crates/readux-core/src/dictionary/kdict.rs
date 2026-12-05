//! 纯 Rust `.kdict` (format v1 / schema v4) 挂载、按块按需解压与矩阵查询引擎。
//!
//! 可运行于浏览器 WASM（配合 OPFS `FileSystemSyncAccessHandle` 块读取回调）或桌面内存校验，
//! 不依赖 SQLite，且复用 `ExactExistenceIndex`、`adapters` 与 `target_source` 排序逻辑。

use super::{
    aggregate,
    exact_index::{hash_key128, ExactExistenceIndex, ExactKeyFingerprint},
    lookup_state,
    model::{DictEntry, DictionaryLookup, DictionaryLookupTiming, PosTag},
    presentation,
    target_source::{
        compatibility_redirect_target, is_kana_query, is_substantive, normalize_form,
        normalize_reading, ordered_dictionary_names, presentations_to_dict_entries, rank_entries,
        reading_candidates, target_meta_from_dict_entry, DictionaryTargetSource, TargetMetaEntry,
    },
};
use flate2::{
    read::{GzDecoder, ZlibDecoder},
    write::GzEncoder,
    Compression,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex};

const KDICT_MAGIC: &[u8; 8] = b"KDICT\0\x01\0";
const KIDX_CACHE_MAGIC: &[u8; 8] = b"RDXKIDX1";
const TARGET_META_WARM_MAGIC: &[u8; 8] = b"RDXTMW01";
const TARGET_META_WARM_VERSION: u32 = 1;
const SCHEMA_VERSION: u32 = 4;
const CANONICAL_ENTRY: u8 = 0;
const ALIAS_ENTRY: u8 = 1;

/// 解压块缓存上限：覆盖 4 本正式词典（总计 251 块）以避免冷态分析期反复回读抖动，
/// 空闲时可通过 `trim_block_cache` 主动收缩释放 WASM 线性内存。
const BLOCK_CACHE_CAP: usize = 256;
const PRESENTATION_CACHE_CAP: usize = 256;
const ENTRY_META_CACHE_CAP: usize = 32_768;
const TARGET_META_CACHE_CAP: usize = 32_768;
const TARGET_META_WARM_DEFAULT_LIMIT: usize = 16_384;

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
struct StrSpan {
    off: u32,
    len: u32,
}

impl StrSpan {
    const NONE: Self = Self {
        off: 0,
        len: u32::MAX,
    };

    #[inline]
    fn is_some(self) -> bool {
        self.len != u32::MAX
    }
}

/// 连续 UTF-8 字符串池：以单块连续缓冲区存储词条头词、读音与索引键，消除百万级独立 `String` 堆分配。
struct StringArena {
    buf: String,
}

impl StringArena {
    fn with_capacity(cap: usize) -> Self {
        Self {
            buf: String::with_capacity(cap),
        }
    }

    fn from_string(buf: String) -> Self {
        Self { buf }
    }

    #[inline]
    fn push(&mut self, value: &str) -> Result<StrSpan, String> {
        let off = u32::try_from(self.buf.len()).map_err(|_| "词典字符串池超出 4GiB 上限")?;
        let len = u32::try_from(value.len()).map_err(|_| "词典单个字符串过长")?;
        self.buf.push_str(value);
        Ok(StrSpan { off, len })
    }

    #[inline]
    fn push_opt(&mut self, value: Option<&str>) -> Result<StrSpan, String> {
        match value {
            Some(v) => self.push(v),
            None => Ok(StrSpan::NONE),
        }
    }

    #[inline]
    fn get(&self, span: StrSpan) -> &str {
        let start = span.off as usize;
        let end = start + span.len as usize;
        &self.buf[start..end]
    }

    #[inline]
    fn get_opt(&self, span: StrSpan) -> Option<&str> {
        span.is_some().then(|| self.get(span))
    }

    fn shrink_to_fit(&mut self) {
        self.buf.shrink_to_fit();
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct KeyBucket {
    hash: u64,
    key: StrSpan,
    head: u32,
    count: u32,
}

/// 基于字符串池与开放寻址哈希桶的只读一对多索引：构建期使用单向链表池追加，完成后压缩为紧凑 CSR 切片。
struct ArenaMultiMap<V: Copy> {
    buckets: Vec<u32>,
    keys: Vec<KeyBucket>,
    nodes: Vec<(V, u32)>,
    values: Vec<V>,
}

impl<V: Copy> ArenaMultiMap<V> {
    fn with_capacity(expected_keys: usize) -> Self {
        let target_buckets = ((expected_keys.max(16)) * 10 / 7).next_power_of_two();
        Self {
            buckets: vec![0; target_buckets],
            keys: Vec::with_capacity(expected_keys),
            nodes: Vec::with_capacity(expected_keys),
            values: Vec::new(),
        }
    }

    fn from_compacted(buckets: Vec<u32>, keys: Vec<KeyBucket>, values: Vec<V>) -> Self {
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

    fn insert(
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

    fn compact_with_sort<F>(&mut self, mut sort_slice: Option<F>)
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
    fn get(&self, arena: &StringArena, key: &str, hash: u64) -> &[V] {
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
    fn contains_key(&self, arena: &StringArena, key: &str, hash: u64) -> bool {
        !self.get(arena, key, hash).is_empty()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct KdictEntryRecord {
    headword: StrSpan,
    primary_form: StrSpan,
    primary_reading: StrSpan,
    block_id: u32,
    offset: u32,
    length: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct KdictKeyRef {
    entry_idx: u32,
    display_form: StrSpan,
    rank: u16,
    _pad: u16,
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
    arena: StringArena,
    entries: Vec<KdictEntryRecord>,
    blocks: Vec<BlockSpan>,
    by_headword: ArenaMultiMap<u32>,
    by_form_key: ArenaMultiMap<KdictKeyRef>,
    by_reading_key: ArenaMultiMap<KdictKeyRef>,
    aliases: ArenaMultiMap<StrSpan>,
    aliases_norm: ArenaMultiMap<StrSpan>,
    alias_keys_norm: ArenaMultiMap<StrSpan>,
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
        if header.format_version != 1 || header.schema_version != SCHEMA_VERSION {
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
        if header.format_version != 1 || header.schema_version != SCHEMA_VERSION {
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
    fn collect_exact_fingerprints(&self) -> Vec<ExactKeyFingerprint> {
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
}

/// 均摊 O(1) 有界缓存（以代次标记替代 `VecDeque::iter().position()` 的 O(N) 扫描）。
struct BoundedCache<K, V> {
    cap: usize,
    seq: u64,
    order: VecDeque<(K, u64)>,
    items: HashMap<K, (V, u64)>,
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> BoundedCache<K, V> {
    fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            seq: 0,
            order: VecDeque::new(),
            items: HashMap::new(),
        }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        let entry = self.items.get_mut(key)?;
        self.seq = self.seq.wrapping_add(1);
        entry.1 = self.seq;
        // 仅当队列未膨胀至 2 倍容量时记录刷新，均摊 O(1)。
        if self.order.len() < self.cap.saturating_mul(2) {
            self.order.push_back((key.clone(), self.seq));
        }
        Some(entry.0.clone())
    }

    fn insert(&mut self, key: K, val: V) {
        self.seq = self.seq.wrapping_add(1);
        let gen = self.seq;
        self.items.insert(key.clone(), (val, gen));
        self.order.push_back((key, gen));
        self.evict_to(self.cap);
    }

    fn evict_to(&mut self, max_items: usize) {
        while self.items.len() > max_items {
            let Some((candidate, gen)) = self.order.pop_front() else {
                // 极端情况下队列已耗尽，直接截断。
                if let Some(any_key) = self.items.keys().next().cloned() {
                    self.items.remove(&any_key);
                } else {
                    break;
                }
                continue;
            };
            let is_live = self
                .items
                .get(&candidate)
                .is_some_and(|(_, cur_gen)| *cur_gen == gen);
            if is_live {
                self.items.remove(&candidate);
            }
        }
    }
}

#[derive(Debug, Clone)]
struct CachedEntryOccurrenceMeta {
    occurrence_suffix: String,
    lexical: bool,
    normalized_match_forms: Vec<String>,
    normalized_reading_lookup: Option<String>,
    normalized_reading_identity: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct TargetMetaWarmSnapshot {
    version: u32,
    signature: String,
    entries: Vec<(String, u32, Vec<TargetMetaEntry>)>,
}

/// 词形级 `TargetMetaEntry` 内存缓存（支持高频热身快照序列化与跨 Worker 增量同步）。
pub struct TargetMetaCache {
    cap: usize,
    entries: HashMap<String, Arc<Vec<TargetMetaEntry>>>,
    hits: HashMap<String, u32>,
    order: VecDeque<String>,
    dirty_inserts: usize,
}

impl TargetMetaCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(64),
            entries: HashMap::with_capacity(4096),
            hits: HashMap::with_capacity(4096),
            order: VecDeque::with_capacity(4096),
            dirty_inserts: 0,
        }
    }

    #[inline]
    pub fn get(&mut self, key: &str) -> Option<Arc<Vec<TargetMetaEntry>>> {
        let value = self.entries.get(key)?.clone();
        if let Some(count) = self.hits.get_mut(key) {
            *count = count.saturating_add(1);
        }
        Some(value)
    }

    #[inline]
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn insert(&mut self, key: String, value: Arc<Vec<TargetMetaEntry>>, mark_dirty: bool) {
        if !self.entries.contains_key(&key) {
            self.order.push_back(key.clone());
            if mark_dirty {
                self.dirty_inserts += 1;
            }
        }
        self.entries.insert(key.clone(), value);
        *self.hits.entry(key).or_insert(0) += 1;
        while self.entries.len() > self.cap {
            if let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
                self.hits.remove(&expired);
            } else {
                break;
            }
        }
    }

    pub fn dirty_inserts(&self) -> usize {
        self.dirty_inserts
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.hits.clear();
        self.order.clear();
        self.dirty_inserts = 0;
    }

    /// 导出高频词热身快照（`RDXTMW01` + Gzip 压缩 MessagePack）。
    pub fn export_warm_bytes(
        &mut self,
        signature: &str,
        max_entries: usize,
    ) -> Result<Vec<u8>, String> {
        let mut ranked: Vec<(&String, u32, &Arc<Vec<TargetMetaEntry>>)> = self
            .entries
            .iter()
            .map(|(k, v)| (k, self.hits.get(k).copied().unwrap_or(1), v))
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        ranked.truncate(max_entries.max(1));
        let entries = ranked
            .into_iter()
            .map(|(k, h, v)| (k.clone(), h, (**v).clone()))
            .collect();
        let snapshot = TargetMetaWarmSnapshot {
            version: TARGET_META_WARM_VERSION,
            signature: signature.to_string(),
            entries,
        };
        let raw = rmp_serde::to_vec(&snapshot).map_err(|e| format!("序列化热身快照失败：{e}"))?;
        let mut encoder = GzEncoder::new(Vec::with_capacity(raw.len() / 2 + 16), Compression::fast());
        encoder
            .write_all(&raw)
            .map_err(|e| format!("压缩热身快照失败：{e}"))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("完成热身快照压缩失败：{e}"))?;
        let mut out = Vec::with_capacity(8 + compressed.len());
        out.extend_from_slice(TARGET_META_WARM_MAGIC);
        out.extend_from_slice(&compressed);
        self.dirty_inserts = 0;
        Ok(out)
    }

    /// 加载高频词热身快照，返回载入词条数。
    pub fn load_warm_bytes(
        &mut self,
        bytes: &[u8],
        expected_signature: &str,
    ) -> Result<usize, String> {
        if bytes.len() < 10 || &bytes[..8] != TARGET_META_WARM_MAGIC {
            return Err("热身快照魔数无效".into());
        }
        let mut decoder = GzDecoder::new(&bytes[8..]);
        let mut raw = Vec::new();
        decoder
            .read_to_end(&mut raw)
            .map_err(|e| format!("解压热身快照失败：{e}"))?;
        let snapshot: TargetMetaWarmSnapshot =
            rmp_serde::from_slice(&raw).map_err(|e| format!("解析热身快照失败：{e}"))?;
        if snapshot.version != TARGET_META_WARM_VERSION
            || snapshot.signature != expected_signature
        {
            return Err("热身快照版本或词典签名不匹配".into());
        }
        let mut loaded = 0usize;
        for (word, hit_count, list) in snapshot.entries {
            if self.entries.len() >= self.cap {
                break;
            }
            if !self.entries.contains_key(&word) {
                self.order.push_back(word.clone());
            }
            self.entries.insert(word.clone(), Arc::new(list));
            self.hits.insert(word, hit_count.max(1));
            loaded += 1;
        }
        Ok(loaded)
    }

    /// 编码一批词形元数据为紧凑 MessagePack 字节流，供跨 Worker 直连传输。
    pub fn encode_batch_bytes(
        batch: &HashMap<String, Arc<Vec<TargetMetaEntry>>>,
    ) -> Result<Vec<u8>, String> {
        let items: Vec<(&str, &[TargetMetaEntry])> = batch
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect();
        rmp_serde::to_vec(&items).map_err(|e| format!("编码元数据批次失败：{e}"))
    }

    /// 将跨 Worker 传回的 MessagePack 批次导入本地缓存。
    pub fn import_batch_bytes(&mut self, bytes: &[u8]) -> Result<usize, String> {
        let items: Vec<(String, Vec<TargetMetaEntry>)> =
            rmp_serde::from_slice(bytes).map_err(|e| format!("解码元数据批次失败：{e}"))?;
        let count = items.len();
        for (word, list) in items {
            self.insert(word, Arc::new(list), false);
        }
        Ok(count)
    }
}

/// 纯 Rust `.kdict` 引擎：支持在 WASM Worker 与桌面内存环境中无 SQLite 执行完整词典目标构建与查询。
pub struct KdictEngine {
    dicts: Vec<Arc<MountedKdict>>,
    exact_index: Option<ExactExistenceIndex>,
    block_reader: Arc<dyn KdictBlockReader>,
    block_cache: Mutex<BoundedCache<(usize, u32), Arc<Vec<u8>>>>,
    presentation_cache:
        Mutex<BoundedCache<(usize, i64, String), Arc<Vec<presentation::DictionaryPresentation>>>>,
    entry_meta_cache:
        Mutex<BoundedCache<(usize, u32, String), Arc<Vec<CachedEntryOccurrenceMeta>>>>,
    target_meta_cache: Mutex<TargetMetaCache>,
}

impl KdictEngine {
    pub fn new(dicts: Vec<Arc<MountedKdict>>, block_reader: Arc<dyn KdictBlockReader>) -> Self {
        Self::new_with_exact_index(dicts, block_reader, None)
    }

    /// 使用外部已加载的 `ExactExistenceIndex`（如 OPFS `exact-index.v1.bin`）或即时构建，
    /// 随后立即释放每本词典中的临时 `exact_fingerprints` 缓冲以降低线性内存占用。
    pub fn new_with_exact_index(
        dicts: Vec<Arc<MountedKdict>>,
        block_reader: Arc<dyn KdictBlockReader>,
        preloaded_exact_index: Option<ExactExistenceIndex>,
    ) -> Self {
        let exact_index = if let Some(idx) = preloaded_exact_index {
            Some(idx)
        } else {
            let owned_sources: Vec<Vec<ExactKeyFingerprint>> = dicts
                .iter()
                .map(|d| d.collect_exact_fingerprints())
                .collect();
            let refs: Vec<&[ExactKeyFingerprint]> =
                owned_sources.iter().map(|v| v.as_slice()).collect();
            ExactExistenceIndex::build_from_fingerprints(&refs)
        };
        for dict in &dicts {
            dict.clear_exact_fingerprints();
        }
        Self {
            dicts,
            exact_index,
            block_reader,
            block_cache: Mutex::new(BoundedCache::new(BLOCK_CACHE_CAP)),
            presentation_cache: Mutex::new(BoundedCache::new(PRESENTATION_CACHE_CAP)),
            entry_meta_cache: Mutex::new(BoundedCache::new(ENTRY_META_CACHE_CAP)),
            target_meta_cache: Mutex::new(TargetMetaCache::new(TARGET_META_CACHE_CAP)),
        }
    }

    pub fn from_bytes_bundles(bundles: Vec<(Vec<u8>, Option<String>)>) -> Result<Self, String> {
        let reader = Arc::new(MemoryBlockReader::new());
        let mut dicts = Vec::with_capacity(bundles.len());
        for (bytes, name_override) in bundles {
            let mounted = Arc::new(MountedKdict::from_bytes(&bytes, name_override.as_deref())?);
            reader.insert(mounted.header.bundle_id.clone(), Arc::new(bytes));
            dicts.push(mounted);
        }
        Ok(Self::new(dicts, reader))
    }

    pub fn len(&self) -> usize {
        self.dicts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dicts.is_empty()
    }

    pub fn bundle_ids(&self) -> Vec<String> {
        self.dicts
            .iter()
            .map(|d| d.header.bundle_id.clone())
            .collect()
    }

    /// 导出联合 `ExactExistenceIndex` 二进制快照（`RDXEX001`），供持久化至 OPFS 或传输给分析 Worker。
    pub fn export_exact_index_bytes(&self, signature: &str) -> Option<Vec<u8>> {
        self.exact_index
            .as_ref()
            .map(|idx| idx.to_bytes(signature))
    }

    /// 导出高频词 `TargetMeta` 热身快照（`RDXTMW01` + Gzip）。
    pub fn export_target_meta_warm_bytes(
        &self,
        signature: &str,
        max_entries: Option<usize>,
    ) -> Result<Vec<u8>, String> {
        let mut cache = self
            .target_meta_cache
            .lock()
            .map_err(|_| "target_meta_cache 锁异常")?;
        cache.export_warm_bytes(signature, max_entries.unwrap_or(TARGET_META_WARM_DEFAULT_LIMIT))
    }

    /// 载入高频词 `TargetMeta` 热身快照。
    pub fn load_target_meta_warm_bytes(
        &self,
        bytes: &[u8],
        expected_signature: &str,
    ) -> Result<usize, String> {
        let mut cache = self
            .target_meta_cache
            .lock()
            .map_err(|_| "target_meta_cache 锁异常")?;
        cache.load_warm_bytes(bytes, expected_signature)
    }

    pub fn dirty_target_meta_inserts(&self) -> usize {
        self.target_meta_cache
            .lock()
            .map(|c| c.dirty_inserts())
            .unwrap_or(0)
    }

    /// 主动收缩解压块缓存至指定上限，供空闲时回收 WASM 线性内存。
    pub fn trim_block_cache(&self, max_blocks: usize) {
        if let Ok(mut cache) = self.block_cache.lock() {
            cache.evict_to(max_blocks);
        }
    }

    /// 批量解析指定词形的 `TargetMetaEntry` 并编码为紧凑 MessagePack 字节流，供分析 Worker 直连拉取。
    pub fn resolve_target_meta_batch_bytes(&self, words: &[String]) -> Result<Vec<u8>, String> {
        let set: HashSet<String> = words.iter().cloned().collect();
        let resolved = self.lookup_target_metadata_batch(&set);
        TargetMetaCache::encode_batch_bytes(&resolved)
    }

    pub fn load_entry(&self, entry_key: &str) -> Result<Vec<DictEntry>, String> {
        let (name, id) = entry_key.rsplit_once('\u{1f}').ok_or("词条引用无效")?;
        let entry_id: i64 = id.parse().map_err(|_| "词条引用无效")?;
        let dict_idx = self
            .dicts
            .iter()
            .position(|d| d.display_name == name)
            .ok_or("词典已更新，请重新查询")?;
        let entry_idx = usize::try_from(entry_id - 1).map_err(|_| "词条引用无效")?;
        let dict = &self.dicts[dict_idx];
        let rec = dict.entries.get(entry_idx).ok_or("词条不存在")?;
        let primary_form = dict.arena.get(rec.primary_form).to_string();
        let mut timing = DictionaryLookupTiming::default();
        let entries = self.materialize_record(
            dict_idx,
            entry_idx as u32,
            rec,
            &primary_form,
            "exact_form",
            &mut timing,
        );
        if entries.is_empty() {
            return Err("词条内容读取失败".into());
        }
        Ok(entries)
    }

    fn load_block(
        &self,
        dict_idx: usize,
        block_id: u32,
        timing: &mut DictionaryLookupTiming,
    ) -> Option<Arc<Vec<u8>>> {
        let key = (dict_idx, block_id);
        let cached = self.block_cache.lock().ok().and_then(|mut c| c.get(&key));
        if let Some(b) = cached {
            timing.definition_cache_hits += 1;
            return Some(b);
        }
        timing.definition_cache_misses += 1;
        let dict = &self.dicts[dict_idx];
        let span = dict.block_span(block_id)?;
        let compressed = self
            .block_reader
            .read_compressed_block(
                &dict.header.bundle_id,
                span.file_offset,
                span.compressed_size,
            )
            .ok()?;
        let mut decoder = ZlibDecoder::new(compressed.as_slice());
        let mut decoded = Vec::with_capacity(span.uncompressed_size as usize);
        decoder.read_to_end(&mut decoded).ok()?;
        if decoded.len() != span.uncompressed_size as usize {
            return None;
        }
        let arc = Arc::new(decoded);
        if let Ok(mut c) = self.block_cache.lock() {
            c.insert(key, arc.clone());
        }
        Some(arc)
    }

    fn load_definition(
        &self,
        dict_idx: usize,
        rec: &KdictEntryRecord,
        timing: &mut DictionaryLookupTiming,
    ) -> Option<String> {
        let block = self.load_block(dict_idx, rec.block_id, timing)?;
        let start = rec.offset as usize;
        let end = start.checked_add(rec.length as usize)?;
        let slice = block.get(start..end)?;
        String::from_utf8(slice.to_vec()).ok()
    }

    fn materialize_record(
        &self,
        dict_idx: usize,
        entry_idx: u32,
        rec: &KdictEntryRecord,
        indexed_headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let dict = &self.dicts[dict_idx];
        let entry_id = (entry_idx as i64) + 1;
        let cache_key = (dict_idx, entry_id, indexed_headword.to_string());
        let cached_pres = self
            .presentation_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get(&cache_key));
        let structured_reading = dict.arena.get_opt(rec.primary_reading);
        if let Some(pres) = cached_pres {
            return presentations_to_dict_entries(
                &dict.display_name,
                entry_id,
                indexed_headword,
                "",
                structured_reading,
                match_type,
                true,
                (*pres).clone(),
            );
        }
        let Some(definition) = self.load_definition(dict_idx, rec, timing) else {
            return Vec::new();
        };
        let raw_headword = dict.arena.get(rec.headword);
        let pres = presentation::present(
            &dict.display_name,
            indexed_headword,
            raw_headword,
            structured_reading,
            &definition,
        );
        let arc_pres = Arc::new(pres.clone());
        if let Ok(mut c) = self.presentation_cache.lock() {
            c.insert(cache_key, arc_pres);
        }
        presentations_to_dict_entries(
            &dict.display_name,
            entry_id,
            indexed_headword,
            &definition,
            structured_reading,
            match_type,
            true,
            pres,
        )
    }

    fn query_form_key_in_dict(
        &self,
        dict_idx: usize,
        norm_key: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let dict = &self.dicts[dict_idx];
        let hash = hash_key128(norm_key).0;
        let refs = dict.by_form_key.get(&dict.arena, norm_key, hash);
        if refs.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for key_ref in refs {
            let rec = &dict.entries[key_ref.entry_idx as usize];
            let indexed_hw = dict.arena.get_opt(key_ref.display_form).unwrap_or(norm_key);
            out.extend(self.materialize_record(
                dict_idx,
                key_ref.entry_idx,
                rec,
                indexed_hw,
                match_type,
                timing,
            ));
        }
        out
    }

    fn query_reading_key_in_dict(
        &self,
        dict_idx: usize,
        norm_reading: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let dict = &self.dicts[dict_idx];
        let hash = hash_key128(norm_reading).0;
        let refs = dict.by_reading_key.get(&dict.arena, norm_reading, hash);
        if refs.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for key_ref in refs {
            let rec = &dict.entries[key_ref.entry_idx as usize];
            let primary_form = dict.arena.get(rec.primary_form);
            out.extend(self.materialize_record(
                dict_idx,
                key_ref.entry_idx,
                rec,
                primary_form,
                match_type,
                timing,
            ));
        }
        out
    }

    fn query_exact_headword_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let dict = &self.dicts[dict_idx];
        let hash = hash_key128(headword).0;
        let indices = dict.by_headword.get(&dict.arena, headword, hash);
        if indices.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for &idx in indices {
            let rec = &dict.entries[idx as usize];
            let primary_form = dict.arena.get(rec.primary_form);
            out.extend(self.materialize_record(
                dict_idx,
                idx,
                rec,
                primary_form,
                match_type,
                timing,
            ));
        }
        out
    }

    fn lookup_exact_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        if match_type == "explicit_alias" && (headword.contains('【') || headword.contains('〖')) {
            let results =
                self.query_exact_headword_in_dict(dict_idx, headword, match_type, timing);
            if !results.is_empty() {
                return results;
            }
        }
        let mut results = self.query_form_key_in_dict(
            dict_idx,
            &normalize_form(headword),
            match_type,
            timing,
        );
        if results.is_empty() {
            results = self.query_exact_headword_in_dict(dict_idx, headword, match_type, timing);
        }
        results
    }

    /// 仅在纯内存索引中解析命中的 `(entry_idx, indexed_headword)` 引用，不触发任何块读取。
    fn resolve_exact_refs_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        norm_opt: Option<&str>,
        is_explicit_alias: bool,
        allow_form_key: bool,
        allow_headword: bool,
        out: &mut Vec<(u32, String)>,
    ) {
        let dict = &self.dicts[dict_idx];
        let start_len = out.len();
        if is_explicit_alias && (headword.contains('【') || headword.contains('〖')) {
            let h_hash = hash_key128(headword).0;
            let indices = dict.by_headword.get(&dict.arena, headword, h_hash);
            if !indices.is_empty() {
                for &idx in indices {
                    let rec = &dict.entries[idx as usize];
                    out.push((idx, dict.arena.get(rec.primary_form).to_string()));
                }
                return;
            }
        }
        if allow_form_key {
            let norm_owned;
            let norm = match norm_opt {
                Some(n) => n,
                None => {
                    norm_owned = normalize_form(headword);
                    &norm_owned
                }
            };
            let f_hash = hash_key128(norm).0;
            let refs = dict.by_form_key.get(&dict.arena, norm, f_hash);
            for key_ref in refs {
                let indexed_hw = dict
                    .arena
                    .get_opt(key_ref.display_form)
                    .unwrap_or(norm)
                    .to_string();
                out.push((key_ref.entry_idx, indexed_hw));
            }
        }
        if out.len() == start_len && allow_headword {
            let h_hash = hash_key128(headword).0;
            let indices = dict.by_headword.get(&dict.arena, headword, h_hash);
            for &idx in indices {
                let rec = &dict.entries[idx as usize];
                out.push((idx, dict.arena.get(rec.primary_form).to_string()));
            }
        }
    }

    fn redirect_targets_in_dict(&self, dict_idx: usize, headword: &str) -> Vec<String> {
        let norm = normalize_form(headword);
        self.redirect_targets_in_dict_norm(dict_idx, headword, &norm)
    }

    fn redirect_targets_in_dict_norm(
        &self,
        dict_idx: usize,
        headword: &str,
        norm: &str,
    ) -> Vec<String> {
        let dict = &self.dicts[dict_idx];
        let mut targets = Vec::new();
        for &span in dict.aliases.get(&dict.arena, headword, hash_key128(headword).0) {
            targets.push(dict.arena.get(span).to_string());
        }
        let norm_hash = hash_key128(norm).0;
        for &span in dict.aliases_norm.get(&dict.arena, norm, norm_hash) {
            targets.push(dict.arena.get(span).to_string());
        }
        for &span in dict.alias_keys_norm.get(&dict.arena, norm, norm_hash) {
            targets.push(dict.arena.get(span).to_string());
        }
        targets.sort();
        targets.dedup();
        targets
    }

    /// 在给定已解压块上执行轻量元数据提取（跳过 `ammonia` HTML 清洗），返回 `CachedEntryOccurrenceMeta` 列表。
    fn extract_entry_meta_from_block(
        &self,
        dict_idx: usize,
        entry_idx: u32,
        indexed_headword: &str,
        block: &[u8],
    ) -> Vec<CachedEntryOccurrenceMeta> {
        let dict = &self.dicts[dict_idx];
        let rec = &dict.entries[entry_idx as usize];
        let start = rec.offset as usize;
        let Some(end) = start.checked_add(rec.length as usize) else {
            return Vec::new();
        };
        let Some(slice) = block.get(start..end) else {
            return Vec::new();
        };
        let Ok(definition) = std::str::from_utf8(slice) else {
            return Vec::new();
        };
        let raw_headword = dict.arena.get(rec.headword);
        let structured_reading = dict.arena.get_opt(rec.primary_reading);
        let entry_id = (entry_idx as i64) + 1;
        let pres_list = presentation::present_for_meta(
            &dict.display_name,
            indexed_headword,
            raw_headword,
            structured_reading,
            definition,
        );
        let mut out = Vec::with_capacity(pres_list.len());
        for pres in pres_list {
            let occurrence_suffix = pres.occurrence_suffix.clone();
            let entries = presentations_to_dict_entries(
                &dict.display_name,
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
                out.push(CachedEntryOccurrenceMeta {
                    occurrence_suffix: occurrence_suffix.clone(),
                    lexical: meta.lexical,
                    normalized_match_forms: meta.normalized_match_forms,
                    normalized_reading_lookup: meta.normalized_reading_lookup,
                    normalized_reading_identity: meta.normalized_reading_identity,
                });
            }
        }
        out
    }
}

impl DictionaryTargetSource for KdictEngine {
    fn names(&self) -> Vec<String> {
        self.dicts.iter().map(|d| d.display_name.clone()).collect()
    }

    fn contains_exact_batch(&self, words: &HashSet<String>) -> HashSet<String> {
        let mut matched = HashSet::with_capacity(words.len());
        if let Some(index) = &self.exact_index {
            for word in words {
                let norm = normalize_form(word);
                if index.route(word, &norm).any() {
                    matched.insert(word.clone());
                }
            }
            return matched;
        }
        for word in words {
            let norm = normalize_form(word);
            let w_hash = hash_key128(word).0;
            let n_hash = hash_key128(&norm).0;
            let found = self.dicts.iter().any(|d| {
                d.by_form_key.contains_key(&d.arena, &norm, n_hash)
                    || d.by_headword.contains_key(&d.arena, word, w_hash)
                    || d.aliases.contains_key(&d.arena, word, w_hash)
                    || d.aliases_norm.contains_key(&d.arena, &norm, n_hash)
                    || d.alias_keys_norm.contains_key(&d.arena, &norm, n_hash)
            });
            if found {
                matched.insert(word.clone());
            }
        }
        matched
    }

    fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
        let mut result = HashMap::with_capacity(words.len());
        let mut missing_words: Vec<(String, String, Option<super::exact_index::ExactRouteMask>)> =
            Vec::new();

        // 阶段 0：查询词形级缓存 + Layer 1 路由位图过滤未收录词
        if let Ok(mut cache) = self.target_meta_cache.lock() {
            let mut empty_misses: Vec<String> = Vec::new();
            for word in words {
                if let Some(cached) = cache.get(word) {
                    result.insert(word.clone(), cached);
                    continue;
                }
                let norm = normalize_form(word);
                if let Some(index) = &self.exact_index {
                    let mask = index.route(word, &norm);
                    if !mask.any() {
                        empty_misses.push(word.clone());
                        continue;
                    }
                    missing_words.push((word.clone(), norm, Some(mask)));
                } else {
                    missing_words.push((word.clone(), norm, None));
                }
            }
            if !empty_misses.is_empty() {
                let empty = Arc::new(Vec::new());
                for word in empty_misses {
                    result.insert(word.clone(), empty.clone());
                    cache.insert(word, empty.clone(), false);
                }
            }
        } else {
            for word in words {
                let norm = normalize_form(word);
                let mask = self.exact_index.as_ref().map(|idx| idx.route(word, &norm));
                if mask.is_some_and(|m| !m.any()) {
                    result.insert(word.clone(), Arc::new(Vec::new()));
                } else {
                    missing_words.push((word.clone(), norm, mask));
                }
            }
        }

        if missing_words.is_empty() {
            return result;
        }

        // 阶段 1：纯内存索引解析（按 dict_idx 路由位图严格剪枝），收集每个词关联的 (dict_idx, entry_idx, indexed_hw, is_explicit_alias)
        struct WordRefPlan {
            word: String,
            refs: Vec<(usize, u32, String, bool)>,
        }
        let mut plans: Vec<WordRefPlan> = Vec::with_capacity(missing_words.len());
        let mut unique_needed: HashMap<(usize, u32, String), Option<Arc<Vec<CachedEntryOccurrenceMeta>>>> =
            HashMap::new();
        let mut tmp_refs: Vec<(u32, String)> = Vec::new();

        for (word, norm, route_mask) in missing_words {
            let mut refs = Vec::new();
            for dict_idx in 0..self.dicts.len() {
                let allow_direct_key = route_mask.map_or(true, |m| m.has_direct_key(dict_idx));
                let allow_direct_hw = route_mask.map_or(true, |m| m.has_direct_headword(dict_idx));
                if allow_direct_key || allow_direct_hw {
                    tmp_refs.clear();
                    self.resolve_exact_refs_in_dict(
                        dict_idx,
                        &word,
                        Some(&norm),
                        false,
                        allow_direct_key,
                        allow_direct_hw,
                        &mut tmp_refs,
                    );
                    for (entry_idx, indexed_hw) in tmp_refs.drain(..) {
                        unique_needed
                            .entry((dict_idx, entry_idx, indexed_hw.clone()))
                            .or_insert(None);
                        refs.push((dict_idx, entry_idx, indexed_hw, false));
                    }
                }
                if route_mask.map_or(true, |m| m.has_alias(dict_idx)) {
                    for target in self.redirect_targets_in_dict_norm(dict_idx, &word, &norm) {
                        tmp_refs.clear();
                        self.resolve_exact_refs_in_dict(
                            dict_idx,
                            &target,
                            None,
                            true,
                            true,
                            true,
                            &mut tmp_refs,
                        );
                        for (entry_idx, indexed_hw) in tmp_refs.drain(..) {
                            unique_needed
                                .entry((dict_idx, entry_idx, indexed_hw.clone()))
                                .or_insert(None);
                            refs.push((dict_idx, entry_idx, indexed_hw, true));
                        }
                    }
                }
            }
            plans.push(WordRefPlan { word, refs });
        }

        // 阶段 2：先查词条级 entry_meta_cache，仅将未命中词条按 (dict_idx, block_id, offset) 排序批量读取解压
        let mut to_extract: Vec<(usize, u32, u32, u32, String)> = Vec::new();
        if let Ok(mut entry_cache) = self.entry_meta_cache.lock() {
            for (key, slot) in unique_needed.iter_mut() {
                if let Some(hit) = entry_cache.get(key) {
                    *slot = Some(hit);
                } else {
                    let rec = &self.dicts[key.0].entries[key.1 as usize];
                    to_extract.push((key.0, rec.block_id, rec.offset, key.1, key.2.clone()));
                }
            }
        } else {
            for key in unique_needed.keys() {
                let rec = &self.dicts[key.0].entries[key.1 as usize];
                to_extract.push((key.0, rec.block_id, rec.offset, key.1, key.2.clone()));
            }
        }

        if !to_extract.is_empty() {
            to_extract.sort_unstable_by_key(|item| (item.0, item.1, item.2));
            let mut timing = DictionaryLookupTiming::default();
            let mut cur_block_key: Option<(usize, u32)> = None;
            let mut cur_block_data: Option<Arc<Vec<u8>>> = None;
            let mut newly_extracted: Vec<((usize, u32, String), Arc<Vec<CachedEntryOccurrenceMeta>>)> =
                Vec::with_capacity(to_extract.len());

            for (dict_idx, block_id, _offset, entry_idx, indexed_hw) in to_extract {
                if cur_block_key != Some((dict_idx, block_id)) {
                    cur_block_key = Some((dict_idx, block_id));
                    cur_block_data = self.load_block(dict_idx, block_id, &mut timing);
                }
                let extracted = if let Some(ref block) = cur_block_data {
                    self.extract_entry_meta_from_block(dict_idx, entry_idx, &indexed_hw, block)
                } else {
                    Vec::new()
                };
                let arc = Arc::new(extracted);
                let cache_key = (dict_idx, entry_idx, indexed_hw);
                if let Some(slot) = unique_needed.get_mut(&cache_key) {
                    *slot = Some(arc.clone());
                }
                newly_extracted.push((cache_key, arc));
            }

            if let Ok(mut entry_cache) = self.entry_meta_cache.lock() {
                for (k, v) in newly_extracted {
                    entry_cache.insert(k, v);
                }
            }
        }

        // 阶段 3：按词组装 TargetMetaEntry 列表（精确去重 occurrence）并写回 target_meta_cache
        let mut to_cache: Vec<(String, Arc<Vec<TargetMetaEntry>>)> =
            Vec::with_capacity(plans.len());
        for plan in plans {
            let mut out = Vec::new();
            let mut seen: HashSet<(usize, u32, String)> = HashSet::new();
            for (dict_idx, entry_idx, indexed_hw, is_explicit_alias) in plan.refs {
                let Some(Some(metas)) = unique_needed.get(&(dict_idx, entry_idx, indexed_hw))
                else {
                    continue;
                };
                for m in metas.iter() {
                    if !seen.insert((dict_idx, entry_idx, m.occurrence_suffix.clone())) {
                        continue;
                    }
                    out.push(TargetMetaEntry {
                        is_explicit_alias,
                        lexical: m.lexical,
                        normalized_match_forms: if is_explicit_alias {
                            Vec::new()
                        } else {
                            m.normalized_match_forms.clone()
                        },
                        normalized_reading_lookup: m.normalized_reading_lookup.clone(),
                        normalized_reading_identity: m.normalized_reading_identity.clone(),
                    });
                }
            }
            let arc = Arc::new(out);
            result.insert(plan.word.clone(), arc.clone());
            to_cache.push((plan.word, arc));
        }

        if let Ok(mut cache) = self.target_meta_cache.lock() {
            for (word, arc) in to_cache {
                cache.insert(word, arc, true);
            }
        }

        result
    }

    fn lookup_profiled_with_pos(
        &self,
        headword: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        let mut timing = DictionaryLookupTiming::default();
        if headword.is_empty() {
            return (Vec::new(), timing);
        }
        let effective_reading = reading
            .filter(|value| !value.is_empty() && *value != "*")
            .or_else(|| is_kana_query(headword).then_some(headword));
        let normalized_reading = effective_reading.map(normalize_reading);
        let mut direct = Vec::new();
        let mut seen = HashSet::new();
        let normalized_headword = normalize_form(headword);
        let route_mask = self
            .exact_index
            .as_ref()
            .map(|idx| idx.route(headword, &normalized_headword));

        for dict_idx in 0..self.dicts.len() {
            let direct_in_dict = if route_mask.map_or(true, |m| m.has_direct(dict_idx)) {
                self.lookup_exact_in_dict(dict_idx, headword, "exact_form", &mut timing)
            } else {
                Vec::new()
            };
            let has_content = direct_in_dict.iter().any(|entry| {
                is_substantive(entry)
                    && lookup_state::entry_matches_reading(entry, effective_reading)
            });
            for entry in direct_in_dict.iter().cloned() {
                if seen.insert(entry.occurrence_id.clone()) {
                    direct.push(entry);
                }
            }
            let mut targets = if route_mask.map_or(true, |m| m.has_alias(dict_idx)) {
                self.redirect_targets_in_dict(dict_idx, headword)
            } else {
                Vec::new()
            };
            for target in direct_in_dict
                .iter()
                .flat_map(|entry| &entry.links)
                .filter(|link| matches!(link.relation.as_str(), "candidate" | "redirect"))
                .map(|link| link.target.clone())
            {
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
            let mut alias_entries = Vec::new();
            for target in targets {
                alias_entries.extend(self.lookup_exact_in_dict(
                    dict_idx,
                    &target,
                    "explicit_alias",
                    &mut timing,
                ));
            }
            let has_compatible_alias = alias_entries.iter().any(|entry| {
                is_substantive(entry)
                    && lookup_state::entry_matches_reading(entry, effective_reading)
            });
            for entry in alias_entries {
                if seen.insert(entry.occurrence_id.clone()) {
                    direct.push(entry);
                }
            }
            if has_content || has_compatible_alias {
                continue;
            }
            if let Some(reading) = effective_reading.filter(|_| {
                headword
                    .chars()
                    .last()
                    .is_some_and(|ch| is_kana_query(&ch.to_string()))
            }) {
                for candidate in reading_candidates(headword, reading) {
                    let reading_entries = self.query_reading_key_in_dict(
                        dict_idx,
                        &candidate,
                        "reading_fallback",
                        &mut timing,
                    );
                    let found = !reading_entries.is_empty();
                    for entry in reading_entries {
                        if seen.insert(entry.occurrence_id.clone()) {
                            direct.push(entry);
                        }
                    }
                    if found {
                        break;
                    }
                }
            }
        }
        if direct.is_empty() {
            if let Some(target) = compatibility_redirect_target(headword) {
                for dict_idx in 0..self.dicts.len() {
                    let mut entries = self.query_form_key_in_dict(
                        dict_idx,
                        &normalize_form(target),
                        "compatibility_alias",
                        &mut timing,
                    );
                    if entries.is_empty() {
                        entries = self.query_exact_headword_in_dict(
                            dict_idx,
                            target,
                            "compatibility_alias",
                            &mut timing,
                        );
                    }
                    direct.extend(entries);
                }
            }
        }
        rank_entries(&mut direct, headword, normalized_reading.as_deref(), pos);
        timing.entries = direct.len();
        (direct, timing)
    }

    fn lookup_exact_form_profiled_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        let mut timing = DictionaryLookupTiming::default();
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let alias_reading = reading
            .filter(|value| !value.is_empty() && *value != "*")
            .or_else(|| is_kana_query(form).then_some(form));
        let normalized_form = normalize_form(form);
        let route_mask = self
            .exact_index
            .as_ref()
            .map(|idx| idx.route(form, &normalized_form));

        for dict_idx in 0..self.dicts.len() {
            if route_mask.map_or(true, |m| m.has_direct(dict_idx)) {
                for entry in
                    self.lookup_exact_in_dict(dict_idx, form, "exact_form", &mut timing)
                {
                    if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                        entries.push(entry);
                    }
                }
            }
            if route_mask.map_or(true, |m| m.has_alias(dict_idx)) {
                for target in self.redirect_targets_in_dict(dict_idx, form) {
                    for mut entry in self.lookup_exact_in_dict(
                        dict_idx,
                        &target,
                        "explicit_alias",
                        &mut timing,
                    ) {
                        if !is_substantive(&entry)
                            || !lookup_state::entry_matches_reading(&entry, alias_reading)
                            || !seen.insert(entry.occurrence_id.clone())
                        {
                            continue;
                        }
                        if let Some(evidence) = entry.match_evidence.as_mut() {
                            evidence.query_form = form.to_string();
                        }
                        entries.push(entry);
                    }
                }
            }
        }
        let normalized_reading = alias_reading.map(normalize_reading);
        rank_entries(&mut entries, form, normalized_reading.as_deref(), pos);
        timing.entries = entries.len();
        (entries, timing)
    }

    fn lookup_matrix_profiled(
        &self,
        query: &str,
        observed_form: Option<&str>,
        reading: Option<&str>,
        pos: Option<&PosTag>,
        selected_form: Option<&str>,
        priority_list: &[String],
    ) -> DictionaryLookup {
        let effective_reading = reading
            .filter(|value| !value.is_empty() && *value != "*")
            .or_else(|| is_kana_query(query).then_some(query));
        let (discovery_entries, mut timing) =
            self.lookup_profiled_with_pos(query, effective_reading, pos);
        let dictionary_names = ordered_dictionary_names(self.names(), priority_list);
        let mut seeds = lookup_state::collect_form_seeds(
            query,
            observed_form,
            effective_reading,
            &discovery_entries,
        );
        for seed in &mut seeds {
            seed.available_dictionary_names.clear();
            for dict in &self.dicts {
                let mut available = discovery_entries.iter().any(|entry| {
                    entry.dict_name == dict.display_name
                        && is_substantive(entry)
                        && lookup_state::entry_matches_reading(entry, effective_reading)
                        && lookup_state::entry_matches_form(entry, &seed.display_form)
                });
                if !available {
                    for variant in &seed.variants {
                        let norm = normalize_form(&variant.surface_form);
                        let direct_hit = dict.by_form_key.contains_key(
                            &dict.arena,
                            &norm,
                            hash_key128(&norm).0,
                        ) || dict.by_headword.contains_key(
                            &dict.arena,
                            &variant.surface_form,
                            hash_key128(&variant.surface_form).0,
                        );
                        if direct_hit {
                            available = true;
                            break;
                        }
                    }
                }
                if available && !seed.available_dictionary_names.contains(&dict.display_name) {
                    seed.available_dictionary_names.push(dict.display_name.clone());
                }
            }
        }
        let forms = lookup_state::build_form_groups(seeds, &dictionary_names);
        let preferred = selected_form.or_else(|| {
            is_kana_query(query)
                .then(|| {
                    forms
                        .iter()
                        .find(|form| form.dictionaries.iter().any(|d| d.available))
                        .map(|form| form.form_id.as_str())
                })
                .flatten()
        });
        let selected_form_id = lookup_state::selected_form_id(&forms, preferred);
        let mut entries = Vec::new();
        if let Some(active_form) = lookup_state::selected_form(&forms, selected_form_id.as_deref())
        {
            let mut seen = HashSet::new();
            let mut exact_entries = Vec::new();
            for variant in &active_form.variants {
                let (variant_entries, exact_timing) = self.lookup_exact_form_profiled_with_pos(
                    &variant.surface_form,
                    effective_reading,
                    pos,
                );
                timing.redirect_ms += exact_timing.redirect_ms;
                timing.sqlite_ms += exact_timing.sqlite_ms;
                timing.definition_ms += exact_timing.definition_ms;
                timing.presentation_ms += exact_timing.presentation_ms;
                timing.definition_cache_hits += exact_timing.definition_cache_hits;
                timing.definition_cache_misses += exact_timing.definition_cache_misses;
                exact_entries.extend(variant_entries);
            }
            for entry in exact_entries
                .into_iter()
                .chain(discovery_entries.iter().cloned())
                .filter(|entry| {
                    is_substantive(entry)
                        && lookup_state::entry_matches_reading(entry, effective_reading)
                        && lookup_state::entry_matches_form(entry, &active_form.display_form)
                })
            {
                if seen.insert(entry.occurrence_id.clone()) {
                    entries.push(entry);
                }
            }
            let normalized_reading = effective_reading.map(normalize_reading);
            rank_entries(&mut entries, query, normalized_reading.as_deref(), pos);
        }
        entries = aggregate::sort_definitions(entries, priority_list);
        timing.entries = entries.len();
        lookup_state::build_lookup(
            query,
            observed_form,
            reading,
            pos,
            selected_form_id,
            "contextual",
            forms,
            dictionary_names,
            entries,
            Some(timing),
        )
    }
}

/// 面向 Analysis Worker 池的轻量只读词典元数据后端：
/// 不挂载任何 `.kdict` 与 OPFS 句柄，仅常驻 `ExactExistenceIndex`（约十余 MB）与 `TargetMetaCache`，
/// 缺失词通过跨 Worker 直连通道向 Dict Worker 批量拉取后本地缓存。
pub struct LightweightTargetSource {
    dict_names: Vec<String>,
    exact_index: Option<ExactExistenceIndex>,
    target_meta_cache: Mutex<TargetMetaCache>,
}

impl LightweightTargetSource {
    pub fn new() -> Self {
        Self {
            dict_names: Vec::new(),
            exact_index: None,
            target_meta_cache: Mutex::new(TargetMetaCache::new(TARGET_META_CACHE_CAP)),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.exact_index.is_some()
    }

    pub fn configure(
        &mut self,
        dict_names: Vec<String>,
        exact_index: Option<ExactExistenceIndex>,
    ) {
        self.dict_names = dict_names;
        self.exact_index = exact_index;
        if let Ok(mut cache) = self.target_meta_cache.lock() {
            cache.clear();
        }
    }

    pub fn load_warm_bytes(&self, bytes: &[u8], expected_signature: &str) -> Result<usize, String> {
        let mut cache = self
            .target_meta_cache
            .lock()
            .map_err(|_| "target_meta_cache 锁异常")?;
        cache.load_warm_bytes(bytes, expected_signature)
    }

    pub fn import_batch_bytes(&self, bytes: &[u8]) -> Result<usize, String> {
        let mut cache = self
            .target_meta_cache
            .lock()
            .map_err(|_| "target_meta_cache 锁异常")?;
        cache.import_batch_bytes(bytes)
    }

    /// 找出词典中存在但尚未进入本地 `target_meta_cache` 的词形列表；未收录词直接缓存空切片。
    pub fn find_missing_words(&self, words: &HashSet<String>) -> Vec<String> {
        let mut missing = Vec::new();
        let Ok(mut cache) = self.target_meta_cache.lock() else {
            return words.iter().cloned().collect();
        };
        let empty = Arc::new(Vec::new());
        for word in words {
            if cache.contains_key(word) {
                continue;
            }
            if let Some(index) = &self.exact_index {
                let norm = normalize_form(word);
                if !index.route(word, &norm).any() {
                    cache.insert(word.clone(), empty.clone(), false);
                    continue;
                }
            }
            missing.push(word.clone());
        }
        missing
    }
}

impl Default for LightweightTargetSource {
    fn default() -> Self {
        Self::new()
    }
}

impl DictionaryTargetSource for LightweightTargetSource {
    fn names(&self) -> Vec<String> {
        self.dict_names.clone()
    }

    fn contains_exact_batch(&self, words: &HashSet<String>) -> HashSet<String> {
        let mut matched = HashSet::with_capacity(words.len());
        if let Some(index) = &self.exact_index {
            for word in words {
                let norm = normalize_form(word);
                if index.route(word, &norm).any() {
                    matched.insert(word.clone());
                }
            }
        }
        matched
    }

    fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
        let mut out = HashMap::with_capacity(words.len());
        let empty = Arc::new(Vec::new());
        if let Ok(mut cache) = self.target_meta_cache.lock() {
            for word in words {
                if let Some(hit) = cache.get(word) {
                    out.insert(word.clone(), hit);
                } else {
                    out.insert(word.clone(), empty.clone());
                }
            }
        }
        out
    }

    fn lookup_matrix_profiled(
        &self,
        query: &str,
        observed_form: Option<&str>,
        reading: Option<&str>,
        pos: Option<&PosTag>,
        selected_form: Option<&str>,
        priority_list: &[String],
    ) -> DictionaryLookup {
        let dictionary_names = ordered_dictionary_names(self.names(), priority_list);
        lookup_state::build_lookup(
            query,
            observed_form,
            reading,
            pos,
            selected_form.map(str::to_string),
            "contextual",
            Vec::new(),
            dictionary_names,
            Vec::new(),
            None,
        )
    }

    fn lookup_profiled_with_pos(
        &self,
        _headword: &str,
        _reading: Option<&str>,
        _pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        (Vec::new(), DictionaryLookupTiming::default())
    }

    fn lookup_exact_form_profiled_with_pos(
        &self,
        _form: &str,
        _reading: Option<&str>,
        _pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        (Vec::new(), DictionaryLookupTiming::default())
    }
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
