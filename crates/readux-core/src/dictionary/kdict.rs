//! 纯 Rust `.kdict` (format v1 / schema v4) 挂载、按块按需解压与矩阵查询引擎。
//!
//! 可运行于浏览器 WASM（配合 OPFS `FileSystemSyncAccessHandle` 块读取回调）或桌面内存校验，
//! 不依赖 SQLite，且复用 `ExactExistenceIndex`、`adapters` 与 `target_source` 排序逻辑。

use super::{
    aggregate,
    exact_index::{hash_key128, ExactExistenceIndex, ExactKeyFingerprint},
    lookup_state,
    model::{DictEntry, DictionaryLookup, DictionaryLookupTiming, PosTag},
    target_source::{
        adapt_entry_to_dict_entries, compatibility_redirect_target, is_kana_query, is_substantive,
        normalize_form, normalize_reading, ordered_dictionary_names, rank_entries,
        reading_candidates, target_meta_from_dict_entry, DictionaryTargetSource, TargetMetaEntry,
    },
};
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

const KDICT_MAGIC: &[u8; 8] = b"KDICT\0\x01\0";
const SCHEMA_VERSION: u32 = 4;
const CANONICAL_ENTRY: u8 = 0;
const ALIAS_ENTRY: u8 = 1;
const BLOCK_CACHE_CAP: usize = 64;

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

#[derive(Debug, Clone)]
pub struct BlockSpan {
    pub file_offset: u64,
    pub uncompressed_size: u32,
    pub compressed_size: u32,
}

#[derive(Debug, Clone)]
struct KdictEntryRecord {
    entry_id: i64,
    headword: String,
    primary_form: String,
    primary_reading: Option<String>,
    block_id: u32,
    offset: u32,
    length: u32,
}

#[derive(Debug, Clone)]
struct KdictKeyRef {
    entry_idx: usize,
    display_form: Option<String>,
    rank: u16,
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
    entries: Vec<KdictEntryRecord>,
    blocks: Vec<BlockSpan>,
    by_headword: HashMap<String, Vec<usize>>,
    by_form_key: HashMap<String, Vec<KdictKeyRef>>,
    by_reading_key: HashMap<String, Vec<KdictKeyRef>>,
    aliases: HashMap<String, Vec<String>>,
    aliases_norm: HashMap<String, Vec<String>>,
    alias_keys_norm: HashMap<String, Vec<String>>,
    exact_fingerprints: Vec<ExactKeyFingerprint>,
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
        let header: KdictHeader =
            serde_json::from_slice(&header_bytes).map_err(|e| format!("解析 .kdict 头失败：{e}"))?;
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
        if metadata.len() != metadata_size {
            return Err("词典源包 metadata 解压长度不一致".into());
        }

        let mut entries = Vec::with_capacity(header.canonical_count);
        let mut by_headword: HashMap<String, Vec<usize>> =
            HashMap::with_capacity(header.canonical_count);
        let mut by_form_key: HashMap<String, Vec<KdictKeyRef>> =
            HashMap::with_capacity(header.canonical_count);
        let mut by_reading_key: HashMap<String, Vec<KdictKeyRef>> = HashMap::new();
        let mut aliases: HashMap<String, Vec<String>> = HashMap::new();
        let mut aliases_norm: HashMap<String, Vec<String>> = HashMap::new();
        let mut alias_keys_norm: HashMap<String, Vec<String>> = HashMap::new();
        let mut exact_fingerprints: Vec<ExactKeyFingerprint> =
            Vec::with_capacity(header.canonical_count * 3 + header.alias_count * 2);

        let mut cursor = MetadataCursor::new(&metadata);
        let mut alias_count = 0usize;
        while !cursor.is_empty() {
            match cursor.read_u8()? {
                CANONICAL_ENTRY => {
                    let entry_idx = entries.len();
                    let entry_id = (entry_idx + 1) as i64;
                    let headword = cursor.read_text()?;
                    let block_id = cursor.read_u32()?;
                    let offset = cursor.read_u32()?;
                    let length = cursor.read_u32()?;
                    let (hk1, hk2) = hash_key128(&headword);
                    exact_fingerprints.push((hk1, hk2, 2));
                    by_headword
                        .entry(headword.clone())
                        .or_default()
                        .push(entry_idx);

                    let mut primary_form: Option<String> = None;
                    let mut best_form_rank = u16::MAX;
                    let form_count = cursor.read_u16()? as usize;
                    for _ in 0..form_count {
                        let norm_val = cursor.read_text()?;
                        let disp_val = cursor.read_optional_text()?;
                        let rank = cursor.read_u16()?;
                        if rank < best_form_rank {
                            best_form_rank = rank;
                            primary_form = Some(
                                disp_val
                                    .clone()
                                    .unwrap_or_else(|| norm_val.clone()),
                            );
                        }
                        if !norm_val.is_empty() {
                            let (fk1, fk2) = hash_key128(&norm_val);
                            exact_fingerprints.push((fk1, fk2, 1));
                        }
                        by_form_key
                            .entry(norm_val)
                            .or_default()
                            .push(KdictKeyRef {
                                entry_idx,
                                display_form: disp_val,
                                rank,
                            });
                    }

                    let mut primary_reading: Option<String> = None;
                    let mut best_reading_rank = u16::MAX;
                    let reading_count = cursor.read_u16()? as usize;
                    for _ in 0..reading_count {
                        let norm_val = cursor.read_text()?;
                        let disp_val = cursor.read_optional_text()?;
                        let rank = cursor.read_u16()?;
                        if rank < best_reading_rank {
                            best_reading_rank = rank;
                            primary_reading = Some(
                                disp_val
                                    .clone()
                                    .unwrap_or_else(|| norm_val.clone()),
                            );
                        }
                        by_reading_key
                            .entry(norm_val)
                            .or_default()
                            .push(KdictKeyRef {
                                entry_idx,
                                display_form: disp_val,
                                rank,
                            });
                    }

                    entries.push(KdictEntryRecord {
                        entry_id,
                        primary_form: primary_form.unwrap_or_else(|| headword.clone()),
                        headword,
                        primary_reading,
                        block_id,
                        offset,
                        length,
                    });
                }
                ALIAS_ENTRY => {
                    alias_count += 1;
                    let alias = cursor.read_text()?;
                    let normalized_alias = cursor.read_optional_text()?;
                    let target = cursor.read_text()?;
                    if !alias.is_empty() {
                        let (ak1, ak2) = hash_key128(&alias);
                        exact_fingerprints.push((ak1, ak2, 4));
                    }
                    aliases.entry(alias).or_default().push(target.clone());
                    if let Some(norm) = normalized_alias {
                        if !norm.is_empty() {
                            let (nk1, nk2) = hash_key128(&norm);
                            exact_fingerprints.push((nk1, nk2, 4));
                        }
                        aliases_norm.entry(norm).or_default().push(target.clone());
                    }
                    let ak0 = cursor.read_u16()? as usize;
                    for _ in 0..ak0 {
                        let norm_val = cursor.read_text()?;
                        if !norm_val.is_empty() {
                            let (vk1, vk2) = hash_key128(&norm_val);
                            exact_fingerprints.push((vk1, vk2, 4));
                        }
                        alias_keys_norm
                            .entry(norm_val)
                            .or_default()
                            .push(target.clone());
                    }
                    let ak1 = cursor.read_u16()? as usize;
                    for _ in 0..ak1 {
                        let _ = cursor.read_text()?;
                    }
                }
                tag => return Err(format!("未知词典 metadata 记录类型：{tag}")),
            }
        }

        if entries.len() != header.canonical_count || alias_count != header.alias_count {
            return Err("词典源包记录数量与 header 不一致".into());
        }

        for list in by_form_key.values_mut() {
            list.sort_by_key(|r| (r.rank, r.entry_idx));
        }
        for list in by_reading_key.values_mut() {
            list.sort_by_key(|r| (r.rank, r.entry_idx));
        }

        let block_count = read_u32(reader)? as usize;
        if block_count != header.definition_block_count {
            return Err("词典源包 definition block 数量不一致".into());
        }
        let mut blocks = Vec::with_capacity(block_count);
        for _ in 0..block_count {
            let uncompressed_size = read_u32(reader)?;
            let compressed_size = read_u32(reader)?;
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
            entries,
            blocks,
            by_headword,
            by_form_key,
            by_reading_key,
            aliases,
            aliases_norm,
            alias_keys_norm,
            exact_fingerprints,
        })
    }

    pub fn from_bytes(bytes: &[u8], display_name_override: Option<&str>) -> Result<Self, String> {
        let mut cursor = Cursor::new(bytes);
        Self::parse_from_reader(&mut cursor, display_name_override)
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

struct BlockLru {
    cap: usize,
    order: VecDeque<(usize, u32)>,
    items: HashMap<(usize, u32), Arc<Vec<u8>>>,
}

impl BlockLru {
    fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            order: VecDeque::new(),
            items: HashMap::new(),
        }
    }

    fn get(&mut self, key: (usize, u32)) -> Option<Arc<Vec<u8>>> {
        let val = self.items.get(&key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| *k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key);
        Some(val)
    }

    fn insert(&mut self, key: (usize, u32), val: Arc<Vec<u8>>) {
        if self.items.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| *k == key) {
                self.order.remove(pos);
            }
        } else if self.items.len() >= self.cap {
            if let Some(evicted) = self.order.pop_front() {
                self.items.remove(&evicted);
            }
        }
        self.order.push_back(key);
        self.items.insert(key, val);
    }
}

/// 纯 Rust `.kdict` 引擎：支持在 WASM Worker 与桌面内存环境中无 SQLite 执行完整词典目标构建与查询。
pub struct KdictEngine {
    dicts: Vec<Arc<MountedKdict>>,
    exact_index: Option<ExactExistenceIndex>,
    block_reader: Arc<dyn KdictBlockReader>,
    block_cache: Mutex<BlockLru>,
    target_meta_cache: Mutex<HashMap<String, Arc<Vec<TargetMetaEntry>>>>,
}

impl KdictEngine {
    pub fn new(dicts: Vec<Arc<MountedKdict>>, block_reader: Arc<dyn KdictBlockReader>) -> Self {
        let sources: Vec<&[ExactKeyFingerprint]> = dicts
            .iter()
            .map(|d| d.exact_fingerprints.as_slice())
            .collect();
        let exact_index = ExactExistenceIndex::build_from_fingerprints(&sources);
        Self {
            dicts,
            exact_index,
            block_reader,
            block_cache: Mutex::new(BlockLru::new(BLOCK_CACHE_CAP)),
            target_meta_cache: Mutex::new(HashMap::new()),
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
        let mut timing = DictionaryLookupTiming::default();
        let entries = self.materialize_record(
            dict_idx,
            rec,
            &rec.primary_form,
            "exact_form",
            &mut timing,
        );
        if entries.is_empty() {
            return Err("词条内容读取失败".into());
        }
        Ok(entries)
    }

    fn load_definition(
        &self,
        dict_idx: usize,
        rec: &KdictEntryRecord,
        timing: &mut DictionaryLookupTiming,
    ) -> Option<String> {
        let key = (dict_idx, rec.block_id);
        let cached = self.block_cache.lock().ok().and_then(|mut c| c.get(key));
        let block = if let Some(b) = cached {
            timing.definition_cache_hits += 1;
            b
        } else {
            timing.definition_cache_misses += 1;
            let dict = &self.dicts[dict_idx];
            let span = dict.block_span(rec.block_id)?;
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
            arc
        };
        let start = rec.offset as usize;
        let end = start.checked_add(rec.length as usize)?;
        let slice = block.get(start..end)?;
        String::from_utf8(slice.to_vec()).ok()
    }

    fn materialize_record(
        &self,
        dict_idx: usize,
        rec: &KdictEntryRecord,
        indexed_headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let Some(definition) = self.load_definition(dict_idx, rec, timing) else {
            return Vec::new();
        };
        let dict = &self.dicts[dict_idx];
        adapt_entry_to_dict_entries(
            &dict.display_name,
            rec.entry_id,
            indexed_headword,
            &rec.headword,
            &definition,
            rec.primary_reading.as_deref(),
            match_type,
            true,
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
        let Some(refs) = dict.by_form_key.get(norm_key) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for key_ref in refs {
            let rec = &dict.entries[key_ref.entry_idx];
            let indexed_hw = key_ref
                .display_form
                .as_deref()
                .unwrap_or(norm_key);
            out.extend(self.materialize_record(dict_idx, rec, indexed_hw, match_type, timing));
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
        let Some(refs) = dict.by_reading_key.get(norm_reading) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for key_ref in refs {
            let rec = &dict.entries[key_ref.entry_idx];
            out.extend(self.materialize_record(
                dict_idx,
                rec,
                &rec.primary_form,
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
        let Some(indices) = dict.by_headword.get(headword) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for &idx in indices {
            let rec = &dict.entries[idx];
            out.extend(self.materialize_record(
                dict_idx,
                rec,
                &rec.primary_form,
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

    fn redirect_targets_in_dict(&self, dict_idx: usize, headword: &str) -> Vec<String> {
        let dict = &self.dicts[dict_idx];
        let norm = normalize_form(headword);
        let mut targets = Vec::new();
        if let Some(list) = dict.aliases.get(headword) {
            targets.extend(list.iter().cloned());
        }
        if let Some(list) = dict.aliases_norm.get(&norm) {
            targets.extend(list.iter().cloned());
        }
        if let Some(list) = dict.alias_keys_norm.get(&norm) {
            targets.extend(list.iter().cloned());
        }
        targets.sort();
        targets.dedup();
        targets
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
            let found = self.dicts.iter().any(|d| {
                d.by_form_key.contains_key(&norm)
                    || d.by_headword.contains_key(word)
                    || d.aliases.contains_key(word)
                    || d.aliases_norm.contains_key(&norm)
                    || d.alias_keys_norm.contains_key(&norm)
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
        let mut cache = self.target_meta_cache.lock().ok();
        for word in words {
            if let Some(cached) = cache.as_ref().and_then(|c| c.get(word).cloned()) {
                result.insert(word.clone(), cached);
                continue;
            }
            let norm = normalize_form(word);
            if let Some(index) = &self.exact_index {
                if !index.route(word, &norm).any() {
                    let empty = Arc::new(Vec::new());
                    if let Some(c) = cache.as_mut() {
                        c.insert(word.clone(), empty.clone());
                    }
                    result.insert(word.clone(), empty);
                    continue;
                }
            }
            let mut timing = DictionaryLookupTiming::default();
            let mut out = Vec::new();
            let mut seen = HashSet::new();
            for dict_idx in 0..self.dicts.len() {
                for entry in
                    self.lookup_exact_in_dict(dict_idx, word, "exact_form", &mut timing)
                {
                    if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                        out.push(target_meta_from_dict_entry(&entry, false));
                    }
                }
                for target in self.redirect_targets_in_dict(dict_idx, word) {
                    for entry in
                        self.lookup_exact_in_dict(dict_idx, &target, "explicit_alias", &mut timing)
                    {
                        if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                            out.push(target_meta_from_dict_entry(&entry, true));
                        }
                    }
                }
            }
            let arc = Arc::new(out);
            if let Some(c) = cache.as_mut() {
                c.insert(word.clone(), arc.clone());
            }
            result.insert(word.clone(), arc);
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
                        let direct_hit = dict.by_form_key.contains_key(&norm)
                            || dict.by_headword.contains_key(&variant.surface_form);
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
    fn read_text(&mut self) -> Result<String, String> {
        let size = self.read_u32()? as usize;
        std::str::from_utf8(self.take(size)?)
            .map(str::to_string)
            .map_err(|e| format!("UTF-8 解码失败：{e}"))
    }
    fn read_optional_text(&mut self) -> Result<Option<String>, String> {
        let size = self.read_u32()?;
        if size == u32::MAX {
            return Ok(None);
        }
        std::str::from_utf8(self.take(size as usize)?)
            .map(|s| Some(s.to_string()))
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
