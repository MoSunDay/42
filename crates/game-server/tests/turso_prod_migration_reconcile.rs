//! Isolated Production Archive Hot-Backup -> Turso + Schema v7 Zero-Diff Reconciliation Test.
//!
//! Safety guarantee: NEVER opens or mutates `data/xianmeng.sqlite` or `backups/*` directly.
//! Operates strictly on an isolated temporary directory copy and cleans up on exit.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use game_server::db::migrate_v7::{
    reconcile_v7_inventory_conservation, verify_turso_integrity_check,
};
use game_server::db::{verify_foreign_keys_sql, Database, DbJournalMode, TursoConn};

static RUN_SEQ: AtomicU64 = AtomicU64::new(1);

fn isolated_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xianmeng_reconcile_{tag}_{}_{nanos}_{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create isolated tempdir");
    dir
}

fn copy_sqlite_bundle_readonly(src: &Path, dst_dir: &Path, name: &str) -> PathBuf {
    let dst = dst_dir.join(name);
    std::fs::copy(src, &dst).expect("copy source sqlite archive read-only");
    for suffix in ["-wal", "-shm"] {
        let s = PathBuf::from(format!("{}{suffix}", src.display()));
        if s.exists() {
            std::fs::copy(&s, PathBuf::from(format!("{}{suffix}", dst.display()))).expect("copy companion");
        }
    }
    dst
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CharAssetAudit {
    silver: i64,
    equipment_cnt: i64,
    artifact_cnt: i64,
    artifact_charges: i64,
    pet_cnt: i64,
    legacy_gems: i64,
    legacy_enlighten: i64,
    legacy_meds: i64,
    legacy_mats: i64,
    legacy_pet_books: i64,
    salvage_dust: i64,
    spirit_anchor_jades: i64,
    burn_renewal_elixirs: i64,
    wash_pills: i64,
    pet_upgrade_pills: i64,
}

impl CharAssetAudit {
    fn total_stack_units(&self) -> i64 {
        self.legacy_gems + self.legacy_enlighten + self.legacy_meds + self.legacy_mats
            + self.legacy_pet_books + self.salvage_dust + self.spirit_anchor_jades
            + self.burn_renewal_elixirs + self.wash_pills + self.pet_upgrade_pills
    }
}

fn table_exists(conn: &TursoConn, name: &str) -> bool {
    conn.query_row("SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |r| r.get::<_, i64>(0))
        .unwrap_or(0) > 0
}

fn col_exists(conn: &TursoConn, table: &str, col: &str) -> bool {
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({table})")) else { return false };
    let Ok(mut rows) = stmt.query([]) else { return false };
    while let Ok(Some(row)) = rows.next() {
        if row.get::<_, String>(1).ok().as_deref() == Some(col) {
            return true;
        }
    }
    false
}

fn q_i64(conn: &TursoConn, sql: &str, cid: i64) -> i64 {
    conn.query_row(sql, [cid], |r| r.get::<_, i64>(0)).unwrap_or(0)
}

fn snapshot_char_audits(conn: &TursoConn) -> BTreeMap<i64, CharAssetAudit> {
    let mut out = BTreeMap::new();
    let has_dust = col_exists(conn, "characters", "salvage_dust");
    let has_jade = col_exists(conn, "characters", "spirit_anchor_jades");
    let has_burn = col_exists(conn, "characters", "burn_renewal_elixirs");
    let has_wash = col_exists(conn, "characters", "wash_pills");
    let has_pill = col_exists(conn, "characters", "pet_upgrade_pills");

    let mut stmt = conn.prepare("SELECT char_id, silver FROM characters ORDER BY char_id").unwrap();
    let mut rows = stmt.query([]).unwrap();
    let mut cids = Vec::new();
    while let Some(r) = rows.next().unwrap() {
        cids.push((r.get::<_, i64>(0).unwrap(), r.get::<_, i64>(1).unwrap()));
    }

    for (cid, silver) in cids {
        let mut a = CharAssetAudit { silver, ..CharAssetAudit::default() };
        a.equipment_cnt = q_i64(conn, "SELECT COUNT(1) FROM items_equipment WHERE owner_char_id = ?1", cid);
        a.artifact_cnt = q_i64(conn, "SELECT COUNT(1) FROM character_artifacts WHERE owner_char_id = ?1", cid);
        a.artifact_charges = q_i64(conn, "SELECT COALESCE(SUM(charges), 0) FROM character_artifacts WHERE owner_char_id = ?1", cid);
        a.pet_cnt = q_i64(conn, "SELECT COUNT(1) FROM character_pets WHERE owner_char_id = ?1", cid);
        if table_exists(conn, "inventory_stacks") {
            a.legacy_gems = q_i64(conn, "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks WHERE owner_char_id = ?1 AND item_kind = 'gem'", cid);
            a.legacy_enlighten = q_i64(conn, "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks WHERE owner_char_id = ?1 AND item_kind = 'enlightenment_stone'", cid);
            a.legacy_meds = q_i64(conn, "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks WHERE owner_char_id = ?1 AND item_kind = 'medicine'", cid);
        }
        if table_exists(conn, "character_materials") {
            a.legacy_mats = q_i64(conn, "SELECT COALESCE(SUM(count), 0) FROM character_materials WHERE owner_char_id = ?1", cid);
        }
        if table_exists(conn, "character_pet_books") {
            a.legacy_pet_books = q_i64(conn, "SELECT COALESCE(SUM(count), 0) FROM character_pet_books WHERE char_id = ?1", cid);
        }
        if has_dust { a.salvage_dust = q_i64(conn, "SELECT COALESCE(salvage_dust, 0) FROM characters WHERE char_id = ?1", cid); }
        if has_jade { a.spirit_anchor_jades = q_i64(conn, "SELECT COALESCE(spirit_anchor_jades, 0) FROM characters WHERE char_id = ?1", cid); }
        if has_burn { a.burn_renewal_elixirs = q_i64(conn, "SELECT COALESCE(burn_renewal_elixirs, 0) FROM characters WHERE char_id = ?1", cid); }
        if has_wash { a.wash_pills = q_i64(conn, "SELECT COALESCE(wash_pills, 0) FROM characters WHERE char_id = ?1", cid); }
        if has_pill { a.pet_upgrade_pills = q_i64(conn, "SELECT COALESCE(pet_upgrade_pills, 0) FROM characters WHERE char_id = ?1", cid); }
        out.insert(cid, a);
    }
    out
}

#[test]
fn real_pre_turso_archive_isolated_copy_migration_zero_diff_reconciliation() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().to_path_buf();
    let archive_src = repo_root.join("backups/pre_turso_20261212/xianmeng.sqlite");
    assert!(archive_src.exists(), "expected authentic pre-Turso snapshot at {}", archive_src.display());

    let td = isolated_temp_dir("prod");
    let copy_path = copy_sqlite_bundle_readonly(&archive_src, &td, "isolated_prod_copy.sqlite");
    let hot_backup_path = td.join("post_migration_hot_backup.sqlite");

    // 1. Pre-migration per-character 13-category ledger snapshot on isolated copy
    let pre_audits = {
        let raw_conn = Database::open_raw_unmigrated(&copy_path).expect("open pre-migration copy");
        let audits = snapshot_char_audits(&raw_conn);
        assert!(!audits.is_empty(), "expected real characters in pre-Turso archive");
        audits
    };

    // 2. Migrate isolated copy via pure-Rust Turso (WAL -> automatic Schema v6 + v7)
    let migrated_wal = Database::open_with_mode(&copy_path, DbJournalMode::Wal).expect("migrate WAL");
    let report = migrated_wal
        .with_conn(|c| {
            verify_turso_integrity_check(c)?;
            verify_foreign_keys_sql(c)?;
            reconcile_v7_inventory_conservation(c)
        })
        .expect("reconcile v7 conservation");
    assert!(report.integrity_ok);
    assert_eq!(report.characters_checked, pre_audits.len());

    // 3. Exact 0-diff reconciliation per character across all 13 legacy categories + unified stacks
    let post_audits = migrated_wal.with_conn(|c| Ok(snapshot_char_audits(c))).unwrap();
    assert_eq!(pre_audits, post_audits, "legacy tables/columns drifted during migration");
    for (cid, pre) in &pre_audits {
        let unified_total: i64 = migrated_wal
            .with_conn(|c| Ok(q_i64(c, "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks WHERE owner_char_id = ?1", *cid)))
            .unwrap();
        assert_eq!(unified_total, pre.total_stack_units(), "char {cid} stack conservation diff != 0");
    }

    // 4. Online VACUUM INTO hot backup + verify independent reopen in MVCC mode
    let bak = migrated_wal.hot_backup_to(&hot_backup_path).expect("VACUUM INTO hot backup");
    assert!(bak.exists());
    drop(migrated_wal);

    // 5. Idempotent WAL -> MVCC cutover across 2 consecutive reopens
    for round in 1..=2 {
        let db_mvcc = Database::open_with_mode(&copy_path, DbJournalMode::Mvcc)
            .unwrap_or_else(|e| panic!("MVCC reopen round {round} failed: {e}"));
        let r2 = db_mvcc
            .with_conn(|c| {
                verify_turso_integrity_check(c)?;
                verify_foreign_keys_sql(c)?;
                reconcile_v7_inventory_conservation(c)
            })
            .expect("idempotent MVCC reconcile");
        assert_eq!(r2.total_stack_units, report.total_stack_units);
    }

    // 6. Hot backup opens cleanly in MVCC mode with identical stack conservation
    let db_bak = Database::open_with_mode(&hot_backup_path, DbJournalMode::Mvcc).expect("open backup");
    let r_bak = db_bak
        .with_conn(|c| {
            verify_turso_integrity_check(c)?;
            verify_foreign_keys_sql(c)?;
            reconcile_v7_inventory_conservation(c)
        })
        .expect("verify backup conservation");
    assert_eq!(r_bak.total_stack_units, report.total_stack_units);

    drop(db_bak);
    let _ = std::fs::remove_dir_all(&td);
}
