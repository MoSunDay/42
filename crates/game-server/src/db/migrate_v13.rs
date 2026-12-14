//! Idempotent Turso Schema v13 migration: XianTier `character_challenge_star_records`
//! for per-character highest cleared star, first-clear milestone bitmask, and fastest turns.

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0013: &str = include_str!("../../migrations/0013_challenge_star_records.sql");

/// Apply Schema v13 idempotently (safe on fresh DB, upgraded v12 DB, and repeated restarts).
pub fn apply_migration_v13(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 13",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0013)?;

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (13, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
