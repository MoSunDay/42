use std::path::PathBuf;

use game_data::GameData;
use xianarena::scenario::{builtin_scenarios, resolve_scenario, run_scenario};

#[test]
fn all_twelve_builtin_scenarios_execute_cleanly_and_verify_replays() {
    let data = GameData::load_embedded().unwrap();
    let presets = builtin_scenarios();
    assert_eq!(presets.len(), 12, "must provide 12 built-in combat scenarios");

    for spec in &presets {
        let (report, _) = run_scenario(&data, spec, Some(4), None)
            .unwrap_or_else(|e| panic!("scenario '{}' failed: {e}", spec.id));
        assert_eq!(report.batch.battles_simulated, 4);
        assert_eq!(report.batch.replays_verified, spec.verify_replays.min(4));
        assert!(report.batch.avg_turns >= 1.0);
        assert!(report.render_markdown().contains(&spec.id));
    }
}

#[test]
fn declarative_toml_scenario_loads_runs_and_writes_json_and_markdown_artifacts() {
    let data = GameData::load_embedded().unwrap();
    let toml_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("scenarios")
        .join("guild_war_safe_lv6.toml");
    let spec = resolve_scenario(toml_path.to_str().unwrap()).expect("load TOML scenario");
    assert_eq!(spec.id, "custom_guild_war_safe6");
    assert!(spec.mirror_swap);

    let (report, _) = run_scenario(&data, &spec, Some(6), Some(998877)).expect("run TOML scenario");
    assert_eq!(report.batch.battles_simulated, 6);
    assert_eq!(report.batch.replays_verified, 2);

    // Determinism check: identical seed produces bit-identical report
    let (report2, _) =
        run_scenario(&data, &spec, Some(6), Some(998877)).expect("rerun TOML scenario");
    assert_eq!(report.spec_a_wins, report2.spec_a_wins);
    assert_eq!(report.spec_b_wins, report2.spec_b_wins);
    assert_eq!(report.batch.avg_turns, report2.batch.avg_turns);

    // Artifact writing check
    let out_dir = std::env::temp_dir().join("xianarena_test_scenario_out");
    report.write_artifacts(&out_dir).expect("write report artifacts");
    assert!(out_dir.join("custom_guild_war_safe6_report.json").exists());
    assert!(out_dir.join("custom_guild_war_safe6_report.md").exists());
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn heterogeneous_policy_and_tier_gradients_match_expected_ordering() {
    let data = GameData::load_embedded().unwrap();

    // 1. UtilityGuildWar must dominate RandomLegal baseline (>= 90% winrate)
    let sanity = resolve_scenario("ai_vs_random_sanity").unwrap();
    let (r_sanity, _) = run_scenario(&data, &sanity, Some(16), None).unwrap();
    assert!(
        r_sanity.spec_a_winrate_pct >= 90.0,
        "UtilityGuildWar must dominate RandomLegal, got {:.2}%",
        r_sanity.spec_a_winrate_pct
    );

    // 2. Potential Lv8 (SpecB) must significantly beat Safe Lv6 (SpecA) under mirror-swap CRN
    let cross = resolve_scenario("cross_tier_safe6_vs_pot8").unwrap();
    let (r_cross, _) = run_scenario(&data, &cross, Some(16), None).unwrap();
    assert!(
        r_cross.spec_a_winrate_pct < 35.0,
        "Safe Lv6 should clearly lose to Potential Lv8 (+22% + Grade S), got {:.2}%",
        r_cross.spec_a_winrate_pct
    );
}
