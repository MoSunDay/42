//! Lossless migration, idempotency, per-character asset conservation reconciliation, and
//! `PRAGMA integrity_check` tests for Turso Schema v7 (`XianItem` unified inventory system).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use game_server::db::migrate_v7::{
    apply_migration_v7, reconcile_v7_inventory_conservation, verify_turso_integrity_check,
};
use game_server::db::{
    migrate_v4, migrate_v5, migrate_v6, now_unix_ms, params, Database, DbJournalMode,
};

const M0001: &str = include_str!("../migrations/0001_initial_schema.sql");
const M0002: &str = include_str!("../migrations/0002_party_formation.sql");
const M0003: &str = include_str!("../migrations/0003_tiangan_grades_and_pets.sql");

fn temp_db_path(label: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(1);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xianitem_v7_mig_{}_{}_{}", std::process::id(), label, id));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir.join("legacy_v6.sqlite")
}

/// Build an authentic pre-v7 (v1..v6) Turso database seeded with two characters holding all 9
/// legacy storage types (5 bare character columns, gems, enlightenment stones, medicines including
/// legacy `_c` aliases, crafting materials, pet books, equipment with/without appearance_id, and
/// artifacts across equipped/bag/market_listing/consumed states).
fn seed_legacy_pre_v7_database(path: &PathBuf) -> (i64, i64) {
    let conn = Database::open_raw_unmigrated(path).expect("open raw unmigrated");
    let now = now_unix_ms();
    conn.execute_batch(M0001).unwrap();
    conn.execute("INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)", [now]).unwrap();
    conn.execute_batch(M0002).unwrap();
    conn.execute("INSERT INTO schema_migrations (version, applied_at) VALUES (2, ?1)", [now]).unwrap();
    migrate_v4::ensure_five_tier_check_constraints(&conn).unwrap();
    conn.execute_batch(M0003).unwrap();
    conn.execute("INSERT INTO schema_migrations (version, applied_at) VALUES (3, ?1)", [now]).unwrap();
    migrate_v4::apply_migration_v4(&conn).unwrap();
    migrate_v5::apply_migration_v5(&conn).unwrap();
    migrate_v6::apply_migration_v6(&conn).unwrap();

    // Character 1: rich veteran holding all 9 legacy storage locations
    conn.execute("INSERT INTO accounts (username, password_hash, created_at) VALUES ('vet1', 'h1', ?1)", [now]).unwrap();
    let acc1 = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO characters (
            account_id, name, class_id, silver, salvage_dust, spirit_anchor_jades,
            burn_renewal_elixirs, wash_pills, pet_upgrade_pills, created_at
         ) VALUES (?1, '青云老祖', 'tianjian', 500000, 1280, 7, 4, 15, 6, ?2)",
        params![acc1, now],
    )
    .unwrap();
    let cid1 = conn.last_insert_rowid();

    // Character 2: alt holding legacy aliases and distinct stacks
    conn.execute("INSERT INTO accounts (username, password_hash, created_at) VALUES ('alt2', 'h2', ?1)", [now]).unwrap();
    let acc2 = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO characters (
            account_id, name, class_id, silver, salvage_dust, spirit_anchor_jades,
            burn_renewal_elixirs, wash_pills, pet_upgrade_pills, created_at
         ) VALUES (?1, '济世丹仙', 'jishi', 80000, 50, 0, 2, 5, 1, ?2)",
        params![acc2, now],
    )
    .unwrap();
    let cid2 = conn.last_insert_rowid();

    // Legacy `inventory_stacks`: gems, enlightenment stones (including legacy 'C'/'A' grade), medicines (including legacy `_c` alias!)
    let legacy_stacks = [
        (cid1, "gem", "chiyang", "1", 12, 0),
        (cid1, "gem", "liufeng", "7", 3, 1),
        (cid1, "enlightenment_stone", "yanyang", "C", 5, 0),
        (cid1, "enlightenment_stone", "yanyang", "Ding", 4, 0), // merges with 'C' into same canonical bucket!
        (cid1, "enlightenment_stone", "qinglian", "Jia", 2, 1),
        (cid1, "medicine", "med_heal_c", "C", 9, 0),
        (cid1, "medicine", "med_revive_taichu_jia", "Jia", 2, 1),
        (cid2, "gem", "changsheng", "5", 6, 1),
        (cid2, "medicine", "med_mp_c", "Ding", 14, 0),
    ];
    for (cid, kind, key, gl, cnt, trad) in legacy_stacks {
        conn.execute(
            "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![cid, kind, key, gl, cnt, trad],
        )
        .unwrap();
    }

    // Legacy `character_materials`
    for (cid, mid, cnt) in [
        (cid1, "mat_qingqiu_spirit_wood", 22),
        (cid1, "mat_taixu_prime_essence", 5),
        (cid2, "mat_baicao_cloud_silk", 11),
    ] {
        conn.execute(
            "INSERT INTO character_materials (owner_char_id, material_id, count, updated_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![cid, mid, cnt, now],
        )
        .unwrap();
    }

    // Legacy `character_pet_books`
    for (cid, skill_id, cnt) in [
        (cid1, "p_phys_crit_low", 3),
        (cid1, "p_revive_lotus_low", 2),
        (cid2, "p_swift_low", 4),
    ] {
        conn.execute(
            "INSERT INTO character_pet_books (char_id, skill_id, count) VALUES (?1, ?2, ?3)",
            params![cid, skill_id, cnt],
        )
        .unwrap();
    }

    // Legacy `items_equipment` (explicit appearance_id + empty appearance_id fallback)
    conn.execute(
        "INSERT INTO items_equipment (
            item_id, owner_char_id, slot, name, grade, appearance_id, identified,
            primary_value, secondary_value, affixes_json, gem_kind, gem_level,
            potential_active, activated_war_epoch, extension_charges,
            enlightenment_json, tradable, location, version, updated_at
         ) VALUES (90001, ?1, 'weapon', '破军重剑', 'Yi', 'app_weapon_pojun_greatsword', 1,
                   220, 80, '[]', NULL, 0, 0, NULL, 0, NULL, 1, 'equipped', 1, ?2)",
        params![cid1, now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO items_equipment (
            item_id, owner_char_id, slot, name, grade, appearance_id, identified,
            primary_value, secondary_value, affixes_json, gem_kind, gem_level,
            potential_active, activated_war_epoch, extension_charges,
            enlightenment_json, tradable, location, version, updated_at
         ) VALUES (90002, ?1, 'armor', '旧版道袍', 'Ding', '', 1,
                   110, 40, '[]', NULL, 0, 0, NULL, 0, NULL, 0, 'bag', 1, ?2)",
        params![cid2, now],
    )
    .unwrap();

    // Legacy `character_artifacts` across all 4 lifecycle states
    let arts = [
        (91001, cid1, "art_chengfeng_seal", Some(0i64), 0i64, 0i64),
        (91002, cid1, "art_hanyu_pendant", None, 0, 0),
        (91003, cid1, "art_liangyi_mirror", None, 1, 0),
        (91004, cid2, "art_taixu_bell", None, 0, 1), // legacy alias -> art_xuanhuang_bell
    ];
    for (aid, cid, art_key, eq_slot, locked, consumed) in arts {
        conn.execute(
            "INSERT INTO character_artifacts (
                item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
             ) VALUES (?1, ?2, ?3, 'Bing', 5, 10, ?4, ?5, ?6, 1, 1, ?7)",
            params![aid, cid, art_key, eq_slot, locked, consumed, now],
        )
        .unwrap();
    }

    (cid1, cid2)
}

#[test]
fn turso_v7_migration_lossless_conservation_and_repeated_idempotency() {
    let path = temp_db_path("lossless_idempotent");
    let (cid1, cid2) = seed_legacy_pre_v7_database(&path);

    // 1. Open through Database::open_with_mode (runs v7 migration automatically)
    let db = Database::open_with_mode(&path, DbJournalMode::Mvcc).expect("migrate v6 -> v7 on Turso MVCC");

    let (rep, ledger_count_after_first) = db
        .with_conn(|conn| {
            let rep = reconcile_v7_inventory_conservation(conn)?;
            let lcnt: i64 = conn.query_row("SELECT COUNT(1) FROM item_ledger_logs", [], |r| r.get(0))?;

            // Spot-check exact canonical conversions & merged alias totals for cid1 & cid2
            let get_stack = |cid: i64, def_id: &str, bound: i64| -> i64 {
                conn.query_row(
                    "SELECT count FROM character_inventory_stacks
                     WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2 AND bound = ?3",
                    params![cid, def_id, bound],
                    |r| r.get(0),
                )
                .unwrap_or(0)
            };
            assert_eq!(get_stack(cid1, "mat_salvage_dust", 1), 1280);
            assert_eq!(get_stack(cid1, "treasure_taixu_spirit_anchor_jade", 0), 7);
            assert_eq!(get_stack(cid1, "elixir_burn_renewal", 0), 4);
            assert_eq!(get_stack(cid1, "elixir_pet_wash", 0), 15);
            assert_eq!(get_stack(cid1, "elixir_pet_upgrade", 0), 6);
            assert_eq!(get_stack(cid1, "gem_chiyang_lv01", 1), 12);
            assert_eq!(get_stack(cid1, "gem_liufeng_lv07", 0), 3);
            assert_eq!(get_stack(cid1, "stone_enlighten_yanyang_ding", 1), 9); // 5 ('C') + 4 ('Ding') merged!
            assert_eq!(get_stack(cid1, "stone_enlighten_qinglian_jia", 0), 2);
            assert_eq!(get_stack(cid1, "med_heal_qingyuan_ding", 1), 9);
            assert_eq!(get_stack(cid1, "med_revive_taichu_jia", 0), 2);
            assert_eq!(get_stack(cid1, "mat_qingqiu_spirit_wood", 0), 22);
            assert_eq!(get_stack(cid1, "mat_taixu_prime_essence", 0), 5);
            assert_eq!(get_stack(cid1, "book_pet_p_phys_crit_low", 0), 3);
            assert_eq!(get_stack(cid1, "book_pet_p_revive_lotus_low", 0), 2);

            assert_eq!(get_stack(cid2, "mat_salvage_dust", 1), 50);
            assert_eq!(get_stack(cid2, "elixir_burn_renewal", 0), 2);
            assert_eq!(get_stack(cid2, "elixir_pet_wash", 0), 5);
            assert_eq!(get_stack(cid2, "elixir_pet_upgrade", 0), 1);
            assert_eq!(get_stack(cid2, "gem_changsheng_lv05", 0), 6);
            assert_eq!(get_stack(cid2, "med_mp_ningqi_ding", 1), 14);
            assert_eq!(get_stack(cid2, "mat_baicao_cloud_silk", 0), 11);
            assert_eq!(get_stack(cid2, "book_pet_p_swift_low", 0), 4);

            // Check instance table `item_def_id` & `container` backfill
            let eq1_def: String = conn.query_row("SELECT item_def_id FROM items_equipment WHERE item_id = 90001", [], |r| r.get(0))?;
            let eq2_def: String = conn.query_row("SELECT item_def_id FROM items_equipment WHERE item_id = 90002", [], |r| r.get(0))?;
            assert_eq!(eq1_def, "eq_weapon_pojun_greatsword");
            assert_eq!(eq2_def, "eq_armor_qingyun_robe");

            for (aid, exp_def, exp_cont) in [
                (91001i64, "art_chengfeng_seal", "equipped"),
                (91002, "art_hanyu_pendant", "bag"),
                (91003, "art_liangyi_mirror", "market_listing"),
                (91004, "art_xuanhuang_bell", "consumed"),
            ] {
                let (d, c): (String, String) = conn.query_row(
                    "SELECT item_def_id, container FROM character_artifacts WHERE item_id = ?1",
                    [aid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                assert_eq!(d, exp_def);
                assert_eq!(c, exp_cont);
            }
            Ok((rep, lcnt))
        })
        .expect("reconcile v7");

    assert_eq!(rep.characters_checked, 2);
    assert_eq!(rep.stack_buckets_verified, 23);
    assert_eq!(rep.equipment_rows_backfilled, 2);
    assert_eq!(rep.artifact_rows_backfilled, 4);
    assert!(rep.integrity_ok);
    assert_eq!(ledger_count_after_first, 23);

    // 2. Repeated migration idempotency: invoke `apply_migration_v7` directly + reopen DB twice
    db.with_conn(|conn| {
        apply_migration_v7(conn)?;
        apply_migration_v7(conn)?;
        verify_turso_integrity_check(conn)?;
        Ok(())
    })
    .expect("repeated direct apply_migration_v7 must be strictly idempotent");
    drop(db);

    for _ in 0..2 {
        let reopened = Database::open_with_mode(&path, DbJournalMode::Mvcc).expect("reopen migrated DB");
        reopened
            .with_conn(|conn| {
                let rep2 = reconcile_v7_inventory_conservation(conn)?;
                assert_eq!(rep2, rep, "reopened DB totals must remain 100% invariant");
                let lcnt: i64 = conn.query_row("SELECT COUNT(1) FROM item_ledger_logs", [], |r| r.get(0))?;
                assert_eq!(lcnt, ledger_count_after_first, "idempotent re-run must not duplicate ledger logs");
                Ok(())
            })
            .expect("reconcile reopened");
    }

    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
