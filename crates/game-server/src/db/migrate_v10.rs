//! Idempotent Turso Schema v10 migration: XianLife tables, single-profession primary key lock,
//! equipment master inscription columns, and pet commission escrow lock column.

use crate::db::{now_unix_ms, DbError, TursoConn};

const MIGRATION_0010: &str = include_str!("../../migrations/0010_xianlife.sql");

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

/// Apply Schema v10 idempotently (safe on fresh DB, upgraded v9 DB, and repeated restarts).
pub fn apply_migration_v10(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 10",
        (),
        |r| r.get(0),
    )?;

    conn.execute_batch(MIGRATION_0010)?;

    if !column_exists(conn, "items_equipment", "crafter_name")? {
        conn.execute_batch("ALTER TABLE items_equipment ADD COLUMN crafter_name TEXT NULL;")?;
    }
    if !column_exists(conn, "items_equipment", "crafter_badge")? {
        conn.execute_batch("ALTER TABLE items_equipment ADD COLUMN crafter_badge TEXT NULL;")?;
    }
    if !column_exists(conn, "character_life_profiles", "active_rank")? {
        conn.execute_batch(
            "ALTER TABLE character_life_profiles ADD COLUMN active_rank INTEGER NULL CHECK(active_rank IS NULL OR active_rank >= 1);",
        )?;
    }
    if !column_exists(conn, "character_life_profiles", "active_rank_score")? {
        conn.execute_batch(
            "ALTER TABLE character_life_profiles ADD COLUMN active_rank_score INTEGER NOT NULL DEFAULT 0 CHECK(active_rank_score >= 0);",
        )?;
    }
    if !column_exists(conn, "character_life_profiles", "active_rank_epoch")? {
        conn.execute_batch(
            "ALTER TABLE character_life_profiles ADD COLUMN active_rank_epoch INTEGER NULL CHECK(active_rank_epoch IS NULL OR active_rank_epoch >= 1);",
        )?;
    }
    if !column_exists(conn, "character_pets", "locked_for_commission")? {
        conn.execute_batch(
            "ALTER TABLE character_pets ADD COLUMN locked_for_commission INTEGER NOT NULL DEFAULT 0 CHECK(locked_for_commission IN (0, 1));",
        )?;
    }

    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (10, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
