//! Schema v6 migration: expands `character_pets.loadout_slot` CHECK constraint from `< 5` to `< 20`
//! so characters can carry up to 20 pets into battle while keeping the hard 5-summon-per-battle cap.

use crate::db::{now_unix_ms, verify_foreign_keys_sql, DbError, OptionalExtension, TursoConn as Connection};

fn table_ddl(conn: &Connection, table: &str) -> Result<String, DbError> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )
        .optional()?;
    Ok(sql.unwrap_or_default())
}

/// Apply schema migration v6 idempotently.
pub fn apply_migration_v6(conn: &Connection) -> Result<(), DbError> {
    let applied_v6: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 6",
        [],
        |r| r.get(0),
    )?;
    let ddl = table_ddl(conn, "character_pets")?;
    let needs_rebuild = ddl.contains("loadout_slot < 5");
    if applied_v6 > 0 && !needs_rebuild {
        return Ok(());
    }

    if needs_rebuild {
        conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
        let rebuild = (|| -> Result<(), DbError> {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            let inner = conn.execute_batch(
                "CREATE TABLE character_pets_v6 (
                    pet_id INTEGER PRIMARY KEY,
                    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
                    archetype_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    role TEXT NOT NULL,
                    grade TEXT NOT NULL CHECK(grade IN ('Wu', 'Ding', 'Bing', 'Yi', 'Jia', 'D', 'C', 'B', 'A', 'S')),
                    aptitude INTEGER NOT NULL,
                    traits_json TEXT NOT NULL DEFAULT '[]',
                    loadout_slot INTEGER CHECK(loadout_slot IS NULL OR (loadout_slot >= 0 AND loadout_slot < 20)),
                    locked_for_listing INTEGER NOT NULL DEFAULT 0 CHECK(locked_for_listing IN (0, 1)),
                    tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
                    version INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    skills_json TEXT NOT NULL DEFAULT '[]',
                    rating_score INTEGER NOT NULL DEFAULT 0 CHECK(rating_score >= 0 AND rating_score <= 300),
                    generation INTEGER NOT NULL DEFAULT 1 CHECK(generation >= 1),
                    lineage_json TEXT,
                    burn_active INTEGER NOT NULL DEFAULT 0 CHECK(burn_active IN (0, 1)),
                    burn_war_epoch INTEGER,
                    destroyed_epoch INTEGER
                );
                INSERT INTO character_pets_v6
                SELECT pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                       traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at,
                       skills_json, rating_score, generation, lineage_json, burn_active, burn_war_epoch, destroyed_epoch
                FROM character_pets;
                DROP TABLE character_pets;
                ALTER TABLE character_pets_v6 RENAME TO character_pets;
                CREATE INDEX IF NOT EXISTS idx_pets_owner ON character_pets(owner_char_id);
                CREATE INDEX IF NOT EXISTS idx_pets_burn_active ON character_pets(burn_active, destroyed_epoch);",
            );
            match inner {
                Ok(()) => {
                    conn.execute_batch("COMMIT")?;
                    Ok(())
                }
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    Err(DbError::Turso(e))
                }
            }
        })();
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        rebuild?;
        verify_foreign_keys_sql(conn)?;
    }

    if applied_v6 == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (6, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
