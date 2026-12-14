//! Verification suite for Turso Schema v11 XianPetRealm migration:
//! - Idempotent execution across fresh DB, v10-to-v11 upgrade, and repeated MVCC restarts
//! - `pet_realm_spawns` Bing+ `grade` CHECK (`wu`/`ding` rejected), `rating_score >= 120`,
//!   `state` CHECK, and `UNIQUE(map_id, hour_bucket)` double-spawn prevention
//! - `character_pet_realm_state` PK & non-negative bounds
//! - `pet_realm_capture_logs` Turso MVCC AUTOINCREMENT & idempotency key `UNIQUE(battle_id, char_id, pet_id)`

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
    let dir = std::env::temp_dir().join(format!(
        "xianpetrealm_v11_{tag}_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("pet_realm.sqlite");
    (dir, db_path)
}

#[test]
fn v11_migration_enforces_bing_plus_check_unique_hour_bucket_and_mvcc_idempotency() {
    let (dir, db_path) = unique_temp_db("constraints");
    let data = GameData::load_embedded().expect("embedded GameData");

    let (cid, spawn_id) = {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
            .expect("open fresh Turso MVCC db with v11");
        let acc = AuthCharService::register(&db, "pet_realm_v11_tester", "secret_pass_123")
            .expect("register");
        let (cid, _) = AuthCharService::create_character(
            &db,
            &data,
            acc,
            "御灵测试",
            ClassId::Lingxu,
        )
        .expect("create_character");

        // 1. Valid Bing / Yi / Jia hourly spawns succeed in Turso MVCC (AUTOINCREMENT)
        let first_spawn_id: i64 = db
            .with_immediate_tx(|tx| {
                tx.execute(
                    "INSERT INTO pet_realm_spawns
                     (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                      pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                     VALUES ('L01', 498000, 'pet_jade_qilin', '{}', 'bing', 142, 28, 19, 'available', 1000, 4600, 1000)",
                    [],
                )?;
                tx.execute(
                    "INSERT INTO pet_realm_spawns
                     (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                      pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                     VALUES ('L01', 498001, 'pet_azure_dragon', '{}', 'yi', 198, 15, 11, 'available', 4600, 8200, 4600)",
                    [],
                )?;
                tx.execute(
                    "INSERT INTO pet_realm_spawns
                     (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                      pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                     VALUES ('L01', 498002, 'pet_thunder_roc', '{}', 'jia', 255, 42, 11, 'available', 8200, 11800, 8200)",
                    [],
                )?;
                let sid: i64 = tx.query_row(
                    "SELECT spawn_id FROM pet_realm_spawns WHERE map_id = 'L01' AND hour_bucket = 498000",
                    [],
                    |r| r.get(0),
                )?;
                Ok(sid)
            })
            .expect("valid bing/yi/jia spawns must insert cleanly");
        assert!(first_spawn_id >= 1);

        // 2. Hard redline: grade CHECK rejects 'wu', 'ding', and arbitrary strings
        for bad_grade in ["wu", "ding", "s", "legendary"] {
            let err = db.with_immediate_tx(|tx| {
                tx.execute(
                    "INSERT INTO pet_realm_spawns
                     (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                      pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                     VALUES ('L01', 498099, 'pet_jade_qilin', '{}', ?1, 140, 28, 19, 'available', 1000, 4600, 1000)",
                    params![bad_grade],
                )?;
                Ok(())
            });
            assert!(
                err.is_err(),
                "pet_realm_spawns grade CHECK must reject '{bad_grade}'"
            );
        }

        // 3. Hard redline: rating_score < 120 rejected even if grade claims 'bing'
        let low_rating_err = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO pet_realm_spawns
                 (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                  pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                 VALUES ('L01', 498098, 'pet_jade_qilin', '{}', 'bing', 119, 28, 19, 'available', 1000, 4600, 1000)",
                [],
            )?;
            Ok(())
        });
        assert!(low_rating_err.is_err(), "rating_score < 120 must be rejected");

        // 4. Invalid spawn state rejected by CHECK
        let bad_state_err = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE pet_realm_spawns SET state = 'despawned' WHERE spawn_id = ?1",
                params![first_spawn_id],
            )?;
            Ok(())
        });
        assert!(bad_state_err.is_err(), "invalid spawn state must be rejected");

        // 5. UNIQUE(map_id, hour_bucket) prevents restart double-spawn for the same hour wave
        let dup_wave_err = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO pet_realm_spawns
                 (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                  pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                 VALUES ('L01', 498000, 'pet_flame_fox', '{}', 'yi', 180, 15, 25, 'available', 1001, 4601, 1001)",
                [],
            )?;
            Ok(())
        });
        assert!(
            dup_wave_err.is_err(),
            "UNIQUE(map_id, hour_bucket) must block duplicate hourly wave"
        );

        // 6. character_pet_realm_state PK & non-negative bounds
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_pet_realm_state
                 (char_id, lure_expires_at, daily_day, hidden_encounters_today,
                  hidden_captures_today, hourly_captures_today, updated_at)
                 VALUES (?1, 999999, 20261213, 12, 3, 1, 1000)",
                params![cid as i64],
            )?;
            Ok(())
        })
        .expect("insert character_pet_realm_state");

        let neg_enc_err = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE character_pet_realm_state SET hidden_encounters_today = -1 WHERE char_id = ?1",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(neg_enc_err.is_err(), "negative hidden_encounters_today must be rejected");

        // 7. pet_realm_capture_logs AUTOINCREMENT + UNIQUE(battle_id, char_id, pet_id)
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO pet_realm_capture_logs
                 (battle_id, spawn_id, char_id, pet_id, archetype_id, grade, rating_score,
                  is_hourly_boss, tool_item_def_id, created_at)
                 VALUES (88001, ?1, ?2, 500001, 'pet_jade_qilin', 'bing', 142, 1, 'item_pet_capture_jade_net', 2000)",
                params![first_spawn_id, cid as i64],
            )?;
            Ok(())
        })
        .expect("insert pet_realm_capture_logs");

        let dup_log_err = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO pet_realm_capture_logs
                 (battle_id, spawn_id, char_id, pet_id, archetype_id, grade, rating_score,
                  is_hourly_boss, tool_item_def_id, created_at)
                 VALUES (88001, ?1, ?2, 500001, 'pet_jade_qilin', 'bing', 142, 1, 'item_pet_capture_jade_net', 2001)",
                params![first_spawn_id, cid as i64],
            )?;
            Ok(())
        });
        assert!(
            dup_log_err.is_err(),
            "UNIQUE(battle_id, char_id, pet_id) must block duplicate capture settlement audit"
        );

        (cid, first_spawn_id)
    };

    // 8. Re-open same DB twice in MVCC mode and verify 100% idempotency and data preservation
    let reopened = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("idempotent re-open #1 with v11");
    drop(reopened);
    let reopened2 = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("idempotent re-open #2 with v11");

    let (versions, spawn_cnt, lure_exp, log_cnt): (Vec<i64>, i64, i64, i64) = reopened2
        .with_conn(|c| {
            let mut st = c.prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
            let versions = st
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let spawn_cnt: i64 = c.query_row(
                "SELECT COUNT(1) FROM pet_realm_spawns WHERE spawn_id >= ?1",
                params![spawn_id],
                |r| r.get(0),
            )?;
            let lure_exp: i64 = c.query_row(
                "SELECT lure_expires_at FROM character_pet_realm_state WHERE char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?;
            let log_cnt: i64 = c.query_row(
                "SELECT COUNT(1) FROM pet_realm_capture_logs WHERE char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?;
            Ok((versions, spawn_cnt, lure_exp, log_cnt))
        })
        .expect("verify persisted state after idempotent reopen");

    assert_eq!(versions, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    assert_eq!(spawn_cnt, 3);
    assert_eq!(lure_exp, 999999);
    assert_eq!(log_cnt, 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v11_migration_upgrades_existing_v10_database_cleanly() {
    let (dir, db_path) = unique_temp_db("upgrade_v10");

    // Initialize full DB, then simulate pre-v11 state by removing v11 tables & version 11 row
    {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
            .expect("seed db");
        db.with_immediate_tx(|tx| {
            tx.execute("DROP TABLE pet_realm_capture_logs", [])?;
            tx.execute("DROP TABLE character_pet_realm_state", [])?;
            tx.execute("DROP TABLE pet_realm_spawns", [])?;
            tx.execute("DELETE FROM schema_migrations WHERE version = 11", [])?;
            Ok(())
        })
        .expect("simulate v10 baseline");
    }

    // Re-open triggers v11 migration from v10 cleanly
    let upgraded = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("upgrade v10 -> v11 must succeed");
    let versions: Vec<i64> = upgraded
        .with_conn(|c| {
            let mut st = c.prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
            let rows = st
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(versions, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);

    let _ = std::fs::remove_dir_all(&dir);
}
