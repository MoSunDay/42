//! Pure-Rust Turso (`turso 0.9.0-pre.2`) multi-connection driver, runtime pool,
//! transaction handle, and explicit SQL foreign-key integrity audit.
//!
//! Zero C bindings (`rusqlite` / `libsqlite3-sys` completely eliminated).

use std::future::Future;
use std::ops::Deref;
use std::sync::OnceLock;
use std::time::Duration;

use shared_proto::GameErrorCode;
use turso::{Connection as RawConn, Error as TursoError};

use crate::db::turso_values::{SqlParams, TursoRow};
use crate::db::uid_alloc::{EntityDomainTag, ItemUid, ItemUidAllocator};
use crate::db::DbError;

/// Authoritative Turso journal/concurrency mode configured via `server.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbJournalMode {
    /// Pure-Rust Turso MVCC (`PRAGMA journal_mode = 'mvcc'` + `BEGIN CONCURRENT` with conflict retry).
    #[default]
    Mvcc,
    /// Compatible WAL mode (`PRAGMA journal_mode = 'wal'` + `BEGIN IMMEDIATE`).
    Wal,
}

impl DbJournalMode {
    pub fn from_str_flex(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "wal" => Self::Wal,
            _ => Self::Mvcc,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mvcc => "mvcc",
            Self::Wal => "wal",
        }
    }
}

/// Dedicated multi-threaded Tokio worker pool driving pure-Rust Turso async I/O.
/// Using `spawn` + `sync_channel` guarantees callers can safely invoke sync wrappers from
/// sync tests, `#[tokio::test]` (current_thread or multi_thread), `spawn_blocking`, or OS threads.
pub(crate) fn turso_rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("turso-io")
            .enable_all()
            .build()
            .expect("failed to initialize Turso async runtime")
    })
}

pub(crate) fn run_on_turso<F, T>(fut: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    turso_rt().spawn(async move {
        let _ = tx.send(fut.await);
    });
    rx.recv().expect("turso-io worker dropped before replying")
}

/// Lightweight prepared-statement handle bound to a `TursoConn`.
pub struct TursoStmt<'a> {
    conn: &'a TursoConn,
    sql: String,
}

pub struct TursoRowIter {
    rows: std::vec::IntoIter<TursoRow>,
}

impl TursoRowIter {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<TursoRow>, TursoError> {
        Ok(self.rows.next())
    }
}

impl<'a> TursoStmt<'a> {
    pub fn query<P: SqlParams>(&mut self, params: P) -> Result<TursoRowIter, TursoError> {
        let rows = self.conn.query_all(&self.sql, params)?;
        Ok(TursoRowIter { rows: rows.into_iter() })
    }

    pub fn query_map<T, P, F>(
        &mut self,
        params: P,
        f: F,
    ) -> Result<std::vec::IntoIter<Result<T, TursoError>>, TursoError>
    where
        P: SqlParams,
        F: FnMut(&TursoRow) -> Result<T, TursoError>,
    {
        let rows = self.conn.query_all(&self.sql, params)?;
        let mapped: Vec<Result<T, TursoError>> = rows.iter().map(f).collect();
        Ok(mapped.into_iter())
    }
}

/// Pure-Rust Turso connection handle wrapping `turso::Connection` (`Send + Sync + Clone`).
#[derive(Clone, Debug)]
pub struct TursoConn {
    raw: RawConn,
}

impl TursoConn {
    pub(crate) fn new(raw: RawConn) -> Self {
        Self { raw }
    }

    pub fn raw(&self) -> &RawConn {
        &self.raw
    }

    pub fn execute<P: SqlParams>(&self, sql: &str, params: P) -> Result<usize, TursoError> {
        let conn = self.raw.clone();
        let sql_owned = sql.to_string();
        let vals = params.into_turso_values();
        run_on_turso(async move {
            let n = conn.execute(&sql_owned, vals).await?;
            Ok(n as usize)
        })
    }

    pub fn execute_batch(&self, sql: &str) -> Result<(), TursoError> {
        let conn = self.raw.clone();
        let sql_owned = sql.to_string();
        run_on_turso(async move { conn.execute_batch(&sql_owned).await })
    }

    pub(crate) fn query_all<P: SqlParams>(&self, sql: &str, params: P) -> Result<Vec<TursoRow>, TursoError> {
        let conn = self.raw.clone();
        let sql_owned = sql.to_string();
        let vals = params.into_turso_values();
        run_on_turso(async move {
            let mut rows = conn.query(&sql_owned, vals).await?;
            let mut out = Vec::new();
            while let Some(r) = rows.next().await? {
                out.push(TursoRow::from_raw(&r)?);
            }
            Ok(out)
        })
    }

    pub fn query_row<T, P, F>(&self, sql: &str, params: P, f: F) -> Result<T, TursoError>
    where
        P: SqlParams,
        F: FnOnce(&TursoRow) -> Result<T, TursoError>,
    {
        let rows = self.query_all(sql, params)?;
        let Some(first) = rows.first() else {
            return Err(TursoError::QueryReturnedNoRows);
        };
        f(first)
    }

    pub fn prepare(&self, sql: &str) -> Result<TursoStmt<'_>, TursoError> {
        Ok(TursoStmt { conn: self, sql: sql.to_string() })
    }

    pub fn pragma_update(&self, name: &str, value: &str) -> Result<(), TursoError> {
        let conn = self.raw.clone();
        let n = name.to_string();
        let v = value.to_string();
        run_on_turso(async move {
            let _ = conn.pragma_update(&n, &v).await?;
            Ok(())
        })
    }

    pub fn last_insert_rowid(&self) -> i64 {
        self.raw.last_insert_rowid()
    }

    pub fn set_busy_timeout(&self, dur: Duration) -> Result<(), TursoError> {
        self.raw.busy_timeout(dur)
    }
}

/// Active Turso transaction handle (`Deref<Target = TursoConn>`).
pub struct TursoTx<'a> {
    conn: &'a TursoConn,
    uid_alloc: &'a ItemUidAllocator,
}

impl<'a> TursoTx<'a> {
    pub(crate) fn new(conn: &'a TursoConn, uid_alloc: &'a ItemUidAllocator) -> Self {
        Self { conn, uid_alloc }
    }

    /// Allocate a globally unique, domain-tagged [`ItemUid`] safely inside this active transaction.
    pub fn next_item_uid(&self, domain: EntityDomainTag) -> Result<ItemUid, DbError> {
        self.uid_alloc.next_in_tx(self, domain)
    }
}

impl Deref for TursoTx<'_> {
    type Target = TursoConn;
    fn deref(&self) -> &Self::Target {
        self.conn
    }
}

/// Explicit SQL foreign-key referential integrity audit (zero reliance on `pragma_foreign_key_check`).
pub fn verify_foreign_keys_sql(conn: &TursoConn) -> Result<(), DbError> {
    let checks: &[(&str, &str)] = &[
        ("characters.account_id", "SELECT COUNT(1) FROM characters c LEFT JOIN accounts a ON c.account_id = a.account_id WHERE a.account_id IS NULL"),
        ("items_equipment.owner_char_id", "SELECT COUNT(1) FROM items_equipment e LEFT JOIN characters c ON e.owner_char_id = c.char_id WHERE c.char_id IS NULL"),
        ("character_artifacts.owner_char_id", "SELECT COUNT(1) FROM character_artifacts a LEFT JOIN characters c ON a.owner_char_id = c.char_id WHERE c.char_id IS NULL"),
        ("character_pets.owner_char_id", "SELECT COUNT(1) FROM character_pets p LEFT JOIN characters c ON p.owner_char_id = c.char_id WHERE c.char_id IS NULL"),
        ("inventory_stacks.owner_char_id", "SELECT COUNT(1) FROM inventory_stacks s LEFT JOIN characters c ON s.owner_char_id = c.char_id WHERE c.char_id IS NULL"),
    ];
    for (label, sql) in checks {
        let bad: i64 = conn.query_row(sql, (), |r| r.get(0))?;
        if bad > 0 {
            return Err(DbError::rejected(
                GameErrorCode::InternalError,
                format!("foreign key integrity violation on {label}: {bad} orphan row(s)"),
            ));
        }
    }
    // Optional Schema v7 unified inventory & ledger tables (present once migration v7 runs)
    let v7_checks: &[(&str, &str, &str)] = &[
        (
            "character_inventory_stacks",
            "character_inventory_stacks.owner_char_id",
            "SELECT COUNT(1) FROM character_inventory_stacks s LEFT JOIN characters c ON s.owner_char_id = c.char_id WHERE c.char_id IS NULL",
        ),
        (
            "item_ledger_logs",
            "item_ledger_logs.char_id",
            "SELECT COUNT(1) FROM item_ledger_logs l LEFT JOIN characters c ON l.char_id = c.char_id WHERE c.char_id IS NULL",
        ),
    ];
    for (tbl, label, sql) in v7_checks {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [*tbl],
            |r| r.get(0),
        )?;
        if exists > 0 {
            let bad: i64 = conn.query_row(sql, (), |r| r.get(0))?;
            if bad > 0 {
                return Err(DbError::rejected(
                    GameErrorCode::InternalError,
                    format!("foreign key integrity violation on {label}: {bad} orphan row(s)"),
                ));
            }
        }
    }
    Ok(())
}
