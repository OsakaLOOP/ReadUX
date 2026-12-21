//! 冻结来源产物的持久化存储、校验、继承选择与打包导入导出。
//! 将基础词法（UniDic）和外部结构（GiNZA）来源产物与后续应用内分析解耦。
use crate::document_plan::DocumentPlan;
use crate::sqlite_pool::{configure_wal_connection, SqliteReadPool};
use chrono::Utc;
use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use readux_nlp::{
    external::{text_digest, SourceArtifact},
    model::{RegisterRouting, SourceAnalysis},
    prepare::PreparedText,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const FROZEN_UNIDIC_SCHEMA: &str = "readux.unidic-source.v1";
pub const FROZEN_BUNDLE_SCHEMA: &str = "readux.frozen-source-bundle.v1";
const STORE_SCHEMA_VERSION: i64 = 1;

/// 来源继承策略。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourcePolicy {
    /// 优先使用冻结来源；缺失时回退到本机实时来源。
    #[default]
    PreferFrozen,
    /// 仅使用冻结来源；缺失时直接报错，不启动本机基础引擎。
    FrozenOnly,
    /// 忽略冻结来源，强制使用本机实时来源。
    LiveOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenUniDicSource {
    pub schema: String,
    pub text_sha256: String,
    pub text_characters: usize,
    pub routing_digest: String,
    pub routing: RegisterRouting,
    pub source: SourceAnalysis,
}

impl FrozenUniDicSource {
    pub fn from_analysis(
        prepared: &PreparedText,
        routing: &RegisterRouting,
        source: SourceAnalysis,
    ) -> Result<Self, String> {
        let routing_digest = routing_digest(routing)?;
        Ok(Self {
            schema: FROZEN_UNIDIC_SCHEMA.into(),
            text_sha256: prepared.mapping.text_sha256.clone(),
            text_characters: prepared.text.chars().count(),
            routing_digest,
            routing: routing.clone(),
            source,
        })
    }

    pub fn validate(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
    ) -> Result<(), String> {
        if self.schema != FROZEN_UNIDIC_SCHEMA {
            return Err("冻结 UniDic 产物协议版本不匹配".into());
        }
        let chars: Vec<char> = prepared.text.chars().collect();
        if self.text_sha256 != prepared.mapping.text_sha256 || self.text_characters != chars.len() {
            return Err("冻结 UniDic 产物正文摘要或字符数不符".into());
        }
        let expected_routing_digest = routing_digest(routing)?;
        if self.routing_digest != expected_routing_digest
            || routing_digest(&self.routing)? != expected_routing_digest
        {
            return Err("冻结 UniDic 产物语域路由不符".into());
        }
        let mut previous_end = 0usize;
        for token in &self.source.tokens {
            let [start, end] = token.char_range;
            if start < previous_end || start >= end || end > chars.len() {
                return Err(format!("冻结 UniDic token {} 坐标越界", token.index));
            }
            let surface: String = chars[start..end].iter().collect();
            if surface != token.surface {
                return Err(format!("冻结 UniDic token {} 表面串不符", token.index));
            }
            previous_end = end;
        }
        if self.source.runs.len() != routing.runs.len() {
            return Err("冻结 UniDic 来源分片数量与语域路由不符".into());
        }
        for (source_run, routing_run) in self.source.runs.iter().zip(&routing.runs) {
            if source_run.char_range != routing_run.char_range {
                return Err("冻结 UniDic 来源分片区间与语域路由不符".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenPackSummary {
    pub pack_id: String,
    pub name: String,
    pub source_origin: String,
    pub model: Option<String>,
    pub resource_digest: Option<String>,
    pub unit_count: usize,
    pub book_count: usize,
    pub created_at: String,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenStoreStats {
    pub store_path: String,
    pub exists: bool,
    pub size_bytes: u64,
    pub pack_count: usize,
    pub external_count: usize,
    pub external_distinct_texts: usize,
    pub unidic_count: usize,
    pub book_unit_count: usize,
    pub models: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenImportReport {
    pub pack_id: String,
    pub name: String,
    pub origin: String,
    pub imported_external: usize,
    pub skipped_external: usize,
    pub imported_unidic: usize,
    pub skipped_unidic: usize,
    pub registered_book_units: usize,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenExportReport {
    pub path: String,
    pub exported_external: usize,
    pub exported_unidic: usize,
    pub exported_book_units: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenCoverageReport {
    pub document_id: String,
    pub text_version: String,
    pub total_units: usize,
    pub external_ready_units: usize,
    pub unidic_ready_units: usize,
    pub both_ready_units: usize,
    pub missing_external_unit_ids: Vec<String>,
    pub missing_unidic_unit_ids: Vec<String>,
    pub selected_models: HashMap<String, usize>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BundleLine {
    Wrapped(BundleRecord),
    DirectExternal(SourceArtifact),
    DirectUniDic(FrozenUniDicSource),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BundleRecord {
    PackMeta {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: Option<String>,
        #[serde(default)]
        metadata: Value,
    },
    SourceArtifact {
        artifact: SourceArtifact,
        #[serde(default)]
        text: Option<String>,
    },
    UnidicSource {
        #[serde(flatten)]
        unidic: FrozenUniDicSource,
    },
    BookUnit {
        book_id: String,
        text_version: String,
        unit_id: String,
        unit_index: usize,
        text_sha256: String,
        #[serde(default)]
        routing_digest: String,
    },
}

struct ReadOnlyStore {
    path: PathBuf,
    pool: SqliteReadPool,
}

impl ReadOnlyStore {
    fn new(path: PathBuf) -> Self {
        Self {
            pool: SqliteReadPool::new(path.clone()),
            path,
        }
    }

    fn with_read<T, F>(&self, default: T, action: F) -> Result<T, String>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        if !self.path.is_file() {
            return Ok(default);
        }
        let conn = self.pool.checkout()?;
        action(&conn)
    }
}

pub struct FrozenSourceStore {
    path: PathBuf,
    read_pool: SqliteReadPool,
    write_conn: Mutex<Option<Connection>>,
    extra_stores: Vec<ReadOnlyStore>,
}

fn normalized_store_identity(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| {
        let mut normalized = PathBuf::new();
        for component in path.components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    normalized.pop();
                }
                other => normalized.push(other),
            }
        }
        normalized
    })
}

impl FrozenSourceStore {
    pub fn open(path: impl AsRef<Path>) -> Self {
        Self::open_with_readonly(path, Vec::new())
    }

    /// 打开可写主冻结库并附加只读冻结库列表；读取时跨库择优合并，写入仅落盘主库。
    pub fn open_with_readonly(path: impl AsRef<Path>, extra_paths: Vec<PathBuf>) -> Self {
        let primary = path.as_ref().to_path_buf();
        let mut seen = HashSet::new();
        seen.insert(normalized_store_identity(&primary));
        let mut extra_stores = Vec::new();
        for extra in extra_paths {
            if extra.as_os_str().is_empty() {
                continue;
            }
            let identity = normalized_store_identity(&extra);
            if seen.insert(identity) {
                extra_stores.push(ReadOnlyStore::new(extra));
            }
        }
        Self {
            read_pool: SqliteReadPool::new(primary.clone()),
            path: primary,
            write_conn: Mutex::new(None),
            extra_stores,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn extra_paths(&self) -> Vec<&Path> {
        self.extra_stores.iter().map(|s| s.path.as_path()).collect()
    }

    fn query_all_stores<T, F>(&self, mut query: F) -> Result<Vec<T>, String>
    where
        F: FnMut(&Connection) -> Result<Vec<T>, String>,
    {
        let mut results = self.with_read(Vec::new(), |conn| query(conn))?;
        for store in &self.extra_stores {
            let mut extra = store.with_read(Vec::new(), |conn| query(conn))?;
            results.append(&mut extra);
        }
        Ok(results)
    }

    fn with_read<T, F>(&self, default: T, action: F) -> Result<T, String>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        if !self.path.is_file() {
            return Ok(default);
        }
        let conn = self.read_pool.checkout()?;
        action(&conn)
    }

    fn with_write<T, F>(&self, action: F) -> Result<T, String>
    where
        F: FnOnce(&mut Connection) -> Result<T, String>,
    {
        let mut guard = self.write_conn.lock().unwrap();
        if guard.is_none() {
            if let Some(parent) = self.path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("无法创建冻结存储目录：{e}"))?;
            }
            *guard = Some(open_connection(&self.path, true)?);
        }
        action(guard.as_mut().unwrap())
    }

    pub(crate) fn disambiguation_ids(
        &self,
        text: &str,
        resolver: &str,
        model: &str,
    ) -> Result<Vec<String>, String> {
        let mut ids=self.query_all_stores(|conn|{
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='frozen_disambiguation_sources')",
                [], |row| row.get(0),
            ).map_err(|e| e.to_string())?;
            if !exists { return Ok(Vec::new()); }
            let mut query=conn.prepare("SELECT decision_id FROM frozen_disambiguation_sources
                WHERE text_sha256=?1 AND resolver_id=?2 AND model_sha256=?3").map_err(|e|e.to_string())?;
            let rows=query.query_map([text,resolver,model],|row|row.get::<_,String>(0)).map_err(|e|e.to_string())?;
            rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())
        })?;
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }

    pub fn disambiguation_outcomes(
        &self,
        text: &str,
        resolver: &str,
        model: &str,
    ) -> Result<Vec<readux_nlp::disambiguation::DecisionOutcome>, String> {
        self.query_all_stores(|conn|{
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='frozen_disambiguation_sources')",
                [], |row| row.get(0),
            ).map_err(|e| e.to_string())?;
            if !exists { return Ok(Vec::new()); }
            let mut query=conn.prepare("SELECT outcome_msgpack FROM frozen_disambiguation_sources
                WHERE text_sha256=?1 AND resolver_id=?2 AND model_sha256=?3").map_err(|e|e.to_string())?;
            let rows=query.query_map([text,resolver,model],|row|row.get::<_,Vec<u8>>(0)).map_err(|e|e.to_string())?;
            rows.map(|row|rmp_serde::from_slice(&row.map_err(|e|e.to_string())?).map_err(|e|e.to_string())).collect()
        })
    }

    pub fn put_disambiguation(
        &self,
        text: &str,
        model: &str,
        outcomes: &[readux_nlp::disambiguation::DecisionOutcome],
    ) -> Result<(), String> {
        self.with_write(|conn|{
            let tx=conn.transaction().map_err(|e|e.to_string())?;
            let now=Utc::now().to_rfc3339();
            for o in outcomes {
                let payload=rmp_serde::to_vec_named(o).map_err(|e|e.to_string())?;
                tx.execute("INSERT OR IGNORE INTO frozen_disambiguation_sources
                    (decision_id,text_sha256,resolver_id,model_sha256,tier,outcome_msgpack,created_at)
                    VALUES (?1,?2,?3,?4,'fast_local',?5,?6)",
                    rusqlite::params![o.decision_id,text,o.resolved_by,model,payload,now]).map_err(|e|e.to_string())?;
            }
            tx.commit().map_err(|e|e.to_string())
        })
    }
}

impl readux_system1::FrozenDisambiguationStore for FrozenSourceStore {
    fn disambiguation_ids(
        &self,
        text: &str,
        resolver: &str,
        model: &str,
    ) -> Result<Vec<String>, String> {
        self.disambiguation_ids(text, resolver, model)
    }

    fn disambiguation_outcomes(
        &self,
        text: &str,
        resolver: &str,
        model: &str,
    ) -> Result<Vec<readux_nlp::disambiguation::DecisionOutcome>, String> {
        self.disambiguation_outcomes(text, resolver, model)
    }

    fn put_disambiguation(
        &self,
        text: &str,
        model: &str,
        outcomes: &[readux_nlp::disambiguation::DecisionOutcome],
    ) -> Result<(), String> {
        self.put_disambiguation(text, model, outcomes)
    }
}

impl FrozenSourceStore {
    pub fn put_external(
        &self,
        artifact: &SourceArtifact,
        pack_id: Option<&str>,
    ) -> Result<(), String> {
        let payload = encode_msgpack_gz(artifact)?;
        let now = Utc::now().to_rfc3339();
        let resource_digest = effective_resource_digest(artifact);
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO frozen_external_sources (
                    text_sha256, provider_id, model, resource_digest, schema_version,
                    text_characters, payload_format, payload, created_at, pack_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'msgpack.gz', ?7, ?8, ?9)
                 ON CONFLICT(text_sha256, provider_id, resource_digest) DO UPDATE SET
                    model = excluded.model,
                    schema_version = excluded.schema_version,
                    text_characters = excluded.text_characters,
                    payload_format = excluded.payload_format,
                    payload = excluded.payload,
                    created_at = excluded.created_at,
                    pack_id = COALESCE(excluded.pack_id, frozen_external_sources.pack_id)",
                params![
                    artifact.text_sha256,
                    artifact.provider.id,
                    artifact.provider.model,
                    resource_digest,
                    artifact.schema,
                    artifact.text_characters as i64,
                    payload,
                    now,
                    pack_id,
                ],
            )
            .map_err(|e| format!("写入冻结外部来源失败：{e}"))?;
            Ok(())
        })
    }

    pub fn external_identity(
        &self,
        text_sha256: &str,
        provider_id: &str,
        preferred_models: &[String],
    ) -> Result<Option<(String, String, String)>, String> {
        let rows = self.query_all_stores(|conn| {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT model, resource_digest, created_at
                     FROM frozen_external_sources
                     WHERE text_sha256 = ?1 AND provider_id = ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![text_sha256, provider_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(rows)
        })?;
        Ok(rows
            .into_iter()
            .max_by(|a, b| compare_model_candidates(&a.0, &a.2, &b.0, &b.2, preferred_models)))
    }

    pub fn get_external(
        &self,
        text: &str,
        provider_id: &str,
        preferred_models: &[String],
    ) -> Result<Option<SourceArtifact>, String> {
        let digest = text_digest(text);
        let text_chars = text.chars().count();
        self.get_external_by_digest(&digest, text_chars, provider_id, preferred_models)
    }

    /// 直接使用调用方已算好的 `text_sha256` 与字符数检索冻结外部产物，跳过重复 SHA-256 与全量图遍历验证。
    pub fn get_external_by_digest(
        &self,
        text_sha256: &str,
        text_chars: usize,
        provider_id: &str,
        preferred_models: &[String],
    ) -> Result<Option<SourceArtifact>, String> {
        let mut candidates = self.query_all_stores(|conn| {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT model, resource_digest, payload_format, payload, created_at
                     FROM frozen_external_sources
                     WHERE text_sha256 = ?1 AND provider_id = ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![text_sha256, provider_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(rows)
        })?;
        candidates
            .sort_by(|a, b| compare_model_candidates(&b.0, &b.4, &a.0, &a.4, preferred_models));
        for (_model, _res_digest, format, payload, _created_at) in candidates {
            let artifact: SourceArtifact = decode_payload(&format, &payload)?;
            if artifact.validate_lightweight(text_chars).is_ok() {
                return Ok(Some(artifact));
            }
        }
        Ok(None)
    }

    /// 批量探测一组 `(text_sha256, routing_digest)` 在所有冻结库中的最优外部来源与 UniDic 身份，
    /// 将逐单元 2N 次 SQL 往返压缩为单次 `json_each` 批量查询。
    pub fn batch_identities(
        &self,
        items: &[(&str, &str)],
        provider_id: &str,
        preferred_models: &[String],
    ) -> Result<
        (
            HashMap<String, (String, String, String)>,
            HashMap<(String, String), (String, String)>,
        ),
        String,
    > {
        let mut ext_best: HashMap<String, (String, String, String)> = HashMap::new();
        let mut uni_map: HashMap<(String, String), (String, String)> = HashMap::new();
        if items.is_empty() {
            return Ok((ext_best, uni_map));
        }
        let mut unique_shas: Vec<&str> = items.iter().map(|(sha, _)| *sha).collect();
        unique_shas.sort_unstable();
        unique_shas.dedup();
        let sha_json = serde_json::to_string(&unique_shas).map_err(|e| e.to_string())?;

        let mut unique_pairs: Vec<(&str, &str)> = items.to_vec();
        unique_pairs.sort_unstable();
        unique_pairs.dedup();
        let pair_json = serde_json::to_string(&unique_pairs).map_err(|e| e.to_string())?;

        let mut scan_store = |conn: &Connection| -> Result<(), String> {
            {
                let mut stmt = conn
                    .prepare_cached(
                        "SELECT f.text_sha256, f.model, f.resource_digest, f.created_at
                         FROM frozen_external_sources f
                         JOIN json_each(?1) j ON f.text_sha256 = j.value
                         WHERE f.provider_id = ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![&sha_json, provider_id], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    let (sha, model, res_digest, created_at) = row.map_err(|e| e.to_string())?;
                    match ext_best.get(&sha) {
                        Some(prev)
                            if compare_model_candidates(
                                &model,
                                &created_at,
                                &prev.0,
                                &prev.2,
                                preferred_models,
                            ) != std::cmp::Ordering::Greater => {}
                        _ => {
                            ext_best.insert(sha, (model, res_digest, created_at));
                        }
                    }
                }
            }
            {
                let mut stmt = conn
                    .prepare_cached(
                        "SELECT u.text_sha256, u.routing_digest, u.cwj_sha256, u.csj_sha256
                         FROM frozen_unidic_sources u
                         JOIN json_each(?1) j
                           ON u.text_sha256 = json_extract(j.value, '$[0]')
                          AND u.routing_digest = json_extract(j.value, '$[1]')
                         ORDER BY u.created_at DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([&pair_json], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    let (sha, rd, cwj, csj) = row.map_err(|e| e.to_string())?;
                    uni_map.entry((sha, rd)).or_insert((cwj, csj));
                }
            }
            Ok(())
        };

        self.with_read((), |conn| scan_store(conn))?;
        for store in &self.extra_stores {
            store.with_read((), |conn| scan_store(conn))?;
        }
        Ok((ext_best, uni_map))
    }

    pub fn put_unidic(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
        source: &SourceAnalysis,
        pack_id: Option<&str>,
    ) -> Result<(), String> {
        let frozen = FrozenUniDicSource::from_analysis(prepared, routing, source.clone())?;
        let (cwj_sha256, csj_sha256) = unidic_dict_digests(source);
        let payload = encode_msgpack_gz(&frozen)?;
        let now = Utc::now().to_rfc3339();
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO frozen_unidic_sources (
                    text_sha256, routing_digest, cwj_sha256, csj_sha256,
                    schema_version, payload_format, payload, created_at, pack_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 'msgpack.gz', ?6, ?7, ?8)
                 ON CONFLICT(text_sha256, routing_digest, cwj_sha256, csj_sha256) DO UPDATE SET
                    schema_version = excluded.schema_version,
                    payload_format = excluded.payload_format,
                    payload = excluded.payload,
                    created_at = excluded.created_at,
                    pack_id = COALESCE(excluded.pack_id, frozen_unidic_sources.pack_id)",
                params![
                    frozen.text_sha256,
                    frozen.routing_digest,
                    cwj_sha256,
                    csj_sha256,
                    frozen.schema,
                    payload,
                    now,
                    pack_id,
                ],
            )
            .map_err(|e| format!("写入冻结 UniDic 来源失败：{e}"))?;
            Ok(())
        })
    }

    pub fn put_unidic_batch(
        &self,
        items: &[(&PreparedText, &RegisterRouting, &SourceAnalysis)],
        pack_id: Option<&str>,
    ) -> Result<(), String> {
        if items.is_empty() {
            return Ok(());
        }
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(4)
            .min(items.len());
        let chunk_size = items.len().div_ceil(workers);
        // 在事务外多线程并行压缩 msgpack.gz，避免单线程阻塞于 gzip
        let encoded_chunks: Vec<Result<Vec<_>, String>> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for chunk in items.chunks(chunk_size) {
                handles.push(scope.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len());
                    for &(prepared, routing, source) in chunk {
                        let frozen =
                            FrozenUniDicSource::from_analysis(prepared, routing, source.clone())?;
                        let (cwj_sha256, csj_sha256) = unidic_dict_digests(source);
                        let payload = encode_msgpack_gz(&frozen)?;
                        out.push((
                            frozen.text_sha256,
                            frozen.routing_digest,
                            cwj_sha256,
                            csj_sha256,
                            frozen.schema,
                            payload,
                        ));
                    }
                    Ok(out)
                }));
            }
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err("UniDic 压缩线程异常".into()))
                })
                .collect()
        });
        let now = Utc::now().to_rfc3339();
        self.with_write(|conn| {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            {
                let mut stmt = tx
                    .prepare_cached(
                        "INSERT INTO frozen_unidic_sources (
                            text_sha256, routing_digest, cwj_sha256, csj_sha256,
                            schema_version, payload_format, payload, created_at, pack_id
                         ) VALUES (?1, ?2, ?3, ?4, ?5, 'msgpack.gz', ?6, ?7, ?8)
                         ON CONFLICT(text_sha256, routing_digest, cwj_sha256, csj_sha256) DO UPDATE SET
                            schema_version = excluded.schema_version,
                            payload_format = excluded.payload_format,
                            payload = excluded.payload,
                            created_at = excluded.created_at,
                            pack_id = COALESCE(excluded.pack_id, frozen_unidic_sources.pack_id)",
                    )
                    .map_err(|e| e.to_string())?;
                for chunk in encoded_chunks {
                    for (text_sha256, r_digest, cwj, csj, schema, payload) in chunk? {
                        stmt.execute(params![
                            text_sha256,
                            r_digest,
                            cwj,
                            csj,
                            schema,
                            payload,
                            now,
                            pack_id,
                        ])
                        .map_err(|e| format!("批量写入冻结 UniDic 来源失败：{e}"))?;
                    }
                }
            }
            tx.commit().map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    pub fn unidic_identity(
        &self,
        text_sha256: &str,
        routing_digest: &str,
    ) -> Result<Option<(String, String)>, String> {
        let query = |conn: &Connection| -> Result<Option<(String, String)>, String> {
            conn.query_row(
                "SELECT cwj_sha256, csj_sha256
                 FROM frozen_unidic_sources
                 WHERE text_sha256 = ?1 AND routing_digest = ?2
                 ORDER BY created_at DESC
                 LIMIT 1",
                params![text_sha256, routing_digest],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
        };
        if let Some(hit) = self.with_read(None, query)? {
            return Ok(Some(hit));
        }
        for store in &self.extra_stores {
            if let Some(hit) = store.with_read(None, query)? {
                return Ok(Some(hit));
            }
        }
        Ok(None)
    }

    pub fn get_unidic(
        &self,
        prepared: &PreparedText,
        routing: &RegisterRouting,
    ) -> Result<Option<SourceAnalysis>, String> {
        let r_digest = routing_digest(routing)?;
        self.get_unidic_with_digest(
            &prepared.mapping.text_sha256,
            prepared.text.chars().count(),
            &r_digest,
        )
    }

    /// 复用调用方已计算的 `routing_digest` 与字符数读取冻结 UniDic 产物，跳过重复摘要与逐 token 切片核对。
    pub fn get_unidic_with_digest(
        &self,
        text_sha256: &str,
        text_chars: usize,
        routing_digest: &str,
    ) -> Result<Option<SourceAnalysis>, String> {
        let fetch_rows = |conn: &Connection| -> Result<Vec<(String, Vec<u8>)>, String> {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT payload_format, payload
                     FROM frozen_unidic_sources
                     WHERE text_sha256 = ?1 AND routing_digest = ?2
                     ORDER BY created_at DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![text_sha256, routing_digest], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(rows)
        };
        let rows = self.with_read(Vec::new(), fetch_rows)?;
        for (format, payload) in rows {
            let frozen: FrozenUniDicSource = decode_payload(&format, &payload)?;
            if frozen.schema == FROZEN_UNIDIC_SCHEMA && frozen.text_characters == text_chars {
                return Ok(Some(frozen.source));
            }
        }
        for store in &self.extra_stores {
            let rows = store.with_read(Vec::new(), fetch_rows)?;
            for (format, payload) in rows {
                let frozen: FrozenUniDicSource = decode_payload(&format, &payload)?;
                if frozen.schema == FROZEN_UNIDIC_SCHEMA && frozen.text_characters == text_chars {
                    return Ok(Some(frozen.source));
                }
            }
        }
        Ok(None)
    }

    pub fn register_book_units(
        &self,
        book_id: &str,
        text_version: &str,
        units: &[(String, usize, String, String)],
        pack_id: Option<&str>,
    ) -> Result<(), String> {
        self.with_write(|conn| {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for (unit_id, unit_index, text_sha256, r_digest) in units {
                tx.execute(
                    "INSERT INTO frozen_book_units (
                        text_version, unit_id, book_id, unit_index, text_sha256, routing_digest, pack_id
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(text_version, unit_id) DO UPDATE SET
                        book_id = excluded.book_id,
                        unit_index = excluded.unit_index,
                        text_sha256 = excluded.text_sha256,
                        routing_digest = excluded.routing_digest,
                        pack_id = COALESCE(excluded.pack_id, frozen_book_units.pack_id)",
                    params![
                        text_version,
                        unit_id,
                        book_id,
                        *unit_index as i64,
                        text_sha256,
                        r_digest,
                        pack_id,
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    pub fn import_jsonl_gz(
        &self,
        path: &Path,
        pack_name: Option<&str>,
        pack_origin: Option<&str>,
    ) -> Result<FrozenImportReport, String> {
        let reader = open_jsonl_reader(path)?;
        let default_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("imported-pack")
            .to_string();
        let mut resolved_name = pack_name.map(str::to_string).unwrap_or(default_name);
        let mut resolved_origin = pack_origin.unwrap_or("import").to_string();
        let mut metadata = json!({"source_file": path.to_string_lossy()});
        let now = Utc::now().to_rfc3339();
        let pack_id = format!(
            "pack:{}",
            &text_digest(&format!("{}:{}:{}", resolved_name, resolved_origin, now))[..16]
        );

        let mut imported_external = 0usize;
        let mut skipped_external = 0usize;
        let mut imported_unidic = 0usize;
        let mut skipped_unidic = 0usize;
        let mut registered_book_units = 0usize;
        let mut models = HashSet::new();
        let mut resource_digests = HashSet::new();
        let mut books = HashSet::new();
        let mut unit_hashes = HashSet::new();

        self.with_write(|conn| {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO frozen_packs (
                    pack_id, name, source_origin, model, resource_digest, unit_count, book_count, created_at, metadata_json
                 ) VALUES (?1, ?2, ?3, NULL, NULL, 0, 0, ?4, ?5)",
                params![pack_id, resolved_name, resolved_origin, now, metadata.to_string()],
            )
            .map_err(|e| e.to_string())?;

            for (line_no, line) in reader.lines().enumerate() {
                let line = line.map_err(|e| format!("读取第 {} 行失败：{e}", line_no + 1))?;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let parsed: BundleLine = serde_json::from_str(trimmed)
                    .map_err(|e| format!("第 {} 行 JSON 解析失败：{e}", line_no + 1))?;
                match parsed {
                    BundleLine::Wrapped(BundleRecord::PackMeta {
                        name,
                        origin: meta_origin,
                        metadata: meta,
                    }) => {
                        if pack_name.is_none() {
                            if let Some(n) = name.filter(|s| !s.trim().is_empty()) {
                                resolved_name = n;
                            }
                        }
                        if pack_origin.is_none() {
                            if let Some(o) = meta_origin.filter(|s| !s.trim().is_empty()) {
                                resolved_origin = o;
                            }
                        }
                        if !meta.is_null() {
                            metadata = meta;
                        }
                    }
                    BundleLine::Wrapped(BundleRecord::SourceArtifact { artifact, text }) => {
                        validate_imported_external(&artifact, text.as_deref())
                            .map_err(|e| format!("第 {} 行来源产物校验失败：{e}", line_no + 1))?;
                        let inserted = insert_external_tx(&tx, &artifact, &pack_id, &now)?;
                        if inserted {
                            imported_external += 1;
                        } else {
                            skipped_external += 1;
                        }
                        models.insert(artifact.provider.model.clone());
                        resource_digests.insert(effective_resource_digest(&artifact));
                        unit_hashes.insert(artifact.text_sha256.clone());
                    }
                    BundleLine::DirectExternal(artifact) => {
                        validate_imported_external(&artifact, None)
                            .map_err(|e| format!("第 {} 行来源产物校验失败：{e}", line_no + 1))?;
                        let inserted = insert_external_tx(&tx, &artifact, &pack_id, &now)?;
                        if inserted {
                            imported_external += 1;
                        } else {
                            skipped_external += 1;
                        }
                        models.insert(artifact.provider.model.clone());
                        resource_digests.insert(effective_resource_digest(&artifact));
                        unit_hashes.insert(artifact.text_sha256.clone());
                    }
                    BundleLine::Wrapped(BundleRecord::UnidicSource { unidic })
                    | BundleLine::DirectUniDic(unidic) => {
                        if unidic.schema != FROZEN_UNIDIC_SCHEMA {
                            return Err(format!("第 {} 行 UniDic 协议不匹配", line_no + 1));
                        }
                        let inserted = insert_unidic_tx(&tx, &unidic, &pack_id, &now)?;
                        if inserted {
                            imported_unidic += 1;
                        } else {
                            skipped_unidic += 1;
                        }
                        unit_hashes.insert(unidic.text_sha256.clone());
                    }
                    BundleLine::Wrapped(BundleRecord::BookUnit {
                        book_id,
                        text_version,
                        unit_id,
                        unit_index,
                        text_sha256,
                        routing_digest,
                    }) => {
                        tx.execute(
                            "INSERT INTO frozen_book_units (
                                text_version, unit_id, book_id, unit_index, text_sha256, routing_digest, pack_id
                             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                             ON CONFLICT(text_version, unit_id) DO UPDATE SET
                                book_id = excluded.book_id,
                                unit_index = excluded.unit_index,
                                text_sha256 = excluded.text_sha256,
                                routing_digest = excluded.routing_digest,
                                pack_id = excluded.pack_id",
                            params![
                                text_version,
                                unit_id,
                                book_id,
                                unit_index as i64,
                                text_sha256,
                                routing_digest,
                                pack_id
                            ],
                        )
                        .map_err(|e| e.to_string())?;
                        registered_book_units += 1;
                        books.insert(book_id);
                    }
                }
            }

            let model_summary = if models.len() == 1 {
                models.iter().next().cloned()
            } else if !models.is_empty() {
                let mut sorted: Vec<_> = models.iter().cloned().collect();
                sorted.sort();
                Some(sorted.join(","))
            } else {
                None
            };
            let digest_summary = if resource_digests.len() == 1 {
                resource_digests.iter().next().cloned()
            } else {
                None
            };
            tx.execute(
                "UPDATE frozen_packs
                 SET name = ?2, source_origin = ?3, model = ?4, resource_digest = ?5,
                     unit_count = ?6, book_count = ?7, metadata_json = ?8
                 WHERE pack_id = ?1",
                params![
                    pack_id,
                    resolved_name,
                    resolved_origin,
                    model_summary,
                    digest_summary,
                    unit_hashes.len() as i64,
                    books.len() as i64,
                    metadata.to_string(),
                ],
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            Ok(())
        })?;

        let mut model_list: Vec<_> = models.into_iter().collect();
        model_list.sort();
        Ok(FrozenImportReport {
            pack_id,
            name: resolved_name,
            origin: resolved_origin,
            imported_external,
            skipped_external,
            imported_unidic,
            skipped_unidic,
            registered_book_units,
            models: model_list,
        })
    }

    pub fn export_jsonl_gz(
        &self,
        path: &Path,
        book_id: Option<&str>,
        pack_id: Option<&str>,
    ) -> Result<FrozenExportReport, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let file = File::create(path).map_err(|e| e.to_string())?;
        let use_gzip = path.extension().and_then(|s| s.to_str()) == Some("gz");
        let mut writer: Box<dyn Write> = if use_gzip {
            Box::new(BufWriter::new(GzEncoder::new(file, Compression::default())))
        } else {
            Box::new(BufWriter::new(file))
        };

        let mut exported_external = 0usize;
        let mut exported_unidic = 0usize;
        let mut exported_book_units = 0usize;

        self.with_read((), |conn| {
            let meta = json!({
                "kind": "pack_meta",
                "name": book_id.or(pack_id).unwrap_or("full-export"),
                "origin": "readux-export",
                "metadata": {
                    "schema": FROZEN_BUNDLE_SCHEMA,
                    "book_id": book_id,
                    "pack_id": pack_id,
                    "exported_at": Utc::now().to_rfc3339(),
                }
            });
            writeln!(writer, "{meta}").map_err(|e| e.to_string())?;

            let mut target_hashes: Option<HashSet<String>> = None;
            if let Some(bid) = book_id {
                let mut stmt = conn
                    .prepare(
                        "SELECT text_version, unit_id, book_id, unit_index, text_sha256, routing_digest
                         FROM frozen_book_units WHERE book_id = ?1 ORDER BY unit_index",
                    )
                    .map_err(|e| e.to_string())?;
                let mut hashes = HashSet::new();
                let rows = stmt
                    .query_map([bid], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, i64>(3)?,
                            row.get::<_, String>(4)?,
                            row.get::<_, String>(5)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    let (tv, uid, bid, uidx, sha, rd) = row.map_err(|e| e.to_string())?;
                    hashes.insert(sha.clone());
                    let record = json!({
                        "kind": "book_unit",
                        "book_id": bid,
                        "text_version": tv,
                        "unit_id": uid,
                        "unit_index": uidx,
                        "text_sha256": sha,
                        "routing_digest": rd,
                    });
                    writeln!(writer, "{record}").map_err(|e| e.to_string())?;
                    exported_book_units += 1;
                }
                target_hashes = Some(hashes);
            }

            {
                let sql = if pack_id.is_some() {
                    "SELECT text_sha256, payload_format, payload FROM frozen_external_sources WHERE pack_id = ?1"
                } else {
                    "SELECT text_sha256, payload_format, payload FROM frozen_external_sources"
                };
                let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
                let rows = if let Some(pid) = pack_id {
                    stmt.query_map([pid], map_export_row)
                } else {
                    stmt.query_map([], map_export_row)
                }
                .map_err(|e| e.to_string())?;
                for row in rows {
                    let (sha, format, payload) = row.map_err(|e| e.to_string())?;
                    if target_hashes.as_ref().is_some_and(|set| !set.contains(&sha)) {
                        continue;
                    }
                    let artifact: SourceArtifact = decode_payload(&format, &payload)?;
                    let record = json!({"kind": "source_artifact", "artifact": artifact});
                    writeln!(writer, "{record}").map_err(|e| e.to_string())?;
                    exported_external += 1;
                }
            }

            {
                let sql = if pack_id.is_some() {
                    "SELECT text_sha256, payload_format, payload FROM frozen_unidic_sources WHERE pack_id = ?1"
                } else {
                    "SELECT text_sha256, payload_format, payload FROM frozen_unidic_sources"
                };
                let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
                let rows = if let Some(pid) = pack_id {
                    stmt.query_map([pid], map_export_row)
                } else {
                    stmt.query_map([], map_export_row)
                }
                .map_err(|e| e.to_string())?;
                for row in rows {
                    let (sha, format, payload) = row.map_err(|e| e.to_string())?;
                    if target_hashes.as_ref().is_some_and(|set| !set.contains(&sha)) {
                        continue;
                    }
                    let unidic: FrozenUniDicSource = decode_payload(&format, &payload)?;
                    let mut record = serde_json::to_value(&unidic).map_err(|e| e.to_string())?;
                    record["kind"] = json!("unidic_source");
                    writeln!(writer, "{record}").map_err(|e| e.to_string())?;
                    exported_unidic += 1;
                }
            }
            writer.flush().map_err(|e| e.to_string())?;
            Ok(())
        })?;

        Ok(FrozenExportReport {
            path: path.to_string_lossy().into_owned(),
            exported_external,
            exported_unidic,
            exported_book_units,
        })
    }

    pub fn list_packs(&self) -> Result<Vec<FrozenPackSummary>, String> {
        let mut packs = self.query_all_stores(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT pack_id, name, source_origin, model, resource_digest,
                            unit_count, book_count, created_at, metadata_json
                     FROM frozen_packs ORDER BY created_at DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    let meta_str: String = row.get(8)?;
                    Ok(FrozenPackSummary {
                        pack_id: row.get(0)?,
                        name: row.get(1)?,
                        source_origin: row.get(2)?,
                        model: row.get(3)?,
                        resource_digest: row.get(4)?,
                        unit_count: row.get::<_, i64>(5)?.max(0) as usize,
                        book_count: row.get::<_, i64>(6)?.max(0) as usize,
                        created_at: row.get(7)?,
                        metadata: serde_json::from_str(&meta_str).unwrap_or(Value::Null),
                    })
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(rows)
        })?;
        let mut seen = HashSet::new();
        packs.retain(|pack| seen.insert(pack.pack_id.clone()));
        packs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(packs)
    }

    pub fn delete_pack(&self, pack_id: &str) -> Result<bool, String> {
        if !self.path.is_file() {
            return Ok(false);
        }
        self.with_write(|conn| {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM frozen_external_sources WHERE pack_id = ?1",
                [pack_id],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM frozen_unidic_sources WHERE pack_id = ?1",
                [pack_id],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM frozen_book_units WHERE pack_id = ?1",
                [pack_id],
            )
            .map_err(|e| e.to_string())?;
            let deleted = tx
                .execute("DELETE FROM frozen_packs WHERE pack_id = ?1", [pack_id])
                .map_err(|e| e.to_string())?
                > 0;
            tx.commit().map_err(|e| e.to_string())?;
            Ok(deleted)
        })
    }

    pub fn stats(&self) -> Result<FrozenStoreStats, String> {
        let mut exists = self.path.is_file();
        let mut size_bytes = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        for extra in &self.extra_stores {
            if extra.path.is_file() {
                exists = true;
                size_bytes += fs::metadata(&extra.path).map(|m| m.len()).unwrap_or(0);
            }
        }
        if !exists {
            return Ok(FrozenStoreStats {
                store_path: self.path.to_string_lossy().into_owned(),
                exists: false,
                size_bytes: 0,
                pack_count: 0,
                external_count: 0,
                external_distinct_texts: 0,
                unidic_count: 0,
                book_unit_count: 0,
                models: Vec::new(),
            });
        }
        let per_store = self.query_all_stores(|conn| {
            let pack_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM frozen_packs", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            let external_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM frozen_external_sources", [], |r| {
                    r.get(0)
                })
                .map_err(|e| e.to_string())?;
            let external_distinct_texts: i64 = conn
                .query_row(
                    "SELECT COUNT(DISTINCT text_sha256) FROM frozen_external_sources",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            let unidic_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM frozen_unidic_sources", [], |r| {
                    r.get(0)
                })
                .map_err(|e| e.to_string())?;
            let book_unit_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM frozen_book_units", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            let mut stmt = conn
                .prepare(
                    "SELECT provider_id, model, COUNT(*)
                     FROM frozen_external_sources
                     GROUP BY provider_id, model",
                )
                .map_err(|e| e.to_string())?;
            let models = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(vec![(
                pack_count.max(0) as usize,
                external_count.max(0) as usize,
                external_distinct_texts.max(0) as usize,
                unidic_count.max(0) as usize,
                book_unit_count.max(0) as usize,
                models,
            )])
        })?;
        let mut pack_count = 0usize;
        let mut external_count = 0usize;
        let mut external_distinct_texts = 0usize;
        let mut unidic_count = 0usize;
        let mut book_unit_count = 0usize;
        let mut model_counts: HashMap<(String, String), i64> = HashMap::new();
        for (packs, ext, ext_distinct, unidic, units, models) in per_store {
            pack_count += packs;
            external_count += ext;
            external_distinct_texts += ext_distinct;
            unidic_count += unidic;
            book_unit_count += units;
            for (provider_id, model, count) in models {
                *model_counts.entry((provider_id, model)).or_insert(0) += count;
            }
        }
        let mut model_rows: Vec<_> = model_counts.into_iter().collect();
        model_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let models = model_rows
            .into_iter()
            .map(|((provider_id, model), count)| {
                json!({
                    "provider_id": provider_id,
                    "model": model,
                    "count": count,
                })
            })
            .collect();
        Ok(FrozenStoreStats {
            store_path: self.path.to_string_lossy().into_owned(),
            exists: true,
            size_bytes,
            pack_count,
            external_count,
            external_distinct_texts,
            unidic_count,
            book_unit_count,
            models,
        })
    }

    pub fn coverage(
        &self,
        book_id: Option<&str>,
        plan: &DocumentPlan,
        preferred_models: &[String],
    ) -> Result<FrozenCoverageReport, String> {
        let mut external_ready_units = 0usize;
        let mut unidic_ready_units = 0usize;
        let mut both_ready_units = 0usize;
        let mut missing_external_unit_ids = Vec::new();
        let mut missing_unidic_unit_ids = Vec::new();
        let mut selected_models: HashMap<String, usize> = HashMap::new();

        let mut items: Vec<(String, String, String)> = Vec::with_capacity(plan.units.len());
        for (index, unit) in plan.units.iter().enumerate() {
            let (prepared, routing) = plan.unit_input(index);
            let r_digest = routing_digest(&routing)?;
            items.push((unit.id.clone(), prepared.mapping.text_sha256, r_digest));
        }
        let query_refs: Vec<(&str, &str)> = items
            .iter()
            .map(|(_, sha, rd)| (sha.as_str(), rd.as_str()))
            .collect();
        let (ext_map, uni_map) = self.batch_identities(&query_refs, "ginza", preferred_models)?;

        for (unit_id, text_sha256, r_digest) in items {
            let has_ext = if let Some((model, _, _)) = ext_map.get(&text_sha256) {
                *selected_models.entry(model.clone()).or_insert(0) += 1;
                true
            } else {
                missing_external_unit_ids.push(unit_id.clone());
                false
            };
            let has_uni = if uni_map.contains_key(&(text_sha256, r_digest)) {
                true
            } else {
                missing_unidic_unit_ids.push(unit_id);
                false
            };
            if has_ext {
                external_ready_units += 1;
            }
            if has_uni {
                unidic_ready_units += 1;
            }
            if has_ext && has_uni {
                both_ready_units += 1;
            }
        }

        Ok(FrozenCoverageReport {
            document_id: book_id.unwrap_or(&plan.id).to_string(),
            text_version: plan.text_version.clone(),
            total_units: plan.units.len(),
            external_ready_units,
            unidic_ready_units,
            both_ready_units,
            missing_external_unit_ids,
            missing_unidic_unit_ids,
            selected_models,
        })
    }
}

fn map_export_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String, String, Vec<u8>)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}

pub fn routing_digest(routing: &RegisterRouting) -> Result<String, String> {
    let encoded = serde_json::to_string(routing).map_err(|e| e.to_string())?;
    Ok(text_digest(&encoded))
}

fn open_connection(path: &Path, writable: bool) -> Result<Connection, String> {
    let flags = if writable {
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
    } else {
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
    };
    let conn = Connection::open_with_flags(path, flags)
        .map_err(|e| format!("无法打开冻结来源数据库 {}：{e}", path.display()))?;
    if writable {
        configure_wal_connection(&conn, false).map_err(|e| e.to_string())?;
        initialize_schema(&conn)?;
    } else {
        let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    }
    Ok(conn)
}

fn initialize_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS frozen_packs (
            pack_id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            source_origin TEXT NOT NULL,
            model TEXT,
            resource_digest TEXT,
            unit_count INTEGER NOT NULL DEFAULT 0,
            book_count INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            metadata_json TEXT NOT NULL DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS frozen_external_sources (
            text_sha256 TEXT NOT NULL,
            provider_id TEXT NOT NULL,
            model TEXT NOT NULL,
            resource_digest TEXT NOT NULL,
            schema_version TEXT NOT NULL,
            text_characters INTEGER NOT NULL,
            payload_format TEXT NOT NULL,
            payload BLOB NOT NULL,
            created_at TEXT NOT NULL,
            pack_id TEXT,
            PRIMARY KEY (text_sha256, provider_id, resource_digest)
        );
        CREATE INDEX IF NOT EXISTS idx_frozen_ext_lookup
            ON frozen_external_sources(text_sha256, provider_id);
        CREATE INDEX IF NOT EXISTS idx_frozen_ext_pack
            ON frozen_external_sources(pack_id);
        CREATE TABLE IF NOT EXISTS frozen_unidic_sources (
            text_sha256 TEXT NOT NULL,
            routing_digest TEXT NOT NULL,
            cwj_sha256 TEXT NOT NULL,
            csj_sha256 TEXT NOT NULL,
            schema_version TEXT NOT NULL,
            payload_format TEXT NOT NULL,
            payload BLOB NOT NULL,
            created_at TEXT NOT NULL,
            pack_id TEXT,
            PRIMARY KEY (text_sha256, routing_digest, cwj_sha256, csj_sha256)
        );
        CREATE INDEX IF NOT EXISTS idx_frozen_unidic_lookup
            ON frozen_unidic_sources(text_sha256, routing_digest);
        CREATE INDEX IF NOT EXISTS idx_frozen_unidic_pack
            ON frozen_unidic_sources(pack_id);
        CREATE TABLE IF NOT EXISTS frozen_disambiguation_sources (
            decision_id TEXT NOT NULL, text_sha256 TEXT NOT NULL,
            resolver_id TEXT NOT NULL, model_sha256 TEXT NOT NULL, tier TEXT NOT NULL,
            outcome_msgpack BLOB NOT NULL, created_at TEXT NOT NULL,
            PRIMARY KEY (decision_id, resolver_id, model_sha256)
        );
        CREATE INDEX IF NOT EXISTS idx_frozen_disambig_text
            ON frozen_disambiguation_sources(text_sha256, resolver_id, model_sha256);
        CREATE TABLE IF NOT EXISTS frozen_book_units (
            text_version TEXT NOT NULL,
            unit_id TEXT NOT NULL,
            book_id TEXT NOT NULL,
            unit_index INTEGER NOT NULL,
            text_sha256 TEXT NOT NULL,
            routing_digest TEXT NOT NULL,
            pack_id TEXT,
            PRIMARY KEY (text_version, unit_id)
        );
        CREATE INDEX IF NOT EXISTS idx_frozen_book_id
            ON frozen_book_units(book_id, unit_index);
        CREATE INDEX IF NOT EXISTS idx_frozen_book_sha
            ON frozen_book_units(text_sha256);",
    )
    .map_err(|e| format!("初始化冻结数据库结构失败：{e}"))?;
    conn.pragma_update(None, "user_version", STORE_SCHEMA_VERSION)
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn encode_msgpack_gz<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let raw = rmp_serde::to_vec_named(value).map_err(|e| e.to_string())?;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw).map_err(|e| e.to_string())?;
    encoder.finish().map_err(|e| e.to_string())
}

fn decode_payload<T: for<'de> Deserialize<'de>>(format: &str, bytes: &[u8]) -> Result<T, String> {
    match format {
        "msgpack.gz" => {
            let mut decoder = MultiGzDecoder::new(bytes);
            let mut raw = Vec::new();
            decoder.read_to_end(&mut raw).map_err(|e| e.to_string())?;
            rmp_serde::from_slice(&raw).map_err(|e| format!("解码 msgpack.gz 失败：{e}"))
        }
        "json.gz" => {
            let mut decoder = MultiGzDecoder::new(bytes);
            let mut raw = Vec::new();
            decoder.read_to_end(&mut raw).map_err(|e| e.to_string())?;
            serde_json::from_slice(&raw).map_err(|e| format!("解码 json.gz 失败：{e}"))
        }
        "json" => serde_json::from_slice(bytes).map_err(|e| format!("解码 json 失败：{e}")),
        other => Err(format!("不支持的冻结载荷格式：{other}")),
    }
}

fn effective_resource_digest(artifact: &SourceArtifact) -> String {
    if !artifact.provider.resource_digest.trim().is_empty() {
        artifact.provider.resource_digest.clone()
    } else {
        text_digest(
            &serde_json::to_string(&(
                &artifact.provider.id,
                &artifact.provider.version,
                &artifact.provider.model,
                &artifact.provider.model_version,
            ))
            .unwrap_or_default(),
        )
    }
}

fn unidic_dict_digests(source: &SourceAnalysis) -> (String, String) {
    let mut cwj = String::new();
    let mut csj = String::new();
    for run in &source.runs {
        if run.provider.id.contains("cwj") {
            cwj = run.provider.dictionary_sha256.clone();
        } else if run.provider.id.contains("csj") {
            csj = run.provider.dictionary_sha256.clone();
        }
    }
    (cwj, csj)
}

fn model_priority(model: &str, preferred: &[String]) -> (i32, i32) {
    if let Some(position) = preferred.iter().position(|item| item == model) {
        return (1000, -(position as i32));
    }
    if let Some(position) = preferred.iter().position(|item| model.contains(item)) {
        return (800, -(position as i32));
    }
    let tier = if model.contains("bert_large") || model.contains("bert-large") {
        500
    } else if model.contains("bert") {
        400
    } else if model.contains("electra") {
        300
    } else if model == "ja_ginza" || model.contains("ginza") {
        200
    } else if model == "syntax_import" {
        50
    } else {
        100
    };
    (tier, 0)
}

fn compare_model_candidates(
    model_a: &str,
    created_a: &str,
    model_b: &str,
    created_b: &str,
    preferred: &[String],
) -> std::cmp::Ordering {
    model_priority(model_a, preferred)
        .cmp(&model_priority(model_b, preferred))
        .then_with(|| created_a.cmp(created_b))
}

fn validate_imported_external(artifact: &SourceArtifact, text: Option<&str>) -> Result<(), String> {
    if artifact.schema != readux_nlp::external::SCHEMA
        || artifact.provider.coordinate_system != "unicode_scalar"
    {
        return Err("来源协议或坐标版本不匹配".into());
    }
    if artifact.text_sha256.trim().is_empty() {
        return Err("来源正文摘要缺失".into());
    }
    if let Some(text) = text {
        if artifact.text_characters != text.chars().count() {
            return Err("来源正文字符数不匹配".into());
        }
    }
    Ok(())
}

fn insert_external_tx(
    tx: &rusqlite::Transaction<'_>,
    artifact: &SourceArtifact,
    pack_id: &str,
    now: &str,
) -> Result<bool, String> {
    let resource_digest = effective_resource_digest(artifact);
    let payload = encode_msgpack_gz(artifact)?;
    let changed = tx
        .execute(
            "INSERT INTO frozen_external_sources (
                text_sha256, provider_id, model, resource_digest, schema_version,
                text_characters, payload_format, payload, created_at, pack_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'msgpack.gz', ?7, ?8, ?9)
             ON CONFLICT(text_sha256, provider_id, resource_digest) DO NOTHING",
            params![
                artifact.text_sha256,
                artifact.provider.id,
                artifact.provider.model,
                resource_digest,
                artifact.schema,
                artifact.text_characters as i64,
                payload,
                now,
                pack_id,
            ],
        )
        .map_err(|e| e.to_string())?;
    Ok(changed > 0)
}

fn insert_unidic_tx(
    tx: &rusqlite::Transaction<'_>,
    unidic: &FrozenUniDicSource,
    pack_id: &str,
    now: &str,
) -> Result<bool, String> {
    let (cwj_sha256, csj_sha256) = unidic_dict_digests(&unidic.source);
    let payload = encode_msgpack_gz(unidic)?;
    let changed = tx
        .execute(
            "INSERT INTO frozen_unidic_sources (
                text_sha256, routing_digest, cwj_sha256, csj_sha256,
                schema_version, payload_format, payload, created_at, pack_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, 'msgpack.gz', ?6, ?7, ?8)
             ON CONFLICT(text_sha256, routing_digest, cwj_sha256, csj_sha256) DO NOTHING",
            params![
                unidic.text_sha256,
                unidic.routing_digest,
                cwj_sha256,
                csj_sha256,
                unidic.schema,
                payload,
                now,
                pack_id,
            ],
        )
        .map_err(|e| e.to_string())?;
    Ok(changed > 0)
}

fn open_jsonl_reader(path: &Path) -> Result<Box<dyn BufRead>, String> {
    let mut file =
        File::open(path).map_err(|e| format!("无法打开冻结包 {}：{e}", path.display()))?;
    let mut magic = [0_u8; 2];
    let n = file.read(&mut magic).map_err(|e| e.to_string())?;
    drop(file);
    let file = File::open(path).map_err(|e| e.to_string())?;
    // 按真实魔数判定 gzip，兼容误以 .gz 命名但实际为明文 JSONL 的导出包
    if n == 2 && magic == [0x1f, 0x8b] {
        Ok(Box::new(BufReader::new(MultiGzDecoder::new(file))))
    } else {
        Ok(Box::new(BufReader::new(file)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use readux_nlp::{
        prepare::prepare_text,
        routing::{route_text, RegisterPolicy},
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_store_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("readux-frozen-{label}-{nonce}.sqlite"))
    }

    #[test]
    fn stores_ranks_and_exports_frozen_artifacts() {
        let path = temp_store_path("rank");
        let bundle_path = path.with_extension("jsonl.gz");
        let store = FrozenSourceStore::open(&path);
        let text = "　警察署へ\t行った。\n彼は２８歳。 ｶﾞ、か\u{3099}、㍿、𠮷。  \n";
        let mut samples: Vec<SourceArtifact> = serde_json::from_str(include_str!(
            "../../../data/validation/behavior/integration-boundaries.json"
        ))
        .unwrap();
        let mut electra = samples.remove(0);
        electra.provider.id = "ginza".into();
        electra.provider.model = "ja_ginza_electra".into();
        electra.provider.resource_digest = "digest-electra".into();

        let mut bert = electra.clone();
        bert.provider.model = "ja_ginza_bert_large".into();
        bert.provider.resource_digest = "digest-bert".into();

        store.put_external(&electra, Some("pack-electra")).unwrap();
        store.put_external(&bert, Some("pack-bert")).unwrap();

        let selected = store.get_external(text, "ginza", &[]).unwrap().unwrap();
        assert_eq!(selected.provider.model, "ja_ginza_bert_large");

        let preferred = vec!["ja_ginza_electra".to_string()];
        let overridden = store
            .get_external(text, "ginza", &preferred)
            .unwrap()
            .unwrap();
        assert_eq!(overridden.provider.model, "ja_ginza_electra");

        let report = store.export_jsonl_gz(&bundle_path, None, None).unwrap();
        assert_eq!(report.exported_external, 2);

        let reimported_path = temp_store_path("reimport");
        let reimported = FrozenSourceStore::open(&reimported_path);
        let import_report = reimported
            .import_jsonl_gz(&bundle_path, Some("colab-test"), Some("colab-l4"))
            .unwrap();
        assert_eq!(import_report.imported_external, 2);
        assert_eq!(reimported.stats().unwrap().external_distinct_texts, 1);
        assert_eq!(reimported.list_packs().unwrap().len(), 1);
        let pack_id = import_report.pack_id;
        assert!(reimported.delete_pack(&pack_id).unwrap());
        assert_eq!(reimported.stats().unwrap().external_count, 0);

        drop(store);
        drop(reimported);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&bundle_path);
        let _ = fs::remove_file(&reimported_path);
    }

    #[test]
    fn validates_frozen_unidic_identity_and_routing() {
        let path = temp_store_path("unidic");
        let store = FrozenSourceStore::open(&path);
        let prepared = prepare_text("彼は学校へ行った。");
        let routing = route_text(&prepared.text, RegisterPolicy::Auto);
        let source = SourceAnalysis {
            runs: vec![readux_nlp::model::SourceRun {
                provider: readux_nlp::model::ProviderMetadata {
                    id: "unidic-cwj-202512".into(),
                    version: "2025.12".into(),
                    dictionary_sha256: "abc".into(),
                    field_schema: "unidic-node-29.v1".into(),
                    max_grouping_length: 10,
                    ignore_space: true,
                },
                char_range: [0, prepared.text.chars().count()],
                token_range: [0, 1],
            }],
            tokens: vec![readux_nlp::model::ProviderToken {
                index: 0,
                surface: "彼".into(),
                char_range: [0, 1],
                byte_range: [0, 3],
                lexicon_type: "system".into(),
                left_id: 1,
                right_id: 1,
                word_cost: 0,
                total_cost: 0,
                raw_feature: String::new(),
                fields: Vec::new(),
            }],
        };
        store
            .put_unidic(&prepared, &routing, &source, None)
            .unwrap();
        assert!(store.get_unidic(&prepared, &routing).unwrap().is_some());
        let csj_routing = route_text(&prepared.text, RegisterPolicy::Csj);
        assert!(store.get_unidic(&prepared, &csj_routing).unwrap().is_none());
        drop(store);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn upgrades_readonly_connection_before_writing_existing_store() {
        let path = temp_store_path("upgrade-rw");
        let prepared = prepare_text("彼は学校へ行った。");
        let routing = route_text(&prepared.text, RegisterPolicy::Auto);
        let source = SourceAnalysis {
            runs: vec![readux_nlp::model::SourceRun {
                provider: readux_nlp::model::ProviderMetadata {
                    id: "unidic-cwj-202512".into(),
                    version: "2025.12".into(),
                    dictionary_sha256: "abc".into(),
                    field_schema: "unidic-node-29.v1".into(),
                    max_grouping_length: 10,
                    ignore_space: true,
                },
                char_range: [0, prepared.text.chars().count()],
                token_range: [0, 1],
            }],
            tokens: vec![readux_nlp::model::ProviderToken {
                index: 0,
                surface: "彼".into(),
                char_range: [0, 1],
                byte_range: [0, 3],
                lexicon_type: "system".into(),
                left_id: 1,
                right_id: 1,
                word_cost: 0,
                total_cost: 0,
                raw_feature: String::new(),
                fields: Vec::new(),
            }],
        };
        {
            let initial = FrozenSourceStore::open(&path);
            initial
                .put_unidic(&prepared, &routing, &source, None)
                .unwrap();
        }
        let reopened = FrozenSourceStore::open(&path);
        // 先以只读方式触发连接缓存，再写入新单元验证可正常升级为读写连接
        assert_eq!(reopened.stats().unwrap().unidic_count, 1);
        let prepared2 = prepare_text("彼女は図書館へ行った。");
        let routing2 = route_text(&prepared2.text, RegisterPolicy::Auto);
        let source2 = SourceAnalysis {
            runs: vec![readux_nlp::model::SourceRun {
                provider: readux_nlp::model::ProviderMetadata {
                    id: "unidic-cwj-202512".into(),
                    version: "2025.12".into(),
                    dictionary_sha256: "abc".into(),
                    field_schema: "unidic-node-29.v1".into(),
                    max_grouping_length: 10,
                    ignore_space: true,
                },
                char_range: [0, prepared2.text.chars().count()],
                token_range: [0, 1],
            }],
            tokens: vec![readux_nlp::model::ProviderToken {
                index: 0,
                surface: "彼".into(),
                char_range: [0, 1],
                byte_range: [0, 3],
                lexicon_type: "system".into(),
                left_id: 1,
                right_id: 1,
                word_cost: 0,
                total_cost: 0,
                raw_feature: String::new(),
                fields: Vec::new(),
            }],
        };
        // 将 surface 修正为 "彼女" 以通过 validate
        let mut source2 = source2;
        source2.tokens[0].surface = "彼女".into();
        source2.tokens[0].char_range = [0, 2];
        source2.tokens[0].byte_range = [0, 6];
        reopened
            .put_unidic(&prepared2, &routing2, &source2, None)
            .unwrap();
        assert_eq!(reopened.stats().unwrap().unidic_count, 2);
        drop(reopened);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn reads_readonly_overlay_stores_without_shadowing_by_primary_writes() {
        let primary_path = temp_store_path("overlay-primary");
        let overlay_path = temp_store_path("overlay-readonly");
        let text = "　警察署へ\t行った。\n彼は２８歳。 ｶﾞ、か\u{3099}、㍿、𠮷。  \n";
        let mut samples: Vec<SourceArtifact> = serde_json::from_str(include_str!(
            "../../../data/validation/behavior/integration-boundaries.json"
        ))
        .unwrap();
        let mut bert = samples.remove(0);
        bert.provider.id = "ginza".into();
        bert.provider.model = "ja_ginza_bert_large".into();
        bert.provider.resource_digest = "digest-bert".into();

        let mut base = bert.clone();
        base.provider.model = "ja_ginza".into();
        base.provider.resource_digest = "digest-base".into();

        let prepared = prepare_text("彼は学校へ行った。");
        let routing = route_text(&prepared.text, RegisterPolicy::Auto);
        let unidic_source = SourceAnalysis {
            runs: vec![readux_nlp::model::SourceRun {
                provider: readux_nlp::model::ProviderMetadata {
                    id: "unidic-cwj-202512".into(),
                    version: "2025.12".into(),
                    dictionary_sha256: "abc".into(),
                    field_schema: "unidic-node-29.v1".into(),
                    max_grouping_length: 10,
                    ignore_space: true,
                },
                char_range: [0, prepared.text.chars().count()],
                token_range: [0, 1],
            }],
            tokens: vec![readux_nlp::model::ProviderToken {
                index: 0,
                surface: "彼".into(),
                char_range: [0, 1],
                byte_range: [0, 3],
                lexicon_type: "system".into(),
                left_id: 1,
                right_id: 1,
                word_cost: 0,
                total_cost: 0,
                raw_feature: String::new(),
                fields: Vec::new(),
            }],
        };

        // 仅在只读叠加库中写入高精度 ja_ginza_bert_large 与 UniDic 产物
        {
            let overlay = FrozenSourceStore::open(&overlay_path);
            overlay.put_external(&bert, Some("pack-overlay")).unwrap();
            overlay
                .put_unidic(&prepared, &routing, &unidic_source, Some("pack-overlay"))
                .unwrap();
        }
        // 主库模拟运行期自动冻结：先写入较低精度的 ja_ginza 与一条 UniDic
        {
            let primary = FrozenSourceStore::open(&primary_path);
            primary.put_external(&base, Some("pack-primary")).unwrap();
            primary
                .put_unidic(&prepared, &routing, &unidic_source, None)
                .unwrap();
        }

        let combined = FrozenSourceStore::open_with_readonly(
            &primary_path,
            vec![overlay_path.clone(), primary_path.clone()],
        );
        assert_eq!(combined.extra_paths().len(), 1);
        let selected = combined.get_external(text, "ginza", &[]).unwrap().unwrap();
        assert_eq!(selected.provider.model, "ja_ginza_bert_large");
        let (ident_model, _, _) = combined
            .external_identity(&bert.text_sha256, "ginza", &[])
            .unwrap()
            .unwrap();
        assert_eq!(ident_model, "ja_ginza_bert_large");
        assert!(combined.get_unidic(&prepared, &routing).unwrap().is_some());

        let stats = combined.stats().unwrap();
        assert_eq!(stats.external_count, 2);
        assert_eq!(stats.unidic_count, 2);
        drop(combined);

        let _ = fs::remove_file(&primary_path);
        let _ = fs::remove_file(&overlay_path);
    }
}
