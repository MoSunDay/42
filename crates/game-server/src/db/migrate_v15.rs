//! Idempotent Turso Schema v15 migration: persistent equipment forge sacrifice furnace pool
//! (`character_forge_sacrifice`) and unidentified blank minimum-grade guarantee column
//! (`items_equipment.guaranteed_min_grade`).

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0015: &str = include_str!("../../migrations/0015_forge_sacrifice.sql");

fn column_exists(conn: &TursoConn, table: &str, column: &str) -> Result<bool, DbError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Apply Schema v15 idempotently (safe on fresh DB, upgraded v14 DB, and repeated restarts).
pub fn apply_migration_v15(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 15",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0015)?;

    if !column_exists(conn, "items_equipment", "guaranteed_min_grade")? {
        conn.execute_batch(
            "ALTER TABLE items_equipment ADD COLUMN guaranteed_min_grade TEXT NULL;",
        )?;
    }

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (15, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
