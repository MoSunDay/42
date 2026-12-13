//! Idempotent Turso Schema v8 migration: anti-cheat audit events, sanctions & idempotency receipts.

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0008: &str = include_str!("../../migrations/0008_anticheat_audit.sql");

pub fn apply_migration_v8(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 8",
        (),
        |r| r.get(0),
    )?;
    conn.execute_batch(MIGRATION_0008)?;
    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (8, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
