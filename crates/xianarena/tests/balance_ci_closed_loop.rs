use std::fs;
use std::path::{Path, PathBuf};

use game_data::GameData;
use xianarena::balance::neural_ci::{
    run_balance_regression_ci, BalanceCiConfig, PolicySuiteMember,
};
use xianarena::balance::patch::load_patch_from_file;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn strong_model_plus_exploiter_balance_ci_catches_overtuned_patch_and_passes_balanced_tuning() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let champ = root.join("data/models/league_psro_v1/main_agent_fp32.xamodel");
    let exp = root.join("data/models/league_psro_v1/main_exploiter_fp32.xamodel");
    assert!(champ.exists(), "missing PSRO champion");
    assert!(exp.exists(), "missing PSRO exploiter");

    let bad_patch = load_patch_from_file(&root.join("patches/ci_overtuned_burst_test.toml"))
        .expect("load overtuned patch");
    let good_patch = load_patch_from_file(&root.join("patches/ci_balanced_tuning_v1.toml"))
        .expect("load balanced patch");

    let b_pair = 8usize;
    let ab_n = 24usize;

    // 1. Negative test: Overtuned burst/speed patch MUST be caught & REJECTED by CI gates!
    let bad_out = std::env::temp_dir().join("xianarena_test_ci_overtuned");
    let _ = fs::remove_dir_all(&bad_out);
    let bad_cfg = BalanceCiConfig {
        champion_model_path: champ.clone(),
        exploiter_model_path: exp.clone(),
        policy_suite: vec![
            PolicySuiteMember::Rule,
            PolicySuiteMember::Model,
            PolicySuiteMember::Exploiter,
        ],
        battles_per_pair: b_pair,
        ab_battles: ab_n,
        enable_fast_adapt: false,
        fast_adapt_steps: 0,
        out_dir: bad_out.clone(),
        ..BalanceCiConfig::default()
    };
    let bad_rep = run_balance_regression_ci(&data, &bad_patch, &bad_cfg).expect("run bad ci");
    println!(
        "[CI Negative Gate] patch={} | ci_passed={} | A/B Rule={:.1}% Model={:.1}% | L1={:.3}",
        bad_rep.patch_id,
        bad_rep.ci_passed,
        bad_rep.ab_audit.rule_patched_vs_base_wr_pct,
        bad_rep.ab_audit.model_patched_vs_base_wr_pct,
        bad_rep.semantic_catalog_l1_delta
    );
    assert!(
        !bad_rep.ci_passed,
        "Overtuned +45% weapon/+50% speed/+55% burst patch MUST be blocked by Balance CI!"
    );
    assert!(bad_rep.semantic_catalog_l1_delta > 0.25);
    assert!(bad_out.join("balance_ci_report.html").exists());
    let _ = fs::remove_dir_all(&bad_out);

    // 2. Positive test: Calibrated balanced tuning patch MUST PASS ALL 6 CI gates across Rule + Model + Exploiter!
    let good_out = std::env::temp_dir().join("xianarena_test_ci_balanced");
    let _ = fs::remove_dir_all(&good_out);
    let good_cfg = BalanceCiConfig {
        champion_model_path: champ,
        exploiter_model_path: exp,
        policy_suite: vec![
            PolicySuiteMember::Rule,
            PolicySuiteMember::Model,
            PolicySuiteMember::Exploiter,
        ],
        battles_per_pair: b_pair,
        ab_battles: ab_n,
        enable_fast_adapt: false,
        fast_adapt_steps: 0,
        out_dir: good_out.clone(),
        ..BalanceCiConfig::default()
    };
    let good_rep = run_balance_regression_ci(&data, &good_patch, &good_cfg).expect("run good ci");
    println!(
        "[CI Positive Gate] patch={} | ci_passed={} | A/B Rule={:.1}% Model={:.1}% | ExpMax={:.1}%",
        good_rep.patch_id,
        good_rep.ci_passed,
        good_rep.ab_audit.rule_patched_vs_base_wr_pct,
        good_rep.ab_audit.model_patched_vs_base_wr_pct,
        good_rep.exploiter_max_wr_pct
    );
    assert!(
        good_rep.ci_passed,
        "Balanced tuning patch must PASS all CI gates, failed: {:?}",
        good_rep
            .gate_checks
            .iter()
            .filter(|g| !g.passed)
            .collect::<Vec<_>>()
    );
    assert!(good_out.join("balance_ci_report.json").exists());
    assert!(good_out.join("balance_ci_report.md").exists());
    let html = fs::read_to_string(good_out.join("balance_ci_report.html")).expect("read html");
    assert!(html.contains("<svg") && html.contains("PASS"));
    let _ = fs::remove_dir_all(&good_out);
}
