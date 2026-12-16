use crate::sqlite_pool::{configure_wal_connection, SqliteReadPool};
use chrono::Utc;
use readux_import::import::rich_ast::RichBookAst;
use readux_import::import::{epub::import_epub, import_book, BookFormat, ImportedEpub};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const LIBRARY_SCHEMA_VERSION: i64 = 4;
const BOOK_ACCENT_COLORS: [&str; 6] = ["red", "amber", "lime", "teal", "blue", "violet"];

#[derive(Debug, Clone)]
pub struct ReaderLibrary {
    root: PathBuf,
    read_pool: Arc<SqliteReadPool>,
    write_conn: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBookSummary {
    pub id: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub source_name: String,
    pub cover_path: Option<String>,
    pub chapter_count: usize,
    pub total_characters: usize,
    pub progress_offset: usize,
    pub progress_percent: f64,
    pub current_chapter: Option<String>,
    pub reading_seconds: u64,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub published_date: Option<String>,
    pub created_at: String,
    pub last_opened_at: Option<String>,
    pub accent_color: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryResource {
    pub href: String,
    pub path: String,
    pub media_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBook {
    #[serde(flatten)]
    pub summary: LibraryBookSummary,
    pub markdown: String,
    pub chapter_titles: Vec<String>,
    pub resources: Vec<LibraryResource>,
    pub warnings: Vec<String>,
    pub library_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rich_ast: Option<RichBookAst>,
}

impl ReaderLibrary {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, Box<dyn std::error::Error>> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(root.join("books"))?;
        let db_path = root.join("library.sqlite");
        let connection = Connection::open(&db_path)?;
        configure_wal_connection(&connection, true)?;
        initialize_schema(&connection)?;
        Ok(Self {
            root,
            read_pool: Arc::new(SqliteReadPool::new(db_path)),
            write_conn: Arc::new(Mutex::new(connection)),
        })
    }

    pub fn backfill_resource_dimensions(&self) -> Result<(), Box<dyn std::error::Error>> {
        let connection = self.write_conn.lock().unwrap();
        backfill_resource_dimensions(&connection, &self.root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list_books(&self) -> Result<Vec<LibraryBookSummary>, Box<dyn std::error::Error>> {
        let conn = self
            .read_pool
            .checkout()
            .map_err(|e| std::io::Error::other(e))?;
        let mut statement = conn.prepare_cached(
            "SELECT id, title, author, language, source_name, cover_path,
                    chapter_count, total_characters, progress_offset, progress_percent,
                    current_chapter, reading_seconds, description, publisher, published_date,
                    created_at, last_opened_at, accent_color
             FROM books
             ORDER BY CASE WHEN last_opened_at IS NULL THEN 1 ELSE 0 END,
                      last_opened_at DESC, created_at DESC",
        )?;
        let rows = statement.query_map([], read_book_summary)?;
        let mut books = rows.collect::<Result<Vec<_>, _>>()?;
        for book in &mut books {
            book.cover_path = book
                .cover_path
                .take()
                .map(|path| self.root.join(path).to_string_lossy().into_owned());
            book.tags = self.book_tags(&conn, &book.id)?;
        }
        Ok(books)
    }

    /// 导入支持的任意电子书或文本格式（EPUB / MOBI / AZW3 / AZW / PRC / FB2 / HTML / MD / TXT）。
    pub fn import_book(
        &self,
        source_path: impl AsRef<Path>,
    ) -> Result<LibraryBook, Box<dyn std::error::Error>> {
        let source_path = source_path.as_ref();
        let id = content_id(source_path)?;
        let (format, imported) = import_book(source_path)?;
        let warnings = imported.warnings.clone();
        self.persist_imported(&id, source_path, format, imported)?;
        let mut book = self.open_book(&id)?;
        book.warnings = warnings;
        Ok(book)
    }

    pub fn import_epub(
        &self,
        source_path: impl AsRef<Path>,
    ) -> Result<LibraryBook, Box<dyn std::error::Error>> {
        let source_path = source_path.as_ref();
        let id = content_id(source_path)?;
        let imported = import_epub(source_path)?;
        let warnings = imported.warnings.clone();
        self.persist_imported(&id, source_path, BookFormat::Epub, imported)?;
        let mut book = self.open_book(&id)?;
        book.warnings = warnings;
        Ok(book)
    }

    pub fn import_markdown(
        &self,
        source_path: impl AsRef<Path>,
        title_override: Option<&str>,
        author_override: Option<&str>,
        tags: &[String],
    ) -> Result<LibraryBook, Box<dyn std::error::Error>> {
        let source_path = source_path.as_ref();
        let id = content_id(source_path)?;
        let raw = std::fs::read_to_string(source_path)?;
        let (front_title, front_author, front_language, body) = parse_markdown_frontmatter(&raw);
        let fallback_title = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("无题")
            .to_string();
        let title = title_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(front_title)
            .unwrap_or(fallback_title);
        let author = author_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(front_author)
            .unwrap_or_default();
        let language = front_language.unwrap_or_else(|| "ja".to_string());
        let chapter_titles = extract_markdown_chapters(&body);
        let analysis_text = readux_import::reader_markdown::compile_analysis_text(&raw);
        let total_characters = analysis_text.chars().count();
        let source_name = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("source.md")
            .to_string();

        validate_book_id(&id)?;
        let book_dir = self.root.join("books").join(&id);
        std::fs::create_dir_all(book_dir.join("assets"))?;
        std::fs::copy(source_path, book_dir.join("source.md"))?;
        std::fs::write(book_dir.join("content.md"), raw.as_bytes())?;

        let now = Utc::now().to_rfc3339();
        {
            let mut connection = self.write_conn.lock().unwrap();
            let transaction = connection.transaction()?;
            transaction.execute(
                "INSERT INTO books (
                    id, title, author, language, source_name, format, cover_path,
                    chapter_count, total_characters, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 'markdown', NULL, ?6, ?7, ?8, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    title = excluded.title,
                    author = excluded.author,
                    language = excluded.language,
                    source_name = excluded.source_name,
                    chapter_count = excluded.chapter_count,
                    total_characters = MAX(books.total_characters, excluded.total_characters),
                    updated_at = excluded.updated_at",
                params![
                    id,
                    title,
                    author,
                    language,
                    source_name,
                    chapter_titles.len() as i64,
                    total_characters as i64,
                    now,
                ],
            )?;
            transaction.execute("DELETE FROM chapters WHERE book_id = ?1", [&id])?;
            for (index, chapter) in chapter_titles.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO chapters (book_id, position, title) VALUES (?1, ?2, ?3)",
                    params![id, index as i64, chapter],
                )?;
            }
            if !tags.is_empty() {
                let normalized_tags = normalize_tags(tags)?;
                transaction.execute("DELETE FROM book_tags WHERE book_id = ?1", [&id])?;
                for (position, tag) in normalized_tags.iter().enumerate() {
                    transaction.execute(
                        "INSERT INTO book_tags (book_id, position, tag) VALUES (?1, ?2, ?3)",
                        params![id, position as i64, tag],
                    )?;
                }
            }
            transaction.commit()?;
        }
        self.open_book(&id)
    }

    /// 仅读取书籍规范 Markdown 原文，避免加载或重建完整富文本 AST。
    pub fn read_book_markdown(&self, id: &str) -> Result<String, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let path = self.root.join("books").join(id).join("content.md");
        match std::fs::read_to_string(&path) {
            Ok(markdown) => Ok(markdown),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("书库中不存在书籍：{id}").into())
            }
            Err(err) => Err(err.into()),
        }
    }

    /// 返回书籍 Markdown 文件的 `(修改时间戳纳秒, 字节长度)`，用于工作台 LRU 缓存校验。
    pub fn book_markdown_stamp(
        &self,
        id: &str,
    ) -> Result<(Option<u128>, u64), Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let path = self.root.join("books").join(id).join("content.md");
        match std::fs::metadata(&path) {
            Ok(meta) => {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos());
                Ok((modified, meta.len()))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("书库中不存在书籍：{id}").into())
            }
            Err(err) => Err(err.into()),
        }
    }

    pub fn open_book(&self, id: &str) -> Result<LibraryBook, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        self.write_conn.lock().unwrap().execute(
            "UPDATE books SET last_opened_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id, Utc::now().to_rfc3339()],
        )?;
        self.read_book(id)
    }

    pub fn read_book(&self, id: &str) -> Result<LibraryBook, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let connection = self.write_conn.lock().unwrap();
        let mut summary = connection
            .query_row(
                "SELECT id, title, author, language, source_name, cover_path,
                        chapter_count, total_characters, progress_offset, progress_percent,
                        current_chapter, reading_seconds, description, publisher, published_date,
                        created_at, last_opened_at, accent_color
                 FROM books WHERE id = ?1",
                [id],
                read_book_summary,
            )
            .optional()?
            .ok_or_else(|| format!("书库中不存在书籍：{id}"))?;
        summary.cover_path = summary
            .cover_path
            .take()
            .map(|path| self.root.join(path).to_string_lossy().into_owned());
        summary.tags = self.book_tags(&connection, id)?;
        let chapter_titles = self.chapter_titles(&connection, id)?;
        let resources = self.resources(&connection, id)?;
        drop(connection);
        let book_dir = self.root.join("books").join(id);
        let markdown = std::fs::read_to_string(book_dir.join("content.md"))?;
        let rich_ast = load_or_rebuild_rich_ast(&book_dir, id);
        Ok(LibraryBook {
            summary,
            markdown,
            chapter_titles,
            resources,
            warnings: Vec::new(),
            library_path: self.root.to_string_lossy().into_owned(),
            rich_ast,
        })
    }

    pub fn update_progress(
        &self,
        id: &str,
        progress_offset: usize,
        total_characters: usize,
        current_chapter: Option<&str>,
        reading_seconds: u64,
    ) -> Result<LibraryBookSummary, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let bounded_offset = progress_offset.min(total_characters);
        let progress_percent = if total_characters == 0 {
            0.0
        } else {
            bounded_offset as f64 / total_characters as f64
        };
        let connection = self.write_conn.lock().unwrap();
        connection.execute(
            "UPDATE books
             SET progress_offset = ?2, progress_percent = ?3, total_characters = ?4,
                 current_chapter = ?5, reading_seconds = reading_seconds + ?6, updated_at = ?7
             WHERE id = ?1",
            params![
                id,
                bounded_offset as i64,
                progress_percent,
                total_characters as i64,
                current_chapter,
                reading_seconds as i64,
                Utc::now().to_rfc3339(),
            ],
        )?;
        let mut summary = connection.query_row(
            "SELECT id, title, author, language, source_name, cover_path,
                    chapter_count, total_characters, progress_offset, progress_percent,
                    current_chapter, reading_seconds, description, publisher, published_date,
                    created_at, last_opened_at, accent_color
             FROM books WHERE id = ?1",
            [id],
            read_book_summary,
        )?;
        summary.cover_path = summary
            .cover_path
            .take()
            .map(|path| self.root.join(path).to_string_lossy().into_owned());
        summary.tags = self.book_tags(&connection, id)?;
        Ok(summary)
    }

    pub fn update_organization(
        &self,
        id: &str,
        accent_color: Option<&str>,
        tags: &[String],
    ) -> Result<LibraryBookSummary, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        if accent_color.is_some_and(|color| !BOOK_ACCENT_COLORS.contains(&color)) {
            return Err("书籍颜色无效".into());
        }
        let normalized_tags = normalize_tags(tags)?;
        {
            let mut connection = self.write_conn.lock().unwrap();
            let transaction = connection.transaction()?;
            let updated = transaction.execute(
                "UPDATE books SET accent_color = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, accent_color, Utc::now().to_rfc3339()],
            )?;
            if updated == 0 {
                return Err(format!("书库中不存在书籍：{id}").into());
            }
            transaction.execute("DELETE FROM book_tags WHERE book_id = ?1", [id])?;
            for (position, tag) in normalized_tags.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO book_tags (book_id, position, tag) VALUES (?1, ?2, ?3)",
                    params![id, position as i64, tag],
                )?;
            }
            transaction.commit()?;
        }
        self.book_summary(id)
    }

    pub fn reset_progress(
        &self,
        id: &str,
    ) -> Result<LibraryBookSummary, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        {
            let connection = self.write_conn.lock().unwrap();
            let updated = connection.execute(
                "UPDATE books
                 SET progress_offset = 0, progress_percent = 0, current_chapter = NULL,
                     reading_seconds = 0, updated_at = ?2
                 WHERE id = ?1",
                params![id, Utc::now().to_rfc3339()],
            )?;
            if updated == 0 {
                return Err(format!("书库中不存在书籍：{id}").into());
            }
        }
        self.book_summary(id)
    }

    pub fn remove_book(&self, id: &str) -> Result<bool, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let book_dir = self.root.join("books").join(id);
        let trash_dir = self.root.join(format!(".removing-{id}"));
        let moved = if book_dir.exists() {
            std::fs::rename(&book_dir, &trash_dir)?;
            true
        } else {
            false
        };
        let deleted = {
            let mut connection = self.write_conn.lock().unwrap();
            let transaction = connection.transaction()?;
            let deleted = transaction.execute("DELETE FROM books WHERE id = ?1", [id])? > 0;
            if let Err(error) = transaction.commit() {
                if moved {
                    let _ = std::fs::rename(&trash_dir, &book_dir);
                }
                return Err(error.into());
            }
            deleted
        };
        if moved {
            std::fs::remove_dir_all(trash_dir)?;
        }
        Ok(deleted)
    }

    fn persist_imported(
        &self,
        id: &str,
        source_path: &Path,
        format: BookFormat,
        imported: ImportedEpub,
    ) -> Result<(), Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let book_dir = self.root.join("books").join(id);
        let asset_dir = book_dir.join("assets");
        std::fs::create_dir_all(&asset_dir)?;
        let source_copy = book_dir.join(format!("source.{}", format.default_extension()));
        std::fs::copy(source_path, &source_copy)?;
        std::fs::write(book_dir.join("content.md"), imported.markdown.as_bytes())?;
        let mut ast_to_save = imported.rich_ast.clone();
        ast_to_save.book_id = Some(id.to_string());
        if let Ok(ast_bytes) = serde_json::to_vec(&ast_to_save) {
            let _ = std::fs::write(book_dir.join("book.ast.json"), ast_bytes);
        }

        let mut stored_resources = Vec::with_capacity(imported.resources.len());
        for (index, resource) in imported.resources.iter().enumerate() {
            let extension = safe_extension(&resource.href);
            let file_name = format!("{index:04}.{extension}");
            let relative_path = PathBuf::from("books")
                .join(id)
                .join("assets")
                .join(&file_name);
            std::fs::write(self.root.join(&relative_path), &resource.bytes)?;
            stored_resources.push((resource, relative_path));
        }

        let cover_path = stored_resources
            .iter()
            .find(|(resource, _)| {
                let lower = resource.href.to_ascii_lowercase();
                lower.starts_with("cover.") || lower == "cover"
            })
            .or_else(|| stored_resources.first())
            .map(|(_, path)| path.to_string_lossy().replace('\\', "/"));
        let now = Utc::now().to_rfc3339();
        let total_characters =
            readux_import::reader_markdown::compile_analysis_text(&imported.markdown)
            .chars()
            .count();
        let mut connection = self.write_conn.lock().unwrap();
        let transaction = connection.transaction()?;
        let published_date = {
            let trimmed = imported.date.trim();
            if trimmed.is_empty() || trimmed == "未知" {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        transaction.execute(
            "INSERT INTO books (
                id, title, author, language, source_name, format, cover_path,
                chapter_count, total_characters, description, publisher, published_date,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                author = excluded.author,
                language = excluded.language,
                source_name = excluded.source_name,
                format = excluded.format,
                cover_path = excluded.cover_path,
                chapter_count = excluded.chapter_count,
                total_characters = MAX(books.total_characters, excluded.total_characters),
                description = COALESCE(excluded.description, books.description),
                publisher = COALESCE(excluded.publisher, books.publisher),
                published_date = COALESCE(excluded.published_date, books.published_date),
                updated_at = excluded.updated_at",
            params![
                id,
                imported.title,
                imported.author,
                imported.language,
                imported.source_name,
                format.as_str(),
                cover_path,
                imported.chapter_titles.len() as i64,
                total_characters as i64,
                imported.description,
                imported.publisher,
                published_date,
                now,
            ],
        )?;
        transaction.execute("DELETE FROM chapters WHERE book_id = ?1", [id])?;
        transaction.execute("DELETE FROM resources WHERE book_id = ?1", [id])?;
        for (index, title) in imported.chapter_titles.iter().enumerate() {
            transaction.execute(
                "INSERT INTO chapters (book_id, position, title) VALUES (?1, ?2, ?3)",
                params![id, index as i64, title],
            )?;
        }
        for (index, (resource, relative_path)) in stored_resources.iter().enumerate() {
            transaction.execute(
                "INSERT INTO resources (
                    book_id, position, href, relative_path, media_type, width, height
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    index as i64,
                    resource.href,
                    relative_path.to_string_lossy(),
                    resource.media_type,
                    resource.width,
                    resource.height,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn chapter_titles(
        &self,
        connection: &Connection,
        id: &str,
    ) -> Result<Vec<String>, rusqlite::Error> {
        let mut statement = connection
            .prepare("SELECT title FROM chapters WHERE book_id = ?1 ORDER BY position")?;
        let rows = statement.query_map([id], |row| row.get(0))?;
        rows.collect()
    }

    fn book_tags(&self, connection: &Connection, id: &str) -> Result<Vec<String>, rusqlite::Error> {
        let mut statement =
            connection.prepare("SELECT tag FROM book_tags WHERE book_id = ?1 ORDER BY position")?;
        let tags = statement.query_map([id], |row| row.get(0))?.collect();
        tags
    }

    pub fn book_summary(&self, id: &str) -> Result<LibraryBookSummary, Box<dyn std::error::Error>> {
        validate_book_id(id)?;
        let connection = self
            .read_pool
            .checkout()
            .map_err(|e| std::io::Error::other(e))?;
        let mut summary = connection
            .query_row(
                "SELECT id, title, author, language, source_name, cover_path,
                        chapter_count, total_characters, progress_offset, progress_percent,
                        current_chapter, reading_seconds, description, publisher, published_date,
                        created_at, last_opened_at, accent_color
                 FROM books WHERE id = ?1",
                [id],
                read_book_summary,
            )
            .optional()?
            .ok_or_else(|| format!("书库中不存在书籍：{id}"))?;
        summary.cover_path = summary
            .cover_path
            .take()
            .map(|path| self.root.join(path).to_string_lossy().into_owned());
        summary.tags = self.book_tags(&connection, id)?;
        Ok(summary)
    }

    fn resources(
        &self,
        connection: &Connection,
        id: &str,
    ) -> Result<Vec<LibraryResource>, rusqlite::Error> {
        let mut statement = connection.prepare(
            "SELECT href, relative_path, media_type, width, height
             FROM resources WHERE book_id = ?1 ORDER BY position",
        )?;
        let rows = statement.query_map([id], |row| {
            let relative_path: String = row.get(1)?;
            Ok(LibraryResource {
                href: row.get(0)?,
                path: self.root.join(relative_path).to_string_lossy().into_owned(),
                media_type: row.get(2)?,
                width: row
                    .get::<_, Option<i64>>(3)?
                    .map(|value| value.max(0) as u32),
                height: row
                    .get::<_, Option<i64>>(4)?
                    .map(|value| value.max(0) as u32),
            })
        })?;
        rows.collect()
    }
}

fn initialize_schema(connection: &Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS books (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            author TEXT NOT NULL,
            language TEXT NOT NULL,
            source_name TEXT NOT NULL,
            format TEXT NOT NULL,
            cover_path TEXT,
            chapter_count INTEGER NOT NULL DEFAULT 0,
            total_characters INTEGER NOT NULL DEFAULT 0,
            progress_offset INTEGER NOT NULL DEFAULT 0,
            progress_percent REAL NOT NULL DEFAULT 0,
            current_chapter TEXT,
            reading_seconds INTEGER NOT NULL DEFAULT 0,
            description TEXT,
            publisher TEXT,
            published_date TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            last_opened_at TEXT,
            accent_color TEXT
        );
        CREATE TABLE IF NOT EXISTS chapters (
            book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            title TEXT NOT NULL,
            PRIMARY KEY (book_id, position)
        );
        CREATE TABLE IF NOT EXISTS resources (
            book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            href TEXT NOT NULL,
            relative_path TEXT NOT NULL,
            media_type TEXT NOT NULL,
            width INTEGER,
            height INTEGER,
            PRIMARY KEY (book_id, href),
            UNIQUE (book_id, position)
        );
        CREATE TABLE IF NOT EXISTS book_tags (
            book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            tag TEXT NOT NULL,
            PRIMARY KEY (book_id, tag),
            UNIQUE (book_id, position)
        );
        CREATE INDEX IF NOT EXISTS idx_books_last_opened ON books(last_opened_at DESC);",
    )?;
    let columns = connection
        .prepare("PRAGMA table_info(resources)")?
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    if !columns.iter().any(|column| column == "width") {
        connection.execute("ALTER TABLE resources ADD COLUMN width INTEGER", [])?;
    }
    if !columns.iter().any(|column| column == "height") {
        connection.execute("ALTER TABLE resources ADD COLUMN height INTEGER", [])?;
    }
    let book_columns = connection
        .prepare("PRAGMA table_info(books)")?
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    if !book_columns.iter().any(|column| column == "accent_color") {
        connection.execute("ALTER TABLE books ADD COLUMN accent_color TEXT", [])?;
    }
    for (col, ddl) in [
        ("description", "ALTER TABLE books ADD COLUMN description TEXT"),
        ("publisher", "ALTER TABLE books ADD COLUMN publisher TEXT"),
        ("published_date", "ALTER TABLE books ADD COLUMN published_date TEXT"),
    ] {
        if !book_columns.iter().any(|column| column == col) {
            connection.execute(ddl, [])?;
        }
    }
    connection.pragma_update(None, "user_version", LIBRARY_SCHEMA_VERSION)?;
    Ok(())
}

fn backfill_resource_dimensions(
    connection: &Connection,
    root: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let missing = {
        let mut statement = connection.prepare(
            "SELECT book_id, href, relative_path FROM resources
             WHERE width IS NULL OR height IS NULL",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (book_id, href, relative_path) in missing {
        let Ok(size) = imagesize::size(root.join(relative_path)) else {
            continue;
        };
        connection.execute(
            "UPDATE resources SET width = ?3, height = ?4 WHERE book_id = ?1 AND href = ?2",
            params![book_id, href, size.width as i64, size.height as i64],
        )?;
    }
    Ok(())
}

fn read_book_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryBookSummary> {
    Ok(LibraryBookSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        author: row.get(2)?,
        language: row.get(3)?,
        source_name: row.get(4)?,
        cover_path: row.get(5)?,
        chapter_count: row.get::<_, i64>(6)?.max(0) as usize,
        total_characters: row.get::<_, i64>(7)?.max(0) as usize,
        progress_offset: row.get::<_, i64>(8)?.max(0) as usize,
        progress_percent: row.get::<_, f64>(9)?.clamp(0.0, 1.0),
        current_chapter: row.get(10)?,
        reading_seconds: row.get::<_, i64>(11)?.max(0) as u64,
        description: row.get(12)?,
        publisher: row.get(13)?,
        published_date: row.get(14)?,
        created_at: row.get(15)?,
        last_opened_at: row.get(16)?,
        accent_color: row.get(17)?,
        tags: Vec::new(),
    })
}

fn normalize_tags(tags: &[String]) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let mut normalized = Vec::new();
    for raw_tag in tags {
        let tag = raw_tag.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            continue;
        }
        if tag.chars().count() > 24 {
            return Err("单个标签不能超过 24 个字符".into());
        }
        if normalized
            .iter()
            .any(|saved: &String| saved.eq_ignore_ascii_case(tag))
        {
            continue;
        }
        if normalized.len() >= 12 {
            return Err("每本书最多保存 12 个标签".into());
        }
        normalized.push(tag.to_string());
    }
    Ok(normalized)
}

fn content_id(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    Ok(digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn validate_book_id(id: &str) -> Result<(), Box<dyn std::error::Error>> {
    if id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("书籍 ID 无效".into())
    }
}

fn safe_extension(href: &str) -> String {
    let extension = Path::new(href)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("bin")
        .to_ascii_lowercase();
    match extension.as_str() {
        "jpeg" | "jpg" | "png" | "gif" | "webp" | "svg" => extension,
        _ => "bin".to_string(),
    }
}

fn parse_markdown_frontmatter(source: &str) -> (Option<String>, Option<String>, Option<String>, String) {
    let trimmed = source.strip_prefix('\u{feff}').unwrap_or(source);
    let normalized = trimmed.replace("\r\n", "\n");
    if let Some(rest) = normalized.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n").or_else(|| rest.find("\n---")) {
            let header = &rest[..end];
            let body = &rest[end + 4..];
            let mut title = None;
            let mut author = None;
            let mut language = None;
            for line in header.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    let key = key.trim();
                    let val = value.trim().trim_matches('"').trim_matches('\'').trim();
                    if val.is_empty() {
                        continue;
                    }
                    match key {
                        "title" => title = Some(val.to_string()),
                        "author" => author = Some(val.to_string()),
                        "language" => language = Some(val.to_string()),
                        _ => {}
                    }
                }
            }
            return (title, author, language, body.to_string());
        }
    }
    (None, None, None, normalized)
}

fn extract_markdown_chapters(body: &str) -> Vec<String> {
    let mut chapters = Vec::new();
    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            let text = rest.trim_start_matches('#').trim();
            if !text.is_empty() && !matches!(text.to_lowercase().as_str(), "目次" | "もくじ" | "contents") {
                chapters.push(text.to_string());
            }
        }
    }
    chapters
}


fn load_or_rebuild_rich_ast(book_dir: &Path, book_id: &str) -> Option<RichBookAst> {
    let ast_path = book_dir.join("book.ast.json");
    if let Ok(raw) = std::fs::read(&ast_path) {
        if let Ok(mut ast) = serde_json::from_slice::<RichBookAst>(&raw) {
            if ast.book_id.is_none() {
                ast.book_id = Some(book_id.to_string());
            }
            return Some(ast);
        }
    }
    for ext in ["epub", "mobi", "azw3", "azw", "prc", "fb2", "html", "md", "txt"] {
        let source_file = book_dir.join(format!("source.{ext}"));
        if source_file.exists() {
            if let Ok((_, imported)) = import_book(&source_file) {
                let mut ast = imported.rich_ast;
                ast.book_id = Some(book_id.to_string());
                if let Ok(bytes) = serde_json::to_vec(&ast) {
                    let _ = std::fs::write(&ast_path, bytes);
                }
                return Some(ast);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use readux_import::import::epub::ImportedEpubResource;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn persists_catalog_files_resources_and_progress() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("readux-library-{nonce}"));
        let source = root.join("fixture.epub");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&source, b"fixture-source").unwrap();
        let library = ReaderLibrary::open(&root).unwrap();
        {
            let conn = library.write_conn.lock().unwrap();
            let foreign_keys: i64 = conn
                .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
                .unwrap();
            assert_eq!(foreign_keys, 1);
            let journal_mode: String = conn
                .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                .unwrap();
            assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        }
        let id = content_id(&source).unwrap();
        library
            .persist_imported(
                &id,
                &source,
                BookFormat::Epub,
                ImportedEpub {
                    source_name: "fixture.epub".to_string(),
                    title: "测试书".to_string(),
                    author: "作者".to_string(),
                    date: "2026-07-20".to_string(),
                    language: "ja".to_string(),
                    description: Some("示例简介".to_string()),
                    publisher: Some("测试出版社".to_string()),
                    markdown: "## 第一章\n\n正文。".to_string(),
                    chapter_titles: vec!["第一章".to_string()],
                    resources: vec![ImportedEpubResource {
                        href: "cover.jpeg".to_string(),
                        media_type: "image/jpeg".to_string(),
                        width: Some(600),
                        height: Some(800),
                        bytes: b"cover".to_vec(),
                    }],
                    warnings: Vec::new(),
                    rich_ast: readux_import::import::rich_ast::RichBookAst {
                        schema: readux_import::import::rich_ast::RICH_AST_SCHEMA.to_string(),
                        book_id: None,
                        publication: readux_import::import::rich_ast::RichPublicationMeta {
                            title: "测试书".to_string(),
                            author: "作者".to_string(),
                            language: "ja".to_string(),
                            page_progression: readux_import::import::rich_ast::PageProgression::Default,
                            default_writing_mode: readux_import::import::rich_ast::BookWritingMode::HorizontalTb,
                            rendition_layout: readux_import::import::rich_ast::RenditionLayout::Reflowable,
                        },
                        total_prepared_chars: 0,
                        toc: Vec::new(),
                        sections: Vec::new(),
                    },
                },
            )
            .unwrap();

        let books = library.list_books().unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].title, "测试书");
        assert_eq!(library.book_summary(&id).unwrap(), books[0]);
        let book = library.open_book(&id).unwrap();
        assert_eq!(book.chapter_titles, vec!["第一章"]);
        assert_eq!(library.read_book_markdown(&id).unwrap(), "## 第一章\n\n正文。");
        assert!(library.read_book_markdown("missing-book-id").is_err());
        assert_eq!(std::fs::read(&book.resources[0].path).unwrap(), b"cover");
        assert_eq!(
            (book.resources[0].width, book.resources[0].height),
            (Some(600), Some(800))
        );
        let updated = library
            .update_progress(&id, 50, 100, Some("第一章"), 120)
            .unwrap();
        assert_eq!(updated.progress_percent, 0.5);
        let organized = library
            .update_organization(
                &id,
                Some("lime"),
                &["轻小说".to_string(), "待读".to_string()],
            )
            .unwrap();
        assert_eq!(organized.accent_color.as_deref(), Some("lime"));
        assert_eq!(organized.tags, vec!["轻小说", "待读"]);
        let reset = library.reset_progress(&id).unwrap();
        assert_eq!(reset.progress_percent, 0.0);
        assert_eq!(reset.progress_offset, 0);
        assert_eq!(reset.current_chapter, None);
        assert!(library.remove_book(&id).unwrap());
        assert!(library.list_books().unwrap().is_empty());
        drop(library);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn imports_txt_and_html_via_unified_import_book() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("readux-library-multi-{nonce}"));
        std::fs::create_dir_all(&root).unwrap();
        let txt_path = root.join("aozora.txt");
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode("第一章\n\n吾輩《わがはい》は猫である。");
        std::fs::write(&txt_path, &sjis).unwrap();

        let library = ReaderLibrary::open(&root).unwrap();
        let book = library.import_book(&txt_path).unwrap();
        assert_eq!(book.summary.source_name, "aozora.txt");
        assert_eq!(book.chapter_titles, vec!["第一章"]);
        assert!(book.markdown.contains("吾輩《わがはい》は猫である。"));
        assert!(book.rich_ast.is_some());
        assert!(root.join("books").join(&book.summary.id).join("source.txt").exists());

        drop(library);
        std::fs::remove_dir_all(root).unwrap();
    }
}
