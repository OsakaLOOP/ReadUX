//! SQLite 词典引擎元数据热身快照、压缩定义块缓存、展示缓存与只读连接配置。

use super::{FORM_KEY, READING_KEY};
use crate::dictionary::{
    lookup_state,
    model::{DictionaryEntryRef, DictionaryLookup, PosTag},
    presentation,
    target_source::{normalize_reading, TargetMetaEntry},
};
use rusqlite::{Connection, OpenFlags, Row};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const DEFINITION_CACHE_BLOCKS: usize = 64;
const PRESENTATION_CACHE_ENTRIES: usize = 128;
const TARGET_META_CACHE_ENTRIES: usize = 24_576;
const TARGET_META_WARM_LIMIT: usize = 16_384;
const TARGET_META_WARM_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub(super) struct TargetMetaWarmSnapshot {
    pub version: u32,
    pub signature: String,
    pub entries: Vec<(String, u32, Vec<TargetMetaEntry>)>,
}

#[derive(Deserialize)]
pub(super) struct CompactPreviewEntry {
    #[serde(default)]
    pub occurrence_suffix: String,
    #[serde(default)]
    pub entry_kind: String,
    #[serde(default)]
    pub header: CompactPreviewHeader,
    #[serde(default)]
    pub has_definition: bool,
    #[serde(default)]
    pub metadata_pos_tags: Vec<CompactTag>,
}

#[derive(Default, Deserialize)]
pub(super) struct CompactPreviewHeader {
    #[serde(default)]
    pub display_form: String,
    #[serde(default)]
    pub reading: Option<String>,
    #[serde(default)]
    pub scoped_forms: Vec<CompactForm>,
    #[serde(default)]
    pub pos_tags: Vec<CompactTag>,
}

#[derive(Default, Deserialize)]
pub(super) struct CompactForm {
    #[serde(default)]
    pub form: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Default, Deserialize)]
pub(super) struct CompactTag {
    #[serde(default)]
    pub label: String,
}

#[derive(Default)]
pub(super) struct TargetMetaCache {
    entries: HashMap<String, Arc<Vec<TargetMetaEntry>>>,
    hits: HashMap<String, u32>,
    order: VecDeque<String>,
    dirty_inserts: usize,
    snapshot_path: Option<PathBuf>,
    dict_signature: String,
}

impl TargetMetaCache {
    pub fn with_persistence(snapshot_path: Option<PathBuf>, dict_signature: String) -> Self {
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

    pub fn get(&mut self, key: &str) -> Option<Arc<Vec<TargetMetaEntry>>> {
        // 高频词形查表仅拷贝 Arc，不执行 O(N) VecDeque::retain，降低热路径锁持有时间。
        let value = self.entries.get(key).cloned()?;
        if let Some(count) = self.hits.get_mut(key) {
            *count = count.saturating_add(1);
        }
        Some(value)
    }

    pub fn insert(&mut self, key: String, value: Arc<Vec<TargetMetaEntry>>) {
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

    pub fn export_warm_snapshot(
        &mut self,
        min_dirty: usize,
    ) -> Option<(PathBuf, TargetMetaWarmSnapshot)> {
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

pub(super) fn write_warm_snapshot(path: &Path, snapshot: &TargetMetaWarmSnapshot) {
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

pub(super) fn compute_dict_signature(databases: &[DictionaryDatabase]) -> String {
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

pub(super) fn open_readonly_connection(path: &Path) -> rusqlite::Result<Connection> {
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
    // mmap_size 会返回结果行，独立消费以避免同批后续 cache_size 设置被跳过。
    let _ = connection.pragma_update(None, "query_only", "ON");
    let _ = connection.pragma_update(None, "temp_store", "MEMORY");
    let _ = connection.query_row("PRAGMA mmap_size = 268435456", [], |row| row.get::<_, i64>(0));
    let _ = connection.pragma_update(None, "cache_size", -16000i64);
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

pub(super) struct DictionaryDatabase {
    pub name: String,
    pub file_name: String,
    pub path: PathBuf,
    pub connection: Connection,
    pub has_previews: bool,
}

pub(super) struct RawEntry {
    pub entry_id: i64,
    pub headword: String,
    pub raw_headword: String,
    pub definition_block_id: i64,
    pub definition_offset: usize,
    pub definition_length: usize,
    pub reading: Option<String>,
}

#[derive(Default)]
pub(super) struct DefinitionBlockCache {
    blocks: HashMap<(usize, i64), Arc<Vec<u8>>>,
    order: VecDeque<(usize, i64)>,
}

#[derive(Default)]
pub(super) struct PresentationCache {
    entries: HashMap<(usize, i64), Vec<presentation::DictionaryPresentation>>,
    order: VecDeque<(usize, i64)>,
}

#[derive(Default)]
pub(super) struct MatrixCache {
    entries: HashMap<String, DictionaryLookup>,
    order: VecDeque<String>,
}

impl MatrixCache {
    pub fn get(&mut self, key: &str) -> Option<DictionaryLookup> {
        let value = self.entries.get(key)?.clone();
        self.order.retain(|candidate| candidate != key);
        self.order.push_back(key.to_string());
        Some(value)
    }

    pub fn insert(&mut self, key: String, value: DictionaryLookup) {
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
    pub fn get(&mut self, key: (usize, i64)) -> Option<Vec<presentation::DictionaryPresentation>> {
        let value = self.entries.get(&key)?.clone();
        self.order.retain(|candidate| *candidate != key);
        self.order.push_back(key);
        Some(value)
    }

    pub fn insert(&mut self, key: (usize, i64), value: Vec<presentation::DictionaryPresentation>) {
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
    pub fn get(&mut self, key: (usize, i64)) -> Option<Arc<Vec<u8>>> {
        let value = self.blocks.get(&key)?.clone();
        self.order.retain(|candidate| *candidate != key);
        self.order.push_back(key);
        Some(value)
    }

    pub fn insert(&mut self, key: (usize, i64), value: Arc<Vec<u8>>) {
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

pub(super) fn compute_matrix_cache_key(
    query: &str,
    observed_form: Option<&str>,
    reading: Option<&str>,
    pos: Option<&PosTag>,
    selected_form: Option<&str>,
    priority_list: &[String],
) -> String {
    let mut cache_hasher = readux_nlp::external::FastHasher128::new();
    cache_hasher.update_str(query);
    cache_hasher.update_str(observed_form.unwrap_or(""));
    cache_hasher.update_str(reading.unwrap_or(""));
    if let Some(tag) = pos {
        cache_hasher.update_u64(1);
        cache_hasher.update_str(&tag.major);
        cache_hasher.update_str(&tag.sub1);
        cache_hasher.update_str(&tag.sub2);
        cache_hasher.update_str(&tag.sub3);
    } else {
        cache_hasher.update_u64(0);
    }
    cache_hasher.update_str(selected_form.unwrap_or(""));
    cache_hasher.update_usize(priority_list.len());
    for name in priority_list {
        cache_hasher.update_str(name);
    }
    cache_hasher.finish_hex()
}

pub(super) fn append_compact_preview(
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

pub(super) fn raw_entry(row: &Row<'_>) -> rusqlite::Result<RawEntry> {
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

pub(super) fn reference_matches_reading(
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

pub(super) const SQL_DIRECT_KEY: &str = "WITH c(word, norm) AS (\
    SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]')\
    FROM json_each(?1)\
) \
SELECT c.word, e.id, COALESCE(k.display_value, k.normalized_value), p.data \
FROM c \
JOIN entry_keys k ON k.kind = 0 AND k.normalized_value = c.norm \
JOIN entries e ON e.id = k.entry_id \
LEFT JOIN entry_previews p ON p.entry_id = e.id \
ORDER BY c.word, k.rank, e.id";

pub(super) const SQL_DIRECT_HEADWORD: &str = "WITH c(word) AS (\
    SELECT value FROM json_each(?1)\
) \
SELECT c.word, e.id, e.headword, p.data \
FROM c \
JOIN entries e ON e.headword = c.word \
LEFT JOIN entry_previews p ON p.entry_id = e.id \
ORDER BY c.word, e.id";

pub(super) const SQL_ALIAS: &str = "WITH c(word, norm) AS (\
    SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]')\
    FROM json_each(?1)\
) \
SELECT c.word, a.target, e.id, e.headword, p.data \
FROM c \
JOIN aliases a ON a.alias = c.word OR a.normalized_alias = c.norm \
LEFT JOIN entries e ON e.headword = a.target \
LEFT JOIN entry_previews p ON p.entry_id = e.id";

pub(super) const SQL_KEY_LOOKUP: &str = "SELECT e.id, CASE WHEN k.kind = 1 THEN COALESCE((\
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

pub(super) const SQL_EXACT_HEADWORD: &str = "SELECT e.id, COALESCE((\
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

pub(super) fn _keep_constants_linked() -> (i64, i64) {
    (FORM_KEY, READING_KEY)
}
