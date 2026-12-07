//! 面向 Analysis Worker 池的轻量只读词典元数据后端。

use super::meta_cache::TargetMetaCache;
use super::TARGET_META_CACHE_CAP;
use crate::dictionary::{
    exact_index::ExactExistenceIndex,
    lookup_state,
    model::{DictEntry, DictionaryLookup, DictionaryLookupTiming, PosTag},
    target_source::{
        normalize_form, ordered_dictionary_names, DictionaryTargetSource, TargetMetaEntry,
    },
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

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
