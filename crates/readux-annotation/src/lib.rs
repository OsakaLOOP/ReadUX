//! 按书和正文版本保存消歧样本。相邻分析窗口只收录各自正文范围内起始的目标。
/// 标注提取、刷新与只读审计使用的轻量 L9+L10 输出（复用 Layer B1 缓存，跳过 formation 与 Layer C）。
pub struct AnnotationL9Output {
    pub text: String,
    pub sentence_starts: Vec<usize>,
    pub construction: readux_construction::construction::ConstructionArtifact,
    pub disambiguation: readux_nlp::disambiguation::DisambiguationArtifact,
    pub has_external_sources: bool,
    pub hit_layer_b1: bool,
}

/// 标注工作区对分析引擎的最小抽象边界：避免 `readux-annotation` 编译期强依赖 `readux-core`。
pub trait AnnotationAnalyzer: Sync {
    fn cancellation_generation(&self) -> u64;
    fn analyze_l9_for_annotation(
        &self,
        prepared: &readux_nlp::prepare::PreparedText,
        routing: &readux_nlp::model::RegisterRouting,
        generation: u64,
        bypass_layer_b1: bool,
    ) -> std::result::Result<AnnotationL9Output, String>;
}
use readux_import::document_plan::DocumentPlan;
use readux_nlp::disambiguation::{DecisionPoint, DecisionTarget, SentenceInput};
use readux_storage::sqlite_pool::{configure_wal_connection, SqliteReadPool};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

mod audit;
mod chat;
mod dataset;
mod model_eval;
mod overlay;
mod query;
mod reanchor;
mod refresh;
mod review;
mod storage;
mod synthetic;
mod types;

#[cfg(test)]
mod tests;

pub use overlay::{catalog_revision, is_bundled_catalog_source, reload_catalog_from_str};
pub use readux_nlp::{lexicon::reload_lexicon_from_str, model::RegisterRouting, prepare::PreparedText};
pub use model_eval::{ModelPredictionInput, ScanSampleItem, ScanSentenceGroup};
pub use types::{PageQuery, RefreshScope, WriteProtectionStatus};

#[cfg(test)]
use storage::SCHEMA_VERSION;
use storage::{
    check_write_protection, fallback_option_of, migrate_catalog_suffix_if_needed, now_epoch_secs, options,
    record_workspace_meta, register_sqlite_functions, rule_id,
};
use types::{CachedBookPlan, FileStamp, MAX_PAGE_SIZE, RECENT_PLANS_LIMIT};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Workspace {
    path: PathBuf,
    read_pool: SqliteReadPool,
    write_conn: Mutex<Option<Connection>>,
    plan: Mutex<Option<Arc<DocumentPlan>>>,
    recent_plans: Mutex<Vec<CachedBookPlan>>,
    display_versions: Mutex<HashMap<String, String>>,
    batch_cancel: Arc<AtomicBool>,
    allow_older_catalog: AtomicBool,
    schema_ready: Mutex<bool>,
}

fn version(plan: &DocumentPlan) -> String {
    plan.text_version.clone()
}

impl Workspace {
    pub fn new(path: PathBuf) -> Self {
        let read_pool = SqliteReadPool::new_with_setup(path.clone(), register_sqlite_functions);
        let allow_older = std::env::var("READUX_ALLOW_OLDER_CATALOG")
            .ok()
            .is_none_or(|v| !matches!(v.trim(), "0" | "false" | "FALSE"));
        Self {
            path,
            read_pool,
            write_conn: Mutex::new(None),
            plan: Mutex::new(None),
            recent_plans: Mutex::new(Vec::new()),
            display_versions: Mutex::new(HashMap::new()),
            batch_cancel: Arc::new(AtomicBool::new(false)),
            allow_older_catalog: AtomicBool::new(allow_older),
            schema_ready: Mutex::new(false),
        }
    }

    /// 显式控制是否允许旧规则目录写入已由更新规则写入的数据库。
    pub fn set_allow_older_catalog(&self, allow: bool) {
        self.allow_older_catalog.store(allow, Ordering::SeqCst);
    }

    /// 查询当前数据库的跨 worktree 写保护状态（只读，不获取写锁）。
    pub fn write_protection_status(&self) -> Result<WriteProtectionStatus> {
        self.with_read_db(|db| {
            check_write_protection(db, self.allow_older_catalog.load(Ordering::Relaxed))
        })
    }

    pub fn db_path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn cancel_batch(&self) {
        self.batch_cancel.store(true, Ordering::SeqCst);
    }

    pub fn reset_batch_cancel(&self) {
        self.batch_cancel.store(false, Ordering::SeqCst);
    }

    pub fn is_batch_cancelled(&self) -> bool {
        self.batch_cancel.load(Ordering::SeqCst)
    }

    fn display_version_for(&self, book: &str) -> Result<String> {
        if let Some(v) = self.display_versions.lock().unwrap().get(book).cloned() {
            return Ok(v);
        }
        if let Ok(p) = self.plan(book) {
            return Ok(p.text_version.clone());
        }
        self.with_read_db(|db| {
            use rusqlite::OptionalExtension;
            db.query_row("SELECT version FROM corpus WHERE book=?", [book], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .ok_or_else(|| "请重新选择书籍".into())
        })
    }

    pub fn has_plan(&self, book: &str) -> bool {
        self.plan(book).is_ok()
    }

    fn plan(&self, book: &str) -> Result<Arc<DocumentPlan>> {
        self.plan
            .lock()
            .unwrap()
            .as_ref()
            .filter(|p| p.id == book)
            .cloned()
            .ok_or_else(|| "请重新选择书籍".into())
    }

    fn remember_plan(
        &self,
        plan: Arc<DocumentPlan>,
        chapters: Option<Value>,
        stamp: Option<FileStamp>,
    ) {
        let mut recent = self.recent_plans.lock().unwrap();
        let prev = recent
            .iter()
            .position(|p| p.plan.id == plan.id)
            .map(|idx| recent.remove(idx));
        let merged_chapters = chapters.or_else(|| {
            prev.as_ref()
                .filter(|old| old.plan.text_version == plan.text_version)
                .and_then(|old| old.chapters.clone())
        });
        let merged_stamp = stamp.or_else(|| {
            prev.as_ref()
                .filter(|old| old.plan.text_version == plan.text_version)
                .and_then(|old| old.stamp)
        });
        recent.push(CachedBookPlan {
            plan: Arc::clone(&plan),
            chapters: merged_chapters,
            stamp: merged_stamp,
        });
        while recent.len() > RECENT_PLANS_LIMIT {
            recent.remove(0);
        }
        *self.plan.lock().unwrap() = Some(plan);
    }

    /// 若缓存命中同 `(book, stamp)` 且文本版本未变，则直接复用已有 `DocumentPlan` 与章节目录打开工作台。
    pub fn open_cached(&self, book: &str, stamp: FileStamp) -> Result<Option<Value>> {
        let hit = {
            let recent = self.recent_plans.lock().unwrap();
            recent
                .iter()
                .find(|entry| entry.plan.id == book && entry.stamp == Some(stamp))
                .map(|entry| (Arc::clone(&entry.plan), entry.chapters.clone()))
        };
        let Some((plan, chapters)) = hit else {
            return Ok(None);
        };
        Ok(Some(self.open_plan(plan, chapters, Some(stamp))?))
    }

    pub fn open_with_chapters(
        &self,
        book: &str,
        text: &str,
        chapters: Value,
        stamp: Option<FileStamp>,
    ) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let cached = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book && p.plan.text_version == digest)
            .map(|p| Arc::clone(&p.plan));
        let plan = match cached {
            Some(existing) => existing,
            None => Arc::new(DocumentPlan::new(
                Some(book.to_owned()),
                text,
                Default::default(),
            )),
        };
        self.open_plan(plan, Some(chapters), stamp)
    }

    pub fn open(&self, book: &str, text: &str) -> Result<Value> {
        let digest = readux_nlp::external::text_digest(text);
        let (cached_plan, cached_chapters, cached_stamp) = self
            .recent_plans
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.plan.id == book && p.plan.text_version == digest)
            .map(|p| (Some(Arc::clone(&p.plan)), p.chapters.clone(), p.stamp))
            .unwrap_or((None, None, None));
        let plan = match cached_plan {
            Some(existing) => existing,
            None => Arc::new(DocumentPlan::new(
                Some(book.to_owned()),
                text,
                Default::default(),
            )),
        };
        self.open_plan(plan, cached_chapters, cached_stamp)
    }

    fn open_plan(
        &self,
        plan: Arc<DocumentPlan>,
        chapters: Option<Value>,
        stamp: Option<FileStamp>,
    ) -> Result<Value> {
        use rusqlite::OptionalExtension;

        let book = plan.id.clone();
        let cur_v = version(&plan);
        let prefix = format!("{cur_v}:");
        let upper = format!("{cur_v};");

        let fast_result = self.with_read_db(
            |db| -> Result<Option<(usize, String, Value, Vec<usize>, Value)>> {
                let migrate_needed: bool = db.query_row(
                    "SELECT EXISTS(
                    SELECT 1 FROM samples
                    WHERE book=?1 AND version>=?2 AND version<?3 AND archived=0
                 ) OR EXISTS(
                    SELECT 1 FROM units
                    WHERE book=?1 AND version>=?2 AND version<?3
                 )",
                    params![book, prefix, upper],
                    |r| r.get(0),
                )?;
                if migrate_needed {
                    return Ok(None);
                }
                let has_cur: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM samples WHERE book=?1 AND version=?2 AND archived=0)",
                params![book, cur_v],
                |r| r.get(0),
            )?;
                let legacy: Option<(String, usize, usize)> = if !has_cur {
                    db.query_row(
                        "SELECT version, count(*),
                            count(*) FILTER (WHERE status!='pending' OR selected IS NOT NULL
                                             OR suggestion IS NOT NULL OR scores IS NOT NULL
                                             OR coalesce(note,'')!='' OR reason IS NOT NULL)
                     FROM samples
                     WHERE book=?1 AND archived=0 AND version!=?2
                     GROUP BY version
                     ORDER BY 3 DESC, 2 DESC LIMIT 1",
                        params![book, cur_v],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?
                } else {
                    None
                };
                let (display_v, version_status) =
                    if let Some((old_v, old_count, old_edited)) = legacy {
                        (
                            old_v.clone(),
                            json!({
                                "stale": true,
                                "legacy_version": old_v,
                                "legacy_samples": old_count,
                                "legacy_edited": old_edited,
                            }),
                        )
                    } else {
                        (cur_v.clone(), json!({ "stale": false }))
                    };
                let corpus_ver: Option<String> = db
                    .query_row("SELECT version FROM corpus WHERE book=?1", [&book], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if corpus_ver.as_deref() != Some(display_v.as_str()) {
                    return Ok(None);
                }
                let done = db
                    .prepare("SELECT unit FROM units WHERE book=? AND version=?")?
                    .query_map(params![book, display_v], |r| r.get::<_, usize>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let page_data =
                    Self::query_page_with_db(db, &book, &display_v, &PageQuery::default())?;
                Ok(Some((0, display_v, version_status, done, page_data)))
            },
        )?;

        let (migrated, display_v, version_status, done, page_data) = if let Some(hit) = fast_result
        {
            hit
        } else {
            let (migrated, display_v, version_status) = self.with_write_db(|db| {
                let tx = db.transaction()?;
                let migrated = migrate_catalog_suffix_if_needed(&tx, &book, &cur_v)?;
                let has_cur: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM samples WHERE book=?1 AND version=?2 AND archived=0)",
                    params![book, cur_v],
                    |r| r.get(0),
                )?;
                let legacy: Option<(String, usize, usize)> = if !has_cur {
                    tx.query_row(
                        "SELECT version, count(*),
                                count(*) FILTER (WHERE status!='pending' OR selected IS NOT NULL
                                                 OR suggestion IS NOT NULL OR scores IS NOT NULL
                                                 OR coalesce(note,'')!='' OR reason IS NOT NULL)
                         FROM samples
                         WHERE book=?1 AND archived=0 AND version!=?2
                         GROUP BY version
                         ORDER BY 3 DESC, 2 DESC LIMIT 1",
                        params![book, cur_v],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?
                } else {
                    None
                };

                let (display_v, version_status) =
                    if let Some((old_v, old_count, old_edited)) = legacy {
                        tx.execute(
                            "INSERT INTO corpus(book, version) VALUES(?1, ?2)
                             ON CONFLICT(book) DO UPDATE SET version=excluded.version
                             WHERE corpus.version IS NOT excluded.version",
                            params![book, old_v],
                        )?;
                        (
                            old_v.clone(),
                            json!({
                                "stale": true,
                                "legacy_version": old_v,
                                "legacy_samples": old_count,
                                "legacy_edited": old_edited,
                            }),
                        )
                    } else {
                        tx.execute(
                            "INSERT INTO corpus(book, version) VALUES(?, ?)
                             ON CONFLICT(book) DO UPDATE SET version=excluded.version
                             WHERE corpus.version IS NOT excluded.version",
                            params![book, cur_v],
                        )?;
                        (cur_v.clone(), json!({ "stale": false }))
                    };
                tx.commit()?;
                Ok((migrated, display_v, version_status))
            })?;

            let (done, page_data) = self.with_read_db(|db| {
                let done = db
                    .prepare("SELECT unit FROM units WHERE book=? AND version=?")?
                    .query_map(params![book, display_v], |r| r.get::<_, usize>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let page_data =
                    Self::query_page_with_db(db, &book, &display_v, &PageQuery::default())?;
                Ok((done, page_data))
            })?;
            (migrated, display_v, version_status, done, page_data)
        };

        self.display_versions
            .lock()
            .unwrap()
            .insert(book.clone(), display_v);
        self.remember_plan(Arc::clone(&plan), chapters.clone(), stamp);

        let effective_chapters = chapters.or_else(|| {
            self.recent_plans
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.plan.id == book && p.plan.text_version == cur_v)
                .and_then(|p| p.chapters.clone())
        });
        let write_protection = self
            .write_protection_status()
            .unwrap_or(WriteProtectionStatus::Writable);
        let mut resp = json!({
            "total": plan.units.len(),
            "done": done,
            "migrated": migrated,
            "book_version_status": version_status,
            "write_protection": write_protection,
            "facets": page_data["facets"],
            "page": {
                "page": page_data["page"],
                "page_size": page_data["page_size"],
                "total": page_data["total"],
                "rows": page_data["rows"],
                "details": page_data["details"],
            }
        });
        if let Some(ch) = effective_chapters {
            resp["chapters"] = ch;
        }
        Ok(resp)
    }

    pub fn migrate_current_catalog(&self, book_filter: Option<&str>) -> Result<Value> {
        self.with_write_db(|db| {
            let tx = db.transaction()?;
            let targets = tx
                .prepare(
                    "SELECT DISTINCT book, substr(version, 1, instr(version, ':')-1) FROM samples
                     WHERE instr(version, ':')>0 AND archived=0 AND (?1 IS NULL OR book=?1)",
                )?
                .query_map([book_filter], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut count = 0;
            for (book, v) in &targets {
                count += migrate_catalog_suffix_if_needed(&tx, book, v)?;
            }
            tx.commit()?;
            Ok(json!({"targets": targets, "migrated": count}))
        })
    }

    pub fn current_rows(&self, book: &str) -> Result<Value> {
        let v = self.display_version_for(book)?;
        self.with_read_db(|db| Ok(json!(Self::rows(db, book, &v, None)?)))
    }

    pub fn close(&self, book: &str) {
        let mut plan = self.plan.lock().unwrap();
        if plan.as_ref().is_some_and(|p| p.id == book) {
            *plan = None;
        }
        // 保留 recent_plans LRU 缓存，切回工作台时免除重编译 Markdown 与全书切分。
    }
}
