//! Automated verification for SQLite Schema v4 (`appearance_id`, `identified`, `burn_*`,
//! `character_materials`, `burn_renewal_elixirs`) and lossless migration of legacy four-tier
//! (`S/A/B/C`) SQLite databases into the XianEquip five-tier (`Jia/Yi/Bing/Ding/Wu`) schema.

use std::path::PathBuf;

use game_server::db::{Database, EquipmentRow};
use shared_proto::GameErrorCode;

fn temp_db_path(label: &str) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "xianmeng_v4_mig_{label}_{}_{ts}.sqlite",
        std::process::id()
    ))
}

fn cleanup_sqlite_files(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
}

/// Build an authentic legacy v1/v2 SQLite database with the OLD `CHECK(grade IN ('C','B','A','S'))`
/// and `CHECK(grade IN ('A','S'))` constraints and ZERO v3/v4 columns.
fn seed_legacy_four_tier_db(path: &PathBuf) {
    let conn = Database::open_raw_unmigrated(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
         INSERT INTO schema_migrations VALUES (1, 1000), (2, 1001);

         CREATE TABLE accounts (
             account_id INTEGER PRIMARY KEY AUTOINCREMENT,
             username TEXT NOT NULL UNIQUE,
             password_hash TEXT NOT NULL,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE characters (
             char_id INTEGER PRIMARY KEY AUTOINCREMENT,
             account_id INTEGER NOT NULL UNIQUE REFERENCES accounts(account_id),
             name TEXT NOT NULL UNIQUE,
             class_id TEXT NOT NULL,
             talents_json TEXT NOT NULL DEFAULT '[]',
             map_id TEXT NOT NULL DEFAULT 'M01',
             pos_x INTEGER NOT NULL DEFAULT 10,
             pos_y INTEGER NOT NULL DEFAULT 10,
             silver INTEGER NOT NULL DEFAULT 100000 CHECK(silver >= 0),
             salvage_dust INTEGER NOT NULL DEFAULT 0 CHECK(salvage_dust >= 0),
             spirit_anchor_jades INTEGER NOT NULL DEFAULT 0 CHECK(spirit_anchor_jades >= 0),
             wash_pills INTEGER NOT NULL DEFAULT 5 CHECK(wash_pills >= 0),
             guild_id INTEGER,
             version INTEGER NOT NULL DEFAULT 1,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE items_equipment (
             item_id INTEGER PRIMARY KEY,
             owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
             slot TEXT NOT NULL,
             name TEXT NOT NULL,
             grade TEXT NOT NULL CHECK(grade IN ('C', 'B', 'A', 'S')),
             primary_value INTEGER NOT NULL,
             secondary_value INTEGER NOT NULL,
             affixes_json TEXT NOT NULL DEFAULT '[]',
             gem_kind TEXT,
             gem_level INTEGER NOT NULL DEFAULT 0,
             potential_active INTEGER NOT NULL DEFAULT 0,
             activated_war_epoch INTEGER,
             extension_charges INTEGER NOT NULL DEFAULT 0,
             enlightenment_json TEXT,
             tradable INTEGER NOT NULL DEFAULT 0,
             location TEXT NOT NULL DEFAULT 'bag',
             destroyed_epoch INTEGER,
             version INTEGER NOT NULL DEFAULT 1,
             updated_at INTEGER NOT NULL
         );
         CREATE TABLE inventory_stacks (
             owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
             item_kind TEXT NOT NULL CHECK(item_kind IN ('gem', 'enlightenment_stone', 'medicine')),
             item_key TEXT NOT NULL,
             grade_or_level TEXT NOT NULL,
             count INTEGER NOT NULL DEFAULT 0 CHECK(count >= 0),
             tradable INTEGER NOT NULL DEFAULT 0 CHECK(tradable IN (0, 1)),
             PRIMARY KEY (owner_char_id, item_kind, item_key, grade_or_level)
         );
         CREATE TABLE character_artifacts (
             item_id INTEGER PRIMARY KEY,
             owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
             artifact_id TEXT NOT NULL,
             grade TEXT NOT NULL CHECK(grade IN ('C', 'B', 'A', 'S')),
             charges INTEGER NOT NULL DEFAULT 0,
             max_charges INTEGER NOT NULL DEFAULT 30,
             equipped_slot INTEGER,
             locked_for_listing INTEGER NOT NULL DEFAULT 0,
             consumed INTEGER NOT NULL DEFAULT 0,
             tradable INTEGER NOT NULL DEFAULT 0,
             version INTEGER NOT NULL DEFAULT 1,
             updated_at INTEGER NOT NULL
         );
         CREATE TABLE character_pets (
             pet_id INTEGER PRIMARY KEY,
             owner_char_id INTEGER NOT NULL REFERENCES characters(char_id),
             archetype_id TEXT NOT NULL,
             name TEXT NOT NULL,
             role TEXT NOT NULL,
             grade TEXT NOT NULL CHECK(grade IN ('C', 'B', 'A', 'S')),
             aptitude INTEGER NOT NULL,
             traits_json TEXT NOT NULL DEFAULT '[]',
             loadout_slot INTEGER,
             locked_for_listing INTEGER NOT NULL DEFAULT 0,
             tradable INTEGER NOT NULL DEFAULT 0,
             version INTEGER NOT NULL DEFAULT 1,
             updated_at INTEGER NOT NULL
         );
         CREATE TABLE market_listings (
             listing_id INTEGER PRIMARY KEY AUTOINCREMENT,
             seller_char_id INTEGER NOT NULL REFERENCES characters(char_id),
             item_type TEXT NOT NULL,
             item_ref_id INTEGER NOT NULL,
             item_payload_json TEXT NOT NULL,
             grade TEXT NOT NULL CHECK(grade IN ('A', 'S')),
             price_silver INTEGER NOT NULL,
             status TEXT NOT NULL DEFAULT 'active',
             buyer_char_id INTEGER REFERENCES characters(char_id),
             version INTEGER NOT NULL DEFAULT 1,
             created_at INTEGER NOT NULL,
             settled_at INTEGER
         );

         INSERT INTO accounts (account_id, username, password_hash, created_at) VALUES (1, 'legacy_hero', 'hash', 1000);
         INSERT INTO characters (char_id, account_id, name, class_id, created_at) VALUES (1, 1, '古道剑修', 'tianjian', 1000);

         INSERT INTO items_equipment (item_id, owner_char_id, slot, name, grade, primary_value, secondary_value, tradable, location, updated_at) VALUES
             (101, 1, 'weapon',   '旧甲剑', 'S', 460, 410, 1, 'equipped', 1000),
             (102, 1, 'armor',    '旧乙袍', 'A', 350, 300, 1, 'equipped', 1000),
             (103, 1, 'helmet',   '旧丙冠', 'B', 220, 180, 0, 'bag',      1000),
             (104, 1, 'boots',    '旧丁履', 'C', 140, 120, 0, 'bag',      1000),
             (105, 1, 'belt',     '旧丙带', 'B', 190, 150, 0, 'bag',      1000),
             (106, 1, 'necklace', '旧乙佩', 'A', 260, 220, 1, 'bag',      1000);

         INSERT INTO character_artifacts (item_id, owner_char_id, artifact_id, grade, charges, tradable, updated_at) VALUES
             (201, 1, 'art_taixu_bell', 'S', 20, 1, 1000),
             (202, 1, 'art_taixu_bell', 'B', 15, 0, 1000);

         INSERT INTO character_pets (pet_id, owner_char_id, archetype_id, name, role, grade, aptitude, tradable, updated_at) VALUES
             (301, 1, 'pet_qingluan_finch', '青鸾', 'speed', 'A', 95, 1, 1000),
             (302, 1, 'pet_qingluan_finch', '幼鸾', 'speed', 'C', 60, 0, 1000);

         INSERT INTO market_listings (seller_char_id, item_type, item_ref_id, item_payload_json, grade, price_silver, status, created_at) VALUES
             (1, 'equipment', 106, '{}', 'A', 50000, 'active', 1000);

         INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable) VALUES
             (1, 'enlightenment_stone', 'yanyang', 'S', 4, 1),
             (1, 'medicine', 'med_huiyuan', 'B', 10, 0);",
    )
    .unwrap();
}

#[test]
fn legacy_four_tier_sqlite_migrates_losslessly_to_five_tier_schema() {
    let db_path = temp_db_path("legacy_upgrade");
    seed_legacy_four_tier_db(&db_path);

    // Open twice to verify both migration and strict idempotency
    let db = Database::open(&db_path).expect("v4 migration must succeed on legacy S/A/B/C DB");
    drop(db);
    let db = Database::open(&db_path).expect("re-opening migrated DB must be idempotent");

    let versions: Vec<i64> = db
        .with_conn(|c| {
            let mut st = c.prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
            let rows = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(versions, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);

    // Verify v6 widened `character_pets.loadout_slot` to allow carried slot 19 (20th pet) while rejecting 20
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE character_pets SET loadout_slot = 19 WHERE pet_id = 301", [])?;
        Ok(())
    })
    .expect("v6 migration must allow loadout_slot = 19");
    let slot_20_err = db.with_immediate_tx(|tx| {
        tx.execute("UPDATE character_pets SET loadout_slot = 20 WHERE pet_id = 302", [])?;
        Ok(())
    });
    assert!(slot_20_err.is_err(), "v6 CHECK constraint must still reject loadout_slot = 20");
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE character_pets SET loadout_slot = NULL WHERE pet_id = 301", [])?;
        Ok(())
    })
    .unwrap();

    // Verify all 6 legacy equipment rows mapped S->Jia, A->Yi, B->Bing, C->Ding + backfilled appearance_id
    let expected = [
        (101, "Jia", "app_weapon_qingfeng_sword", true),
        (102, "Yi", "app_armor_qingyun_robe", true),
        (103, "Bing", "app_helmet_qingyun_crown", true),
        (104, "Ding", "app_boots_qingyun_cloud", false),
        (105, "Bing", "app_belt_qingyun_sash", true),
        (106, "Yi", "app_neck_qingyun_ribbon", true),
    ];
    for (id, want_grade, want_app, want_tradable) in expected {
        let eq = db.get_equipment(id).unwrap().expect("migrated equip exists");
        assert_eq!(eq.grade, want_grade, "equip {id} grade mismatch");
        assert_eq!(eq.appearance_id, want_app, "equip {id} appearance mismatch");
        assert_eq!(eq.tradable, want_tradable, "equip {id} tradable mismatch");
        assert!(eq.identified);
        assert!(!eq.burn_active);
    }

    // Legacy Grade B -> Bing equipment can now be listed on market (proving legacy CHECK('A','S') was rebuilt!)
    let listing_id = db
        .tx_list_equipment_on_market(1, 103, 25_000)
        .expect("migrated Grade Bing (丙) helmet must now be tradable on market");
    assert!(listing_id > 0);

    // Legacy Grade C -> Ding equipment remains non-tradable!
    let err = db.tx_list_equipment_on_market(1, 104, 10_000).unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::GradeBelowATradeForbidden);

    // Verify artifacts, pets, market_listings, inventory_stacks migrated losslessly
    let art_grades: Vec<(i64, String, i64)> = db
        .with_conn(|c| {
            let mut st = c.prepare("SELECT item_id, grade, tradable FROM character_artifacts ORDER BY item_id")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(art_grades, vec![(201, "Jia".into(), 1), (202, "Bing".into(), 1)]);

    let pet_grades: Vec<(i64, String, i64)> = db
        .with_conn(|c| {
            let mut st = c.prepare("SELECT pet_id, grade, tradable FROM character_pets ORDER BY pet_id")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(pet_grades, vec![(301, "Yi".into(), 1), (302, "Ding".into(), 0)]);

    let old_listing_grade: String = db
        .with_conn(|c| Ok(c.query_row("SELECT grade FROM market_listings WHERE listing_id = 1", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(old_listing_grade, "Yi");

    let stack_grades: Vec<(String, String)> = db
        .with_conn(|c| {
            let mut st = c.prepare("SELECT item_kind, grade_or_level FROM inventory_stacks ORDER BY item_kind")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(
        stack_grades,
        vec![
            ("enlightenment_stone".into(), "Jia".into()),
            ("medicine".into(), "Bing".into()),
        ]
    );

    cleanup_sqlite_files(&db_path);
}

#[test]
fn unidentified_blank_burn_state_materials_and_elixirs_roundtrip() {
    let db_path = temp_db_path("v4_roundtrip");
    let cid = {
        let db = Database::open(&db_path).unwrap();
        let (_, cid) = db
            .tx_create_account_and_character("forger", "hf", "百炼宗师", "tianjian", 100_000)
            .unwrap();

        assert_eq!(db.tx_grant_crafting_material(cid, "mat_jianzhong_star_steel", 6).unwrap(), 6);
        assert_eq!(db.tx_grant_crafting_material(cid, "mat_baicao_cloud_silk", 4).unwrap(), 4);
        assert_eq!(db.tx_grant_burn_renewal_elixirs(cid, 3).unwrap(), 3);

        // Insert unidentified crafted blank (cannot be traded until identified!)
        db.tx_insert_equipment(&EquipmentRow {
            item_id: 5001,
            owner_char_id: cid,
            slot: "armor".into(),
            name: "未鉴定·赤焰朱雀战袍坯".into(),
            grade: "Wu".into(),
            appearance_id: "app_armor_chiyan_raiment".into(),
            identified: false,
            primary_value: 0,
            secondary_value: 0,
            affixes_json: "[]".into(),
            gem_kind: None,
            gem_level: 0,
            potential_active: false,
            activated_war_epoch: None,
            extension_charges: 0,
            burn_active: false,
            burn_war_epoch: None,
            burn_renewal_charges: 0,
            burn_withered_epoch: None,
            enlightenment_json: None,
            tradable: false,
            location: "bag".into(),
            destroyed_epoch: None,
            version: 1,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .unwrap();

        // Insert burning Jia weapon (also blocked from market while burning!)
        db.tx_insert_equipment(&EquipmentRow {
            item_id: 5002,
            owner_char_id: cid,
            slot: "weapon".into(),
            name: "赤焰龙胆长枪".into(),
            grade: "Jia".into(),
            appearance_id: "app_weapon_chiyan_spear".into(),
            identified: true,
            primary_value: 460,
            secondary_value: 410,
            affixes_json: "[]".into(),
            gem_kind: None,
            gem_level: 0,
            potential_active: false,
            activated_war_epoch: None,
            extension_charges: 0,
            burn_active: true,
            burn_war_epoch: Some(7),
            burn_renewal_charges: 1,
            burn_withered_epoch: None,
            enlightenment_json: None,
            tradable: true,
            location: "bag".into(),
            destroyed_epoch: None,
            version: 1,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .unwrap();

        assert_eq!(
            db.tx_list_equipment_on_market(cid, 5001, 10_000).unwrap_err().error_code(),
            GameErrorCode::ItemLockedInTrade
        );
        assert_eq!(
            db.tx_list_equipment_on_market(cid, 5002, 50_000).unwrap_err().error_code(),
            GameErrorCode::ItemLockedInTrade
        );
        cid
    };

    // Re-open from disk and assert 100% lossless round-trip
    let db = Database::open(&db_path).unwrap();
    let blank = db.get_equipment(5001).unwrap().unwrap();
    assert_eq!(blank.appearance_id, "app_armor_chiyan_raiment");
    assert!(!blank.identified);
    assert!(!blank.burn_active);

    let burning = db.get_equipment(5002).unwrap().unwrap();
    assert_eq!(burning.appearance_id, "app_weapon_chiyan_spear");
    assert!(burning.identified);
    assert!(burning.burn_active);
    assert_eq!(burning.burn_war_epoch, Some(7));
    assert_eq!(burning.burn_renewal_charges, 1);

    assert_eq!(
        db.get_materials_for_char(cid).unwrap(),
        vec![
            ("mat_baicao_cloud_silk".into(), 4),
            ("mat_jianzhong_star_steel".into(), 6),
        ]
    );
    assert_eq!(db.get_character(cid).unwrap().unwrap().burn_renewal_elixirs, 3);

    cleanup_sqlite_files(&db_path);
}
