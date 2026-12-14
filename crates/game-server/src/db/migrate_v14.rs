//! Idempotent Turso Schema v14 migration: persistent hashed remember-account login tokens
//! (`account_remember_tokens`) for zero-plaintext-password one-click login & multi-tab reuse.

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0014: &str = include_str!("../../migrations/0014_account_remember_tokens.sql");

/// Apply Schema v14 idempotently (safe on fresh DB, upgraded v13 DB, and repeated restarts).
pub fn apply_migration_v14(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 14",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0014)?;

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (14, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
