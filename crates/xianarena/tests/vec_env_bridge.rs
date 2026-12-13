use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use game_data::GameData;
use xianarena::ml::{
    DomainRandConfig, VecBattleEnvManager, VecEnvConfig, VecOpponentKind, ENTITY_DIM,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn pick_first_legal_actions(
    batch_slots: usize,
    catalog_size: usize,
    lcat: &[u8],
    ltgt: &[u8],
) -> Vec<i32> {
    let mut actions = vec![0i32; batch_slots * 10 * 2];
    for b in 0..batch_slots {
        for s in 0..10usize {
            let c_off = (b * 10 + s) * catalog_size;
            let t_off = (b * 10 + s) * 20;
            let cat = (0..catalog_size)
                .find(|&ci| lcat[c_off + ci] != 0)
                .unwrap_or(1) as i32;
            let tgt = (0..20)
                .find(|&ti| ltgt[t_off + ti] != 0)
                .unwrap_or(s) as i32;
            actions[(b * 10 + s) * 2] = cat;
            actions[(b * 10 + s) * 2 + 1] = tgt;
        }
    }
    actions
}

#[test]
fn vec_env_determinism_zero_leakage_domain_rand_and_sanitization() {
    let data = GameData::load_embedded().expect("embedded GameData");

    // 1. Determinism: identical seed + identical actions => bit-identical tensors & outcomes
    let cfg = VecEnvConfig {
        num_envs: 8,
        seed: 20262101,
        opponent: VecOpponentKind::BothSidesSelfPlay,
        domain_rand: DomainRandConfig {
            randomize_comps: true,
            randomize_tiers: true,
            include_low_tiers: true,
            stat_jitter_pct: 0.08,
            max_turns: 16,
            shaped_reward_weight: 0.15,
        },
    };
    let mut mgr1 = VecBattleEnvManager::new(data.clone(), cfg.clone()).expect("mgr1");
    let mut mgr2 = VecBattleEnvManager::new(data.clone(), cfg).expect("mgr2");

    let mut b1 = mgr1.reset(20262101);
    let mut b2 = mgr2.reset(20262101);
    assert_eq!(b1.batch_slots, 16);
    assert_eq!(b1.global_ctx, b2.global_ctx);
    assert_eq!(b1.partial_entities, b2.partial_entities);
    assert_eq!(b1.omniscient_entities, b2.omniscient_entities);
    assert_eq!(b1.legal_catalog_mask, b2.legal_catalog_mask);

    // Check Domain Randomization: different envs have distinct hero max_hp/spd tensors
    let e0_hp = b1.partial_entities[16];
    let e2_hp = b1.partial_entities[2 * 20 * ENTITY_DIM + 16];
    let e4_hp = b1.partial_entities[4 * 20 * ENTITY_DIM + 16];
    assert!(
        (e0_hp - e2_hp).abs() > 1e-4 || (e0_hp - e4_hp).abs() > 1e-4,
        "Domain Randomization must produce distinct hero stats across parallel envs"
    );

    // Check strict zero-leakage across all 16 batch slots
    for b in 0..b1.batch_slots {
        for enemy_row in 10..20usize {
            let base = (b * 20 + enemy_row) * ENTITY_DIM;
            for ch in 18..28usize {
                assert_eq!(
                    b1.partial_entities[base + ch],
                    0.0,
                    "FOG LEAK in VecBattleEnv slot {b} row {enemy_row} ch {ch}"
                );
            }
            assert_eq!(b1.partial_entities[base + 56], 0.0);
        }
    }

    let mut total_dones = 0usize;
    for _ in 0..20 {
        let act = pick_first_legal_actions(
            b1.batch_slots,
            b1.catalog_size,
            &b1.legal_catalog_mask,
            &b1.legal_target_mask,
        );
        b1 = mgr1.step(&act);
        b2 = mgr2.step(&act);
        assert_eq!(b1.global_ctx, b2.global_ctx);
        assert_eq!(b1.partial_entities, b2.partial_entities);
        assert_eq!(b1.rewards, b2.rewards);
        assert_eq!(b1.dones, b2.dones);
        assert_eq!(b1.outcomes, b2.outcomes);
        assert_eq!(b1.total_illegal_repairs, 0);
        total_dones += b1.dones.iter().filter(|&&d| d == 1).count();
    }
    assert!(
        total_dones >= 8,
        "expected auto-reset episode completions during 20-step rollout, got {total_dones}"
    );

    // 2. Illegal action stress test: garbage/out-of-bounds actions never crash and cleanly repair
    let garbage = vec![-999i32; b1.batch_slots * 10 * 2];
    let b_rep = mgr1.step(&garbage);
    assert!(
        b_rep.total_illegal_repairs > 0,
        "garbage actions must trigger sanitizer repair counter"
    );
    assert!(b_rep.rewards.iter().all(|r| r.is_finite()));

    // 3. Hot-swap opponent modes (Calibrated -> Neural checkpoint if present)
    mgr1.set_opponent(VecOpponentKind::CalibratedUtility)
        .expect("switch to calibrated");
    assert_eq!(mgr1.batch_slots(), 8);
    let b_cal = mgr1.reset(999);
    assert_eq!(b_cal.batch_slots, 8);
    let act_cal = pick_first_legal_actions(
        b_cal.batch_slots,
        b_cal.catalog_size,
        &b_cal.legal_catalog_mask,
        &b_cal.legal_target_mask,
    );
    let b_cal_next = mgr1.step(&act_cal);
    assert_eq!(b_cal_next.batch_slots, 8);

    // 4. Rust-side multi-env throughput sanity check
    let t0 = Instant::now();
    let mut b_perf = b_cal_next;
    let perf_steps = 16usize;
    for _ in 0..perf_steps {
        let a = pick_first_legal_actions(
            b_perf.batch_slots,
            b_perf.catalog_size,
            &b_perf.legal_catalog_mask,
            &b_perf.legal_target_mask,
        );
        b_perf = mgr1.step(&a);
    }
    let elapsed = t0.elapsed().as_secs_f64().max(1e-6);
    let unit_steps_per_sec = (perf_steps * b_perf.batch_slots * 10) as f64 / elapsed;
    println!(
        "[Rust VecBattleEnvManager (8 envs vs Calibrated)] {:.0} unit-steps/sec",
        unit_steps_per_sec
    );
}

#[test]
fn rust_python_xavec001_binary_bridge_roundtrip_and_hotswap() {
    let root = workspace_root();
    let py_script = root.join("ml/combat_model/vec_env.py");
    assert!(py_script.exists(), "missing {}", py_script.display());

    // Use Cargo's freshly built xianarena binary for the active profile
    let bin_path = PathBuf::from(env!("CARGO_BIN_EXE_xianarena"));
    assert!(bin_path.exists(), "missing xianarena bin: {}", bin_path.display());

    // Inline Python integration verification exercising reset, step, zero-leakage,
    // hot-swapping opponent -> neural checkpoint -> self-play, and throughput benchmark!
    let py_code = r#"
import json, sys
from pathlib import Path
import numpy as np

sys.path.insert(0, sys.argv[1])
from ml.combat_model.vec_env import VecBattleEnv, sample_fast_legal_actions, benchmark_vec_env

bin_path = Path(sys.argv[2])
model_path = Path(sys.argv[1]) / "data/models/pretrained_v1/model_fp32.xamodel"
rng = np.random.default_rng(20262121)

with VecBattleEnv(num_envs=8, opponent="self-play", stat_jitter=0.05, max_turns=16, seed=20262121, binary_path=bin_path) as env:
    obs0 = env.reset(20262121)
    assert obs0["global_ctx"].shape == (16, 16)
    assert obs0["partial_entities"].shape == (16, 20, 64)
    assert obs0["omniscient_entities"].shape == (16, 20, 64)
    assert obs0["legal_catalog_mask"].shape == (16, 10, 77)
    # Zero Fog-of-War leakage check on Python side
    assert float(np.max(np.abs(obs0["partial_entities"][:, 10:, 18:28]))) == 0.0
    assert float(np.max(np.abs(obs0["omniscient_entities"][:, 10:, 18:28]))) > 0.0

    # Determinism over IPC
    acts = sample_fast_legal_actions(obs0["legal_catalog_mask"], obs0["legal_target_mask"], rng)
    obs1 = env.step(acts)
    rewards1 = obs1["rewards"].copy()
    ent1 = obs1["partial_entities"].copy()

    env.reset(20262121)
    obs1_b = env.step(acts)
    assert np.array_equal(rewards1, obs1_b["rewards"])
    assert np.array_equal(ent1, obs1_b["partial_entities"])

    # Hot-swap opponent to calibrated + neural checkpoint + domain rand update
    env.set_domain_rand(stat_jitter_pct=0.08, max_turns=18)
    env.set_opponent("calibrated")
    obs_c = env.reset(777)
    assert obs_c["global_ctx"].shape == (8, 16)
    acts_c = sample_fast_legal_actions(obs_c["legal_catalog_mask"], obs_c["legal_target_mask"], rng)
    obs_c2 = env.step(acts_c)
    assert obs_c2["global_ctx"].shape == (8, 16)

    if model_path.exists():
        env.set_opponent("neural", model_path=model_path)
        obs_n = env.reset(888)
        acts_n = sample_fast_legal_actions(obs_n["legal_catalog_mask"], obs_n["legal_target_mask"], rng)
        obs_n2 = env.step(acts_n)
        assert obs_n2["global_ctx"].shape == (8, 16)

bench = benchmark_vec_env(num_envs=16, steps=20, opponent="self-play", binary_path=bin_path)
print(json.dumps(bench))
assert bench["unit_decision_steps_per_sec"] > 500
assert bench["rss_delta_mb"] < 32.0
"#;

    let out = Command::new("python3")
        .arg("-c")
        .arg(py_code)
        .arg(&root)
        .arg(&bin_path)
        .output()
        .expect("run python3 vec_env IPC test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    println!("[Rust<->Python XAVEC001 IPC Bridge]\n{stdout}\n{stderr}");
    assert!(
        out.status.success(),
        "Python VecBattleEnv IPC test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}
