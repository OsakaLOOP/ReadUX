//! 通用 SQLite WAL 配置与并发只读连接池，消除多线程读取同一数据库时的单连接互斥排队。
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const DEFAULT_MAX_IDLE_READERS: usize = 16;

/// 为可写 SQLite 连接统一配置 WAL 日志、5s 忙等待与内存临时表。
pub(crate) fn configure_wal_connection(conn: &Connection, foreign_keys: bool) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_millis(5000))?;
    // journal_mode 与 mmap_size 会返回结果行，需通过 query_row 消费，避免 extra_check 报错。
    let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get::<_, String>(0));
    let _ = conn.pragma_update(None, "synchronous", "NORMAL");
    let _ = conn.pragma_update(None, "temp_store", "MEMORY");
    let _ = conn.pragma_update(None, "cache_size", -16000i64);
    let _ = conn.query_row("PRAGMA mmap_size = 134217728", [], |row| row.get::<_, i64>(0));
    if foreign_keys {
        conn.pragma_update(None, "foreign_keys", "ON")?;
    }
    Ok(())
}

type ConnSetup = std::sync::Arc<dyn Fn(&Connection) -> rusqlite::Result<()> + Send + Sync>;

fn open_readonly_connection(path: &Path, setup: Option<&ConnSetup>) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("无法打开只读 SQLite 连接 {}：{e}", path.display()))?;
    let _ = conn.busy_timeout(Duration::from_millis(5000));
    let _ = conn.pragma_update(None, "query_only", "ON");
    let _ = conn.pragma_update(None, "temp_store", "MEMORY");
    let _ = conn.pragma_update(None, "cache_size", -16000i64);
    let _ = conn.query_row("PRAGMA mmap_size = 134217728", [], |row| row.get::<_, i64>(0));
    if let Some(init) = setup {
        init(&conn).map_err(|e| format!("初始化只读 SQLite 连接失败：{e}"))?;
    }
    Ok(conn)
}

/// 面向 WAL 模式数据库的多连接并发只读池；借出期间不持有任何互斥锁，支持多核真正并发读。
pub(crate) struct SqliteReadPool {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
    max_idle: usize,
    setup: Option<ConnSetup>,
}

impl std::fmt::Debug for SqliteReadPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteReadPool")
            .field("path", &self.path)
            .field("max_idle", &self.max_idle)
            .finish()
    }
}

pub(crate) struct PooledConnection<'a> {
    pool: &'a SqliteReadPool,
    conn: Option<Connection>,
}

impl std::ops::Deref for PooledConnection<'_> {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        self.conn.as_ref().unwrap()
    }
}

impl Drop for PooledConnection<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            self.pool.release(conn);
        }
    }
}

impl SqliteReadPool {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            idle: Mutex::new(Vec::new()),
            max_idle: DEFAULT_MAX_IDLE_READERS,
            setup: None,
        }
    }

    /// 创建带连接初始化钩子的只读池（例如注册确定性标量函数）。
    pub fn new_with_setup<F>(path: PathBuf, setup: F) -> Self
    where
        F: Fn(&Connection) -> rusqlite::Result<()> + Send + Sync + 'static,
    {
        Self {
            path,
            idle: Mutex::new(Vec::new()),
            max_idle: DEFAULT_MAX_IDLE_READERS,
            setup: Some(std::sync::Arc::new(setup)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn checkout(&self) -> Result<PooledConnection<'_>, String> {
        let existing = self
            .idle
            .lock()
            .map_err(|_| "只读连接池锁异常".to_string())?
            .pop();
        let conn = match existing {
            Some(c) => c,
            None => open_readonly_connection(&self.path, self.setup.as_ref())?,
        };
        Ok(PooledConnection {
            pool: self,
            conn: Some(conn),
        })
    }

    fn release(&self, conn: Connection) {
        if let Ok(mut idle) = self.idle.lock() {
            if idle.len() < self.max_idle {
                idle.push(conn);
            }
        }
    }
}
