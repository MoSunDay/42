//! Idempotent Turso Schema v11 migration: XianPetRealm (`L01`) hourly Bing+ spawn waves,
//! per-character lure incense & daily fatigue tracking, and structured capture audit logs.

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0011: &str = include_str!("../../migrations/0011_pet_realm.sql");

/// Apply Schema v11 idempotently (safe on fresh DB, upgraded v10 DB, and repeated restarts).
pub fn apply_migration_v11(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 11",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0011)?;

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (11, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
