use crate::sqlite_pool::{configure_wal_connection, SqliteReadPool};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

pub struct ReaderState {
    read_pool: SqliteReadPool,
    write_conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordState {
    pub base_form: String,
    pub reading: String,
    pub known: bool,
    pub exposures: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedSelection {
    pub book_id: String,
    pub text_version: String,
    pub start: usize,
    pub end: usize,
    pub surface: String,
    pub base_form: String,
    pub reading: String,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReaderBookmark {
    pub id: String,
    pub book_id: String,
    pub text_version: String,
    pub char_offset: usize,
    pub section_id: String,
    pub chapter_title: String,
    pub excerpt: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReadingStatsRecord {
    pub date: String,
    pub book_id: String,
    pub active_seconds: u64,
    pub chars_read: u64,
    pub pages_read: u64,
    pub speed_chars: u64,
    pub speed_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReadingStatsSummary {
    pub book_total_seconds: u64,
    pub book_total_pages_read: u64,
    pub today_book_seconds: u64,
    pub today_all_books_seconds: u64,
    pub today_pages_read: u64,
    pub speed_chars: u64,
    pub speed_seconds: u64,
    pub calibrated_chars_per_minute: u32,
}

fn ensure_selection_columns(connection: &Connection) -> Result<(), rusqlite::Error> {
    let mut stmt = connection.prepare("PRAGMA table_info(reader_selections)")?;
    let existing: HashSet<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<HashSet<_>, _>>()?;
    for (col, ddl) in [
        ("color", "ALTER TABLE reader_selections ADD COLUMN color TEXT"),
        ("kind", "ALTER TABLE reader_selections ADD COLUMN kind TEXT"),
        (
            "created_at",
            "ALTER TABLE reader_selections ADD COLUMN created_at TEXT",
        ),
    ] {
        if !existing.contains(col) {
            connection.execute(ddl, [])?;
        }
    }
    Ok(())
}

impl ReaderState {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, rusqlite::Error> {
        let path = path.as_ref();
        let connection = Connection::open(path)?;
        configure_wal_connection(&connection, false)?;
        connection.execute_batch(
            "BEGIN;
            CREATE TABLE IF NOT EXISTS exposure_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                base_form TEXT NOT NULL, reading TEXT,
                pos TEXT, exposure_count INTEGER DEFAULT 0,
                last_seen_at TEXT, is_known BOOLEAN DEFAULT FALSE,
                UNIQUE(base_form, reading));
            CREATE TABLE IF NOT EXISTS reader_selections (
                book_id TEXT NOT NULL, text_version TEXT NOT NULL,
                start INTEGER NOT NULL, end INTEGER NOT NULL,
                surface TEXT NOT NULL, base_form TEXT NOT NULL,
                reading TEXT NOT NULL, note TEXT NOT NULL DEFAULT '',
                color TEXT, kind TEXT, created_at TEXT,
                PRIMARY KEY(book_id, text_version, start, end));
            CREATE TABLE IF NOT EXISTS reader_bookmarks (
                id TEXT PRIMARY KEY,
                book_id TEXT NOT NULL,
                text_version TEXT NOT NULL,
                char_offset INTEGER NOT NULL,
                section_id TEXT NOT NULL DEFAULT '',
                chapter_title TEXT NOT NULL DEFAULT '',
                excerpt TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS idx_reader_bookmarks_book
                ON reader_bookmarks(book_id, text_version, char_offset);
            CREATE TABLE IF NOT EXISTS reading_daily_stats (
                date TEXT NOT NULL,
                book_id TEXT NOT NULL,
                active_seconds INTEGER NOT NULL DEFAULT 0,
                chars_read INTEGER NOT NULL DEFAULT 0,
                pages_read INTEGER NOT NULL DEFAULT 0,
                speed_chars INTEGER NOT NULL DEFAULT 0,
                speed_seconds INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (date, book_id));
            CREATE INDEX IF NOT EXISTS idx_reading_daily_stats_book
                ON reading_daily_stats(book_id, date DESC);
            COMMIT;",
        )?;
        ensure_selection_columns(&connection)?;
        connection.execute_batch("PRAGMA user_version = 3;")?;
        Ok(Self {
            read_pool: SqliteReadPool::new(path.to_path_buf()),
            write_conn: Mutex::new(connection),
        })
    }

    fn with_read<T, F>(&self, action: F) -> Result<T, rusqlite::Error>
    where
        F: FnOnce(&Connection) -> Result<T, rusqlite::Error>,
    {
        if let Ok(conn) = self.read_pool.checkout() {
            return action(&conn);
        }
        let guard = self.write_conn.lock().unwrap();
        action(&guard)
    }

    pub fn word(&self, base_form: &str, reading: &str) -> Result<WordState, rusqlite::Error> {
        self.with_read(|conn| {
            conn.query_row(
                "SELECT is_known, exposure_count FROM exposure_history WHERE base_form = ?1 AND COALESCE(reading, '') = ?2",
                params![base_form, reading],
                |row| Ok(WordState { base_form: base_form.into(), reading: reading.into(), known: row.get(0)?, exposures: row.get(1)? }),
            )
            .optional()
            .map(|value| value.unwrap_or(WordState { base_form: base_form.into(), reading: reading.into(), known: false, exposures: 0 }))
        })
    }

    pub fn mark(&self, base_form: &str, reading: &str, known: bool) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "INSERT INTO exposure_history (base_form, reading, is_known, last_seen_at)
             VALUES (?1, ?2, ?3, datetime('now'))
             ON CONFLICT(base_form, reading) DO UPDATE SET is_known = excluded.is_known, last_seen_at = excluded.last_seen_at",
            params![base_form, reading, known],
        )?;
        Ok(())
    }

    pub fn expose(&self, base_form: &str, reading: &str) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "INSERT INTO exposure_history (base_form, reading, exposure_count, last_seen_at)
             VALUES (?1, ?2, 1, datetime('now'))
             ON CONFLICT(base_form, reading) DO UPDATE SET exposure_count = exposure_count + 1, last_seen_at = excluded.last_seen_at",
            params![base_form, reading],
        )?;
        Ok(())
    }

    pub fn selections(
        &self,
        book_id: &str,
        text_version: &str,
    ) -> Result<Vec<SavedSelection>, rusqlite::Error> {
        self.with_read(|conn| {
            let mut statement = conn.prepare_cached(
                "SELECT start, end, surface, base_form, reading, note, color, kind, created_at
                 FROM reader_selections
                 WHERE book_id = ?1 AND text_version = ?2 ORDER BY start",
            )?;
            let rows = statement.query_map(params![book_id, text_version], |row| {
                Ok(SavedSelection {
                    book_id: book_id.into(),
                    text_version: text_version.into(),
                    start: row.get(0)?,
                    end: row.get(1)?,
                    surface: row.get(2)?,
                    base_form: row.get(3)?,
                    reading: row.get(4)?,
                    note: row.get(5)?,
                    color: row.get(6)?,
                    kind: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })?;
            rows.collect()
        })
    }

    pub fn save_selection(&self, selection: &SavedSelection) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "INSERT INTO reader_selections (
                book_id, text_version, start, end, surface, base_form, reading, note, color, kind, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, COALESCE(?11, datetime('now')))
             ON CONFLICT(book_id, text_version, start, end) DO UPDATE SET
                note = excluded.note,
                color = COALESCE(excluded.color, reader_selections.color),
                kind = COALESCE(excluded.kind, reader_selections.kind)",
            params![
                selection.book_id,
                selection.text_version,
                selection.start,
                selection.end,
                selection.surface,
                selection.base_form,
                selection.reading,
                selection.note,
                selection.color,
                selection.kind,
                selection.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn delete_selection(
        &self,
        book_id: &str,
        text_version: &str,
        start: usize,
        end: usize,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "DELETE FROM reader_selections WHERE book_id = ?1 AND text_version = ?2 AND start = ?3 AND end = ?4",
            params![book_id, text_version, start, end],
        )?;
        Ok(())
    }

    pub fn clear_selections(
        &self,
        book_id: &str,
        text_version: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "DELETE FROM reader_selections WHERE book_id = ?1 AND text_version = ?2",
            params![book_id, text_version],
        )?;
        Ok(())
    }

    pub fn bookmarks(
        &self,
        book_id: &str,
        text_version: &str,
    ) -> Result<Vec<ReaderBookmark>, rusqlite::Error> {
        self.with_read(|conn| {
            let mut statement = conn.prepare_cached(
                "SELECT id, book_id, text_version, char_offset, section_id, chapter_title, excerpt, created_at
                 FROM reader_bookmarks
                 WHERE book_id = ?1 AND text_version = ?2
                 ORDER BY char_offset ASC, created_at DESC",
            )?;
            let rows = statement.query_map(params![book_id, text_version], |row| {
                Ok(ReaderBookmark {
                    id: row.get(0)?,
                    book_id: row.get(1)?,
                    text_version: row.get(2)?,
                    char_offset: row.get(3)?,
                    section_id: row.get(4)?,
                    chapter_title: row.get(5)?,
                    excerpt: row.get(6)?,
                    created_at: row.get(7)?,
                })
            })?;
            rows.collect()
        })
    }

    pub fn add_bookmark(&self, bookmark: &ReaderBookmark) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "INSERT INTO reader_bookmarks (
                id, book_id, text_version, char_offset, section_id, chapter_title, excerpt, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                char_offset = excluded.char_offset,
                section_id = excluded.section_id,
                chapter_title = excluded.chapter_title,
                excerpt = excluded.excerpt,
                created_at = excluded.created_at",
            params![
                bookmark.id,
                bookmark.book_id,
                bookmark.text_version,
                bookmark.char_offset,
                bookmark.section_id,
                bookmark.chapter_title,
                bookmark.excerpt,
                bookmark.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&self, id: &str) -> Result<bool, rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM reader_bookmarks WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    /// 累加单日书籍阅读统计增量（活跃秒数、有效阅读字数、已读页数与速度校准样本）。
    pub fn record_reading_stats(&self, record: &ReadingStatsRecord) -> Result<(), rusqlite::Error> {
        if record.date.trim().is_empty() || record.book_id.trim().is_empty() {
            return Ok(());
        }
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "INSERT INTO reading_daily_stats (
                date, book_id, active_seconds, chars_read, pages_read, speed_chars, speed_seconds
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(date, book_id) DO UPDATE SET
                active_seconds = reading_daily_stats.active_seconds + excluded.active_seconds,
                chars_read = reading_daily_stats.chars_read + excluded.chars_read,
                pages_read = reading_daily_stats.pages_read + excluded.pages_read,
                speed_chars = reading_daily_stats.speed_chars + excluded.speed_chars,
                speed_seconds = reading_daily_stats.speed_seconds + excluded.speed_seconds",
            params![
                record.date,
                record.book_id,
                record.active_seconds as i64,
                record.chars_read as i64,
                record.pages_read as i64,
                record.speed_chars as i64,
                record.speed_seconds as i64,
            ],
        )?;
        Ok(())
    }

    /// 汇总指定书籍累计时长、今日阅读时长与平滑先验校准速率。
    pub fn reading_stats_summary(
        &self,
        book_id: &str,
        today_date: &str,
        since_date: &str,
    ) -> Result<ReadingStatsSummary, rusqlite::Error> {
        self.with_read(|conn| {
            let (book_total_seconds, book_total_pages_read): (i64, i64) = conn.query_row(
                "SELECT COALESCE(SUM(active_seconds), 0), COALESCE(SUM(pages_read), 0)
                 FROM reading_daily_stats WHERE book_id = ?1",
                params![book_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let (today_book_seconds, today_pages_read): (i64, i64) = conn.query_row(
                "SELECT COALESCE(SUM(active_seconds), 0), COALESCE(SUM(pages_read), 0)
                 FROM reading_daily_stats WHERE book_id = ?1 AND date = ?2",
                params![book_id, today_date],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let today_all_books_seconds: i64 = conn.query_row(
                "SELECT COALESCE(SUM(active_seconds), 0)
                 FROM reading_daily_stats WHERE date = ?1",
                params![today_date],
                |row| row.get(0),
            )?;
            let (speed_chars, speed_seconds): (i64, i64) = conn.query_row(
                "SELECT COALESCE(SUM(speed_chars), 0), COALESCE(SUM(speed_seconds), 0)
                 FROM reading_daily_stats WHERE date >= ?1",
                params![since_date],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let s_chars = speed_chars.max(0) as f64;
            let s_minutes = speed_seconds.max(0) as f64 / 60.0;
            // 先验基准 400 字/分，先验权重 5 分钟，钳制区间 [80, 1200]
            let prior_weight = 5.0;
            let prior_cpm = 400.0;
            let raw_cpm = (prior_weight * prior_cpm + s_chars) / (prior_weight + s_minutes);
            let calibrated = raw_cpm.clamp(80.0, 1200.0).round() as u32;
            Ok(ReadingStatsSummary {
                book_total_seconds: book_total_seconds.max(0) as u64,
                book_total_pages_read: book_total_pages_read.max(0) as u64,
                today_book_seconds: today_book_seconds.max(0) as u64,
                today_all_books_seconds: today_all_books_seconds.max(0) as u64,
                today_pages_read: today_pages_read.max(0) as u64,
                speed_chars: speed_chars.max(0) as u64,
                speed_seconds: speed_seconds.max(0) as u64,
                calibrated_chars_per_minute: calibrated,
            })
        })
    }

    /// 清除阅读速度校准样本（不影响累计活跃时长与已读页数）。
    pub fn reset_reading_speed_stats(&self) -> Result<(), rusqlite::Error> {
        let conn = self.write_conn.lock().unwrap();
        conn.execute(
            "UPDATE reading_daily_stats SET speed_chars = 0, speed_seconds = 0",
            [],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn opens_with_wal_and_persists_state_and_bookmarks() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("readux-reader-state-{nonce}"));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("reader-state.sqlite");

        {
            let state = ReaderState::open(&db_path).unwrap();
            let journal_mode: String = state
                .write_conn
                .lock()
                .unwrap()
                .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                .unwrap();
            assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
            let version: i64 = state
                .write_conn
                .lock()
                .unwrap()
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap();
            assert_eq!(version, 3);

            state.expose("読む", "ヨム").unwrap();
            state.mark("読む", "ヨム", true).unwrap();
            let word = state.word("読む", "ヨム").unwrap();
            assert!(word.known);
            assert_eq!(word.exposures, 1);

            state
                .save_selection(&SavedSelection {
                    book_id: "book-1".into(),
                    text_version: "v1".into(),
                    start: 0,
                    end: 2,
                    surface: "読む".into(),
                    base_form: "読む".into(),
                    reading: "ヨム".into(),
                    note: "memo".into(),
                    color: Some("yellow".into()),
                    kind: Some("highlight".into()),
                    created_at: Some("2026-11-30T00:00:00Z".into()),
                })
                .unwrap();

            state
                .add_bookmark(&ReaderBookmark {
                    id: "bm-1".into(),
                    book_id: "book-1".into(),
                    text_version: "v1".into(),
                    char_offset: 120,
                    section_id: "section-1".into(),
                    chapter_title: "第一章".into(),
                    excerpt: "雨の夜だった。".into(),
                    created_at: "2026-11-30T00:00:00Z".into(),
                })
                .unwrap();
        }

        // 重新打开已有数据库，验证重复初始化、划线扩展字段与书签读写。
        let reopened = ReaderState::open(&db_path).unwrap();
        let selections = reopened.selections("book-1", "v1").unwrap();
        assert_eq!(selections.len(), 1);
        assert_eq!(selections[0].note, "memo");
        assert_eq!(selections[0].color.as_deref(), Some("yellow"));
        assert_eq!(selections[0].kind.as_deref(), Some("highlight"));

        let bookmarks = reopened.bookmarks("book-1", "v1").unwrap();
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].chapter_title, "第一章");
        assert!(reopened.remove_bookmark("bm-1").unwrap());
        assert!(reopened.bookmarks("book-1", "v1").unwrap().is_empty());

        reopened.clear_selections("book-1", "v1").unwrap();
        assert!(reopened.selections("book-1", "v1").unwrap().is_empty());

        reopened
            .record_reading_stats(&ReadingStatsRecord {
                date: "2026-12-03".into(),
                book_id: "book-1".into(),
                active_seconds: 120,
                chars_read: 600,
                pages_read: 3,
                speed_chars: 600,
                speed_seconds: 120,
            })
            .unwrap();
        let summary = reopened
            .reading_stats_summary("book-1", "2026-12-03", "2026-11-03")
            .unwrap();
        assert_eq!(summary.book_total_seconds, 120);
        assert_eq!(summary.today_book_seconds, 120);
        assert_eq!(summary.book_total_pages_read, 3);
        assert_eq!(summary.calibrated_chars_per_minute, 371);
        reopened.reset_reading_speed_stats().unwrap();
        let after_reset = reopened
            .reading_stats_summary("book-1", "2026-12-03", "2026-11-03")
            .unwrap();
        assert_eq!(after_reset.calibrated_chars_per_minute, 400);
        assert_eq!(after_reset.book_total_seconds, 120);

        drop(reopened);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
