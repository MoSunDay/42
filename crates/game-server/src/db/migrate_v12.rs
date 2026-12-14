//! Idempotent Turso Schema v12 migration: XianGuide progression persistence,
//! per-step idempotent audit logs, and PII-free AI training telemetry tables.

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0012: &str = include_str!("../../migrations/0012_newbie_guide_and_ai_telemetry.sql");

/// Apply Schema v12 idempotently (safe on fresh DB, upgraded v11 DB, and repeated restarts).
pub fn apply_migration_v12(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 12",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0012)?;

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (12, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
