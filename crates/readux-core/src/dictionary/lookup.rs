use crate::dictionary::exact_index::{ExactExistenceIndex, ExactRouteMask};
use crate::dictionary::model::{
    DictEntry, DictionaryEntryPreview, DictionaryEntryRef, DictionaryLookup,
    DictionaryLookupTiming, DictionaryMatchEvidence, PosTag,
};
use crate::dictionary::{aggregate, bundle, lookup_state, presentation};
use flate2::read::ZlibDecoder;
use rusqlite::{Connection, OpenFlags, Row};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;

const FORM_KEY: i64 = 0;
const READING_KEY: i64 = 1;
const DEFINITION_CACHE_BLOCKS: usize = 64;
const PRESENTATION_CACHE_ENTRIES: usize = 128;
const TARGET_META_CACHE_ENTRIES: usize = 24_576;
const TARGET_META_WARM_LIMIT: usize = 16_384;
const TARGET_META_WARM_VERSION: u32 = 1;

/// 供 `targets::build_profiled` 使用的轻量词条元数据（不含正文、链接与诊断字段）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TargetMetaEntry {
    pub is_explicit_alias: bool,
    pub lexical: bool,
    pub normalized_match_forms: Vec<String>,
    pub normalized_reading_lookup: Option<String>,
    pub normalized_reading_identity: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct TargetMetaWarmSnapshot {
    version: u32,
    signature: String,
    entries: Vec<(String, u32, Vec<TargetMetaEntry>)>,
}

#[derive(Deserialize)]
struct CompactPreviewEntry {
    #[serde(default)]
    occurrence_suffix: String,
    #[serde(default)]
    entry_kind: String,
    #[serde(default)]
    header: CompactPreviewHeader,
    #[serde(default)]
    has_definition: bool,
    #[serde(default)]
    metadata_pos_tags: Vec<CompactTag>,
}

#[derive(Default, Deserialize)]
struct CompactPreviewHeader {
    #[serde(default)]
    display_form: String,
    #[serde(default)]
    reading: Option<String>,
    #[serde(default)]
    scoped_forms: Vec<CompactForm>,
    #[serde(default)]
    pos_tags: Vec<CompactTag>,
}

#[derive(Default, Deserialize)]
struct CompactForm {
    #[serde(default)]
    form: String,
    #[serde(default)]
    kind: String,
}

#[derive(Default, Deserialize)]
struct CompactTag {
    #[serde(default)]
    label: String,
}

#[derive(Default)]
struct TargetMetaCache {
    entries: HashMap<String, Arc<Vec<TargetMetaEntry>>>,
    hits: HashMap<String, u32>,
    order: VecDeque<String>,
    dirty_inserts: usize,
    snapshot_path: Option<PathBuf>,
    dict_signature: String,
}

impl TargetMetaCache {
    fn with_persistence(snapshot_path: Option<PathBuf>, dict_signature: String) -> Self {
        let mut cache = Self {
            entries: HashMap::with_capacity(4096),
            hits: HashMap::with_capacity(4096),
            order: VecDeque::with_capacity(4096),
            dirty_inserts: 0,
            snapshot_path,
            dict_signature,
        };
        cache.load_warm_snapshot();
        cache
    }

    fn get(&mut self, key: &str) -> Option<Arc<Vec<TargetMetaEntry>>> {
        // 高频词形查表仅拷贝 Arc，不执行 O(N) VecDeque::retain，降低热路径锁持有时间。
        let value = self.entries.get(key).cloned()?;
        if let Some(count) = self.hits.get_mut(key) {
            *count = count.saturating_add(1);
        }
        Some(value)
    }

    fn insert(&mut self, key: String, value: Arc<Vec<TargetMetaEntry>>) {
        if !self.entries.contains_key(&key) {
            self.order.push_back(key.clone());
            self.dirty_inserts += 1;
        }
        self.entries.insert(key.clone(), value);
        *self.hits.entry(key).or_insert(0) += 1;
        while self.entries.len() > TARGET_META_CACHE_ENTRIES {
            if let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
                self.hits.remove(&expired);
            } else {
                break;
            }
        }
    }

    fn load_warm_snapshot(&mut self) {
        let Some(path) = self.snapshot_path.as_ref() else {
            return;
        };
        let Ok(compressed) = std::fs::read(path) else {
            return;
        };
        let Ok(raw) = zstd::stream::decode_all(compressed.as_slice()) else {
            return;
        };
        let Ok(snapshot) = rmp_serde::from_slice::<TargetMetaWarmSnapshot>(&raw) else {
            return;
        };
        if snapshot.version != TARGET_META_WARM_VERSION
            || snapshot.signature != self.dict_signature
        {
            return;
        }
        for (word, hit_count, list) in snapshot.entries {
            if self.entries.len() >= TARGET_META_CACHE_ENTRIES {
                break;
            }
            self.order.push_back(word.clone());
            self.entries.insert(word.clone(), Arc::new(list));
            self.hits.insert(word, hit_count.max(1));
        }
    }

    fn export_warm_snapshot(&mut self, min_dirty: usize) -> Option<(PathBuf, TargetMetaWarmSnapshot)> {
        let path = self.snapshot_path.clone()?;
        if self.dirty_inserts < min_dirty || self.entries.is_empty() {
            return None;
        }
        self.dirty_inserts = 0;
        let mut ranked: Vec<(&String, u32, &Arc<Vec<TargetMetaEntry>>)> = self
            .entries
            .iter()
            .map(|(k, v)| (k, self.hits.get(k).copied().unwrap_or(1), v))
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        ranked.truncate(TARGET_META_WARM_LIMIT);
        let entries = ranked
            .into_iter()
            .map(|(k, h, v)| (k.clone(), h, (**v).clone()))
            .collect();
        Some((
            path,
            TargetMetaWarmSnapshot {
                version: TARGET_META_WARM_VERSION,
                signature: self.dict_signature.clone(),
                entries,
            },
        ))
    }
}

fn write_warm_snapshot(path: &Path, snapshot: &TargetMetaWarmSnapshot) {
    let result = (|| -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let raw = rmp_serde::to_vec(snapshot).map_err(|e| e.to_string())?;
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).map_err(|e| e.to_string())?;
        let tmp = path.with_extension(format!("zst.{}.tmp", std::process::id()));
        std::fs::write(&tmp, compressed).map_err(|e| e.to_string())?;
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if let Err(err) = result {
        log::warn!("高频词元数据热身快照写入失败：{err}");
    }
}

fn compute_dict_signature(databases: &[DictionaryDatabase]) -> String {
    let mut parts = Vec::with_capacity(databases.len());
    for db in databases {
        let meta = std::fs::metadata(&db.path).ok();
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        parts.push(format!("{}:{}:{}:{}", db.file_name, db.name, len, mtime));
    }
    parts.join("|")
}

fn open_readonly_connection(path: &Path) -> rusqlite::Result<Connection> {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut encoded = String::with_capacity(raw.len() + 32);
    encoded.push_str("file:");
    if !raw.starts_with('/') {
        encoded.push('/');
    }
    for ch in raw.chars() {
        match ch {
            '%' => encoded.push_str("%25"),
            '?' => encoded.push_str("%3F"),
            '#' => encoded.push_str("%23"),
            other => encoded.push(other),
        }
    }
    encoded.push_str("?mode=ro&immutable=1");
    let connection = Connection::open_with_flags(
        &encoded,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .or_else(|_| {
        Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
    })?;
    let _ = connection.execute_batch(
        "PRAGMA query_only = ON;\
         PRAGMA temp_store = MEMORY;\
         PRAGMA mmap_size = 268435456;\
         PRAGMA cache_size = -16000;",
    );
    Ok(connection)
}

#[derive(Debug, Clone, Serialize)]
pub struct DictionaryStats {
    pub file_name: String,
    pub source_name: String,
    pub entry_count: usize,
    pub alias_count: usize,
    pub form_count: usize,
    pub reading_count: usize,
    pub definition_block_count: usize,
    pub schema_version: u32,
}

struct DictionaryDatabase {
    name: String,
    file_name: String,
    path: std::path::PathBuf,
    connection: Connection,
    has_previews: bool,
}

struct RawEntry {
    entry_id: i64,
    headword: String,
    raw_headword: String,
    definition_block_id: i64,
    definition_offset: usize,
    definition_length: usize,
    reading: Option<String>,
}

#[derive(Default)]
struct DefinitionBlockCache {
    blocks: HashMap<(usize, i64), Arc<Vec<u8>>>,
    order: VecDeque<(usize, i64)>,
}

#[derive(Default)]
struct PresentationCache {
    entries: HashMap<(usize, i64), Vec<presentation::DictionaryPresentation>>,
    order: VecDeque<(usize, i64)>,
}

#[derive(Default)]
struct MatrixCache {
    entries: HashMap<String, DictionaryLookup>,
    order: VecDeque<String>,
}

impl MatrixCache {
    fn get(&mut self, key: &str) -> Option<DictionaryLookup> {
        let value = self.entries.get(key)?.clone();
        self.order.retain(|candidate| candidate != key);
        self.order.push_back(key.to_string());
        Some(value)
    }

    fn insert(&mut self, key: String, value: DictionaryLookup) {
        self.entries.insert(key.clone(), value);
        self.order.retain(|candidate| candidate != &key);
        self.order.push_back(key);
        while self.order.len() > 128 {
            if let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
            }
        }
    }
}

impl PresentationCache {
    fn get(&mut self, key: (usize, i64)) -> Option<Vec<presentation::DictionaryPresentation>> {
        let value = self.entries.get(&key)?.clone();
        self.order.retain(|candidate| *candidate != key);
        self.order.push_back(key);
        Some(value)
    }

    fn insert(&mut self, key: (usize, i64), value: Vec<presentation::DictionaryPresentation>) {
        self.entries.insert(key, value);
        self.order.retain(|candidate| *candidate != key);
        self.order.push_back(key);
        while self.order.len() > PRESENTATION_CACHE_ENTRIES {
            if let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
            }
        }
    }
}

impl DefinitionBlockCache {
    fn get(&mut self, key: (usize, i64)) -> Option<Arc<Vec<u8>>> {
        let value = self.blocks.get(&key)?.clone();
        self.order.retain(|candidate| *candidate != key);
        self.order.push_back(key);
        Some(value)
    }

    fn insert(&mut self, key: (usize, i64), value: Arc<Vec<u8>>) {
        self.blocks.insert(key, value);
        self.order.retain(|candidate| *candidate != key);
        self.order.push_back(key);
        while self.order.len() > DEFINITION_CACHE_BLOCKS {
            if let Some(expired) = self.order.pop_front() {
                self.blocks.remove(&expired);
            }
        }
    }
}

pub struct DictionaryEngine {
    databases: Vec<DictionaryDatabase>,
    exact_index: Option<Arc<ExactExistenceIndex>>,
    exists_cache: Arc<Mutex<HashMap<(String, String), bool>>>,
    definition_cache: Arc<Mutex<DefinitionBlockCache>>,
    presentation_cache: Arc<Mutex<PresentationCache>>,
    matrix_cache: Arc<Mutex<MatrixCache>>,
    target_meta_cache: Arc<Mutex<TargetMetaCache>>,
}

impl DictionaryEngine {
    pub fn prepare<P1: AsRef<Path>, P2: AsRef<Path>>(
        source_dir: P1,
        database_dir: P2,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        bundle::prepare_dictionary_sources(source_dir, &database_dir)?;
        Self::new(database_dir)
    }

    pub fn new<P: AsRef<Path>>(dicts_dir: P) -> Result<Self, Box<dyn std::error::Error>> {
        let path = dicts_dir.as_ref();
        std::fs::create_dir_all(path)?;
        let mut files = std::fs::read_dir(path)?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let extension = path.extension().and_then(|value| value.to_str());
                path.is_file() && matches!(extension, Some("db" | "sqlite"))
            })
            .collect::<Vec<_>>();
        files.sort();

        let mut databases = Vec::new();
        for file_path in files {
            let file_name = file_path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("unknown.db")
                .to_string();
            let connection = open_readonly_connection(&file_path)?;
            let Ok(schema_version) = connection.query_row(
                "SELECT schema_version FROM metadata WHERE id = 1",
                [],
                |row| row.get::<_, u32>(0),
            ) else {
                log::warn!(
                    "忽略旧词典 {}；当前运行时只读取 schema v4",
                    file_path.display()
                );
                continue;
            };
            if schema_version != bundle::SCHEMA_VERSION {
                log::warn!(
                    "忽略词典 {}：schema={}，当前仅支持 schema v{}",
                    file_path.display(),
                    schema_version,
                    bundle::SCHEMA_VERSION
                );
                continue;
            }
            let source_name = connection.query_row(
                "SELECT source_name FROM metadata WHERE id = 1",
                [],
                |row| row.get(0),
            )?;
            let has_previews = connection
                .query_row("SELECT EXISTS(SELECT 1 FROM entry_previews)", [], |row| {
                    row.get::<_, bool>(0)
                })
                .unwrap_or(false);
            databases.push(DictionaryDatabase {
                name: source_name,
                file_name,
                path: file_path,
                connection,
                has_previews,
            });
        }
        let dict_signature = compute_dict_signature(&databases);
        let conn_refs: Vec<&Connection> = databases.iter().map(|db| &db.connection).collect();
        let exact_index = ExactExistenceIndex::load_or_build(
            &path.join("exact-index.v1.bin"),
            &dict_signature,
            &conn_refs,
        )
        .map(Arc::new);
        // 仅在生产规模词典目录启用持久化高频词热身快照，避免污染极小单元测试夹具目录。
        let total_db_bytes: u64 = databases
            .iter()
            .filter_map(|db| std::fs::metadata(&db.path).ok().map(|m| m.len()))
            .sum();
        let warm_snapshot_path = (total_db_bytes >= 1_000_000)
            .then(|| path.join("target-meta-warm.v1.zst"));
        let target_meta_cache =
            TargetMetaCache::with_persistence(warm_snapshot_path, dict_signature);
        Ok(Self {
            databases,
            exact_index,
            exists_cache: Arc::new(Mutex::new(HashMap::new())),
            definition_cache: Arc::new(Mutex::new(DefinitionBlockCache::default())),
            presentation_cache: Arc::new(Mutex::new(PresentationCache::default())),
            matrix_cache: Arc::new(Mutex::new(MatrixCache::default())),
            target_meta_cache: Arc::new(Mutex::new(target_meta_cache)),
        })
    }

    pub fn fork(&self) -> Result<Self, Box<dyn std::error::Error>> {
        let databases = self
            .databases
            .iter()
            .map(|database| {
                let connection = open_readonly_connection(&database.path)?;
                Ok(DictionaryDatabase {
                    name: database.name.clone(),
                    file_name: database.file_name.clone(),
                    path: database.path.clone(),
                    connection,
                    has_previews: database.has_previews,
                })
            })
            .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
        Ok(Self {
            databases,
            exact_index: self.exact_index.clone(),
            exists_cache: self.exists_cache.clone(),
            definition_cache: self.definition_cache.clone(),
            presentation_cache: self.presentation_cache.clone(),
            matrix_cache: self.matrix_cache.clone(),
            target_meta_cache: self.target_meta_cache.clone(),
        })
    }

    /// 将当前高频词元数据缓存持久化至热身快照，用于缓解下次冷启动与热态的性能差距。
    pub fn flush_warm_cache(&self) {
        let exported = self
            .target_meta_cache
            .lock()
            .ok()
            .and_then(|mut cache| cache.export_warm_snapshot(1));
        if let Some((path, snapshot)) = exported {
            write_warm_snapshot(&path, &snapshot);
        }
    }

    pub fn stats(&self) -> Vec<DictionaryStats> {
        self.databases
            .iter()
            .map(|database| {
                let count = |sql: &str| -> usize {
                    database
                        .connection
                        .query_row(sql, [], |row| row.get(0))
                        .unwrap_or(0)
                };
                DictionaryStats {
                    file_name: database.file_name.clone(),
                    source_name: database.name.clone(),
                    entry_count: count("SELECT count(*) FROM entries"),
                    alias_count: count("SELECT count(*) FROM aliases"),
                    form_count: count(
                        "SELECT (SELECT count(*) FROM entry_keys WHERE kind = 0) + (SELECT count(*) FROM alias_keys WHERE kind = 0)",
                    ),
                    reading_count: count(
                        "SELECT (SELECT count(*) FROM entry_keys WHERE kind = 1) + (SELECT count(*) FROM alias_keys WHERE kind = 1)",
                    ),
                    definition_block_count: count("SELECT count(*) FROM definition_blocks"),
                    schema_version: bundle::SCHEMA_VERSION,
                }
            })
            .collect()
    }

    pub fn names(&self) -> Vec<String> {
        self.databases
            .iter()
            .map(|database| database.name.clone())
            .collect()
    }

    /// 构造稳定的“表记 × 全部词典”矩阵，并只加载当前表记的正文。
    pub fn lookup_matrix_profiled(
        &self,
        query: &str,
        observed_form: Option<&str>,
        reading: Option<&str>,
        pos: Option<&PosTag>,
        selected_form: Option<&str>,
        priority_list: &[String],
    ) -> DictionaryLookup {
        let cache_key = readux_nlp::external::text_digest(
            &serde_json::to_string(&(
                query,
                observed_form,
                reading,
                pos,
                selected_form,
                priority_list,
            ))
            .unwrap_or_default(),
        );
        if let Some(mut cached) = self
            .matrix_cache
            .lock()
            .ok()
            .and_then(|mut cache| cache.get(&cache_key))
        {
            cached.timing = Some(DictionaryLookupTiming::default());
            return cached;
        }
        let started = Instant::now();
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
        self.complete_form_availability(
            &mut seeds,
            &discovery_entries,
            effective_reading,
            &mut timing,
        );
        let forms = lookup_state::build_form_groups(seeds, &dictionary_names);
        let preferred = selected_form.or_else(|| {
            is_kana_query(query)
                .then(|| {
                    forms
                        .iter()
                        .find(|form| {
                            form.dictionaries
                                .iter()
                                .any(|dictionary| dictionary.available)
                        })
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
                merge_timing(&mut timing, exact_timing);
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
        timing.service_ms = started.elapsed().as_millis() as u64;
        let result = lookup_state::build_lookup(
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
        );
        if let Ok(mut cache) = self.matrix_cache.lock() {
            cache.insert(cache_key, result.clone());
        }
        result
    }

    pub fn match_kind(&self, headword: &str, reading: Option<&str>) -> Option<String> {
        if headword.is_empty() {
            return None;
        }
        let normalized = normalize_form(headword);
        if self.any_exists(
            "SELECT EXISTS(SELECT 1 FROM entry_keys WHERE kind = 0 AND normalized_value = ?1)",
            &normalized,
        ) || self.any_exists(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE headword = ?1)",
            headword,
        ) || self.alias_exists(headword, &normalized)
            || self.any_exists(
                "SELECT EXISTS(SELECT 1 FROM alias_keys WHERE kind = 0 AND normalized_value = ?1)",
                &normalized,
            )
        {
            return Some("headword".to_string());
        }
        if is_kana_query(headword)
            && (self.any_exists(
                "SELECT EXISTS(SELECT 1 FROM entry_keys WHERE kind = 1 AND normalized_value = ?1)",
                &normalize_reading(headword),
            ) || self.any_exists(
                "SELECT EXISTS(SELECT 1 FROM alias_keys WHERE kind = 1 AND normalized_value = ?1)",
                &normalize_reading(headword),
            ))
        {
            return Some("reading".to_string());
        }
        if let Some(reading) = reading.filter(|value| !value.is_empty() && *value != "*") {
            for normalized_reading in reading_candidates(headword, reading) {
                if self.any_exists(
                    "SELECT EXISTS(SELECT 1 FROM entry_keys WHERE kind = 1 AND normalized_value = ?1)",
                    &normalized_reading,
                ) || self.any_exists(
                    "SELECT EXISTS(SELECT 1 FROM alias_keys WHERE kind = 1 AND normalized_value = ?1)",
                    &normalized_reading,
                ) {
                    return Some("reading".to_string());
                }
            }
        }
        None
    }

    fn any_exists(&self, sql: &str, value: &str) -> bool {
        self.databases.iter().any(|database| {
            database
                .connection
                .query_row(sql, [value], |row| row.get::<_, bool>(0))
                .unwrap_or(false)
        })
    }

    fn alias_exists(&self, value: &str, normalized: &str) -> bool {
        self.databases.iter().any(|database| {
            database
                .connection
                .query_row(
                    "SELECT EXISTS(
                         SELECT 1 FROM aliases
                         WHERE alias = ?1 OR normalized_alias = ?2
                     )",
                    [value, normalized],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap_or(false)
        })
    }

    pub fn contains_exact(&self, word: &str) -> bool {
        let normalized = normalize_form(word);
        if let Some(index) = &self.exact_index {
            return index.route(word, &normalized).any();
        }
        let cache_key = (word.to_string(), normalized.clone());
        if let Some(value) = self
            .exists_cache
            .lock()
            .ok()
            .and_then(|cache| cache.get(&cache_key).copied())
        {
            return value;
        }
        let value = self.databases.iter().any(|database| {
            database
                .connection
                .prepare_cached(
                    "SELECT EXISTS(
                         SELECT 1 FROM entry_keys WHERE kind = 0 AND normalized_value = ?1
                         UNION ALL
                         SELECT 1 FROM entries WHERE headword = ?2
                         UNION ALL
                         SELECT 1 FROM aliases WHERE alias = ?2 OR normalized_alias = ?1
                         UNION ALL
                         SELECT 1 FROM alias_keys WHERE kind = 0 AND normalized_value = ?1
                     )",
                )
                .ok()
                .and_then(|mut stmt| {
                    stmt.query_row([&normalized, word], |row| row.get::<_, bool>(0))
                        .ok()
                })
                .unwrap_or(false)
        });
        if let Ok(mut cache) = self.exists_cache.lock() {
            cache.insert(cache_key, value);
        }
        value
    }

    pub fn contains_exact_batch(&self, words: &HashSet<String>) -> HashSet<String> {
        if let Some(index) = &self.exact_index {
            let mut matched = HashSet::with_capacity(words.len());
            for word in words {
                let normalized = normalize_form(word);
                if index.route(word, &normalized).any() {
                    matched.insert(word.clone());
                }
            }
            return matched;
        }
        const BATCH_SIZE: usize = 2_000;
        let mut matched = HashSet::new();
        let candidates = words
            .iter()
            .map(|word| (word.as_str(), normalize_form(word)))
            .collect::<Vec<_>>();
        for batch in candidates.chunks(BATCH_SIZE) {
            let Ok(payload) = serde_json::to_string(batch) else {
                continue;
            };
            for database in &self.databases {
                let sql = "WITH candidates(word, normalized) AS (\
                               SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]')\
                               FROM json_each(?1)\
                           ) \
                           SELECT DISTINCT candidates.word \
                           FROM candidates JOIN entry_keys k \
                             ON k.kind = 0 AND k.normalized_value = candidates.normalized \
                           UNION \
                           SELECT DISTINCT candidates.word \
                           FROM candidates JOIN entries e ON e.headword = candidates.word \
                           UNION \
                           SELECT DISTINCT candidates.word \
                           FROM candidates JOIN aliases a \
                             ON a.alias = candidates.word OR a.normalized_alias = candidates.normalized \
                           UNION \
                           SELECT DISTINCT candidates.word \
                           FROM candidates JOIN alias_keys k \
                             ON k.kind = 0 AND k.normalized_value = candidates.normalized";
                let Ok(mut statement) = database.connection.prepare_cached(sql) else {
                    continue;
                };
                let Ok(rows) = statement.query_map([&payload], |row| row.get::<_, String>(0))
                else {
                    continue;
                };
                matched.extend(rows.flatten());
            }
        }
        matched
    }

    /// 供 `targets::build_profiled` 专用的跨单元缓存 + Layer 1 路由裁剪 + 批量 SQL 轻量元数据检索接口。
    pub(crate) fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
        let mut result: HashMap<String, Arc<Vec<TargetMetaEntry>>> =
            HashMap::with_capacity(words.len());
        let mut missing: Vec<(String, String, Option<ExactRouteMask>)> = Vec::new();
        let mut empty_misses: Vec<String> = Vec::new();
        if let Ok(mut cache) = self.target_meta_cache.lock() {
            for word in words {
                if let Some(cached) = cache.get(word) {
                    result.insert(word.clone(), cached);
                } else {
                    let norm = normalize_form(word);
                    if let Some(index) = &self.exact_index {
                        let mask = index.route(word, &norm);
                        if !mask.any() {
                            empty_misses.push(word.clone());
                            continue;
                        }
                        missing.push((word.clone(), norm, Some(mask)));
                    } else {
                        missing.push((word.clone(), norm, None));
                    }
                }
            }
            if !empty_misses.is_empty() {
                let empty_arc = Arc::new(Vec::new());
                for word in empty_misses {
                    result.insert(word.clone(), empty_arc.clone());
                    cache.insert(word, empty_arc.clone());
                }
            }
        } else {
            for word in words {
                let norm = normalize_form(word);
                let mask = self.exact_index.as_ref().map(|idx| idx.route(word, &norm));
                if mask.is_some_and(|m| !m.any()) {
                    result.insert(word.clone(), Arc::new(Vec::new()));
                } else {
                    missing.push((word.clone(), norm, mask));
                }
            }
        }
        if missing.is_empty() {
            return result;
        }

        // 若存在未建 entry_previews 的最小词典（如单元测试夹具），直接走精确回退并缓存。
        let all_have_previews = self.databases.iter().all(|db| db.has_previews);
        if !all_have_previews {
            let mut computed: Vec<(String, Arc<Vec<TargetMetaEntry>>)> =
                Vec::with_capacity(missing.len());
            for (word, _, _) in missing {
                let entries = self.build_target_meta_fallback(&word);
                let arc = Arc::new(entries);
                result.insert(word.clone(), arc.clone());
                computed.push((word, arc));
            }
            if let Ok(mut cache) = self.target_meta_cache.lock() {
                for (word, arc) in computed {
                    cache.insert(word, arc);
                }
            }
            return result;
        }

        let mut acc: HashMap<String, (Vec<TargetMetaEntry>, HashSet<String>)> =
            HashMap::with_capacity(missing.len());
        for (word, _, _) in &missing {
            acc.insert(word.clone(), (Vec::new(), HashSet::new()));
        }

        const BATCH_SIZE: usize = 1_500;
        let sql_direct_key = "WITH c(word, norm) AS (\
                                  SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]')\
                                  FROM json_each(?1)\
                              ) \
                              SELECT c.word, e.id, COALESCE(k.display_value, k.normalized_value), p.data \
                              FROM c \
                              JOIN entry_keys k ON k.kind = 0 AND k.normalized_value = c.norm \
                              JOIN entries e ON e.id = k.entry_id \
                              LEFT JOIN entry_previews p ON p.entry_id = e.id \
                              ORDER BY c.word, k.rank, e.id";
        let sql_direct_headword = "WITH c(word) AS (\
                                       SELECT value FROM json_each(?1)\
                                   ) \
                                   SELECT c.word, e.id, e.headword, p.data \
                                   FROM c \
                                   JOIN entries e ON e.headword = c.word \
                                   LEFT JOIN entry_previews p ON p.entry_id = e.id \
                                   ORDER BY c.word, e.id";
        let sql_alias = "WITH c(word, norm) AS (\
                             SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]')\
                             FROM json_each(?1)\
                         ) \
                         SELECT c.word, a.target, e.id, e.headword, p.data \
                         FROM c \
                         JOIN aliases a ON a.alias = c.word OR a.normalized_alias = c.norm \
                         LEFT JOIN entries e ON e.headword = a.target \
                         LEFT JOIN entry_previews p ON p.entry_id = e.id";

        let mut fallback_words: HashSet<String> = HashSet::new();

        for (database_index, database) in self.databases.iter().enumerate() {
            for chunk in missing.chunks(BATCH_SIZE) {
                // 1) 直查 entry_keys(kind = 0) —— 依据 Layer 1 路由位图跳过未收录本库的词
                let direct_key_pairs: Vec<(&str, &str)> = chunk
                    .iter()
                    .filter(|(_, _, mask)| {
                        mask.map_or(true, |m| m.has_direct_key(database_index))
                    })
                    .map(|(w, n, _)| (w.as_str(), n.as_str()))
                    .collect();

                let mut hit_in_db_direct: HashSet<String> = HashSet::new();
                if !direct_key_pairs.is_empty() {
                    if let Ok(payload) = serde_json::to_string(&direct_key_pairs) {
                        if let Ok(mut stmt) = database.connection.prepare_cached(sql_direct_key) {
                            if let Ok(rows) = stmt.query_map([&payload], |row| {
                                Ok((
                                    row.get::<_, String>(0)?,
                                    row.get::<_, i64>(1)?,
                                    row.get::<_, String>(2)?,
                                    row.get::<_, Option<Vec<u8>>>(3)?,
                                ))
                            }) {
                                for row in rows.flatten() {
                                    let (word, entry_id, fallback_headword, preview_bytes) = row;
                                    hit_in_db_direct.insert(word.clone());
                                    if let Some(bytes) = preview_bytes {
                                        if let Some((list, seen)) = acc.get_mut(&word) {
                                            if !Self::append_compact_preview(
                                                database,
                                                entry_id,
                                                &fallback_headword,
                                                &bytes,
                                                false,
                                                list,
                                                seen,
                                            ) {
                                                fallback_words.insert(word);
                                            }
                                        }
                                    } else {
                                        fallback_words.insert(word);
                                    }
                                }
                            }
                        }
                    }
                }

                // 2) 仅对本库 entry_keys(k=0) 未命中且存在 entries.headword 的词形查 headword
                let headword_candidates: Vec<&str> = chunk
                    .iter()
                    .filter(|(w, _, mask)| {
                        !hit_in_db_direct.contains(w)
                            && mask.map_or(true, |m| m.has_direct_headword(database_index))
                    })
                    .map(|(w, _, _)| w.as_str())
                    .collect();
                if !headword_candidates.is_empty() {
                    if let Ok(hw_payload) = serde_json::to_string(&headword_candidates) {
                        if let Ok(mut stmt) = database.connection.prepare_cached(sql_direct_headword)
                        {
                            if let Ok(rows) = stmt.query_map([&hw_payload], |row| {
                                Ok((
                                    row.get::<_, String>(0)?,
                                    row.get::<_, i64>(1)?,
                                    row.get::<_, String>(2)?,
                                    row.get::<_, Option<Vec<u8>>>(3)?,
                                ))
                            }) {
                                for row in rows.flatten() {
                                    let (word, entry_id, fallback_headword, preview_bytes) = row;
                                    if let Some(bytes) = preview_bytes {
                                        if let Some((list, seen)) = acc.get_mut(&word) {
                                            if !Self::append_compact_preview(
                                                database,
                                                entry_id,
                                                &fallback_headword,
                                                &bytes,
                                                false,
                                                list,
                                                seen,
                                            ) {
                                                fallback_words.insert(word);
                                            }
                                        }
                                    } else {
                                        fallback_words.insert(word);
                                    }
                                }
                            }
                        }
                    }
                }

                // 3) 批量别名跳转 —— 依据 Layer 1 路由位图跳过无别名词（减少 ~80%+ 无效别名 SQL）
                let alias_pairs: Vec<(&str, &str)> = chunk
                    .iter()
                    .filter(|(_, _, mask)| mask.map_or(true, |m| m.has_alias(database_index)))
                    .map(|(w, n, _)| (w.as_str(), n.as_str()))
                    .collect();
                let mut unresolved_aliases: Vec<(String, String)> = Vec::new();
                if !alias_pairs.is_empty() {
                    if let Ok(alias_payload) = serde_json::to_string(&alias_pairs) {
                        if let Ok(mut stmt) = database.connection.prepare_cached(sql_alias) {
                            if let Ok(rows) = stmt.query_map([&alias_payload], |row| {
                                Ok((
                                    row.get::<_, String>(0)?,
                                    row.get::<_, String>(1)?,
                                    row.get::<_, Option<i64>>(2)?,
                                    row.get::<_, Option<String>>(3)?,
                                    row.get::<_, Option<Vec<u8>>>(4)?,
                                ))
                            }) {
                                for row in rows.flatten() {
                                    let (word, target, entry_id, fallback_headword, preview_bytes) =
                                        row;
                                    match (entry_id, fallback_headword, preview_bytes) {
                                        (Some(eid), Some(hw), Some(bytes)) => {
                                            if let Some((list, seen)) = acc.get_mut(&word) {
                                                if !Self::append_compact_preview(
                                                    database,
                                                    eid,
                                                    &hw,
                                                    &bytes,
                                                    true,
                                                    list,
                                                    seen,
                                                ) {
                                                    fallback_words.insert(word);
                                                }
                                            }
                                        }
                                        (Some(_), _, None) => {
                                            fallback_words.insert(word);
                                        }
                                        (None, _, _) => {
                                            unresolved_aliases.push((word, target));
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }

                // 极少数未命中 entries.headword 的别名目标（<0.4%），精确回退 entry_keys 查询
                if !unresolved_aliases.is_empty() {
                    let mut timing = DictionaryLookupTiming::default();
                    for (word, target) in unresolved_aliases {
                        for entry in self.lookup_exact_in_database(
                            database_index,
                            &target,
                            "explicit_alias",
                            &mut timing,
                        ) {
                            if !is_substantive(&entry) {
                                continue;
                            }
                            if let Some((list, seen)) = acc.get_mut(&word) {
                                if seen.insert(entry.occurrence_id.clone()) {
                                    list.push(Self::target_meta_from_dict_entry(&entry, true));
                                }
                            }
                        }
                    }
                }
            }
        }

        // 若个别词条缺少 preview，走完整精确查询兜底以维持 100% 等价
        for word in fallback_words {
            let rebuilt = self.build_target_meta_fallback(&word);
            acc.insert(word, (rebuilt, HashSet::new()));
        }

        let mut to_cache: Vec<(String, Arc<Vec<TargetMetaEntry>>)> = Vec::with_capacity(acc.len());
        for (word, (list, _)) in acc {
            let arc = Arc::new(list);
            result.insert(word.clone(), arc.clone());
            to_cache.push((word, arc));
        }
        let exported = if let Ok(mut cache) = self.target_meta_cache.lock() {
            for (word, arc) in to_cache {
                cache.insert(word, arc);
            }
            cache.export_warm_snapshot(512)
        } else {
            None
        };
        if let Some((path, snapshot)) = exported {
            std::thread::spawn(move || {
                write_warm_snapshot(&path, &snapshot);
            });
        }
        result
    }

    fn append_compact_preview(
        database: &DictionaryDatabase,
        entry_id: i64,
        fallback_headword: &str,
        preview_bytes: &[u8],
        is_explicit_alias: bool,
        out: &mut Vec<TargetMetaEntry>,
        seen: &mut HashSet<String>,
    ) -> bool {
        let Ok(previews) = serde_json::from_slice::<Vec<CompactPreviewEntry>>(preview_bytes) else {
            return false;
        };
        if previews.is_empty() {
            return false;
        }
        let mut fallback_reading: Option<Option<String>> = None;
        for preview in previews {
            let substantive = !matches!(preview.entry_kind.as_str(), "navigation" | "redirect")
                && preview.has_definition;
            if !substantive {
                continue;
            }
            let occurrence_id = if preview.occurrence_suffix.is_empty() {
                format!("{}\u{1f}{entry_id}", database.name)
            } else {
                format!(
                    "{}\u{1f}{entry_id}\u{1f}{}",
                    database.name, preview.occurrence_suffix
                )
            };
            if !seen.insert(occurrence_id.clone()) {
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
            let reading_ref: Option<&str> = match preview.header.reading.as_deref() {
                Some(r) => Some(r),
                None => {
                    let cached = fallback_reading.get_or_insert_with(|| {
                        database
                            .connection
                            .prepare_cached(
                                "SELECT COALESCE(display_value, normalized_value) \
                                 FROM entry_keys \
                                 WHERE entry_id = ?1 AND kind = 1 \
                                 ORDER BY rank LIMIT 1",
                            )
                            .ok()
                            .and_then(|mut s| s.query_row([entry_id], |r| r.get::<_, String>(0)).ok())
                    });
                    cached.as_deref()
                }
            };
            let normalized_reading_lookup = reading_ref.map(normalize_reading);
            let normalized_reading_identity =
                reading_ref.map(lookup_state::normalize_reading_identity);
            let normalized_match_forms = if is_explicit_alias {
                Vec::new()
            } else {
                lookup_state::compute_normalized_match_forms(
                    headword,
                    &preview.header.display_form,
                    preview
                        .header
                        .scoped_forms
                        .iter()
                        .map(|f| (f.kind.as_str(), f.form.as_str())),
                )
            };
            out.push(TargetMetaEntry {
                is_explicit_alias,
                lexical,
                normalized_match_forms,
                normalized_reading_lookup,
                normalized_reading_identity,
            });
        }
        true
    }

    fn target_meta_from_dict_entry(entry: &DictEntry, is_explicit_alias: bool) -> TargetMetaEntry {
        let mut functional = false;
        let mut component = matches!(
            entry.entry_kind.as_str(),
            "prefix" | "suffix" | "bound_morpheme" | "kanji"
        );
        for label in entry
            .header
            .pos_tags
            .iter()
            .chain(entry.metadata_pos_tags.iter())
            .map(|t| t.label.as_str())
            .chain(entry.senses.iter().flat_map(|s| {
                s.tags
                    .iter()
                    .filter(|t| t.kind == "pos")
                    .map(|t| t.label.as_str())
            }))
        {
            if label.contains("助動") || label.contains("助詞") {
                functional = true;
            }
            if label.contains("接尾") || label.contains("接頭") {
                component = true;
            }
        }
        let substantive = is_substantive(entry);
        let reading_ref = entry.header.reading.as_deref().or(entry.reading.as_deref());
        let normalized_match_forms = if is_explicit_alias {
            Vec::new()
        } else {
            lookup_state::compute_normalized_match_forms(
                &entry.headword,
                &entry.header.display_form,
                entry
                    .header
                    .scoped_forms
                    .iter()
                    .map(|f| (f.kind.as_str(), f.form.as_str())),
            )
        };
        TargetMetaEntry {
            is_explicit_alias,
            lexical: !functional && !component && substantive,
            normalized_match_forms,
            normalized_reading_lookup: entry.reading.as_deref().map(normalize_reading),
            normalized_reading_identity: reading_ref.map(lookup_state::normalize_reading_identity),
        }
    }

    fn build_target_meta_fallback(&self, form: &str) -> Vec<TargetMetaEntry> {
        let mut timing = DictionaryLookupTiming::default();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for database_index in 0..self.databases.len() {
            for entry in
                self.lookup_exact_in_database(database_index, form, "exact_form", &mut timing)
            {
                if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                    out.push(Self::target_meta_from_dict_entry(&entry, false));
                }
            }
            for target in self.redirect_targets_in_database(database_index, form, &mut timing) {
                for entry in self.lookup_exact_in_database(
                    database_index,
                    &target,
                    "explicit_alias",
                    &mut timing,
                ) {
                    if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                        out.push(Self::target_meta_from_dict_entry(&entry, true));
                    }
                }
            }
        }
        out
    }

    pub fn resolve_exact_forms_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Vec<DictionaryEntryRef>> {
        const BATCH_SIZE: usize = 2_000;
        let mut result: HashMap<String, Vec<DictionaryEntryRef>> = HashMap::new();
        let candidates = words
            .iter()
            .map(|word| (word.as_str(), normalize_form(word)))
            .collect::<Vec<_>>();
        for batch in candidates.chunks(BATCH_SIZE) {
            let Ok(payload) = serde_json::to_string(batch) else {
                continue;
            };
            for database in &self.databases {
                let sql = "WITH candidates(word, normalized) AS (\
                               SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]')\
                               FROM json_each(?1)\
                           ) \
                           SELECT candidates.word, e.id, e.headword, \
                                  COALESCE(k.display_value, k.normalized_value), \
                                  (SELECT COALESCE(r.display_value, r.normalized_value) \
                                   FROM entry_keys r \
                                   WHERE r.entry_id = e.id AND r.kind = 1 \
                                   ORDER BY r.rank LIMIT 1), \
                                  'exact_form' \
                           FROM candidates JOIN entry_keys k \
                             ON k.kind = 0 AND k.normalized_value = candidates.normalized \
                           JOIN entries e ON e.id = k.entry_id \
                           UNION ALL \
                           SELECT candidates.word, e.id, e.headword, e.headword, \
                                  (SELECT COALESCE(r.display_value, r.normalized_value) \
                                   FROM entry_keys r \
                                   WHERE r.entry_id = e.id AND r.kind = 1 \
                                   ORDER BY r.rank LIMIT 1), \
                                  'headword' \
                           FROM candidates JOIN entries e ON e.headword = candidates.word";
                let Ok(mut statement) = database.connection.prepare_cached(sql) else {
                    continue;
                };
                let Ok(rows) = statement.query_map([&payload], |row| {
                    let query: String = row.get(0)?;
                    let entry_id: i64 = row.get(1)?;
                    let reading: Option<String> = row.get(4).ok();
                    Ok((
                        query,
                        DictionaryEntryRef {
                            entry_key: format!("{}\u{1f}{entry_id}", database.name),
                            dict_name: database.name.clone(),
                            headword: row.get(2)?,
                            matched_form: row.get(3)?,
                            match_type: row.get(5)?,
                            readings: reading.into_iter().collect(),
                        },
                    ))
                }) else {
                    continue;
                };
                for (query, reference) in rows.flatten() {
                    let references = result.entry(query).or_default();
                    if !references
                        .iter()
                        .any(|item| item.entry_key == reference.entry_key)
                    {
                        references.push(reference);
                    }
                }
            }
        }
        result
    }

    pub fn lookup(&self, headword: &str, reading: Option<&str>) -> Vec<DictEntry> {
        self.lookup_profiled(headword, reading)
            .0
            .into_iter()
            .flat_map(|entry| {
                self.load_entry_with_match(&entry.entry_key, &entry.match_type)
                    .unwrap_or_default()
            })
            .collect()
    }

    pub fn load_entry(&self, entry_key: &str) -> Result<Vec<DictEntry>, String> {
        self.load_entry_with_match(entry_key, "exact_form")
    }

    fn load_entry_with_match(
        &self,
        entry_key: &str,
        match_type: &str,
    ) -> Result<Vec<DictEntry>, String> {
        let (name, id) = entry_key.rsplit_once('\u{1f}').ok_or("词条引用无效")?;
        let entry_id: i64 = id.parse().map_err(|_| "词条引用无效")?;
        let database_index = self
            .databases
            .iter()
            .position(|database| database.name == name)
            .ok_or("词典已更新，请重新查询")?;
        let database = &self.databases[database_index];
        let row = database.connection.query_row(
            "SELECT e.id, COALESCE((SELECT COALESCE(k.display_value, k.normalized_value) FROM entry_keys k WHERE k.entry_id = e.id AND k.kind = 0 ORDER BY k.rank LIMIT 1), e.headword), e.headword, e.definition_block_id, e.definition_offset, e.definition_length, (SELECT COALESCE(r.display_value, r.normalized_value) FROM entry_keys r WHERE r.entry_id = e.id AND r.kind = 1 ORDER BY r.rank LIMIT 1) FROM entries e WHERE e.id = ?1",
            [entry_id], raw_entry,
        ).map_err(|error| error.to_string())?;
        let mut timing = DictionaryLookupTiming::default();
        let entries = self.materialize_full(
            database_index,
            std::iter::once(row),
            match_type,
            &mut timing,
        );
        if entries.is_empty() {
            return Err("词条内容读取失败".into());
        }
        Ok(entries)
    }

    /// 保留查询、定义块解压与富内容解析的真实耗时，供悬浮查词诊断使用。
    pub fn lookup_profiled(
        &self,
        headword: &str,
        reading: Option<&str>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        self.lookup_profiled_with_pos(headword, reading, None)
    }

    pub fn lookup_profiled_with_pos(
        &self,
        headword: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        let started = Instant::now();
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
        for database_index in 0..self.databases.len() {
            let direct_in_database = if route_mask.map_or(true, |m| m.has_direct(database_index)) {
                self.lookup_exact_in_database(database_index, headword, "exact_form", &mut timing)
            } else {
                Vec::new()
            };
            let has_content = direct_in_database.iter().any(|entry| {
                is_substantive(entry)
                    && lookup_state::entry_matches_reading(entry, effective_reading)
            });
            for entry in direct_in_database.iter().cloned() {
                if seen.insert(entry.occurrence_id.clone()) {
                    direct.push(entry);
                }
            }
            let mut targets = if route_mask.map_or(true, |m| m.has_alias(database_index)) {
                self.redirect_targets_in_database(database_index, headword, &mut timing)
            } else {
                Vec::new()
            };
            for target in direct_in_database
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
                alias_entries.extend(self.lookup_exact_in_database(
                    database_index,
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
                    .is_some_and(|character| is_kana_query(&character.to_string()))
            }) {
                for candidate in reading_candidates(headword, reading) {
                    let reading_entries = self.query_key_in_database(
                        database_index,
                        READING_KEY,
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
        if !direct.is_empty() {
            rank_entries(&mut direct, headword, normalized_reading.as_deref(), pos);
            timing.entries = direct.len();
            timing.service_ms = started.elapsed().as_millis() as u64;
            return (direct, timing);
        }

        if let Some(target) = compatibility_redirect_target(headword) {
            direct = self.lookup_exact(target, &mut timing);
            if !direct.is_empty() {
                for entry in &mut direct {
                    entry.match_type = "compatibility_alias".to_string();
                }
            }
        }
        rank_entries(&mut direct, headword, normalized_reading.as_deref(), pos);
        timing.entries = direct.len();
        timing.service_ms = started.elapsed().as_millis() as u64;
        (direct, timing)
    }

    pub fn lookup_exact_form_profiled_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        let started = Instant::now();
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
        for database_index in 0..self.databases.len() {
            if route_mask.map_or(true, |m| m.has_direct(database_index)) {
                for entry in
                    self.lookup_exact_in_database(database_index, form, "exact_form", &mut timing)
                {
                    if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                        entries.push(entry);
                    }
                }
            }
            // 连续候选沿词典自身的别名查询，例如めいっぱい→目一杯。
            if route_mask.map_or(true, |m| m.has_alias(database_index)) {
                for target in self.redirect_targets_in_database(database_index, form, &mut timing) {
                    for mut entry in self.lookup_exact_in_database(
                        database_index,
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
        timing.service_ms = started.elapsed().as_millis() as u64;
        (entries, timing)
    }

    pub fn lookup_exact_form_full_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> Vec<DictEntry> {
        self.lookup_exact_form_profiled_with_pos(form, reading, pos)
            .0
            .into_iter()
            .flat_map(|entry| {
                self.load_entry_with_match(&entry.entry_key, &entry.match_type)
                    .unwrap_or_default()
            })
            .collect()
    }

    fn complete_form_availability(
        &self,
        seeds: &mut [lookup_state::DictionaryFormSeed],
        discovery_entries: &[DictEntry],
        requested_reading: Option<&str>,
        timing: &mut DictionaryLookupTiming,
    ) {
        let words = seeds
            .iter()
            .flat_map(|seed| {
                seed.variants
                    .iter()
                    .map(|variant| variant.surface_form.clone())
            })
            .collect::<HashSet<_>>();
        let started = Instant::now();
        let references = self.resolve_exact_forms_batch(&words);
        timing.sqlite_ms += started.elapsed().as_millis() as u64;
        for seed in seeds {
            seed.available_dictionary_names.clear();
            for database in &self.databases {
                let discovered = discovery_entries.iter().any(|entry| {
                    entry.dict_name == database.name
                        && is_substantive(entry)
                        && lookup_state::entry_matches_reading(entry, requested_reading)
                        && lookup_state::entry_matches_form(entry, &seed.display_form)
                });
                let mut available = discovered;
                for variant in &seed.variants {
                    if available {
                        break;
                    }
                    available = references.get(&variant.surface_form).is_some_and(|items| {
                        items.iter().any(|item| {
                            item.dict_name == database.name
                                && reference_matches_reading(item, requested_reading)
                        })
                    });
                }
                if available && !seed.available_dictionary_names.contains(&database.name) {
                    seed.available_dictionary_names.push(database.name.clone());
                }
            }
        }
    }

    fn lookup_exact(&self, headword: &str, timing: &mut DictionaryLookupTiming) -> Vec<DictEntry> {
        let mut results = self.query_key(FORM_KEY, &normalize_form(headword), "exact_form", timing);
        if results.is_empty() {
            results = self.query_exact_headword(headword, timing);
        }
        results
    }

    fn redirect_targets_in_database(
        &self,
        database_index: usize,
        headword: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<String> {
        let started = Instant::now();
        let normalized = normalize_form(headword);
        let mut targets = Vec::new();
        let database = &self.databases[database_index];
        if let Ok(mut statement) = database.connection.prepare_cached(
            "SELECT target FROM aliases \
             WHERE alias = ?1 OR normalized_alias = ?2",
        ) {
            targets = statement
                .query_map([headword, &normalized], |row| row.get::<_, String>(0))
                .map(|rows| rows.flatten().collect::<Vec<_>>())
                .unwrap_or_default();
        }
        targets.sort();
        targets.dedup();
        timing.redirect_ms += started.elapsed().as_millis() as u64;
        targets
    }

    fn query_key(
        &self,
        kind: i64,
        value: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let mut results = Vec::new();
        for database_index in 0..self.databases.len() {
            results.extend(self.query_key_in_database(
                database_index,
                kind,
                value,
                match_type,
                timing,
            ));
        }
        results
    }

    fn query_key_in_database(
        &self,
        database_index: usize,
        kind: i64,
        value: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let sql = "SELECT e.id, CASE WHEN k.kind = 1 THEN COALESCE((\
                             SELECT COALESCE(form.display_value, form.normalized_value) \
                             FROM entry_keys form \
                             WHERE form.entry_id = e.id AND form.kind = 0 \
                             ORDER BY form.rank LIMIT 1\
                         ), e.headword) ELSE COALESCE(k.display_value, k.normalized_value) END, e.headword, \
                          e.definition_block_id, e.definition_offset, e.definition_length, \
                          (SELECT COALESCE(r.display_value, r.normalized_value) \
                           FROM entry_keys r \
                           WHERE r.entry_id = e.id AND r.kind = 1 \
                           ORDER BY r.rank LIMIT 1) \
                   FROM entry_keys k JOIN entries e ON e.id = k.entry_id \
                   WHERE k.kind = ?1 AND k.normalized_value = ?2 \
                   ORDER BY k.rank, e.id";
        let database = &self.databases[database_index];
        let Ok(mut statement) = database.connection.prepare_cached(sql) else {
            return Vec::new();
        };
        let query_started = Instant::now();
        let Ok(rows) = statement.query_map((kind, value), raw_entry) else {
            return Vec::new();
        };
        let rows = rows.flatten().collect::<Vec<_>>();
        timing.sqlite_ms += query_started.elapsed().as_millis() as u64;
        if rows.is_empty() {
            return Vec::new();
        }
        self.materialize_index(database_index, rows.into_iter(), match_type, timing)
    }

    fn query_exact_headword(
        &self,
        value: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let mut results = Vec::new();
        for database_index in 0..self.databases.len() {
            results.extend(self.query_exact_headword_in_database(
                database_index,
                value,
                "exact_headword",
                timing,
            ));
        }
        results
    }

    fn query_exact_headword_in_database(
        &self,
        database_index: usize,
        value: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let sql = "SELECT e.id, COALESCE((\
                          SELECT COALESCE(k.display_value, k.normalized_value) \
                          FROM entry_keys k \
                          WHERE k.entry_id = e.id AND k.kind = 0 \
                          ORDER BY k.rank LIMIT 1\
                      ), e.headword), e.headword, \
                      e.definition_block_id, e.definition_offset, e.definition_length, \
                      (SELECT COALESCE(r.display_value, r.normalized_value) \
                       FROM entry_keys r \
                       WHERE r.entry_id = e.id AND r.kind = 1 \
                       ORDER BY r.rank LIMIT 1) \
                   FROM entries e WHERE e.headword = ?1 ORDER BY e.id";
        let database = &self.databases[database_index];
        let Ok(mut statement) = database.connection.prepare_cached(sql) else {
            return Vec::new();
        };
        let query_started = Instant::now();
        let Ok(rows) = statement.query_map([value], raw_entry) else {
            return Vec::new();
        };
        let rows = rows.flatten().collect::<Vec<_>>();
        timing.sqlite_ms += query_started.elapsed().as_millis() as u64;
        if rows.is_empty() {
            return Vec::new();
        }
        self.materialize_index(database_index, rows.into_iter(), match_type, timing)
    }

    fn lookup_exact_in_database(
        &self,
        database_index: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        // 别名目标 97%+ 含词典括注（【/〖），优先查 entries.headword 避免首查 entry_keys 空跑。
        if match_type == "explicit_alias" && (headword.contains('【') || headword.contains('〖')) {
            let results = self.query_exact_headword_in_database(
                database_index,
                headword,
                match_type,
                timing,
            );
            if !results.is_empty() {
                return results;
            }
        }
        let mut results = self.query_key_in_database(
            database_index,
            FORM_KEY,
            &normalize_form(headword),
            match_type,
            timing,
        );
        if results.is_empty() {
            results =
                self.query_exact_headword_in_database(database_index, headword, match_type, timing);
        }
        results
    }

    fn materialize_index(
        &self,
        database_index: usize,
        rows: impl Iterator<Item = RawEntry>,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let database = &self.databases[database_index];
        if !database.has_previews {
            return self.materialize_full(database_index, rows, match_type, timing);
        }
        let Ok(mut previews_query) = database
            .connection
            .prepare_cached("SELECT data FROM entry_previews WHERE entry_id = ?1")
        else {
            return self.materialize_full(database_index, rows, match_type, timing);
        };
        rows.flat_map(|row| {
            let previews = previews_query
                .query_row([row.entry_id], |item| item.get::<_, Vec<u8>>(0))
                .ok()
                .and_then(|data| serde_json::from_slice::<Vec<DictionaryEntryPreview>>(&data).ok());
            let Some(previews) = previews.filter(|previews| !previews.is_empty()) else {
                return self.materialize_full(
                    database_index,
                    std::iter::once(row),
                    match_type,
                    timing,
                );
            };
            let entry_key = format!("{}\u{1f}{}", database.name, row.entry_id);
            previews
                .into_iter()
                .map(|preview| {
                    let occurrence_id = if preview.occurrence_suffix.is_empty() {
                        entry_key.clone()
                    } else {
                        format!("{entry_key}\u{1f}{}", preview.occurrence_suffix)
                    };
                    let headword = if preview.header.display_form.is_empty() {
                        row.headword.clone()
                    } else {
                        preview.header.display_form.clone()
                    };
                    let reading = preview
                        .header
                        .reading
                        .clone()
                        .or_else(|| row.reading.clone());
                    DictEntry {
                        entry_key: entry_key.clone(),
                        dict_name: database.name.clone(),
                        headword,
                        reading,
                        is_preferred: false,
                        definition_html: String::new(),
                        content_blocks: Vec::new(),
                        match_type: match_type.to_string(),
                        links: preview.links,
                        occurrence_id,
                        source_record_index: preview.source_record_index,
                        entry_kind: preview.entry_kind,
                        header: preview.header,
                        senses: Vec::new(),
                        sections: Vec::new(),
                        adapter_diagnostics: preview.adapter_diagnostics,
                        match_evidence: Some(DictionaryMatchEvidence {
                            kind: match_type.into(),
                            query_form: String::new(),
                            matched_form: Some(row.headword.clone()),
                            requested_reading: None,
                            reading_match: "absent".into(),
                            pos_match: "unknown".into(),
                            dictionary_local: match_type == "explicit_alias",
                            penalties: Vec::new(),
                            score: 0,
                        }),
                        raw_definition: None,
                        content_loaded: false,
                        has_definition: preview.has_definition,
                        style_profile: preview.style_profile,
                        metadata_pos_tags: preview.metadata_pos_tags,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect()
    }

    fn materialize_full(
        &self,
        database_index: usize,
        rows: impl Iterator<Item = RawEntry>,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let database = &self.databases[database_index];
        rows.flat_map(|row| {
            let Some(definition) = self.load_definition(database_index, &row, timing) else {
                return Vec::new();
            };
            self.entries(
                database_index,
                database.name.clone(),
                row.entry_id,
                row.headword,
                row.raw_headword,
                definition,
                row.reading,
                match_type,
                timing,
            )
        })
        .collect()
    }

    fn load_definition(
        &self,
        database_index: usize,
        row: &RawEntry,
        timing: &mut DictionaryLookupTiming,
    ) -> Option<String> {
        let started = Instant::now();
        let key = (database_index, row.definition_block_id);
        let cached = self
            .definition_cache
            .lock()
            .ok()
            .and_then(|mut cache| cache.get(key));
        let block = if let Some(block) = cached {
            timing.definition_cache_hits += 1;
            block
        } else {
            timing.definition_cache_misses += 1;
            let database = &self.databases[database_index];
            let (expected_size, compressed): (usize, Vec<u8>) = database
                .connection
                .query_row(
                    "SELECT uncompressed_size, data FROM definition_blocks WHERE id = ?1",
                    [row.definition_block_id],
                    |result| Ok((result.get(0)?, result.get(1)?)),
                )
                .ok()?;
            let mut decoder = ZlibDecoder::new(compressed.as_slice());
            let mut decoded = Vec::with_capacity(expected_size);
            decoder.read_to_end(&mut decoded).ok()?;
            if decoded.len() != expected_size {
                log::warn!("词典 definition block 解压长度不一致");
                return None;
            }
            let decoded = Arc::new(decoded);
            if let Ok(mut cache) = self.definition_cache.lock() {
                cache.insert(key, decoded.clone());
            }
            decoded
        };
        let end = row.definition_offset.checked_add(row.definition_length)?;
        let bytes = block.get(row.definition_offset..end)?;
        let definition = String::from_utf8(bytes.to_vec()).ok();
        timing.definition_ms += started.elapsed().as_millis() as u64;
        definition
    }

    fn entries(
        &self,
        database_index: usize,
        dict_name: String,
        entry_id: i64,
        headword: String,
        raw_headword: String,
        definition: String,
        structured_reading: Option<String>,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let started = Instant::now();
        let key = (database_index, entry_id);
        let presentations = self
            .presentation_cache
            .lock()
            .ok()
            .and_then(|mut cache| cache.get(key))
            .unwrap_or_else(|| {
                let value = presentation::present(
                    &dict_name,
                    &headword,
                    &raw_headword,
                    structured_reading.as_deref(),
                    &definition,
                );
                if let Ok(mut cache) = self.presentation_cache.lock() {
                    cache.insert(key, value.clone());
                }
                value
            });
        let source_entry_key = format!("{dict_name}\u{1f}{entry_id}");
        let entries = presentations
            .into_iter()
            .map(|presentation| {
                let has_definition = !presentation.definition_html.trim().is_empty();
                let occurrence_id = if presentation.occurrence_suffix.is_empty() {
                    source_entry_key.clone()
                } else {
                    format!("{source_entry_key}\u{1f}{}", presentation.occurrence_suffix)
                };
                let display_form = if presentation.header.display_form.is_empty() {
                    headword.clone()
                } else {
                    presentation.header.display_form.clone()
                };
                let reading = presentation
                    .header
                    .reading
                    .clone()
                    .or_else(|| structured_reading.clone());
                DictEntry {
                    entry_key: source_entry_key.clone(),
                    dict_name: dict_name.clone(),
                    headword: display_form,
                    reading,
                    is_preferred: false,
                    definition_html: presentation.definition_html,
                    style_profile: presentation.style_profile,
                    content_blocks: presentation.content_blocks,
                    match_type: match_type.to_string(),
                    links: presentation.links,
                    occurrence_id,
                    source_record_index: presentation.source_record_index,
                    entry_kind: presentation.entry_kind,
                    header: presentation.header,
                    senses: presentation.senses,
                    sections: presentation.sections,
                    adapter_diagnostics: presentation.diagnostics,
                    match_evidence: Some(DictionaryMatchEvidence {
                        kind: match_type.to_string(),
                        query_form: String::new(),
                        matched_form: Some(headword.clone()),
                        requested_reading: None,
                        reading_match: "absent".to_string(),
                        pos_match: "unknown".to_string(),
                        dictionary_local: matches!(match_type, "explicit_alias"),
                        penalties: Vec::new(),
                        score: 0,
                    }),
                    raw_definition: Some(definition.clone()),
                    content_loaded: true,
                    has_definition,
                    metadata_pos_tags: Vec::new(),
                }
            })
            .collect();
        timing.presentation_ms += started.elapsed().as_millis() as u64;
        entries
    }
}

fn raw_entry(row: &Row<'_>) -> rusqlite::Result<RawEntry> {
    Ok(RawEntry {
        entry_id: row.get(0)?,
        headword: row.get(1)?,
        raw_headword: row.get(2)?,
        definition_block_id: row.get(3)?,
        definition_offset: row.get(4)?,
        definition_length: row.get(5)?,
        reading: row.get(6).ok(),
    })
}

fn is_substantive(entry: &DictEntry) -> bool {
    !matches!(entry.entry_kind.as_str(), "navigation" | "redirect")
        && (entry.has_definition
            || !entry.senses.is_empty()
            || !entry.sections.is_empty()
            || !entry.content_blocks.is_empty())
}

fn reference_matches_reading(
    reference: &DictionaryEntryRef,
    requested_reading: Option<&str>,
) -> bool {
    let Some(requested) = requested_reading.filter(|value| !value.is_empty() && *value != "*")
    else {
        return true;
    };
    let requested = normalize_reading(requested);
    reference.readings.is_empty()
        || reference
            .readings
            .iter()
            .any(|reading| normalize_reading(reading) == requested)
}

fn ordered_dictionary_names(available: Vec<String>, priority_list: &[String]) -> Vec<String> {
    let mut ordered = priority_list
        .iter()
        .filter(|name| available.contains(name))
        .cloned()
        .collect::<Vec<_>>();
    for name in available {
        if !ordered.contains(&name) {
            ordered.push(name);
        }
    }
    ordered
}

fn merge_timing(target: &mut DictionaryLookupTiming, source: DictionaryLookupTiming) {
    target.redirect_ms += source.redirect_ms;
    target.sqlite_ms += source.sqlite_ms;
    target.definition_ms += source.definition_ms;
    target.presentation_ms += source.presentation_ms;
    target.definition_cache_hits += source.definition_cache_hits;
    target.definition_cache_misses += source.definition_cache_misses;
}

fn compatibility_redirect_target(headword: &str) -> Option<&'static str> {
    match normalize_form(headword).as_str() {
        "だっせえ" => Some("ダサい"),
        _ => None,
    }
}

pub(super) fn rank_entries(
    entries: &mut [DictEntry],
    query: &str,
    requested: Option<&str>,
    requested_pos: Option<&PosTag>,
) {
    let normalized_query = normalize_form(query);
    for entry in entries.iter_mut() {
        let mut score = match entry.match_type.as_str() {
            "exact_headword" => 180,
            "exact_form" => 160,
            "explicit_alias" => 120,
            "compatibility_alias" => 105,
            "reading_fallback" => 55,
            "fuzzy" => 10,
            _ => 80,
        };
        let mut penalties = Vec::new();
        if normalize_form(&entry.header.display_form) == normalized_query
            || normalize_form(&entry.headword) == normalized_query
        {
            score += 45;
        }
        let reading_match = match (requested, entry.reading.as_deref()) {
            (Some(requested), Some(reading)) if normalize_reading(reading) == requested => {
                score += 30;
                "exact"
            }
            (Some(_), Some(_)) => {
                score -= 45;
                penalties.push("reading_conflict".to_string());
                "conflict"
            }
            (Some(_), None) => "absent",
            (None, _) => "absent",
        };
        let pos_match = pos_compatibility(requested_pos, entry);
        match pos_match {
            // 词性只作为软证据。上游分词结果与词典底层分类并不总能一一对应，
            // 不能仅凭 POS 冲突把真实 occurrence 压到候选列表之外。
            "exact" => score += 24,
            "compatible" => score += 12,
            "conflict" => {
                score -= 20;
                penalties.push("pos_conflict".to_string());
            }
            _ => {}
        }
        match entry.entry_kind.as_str() {
            "kanji" => {
                score -= 80;
                penalties.push("kanji_entry".to_string());
            }
            "surname" => {
                score -= 65;
                penalties.push("surname".to_string());
            }
            "prefix" | "suffix" | "bound_morpheme" => {
                if !query.starts_with('-') && !query.ends_with('-') {
                    score -= 75;
                    penalties.push("bound_morpheme".to_string());
                }
            }
            "navigation" | "redirect" => {
                score -= 120;
                penalties.push("navigation_only".to_string());
            }
            _ => {}
        }
        if entry.reading.as_deref().is_some_and(|reading| {
            (reading.starts_with('-') || reading.ends_with('-'))
                && !query.starts_with('-')
                && !query.ends_with('-')
        }) {
            score -= 60;
            if !penalties.iter().any(|penalty| penalty == "bound_morpheme") {
                penalties.push("bound_morpheme".to_string());
            }
        }
        entry.is_preferred = false;
        let matches_form = lookup_state::entry_matches_form(entry, query);
        if let Some(evidence) = entry.match_evidence.as_mut() {
            if entry.match_type == "explicit_alias" {
                evidence.kind = "explicit_alias".to_string();
            } else {
                evidence.kind = if matches_form && reading_match == "conflict" {
                    "form_fallback"
                } else if !matches_form && reading_match == "exact" {
                    "reading_fallback"
                } else {
                    &entry.match_type
                }
                .to_string();
                evidence.query_form = query.to_string();
            }
            evidence.requested_reading = requested.map(str::to_string);
            evidence.reading_match = reading_match.to_string();
            evidence.pos_match = pos_match.to_string();
            evidence.penalties = penalties;
            evidence.score = score;
        }
    }
    entries.sort_by(|left, right| {
        let reading_order = |entry: &DictEntry| match entry
            .match_evidence
            .as_ref()
            .map(|evidence| evidence.reading_match.as_str())
        {
            Some("exact") => 0,
            Some("conflict") => 2,
            _ => 1,
        };
        let left_score = left.match_evidence.as_ref().map_or(0, |value| value.score);
        let right_score = right.match_evidence.as_ref().map_or(0, |value| value.score);
        reading_order(left)
            .cmp(&reading_order(right))
            .then_with(|| right_score.cmp(&left_score))
            .then_with(|| left.dict_name.cmp(&right.dict_name))
            .then_with(|| left.source_record_index.cmp(&right.source_record_index))
    });
    let mut dictionary_indices = HashMap::<String, Vec<usize>>::new();
    for (index, entry) in entries.iter().enumerate() {
        dictionary_indices
            .entry(entry.dict_name.clone())
            .or_default()
            .push(index);
    }
    for indices in dictionary_indices.values() {
        let substantive = indices
            .iter()
            .copied()
            .filter(|index| {
                !matches!(
                    entries[*index].entry_kind.as_str(),
                    "navigation" | "redirect"
                )
            })
            .collect::<Vec<_>>();
        let candidates = if substantive.is_empty() {
            indices.as_slice()
        } else {
            substantive.as_slice()
        };
        let Some(best_index) = candidates.first().copied() else {
            continue;
        };
        let best_score = entries[best_index]
            .match_evidence
            .as_ref()
            .map_or(i32::MIN, |evidence| evidence.score);
        let second_score = candidates.get(1).and_then(|index| {
            entries[*index]
                .match_evidence
                .as_ref()
                .map(|evidence| evidence.score)
        });
        let has_clear_margin = second_score.is_none_or(|score| best_score - score >= 16);
        if best_score >= 80 && has_clear_margin {
            entries[best_index].is_preferred = true;
        }
    }
}

fn pos_compatibility(requested: Option<&PosTag>, entry: &DictEntry) -> &'static str {
    let Some(requested) = requested else {
        return "unknown";
    };
    let labels = entry
        .header
        .pos_tags
        .iter()
        .chain(
            entry
                .senses
                .iter()
                .flat_map(dictionary_sense_tags)
                .filter(|tag| tag.kind == "pos"),
        )
        .map(|tag| tag.label.as_str())
        .collect::<Vec<_>>();
    if labels.is_empty() {
        return match entry.entry_kind.as_str() {
            "surname" if requested.major == "名詞" => "compatible",
            "prefix" | "suffix" | "bound_morpheme"
                if requested.sub1.contains("接尾") || requested.sub1.contains("接頭") =>
            {
                "compatible"
            }
            "surname" | "kanji" | "prefix" | "suffix" | "bound_morpheme" => "conflict",
            _ => "unknown",
        };
    }
    if labels.iter().all(|label| label.contains("連語")) {
        return "unknown";
    }
    let markers = match requested.major.as_str() {
        "動詞" => &["動"][..],
        "形容詞" => &["形"][..],
        "副詞" => &["副"][..],
        "連体詞" => &["連体"][..],
        "接続詞" => &["接続", "接"][..],
        "名詞" => &["名", "姓"][..],
        "助詞" => &["助詞"][..],
        "助動詞" => &["助動"][..],
        "感動詞" => &["感"][..],
        _ => &[][..],
    };
    if markers.is_empty() {
        return "unknown";
    }
    if labels
        .iter()
        .any(|label| markers.iter().any(|marker| label.contains(marker)))
    {
        "exact"
    } else {
        "conflict"
    }
}

fn dictionary_sense_tags(
    sense: &crate::dictionary::model::DictionarySense,
) -> Box<dyn Iterator<Item = &crate::dictionary::model::DictionaryTag> + '_> {
    Box::new(
        sense
            .tags
            .iter()
            .chain(sense.children.iter().flat_map(dictionary_sense_tags)),
    )
}

pub(super) fn normalize_reading(value: &str) -> String {
    normalize_form(value)
        .chars()
        .map(|character| {
            if ('\u{3041}'..='\u{3096}').contains(&character) {
                char::from_u32(character as u32 + 0x60).unwrap_or(character)
            } else {
                character
            }
        })
        .collect()
}

fn normalize_form(value: &str) -> String {
    value
        .nfkc()
        .map(|character| match character {
            '繋' => '繫',
            _ => character,
        })
        .filter(|character| {
            !character.is_whitespace()
                && !matches!(
                    character,
                    '・' | '･' | '-' | '‐' | '‑' | '‒' | '–' | '—' | '―'
                )
        })
        .collect()
}

pub(super) fn is_kana_query(value: &str) -> bool {
    let mut has_kana = false;
    for character in normalize_form(value).chars() {
        if ('\u{3041}'..='\u{30ff}').contains(&character) || character == 'ー' {
            has_kana = true;
        } else {
            return false;
        }
    }
    has_kana
}

fn reading_candidates(headword: &str, reading: &str) -> Vec<String> {
    let normalized = normalize_reading(reading);
    let mut candidates = vec![normalized.clone()];
    let Some(base_ending) = headword
        .chars()
        .last()
        .filter(|character| ('\u{3041}'..='\u{30ff}').contains(character))
    else {
        return candidates;
    };
    let normalized_ending = normalize_reading(&base_ending.to_string());
    let Some(ending) = normalized_ending.chars().next() else {
        return candidates;
    };
    let mut characters = normalized.chars().collect::<Vec<_>>();
    if let Some(last) = characters.last_mut() {
        if ('\u{30a1}'..='\u{30ff}').contains(last) && *last != ending {
            let inflection_row = match ending {
                'ウ' => "ワイウエオッ",
                'ク' => "カキクケコイッ",
                'グ' => "ガギグゲゴイッ",
                'ス' => "サシスセソ",
                'ツ' => "タチツテトッ",
                'ヌ' => "ナニヌネノン",
                'ブ' => "バビブベボン",
                'ム' => "マミムメモン",
                'ル' => "ラリルレロッ",
                _ => "",
            };
            let candidate = if inflection_row.contains(*last) {
                *last = ending;
                characters.into_iter().collect()
            } else {
                format!("{normalized}{ending}")
            };
            candidates.push(candidate);
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::DictionaryEngine;
    use crate::dictionary::bundle::{BASE_SCHEMA, SEARCH_SCHEMA};
    use flate2::{write::ZlibEncoder, Compression};
    use rusqlite::{params, Connection};
    use std::io::Write;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn create_reading_database(path: &Path, source_name: &str, reading: &str) {
        let connection = Connection::open(path).unwrap();
        connection.execute_batch(BASE_SCHEMA).unwrap();
        connection
            .execute(
                "INSERT INTO metadata VALUES(1, 4, 1, ?1, 'test', 1, 0, 2)",
                [source_name],
            )
            .unwrap();
        let definition = format!("<p><hy>私</hy>{source_name}の私</p>");
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(definition.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        connection
            .execute(
                "INSERT INTO definition_blocks VALUES(1, ?1, ?2)",
                params![definition.len(), compressed],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO entries VALUES(1, ?1, 1, 0, ?2)",
                params![format!("{reading}【私】"), definition.len()],
            )
            .unwrap();
        connection
            .execute("INSERT INTO entry_keys VALUES(1, 0, '私', '私', 0)", [])
            .unwrap();
        connection
            .execute(
                "INSERT INTO entry_keys VALUES(1, 1, ?1, ?2, 0)",
                params![super::normalize_reading(reading), reading],
            )
            .unwrap();
        connection.execute_batch(SEARCH_SCHEMA).unwrap();
    }

    #[test]
    fn matrix_entries_and_availability_share_the_requested_reading() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("readux-matrix-reading-{nonce}"));
        std::fs::create_dir_all(&directory).unwrap();
        create_reading_database(&directory.join("compatible.sqlite"), "兼容大辞林", "わたし");
        create_reading_database(&directory.join("conflict.sqlite"), "冲突大辞林", "わたくし");

        let engine = DictionaryEngine::new(&directory).unwrap();
        let lookup = engine.lookup_matrix_profiled(
            "わたし",
            Some("わたし"),
            Some("ワタシ"),
            None,
            Some("私"),
            &["冲突大辞林".to_string(), "兼容大辞林".to_string()],
        );
        let form = lookup
            .forms
            .iter()
            .find(|form| form.display_form == "私")
            .unwrap_or_else(|| {
                panic!(
                    "forms={:?}, entries={:?}",
                    lookup.forms,
                    lookup
                        .entries
                        .iter()
                        .map(|entry| (&entry.dict_name, &entry.headword, &entry.reading))
                        .collect::<Vec<_>>()
                )
            });

        assert_eq!(form.readings, vec!["わたし"]);
        assert!(!form.dictionaries[0].available);
        assert!(form.dictionaries[1].available);
        assert!(lookup.forms.iter().all(|form| {
            form.dictionaries
                .iter()
                .any(|dictionary| dictionary.available)
        }));
        assert_eq!(lookup.entries.len(), 1);
        assert_eq!(lookup.entries[0].dict_name, "兼容大辞林");
        assert_eq!(lookup.entries[0].reading.as_deref(), Some("わたし"));

        drop(engine);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn structured_forms_readings_aliases_and_variants_resolve() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("readux-dictionary-{nonce}"));
        std::fs::create_dir_all(&directory).unwrap();
        let database = directory.join("test.sqlite");
        let connection = Connection::open(&database).unwrap();
        connection.execute_batch(BASE_SCHEMA).unwrap();
        connection
            .execute(
                "INSERT INTO metadata VALUES(1, 4, 1, '三省堂Super大辞林3.1', 'test', 7, 2, 7)",
                [],
            )
            .unwrap();
        let entries = [
            (1, "けいさつしょ【警察署】", "<p>警察署释义</p>"),
            (2, "つなぐ【繫ぐ】", "<p>繫ぐ释义</p>"),
            (3, "いる", "<p>☞ <a href=\"entry://いる【入る】\">いる【入る】</a><br>☞ <a href=\"entry://いる【居る】\">いる【居る】</a></p>"),
            (4, "いる【入る】", "<p><span class=\"bss\">いる</span> 入る释义</p>"),
            (5, "こ【子】", "<p><span class=\"bss\">こ</span>【<hy>子</hy>】<br><div><div class=\"no\">①</div><div class=\"lefta\">子供。⇔<a href=\"entry://親\">親</a>・<a href=\"entry://祖\">祖</a>。</div></div></p>"),
            (6, "ダサい", "<p>野暮ったい。</p>"),
            (7, "ださい【駄才】", "<p>才能がないこと。</p>"),
            (8, "こうこうせい【向光性】", "<p>向光性释义</p>"),
        ];
        for (id, headword, definition) in entries {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(definition.as_bytes()).unwrap();
            let compressed = encoder.finish().unwrap();
            connection
                .execute(
                    "INSERT INTO definition_blocks VALUES(?1, ?2, ?3)",
                    params![id, definition.len(), compressed],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO entries VALUES(?1, ?2, ?1, 0, ?3)",
                    params![id, headword, definition.len()],
                )
                .unwrap();
        }
        connection
            .execute(
                "INSERT INTO aliases VALUES('けいさつしょ', NULL, 'けいさつしょ【警察署】')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO aliases VALUES('ダサい', NULL, 'ださい【駄才】')",
                [],
            )
            .unwrap();
        let keys = [
            (1, 0, "警察署", None, 0),
            (1, 1, "ケイサツショ", Some("けいさつしょ"), 0),
            (2, 0, "繫ぐ", None, 0),
            (2, 1, "ツナグ", Some("つなぐ"), 0),
            (3, 0, "いる", None, 0),
            (3, 1, "イル", Some("いる"), 0),
            (4, 0, "入る", None, 0),
            (4, 1, "イル", Some("いる"), 0),
            (5, 0, "子", None, 0),
            (5, 1, "コ", Some("こ"), 0),
            (6, 0, "ダサい", None, 0),
            (6, 1, "ダサイ", Some("ださい"), 0),
            (7, 0, "駄才", None, 0),
            (7, 1, "ダサイ", Some("ださい"), 0),
            (8, 0, "向光性", None, 0),
            (8, 1, "コウコウセイ", Some("こうこうせい"), 0),
        ];
        for key in keys {
            connection
                .execute(
                    "INSERT INTO entry_keys VALUES(?1, ?2, ?3, ?4, ?5)",
                    params![key.0, key.1, key.2, key.3, key.4],
                )
                .unwrap();
        }
        connection.execute_batch(SEARCH_SCHEMA).unwrap();
        drop(connection);

        let engine = DictionaryEngine::new(&directory).unwrap();
        let kanji = engine.lookup("警察署", Some("ケイサツショ"));
        assert_eq!(kanji.len(), 1);
        assert_eq!(kanji[0].headword, "警察署");
        assert!(kanji[0].definition_html.contains("警察署释义"));

        let kana = engine.lookup("けいさつしょ", None);
        assert_eq!(kana.len(), 1);
        assert_eq!(kana[0].headword, "警察署");

        let variant = engine.lookup("繋ぐ", Some("ツナガ"));
        assert_eq!(variant.len(), 1);
        assert_eq!(variant[0].headword, "繫ぐ");
        assert!(engine.contains_exact("繋ぐ"));

        let navigation = engine.lookup("いる", None);
        assert!(navigation.iter().any(|entry| entry.links.len() == 2));
        assert!(navigation
            .iter()
            .flat_map(|entry| &entry.links)
            .all(|link| link.relation == "candidate"));

        let kana_definition = engine.lookup("こ", None);
        assert!(kana_definition
            .iter()
            .any(|entry| entry.definition_html.contains("子供")));
        assert!(
            kana_definition
                .iter()
                .flat_map(|entry| &entry.links)
                .all(|link| link.relation == "related"),
            "entries={:?}",
            kana_definition
                .iter()
                .map(|entry| (&entry.headword, &entry.reading, &entry.links))
                .collect::<Vec<_>>()
        );
        assert!(kana_definition
            .iter()
            .flat_map(|entry| &entry.senses)
            .flat_map(|sense| &sense.relations)
            .all(|link| link.relation == "antonym"));

        let colloquial = engine.lookup("だっせえ", None);
        assert_eq!(colloquial.len(), 1);
        assert_eq!(colloquial[0].headword, "ダサい");

        let exact_with_alias = engine.lookup("ダサい", Some("ダサイ"));
        assert!(exact_with_alias
            .iter()
            .any(|entry| entry.headword == "ダサい"));
        assert!(exact_with_alias
            .iter()
            .any(|entry| entry.headword == "駄才"));

        assert!(engine.lookup("高校生", Some("コウコウセイ")).is_empty());
        assert!(engine
            .lookup("こうこうせい", None)
            .iter()
            .any(|entry| entry.headword == "向光性"));

        drop(engine);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
