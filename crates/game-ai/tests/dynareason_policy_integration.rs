#![cfg(feature = "dynareason-policy")]
//! Integration & parity verification suite for feature-gated `game_ai::dynareason` (`TODO #23`):
//! 1. Pure-Rust SHA-256 & BLAKE2b `sym_vec` bit-exact alignment with Python;
//! 2. Pure-Rust `DynaReasonEngine` vs PyTorch golden v3.0 parity (FP32 < 1e-4, FP16 < 2e-3, INT8 KL < 0.01);
//! 3. `DynaReasonPolicy` (`BattlePolicy`) live 5v5/10v10 combat legality, Tier-2 Fog-of-War memory,
//!    timeout circuit breaker, disk `.dkw`/`.dkwp` file-watch hot-swap, corruption interception, and O(1) rollback.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use game_ai::dynareason::{
    apply_dkwp_patch_bytes, load_and_verify_core, load_and_verify_dkw_file, sha256_hex, sym_vec,
    DynaReasonEngine, DynaReasonPolicy, DynaReasonPolicyConfig, HotSwapResult, TurnInputs,
};
use game_ai::{BattlePolicy, DecisionBudget, PartialBattleView};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use serde::Deserialize;
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

fn artifacts_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ml/dynareason_artifacts")
}

#[derive(Deserialize)]
struct GoldenParity {
    core_sha256: String,
    ent_sym: Vec<f32>,
    ent_tag: Vec<f32>,
    ent_tags2: Vec<f32>,
    ent_num: Vec<f32>,
    n_ent: usize,
    glob_num: Vec<f32>,
    a_idx: Vec<usize>,
    c_idx: Vec<usize>,
    t_idx: Vec<usize>,
    logits_t2: Vec<f32>,
    value_t2: f32,
    logits_t4: Vec<f32>,
    value_t4: f32,
    sample_sym_class_dt: Vec<f32>,
}

fn softmax(xs: &[f32]) -> Vec<f32> {
    let mx = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let ex: Vec<f32> = xs.iter().map(|&x| (x - mx).exp()).collect();
    let s: f32 = ex.iter().sum::<f32>().max(1e-12);
    ex.into_iter().map(|e| e / s).collect()
}

fn kl_div(p_logits: &[f32], q_logits: &[f32]) -> f32 {
    let p = softmax(p_logits);
    let q = softmax(q_logits);
    p.iter()
        .zip(q.iter())
        .map(|(&pi, &qi)| if pi > 1e-12 { pi * (pi / qi.max(1e-12)).ln() } else { 0.0 })
        .sum()
}

#[test]
fn pure_rust_sha256_blake2b_and_pytorch_v30_exact_parity() {
    // 1. Standard NIST SHA-256 vector ("abc")
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let root = artifacts_dir();
    let golden: GoldenParity = serde_json::from_str(
        &fs::read_to_string(root.join("golden_v30_parity.json")).expect("read golden JSON"),
    )
    .expect("parse golden JSON");

    // 2. Verify pure-Rust BLAKE2b sym_vec matches Python hashlib.blake2b bit-for-bit (< 1e-6)
    let rs_sym = sym_vec("class", "datang");
    let sym_err = rs_sym
        .iter()
        .zip(golden.sample_sym_class_dt.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(sym_err < 1e-6, "sym_vec blake2b mismatch: max_err={sym_err}");

    let mut glob_num = [0.0f32; 14];
    glob_num.copy_from_slice(&golden.glob_num);
    let cands: Vec<(usize, usize, usize)> = golden
        .a_idx
        .iter()
        .zip(&golden.c_idx)
        .zip(&golden.t_idx)
        .map(|((&a, &c), &t)| (a, c, t))
        .collect();
    let inp = TurnInputs {
        n_ent: golden.n_ent,
        ent_sym: golden.ent_sym,
        ent_tag: golden.ent_tag,
        ent_tags2: golden.ent_tags2,
        ent_num: golden.ent_num,
        glob_num,
        unit_cands: vec![cands],
    };

    // 3. FP32 parity (< 1e-4) at T=2 and T=4
    let eng_fp32 = DynaReasonEngine::load(
        &root.join("core_fp32"),
        &root.join("xianmeng_v30.dkw"),
        Some(&golden.core_sha256),
        false,
    )
    .expect("load FP32 engine");
    let kb30 = eng_fp32.kb_slot.load();
    let out2 = eng_fp32.forward_turn(&kb30, &inp, 2, false, None).expect("FP32 T=2");
    let err_t2 = out2.unit_logits[0]
        .iter()
        .zip(&golden.logits_t2)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    let verr_t2 = (out2.value - golden.value_t2).abs();
    assert!(err_t2 < 1e-4, "FP32 T=2 logit err {err_t2} >= 1e-4");
    assert!(verr_t2 < 1e-4, "FP32 T=2 value err {verr_t2} >= 1e-4");

    let out4 = eng_fp32.forward_turn(&kb30, &inp, 4, false, None).expect("FP32 T=4");
    let err_t4 = out4.unit_logits[0]
        .iter()
        .zip(&golden.logits_t4)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    let verr_t4 = (out4.value - golden.value_t4).abs();
    assert!(err_t4 < 1e-4, "FP32 T=4 logit err {err_t4} >= 1e-4");
    assert!(verr_t4 < 1e-4, "FP32 T=4 value err {verr_t4} >= 1e-4");

    // 4. FP16 parity (< 2e-3) & INT8-PerChannel KL (< 0.01)
    let eng_fp16 = DynaReasonEngine::load(
        &root.join("core_fp16"),
        &root.join("xianmeng_v30.dkw"),
        Some(&golden.core_sha256),
        false,
    )
    .expect("load FP16 engine");
    let out16 = eng_fp16.forward_turn(&eng_fp16.kb_slot.load(), &inp, 4, false, None).expect("FP16 T=4");
    let err16 = out16.unit_logits[0]
        .iter()
        .zip(&golden.logits_t4)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(err16 < 2e-3, "FP16 T=4 logit err {err16} >= 2e-3");

    let eng_i8 = DynaReasonEngine::load(
        &root.join("core_int8"),
        &root.join("xianmeng_v30.dkw"),
        Some(&golden.core_sha256),
        false,
    )
    .expect("load INT8 engine");
    let out8 = eng_i8.forward_turn(&eng_i8.kb_slot.load(), &inp, 4, false, None).expect("INT8 T=4");
    let kl8 = kl_div(&golden.logits_t4, &out8.unit_logits[0]);
    assert!(kl8 < 0.01, "INT8 T=4 KL {kl8} >= 0.01");

    // Also verify core/dkw corruption and core_sha256 mismatch interception
    let core = load_and_verify_core(&root.join("core_fp16"), Some(&golden.core_sha256)).unwrap();
    assert!(load_and_verify_dkw_file(&root.join("xianmeng_v30.dkw"), Some(&"0".repeat(64))).is_err());
    let dkwp_raw = fs::read(root.join("patch_cf-sm-01.dkwp")).unwrap();
    let patched = apply_dkwp_patch_bytes(&kb30, &dkwp_raw, Some(&core.manifest.core_sha256)).unwrap();
    assert_ne!(patched.header.kb_sha256, kb30.header.kb_sha256);
    assert!(apply_dkwp_patch_bytes(&patched, &dkwp_raw, None).is_err());
}

fn build_5v5_battle(data: &GameData, seed: u64) -> BattleEngine {
    let classes = [
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Lingxu,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let mut units = Vec::with_capacity(10);
    for (i, &cid) in classes.iter().enumerate() {
        let cls = data.class(cid).expect("class");
        let st_a = compute_character_base_stats(data, cid).expect("stats");
        let st_b = compute_character_base_stats(data, cid).expect("stats");
        units.push(BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamA, slot: i as u8 },
            format!("A-{i}"),
            cid,
            cls.hero_asset_id.clone(),
            st_a,
        ));
        units.push(BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamB, slot: i as u8 },
            format!("B-{i}"),
            cid,
            cls.hero_asset_id.clone(),
            st_b,
        ));
    }
    BattleEngine::new(
        BattleInitState::new(
            seed,
            BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
            seed,
            units,
        ),
        data,
    )
    .expect("create 5v5 battle")
}

#[test]
fn dynareason_battle_policy_legality_fow_timeout_and_file_watch_hotswap() {
    let root = artifacts_dir();
    let data = GameData::load_embedded().expect("load embedded GameData");
    let tmp_dir = std::env::temp_dir().join(format!("dr_watch_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let watched_dkw = tmp_dir.join("active_kb.dkw");
    fs::copy(root.join("xianmeng_v22.dkw"), &watched_dkw).expect("seed v2.2 dkw");

    let engine = DynaReasonEngine::load(&root.join("core_fp16"), &watched_dkw, None, true)
        .expect("load watched engine");
    assert!(!engine.kb_slot.load().header.kb_version.is_empty());
    let kb_v22_sha = engine.kb_slot.load().header.kb_sha256.clone();

    let mut pol_a = DynaReasonPolicy::new(Arc::clone(&engine), DynaReasonPolicyConfig::default());
    let mut pol_b = DynaReasonPolicy::new(Arc::clone(&engine), DynaReasonPolicyConfig::default());
    let mut battle = build_5v5_battle(&data, 20260621);

    // Turn 1 on v2.2: verify 100% legal commands, finite value, non-empty probs
    let view_a1 = PartialBattleView::new(&battle, &data, BattleSide::TeamA, DecisionBudget::realtime_npc(1).with_max_duration_ms(5000));
    let out_a1 = pol_a.decide_team_turn(&view_a1);
    assert!(!out_a1.fallback_triggered);
    assert_eq!(out_a1.illegal_repairs, 0);
    assert_eq!(out_a1.decisions.len(), 5);
    for d in &out_a1.decisions {
        assert!(view_a1.is_command_legal(d.actor, &d.command), "illegal command {:?} for {:?}", d.command, d.actor);
    }

    let view_b1 = PartialBattleView::new(&battle, &data, BattleSide::TeamB, DecisionBudget::realtime_npc(2).with_max_duration_ms(5000));
    let out_b1 = pol_b.decide_team_turn(&view_b1);
    let mut cmds: Vec<(UnitRef, TurnCommand)> = out_a1.into_commands();
    cmds.extend(out_b1.into_commands());
    for (u, c) in cmds {
        battle.submit_command(u, c).expect("submit legal command");
    }
    let res = battle.resolve_turn(&data).expect("resolve turn 1");

    // Tier-2 Fog-of-War observe_turn must update EpisodeFastWeights
    pol_a.observe_turn(BattleSide::TeamA, res.snapshot.turn, &res.events);
    assert_eq!(pol_a.fast_weights().events_written, 1);

    // Timeout circuit breaker (budget_ms = 0) must cleanly fall back with 0 illegal commands
    let view_to = PartialBattleView::new(&battle, &data, BattleSide::TeamA, DecisionBudget::realtime_npc(3).with_max_duration_ms(0));
    let fb = pol_a.decide_team_turn(&view_to);
    assert!(fb.fallback_triggered);
    assert_eq!(fb.illegal_repairs, 0);
    for d in &fb.decisions {
        assert!(view_to.is_command_legal(d.actor, &d.command));
    }

    // Live disk file-watch hot-swap: overwrite watched_dkw with v3.0 (ensure mtime/len change)
    std::thread::sleep(Duration::from_millis(20));
    fs::copy(root.join("xianmeng_v30.dkw"), &watched_dkw).expect("swap to v3.0 dkw");
    let view_a2 = PartialBattleView::new(&battle, &data, BattleSide::TeamA, DecisionBudget::realtime_npc(4).with_max_duration_ms(5000));
    let out_a2 = pol_a.decide_team_turn(&view_a2);
    assert!(!out_a2.fallback_triggered);
    assert!(matches!(pol_a.last_hotswap_result(), HotSwapResult::Swapped { .. }));
    let kb_v30_sha = engine.kb_slot.load().header.kb_sha256.clone();
    assert_ne!(kb_v30_sha, kb_v22_sha);

    // Corrupted file injection: watcher MUST reject & keep active v3.0 KB untouched (0 downtime!)
    std::thread::sleep(Duration::from_millis(20));
    let mut corrupt = fs::read(root.join("xianmeng_v30.dkw")).unwrap();
    let mid = corrupt.len() / 2;
    corrupt[mid] ^= 0xFF;
    fs::write(&watched_dkw, &corrupt).expect("write corrupt dkw");
    let t0 = Instant::now();
    let out_a3 = pol_a.decide_team_turn(&view_a2);
    let _ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(!out_a3.fallback_triggered);
    assert!(matches!(pol_a.last_hotswap_result(), HotSwapResult::RejectedAndKeptActive { .. }));
    assert_eq!(engine.kb_slot.load().header.kb_sha256, kb_v30_sha);
    assert!(engine.kb_slot.rejected_count() >= 1);

    // O(1) rollback cleanly restores v2.2 KB
    let rolled = engine.kb_slot.rollback().expect("rollback to v2.2");
    assert_eq!(rolled.header.kb_sha256, kb_v22_sha);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn dynareason_10v10_pet_battle_and_bounded_rollback_ring() {
    let root = artifacts_dir();
    let data = GameData::load_embedded().expect("load embedded GameData");
    let engine = DynaReasonEngine::load(
        &root.join("core_fp16"),
        &root.join("xianmeng_v22.dkw"),
        None,
        false,
    )
    .expect("load fp16 engine");

    // 1. Bounded O(1) rollback ring: 20 alternating swaps must never grow history past 16.
    let raw_v22 = fs::read(root.join("xianmeng_v22.dkw")).unwrap();
    let raw_v30 = fs::read(root.join("xianmeng_v30.dkw")).unwrap();
    for i in 0..20 {
        let bytes = if i % 2 == 0 { &raw_v30 } else { &raw_v22 };
        engine.kb_slot.swap_dkw_bytes(bytes).expect("swap");
    }
    let mut rollbacks = 0usize;
    while engine.kb_slot.rollback().is_ok() {
        rollbacks += 1;
    }
    assert_eq!(rollbacks, 16, "rollback ring must stay bounded at 16 snapshots");
    engine.kb_slot.swap_dkw_bytes(&raw_v30).expect("restore v3.0");

    // 2. Full 10v10 (5 heroes + 5 pets per side) battle legality & zero-repair decision check.
    let classes = [
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Lingxu,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let pet_arch = data.pets.archetypes.first().expect("at least one pet archetype");
    let mut units = Vec::with_capacity(20);
    for (i, &cid) in classes.iter().enumerate() {
        let cls = data.class(cid).expect("class");
        let st = compute_character_base_stats(&data, cid).expect("stats");
        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            units.push(BattleUnitInit::hero(
                UnitRef { side, slot: i as u8 },
                format!("{side:?}-H{i}"),
                cid,
                cls.hero_asset_id.clone(),
                st,
            ));
            let pet_unit = BattleUnitInit::pet(
                UnitRef { side, slot: (5 + i) as u8 },
                format!("{side:?}-P{i}"),
                pet_arch.asset_id.clone(),
                st,
            )
            .with_pet_meta(pet_arch.id.clone(), pet_arch.traits.clone())
            .with_pet_skills(vec!["p_perception".into(), "p_exorcism".into()]);
            units.push(pet_unit);
        }
    }
    let battle = BattleEngine::new(
        BattleInitState::new(
            20261010,
            BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
            20261010,
            units,
        ),
        &data,
    )
    .expect("create 10v10 battle");

    let mut pol = DynaReasonPolicy::new(Arc::clone(&engine), DynaReasonPolicyConfig::default());
    let view = PartialBattleView::new(
        &battle,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(10).with_max_duration_ms(5000),
    );
    let out = pol.decide_team_turn(&view);
    assert!(!out.fallback_triggered);
    assert_eq!(out.illegal_repairs, 0);
    assert_eq!(out.decisions.len(), 10, "all 10 TeamA heroes+pets must receive decisions");
    for d in &out.decisions {
        assert!(view.is_command_legal(d.actor, &d.command));
    }
}
