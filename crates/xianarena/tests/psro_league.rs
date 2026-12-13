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
fn psro_three_generation_league_bounds_exploitability_and_prevents_forgetting() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let league_dir = root.join("data/models/league_psro_v1");
    let main_path = league_dir.join("main_agent_fp32.xamodel");
    let me_path = league_dir.join("main_exploiter_fp32.xamodel");
    let le_path = league_dir.join("league_exploiter_fp32.xamodel");
    let sl_path = root.join("data/models/pretrained_v1/model_fp32.xamodel");

    assert!(main_path.exists(), "missing main_agent_fp32.xamodel");
    assert!(me_path.exists(), "missing main_exploiter_fp32.xamodel");
    assert!(le_path.exists(), "missing league_exploiter_fp32.xamodel");
    assert!(league_dir.join("main_agent_int8.xamodel").exists());
    assert!(league_dir.join("main_agent.onnx").exists());
    assert!(league_dir.join("league_payoff_matrix.json").exists());
    assert!(league_dir.join("psro_report.json").exists());
    assert!(league_dir.join("psro_report.md").exists());

    // 1. Validate 3-generation closed-loop league & Nash payoff matrix integrity
    let rep: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(league_dir.join("psro_report.json")).expect("read psro_report.json"),
    )
    .expect("parse psro_report.json");
    let payoff: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(league_dir.join("league_payoff_matrix.json"))
            .expect("read league_payoff_matrix.json"),
    )
    .expect("parse league_payoff_matrix.json");

    assert_eq!(rep["generations"].as_u64().unwrap(), 3);
    let league_size = rep["league_size"].as_u64().unwrap() as usize;
    assert_eq!(league_size, 11, "expected 2 anchors + 3x3 league agents = 11");

    let nash_w = payoff["nash_weights"].as_array().unwrap();
    assert_eq!(nash_w.len(), league_size);
    let nash_sum: f64 = nash_w.iter().map(|v| v.as_f64().unwrap()).sum();
    assert!(
        (nash_sum - 1.0).abs() < 1e-2,
        "Nash equilibrium weights must sum to 1.0, got {nash_sum}"
    );
    let saddle_gap = payoff["nash_saddle_gap"].as_f64().unwrap();
    assert!(
        saddle_gap < 0.05,
        "MWU Nash saddle-point gap must converge tightly, got {saddle_gap}"
    );

    // Check champion standings across the entire 11-agent league (zero fatal blind spots!)
    let champ_id = rep["champion_main_id"].as_str().unwrap();
    let standings = rep["member_standings"].as_array().unwrap();
    let champ = standings
        .iter()
        .find(|m| m["member_id"].as_str() == Some(champ_id))
        .expect("champion present in standings");
    let mean_league_wr = champ["mean_league_wr_pct"].as_f64().unwrap();
    let worst_league_wr = champ["worst_league_wr_pct"].as_f64().unwrap();
    let exploitability = champ["exploitability"].as_f64().unwrap();
    println!(
        "[PSRO Champion {champ_id}] Elo={:.1} | League Mean WR={mean_league_wr:.1}% | Worst WR={worst_league_wr:.1}% | Exploitability={exploitability:.3}",
        champ["elo"].as_f64().unwrap()
    );
    assert!(
        mean_league_wr >= 55.0,
        "PSRO Champion must achieve >= 55% mean league WR, got {mean_league_wr:.2}%"
    );
    assert!(
        worst_league_wr >= 40.0 && exploitability <= 0.10,
        "PSRO Champion must have no severe exploiter vulnerability (worst={worst_league_wr:.2}%, expl={exploitability:.4})"
    );

    // 2. Live Rust verification: Main Agent beats v1-SL (no forgetting!) AND holds firm vs Exploiters
    let battles = if cfg!(debug_assertions) { 16usize } else { 32usize };
    let h2h_sl = evaluate_neural_h2h_crn(
        &data,
        &main_path,
        &sl_path.display().to_string(),
        NeuralPolicyMode::DirectAr,
        battles,
        20262392,
    )
    .expect("main vs v1-SL");
    let h2h_me = evaluate_neural_h2h_crn(
        &data,
        &main_path,
        &me_path.display().to_string(),
        NeuralPolicyMode::DirectAr,
        battles,
        20262393,
    )
    .expect("main vs main_exploiter");
    let h2h_le = evaluate_neural_h2h_crn(
        &data,
        &main_path,
        &le_path.display().to_string(),
        NeuralPolicyMode::DirectAr,
        battles,
        20262394,
    )
    .expect("main vs league_exploiter");
    println!(
        "[Rust Live Verify ({battles} battles)] Main vs v1-SL={:.1}% | vs MainExploiter={:.1}% | vs LeagueExploiter={:.1}%",
        h2h_sl.model_a_winrate_pct, h2h_me.model_a_winrate_pct, h2h_le.model_a_winrate_pct
    );
    assert!(
        h2h_sl.model_a_winrate_pct >= 56.0,
        "Main Agent must not forget how to beat v1-SL, got {:.1}%",
        h2h_sl.model_a_winrate_pct
    );
    assert!(
        h2h_me.model_a_winrate_pct >= 40.0 && h2h_le.model_a_winrate_pct >= 40.0,
        "Main Agent must defend robustly against final-gen Exploiters"
    );

    // 3. Preserve elite tactical endgame competency on puzzles
    let rt_main = Arc::new(XamodelRuntime::load(&main_path).expect("load main_agent"));
    let data_cl = data.clone();
    let pz_limit = if cfg!(debug_assertions) { Some(20) } else { None };
    let pz_rep = evaluate_puzzle_suite_with_factory(
        &data,
        "PSRO Champion MainAgent",
        move || {
            Box::new(NeuralCombatPolicy::new(
                "psro_main",
                Arc::clone(&rt_main),
                &data_cl,
                NeuralPolicyMode::NeuralPolicyValue,
            ))
        },
        pz_limit,
        20261515,
    );
    println!(
        "[PSRO Champion Puzzles ({})] Top-1={:.2}% | Q-loss={:.4}",
        pz_rep.total_puzzles, pz_rep.top1_hit_rate_pct, pz_rep.mean_q_loss
    );
    assert!(pz_rep.top1_hit_rate_pct >= 88.0);
}
