use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use game_data::GameData;
use xianarena::ml::{
    evaluate_neural_h2h_crn, NeuralCombatPolicy, NeuralPolicyMode, XamodelRuntime,
};
use xianarena::search::evaluate_puzzle_suite_with_factory;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn selfplay_ppo_v2_rl_beats_v1_sl_and_reduces_puzzle_q_loss() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let sl_path = root.join("data/models/pretrained_v1/model_fp32.xamodel");
    let rl_dir = root.join("data/models/rl_ppo_v1");
    let rl_path = rl_dir.join("model_fp32.xamodel");
    assert!(sl_path.exists(), "missing v1-SL: {}", sl_path.display());
    assert!(rl_path.exists(), "missing v2-RL: {}", rl_path.display());
    assert!(rl_dir.join("model_int8.xamodel").exists());
    assert!(rl_dir.join("model.onnx").exists());
    assert!(rl_dir.join("metrics_curve.jsonl").exists());

    // 1. Validate training curve integrity (finite KL/entropy/value losses & reward annealing -> 0.0)
    let curve_txt = fs::read_to_string(rl_dir.join("metrics_curve.jsonl"))
        .expect("read metrics_curve.jsonl");
    let rows: Vec<serde_json::Value> = curve_txt
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid jsonl row"))
        .collect();
    assert!(rows.len() >= 10, "expected >= 10 PPO iterations logged");
    let first_sh = rows.first().unwrap()["shaped_weight"].as_f64().unwrap();
    let last_sh = rows.last().unwrap()["shaped_weight"].as_f64().unwrap();
    assert!(
        first_sh > 0.10 && last_sh <= 0.01,
        "progressive reward annealing must decay shaped_weight from >0.10 to ~0.0 (got {first_sh} -> {last_sh})"
    );
    let last_kl = rows.last().unwrap()["kl_loss"].as_f64().unwrap();
    assert!(
        last_kl.is_finite() && last_kl < 0.5,
        "KL regularization must stay controlled, got {last_kl}"
    );

    // 2. Verify v2-RL weights genuinely differ from v1-SL
    assert_ne!(
        fs::read(&sl_path).unwrap(),
        fs::read(&rl_path).unwrap(),
        "v2-RL checkpoint must differ from v1-SL"
    );

    // 3. Head-to-head 10v10 Mirror CRN: v2-RL vs v1-SL (DirectAr) must achieve >= 60.0% WR!
    let battles = if cfg!(debug_assertions) { 32usize } else { 64usize };
    let h2h_sl = evaluate_neural_h2h_crn(
        &data,
        &rl_path,
        &sl_path.display().to_string(),
        NeuralPolicyMode::DirectAr,
        battles,
        20262288,
    )
    .expect("h2h v2-RL vs v1-SL");
    println!(
        "[v2-RL vs v1-SL DirectAr | {} battles] WR={:.2}% (Elo Δ {:+.1})",
        h2h_sl.battles, h2h_sl.model_a_winrate_pct, h2h_sl.elo_delta
    );
    assert!(
        h2h_sl.model_a_winrate_pct >= 60.0,
        "v2-RL must beat v1-SL with >= 60.0% WR, got {:.2}%",
        h2h_sl.model_a_winrate_pct
    );

    // 4. Verify v2-RL vs Legacy & Calibrated baselines (PolicyValue)
    let h2h_leg = evaluate_neural_h2h_crn(
        &data,
        &rl_path,
        "legacy",
        NeuralPolicyMode::NeuralPolicyValue,
        battles,
        20262290,
    )
    .expect("h2h v2-RL vs legacy");
    println!(
        "[v2-RL vs Legacy PolicyValue | {} battles] WR={:.2}% (Elo Δ {:+.1})",
        h2h_leg.battles, h2h_leg.model_a_winrate_pct, h2h_leg.elo_delta
    );
    assert!(
        h2h_leg.model_a_winrate_pct >= 62.5,
        "v2-RL must maintain strong winrate vs Legacy, got {:.2}%",
        h2h_leg.model_a_winrate_pct
    );

    // 5. Verify 60-Puzzle Q-loss improved relative to v1-SL (0.0430)
    let rt_rl = Arc::new(XamodelRuntime::load(&rl_path).expect("load v2-RL"));
    let data_cl = data.clone();
    let pz_limit = if cfg!(debug_assertions) { Some(24) } else { None };
    let pz_rep = evaluate_puzzle_suite_with_factory(
        &data,
        "v2-RL SelfPlay-PPO",
        move || {
            Box::new(NeuralCombatPolicy::new(
                "v2_rl_ppo",
                Arc::clone(&rt_rl),
                &data_cl,
                NeuralPolicyMode::NeuralPolicyValue,
            ))
        },
        pz_limit,
        20261515,
    );
    println!(
        "[v2-RL Puzzles ({})] Top-1={:.2}% | Q-loss={:.4}",
        pz_rep.total_puzzles, pz_rep.top1_hit_rate_pct, pz_rep.mean_q_loss
    );
    if pz_limit.is_none() {
        assert!(
            pz_rep.mean_q_loss < 0.0430,
            "v2-RL 60-puzzle Q-loss must improve below v1-SL (0.0430), got {:.4}",
            pz_rep.mean_q_loss
        );
        assert!(
            pz_rep.top1_hit_rate_pct >= 91.67,
            "v2-RL 60-puzzle Top-1 must stay >= 91.67%, got {:.2}%",
            pz_rep.top1_hit_rate_pct
        );
    } else {
        assert!(pz_rep.top1_hit_rate_pct >= 87.5);
    }
}
