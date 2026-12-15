//! Idempotent Turso Schema v16 migration: XianBond humanized NPC relationship state (`npc_bonds`)
//! and per-day unique 10-NPC social dialogue tracker (`npc_daily_talks`).

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0016: &str = include_str!("../../migrations/0016_npc_bonds.sql");

/// Apply Schema v16 idempotently (safe on fresh DB, upgraded v15 DB, and repeated restarts).
pub fn apply_migration_v16(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 16",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0016)?;

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (16, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
