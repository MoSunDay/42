use std::fs;

use game_ai::{CombatProfile, UtilityWeights};
use game_data::GameData;
use xianarena::arena::ArenaMatchConfig;
use xianarena::dataset::mining::{
    calibrate_utility_weights, mine_trajectories, CalibrationConfig,
};
use xianarena::dataset::recorder::record_match_trajectory;
use xianarena::dataset::schema::compute_game_data_fingerprint;
use xianarena::loadout::{GearTierPreset, TeamCompPreset};

#[test]
fn tactical_pattern_miner_extracts_all_seven_human_pet_patterns_and_renders_report() {
    let data = GameData::load_embedded().unwrap();
    let fp = compute_game_data_fingerprint(&data);
    let mut trajs = Vec::new();
    for i in 0..6u64 {
        let mcfg = ArenaMatchConfig::guild_war(
            i + 1,
            2026_1150 + i * 197,
            TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::SafeLv6),
            TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::SafeLv6),
        );
        let (traj, _) = record_match_trajectory(
            &data,
            &mcfg,
            "mining_test",
            "safe_lv6",
            &fp,
            0.96,
            false,
        )
        .unwrap();
        trajs.push(traj);
    }

    let rep = mine_trajectories("test_batch", &trajs);
    assert_eq!(rep.battles_analyzed, 6);
    assert_eq!(rep.patterns.len(), 7);
    assert!(rep.patterns.iter().any(|p| p.id == "pet_hero_focus_kill"));
    assert!(rep
        .patterns
        .iter()
        .any(|p| p.id == "anti_pattern_medicine_resistance_waste" && p.is_anti_pattern));
    let md = rep.render_markdown();
    assert!(md.contains("人宠协同战术模式"));
}

#[test]
fn offline_calibration_discovers_utility_weights_outperforming_legacy_baseline_significantly() {
    let data = GameData::load_embedded().unwrap();

    // Ensure UtilityWeights round-trips cleanly via TOML & JSON
    let w = UtilityWeights::calibrated_v1();
    let w_toml = toml::to_string_pretty(&w).unwrap();
    let parsed: UtilityWeights = toml::from_str(&w_toml).unwrap();
    assert_eq!(parsed, w);

    let cfg = CalibrationConfig {
        tier: GearTierPreset::SafeLv6,
        profile: CombatProfile::GuildWarAllIn,
        max_turns: 26,
        generations: 2,
        population_size: 6,
        eval_battles: 24,
        validation_battles: 96,
        seed: 2026_1188,
    };

    let report = calibrate_utility_weights(&data, &cfg).expect("calibration must succeed");
    assert!(report.candidates_evaluated >= 12);
    assert!(
        report.held_out_winrate_delta.candidate_mean >= 58.0,
        "calibrated UtilityWeights must achieve >= 58% held-out WR vs legacy baseline, got {:.2}% (Δ{:+.2}%, p={:.4})",
        report.held_out_winrate_delta.candidate_mean,
        report.held_out_winrate_delta.delta_mean,
        report.held_out_winrate_delta.p_value,
    );
    assert!(
        report.held_out_winrate_delta.p_value < 0.05,
        "calibrated lift must be statistically significant (p < 0.05), got p={:.4}",
        report.held_out_winrate_delta.p_value
    );
    assert!(
        report.calibrated_med_waste_per_battle <= report.baseline_med_waste_per_battle + 0.05,
        "medicine resistance waste must not regress"
    );

    let out_dir = std::env::temp_dir().join("xianarena_test_calibrate_out");
    report.write_artifacts(&out_dir).unwrap();
    assert!(out_dir.join("calibrated_utility_weights.toml").exists());
    assert!(out_dir.join("calibration_report.md").exists());
    let _ = fs::remove_dir_all(&out_dir);
}
