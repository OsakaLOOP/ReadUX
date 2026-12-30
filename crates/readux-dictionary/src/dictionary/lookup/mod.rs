//! 桌面端 SQLite 词典引擎（`DictionaryEngine`），复用 `target_source` 跨端共用检索与矩阵编排。

mod meta_cache;
#[cfg(test)]
mod tests;

pub use meta_cache::DictionaryStats;

use self::meta_cache::{
    compute_matrix_cache_key, open_readonly_connection, raw_entry, DefinitionBlockCache,
    DictionaryDatabase, MatrixCache, PresentationCache, RawEntry, SQL_EXACT_HEADWORD,
    SQL_KEY_LOOKUP,
};
use crate::dictionary::meta_index::{DictMetaIndex, DictRouteFlags};
use crate::dictionary::model::{
    DictEntry, DictionaryEntryPreview, DictionaryEntryRef, DictionaryLookup,
    DictionaryLookupTiming, DictionaryMatchEvidence, PosTag,
};
pub(crate) use crate::dictionary::target_source::TargetMetaEntry;
use crate::dictionary::target_source::{
    is_kana_query, is_substantive, normalize_form, normalize_reading,
    presentations_to_dict_entries, reading_candidates, shared_lookup_exact_form_profiled_with_pos,
    shared_lookup_matrix_profiled, shared_lookup_profiled_with_pos, target_meta_from_dict_entry,
    DictionaryLookupBackend, DictionaryTargetSource,
};
use crate::dictionary::{bundle, lookup_state, presentation};
use flate2::read::ZlibDecoder;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const FORM_KEY: i64 = 0;
const READING_KEY: i64 = 1;

pub struct DictionaryEngine {
    databases: Vec<DictionaryDatabase>,
    meta_indices: Vec<Arc<DictMetaIndex>>,
    definition_cache: Arc<Mutex<DefinitionBlockCache>>,
    presentation_cache: Arc<Mutex<PresentationCache>>,
    matrix_cache: Arc<Mutex<MatrixCache>>,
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
        let mut meta_indices = Vec::new();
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
            let (source_name, bundle_id): (String, String) = connection.query_row(
                "SELECT source_name, bundle_id FROM metadata WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let stem = file_path
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("dictionary");
            let kmeta_path = path.join(format!("{stem}.kmeta.bin"));
            let meta_index = match DictMetaIndex::load_from_file(&kmeta_path, Some(&bundle_id)) {
                Ok(loaded) => loaded,
                Err(_) => {
                    let built = DictMetaIndex::build_from_sqlite_conn(&connection)?;
                    // 仅对生产规模词典落盘侧车文件，避免污染极小测试夹具目录。
                    if built.key_count() >= 1_000 {
                        if let Err(err) = built.save_to_file(&kmeta_path) {
                            log::warn!(
                                "DictMetaIndex 侧车文件写入失败（{}）：{err}",
                                kmeta_path.display()
                            );
                        }
                    }
                    built
                }
            };
            meta_indices.push(Arc::new(meta_index));
            let has_previews = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM entry_previews) \
                     AND COALESCE((SELECT version FROM entry_preview_meta LIMIT 1), 0) = ?1",
                    [bundle::PREVIEW_SCHEMA_VERSION],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap_or(false);
            databases.push(DictionaryDatabase {
                name: source_name,
                file_name,
                path: file_path,
                connection,
                has_previews,
            });
        }
        // 清理已退役的联合路由索引与热身快照残留文件。
        for obsolete in ["exact-index.v1.bin", "target-meta-warm.v1.zst"] {
            let p = path.join(obsolete);
            if p.is_file() {
                let _ = std::fs::remove_file(&p);
            }
        }
        Ok(Self {
            databases,
            meta_indices,
            definition_cache: Arc::new(Mutex::new(DefinitionBlockCache::default())),
            presentation_cache: Arc::new(Mutex::new(PresentationCache::default())),
            matrix_cache: Arc::new(Mutex::new(MatrixCache::default())),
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
            meta_indices: self.meta_indices.clone(),
            definition_cache: self.definition_cache.clone(),
            presentation_cache: self.presentation_cache.clone(),
            matrix_cache: self.matrix_cache.clone(),
        })
    }

    /// 返回当前已挂载全部词典的只读元数据索引快照（供 Stage 2 无锁并发合并）。
    pub fn meta_snapshot(&self) -> Vec<Arc<DictMetaIndex>> {
        self.meta_indices.clone()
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
        let cache_key = compute_matrix_cache_key(
            query,
            observed_form,
            reading,
            pos,
            selected_form,
            priority_list,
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
        let result = shared_lookup_matrix_profiled(
            self,
            query,
            observed_form,
            reading,
            pos,
            selected_form,
            priority_list,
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
        self.meta_indices
            .iter()
            .any(|meta| meta.route(word, &normalized).any())
    }

    pub fn contains_exact_batch(&self, words: &HashSet<String>) -> HashSet<String> {
        let mut matched = HashSet::with_capacity(words.len());
        for word in words {
            let normalized = normalize_form(word);
            if self
                .meta_indices
                .iter()
                .any(|meta| meta.route(word, &normalized).any())
            {
                matched.insert(word.clone());
            }
        }
        matched
    }

    /// 供诊断/兼容路径使用的元数据批量检索（生产路径已迁至 `DictMetaIndex` + `resolve_skeleton`）。
    pub(crate) fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
        let mut result = HashMap::with_capacity(words.len());
        for word in words {
            let norm = normalize_form(word);
            if !self
                .meta_indices
                .iter()
                .any(|meta| meta.route(word, &norm).any())
            {
                result.insert(word.clone(), Arc::new(Vec::new()));
                continue;
            }
            result.insert(word.clone(), Arc::new(self.build_target_meta_fallback(word)));
        }
        result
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
                    out.push(target_meta_from_dict_entry(&entry, false));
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
                        out.push(target_meta_from_dict_entry(&entry, true));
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
        shared_lookup_profiled_with_pos(self, headword, reading, pos)
    }

    pub fn lookup_exact_form_profiled_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        shared_lookup_exact_form_profiled_with_pos(self, form, reading, pos)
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
             WHERE alias = ?1 OR normalized_alias = ?2 \
             UNION \
             SELECT target FROM alias_keys \
             WHERE kind = 0 AND normalized_value = ?2",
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

    fn query_key_in_database(
        &self,
        database_index: usize,
        kind: i64,
        value: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let database = &self.databases[database_index];
        let Ok(mut statement) = database.connection.prepare_cached(SQL_KEY_LOOKUP) else {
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

    fn query_exact_headword_in_database(
        &self,
        database_index: usize,
        value: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        let database = &self.databases[database_index];
        let Ok(mut statement) = database.connection.prepare_cached(SQL_EXACT_HEADWORD) else {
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

    #[allow(clippy::too_many_arguments)]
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
        let entries = presentations_to_dict_entries(
            &dict_name,
            entry_id,
            &headword,
            &definition,
            structured_reading.as_deref(),
            match_type,
            true,
            presentations,
        );
        timing.presentation_ms += started.elapsed().as_millis() as u64;
        entries
    }
}

impl DictionaryLookupBackend for DictionaryEngine {
    fn backend_names(&self) -> Vec<String> {
        self.names()
    }

    fn dict_count(&self) -> usize {
        self.databases.len()
    }

    fn route_flags(&self, dict_idx: usize, query: &str, normalized: &str) -> Option<DictRouteFlags> {
        self.meta_indices
            .get(dict_idx)
            .map(|meta| meta.route(query, normalized))
    }

    fn lookup_exact_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        self.lookup_exact_in_database(dict_idx, headword, match_type, timing)
    }

    fn redirect_targets_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<String> {
        self.redirect_targets_in_database(dict_idx, headword, timing)
    }

    fn query_reading_key_in_dict(
        &self,
        dict_idx: usize,
        norm_reading: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        self.query_key_in_database(dict_idx, READING_KEY, norm_reading, match_type, timing)
    }

    fn query_form_key_in_dict(
        &self,
        dict_idx: usize,
        norm_form: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        self.query_key_in_database(dict_idx, FORM_KEY, norm_form, match_type, timing)
    }

    fn query_exact_headword_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry> {
        self.query_exact_headword_in_database(dict_idx, headword, match_type, timing)
    }

    fn complete_form_availability(
        &self,
        seeds: &mut [lookup_state::DictionaryFormSeed],
        discovery_entries: &[DictEntry],
        effective_reading: Option<&str>,
        _timing: &mut DictionaryLookupTiming,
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
            for (dict_idx, database) in self.databases.iter().enumerate() {
                let mut available = discovery_entries.iter().any(|entry| {
                    entry.dict_name == database.name
                        && is_substantive(entry)
                        && lookup_state::entry_matches_reading(entry, effective_reading)
                        && lookup_state::entry_matches_form(entry, &seed.display_form)
                });
                if !available {
                    if let Some(meta) = self.meta_indices.get(dict_idx) {
                        for variant in &seed.variants {
                            if let Some(prep) = prepared_by_surface.get(variant.surface_form.as_str())
                            {
                                if meta.check_prepared(prep).0 {
                                    available = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                if available && !seed.available_dictionary_names.contains(&database.name) {
                    seed.available_dictionary_names.push(database.name.clone());
                }
            }
        }
    }
}

impl DictionaryTargetSource for DictionaryEngine {
    fn names(&self) -> Vec<String> {
        self.names()
    }

    fn contains_exact_batch(&self, words: &HashSet<String>) -> HashSet<String> {
        self.contains_exact_batch(words)
    }

    fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
        self.lookup_target_metadata_batch(words)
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
        self.lookup_matrix_profiled(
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
        self.lookup_profiled_with_pos(headword, reading, pos)
    }

    fn lookup_exact_form_profiled_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
        self.lookup_exact_form_profiled_with_pos(form, reading, pos)
    }
}
