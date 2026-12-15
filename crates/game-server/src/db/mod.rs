//! Authoritative 100% Pure-Rust Turso (`turso 0.9.0-pre.2`) ACID persistence layer.
//!
//! Replaces C-bound `rusqlite` / `libsqlite3-sys` with native pure-Rust Turso supporting:
//! - Multi-connection concurrency (zero global `Arc<Mutex<Connection>>` bottleneck!)
//! - Configurable MVCC (`PRAGMA journal_mode = 'mvcc'` + `BEGIN CONCURRENT` with conflict retry)
//!   and WAL (`PRAGMA journal_mode = 'wal'` + `BEGIN IMMEDIATE`) modes
//! - Full compatibility with existing `.sqlite` database files + `VACUUM INTO` online hot backup
//! - Embedded idempotent migrations v1..v5.

pub mod materials;
pub mod migrate_v4;
pub mod migrate_v5;
pub mod migrate_v6;
pub mod migrate_v7;
pub mod migrate_v8;
pub mod migrate_v9;
pub mod migrate_v10;
pub mod migrate_v11;
pub mod migrate_v12;
pub mod migrate_v13;
pub mod migrate_v14;
pub mod migrate_v15;
pub mod migrate_v16;
pub mod npc_bonds;
pub mod turso_driver;
pub mod turso_values;
pub mod tx;
pub mod uid_alloc;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_proto::GameErrorCode;
use thiserror::Error;
use turso::Builder as TursoBuilder;

pub use crate::sql_params as params;
pub use materials::{
    default_appearance_id_for_slot, equipment_row_from_sql, tx_consume_burn_renewal_elixir_in_tx,
    tx_consume_crafting_materials_in_tx, tx_grant_burn_renewal_elixirs_in_tx,
    tx_grant_crafting_materials_in_tx, EQUIPMENT_SELECT_COLS,
};
pub use turso_driver::{verify_foreign_keys_sql, DbJournalMode, TursoConn, TursoTx};
pub use turso_values::{
    is_retryable_turso_error, FromTursoValue, OptionalExtension, SqlParams, ToTursoValue, TursoRow,
};
pub use tx::{
    grade_str, parse_grade, ArtifactRow, CharacterRow, EquipmentRow, MarketListingRow,
    WarPotentialSettlementSummary,
};
pub use uid_alloc::{
    EntityDomainTag, ItemUid, ItemUidAllocator, DEFAULT_BATCH_SIZE, DOMAIN_SHIFT,
    JS_MAX_SAFE_INTEGER, SEQ_MASK,
};

const MIGRATION_0001: &str = include_str!("../../migrations/0001_initial_schema.sql");
const MIGRATION_0002: &str = include_str!("../../migrations/0002_party_formation.sql");
const MIGRATION_0003: &str = include_str!("../../migrations/0003_tiangan_grades_and_pets.sql");

const MAX_TX_RETRIES: usize = 32;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("turso error: {0}")]
    Turso(#[from] turso::Error),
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
            Self::Turso(_) | Self::Json(_) => GameErrorCode::InternalError,
        }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Turso(e) if is_retryable_turso_error(e))
    }

    /// Clean user-facing error message (without internal `domain rule rejected (...)` prefix).
    pub fn user_message(&self) -> String {
        match self {
            Self::Domain { message, .. } => message.clone(),
            Self::Turso(e) => format!("数据库服务异常，请稍后重试 ({e})"),
            Self::Json(e) => format!("数据编解码异常 ({e})"),
        }
    }
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Thread-safe handle to the pure-Rust Turso authoritative database.
///
/// Every transaction and query opens a lightweight multi-connection `turso::Connection`
/// (`db.connect()`), eliminating the legacy single-connection mutex bottleneck while supporting
/// true MVCC (`BEGIN CONCURRENT`) and WAL (`BEGIN IMMEDIATE`) concurrency.
#[derive(Clone)]
pub struct Database {
    path: Option<PathBuf>,
    mode: DbJournalMode,
    inner: Arc<turso::Database>,
    uid_alloc: ItemUidAllocator,
}

impl Database {
    /// Open or create a file-backed pure-Rust Turso database (defaulting to MVCC mode) and run migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DbError> {
        Self::open_with_mode(path, DbJournalMode::Mvcc)
    }

    /// Open or create a file-backed pure-Rust Turso database with explicit `Mvcc` or `Wal` journal mode.
    pub fn open_with_mode(path: impl AsRef<Path>, mode: DbJournalMode) -> Result<Self, DbError> {
        let path_buf = path.as_ref().to_path_buf();
        turso_driver::run_on_turso(async move { Self::open_with_mode_async(path_buf, mode).await })
    }

    /// Async constructor opening a file-backed pure-Rust Turso database with explicit journal mode.
    pub async fn open_with_mode_async(
        path: impl AsRef<Path>,
        mode: DbJournalMode,
    ) -> Result<Self, DbError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let path_str = path.to_string_lossy().into_owned();
        let inner = Arc::new(
            TursoBuilder::new_local(&path_str)
                .experimental_vacuum(true)
                .build()
                .await?,
        );
        let uid_alloc = ItemUidAllocator::new(inner.clone(), mode == DbJournalMode::Mvcc);
        let db = Self {
            path: Some(path),
            mode,
            inner,
            uid_alloc,
        };
        let conn = db.connect_configured_async(true).await?;
        let sync_conn = TursoConn::new(conn);
        tokio::task::spawn_blocking(move || run_migrations(&sync_conn))
            .await
            .map_err(|e| DbError::rejected(GameErrorCode::InternalError, e.to_string()))??;
        Ok(db)
    }

    /// Open a raw Turso connection to `path` WITHOUT running migrations (used by migration tests).
    pub fn open_raw_unmigrated(path: impl AsRef<Path>) -> Result<TursoConn, DbError> {
        let path_str = path.as_ref().to_string_lossy().into_owned();
        turso_driver::run_on_turso(async move {
            let inner = TursoBuilder::new_local(&path_str).build().await?;
            let raw = inner.connect()?;
            Ok(TursoConn::new(raw))
        })
    }

    /// Open an isolated in-memory pure-Rust Turso database (ideal for fast deterministic tests).
    pub fn open_in_memory() -> Result<Self, DbError> {
        turso_driver::run_on_turso(async move { Self::open_in_memory_async().await })
    }

    /// Async constructor for an isolated in-memory pure-Rust Turso database.
    pub async fn open_in_memory_async() -> Result<Self, DbError> {
        let inner = Arc::new(
            TursoBuilder::new_local(":memory:")
                .experimental_vacuum(true)
                .build()
                .await?,
        );
        let uid_alloc = ItemUidAllocator::new(inner.clone(), false);
        let db = Self {
            path: None,
            mode: DbJournalMode::Wal,
            inner,
            uid_alloc,
        };
        let conn = db.connect_configured_async(false).await?;
        let sync_conn = TursoConn::new(conn);
        tokio::task::spawn_blocking(move || run_migrations(&sync_conn))
            .await
            .map_err(|e| DbError::rejected(GameErrorCode::InternalError, e.to_string()))??;
        Ok(db)
    }

    /// Return the configured journal mode (`Mvcc` or `Wal`).
    pub const fn journal_mode(&self) -> DbJournalMode {
        self.mode
    }

    /// Borrow the persisted domain-tagged [`ItemUidAllocator`] bound to this database.
    pub fn uid_allocator(&self) -> &ItemUidAllocator {
        &self.uid_alloc
    }

    /// Allocate a globally unique, domain-tagged [`ItemUid`] asynchronously (lock-free fast path).
    pub async fn next_item_uid_async(&self, domain: EntityDomainTag) -> Result<ItemUid, DbError> {
        self.uid_alloc.next(domain).await
    }

    /// Allocate a globally unique, domain-tagged [`ItemUid`] synchronously (lock-free fast path).
    pub fn next_item_uid(&self, domain: EntityDomainTag) -> Result<ItemUid, DbError> {
        self.uid_alloc.next_sync(domain)
    }

    /// Open a raw async `turso::Connection` configured with `foreign_keys = ON` and busy timeout.
    pub async fn connect_raw_async(&self) -> Result<turso::Connection, DbError> {
        self.connect_configured_async(false).await
    }

    async fn connect_configured_async(&self, apply_journal_pragma: bool) -> Result<turso::Connection, DbError> {
        let conn = self.inner.connect()?;
        conn.busy_timeout(Duration::from_secs(5))?;
        if apply_journal_pragma && self.path.is_some() {
            let jm = match self.mode {
                DbJournalMode::Mvcc => "'mvcc'",
                DbJournalMode::Wal => "'wal'",
            };
            let _ = conn.pragma_update("journal_mode", jm).await;
            let _ = conn.pragma_update("synchronous", "FULL").await;
        }
        let _ = conn.pragma_update("foreign_keys", "ON").await;
        Ok(conn)
    }

    fn connect_sync(&self) -> Result<TursoConn, DbError> {
        let db = self.clone();
        turso_driver::run_on_turso(async move {
            let raw = db.connect_configured_async(false).await?;
            Ok(TursoConn::new(raw))
        })
    }

    /// Perform an online atomic hot backup via `VACUUM INTO ?1` without pausing live traffic.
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
        let conn = self.connect_sync()?;
        conn.execute("VACUUM INTO ?1", [&dest_str])?;
        Ok(dest)
    }

    /// Open a second independent handle sharing the same underlying file-backed Turso database
    /// (enables real multi-connection concurrent ACID & MVCC stress tests).
    pub fn open_independent_handle(&self) -> Result<Self, DbError> {
        Ok(self.clone())
    }

    /// Execute a closure inside an ACID Turso transaction (`BEGIN CONCURRENT` in MVCC mode or
    /// `BEGIN IMMEDIATE` in WAL/memory mode) with automatic MVCC write-write conflict rollback & retry.
    pub fn with_immediate_tx<T, F>(&self, f: F) -> Result<T, DbError>
    where
        F: FnMut(&TursoTx<'_>) -> Result<T, DbError>,
    {
        self.with_concurrent_tx(f)
    }

    /// Execute a retryable closure inside a true Turso MVCC `BEGIN CONCURRENT` (or WAL `BEGIN IMMEDIATE`)
    /// transaction with automatic exponential-backoff retry on commit/write conflicts.
    pub fn with_concurrent_tx<T, F>(&self, mut f: F) -> Result<T, DbError>
    where
        F: FnMut(&TursoTx<'_>) -> Result<T, DbError>,
    {
        let conn = self.connect_sync()?;
        let begin_sql = if self.path.is_some() && self.mode == DbJournalMode::Mvcc {
            "BEGIN CONCURRENT"
        } else {
            "BEGIN IMMEDIATE"
        };
        for attempt in 0..=MAX_TX_RETRIES {
            if let Err(e) = conn.execute(begin_sql, ()) {
                if is_retryable_turso_error(&e) && attempt < MAX_TX_RETRIES {
                    std::thread::sleep(Duration::from_millis(((attempt + 1) as u64).min(20) * 2));
                    continue;
                }
                return Err(DbError::Turso(e));
            }
            let tx = TursoTx::new(&conn, &self.uid_alloc);
            match f(&tx) {
                Ok(out) => match conn.execute("COMMIT", ()) {
                    Ok(_) => return Ok(out),
                    Err(e) if is_retryable_turso_error(&e) && attempt < MAX_TX_RETRIES => {
                        let _ = conn.execute("ROLLBACK", ());
                        std::thread::sleep(Duration::from_millis(((attempt + 1) as u64).min(20) * 2));
                        continue;
                    }
                    Err(e) => {
                        let _ = conn.execute("ROLLBACK", ());
                        return Err(DbError::Turso(e));
                    }
                },
                Err(err) if err.is_retryable() && attempt < MAX_TX_RETRIES => {
                    let _ = conn.execute("ROLLBACK", ());
                    std::thread::sleep(Duration::from_millis(((attempt + 1) as u64).min(20) * 2));
                    continue;
                }
                Err(err) => {
                    let _ = conn.execute("ROLLBACK", ());
                    return Err(err);
                }
            }
        }
        Err(DbError::rejected(
            GameErrorCode::InternalError,
            "turso concurrent transaction exceeded max retries",
        ))
    }

    /// Native async concurrent transaction (`BEGIN CONCURRENT` in MVCC / `BEGIN IMMEDIATE` in WAL)
    /// with automatic conflict rollback & retry.
    pub async fn with_tx_async<T, F, Fut>(&self, mut f: F) -> Result<T, DbError>
    where
        F: FnMut(turso::Connection) -> Fut,
        Fut: Future<Output = Result<T, DbError>>,
    {
        let conn = self.connect_configured_async(false).await?;
        let begin_sql = if self.path.is_some() && self.mode == DbJournalMode::Mvcc {
            "BEGIN CONCURRENT"
        } else {
            "BEGIN IMMEDIATE"
        };
        for attempt in 0..=MAX_TX_RETRIES {
            if let Err(e) = conn.execute(begin_sql, ()).await {
                if is_retryable_turso_error(&e) && attempt < MAX_TX_RETRIES {
                    tokio::time::sleep(Duration::from_millis(((attempt + 1) as u64).min(20) * 2)).await;
                    continue;
                }
                return Err(DbError::Turso(e));
            }
            match f(conn.clone()).await {
                Ok(out) => match conn.execute("COMMIT", ()).await {
                    Ok(_) => return Ok(out),
                    Err(e) if is_retryable_turso_error(&e) && attempt < MAX_TX_RETRIES => {
                        let _ = conn.execute("ROLLBACK", ()).await;
                        tokio::time::sleep(Duration::from_millis(((attempt + 1) as u64).min(20) * 2)).await;
                        continue;
                    }
                    Err(e) => {
                        let _ = conn.execute("ROLLBACK", ()).await;
                        return Err(DbError::Turso(e));
                    }
                },
                Err(err) if err.is_retryable() && attempt < MAX_TX_RETRIES => {
                    let _ = conn.execute("ROLLBACK", ()).await;
                    tokio::time::sleep(Duration::from_millis(((attempt + 1) as u64).min(20) * 2)).await;
                    continue;
                }
                Err(err) => {
                    let _ = conn.execute("ROLLBACK", ()).await;
                    return Err(err);
                }
            }
        }
        Err(DbError::rejected(
            GameErrorCode::InternalError,
            "turso async transaction exceeded max retries",
        ))
    }

    /// Execute a read-only query against an independent concurrent Turso connection.
    pub fn with_conn<T, F>(&self, f: F) -> Result<T, DbError>
    where
        F: FnOnce(&TursoConn) -> Result<T, DbError>,
    {
        let conn = self.connect_sync()?;
        f(&conn)
    }

    /// Native async read-only query against an independent concurrent Turso connection.
    pub async fn with_conn_async<T, F, Fut>(&self, f: F) -> Result<T, DbError>
    where
        F: FnOnce(turso::Connection) -> Fut,
        Fut: Future<Output = Result<T, DbError>>,
    {
        let conn = self.connect_configured_async(false).await?;
        f(conn).await
    }
}

fn run_migrations(conn: &TursoConn) -> Result<(), DbError> {
    conn.execute_batch(MIGRATION_0001)?;
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 1",
        (),
        |r| r.get(0),
    )?;
    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
            [now_unix_ms()],
        )?;
    }
    conn.execute_batch(MIGRATION_0002)?;
    let applied_v2: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 2",
        (),
        |r| r.get(0),
    )?;
    if applied_v2 == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (2, ?1)",
            [now_unix_ms()],
        )?;
    }
    migrate_v4::ensure_five_tier_check_constraints(conn)?;
    let applied_v3: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 3",
        (),
        |r| r.get(0),
    )?;
    if applied_v3 == 0 {
        conn.execute_batch(MIGRATION_0003)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (3, ?1)",
            [now_unix_ms()],
        )?;
    }
    migrate_v4::apply_migration_v4(conn)?;
    migrate_v5::apply_migration_v5(conn)?;
    migrate_v6::apply_migration_v6(conn)?;
    migrate_v7::apply_migration_v7(conn)?;
    migrate_v8::apply_migration_v8(conn)?;
    migrate_v9::ensure_turso_autoincrement_backing_tables(conn)?;
    migrate_v10::apply_migration_v10(conn)?;
    migrate_v11::apply_migration_v11(conn)?;
    migrate_v12::apply_migration_v12(conn)?;
    migrate_v13::apply_migration_v13(conn)?;
    migrate_v14::apply_migration_v14(conn)?;
    migrate_v15::apply_migration_v15(conn)?;
    migrate_v16::apply_migration_v16(conn)?;
    uid_alloc::ensure_uid_sequences_and_seed(conn)?;
    Ok(())
}
