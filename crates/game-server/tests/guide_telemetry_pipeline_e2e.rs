//! End-to-end tests for XianGuide's AI training data pipeline:
//! 1. Cross-validates `game-server` drill combat tensors (`global_ctx[16]`, `entities[20,64]`,
//!    `bench_pets[10,16]`, and `semantic_catalog[N,48]`) directly against
//!    `python/xianarena_ml/tokenizer.py`, asserting max float error `< 1e-6`.
//! 2. Benchmarks 1,000 concurrent async producers pushing into `GuideTelemetrySink`, asserting
//!    gateway caller P99 enqueue latency `< 0.50ms`, zero PII, Turso + JSONL persistence, and
//!    non-blocking drop-on-full backpressure safety.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::telemetry_sink::{GuideTelemetrySink, TelemetrySinkConfig};
use game_server::guide_adapter::run_guide_drill;
use serde_json::{json, Value};
use shared_proto::HeroAppearance;
use xianarena::ml::SemanticCatalog;
use xianguide::telemetry::{
    anon_player_id, build_combat_tutorial_record, build_macro_decision_step,
    compute_game_data_sha256, contains_forbidden_pii, CombatTutorialInput, DataSourceKind,
    MacroStepInput,
};

#[test]
fn drill_combat_tensors_match_python_xianarena_tokenizer_within_1e_6() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "py_parity_u1", "secret_pass_123").unwrap();
    let (cid, _) =
        create_wanderer(&db, &data, acc, "张量对齐弟子", &HeroAppearance::default()).unwrap();
    let _ = select_sect_and_sync(&db, &data, cid, ClassId::Tianjian).unwrap();

    let drill = run_guide_drill(&db, &data, cid, "drill_graduation_5v5", now)
        .expect("run 5v5 graduation drill");
    assert!(drill.won && drill.turns_played >= 1);

    // Fetch turn 1 persisted `obs_tensors_json` from `ai_guide_combat_pairs`
    let obs_json_str: String = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT obs_tensors_json FROM ai_guide_combat_pairs
                 WHERE drill_id = 'drill_graduation_5v5' ORDER BY turn ASC LIMIT 1",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("load turn 1 obs_tensors_json");
    assert!(!contains_forbidden_pii(&obs_json_str));

    let obs_val: Value = serde_json::from_str(&obs_json_str).expect("parse obs_tensors_json");
    assert_eq!(obs_val["schema_version"], 1);
    assert_eq!(obs_val["global_ctx"].as_array().unwrap().len(), 16);
    assert_eq!(obs_val["entities"].as_array().unwrap().len(), 20 * 64);
    assert_eq!(obs_val["bench_pets"].as_array().unwrap().len(), 10 * 16);

    // Compile Rust SemanticCatalog and write parity payload for Python cross-validation
    let rust_cat = SemanticCatalog::compile(&data);
    let parity_bundle = json!({
        "partial_obs": obs_val["partial_obs"],
        "rust_global_ctx": obs_val["global_ctx"],
        "rust_entities": obs_val["entities"],
        "rust_bench_pets": obs_val["bench_pets"],
        "rust_catalog_len": rust_cat.len(),
        "rust_catalog_features": rust_cat.feature_matrix_flat(),
    });
    let tmp_path = std::env::temp_dir().join(format!("xianguide_parity_{now}.json"));
    std::fs::write(&tmp_path, serde_json::to_string(&parity_bundle).unwrap()).unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let py_script = r#"
import json, sys, numpy as np
repo = sys.argv[1]
bundle_path = sys.argv[2]
sys.path.insert(0, repo + "/python")
from xianarena_ml.tokenizer import encode_partial_obs, SemanticCatalog

with open(bundle_path, "r", encoding="utf-8") as f:
    b = json.load(f)

py_t = encode_partial_obs(b["partial_obs"])
d_global = float(np.max(np.abs(py_t.global_ctx.reshape(-1) - np.array(b["rust_global_ctx"], dtype=np.float32))))
d_ent = float(np.max(np.abs(py_t.entities.reshape(-1) - np.array(b["rust_entities"], dtype=np.float32))))
d_bench = float(np.max(np.abs(py_t.bench_pets.reshape(-1) - np.array(b["rust_bench_pets"], dtype=np.float32))))

py_cat = SemanticCatalog.compile_from_toml_dir(repo + "/crates/game-data/data")
assert len(py_cat) == b["rust_catalog_len"], f"catalog len mismatch: {len(py_cat)} vs {b['rust_catalog_len']}"
d_cat = float(np.max(np.abs(py_cat.feature_matrix.reshape(-1) - np.array(b["rust_catalog_features"], dtype=np.float32))))

print(json.dumps({"d_global": d_global, "d_ent": d_ent, "d_bench": d_bench, "d_cat": d_cat}))
assert max(d_global, d_ent, d_bench, d_cat) < 1e-6, f"float drift >= 1e-6: {(d_global, d_ent, d_bench, d_cat)}"
"#;

    let out = Command::new("python3")
        .arg("-c")
        .arg(py_script)
        .arg(repo_root)
        .arg(&tmp_path)
        .output()
        .expect("invoke python3 tokenizer parity check");
    let _ = std::fs::remove_file(&tmp_path);
    assert!(
        out.status.success(),
        "Python tokenizer parity failed!\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn async_bounded_sink_1000_concurrent_nonblocking_latency_under_0_5ms_and_backpressure() {
    let tmp_dir = std::env::temp_dir().join(format!("xianguide_sink_bench_{}", now_unix_ms()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let fp = compute_game_data_sha256(&data);

    let sink = GuideTelemetrySink::spawn(
        db.clone(),
        TelemetrySinkConfig {
            queue_capacity: 4_096,
            batch_size: 128,
            flush_interval_ms: 20,
            jsonl_dir: Some(tmp_dir.clone()),
        },
    );
    let handle = sink.handle();

    // 1. Fire 1,000 concurrent producers enqueueing macro + combat records, timing caller latency
    let mut joins = Vec::with_capacity(1_000);
    for idx in 0..1_000u64 {
        let h = handle.clone();
        let fp_c = fp.clone();
        joins.push(tokio::spawn(async move {
            let anon = anon_player_id("bench-salt-v1", idx + 1);
            let macro_rec = build_macro_decision_step(MacroStepInput {
                game_data_sha256: fp_c.clone(),
                anon_player_id: anon.clone(),
                source_kind: DataSourceKind::AgentFleetPersona,
                guide_step_id: "ch1_02_select_sect".into(),
                obs_snapshot: json!({"silver": 100000, "vigor": 120}),
                legal_action_space: vec!["lingxu".into(), "tianjian".into()],
                chosen_action: json!({"sect": "tianjian"}),
                decision_latency_ms: 820,
                hint_opened: false,
                post_obs_delta: json!({"sect_chosen": true}),
                shaped_reward: 1.0,
                timestamp_ms: 1_797_180_000_000 + idx as i64,
            })
            .unwrap();
            let combat_rec = build_combat_tutorial_record(CombatTutorialInput {
                game_data_sha256: fp_c,
                anon_player_id: anon,
                source_kind: DataSourceKind::AgentFleetPersona,
                battle_kind: "guide_drill".into(),
                drill_id: Some("drill_first_spar".into()),
                turn: 1,
                obs_tensors: json!({"schema_version": 1, "global_ctx": vec![0.0f32; 16]}),
                legal_mask: vec![true, true],
                player_action: json!({"op": "attack"}),
                oracle_action: json!({"op": "skill_burst"}),
                oracle_policy_pi: vec![0.1, 0.9],
                oracle_value_v: 0.55,
                regret_delta_v_pct: -6.2,
                attribution_zh: "起手爆发技收益高于普攻".into(),
            })
            .unwrap();

            let t0 = Instant::now();
            let ok1 = h.try_enqueue_macro(macro_rec);
            let ok2 = h.try_enqueue_combat(combat_rec);
            (ok1 && ok2, t0.elapsed())
        }));
    }

    let mut latencies_us = Vec::with_capacity(1_000);
    for j in joins {
        let (ok, dur) = j.await.unwrap();
        assert!(ok, "all 1000 concurrent enqueues fit within capacity 4096");
        latencies_us.push(dur.as_micros() as u64);
    }
    latencies_us.sort_unstable();
    let p99_us = latencies_us[(latencies_us.len() * 99) / 100];
    assert!(
        p99_us < 500,
        "non-blocking caller P99 latency must be < 500us (0.5ms), got {p99_us}us"
    );

    drop(handle);
    let final_metrics = sink.flush_and_shutdown().await;
    assert_eq!(final_metrics.flushed_macro, 1_000);
    assert_eq!(final_metrics.flushed_combat, 1_000);
    assert_eq!(final_metrics.dropped_full, 0);

    // Verify Turso & JSONL shard counts and zero PII
    let (db_macro, db_combat): (i64, i64) = db
        .with_conn(|conn| {
            let m: i64 = conn.query_row("SELECT COUNT(*) FROM ai_guide_trajectories", [], |r| r.get(0))?;
            let c: i64 = conn.query_row("SELECT COUNT(*) FROM ai_guide_combat_pairs", [], |r| r.get(0))?;
            Ok((m, c))
        })
        .unwrap();
    assert_eq!((db_macro, db_combat), (1_000, 1_000));

    let macro_jsonl = std::fs::read_to_string(tmp_dir.join("macro_trajectories.jsonl")).unwrap();
    let combat_jsonl = std::fs::read_to_string(tmp_dir.join("combat_pairs.jsonl")).unwrap();
    assert_eq!(macro_jsonl.lines().count(), 1_000);
    assert_eq!(combat_jsonl.lines().count(), 1_000);
    assert!(!contains_forbidden_pii(&macro_jsonl) && !contains_forbidden_pii(&combat_jsonl));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    // 2. Backpressure safety: tiny full queue drops instantly (< 1ms) instead of blocking gateway!
    let (paused_h, _rx_kept_paused) = GuideTelemetrySink::new_paused_for_backpressure_test(4);
    let t0 = Instant::now();
    for i in 0..20u64 {
        let rec = build_macro_decision_step(MacroStepInput {
            game_data_sha256: fp.clone(),
            anon_player_id: anon_player_id("bp-salt", i),
            source_kind: DataSourceKind::HumanOrganic,
            guide_step_id: "ch1_01_world_hud".into(),
            obs_snapshot: json!({}),
            legal_action_space: vec!["ack".into()],
            chosen_action: json!({"op": "ack"}),
            decision_latency_ms: 100,
            hint_opened: false,
            post_obs_delta: json!({}),
            shaped_reward: 0.2,
            timestamp_ms: 1_797_180_000_000,
        })
        .unwrap();
        let _ = paused_h.try_enqueue_macro(rec);
    }
    assert!(t0.elapsed() < Duration::from_millis(5));
    let bp_snap = paused_h.metrics();
    assert_eq!(bp_snap.enqueued_macro, 4);
    assert_eq!(bp_snap.dropped_full, 16);
}
