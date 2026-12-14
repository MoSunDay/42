//! Verification suite for Turso Schema v12 XianGuide migration:
//! - Progress/log/telemetry DDL constraints & zero-PII SHA-256 anon_player_id checks
//! - Concurrent ACID duplicate reward claim protection (`UNIQUE(char_id, step_id, event_kind)`)
//! - Idempotent restart & clean v11 -> v12 online upgrade.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{params, Database, DbJournalMode};
use xianguide::telemetry::anon_player_id;

fn unique_temp_db(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "xianguide_v12_{tag}_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("xianguide.sqlite");
    (dir, db_path)
}

#[test]
fn v12_migration_enforces_constraints_idempotent_restart_and_zero_pii_telemetry() {
    let (dir, db_path) = unique_temp_db("constraints");
    let data = GameData::load_embedded().expect("embedded GameData");

    let (cid, anon_id) = {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
            .expect("open fresh Turso MVCC db with v12");
        let acc = AuthCharService::register(&db, "guide_v12_tester", "secret_pass_123").unwrap();
        let (cid, _) =
            AuthCharService::create_character(&db, &data, acc, "问道新手", ClassId::Lingxu)
                .expect("create_character");
        let anon = anon_player_id("v12-test-salt", cid);

        // 1. Insert valid guide progress row
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_guide_progress
                 (char_id, mode, current_step_id, completed_steps_json, claimed_steps_json, started_at, updated_at)
                 VALUES (?1, 'active', 'ch1_02_select_sect', '[\"ch1_01_world_hud\"]', '[\"ch1_01_world_hud\"]', 1000, 2000)",
                params![cid as i64],
            )?;
            Ok(())
        })
        .expect("valid guide progress insert");

        // 2. Reject invalid guide mode via CHECK constraint
        let bad_mode = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE character_guide_progress SET mode = 'god_mode' WHERE char_id = ?1",
                params![cid as i64],
            )?;
            Ok(())
        });
        assert!(bad_mode.is_err(), "CHECK must reject invalid guide mode");

        // 3. Reject non-64-char anon_player_id (prevents raw username/char_id PII leakage)
        let bad_anon = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO ai_guide_trajectories
                 (schema_version, game_data_sha256, anon_player_id, split_bucket, source_kind, guide_step_id,
                  obs_snapshot_json, legal_actions_json, chosen_action_json, post_obs_delta_json, shaped_reward, created_at)
                 VALUES (1, 'sha1', 'plain_username', 'train', 'human_organic', 'ch1_01_world_hud',
                         '{}', '[]', '{}', '{}', 1.0, 2000)",
                [],
            )?;
            Ok(())
        });
        assert!(
            bad_anon.is_err(),
            "CHECK(length(anon_player_id) = 64) must block raw PII identifiers"
        );

        // 4. Insert valid macro trajectory and combat DPO pair
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO ai_guide_trajectories
                 (schema_version, game_data_sha256, anon_player_id, split_bucket, source_kind, guide_step_id,
                  obs_snapshot_json, legal_actions_json, chosen_action_json, decision_latency_ms, hint_opened,
                  post_obs_delta_json, shaped_reward, quality_flag, created_at)
                 VALUES (1, 'sha1', ?1, 'train', 'human_organic', 'ch1_02_select_sect',
                         '{\"sect_chosen\":false}', '[\"lingxu\",\"tianjian\"]', '{\"class_id\":\"lingxu\"}',
                         3200, 1, '{\"sect_chosen\":true}', 1.0, 'clean', 2100)",
                params![anon.clone()],
            )?;
            tx.execute(
                "INSERT INTO ai_guide_combat_pairs
                 (tokenizer_schema_version, game_data_sha256, anon_player_id, split_bucket, source_kind,
                  battle_kind, drill_id, turn, obs_tensors_json, player_action_json, oracle_policy_json,
                  oracle_value_v, regret_delta_v_pct, decision_grade, dpo_pair_json, created_at)
                 VALUES (1, 'sha1', ?1, 'train', 'human_organic', 'dao_sparring', 'drill_graduation_5v5', 3,
                         '{\"global_ctx\":[]}', '{\"cmd\":\"med\"}', '[0.1,0.9]', 0.64, -9.5, 'blunder',
                         '{\"chosen\":\"art_taiqing_vase\",\"rejected\":\"med\"}', 2200)",
                params![anon.clone()],
            )?;
            Ok(())
        })
        .expect("valid AI telemetry inserts");

        (cid, anon)
    };

    // 5. Idempotent restart preserves 100% progress & telemetry
    let reopened =
        Database::open_with_mode(&db_path, DbJournalMode::Mvcc).expect("reopen with v12");
    let (versions, saved_step, traj_cnt, pair_cnt): (Vec<i64>, String, i64, i64) = reopened
        .with_conn(|c| {
            let mut st = c.prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
            let versions = st
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let step: String = c.query_row(
                "SELECT current_step_id FROM character_guide_progress WHERE char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?;
            let traj_cnt: i64 = c.query_row(
                "SELECT COUNT(1) FROM ai_guide_trajectories WHERE anon_player_id = ?1",
                params![anon_id.clone()],
                |r| r.get(0),
            )?;
            let pair_cnt: i64 = c.query_row(
                "SELECT COUNT(1) FROM ai_guide_combat_pairs WHERE anon_player_id = ?1",
                params![anon_id.clone()],
                |r| r.get(0),
            )?;
            Ok((versions, step, traj_cnt, pair_cnt))
        })
        .expect("query reopened v12 db");

    assert_eq!(versions, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    assert_eq!(saved_step, "ch1_02_select_sect");
    assert_eq!(traj_cnt, 1);
    assert_eq!(pair_cnt, 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_duplicate_reward_claim_succeeds_strictly_once_under_acid() {
    let db = Arc::new(Database::open_in_memory().expect("open in-memory db"));
    let data = GameData::load_embedded().expect("embedded GameData");
    let acc = AuthCharService::register(&db, "guide_race_tester", "secret_pass_123").unwrap();
    let (cid, _) = AuthCharService::create_character(&db, &data, acc, "竞态测试", ClassId::Tianjian)
        .expect("create_character");

    let threads = 8usize;
    let barrier = Arc::new(Barrier::new(threads));
    let wins = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::with_capacity(threads);

    for _ in 0..threads {
        let db = Arc::clone(&db);
        let barrier = Arc::clone(&barrier);
        let wins = Arc::clone(&wins);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let res = db.with_immediate_tx(|tx| {
                tx.execute(
                    "INSERT INTO character_guide_step_logs
                     (char_id, step_id, event_kind, dwell_ms, hint_opened, payload_json, created_at)
                     VALUES (?1, 'ch1_02_select_sect', 'reward_claimed', 1200, 0, '{\"silver\":5000}', 3000)",
                    params![cid as i64],
                )?;
                tx.execute(
                    "UPDATE characters SET silver = silver + 5000 WHERE char_id = ?1",
                    params![cid as i64],
                )?;
                Ok(())
            });
            if res.is_ok() {
                wins.fetch_add(1, Ordering::SeqCst);
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    assert_eq!(
        wins.load(Ordering::SeqCst),
        1,
        "concurrent reward_claimed for the same (char_id, step_id) must succeed strictly once"
    );

    let (log_cnt, silver): (i64, i64) = db
        .with_conn(|c| {
            let cnt: i64 = c.query_row(
                "SELECT COUNT(1) FROM character_guide_step_logs
                 WHERE char_id = ?1 AND step_id = 'ch1_02_select_sect' AND event_kind = 'reward_claimed'",
                params![cid as i64],
                |r| r.get(0),
            )?;
            let silver: i64 = c.query_row(
                "SELECT silver FROM characters WHERE char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?;
            Ok((cnt, silver))
        })
        .unwrap();
    assert_eq!(log_cnt, 1);
    assert_eq!(silver, 105_000, "starter 100000 + exactly one 5000 reward");
}

#[test]
fn v12_migration_upgrades_existing_v11_database_cleanly() {
    let (dir, db_path) = unique_temp_db("upgrade_v11");

    {
        let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc).expect("seed db");
        db.with_immediate_tx(|tx| {
            tx.execute("DROP TABLE ai_guide_combat_pairs", [])?;
            tx.execute("DROP TABLE ai_guide_trajectories", [])?;
            tx.execute("DROP TABLE character_guide_step_logs", [])?;
            tx.execute("DROP TABLE character_guide_progress", [])?;
            tx.execute("DELETE FROM schema_migrations WHERE version = 12", [])?;
            Ok(())
        })
        .expect("simulate v11 baseline");
    }

    let upgraded = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("upgrade v11 -> v12 must succeed");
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
