//! Authoritative ACID SQLite persistence layer (`WAL` + `synchronous=FULL` + `BEGIN IMMEDIATE`
//! + optimistic version locking) with embedded SQL migrations (`migrations/0001_initial_schema.sql`).

pub mod tx;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use shared_proto::GameErrorCode;
use thiserror::Error;

pub use tx::{
    grade_str, parse_grade, ArtifactRow, CharacterRow, EquipmentRow, MarketListingRow,
    WarPotentialSettlementSummary,
};

const MIGRATION_0001: &str = include_str!("../../migrations/0001_initial_schema.sql");

#[derive(Debug, Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("domain rule rejected ({code:?}): {message}")]
    Domain {
        code: GameErrorCode,
        message: String,
    },
}

impl DbError {
    pub fn rejected(code: GameErrorCode, message: impl Into<String>) -> Self {
        Self::Domain {
            code,
            message: message.into(),
        }
    }

    pub fn error_code(&self) -> GameErrorCode {
        match self {
            Self::Domain { code, .. } => *code,
            Self::Sqlite(_) | Self::Json(_) => GameErrorCode::InternalError,
        }
    }
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Thread-safe handle to the authoritative SQLite database.
///
/// For file-backed databases, `open_independent_handle()` spawns additional OS-level SQLite
/// connections sharing the same WAL file so true multi-connection concurrent transactions can be
/// exercised and stress-tested.
#[derive(Clone)]
pub struct Database {
    path: Option<PathBuf>,
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Open or create a file-backed ACID WAL SQLite database and apply all migrations idempotently.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = configure_connection(Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?)?;
        run_migrations(&conn)?;
        Ok(Self {
            path: Some(path),
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Open an isolated in-memory SQLite database (ideal for fast unit tests).
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = configure_connection(Connection::open_in_memory()?)?;
        run_migrations(&conn)?;
        Ok(Self {
            path: None,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Perform an online atomic SQLite WAL hot backup via `VACUUM INTO ?1` without pausing live traffic.
    pub fn hot_backup_to(&self, dest: impl AsRef<Path>) -> Result<PathBuf, DbError> {
        let dest = dest.as_ref().to_path_buf();
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        if dest.exists() {
            let _ = std::fs::remove_file(&dest);
        }
        let dest_str = dest.to_string_lossy().into_owned();
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute("VACUUM INTO ?1", [&dest_str])?;
        Ok(dest)
    }

    /// Open a second independent SQLite connection to the same file-backed WAL database
    /// (enables real concurrent OS-thread ACID lock contention tests).
    pub fn open_independent_handle(&self) -> Result<Self, DbError> {
        let Some(path) = &self.path else {
            return Ok(self.clone());
        };
        let conn = configure_connection(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?)?;
        Ok(Self {
            path: Some(path.clone()),
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Execute a closure inside an ACID `BEGIN IMMEDIATE` SQLite transaction.
    /// Automatically rolls back on `Err` and commits on `Ok`.
    pub fn with_immediate_tx<T, F>(&self, f: F) -> Result<T, DbError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<T, DbError>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| DbError::rejected(GameErrorCode::InternalError, "db mutex poisoned"))?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// Execute a read-only query against the underlying connection.
    pub fn with_conn<T, F>(&self, f: F) -> Result<T, DbError>
    where
        F: FnOnce(&Connection) -> Result<T, DbError>,
    {
        let guard = self
            .conn
            .lock()
            .map_err(|_| DbError::rejected(GameErrorCode::InternalError, "db mutex poisoned"))?;
        f(&guard)
    }
}

fn configure_connection(conn: Connection) -> Result<Connection, DbError> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    Ok(conn)
}

fn run_migrations(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(MIGRATION_0001)?;
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 1",
        [],
        |r| r.get(0),
    )?;
    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
