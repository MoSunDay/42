//! Schema v4 migration: losslessly upgrades legacy four-tier (`S/A/B/C`) SQLite databases
//! to the XianEquip five-tier (`Wu/Ding/Bing/Yi/Jia`) schema with `appearance_id`, `identified`,
//! `burn_*` columns, `character_materials`, and `characters.burn_renewal_elixirs`.

use crate::db::{now_unix_ms, verify_foreign_keys_sql, DbError, OptionalExtension, TursoConn as Connection};

const MIGRATION_0004: &str = include_str!("../../migrations/0004_xianequip_five_tier.sql");

/// Runs BEFORE migration v3 so legacy SQLite files whose `CHECK(grade IN ('C','B','A','S'))`
/// or `CHECK(grade IN ('A','S'))` constraints reject `'Jia'/'Yi'/'Bing'/'Ding'/'Wu'` are
/// losslessly rebuilt prior to any five-tier `UPDATE`.
pub fn ensure_five_tier_check_constraints(conn: &Connection) -> Result<(), DbError> {
    let needs_upgrade = !table_ddl(conn, "items_equipment")?.contains("'Jia'")
        || !table_ddl(conn, "character_artifacts")?.contains("'Jia'")
        || !table_ddl(conn, "character_pets")?.contains("'Jia'")
        || !table_ddl(conn, "market_listings")?.contains("'Bing'");
    if !needs_upgrade {
        return Ok(());
    }

    conn.pragma_update("foreign_keys", "OFF")?;
    let res = (|| -> Result<(), DbError> {
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let inner = (|| -> Result<(), DbError> {
            rebuild_items_equipment_if_legacy(conn)?;
            rebuild_character_artifacts_if_legacy(conn)?;
            rebuild_character_pets_if_legacy(conn)?;
            rebuild_market_listings_if_legacy(conn)?;
            Ok(())
        })();
        match inner {
            Ok(()) => {
                conn.execute_batch("COMMIT")?;
                Ok(())
            }
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    })();
    let fk_restore = conn.pragma_update("foreign_keys", "ON");
    res?;
    fk_restore?;
    verify_foreign_keys(conn)
}

/// Apply schema migration v4 idempotently (`character_materials`, `burn_renewal_elixirs`,
/// equipment `appearance_id`/`identified`/`burn_*` columns, and lossless row normalization).
pub fn apply_migration_v4(conn: &Connection) -> Result<(), DbError> {
    let applied_v4: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 4",
        [],
        |r| r.get(0),
    )?;
    if applied_v4 > 0 {
        return Ok(());
    }

    ensure_five_tier_check_constraints(conn)?;
    conn.execute_batch(MIGRATION_0004)?;

    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| -> Result<(), DbError> {
        if !column_exists(conn, "characters", "burn_renewal_elixirs")? {
            conn.execute_batch(
                "ALTER TABLE characters ADD COLUMN burn_renewal_elixirs INTEGER NOT NULL DEFAULT 0 CHECK(burn_renewal_elixirs >= 0);",
            )?;
        }
        ensure_equipment_v4_columns(conn)?;
        normalize_five_tier_rows(conn)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (4, ?1)",
            [now_unix_ms()],
        )?;
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            verify_foreign_keys(conn)
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

fn verify_foreign_keys(conn: &Connection) -> Result<(), DbError> {
    verify_foreign_keys_sql(conn)
}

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

fn table_ddl(conn: &Connection, table: &str) -> Result<String, DbError> {
    Ok(conn
        .query_row(
            "SELECT COALESCE(sql, '') FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn col_or(conn: &Connection, table: &str, col: &str, fallback: &str) -> Result<String, DbError> {
    if column_exists(conn, table, col)? {
        Ok(col.to_string())
    } else {
        Ok(fallback.to_string())
    }
}

fn ensure_equipment_v4_columns(conn: &Connection) -> Result<(), DbError> {
    let extra_cols = [
        ("appearance_id", "TEXT NOT NULL DEFAULT ''"),
        ("identified", "INTEGER NOT NULL DEFAULT 1 CHECK(identified IN (0, 1))"),
        ("burn_active", "INTEGER NOT NULL DEFAULT 0 CHECK(burn_active IN (0, 1))"),
        ("burn_war_epoch", "INTEGER"),
        ("burn_renewal_charges", "INTEGER NOT NULL DEFAULT 0 CHECK(burn_renewal_charges >= 0)"),
        ("burn_withered_epoch", "INTEGER"),
    ];
    for (col, spec) in extra_cols {
        if !column_exists(conn, "items_equipment", col)? {
            conn.execute_batch(&format!(
                "ALTER TABLE items_equipment ADD COLUMN {col} {spec};"
            ))?;
        }
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_equipment_burn ON items_equipment(burn_active, location);",
    )?;
    Ok(())
}

fn rebuild_items_equipment_if_legacy(conn: &Connection) -> Result<(), DbError> {
    if table_ddl(conn, "items_equipment")?.contains("'Jia'") {
        return Ok(());
    }
    let app_expr = col_or(conn, "items_equipment", "appearance_id", "''")?;
    let id_expr = col_or(conn, "items_equipment", "identified", "1")?;
    let burn_act = col_or(conn, "items_equipment", "burn_active", "0")?;
    let burn_ep = col_or(conn, "items_equipment", "burn_war_epoch", "NULL")?;
    let burn_ren = col_or(conn, "items_equipment", "burn_renewal_charges", "0")?;
    let burn_wit = col_or(conn, "items_equipment", "burn_withered_epoch", "NULL")?;

    conn.execute_batch(
        "CREATE TABLE items_equipment_v4 (
            item_id INTEGER PRIMARY KEY,
            owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
            slot TEXT NOT NULL,
            name TEXT NOT NULL,
            grade TEXT NOT NULL CHECK(grade IN ('Wu', 'Ding', 'Bing', 'Yi', 'Jia', 'D', 'C', 'B', 'A', 'S')),
            appearance_id TEXT NOT NULL DEFAULT '',
            identified INTEGER NOT NULL DEFAULT 1 CHECK(identified IN (0, 1)),
            primary_value INTEGER NOT NULL,
            secondary_value INTEGER NOT NULL,
            affixes_json TEXT NOT NULL DEFAULT '[]',
            gem_kind TEXT,
            gem_level INTEGER NOT NULL DEFAULT 0 CHECK(gem_level >= 0 AND gem_level <= 10),
            potential_active INTEGER NOT NULL DEFAULT 0 CHECK(potential_active IN (0, 1)),
            activated_war_epoch INTEGER,
            extension_charges INTEGER NOT NULL DEFAULT 0 CHECK(extension_charges >= 0),
            burn_active INTEGER NOT NULL DEFAULT 0 CHECK(burn_active IN (0, 1)),
            burn_war_epoch INTEGER,
            burn_renewal_charges INTEGER NOT NULL DEFAULT 0 CHECK(burn_renewal_charges >= 0),
            burn_withered_epoch INTEGER,
            enlightenment_json TEXT,
            tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
            location TEXT NOT NULL DEFAULT 'bag' CHECK(location IN ('equipped', 'bag', 'warehouse', 'market_listing', 'destroyed')),
            destroyed_epoch INTEGER,
            version INTEGER NOT NULL DEFAULT 1,
            updated_at INTEGER NOT NULL
        );",
    )?;
    let copy_sql = format!(
        "INSERT INTO items_equipment_v4 SELECT
            item_id, owner_char_id, slot, name,
            CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END,
            {app_expr}, {id_expr},
            primary_value, secondary_value, affixes_json, gem_kind, gem_level,
            potential_active, activated_war_epoch, extension_charges,
            {burn_act}, {burn_ep}, {burn_ren}, {burn_wit},
            enlightenment_json, tradable, location, destroyed_epoch, version, updated_at
         FROM items_equipment;"
    );
    conn.execute_batch(&copy_sql)?;
    conn.execute_batch(
        "DROP TABLE items_equipment;
         ALTER TABLE items_equipment_v4 RENAME TO items_equipment;
         CREATE INDEX IF NOT EXISTS idx_equipment_owner ON items_equipment(owner_char_id);
         CREATE INDEX IF NOT EXISTS idx_equipment_potential ON items_equipment(potential_active, location);
         CREATE INDEX IF NOT EXISTS idx_equipment_burn ON items_equipment(burn_active, location);",
    )?;
    Ok(())
}

fn rebuild_character_artifacts_if_legacy(conn: &Connection) -> Result<(), DbError> {
    if table_ddl(conn, "character_artifacts")?.contains("'Jia'") {
        return Ok(());
    }
    conn.execute_batch(
        "CREATE TABLE character_artifacts_v4 (
            item_id INTEGER PRIMARY KEY,
            owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
            artifact_id TEXT NOT NULL,
            grade TEXT NOT NULL CHECK(grade IN ('Wu', 'Ding', 'Bing', 'Yi', 'Jia', 'D', 'C', 'B', 'A', 'S')),
            charges INTEGER NOT NULL DEFAULT 0 CHECK(charges >= 0),
            max_charges INTEGER NOT NULL DEFAULT 30,
            equipped_slot INTEGER CHECK(equipped_slot IS NULL OR (equipped_slot >= 0 AND equipped_slot < 10)),
            locked_for_listing INTEGER NOT NULL DEFAULT 0 CHECK(locked_for_listing IN (0, 1)),
            consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0, 1)),
            tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
            version INTEGER NOT NULL DEFAULT 1,
            updated_at INTEGER NOT NULL
        );
        INSERT INTO character_artifacts_v4
        SELECT item_id, owner_char_id, artifact_id,
            CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END,
            charges, max_charges, equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
        FROM character_artifacts;
        DROP TABLE character_artifacts;
        ALTER TABLE character_artifacts_v4 RENAME TO character_artifacts;
        CREATE INDEX IF NOT EXISTS idx_artifacts_owner ON character_artifacts(owner_char_id);",
    )?;
    Ok(())
}

fn rebuild_character_pets_if_legacy(conn: &Connection) -> Result<(), DbError> {
    if table_ddl(conn, "character_pets")?.contains("'Jia'") {
        return Ok(());
    }
    let has_v3_pet_cols = column_exists(conn, "character_pets", "skills_json")?;
    if has_v3_pet_cols {
        conn.execute_batch(
            "CREATE TABLE character_pets_v4 (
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
            INSERT INTO character_pets_v4
            SELECT pet_id, owner_char_id, archetype_id, name, role,
                CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END,
                aptitude, traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at,
                skills_json, rating_score, generation, lineage_json, burn_active, burn_war_epoch, destroyed_epoch
            FROM character_pets;
            DROP TABLE character_pets;
            ALTER TABLE character_pets_v4 RENAME TO character_pets;
            CREATE INDEX IF NOT EXISTS idx_pets_owner ON character_pets(owner_char_id);
            CREATE INDEX IF NOT EXISTS idx_pets_burn_active ON character_pets(burn_active, destroyed_epoch);",
        )?;
    } else {
        conn.execute_batch(
            "CREATE TABLE character_pets_v4 (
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
                updated_at INTEGER NOT NULL
            );
            INSERT INTO character_pets_v4
            SELECT pet_id, owner_char_id, archetype_id, name, role,
                CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END,
                aptitude, traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at
            FROM character_pets;
            DROP TABLE character_pets;
            ALTER TABLE character_pets_v4 RENAME TO character_pets;
            CREATE INDEX IF NOT EXISTS idx_pets_owner ON character_pets(owner_char_id);",
        )?;
    }
    Ok(())
}

fn rebuild_market_listings_if_legacy(conn: &Connection) -> Result<(), DbError> {
    if table_ddl(conn, "market_listings")?.contains("'Bing'") {
        return Ok(());
    }
    conn.execute_batch(
        "CREATE TABLE market_listings_v4 (
            listing_id INTEGER PRIMARY KEY AUTOINCREMENT,
            seller_char_id INTEGER NOT NULL REFERENCES characters(char_id),
            item_type TEXT NOT NULL CHECK(item_type IN ('equipment', 'artifact', 'pet', 'stack', 'jade')),
            item_ref_id INTEGER NOT NULL,
            item_payload_json TEXT NOT NULL,
            grade TEXT NOT NULL CHECK(grade IN ('Bing', 'Yi', 'Jia', 'B', 'A', 'S')),
            price_silver INTEGER NOT NULL CHECK(price_silver > 0),
            status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active', 'sold', 'cancelled', 'destroyed')),
            buyer_char_id INTEGER REFERENCES characters(char_id),
            version INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL,
            settled_at INTEGER
        );
        INSERT INTO market_listings_v4
        SELECT listing_id, seller_char_id, item_type, item_ref_id, item_payload_json,
            CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' ELSE grade END,
            price_silver, status, buyer_char_id, version, created_at, settled_at
        FROM market_listings;
        DROP TABLE market_listings;
        ALTER TABLE market_listings_v4 RENAME TO market_listings;
        CREATE INDEX IF NOT EXISTS idx_market_status_grade ON market_listings(status, grade);",
    )?;
    Ok(())
}

fn normalize_five_tier_rows(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        "UPDATE items_equipment
         SET grade = CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END
         WHERE grade IN ('S', 'A', 'B', 'C', 'D');
         UPDATE items_equipment
         SET appearance_id = CASE slot
             WHEN 'weapon' THEN 'app_weapon_qingfeng_sword'
             WHEN 'helmet' THEN 'app_helmet_qingyun_crown'
             WHEN 'armor' THEN 'app_armor_qingyun_robe'
             WHEN 'necklace' THEN 'app_neck_qingyun_ribbon'
             WHEN 'belt' THEN 'app_belt_qingyun_sash'
             WHEN 'boots' THEN 'app_boots_qingyun_cloud'
             ELSE 'app_armor_qingyun_robe'
         END
         WHERE appearance_id = '' OR appearance_id IS NULL;
         UPDATE items_equipment
         SET tradable = CASE
             WHEN identified = 1 AND burn_active = 0 AND grade IN ('Bing', 'Yi', 'Jia') THEN 1
             ELSE 0
         END;
         UPDATE character_artifacts
         SET grade = CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END,
             tradable = CASE WHEN grade IN ('S', 'A', 'B', 'Jia', 'Yi', 'Bing') THEN 1 ELSE 0 END;
         UPDATE character_pets
         SET grade = CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade END,
             tradable = CASE WHEN grade IN ('S', 'A', 'B', 'Jia', 'Yi', 'Bing') THEN 1 ELSE 0 END;
         UPDATE market_listings
         SET grade = CASE grade WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' ELSE grade END
         WHERE grade IN ('S', 'A', 'B');
         UPDATE OR IGNORE inventory_stacks
         SET grade_or_level = CASE grade_or_level WHEN 'S' THEN 'Jia' WHEN 'A' THEN 'Yi' WHEN 'B' THEN 'Bing' WHEN 'C' THEN 'Ding' WHEN 'D' THEN 'Wu' ELSE grade_or_level END,
             tradable = CASE WHEN grade_or_level IN ('S', 'A', 'B', 'Jia', 'Yi', 'Bing') THEN 1 ELSE tradable END
         WHERE item_kind IN ('enlightenment_stone', 'medicine')
           AND grade_or_level IN ('S', 'A', 'B', 'C', 'D');",
    )?;
    Ok(())
}
