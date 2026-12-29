//! 纯 Rust `.kdict` (format v1 / schema v4) 挂载、按块按需解压与矩阵查询引擎。
//!
//! 可运行于浏览器 WASM（配合 OPFS `FileSystemSyncAccessHandle` 块读取回调）或桌面内存校验，
//! 不依赖 SQLite，且复用 `ExactExistenceIndex`、`adapters` 与 `target_source` 共用检索/排序编排。

mod format;
mod lightweight;
mod meta_cache;

pub use format::{
    decode_kmeta_zlib, write_kdict_v2_with_kmeta, BlockSpan, KdictBlockReader, KdictHeader,
    MemoryBlockReader, MountedKdict,
};
pub use lightweight::LightweightTargetSource;
pub use meta_cache::TargetMetaCache;

use self::format::KdictEntryRecord;
use self::meta_cache::{BoundedCache, CachedEntryOccurrenceMeta};
use super::{
    exact_index::{hash_key128, ExactExistenceIndex, ExactKeyFingerprint, ExactRouteMask},
    lookup_state,
    model::{DictEntry, DictionaryLookup, DictionaryLookupTiming, PosTag},
    presentation,
    target_source::{
        is_substantive, normalize_form, presentations_to_dict_entries,
        shared_lookup_exact_form_profiled_with_pos, shared_lookup_matrix_profiled,
        shared_lookup_profiled_with_pos, target_meta_from_dict_entry, DictionaryLookupBackend,
        DictionaryTargetSource, TargetMetaEntry,
    },
};
use flate2::read::ZlibDecoder;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::{Arc, Mutex};

/// 解压块缓存上限：覆盖 4 本正式词典（总计 251 块）以避免冷态分析期反复回读抖动，
/// 空闲时可通过 `trim_block_cache` 主动收缩释放 WASM 线性内存。
const BLOCK_CACHE_CAP: usize = 256;
const PRESENTATION_CACHE_CAP: usize = 256;
const ENTRY_META_CACHE_CAP: usize = 32_768;
pub(self) const TARGET_META_CACHE_CAP: usize = 32_768;
const TARGET_META_WARM_DEFAULT_LIMIT: usize = 16_384;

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

impl DictionaryLookupBackend for KdictEngine {
    fn backend_names(&self) -> Vec<String> {
        self.dicts.iter().map(|d| d.display_name.clone()).collect()
    }

    fn dict_count(&self) -> usize {
        self.dicts.len()
    }

    fn route_mask(&self, query: &str, normalized: &str) -> Option<ExactRouteMask> {
        self.exact_index
            .as_ref()
            .map(|idx| idx.route(query, normalized))
    }

    fn lookup_exact_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        KdictEngine::lookup_exact_in_dict(self, dict_idx, headword, match_type, timing)
    }

    fn redirect_targets_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        _timing: &mut DictionaryLookupTiming,
    ) -> Vec<String> {
        KdictEngine::redirect_targets_in_dict(self, dict_idx, headword)
    }

    fn query_reading_key_in_dict(
        &self,
        dict_idx: usize,
        norm_reading: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        KdictEngine::query_reading_key_in_dict(self, dict_idx, norm_reading, match_type, timing)
    }

    fn query_form_key_in_dict(
        &self,
        dict_idx: usize,
        norm_form: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        KdictEngine::query_form_key_in_dict(self, dict_idx, norm_form, match_type, timing)
    }

    fn query_exact_headword_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        KdictEngine::query_exact_headword_in_dict(self, dict_idx, headword, match_type, timing)
    }

    fn complete_form_availability(
        &self,
        seeds: &mut [lookup_state::DictionaryFormSeed],
        discovery_entries: &[DictEntry],
        effective_reading: Option<&str>,
        _timing: &mut DictionaryLookupTiming,
    ) {
        for seed in seeds {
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
    }
}

impl DictionaryTargetSource for KdictEngine {
    fn names(&self) -> Vec<String> {
        self.backend_names()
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
        let mut missing_words: Vec<(String, String, Option<ExactRouteMask>)> = Vec::new();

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
        let mut unique_needed: HashMap<
            (usize, u32, String),
            Option<Arc<Vec<CachedEntryOccurrenceMeta>>>,
        > = HashMap::new();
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
            let mut newly_extracted: Vec<(
                (usize, u32, String),
                Arc<Vec<CachedEntryOccurrenceMeta>>,
            )> = Vec::with_capacity(to_extract.len());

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
        let mut to_cache: Vec<(String, Arc<Vec<TargetMetaEntry>>)> = Vec::with_capacity(plans.len());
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

    fn lookup_matrix_profiled(
        &self,
        query: &str,
        observed_form: Option<&str>,
        reading: Option<&str>,
        pos: Option<&PosTag>,
        selected_form: Option<&str>,
        priority_list: &[String],
    ) -> DictionaryLookup {
        shared_lookup_matrix_profiled(
            self,
            query,
            observed_form,
            reading,
            pos,
            selected_form,
            priority_list,
        )
    }

    fn lookup_profiled_with_pos(
        &self,
        headword: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        shared_lookup_profiled_with_pos(self, headword, reading, pos)
    }

    fn lookup_exact_form_profiled_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        shared_lookup_exact_form_profiled_with_pos(self, form, reading, pos)
    }
}
