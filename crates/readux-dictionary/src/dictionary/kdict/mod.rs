//! 纯 Rust `.kdict` (format v1/v2 / schema v4) 挂载、按块按需解压与矩阵查询引擎。
//!
//! 每本词典独立持有可选 `Arc<DictMetaIndex>`（优先从 `.kdict` v2 内嵌段提取，旧 v1 支持流式构建导出），
//! 可运行于浏览器 WASM（配合 OPFS `FileSystemSyncAccessHandle` 块读取回调）或桌面内存校验，不依赖 SQLite。

mod format;
mod meta_cache;

pub use format::{
    decode_kmeta_zlib, write_kdict_v2_with_kmeta, BlockSpan, KdictBlockReader, KdictHeader,
    MemoryBlockReader, MountedKdict,
};

use self::format::KdictEntryRecord;
use self::meta_cache::BoundedCache;
use super::{
    lookup_state,
    meta_index::{hash_key128, DictMetaIndex, DictRouteFlags},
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

const BLOCK_CACHE_CAP: usize = 256;
const PRESENTATION_CACHE_CAP: usize = 256;

/// 纯 Rust `.kdict` 引擎：在 Dict Worker 或桌面内存环境中无 SQLite 执行完整查词与单本 `.kmeta` 合并。
pub struct KdictEngine {
    dicts: Vec<Arc<MountedKdict>>,
    meta_indices: Vec<Option<Arc<DictMetaIndex>>>,
    block_reader: Arc<dyn KdictBlockReader>,
    block_cache: Mutex<BoundedCache<(usize, u32), Arc<Vec<u8>>>>,
    presentation_cache:
        Mutex<BoundedCache<(usize, i64, String), Arc<Vec<presentation::DictionaryPresentation>>>>,
}

impl KdictEngine {
    pub fn new(dicts: Vec<Arc<MountedKdict>>, block_reader: Arc<dyn KdictBlockReader>) -> Self {
        let mut meta_indices = Vec::with_capacity(dicts.len());
        for dict in &dicts {
            let meta = dict
                .read_embedded_kmeta(block_reader.as_ref())
                .ok()
                .flatten()
                .map(Arc::new);
            meta_indices.push(meta);
        }
        Self {
            dicts,
            meta_indices,
            block_reader,
            block_cache: Mutex::new(BoundedCache::new(BLOCK_CACHE_CAP)),
            presentation_cache: Mutex::new(BoundedCache::new(PRESENTATION_CACHE_CAP)),
        }
    }

    pub fn new_with_metas(
        dicts: Vec<Arc<MountedKdict>>,
        meta_indices: Vec<Option<Arc<DictMetaIndex>>>,
        block_reader: Arc<dyn KdictBlockReader>,
    ) -> Self {
        let mut aligned = Vec::with_capacity(dicts.len());
        for i in 0..dicts.len() {
            let provided = meta_indices.get(i).cloned().flatten();
            let resolved = provided.or_else(|| {
                dicts[i]
                    .read_embedded_kmeta(block_reader.as_ref())
                    .ok()
                    .flatten()
                    .map(Arc::new)
            });
            aligned.push(resolved);
        }
        Self {
            dicts,
            meta_indices: aligned,
            block_reader,
            block_cache: Mutex::new(BoundedCache::new(BLOCK_CACHE_CAP)),
            presentation_cache: Mutex::new(BoundedCache::new(PRESENTATION_CACHE_CAP)),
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

    /// 返回当前已就绪的单本词典只读元数据索引列表（供 Stage 2 `resolve_skeleton` 合并）。
    pub fn meta_snapshot(&self) -> Vec<Arc<DictMetaIndex>> {
        self.meta_indices.iter().flatten().cloned().collect()
    }

    /// 检查指定 `bundle_id` 的 `DictMetaIndex` 是否已加载。
    pub fn has_meta_for(&self, bundle_id: &str) -> bool {
        self.dicts
            .iter()
            .position(|d| d.header.bundle_id == bundle_id)
            .and_then(|i| self.meta_indices.get(i))
            .is_some_and(|m| m.is_some())
    }

    /// 为指定 `bundle_id` 设置外部加载/构建好的 `DictMetaIndex`。
    pub fn set_meta_for_bundle(&mut self, bundle_id: &str, meta: Arc<DictMetaIndex>) -> bool {
        if let Some(pos) = self
            .dicts
            .iter()
            .position(|d| d.header.bundle_id == bundle_id)
        {
            self.meta_indices[pos] = Some(meta);
            true
        } else {
            false
        }
    }

    /// 提取（v2 内嵌）或流式构建（v1 兜底）指定 `bundle_id` 的 `DictMetaIndex`。
    pub fn extract_or_build_meta(&self, bundle_id: &str) -> Result<DictMetaIndex, String> {
        let dict = self
            .dicts
            .iter()
            .find(|d| d.header.bundle_id == bundle_id)
            .ok_or_else(|| format!("未找到已挂载词典：{bundle_id}"))?;
        if let Some(embedded) = dict.read_embedded_kmeta(self.block_reader.as_ref())? {
            return Ok(embedded);
        }
        DictMetaIndex::build_from_kdict_reader(dict, |file_offset, compressed_size| {
            self.block_reader
                .read_compressed_block(bundle_id, file_offset, compressed_size)
        })
    }

    /// 主动收缩解压块缓存至指定上限，供空闲时回收 WASM 线性内存。
    pub fn trim_block_cache(&self, max_blocks: usize) {
        if let Ok(mut cache) = self.block_cache.lock() {
            cache.evict_to(max_blocks);
        }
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

    fn redirect_targets_in_dict(&self, dict_idx: usize, headword: &str) -> Vec<String> {
        let norm = normalize_form(headword);
        let dict = &self.dicts[dict_idx];
        let mut targets = Vec::new();
        for &span in dict.aliases.get(&dict.arena, headword, hash_key128(headword).0) {
            targets.push(dict.arena.get(span).to_string());
        }
        let norm_hash = hash_key128(&norm).0;
        for &span in dict.aliases_norm.get(&dict.arena, &norm, norm_hash) {
            targets.push(dict.arena.get(span).to_string());
        }
        for &span in dict.alias_keys_norm.get(&dict.arena, &norm, norm_hash) {
            targets.push(dict.arena.get(span).to_string());
        }
        targets.sort();
        targets.dedup();
        targets
    }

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
            for key_ref in dict.by_form_key.get(&dict.arena, norm, f_hash) {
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
            for &idx in dict.by_headword.get(&dict.arena, headword, h_hash) {
                let rec = &dict.entries[idx as usize];
                out.push((idx, dict.arena.get(rec.primary_form).to_string()));
            }
        }
    }
}

impl DictionaryLookupBackend for KdictEngine {
    fn backend_names(&self) -> Vec<String> {
        self.dicts.iter().map(|d| d.display_name.clone()).collect()
    }

    fn dict_count(&self) -> usize {
        self.dicts.len()
    }

    fn route_flags(&self, dict_idx: usize, query: &str, normalized: &str) -> Option<DictRouteFlags> {
        self.meta_indices
            .get(dict_idx)
            .and_then(|opt| opt.as_ref())
            .map(|meta| meta.route(query, normalized))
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
        timing: &mut DictionaryLookupTiming,
    ) {
        let mut prepared_by_surface: HashMap<
            String,
            crate::dictionary::meta_index::PreparedFormCheck,
        > = HashMap::new();
        for seed in seeds.iter() {
            for variant in &seed.variants {
                prepared_by_surface
                    .entry(variant.surface_form.clone())
                    .or_insert_with(|| {
                        crate::dictionary::meta_index::PreparedFormCheck::new(
                            &variant.surface_form,
                            effective_reading,
                        )
                    });
            }
        }
        for seed in seeds {
            seed.available_dictionary_names.clear();
            for (dict_idx, dict) in self.dicts.iter().enumerate() {
                let mut available = discovery_entries.iter().any(|entry| {
                    entry.dict_name == dict.display_name
                        && is_substantive(entry)
                        && lookup_state::entry_matches_reading(entry, effective_reading)
                        && lookup_state::entry_matches_form(entry, &seed.display_form)
                });
                if !available {
                    if let Some(Some(meta)) = self.meta_indices.get(dict_idx) {
                        for variant in &seed.variants {
                            if let Some(prep) = prepared_by_surface.get(variant.surface_form.as_str())
                            {
                                if meta.check_prepared(prep).0 {
                                    available = true;
                                    break;
                                }
                            }
                        }
                    } else {
                        for variant in &seed.variants {
                            let direct_hit = KdictEngine::lookup_exact_in_dict(
                                self,
                                dict_idx,
                                &variant.surface_form,
                                "exact_form",
                                timing,
                            )
                            .into_iter()
                            .any(|entry| {
                                is_substantive(&entry)
                                    && lookup_state::entry_matches_reading(&entry, effective_reading)
                                    && lookup_state::entry_matches_form(&entry, &seed.display_form)
                            });
                            if direct_hit {
                                available = true;
                                break;
                            }
                            let alias_reading = effective_reading
                                .filter(|value| !value.is_empty() && *value != "*")
                                .or_else(|| {
                                    crate::dictionary::target_source::is_kana_query(
                                        &variant.surface_form,
                                    )
                                    .then_some(variant.surface_form.as_str())
                                });
                            let alias_hit = KdictEngine::redirect_targets_in_dict(
                                self,
                                dict_idx,
                                &variant.surface_form,
                            )
                            .into_iter()
                            .any(|target| {
                                KdictEngine::lookup_exact_in_dict(
                                    self,
                                    dict_idx,
                                    &target,
                                    "explicit_alias",
                                    timing,
                                )
                                .into_iter()
                                .any(|entry| {
                                    is_substantive(&entry)
                                        && lookup_state::entry_matches_reading(&entry, alias_reading)
                                        && lookup_state::entry_matches_reading(
                                            &entry,
                                            effective_reading,
                                        )
                                })
                            });
                            if alias_hit {
                                available = true;
                                break;
                            }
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
        for word in words {
            let norm = normalize_form(word);
            let w_hash = hash_key128(word).0;
            let n_hash = hash_key128(&norm).0;
            let found = self.dicts.iter().enumerate().any(|(i, d)| {
                if let Some(Some(meta)) = self.meta_indices.get(i) {
                    meta.route(word, &norm).any()
                } else {
                    d.by_form_key.contains_key(&d.arena, &norm, n_hash)
                        || d.by_headword.contains_key(&d.arena, word, w_hash)
                        || d.aliases.contains_key(&d.arena, word, w_hash)
                        || d.aliases_norm.contains_key(&d.arena, &norm, n_hash)
                        || d.alias_keys_norm.contains_key(&d.arena, &norm, n_hash)
                }
            });
            if found {
                matched.insert(word.clone());
            }
        }
        matched
    }

    /// 供诊断/对拍测试使用的轻量元数据批量检索（生产路径已迁至 `DictMetaIndex` + `resolve_skeleton`）。
    fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
        let mut result = HashMap::with_capacity(words.len());
        let mut timing = DictionaryLookupTiming::default();
        let mut tmp_refs = Vec::new();
        for word in words {
            let norm = normalize_form(word);
            let mut out = Vec::new();
            let mut seen: HashSet<(usize, u32, String)> = HashSet::new();
            for dict_idx in 0..self.dicts.len() {
                tmp_refs.clear();
                self.resolve_exact_refs_in_dict(
                    dict_idx,
                    word,
                    Some(&norm),
                    false,
                    true,
                    true,
                    &mut tmp_refs,
                );
                let direct_refs = std::mem::take(&mut tmp_refs);
                for (entry_idx, indexed_hw) in direct_refs {
                    let rec = &self.dicts[dict_idx].entries[entry_idx as usize];
                    for entry in self.materialize_record(
                        dict_idx,
                        entry_idx,
                        rec,
                        &indexed_hw,
                        "exact_form",
                        &mut timing,
                    ) {
                        if is_substantive(&entry)
                            && seen.insert((dict_idx, entry_idx, entry.occurrence_id.clone()))
                        {
                            out.push(target_meta_from_dict_entry(&entry, false));
                        }
                    }
                }
                for target in self.redirect_targets_in_dict(dict_idx, word) {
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
                    let alias_refs = std::mem::take(&mut tmp_refs);
                    for (entry_idx, indexed_hw) in alias_refs {
                        let rec = &self.dicts[dict_idx].entries[entry_idx as usize];
                        for entry in self.materialize_record(
                            dict_idx,
                            entry_idx,
                            rec,
                            &indexed_hw,
                            "explicit_alias",
                            &mut timing,
                        ) {
                            if is_substantive(&entry)
                                && seen.insert((dict_idx, entry_idx, entry.occurrence_id.clone()))
                            {
                                out.push(target_meta_from_dict_entry(&entry, true));
                            }
                        }
                    }
                }
            }
            result.insert(word.clone(), Arc::new(out));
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
