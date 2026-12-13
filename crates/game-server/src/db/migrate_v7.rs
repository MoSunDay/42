//! Schema v7 lossless & idempotent migration (`XianItem` Unified Inventory System):
//! - Creates `character_inventory_stacks(bag | warehouse)` and `item_ledger_logs`.
//! - Losslessly consolidates all 5 bare `characters` columns (`salvage_dust`, `spirit_anchor_jades`,
//!   `burn_renewal_elixirs`, `wash_pills`, `pet_upgrade_pills`), `inventory_stacks`,
//!   `character_materials`, and `character_pet_books` into canonical `ItemDefId` stacks.
//! - Backfills `item_def_id` on `items_equipment` and `(item_def_id, container)` on `character_artifacts`.
//! - Enforces per-character conservation reconciliation, FK audit, and `PRAGMA integrity_check`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use game_core::resolve_legacy_stack_key;
use game_data::{GameData, ItemCatalog};
use shared_proto::GameErrorCode;

use crate::db::{
    default_appearance_id_for_slot, now_unix_ms, params, verify_foreign_keys_sql, DbError,
    TursoConn as Connection,
};

const MIGRATION_0007: &str = include_str!("../../migrations/0007_unified_item_system.sql");

/// Per-run conservation summary returned by [`reconcile_v7_inventory_conservation`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationV7ReconcileReport {
    pub characters_checked: usize,
    pub stack_buckets_verified: usize,
    pub total_stack_units: i64,
    pub equipment_rows_backfilled: usize,
    pub artifact_rows_backfilled: usize,
    pub integrity_ok: bool,
}

fn internal_err(msg: impl Into<String>) -> DbError {
    DbError::rejected(GameErrorCode::InternalError, msg)
}

fn embedded_catalog() -> Result<&'static ItemCatalog, DbError> {
    static DATA: OnceLock<Result<GameData, String>> = OnceLock::new();
    match DATA.get_or_init(|| GameData::load_embedded().map_err(|e| e.to_string())) {
        Ok(gd) => Ok(&gd.items),
        Err(msg) => Err(internal_err(format!("v7 migration embedded GameData load failed: {msg}"))),
    }
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, DbError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(1)? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, DbError> {
    let cnt: i64 = conn.query_row(
        "SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |r| r.get(0),
    )?;
    Ok(cnt > 0)
}

/// Run `PRAGMA integrity_check` on Turso and reject any non-`ok` diagnostic line.
pub fn verify_turso_integrity_check(conn: &Connection) -> Result<(), DbError> {
    let mut stmt = conn.prepare("PRAGMA integrity_check")?;
    let mut rows = stmt.query([])?;
    let mut errs = Vec::new();
    while let Some(row) = rows.next()? {
        let msg: String = row.get(0)?;
        if !msg.eq_ignore_ascii_case("ok") {
            errs.push(msg);
        }
    }
    if !errs.is_empty() {
        return Err(internal_err(format!("PRAGMA integrity_check failed: {}", errs.join("; "))));
    }
    Ok(())
}

/// Apply Schema v7 idempotently on Turso with per-character conservation checks before commit.
pub fn apply_migration_v7(conn: &Connection) -> Result<(), DbError> {
    let applied_v7: i64 = conn.query_row("SELECT COUNT(1) FROM schema_migrations WHERE version = 7", [], |r| r.get(0))?;
    let schema_complete = table_exists(conn, "character_inventory_stacks")?
        && table_exists(conn, "item_ledger_logs")?
        && column_exists(conn, "items_equipment", "item_def_id")?
        && column_exists(conn, "character_artifacts", "item_def_id")?
        && column_exists(conn, "character_artifacts", "container")?
        && column_exists(conn, "market_listings", "item_def_id")?
        && column_exists(conn, "market_listings", "category")?
        && column_exists(conn, "market_listings", "sub_category")?;
    if applied_v7 > 0 && schema_complete {
        return Ok(());
    }

    let catalog = embedded_catalog()?;
    conn.execute_batch(MIGRATION_0007)?;

    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| -> Result<(), DbError> {
        ensure_instance_v7_columns(conn)?;
        let now = now_unix_ms();
        if applied_v7 == 0 {
            let expected = collect_expected_legacy_stacks(conn, catalog)?;
            import_expected_stacks(conn, &expected, now)?;
            verify_imported_stacks_conservation(conn, &expected)?;
        }
        backfill_equipment_item_def_ids(conn, catalog)?;
        backfill_artifact_item_def_ids_and_containers(conn, catalog)?;
        if applied_v7 == 0 {
            conn.execute("INSERT INTO schema_migrations (version, applied_at) VALUES (7, ?1)", [now])?;
        }
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            verify_foreign_keys_sql(conn)?;
            verify_turso_integrity_check(conn)?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

fn ensure_instance_v7_columns(conn: &Connection) -> Result<(), DbError> {
    if !column_exists(conn, "items_equipment", "item_def_id")? {
        conn.execute_batch("ALTER TABLE items_equipment ADD COLUMN item_def_id TEXT NOT NULL DEFAULT '';")?;
    }
    if !column_exists(conn, "character_artifacts", "item_def_id")? {
        conn.execute_batch("ALTER TABLE character_artifacts ADD COLUMN item_def_id TEXT NOT NULL DEFAULT '';")?;
    }
    if !column_exists(conn, "character_artifacts", "container")? {
        conn.execute_batch(
            "ALTER TABLE character_artifacts ADD COLUMN container TEXT NOT NULL DEFAULT 'bag' CHECK(container IN ('bag', 'warehouse', 'equipped', 'market_listing', 'consumed'));",
        )?;
    }
    if !column_exists(conn, "market_listings", "item_def_id")? {
        conn.execute_batch("ALTER TABLE market_listings ADD COLUMN item_def_id TEXT NOT NULL DEFAULT '';")?;
    }
    if !column_exists(conn, "market_listings", "category")? {
        conn.execute_batch("ALTER TABLE market_listings ADD COLUMN category TEXT NOT NULL DEFAULT '';")?;
    }
    if !column_exists(conn, "market_listings", "sub_category")? {
        conn.execute_batch("ALTER TABLE market_listings ADD COLUMN sub_category TEXT NOT NULL DEFAULT '';")?;
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_equipment_owner_location ON items_equipment(owner_char_id, location);
         CREATE INDEX IF NOT EXISTS idx_equipment_item_def ON items_equipment(item_def_id);
         CREATE INDEX IF NOT EXISTS idx_artifacts_owner_container ON character_artifacts(owner_char_id, container);
         CREATE INDEX IF NOT EXISTS idx_artifacts_item_def ON character_artifacts(item_def_id);
         CREATE INDEX IF NOT EXISTS idx_market_listings_cat_sub_grade ON market_listings(status, category, sub_category, grade);
         CREATE INDEX IF NOT EXISTS idx_market_listings_item_def ON market_listings(status, item_def_id);",
    )?;
    Ok(())
}

/// Aggregate expected `(owner_char_id, item_def_id, bound) -> total_count` from all 8 legacy sources.
pub fn collect_expected_legacy_stacks(
    conn: &Connection,
    catalog: &ItemCatalog,
) -> Result<BTreeMap<(i64, String, i64), i64>, DbError> {
    let mut expected: BTreeMap<(i64, String, i64), i64> = BTreeMap::new();
    let mut add = |cid: i64, def_id: &str, bound: i64, count: i64| {
        if count > 0 {
            *expected.entry((cid, def_id.to_string(), bound)).or_insert(0) += count;
        }
    };

    // Sources 1..5: bare columns on `characters`
    {
        let mut stmt = conn.prepare(
            "SELECT char_id, salvage_dust, spirit_anchor_jades, burn_renewal_elixirs, wash_pills, pet_upgrade_pills FROM characters",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let cid: i64 = r.get(0)?;
            add(cid, "mat_salvage_dust", 1, r.get(1)?);
            add(cid, "treasure_taixu_spirit_anchor_jade", 0, r.get(2)?);
            add(cid, "elixir_burn_renewal", 0, r.get(3)?);
            add(cid, "elixir_pet_wash", 0, r.get(4)?);
            add(cid, "elixir_pet_upgrade", 0, r.get(5)?);
        }
    }

    // Source 6: `inventory_stacks` (gems, enlightenment stones, medicines)
    if table_exists(conn, "inventory_stacks")? {
        let mut stmt = conn.prepare(
            "SELECT owner_char_id, item_kind, item_key, grade_or_level, count, tradable FROM inventory_stacks WHERE count > 0",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (cid, kind, key, gl, cnt, trad): (i64, String, String, String, i64, i64) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
            let def_id = resolve_legacy_stack_key(catalog, &kind, &key, &gl)
                .map_err(|e| internal_err(format!("v7 unresolvable stack ({kind}/{key}/{gl}): {e}")))?;
            add(cid, def_id.as_str(), if trad == 0 { 1 } else { 0 }, cnt);
        }
    }

    // Source 7: `character_materials`
    if table_exists(conn, "character_materials")? {
        let mut stmt = conn.prepare("SELECT owner_char_id, material_id, count FROM character_materials WHERE count > 0")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (cid, mat_id, cnt): (i64, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let def = catalog
                .for_crafting_material(&mat_id)
                .or_else(|| catalog.resolve(&mat_id))
                .ok_or_else(|| internal_err(format!("v7 unresolvable material '{mat_id}'")))?;
            add(cid, def.id.as_str(), 0, cnt);
        }
    }

    // Source 8: `character_pet_books`
    if table_exists(conn, "character_pet_books")? {
        let mut stmt = conn.prepare("SELECT char_id, skill_id, count FROM character_pet_books WHERE count > 0")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (cid, skill_id, cnt): (i64, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let def = catalog
                .for_pet_book_skill(&skill_id)
                .or_else(|| catalog.resolve(&skill_id))
                .ok_or_else(|| internal_err(format!("v7 unresolvable pet book '{skill_id}'")))?;
            add(cid, def.id.as_str(), 0, cnt);
        }
    }

    Ok(expected)
}

fn import_expected_stacks(
    conn: &Connection,
    expected: &BTreeMap<(i64, String, i64), i64>,
    now: i64,
) -> Result<(), DbError> {
    for ((cid, item_def_id, bound), &count) in expected {
        conn.execute(
            "INSERT INTO character_inventory_stacks (owner_char_id, container, item_def_id, bound, count, updated_at)
             VALUES (?1, 'bag', ?2, ?3, ?4, ?5)
             ON CONFLICT(owner_char_id, container, item_def_id, bound)
             DO UPDATE SET count = excluded.count, updated_at = excluded.updated_at",
            params![*cid, item_def_id.as_str(), *bound, count, now],
        )?;
        conn.execute(
            "INSERT INTO item_ledger_logs (
                char_id, item_def_id, item_uid, container, delta, balance_after,
                bound, reason, counterparty_char_id, detail_json, created_at
             ) VALUES (?1, ?2, NULL, 'bag', ?3, ?3, ?4, 'migration_v7_import', NULL, '{}', ?5)",
            params![*cid, item_def_id.as_str(), count, *bound, now],
        )?;
    }
    Ok(())
}

fn verify_imported_stacks_conservation(
    conn: &Connection,
    expected: &BTreeMap<(i64, String, i64), i64>,
) -> Result<(), DbError> {
    let mut actual: BTreeMap<(i64, String, i64), i64> = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT owner_char_id, item_def_id, bound, count
         FROM character_inventory_stacks WHERE container = 'bag' AND count > 0",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        actual.insert((r.get(0)?, r.get(1)?, r.get(2)?), r.get(3)?);
    }
    if actual != *expected {
        return Err(internal_err(format!(
            "v7 conservation mismatch: expected {} buckets vs actual {}",
            expected.len(),
            actual.len()
        )));
    }
    Ok(())
}

fn backfill_equipment_item_def_ids(conn: &Connection, catalog: &ItemCatalog) -> Result<usize, DbError> {
    let mut updates: Vec<(i64, String)> = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT item_id, slot, appearance_id FROM items_equipment WHERE item_def_id = ''")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (item_id, slot, app_id): (i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let lookup = if app_id.trim().is_empty() { default_appearance_id_for_slot(&slot) } else { app_id.as_str() };
            let def = catalog
                .for_equipment_appearance(lookup)
                .or_else(|| catalog.for_equipment_appearance(default_appearance_id_for_slot(&slot)))
                .ok_or_else(|| internal_err(format!("v7 unresolvable equipment ({slot}/{lookup})")))?;
            updates.push((item_id, def.id.as_str().to_string()));
        }
    }
    for (item_id, def_id) in &updates {
        conn.execute("UPDATE items_equipment SET item_def_id = ?1 WHERE item_id = ?2", params![def_id.as_str(), *item_id])?;
    }
    Ok(updates.len())
}

fn backfill_artifact_item_def_ids_and_containers(conn: &Connection, catalog: &ItemCatalog) -> Result<usize, DbError> {
    let mut updates: Vec<(i64, String, &'static str)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT item_id, artifact_id, equipped_slot, locked_for_listing, consumed
             FROM character_artifacts WHERE item_def_id = ''",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (item_id, art_id, eq_slot, locked, consumed): (i64, String, Option<i64>, i64, i64) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            let def = catalog
                .for_artifact(&art_id)
                .or_else(|| catalog.resolve(&art_id))
                .ok_or_else(|| internal_err(format!("v7 unresolvable artifact '{art_id}'")))?;
            let container = if consumed != 0 {
                "consumed"
            } else if locked != 0 {
                "market_listing"
            } else if eq_slot.is_some() {
                "equipped"
            } else {
                "bag"
            };
            updates.push((item_id, def.id.as_str().to_string(), container));
        }
    }
    for (item_id, def_id, container) in &updates {
        conn.execute(
            "UPDATE character_artifacts SET item_def_id = ?1, container = ?2 WHERE item_id = ?3",
            params![def_id.as_str(), *container, *item_id],
        )?;
    }
    Ok(updates.len())
}

/// Standalone post-migration audit comparing legacy sources against `character_inventory_stacks`,
/// instance `item_def_id` completeness, FK integrity, and `PRAGMA integrity_check`.
pub fn reconcile_v7_inventory_conservation(conn: &Connection) -> Result<MigrationV7ReconcileReport, DbError> {
    let catalog = embedded_catalog()?;
    let expected = collect_expected_legacy_stacks(conn, catalog)?;
    verify_imported_stacks_conservation(conn, &expected)?;
    let empty_eq: i64 = conn.query_row("SELECT COUNT(1) FROM items_equipment WHERE item_def_id = ''", [], |r| r.get(0))?;
    let empty_art: i64 = conn.query_row("SELECT COUNT(1) FROM character_artifacts WHERE item_def_id = ''", [], |r| r.get(0))?;
    if empty_eq != 0 || empty_art != 0 {
        return Err(internal_err(format!("v7 reconciliation empty item_def_id: eq={empty_eq}, art={empty_art}")));
    }
    let chars_cnt: i64 = conn.query_row("SELECT COUNT(1) FROM characters", [], |r| r.get(0))?;
    let eq_cnt: i64 = conn.query_row("SELECT COUNT(1) FROM items_equipment", [], |r| r.get(0))?;
    let art_cnt: i64 = conn.query_row("SELECT COUNT(1) FROM character_artifacts", [], |r| r.get(0))?;
    verify_foreign_keys_sql(conn)?;
    verify_turso_integrity_check(conn)?;
    Ok(MigrationV7ReconcileReport {
        characters_checked: chars_cnt as usize,
        stack_buckets_verified: expected.len(),
        total_stack_units: expected.values().sum(),
        equipment_rows_backfilled: eq_cnt as usize,
        artifact_rows_backfilled: art_cnt as usize,
        integrity_ok: true,
    })
}
