//! Verification suite for Turso Schema v10 XianLife migration, physical single-profession
//! constraints, vigor bounds/idempotency, commission AUTOINCREMENT in MVCC, and idempotent restart.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{params, Database, DbJournalMode};

fn unique_temp_db(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("xianlife_v10_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("xianlife.sqlite");
    (dir, db_path)
}

#[test]
fn v10_migration_enforces_single_profession_vigor_bounds_and_mvcc_autoincrement() {
    let (dir, db_path) = unique_temp_db("constraints");
    let data = GameData::load_embedded().expect("embedded GameData");

    let cid = {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
            .expect("open fresh Turso MVCC db with v10");
        let acc = AuthCharService::register(&db, "life_v10_tester", "secret_pass_123").unwrap();
        let (cid, _) = AuthCharService::create_character(&db, &data, acc, "玄匠测试", ClassId::Tianjian)
            .expect("create_character");

        // 1. Insert valid single-profession profile
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_life_profiles (char_id, profession, vigor, updated_at)
                 VALUES (?1, 'equip_forge', 120, 1000)",
                params![cid as i64],
            )?;
            Ok(())
        })
        .expect("valid profile insert");

        // 2. Duplicate profession row for same char_id rejected by PRIMARY KEY
        let dup_err = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_life_profiles (char_id, profession, vigor, updated_at)
                 VALUES (?1, 'alchemy', 120, 1001)",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(dup_err.is_err(), "PRIMARY KEY must reject second profession row for same char_id");

        // 3. Invalid profession name or out-of-range vigor rejected by CHECK
        let bad_prof = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE character_life_profiles SET profession = 'fishing' WHERE char_id = ?1",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(bad_prof.is_err(), "CHECK must reject invalid profession");

        let neg_vigor = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE character_life_profiles SET vigor = -1 WHERE char_id = ?1",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(neg_vigor.is_err(), "CHECK must reject negative vigor");

        let over_vigor = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE character_life_profiles SET vigor = 1001 WHERE char_id = ?1",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(over_vigor.is_err(), "CHECK must reject vigor > 1000");

        // 4. life_vigor_logs AUTOINCREMENT & UNIQUE(battle_id, char_id) idempotency
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO life_vigor_logs
                 (battle_id, char_id, opponent_char_id, battle_kind, won, delta, vigor_after, suspicious_flag, created_at)
                 VALUES (7001, ?1, NULL, 'guild_war', 1, 80, 200, 0, 1000)",
                params![cid as i64],
            )?;
            Ok(())
        })
        .expect("insert vigor log in Turso MVCC");

        let dup_log = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO life_vigor_logs
                 (battle_id, char_id, opponent_char_id, battle_kind, won, delta, vigor_after, suspicious_flag, created_at)
                 VALUES (7001, ?1, NULL, 'guild_war', 1, 80, 280, 0, 1001)",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(dup_log.is_err(), "UNIQUE(battle_id, char_id) must block double battle settlement");

        // 5. life_commissions AUTOINCREMENT & columns on items_equipment / character_pets
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO life_commissions
                 (client_char_id, profession, action_kind, payload_json, escrow_silver, vigor_cost, status, expires_at, created_at, updated_at)
                 VALUES (?1, 'beast_taming', 'tame_learn_book', '{}', 15000, 55, 'open', 9999999, 1000, 1000)",
                params![cid as i64],
            )?;
            tx.execute(
                "INSERT INTO life_rank_history
                 (war_epoch, profession, char_id, final_rank, season_score, rolled_score, recorded_at)
                 VALUES (1, 'equip_forge', ?1, 1, 5000, 3000, 2000)",
                params![cid as i64],
            )?;
            Ok(())
        })
        .expect("insert commission & rank history in Turso MVCC");

        // Verify new columns on items_equipment and character_pets
        db.with_conn(|c| {
            let _: i64 = c.query_row(
                "SELECT COUNT(1) FROM items_equipment WHERE crafter_name IS NULL AND crafter_badge IS NULL",
                [],
                |r| r.get(0),
            )?;
            let _: i64 = c.query_row(
                "SELECT COUNT(1) FROM character_pets WHERE locked_for_commission = 0",
                [],
                |r| r.get(0),
            )?;
            Ok(())
        })
        .expect("new inscription and commission-lock columns must exist");

        cid
    };

    // 6. Re-open same DB in MVCC mode and verify 100% idempotency and data preservation
    let reopened = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("idempotent re-open with v10");
    let (versions, saved_prof, comm_count): (Vec<i64>, String, i64) = reopened
        .with_conn(|c| {
            let mut st = c.prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
            let versions = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
            let prof: String = c.query_row(
                "SELECT profession FROM character_life_profiles WHERE char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?;
            let cnt: i64 = c.query_row("SELECT COUNT(1) FROM life_commissions", [], |r| r.get(0))?;
            Ok((versions, prof, cnt))
        })
        .unwrap();
    assert_eq!(versions, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    assert_eq!(saved_prof, "equip_forge");
    assert_eq!(comm_count, 1);

    let _ = std::fs::remove_dir_all(&dir);
}
