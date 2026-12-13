//! Schema v5 migration: adds `characters.sect_chosen` (default `1` for existing characters, `0` for
//! newly created plain-robed wanderers) and `characters.appearance_json` (custom gender, hairstyle,
//! pigments & 3D face-sculpting state).

use crate::db::{now_unix_ms, DbError, TursoConn as Connection};

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, DbError> {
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

/// Apply schema migration v5 idempotently.
pub fn apply_migration_v5(conn: &Connection) -> Result<(), DbError> {
    let applied_v5: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 5",
        [],
        |r| r.get(0),
    )?;
    if applied_v5 > 0 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| -> Result<(), DbError> {
        if !column_exists(conn, "characters", "sect_chosen")? {
            conn.execute_batch(
                "ALTER TABLE characters ADD COLUMN sect_chosen INTEGER NOT NULL DEFAULT 1 CHECK(sect_chosen IN (0, 1));",
            )?;
        }
        if !column_exists(conn, "characters", "appearance_json")? {
            conn.execute_batch(
                "ALTER TABLE characters ADD COLUMN appearance_json TEXT NOT NULL DEFAULT '';",
            )?;
        }
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (5, ?1)",
            [now_unix_ms()],
        )?;
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}
