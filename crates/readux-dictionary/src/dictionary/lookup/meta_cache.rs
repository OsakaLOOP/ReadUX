//! SQLite 词典引擎压缩定义块缓存、展示缓存、矩阵缓存与只读连接配置。

use super::{FORM_KEY, READING_KEY};
use crate::dictionary::{
    model::{DictionaryEntryRef, DictionaryLookup, PosTag},
    presentation,
    target_source::normalize_reading,
};
use rusqlite::{Connection, OpenFlags, Row};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DEFINITION_CACHE_BLOCKS: usize = 64;
const PRESENTATION_CACHE_ENTRIES: usize = 128;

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
