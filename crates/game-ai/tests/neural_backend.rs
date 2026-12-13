#![cfg(feature = "neural-runtime")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use game_ai::neural::{
    extract_live_partial_tensors, BatchInferenceItem, DynamicMicroBatcher,
    HotReloadableNeuralPolicy, LoadedModelSlot, NeuralBattlePolicy, NeuralModelRuntime,
    NeuralPolicyConfig, QuantizationMode,
};
use game_ai::{BattlePolicy, DecisionBudget, FallbackGuardedPolicy, PartialBattleView};
use game_core::battle::{BattleEngine, BattleInitState, BattleUnitInit};
use game_core::{generate_pet, ArtifactInstance, ArtifactLoadout, DeterministicRng};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, CombatStats, UnitRef};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn build_10v10_test_battle(data: &GameData, seed: u64) -> BattleEngine {
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let pet_archs = [
        "pet_yunling",
        "pet_cangyuan_chi",
        "pet_jiuwei_fox",
        "pet_xuanjia_turtle",
        "pet_moyu_golem",
    ];
    let mut rng = DeterministicRng::new(seed);
    let mut units = Vec::with_capacity(10);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for (slot, &cid) in classes.iter().enumerate() {
            let stats = CombatStats {
                hp: 5800 + (slot as u32) * 300,
                mp: 2400,
                patk: 1450,
                pdef: 920,
                matk: 1380,
                mdef: 880,
                spd: 980 - (slot as u32) * 110,
                crit_pct: 18,
                heal_pct: 10,
                seal_hit_pct: 20,
                seal_resist_pct: 15,
            };
            let mut art = ArtifactLoadout::new();
            for (ai, aid) in ["art_suohun_bell", "art_taiqing_bottle", "art_guixu_gourd"]
                .iter()
                .enumerate()
            {
                let inst = ArtifactInstance {
                    item_id: (slot as u64) * 10 + ai as u64 + 1,
                    artifact_id: (*aid).to_string(),
                    grade: Grade::Yi,
                    charges: 5,
                    max_charges: 5,
                    equipped_slot: Some(ai as u8),
                };
                let _ = art.equip(data, inst, ai);
            }
            let pets: Vec<_> = (0..3)
                .map(|pi| {
                    generate_pet(
                        data,
                        (slot as u64) * 100 + pi as u64 + 1,
                        pet_archs[(slot + pi) % pet_archs.len()],
                        Grade::Yi,
                        &mut rng,
                    )
                    .expect("pet")
                })
                .collect();
            let init = BattleUnitInit::hero(
                UnitRef {
                    side,
                    slot: slot as u8,
                },
                format!("{cid:?}_{slot}"),
                cid,
                "hero",
                stats,
            )
            .with_artifacts(art)
            .with_pet_roster(pets);
            units.push(init);
        }
    }
    let init = BattleInitState::new(
        25_001,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    BattleEngine::new(init, data).expect("engine")
}

#[test]
fn python_rust_golden_numerical_parity_under_1e4() {
    let root = workspace_root();
    let deploy_dir = root.join("data/models/deploy_v1");
    let fp32_path = deploy_dir.join("combat_model_fp32.xamodel");
    let golden_path = deploy_dir.join("golden_parity.json");
    assert!(fp32_path.exists(), "missing combat_model_fp32.xamodel");
    assert!(golden_path.exists(), "missing golden_parity.json");

    let rt = NeuralModelRuntime::from_file(&fp32_path, "deploy_v1_fp32").expect("load fp32");
    let golden: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&golden_path).expect("read golden"))
            .expect("parse golden");

    let cat_flat: Vec<f32> = golden["semantic_catalog"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap() as f32)
        .collect();
    let kv = rt.prepare_catalog_kv_from_flat(&cat_flat);

    let cases = golden["cases"].as_array().unwrap();
    assert!(cases.len() >= 4);

    let mut max_val_err = 0.0f32;
    let mut max_aux_err = 0.0f32;
    let mut max_spd_err = 0.0f32;
    let mut max_sk_err = 0.0f32;
    let mut max_tg_err = 0.0f32;
    let mut max_hc_err = 0.0f32;

    for case in cases {
        let g: Vec<f32> = case["global_ctx"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        let pe: Vec<f32> = case["partial_entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        let bn: Vec<f32> = case["bench_pets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        let slot = case["actor_slot"].as_u64().unwrap() as usize;
        let chosen_cat = case["chosen_cat"].as_u64().unwrap() as usize;
        let chosen_tgt = case["chosen_tgt"].as_u64().unwrap() as usize;

        let feat = rt.forward_partial_backbone_cached(&g, &pe, &bn, &kv);
        let h0 = vec![0.0f32; feat.d_model];
        let s_logits = rt.skill_pointer_logits(&feat, &kv, slot, &h0);
        let t_logits = rt.target_pointer_logits(&feat, &kv, slot, &h0, chosen_cat);
        let h1 = rt.update_coord_state(&feat, &kv, &h0, chosen_cat, chosen_tgt);

        let ref_val = case["value_partial"].as_f64().unwrap() as f32;
        max_val_err = max_val_err.max((feat.value_partial - ref_val).abs());

        for (a, b) in feat
            .aux_pred
            .iter()
            .zip(case["aux_pred"].as_array().unwrap())
        {
            max_aux_err = max_aux_err.max((a - b.as_f64().unwrap() as f32).abs());
        }
        for (a, b) in feat
            .spd_pred
            .iter()
            .zip(case["spd_pred"].as_array().unwrap())
        {
            max_spd_err = max_spd_err.max((a - b.as_f64().unwrap() as f32).abs());
        }
        for (a, b) in s_logits
            .iter()
            .zip(case["skill_logits"].as_array().unwrap())
        {
            max_sk_err = max_sk_err.max((a - b.as_f64().unwrap() as f32).abs());
        }
        for (a, b) in t_logits
            .iter()
            .zip(case["target_logits"].as_array().unwrap())
        {
            max_tg_err = max_tg_err.max((a - b.as_f64().unwrap() as f32).abs());
        }
        for (a, b) in h1.iter().zip(case["h_coord_next"].as_array().unwrap()) {
            max_hc_err = max_hc_err.max((a - b.as_f64().unwrap() as f32).abs());
        }
    }

    let overall_max = max_val_err
        .max(max_aux_err)
        .max(max_spd_err)
        .max(max_sk_err)
        .max(max_tg_err)
        .max(max_hc_err);
    println!(
        "[Python<->game-ai Parity] val={max_val_err:.2e} aux={max_aux_err:.2e} spd={max_spd_err:.2e} skill={max_sk_err:.2e} tgt={max_tg_err:.2e} coord={max_hc_err:.2e} | overall={overall_max:.2e}"
    );
    assert!(
        overall_max < 1e-4,
        "KV-cached game-ai runtime must match Python within <1e-4, got {overall_max:.2e}"
    );
}

#[test]
fn quantized_fp16_int8_models_compress_preserve_kl_and_produce_legal_decisions() {
    let data = GameData::load_embedded().expect("GameData");
    let deploy_dir = workspace_root().join("data/models/deploy_v1");

    let fp32 = NeuralBattlePolicy::from_file(
        &deploy_dir.join("combat_model_fp32.xamodel"),
        "v1-fp32",
        &data,
    )
    .expect("load fp32");
    let fp16 = NeuralBattlePolicy::from_file(
        &deploy_dir.join("combat_model_fp16.xamodel"),
        "v1-fp16",
        &data,
    )
    .expect("load fp16");
    let int8 = NeuralBattlePolicy::from_file(
        &deploy_dir.join("combat_model_int8.xamodel"),
        "v1-int8",
        &data,
    )
    .expect("load int8");

    assert_eq!(fp32.metadata().quant, QuantizationMode::Fp32);
    assert_eq!(fp16.metadata().quant, QuantizationMode::Fp16);
    assert_eq!(int8.metadata().quant, QuantizationMode::Int8Dynamic);
    assert!(deploy_dir.join("combat_model_fp32.onnx").exists());
    assert!(deploy_dir.join("combat_model_int8.onnx").exists());

    // Verify archived quantization report meets strict KL & ΔWR gates
    let rep: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(deploy_dir.join("quantization_report.json"))
            .expect("read quantization_report.json"),
    )
    .expect("parse quantization_report.json");
    assert!(rep["sizes_bytes"]["fp16_compression_pct"].as_f64().unwrap() >= 45.0);
    assert!(rep["sizes_bytes"]["int8_compression_pct"].as_f64().unwrap() >= 65.0);
    assert!(
        rep["quantization_divergence_256_states"]["fp16"]["kl_total_nats"]
            .as_f64()
            .unwrap()
            < 0.001
    );
    assert!(
        rep["quantization_divergence_256_states"]["int8_dynamic"]["kl_total_nats"]
            .as_f64()
            .unwrap()
            < 0.01
    );
    assert!(
        rep["live_crn_h2h_validation"]["delta_wr_fp16_vs_legacy_pct"]
            .as_f64()
            .unwrap()
            >= -0.5
    );
    assert!(
        rep["live_crn_h2h_validation"]["delta_wr_int8_vs_legacy_pct"]
            .as_f64()
            .unwrap()
            >= -0.5
    );

    // Run all 3 models on a live 10v10 battle and assert 100% legal 10-unit commands
    let engine = build_10v10_test_battle(&data, 2026_2501);
    let view = PartialBattleView::new(
        &engine,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(2026_2501),
    );
    for mut pol in [fp32, fp16, int8] {
        let out = pol.decide_team_turn(&view);
        assert_eq!(out.decisions.len(), 10, "all 10 units must receive decisions");
        for d in &out.decisions {
            assert!(
                view.is_command_legal(d.actor, &d.command),
                "illegal command {:?} for {:?}",
                d.command,
                d.actor
            );
        }
    }
}

#[test]
fn latency_under_10ms_and_dynamic_micro_batcher_concurrent_stress() {
    let data = GameData::load_embedded().expect("GameData");
    let model_path = workspace_root().join("data/models/deploy_v1/combat_model_int8.xamodel");
    let slot = Arc::new(LoadedModelSlot::from_file(&model_path, "v1-int8", &data).expect("slot"));
    let mut pol = NeuralBattlePolicy::new(Arc::clone(&slot), NeuralPolicyConfig::default());

    let engine = build_10v10_test_battle(&data, 2026_2502);
    let view = PartialBattleView::new(
        &engine,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(2026_2502).with_max_duration_ms(10),
    );

    // 1. Single-turn 10-unit latency benchmark (target < 10ms CPU!)
    let iters = if cfg!(debug_assertions) { 12 } else { 100 };
    let mut times_us = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        let out = pol.decide_team_turn(&view);
        times_us.push(t0.elapsed().as_micros() as u64);
        assert_eq!(out.decisions.len(), 10);
    }
    times_us.sort_unstable();
    let avg_ms = (times_us.iter().sum::<u64>() as f64 / iters as f64) / 1000.0;
    let p99_ms = times_us[((iters as f64 * 0.99).floor() as usize).min(iters - 1)] as f64 / 1000.0;
    println!("[game-ai KV-Cached INT8 Latency ({iters} turns)] avg={avg_ms:.3}ms | P99={p99_ms:.3}ms");
    if !cfg!(debug_assertions) {
        assert!(
            p99_ms < 10.0,
            "Release CPU 10-unit turn P99 latency must be < 10ms, got {p99_ms:.3}ms"
        );
    }

    // 2. Concurrent Dynamic Micro-Batching stress across 8 threads (agent-fleet simulation)
    let batcher = DynamicMicroBatcher::new(Arc::clone(&slot), 16);
    let base_tensors = extract_live_partial_tensors(&engine, BattleSide::TeamA);
    let per_thread = if cfg!(debug_assertions) { 4usize } else { 32usize };
    let t_start = Instant::now();
    let mut handles = Vec::new();
    for tid in 0..8u64 {
        let b_clone = batcher.clone();
        let t_clone = base_tensors.clone();
        handles.push(thread::spawn(move || {
            for k in 0..per_thread as u64 {
                let req_id = tid * 1000 + k;
                let res = b_clone.submit_and_wait(BatchInferenceItem {
                    request_id: req_id,
                    side: BattleSide::TeamA,
                    tensors: t_clone.clone(),
                });
                assert_eq!(res.request_id, req_id);
                assert_eq!(res.ar_unit_actions.len(), 10);
                assert!((0.0..=1.0).contains(&res.value_prob));
            }
        }));
    }
    for h in handles {
        h.join().expect("worker join");
    }
    let elapsed_s = t_start.elapsed().as_secs_f64().max(1e-6);
    let metrics = batcher.metrics();
    let tps = metrics.total_requests as f64 / elapsed_s;
    println!(
        "[DynamicMicroBatcher 8-Thread Stress] reqs={} | batches={} | avg_batch={:.2} | throughput={:.0} turns/s ({:.0} unit-steps/s)",
        metrics.total_requests,
        metrics.total_batches,
        metrics.avg_batch_size,
        tps,
        tps * 10.0
    );
    assert_eq!(metrics.total_requests, (8 * per_thread) as u64);
    assert!(metrics.total_batches >= 1);

    // 3. Explicit micro-batch of 32 battles chunked into batch_size = 16
    let explicit_items: Vec<BatchInferenceItem> = (0..32u64)
        .map(|id| BatchInferenceItem {
            request_id: 90_000 + id,
            side: BattleSide::TeamA,
            tensors: base_tensors.clone(),
        })
        .collect();
    let batch_out = batcher.infer_batch(&explicit_items);
    assert_eq!(batch_out.len(), 32);
    assert!(batch_out.iter().all(|r| r.batch_size == 16 && r.ar_unit_actions.len() == 10));
}

#[test]
fn atomic_hot_reload_and_timeout_circuit_breaker_work_seamlessly() {
    let data = GameData::load_embedded().expect("GameData");
    let deploy_dir = workspace_root().join("data/models/deploy_v1");
    let fp32_slot = Arc::new(
        LoadedModelSlot::from_file(
            &deploy_dir.join("combat_model_fp32.xamodel"),
            "v1-fp32",
            &data,
        )
        .expect("fp32 slot"),
    );

    let hot = HotReloadableNeuralPolicy::new("canary_neural_npc", fp32_slot);
    assert_eq!(hot.active_metadata().version_tag, "v1-fp32");

    let engine = build_10v10_test_battle(&data, 2026_2503);
    let view_ok = PartialBattleView::new(
        &engine,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(2026_2503).with_max_duration_ms(50),
    );

    let mut guarded = FallbackGuardedPolicy::new(hot.clone());
    let out1 = guarded.decide_team_turn(&view_ok);
    assert!(!out1.fallback_triggered);
    assert_eq!(out1.decisions.len(), 10);

    // Corrupt hot-reload payload must be rejected WITHOUT corrupting active v1-fp32!
    let bad = hot.reload_from_bytes(b"NOT_A_VALID_MODEL", "bad-v2", &data);
    assert!(bad.is_err());
    assert_eq!(hot.active_metadata().version_tag, "v1-fp32");
    assert_eq!(hot.metrics().hot_reloads, 0);

    // Valid atomic hot-reload to v2-int8 mid-battle
    let meta2 = hot
        .reload_from_file(
            &deploy_dir.join("combat_model_int8.xamodel"),
            "v2-int8",
            &data,
        )
        .expect("hot reload v2-int8");
    assert_eq!(meta2.version_tag, "v2-int8");
    assert_eq!(meta2.quant, QuantizationMode::Int8Dynamic);
    assert_eq!(hot.metrics().hot_reloads, 1);

    let out2 = guarded.decide_team_turn(&view_ok);
    assert!(!out2.fallback_triggered);
    assert_eq!(out2.decisions.len(), 10);

    // Timeout circuit-breaker: budget = 0ms triggers FallbackGuardedPolicy cleanly -> 100% legal!
    let view_timeout = PartialBattleView::new(
        &engine,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(2026_2503).with_max_duration_ms(0),
    );
    let out3 = guarded.decide_team_turn(&view_timeout);
    assert!(out3.fallback_triggered, "0ms budget must trigger timeout fallback");
    assert_eq!(out3.decisions.len(), 10);
    for d in &out3.decisions {
        assert!(view_timeout.is_command_legal(d.actor, &d.command));
    }
    assert!(hot.metrics().timeout_fallbacks >= 1);
}
