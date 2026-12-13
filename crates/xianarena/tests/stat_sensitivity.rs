use game_data::GameData;
use xianarena::balance::sensitivity::{
    run_sensitivity_scan, PerturbStat, SensitivityConfig,
};
use xianarena::loadout::GearTierPreset;
use xianarena::scenario::resolve_scenario;

#[test]
fn sensitivity_scan_covers_ten_stats_four_classes_speed_breakpoints_and_potential_curve() {
    let data = GameData::load_embedded().unwrap();
    let sc = resolve_scenario("guild_war_safe_lv6").unwrap();

    let cfg = SensitivityConfig {
        tiers: vec![GearTierPreset::SafeLv6, GearTierPreset::PotentialLv8],
        perturb_pcts: vec![10.0, 20.0],
        class_matrix_budget_pct: 12.0,
        speed_deltas_team: vec![-45, -15, 0, 15, 45],
        speed_deltas_sealer: vec![-30, 0, 30],
        run_class_matrix: true,
        run_speed_breakpoints: true,
        run_potential_curve: true,
        battles_per_point: 32,
        seed: 2026_6100,
    };

    let report = run_sensitivity_scan(&data, &sc, &cfg).expect("sensitivity scan must succeed");

    // 1. Multi-tier 10-stat marginal elasticity coverage
    assert_eq!(report.tier_elasticities.len(), 2);
    for ts in &report.tier_elasticities {
        assert_eq!(ts.stats.len(), PerturbStat::ALL.len());
        let spd = ts
            .stats
            .iter()
            .find(|s| s.stat == PerturbStat::Spd)
            .expect("spd elasticity present");
        assert!(
            spd.headline_delta_wr_per_1pct > 0.3,
            "speed must exhibit clear positive winrate elasticity on {}, got {}",
            ts.tier_label,
            spd.headline_delta_wr_per_1pct
        );
        assert!(spd.delta_wr_per_1_gem_level.is_some());
    }

    // 2. Per-class x 10-stat elasticity matrix & equivalent weight tables
    assert_eq!(report.class_matrix.len(), 4 * 10);
    assert_eq!(report.class_equiv_weights.len(), 4);
    for eq in &report.class_equiv_weights {
        assert_eq!(eq.equivalents.len(), 10);
    }

    // 3. Speed breakpoint curve: Turn-1 first-hero initiative & winrate rise monotonically -45 -> 0 -> +45
    let sb = report
        .speed_breakpoints
        .as_ref()
        .expect("speed breakpoints present");
    assert_eq!(sb.team_curve.len(), 5);
    assert_eq!(sb.sealer_curve.len(), 3);
    let m45 = sb.team_curve.iter().find(|p| p.speed_delta == -45).unwrap();
    let z0 = sb.team_curve.iter().find(|p| p.speed_delta == 0).unwrap();
    let p45 = sb.team_curve.iter().find(|p| p.speed_delta == 45).unwrap();
    assert_eq!(z0.winrate_delta.delta_mean, 0.0);
    assert!(
        m45.first_turn_lead_rate_pct < z0.first_turn_lead_rate_pct
            && z0.first_turn_lead_rate_pct < p45.first_turn_lead_rate_pct,
        "Turn-1 hero initiative must rise strictly with speed: -45={:.1}% 0={:.1}% +45={:.1}%",
        m45.first_turn_lead_rate_pct,
        z0.first_turn_lead_rate_pct,
        p45.first_turn_lead_rate_pct
    );
    assert!(
        p45.winrate_delta.delta_mean > m45.winrate_delta.delta_mean + 15.0,
        "team +45 SPD must clearly outperform -45 SPD: +45={:+.2}%, -45={:+.2}%",
        p45.winrate_delta.delta_mean,
        m45.winrate_delta.delta_mean
    );

    // 4. Cross-tier potential suppression curve (7 progression tiers)
    assert_eq!(report.potential_curve.len(), 7);
    let c_pt = report
        .potential_curve
        .iter()
        .find(|p| p.candidate_tier == GearTierPreset::StarterC)
        .unwrap();
    let s6_pt = report
        .potential_curve
        .iter()
        .find(|p| p.candidate_tier == GearTierPreset::SafeLv6)
        .unwrap();
    let p10_pt = report
        .potential_curve
        .iter()
        .find(|p| p.candidate_tier == GearTierPreset::PotentialLv10)
        .unwrap();
    assert_eq!(s6_pt.winrate_vs_safe6.delta_mean, 0.0);
    assert!(c_pt.winrate_vs_safe6.candidate_mean < 25.0);
    assert!(p10_pt.winrate_vs_safe6.candidate_mean > 75.0);

    // 5. Markdown + JSON artifact export
    let md = report.render_markdown();
    assert!(md.contains("十维属性边际价值"));
    assert!(md.contains("流风石"));
    assert!(md.contains("潜能跨档位压制曲线"));

    let out_dir = std::env::temp_dir().join("xianarena_test_sensitivity_out");
    report.write_artifacts(&out_dir).unwrap();
    assert!(out_dir
        .join("sensitivity_guild_war_safe_lv6_report.json")
        .exists());
    assert!(out_dir
        .join("sensitivity_guild_war_safe_lv6_report.md")
        .exists());
    let _ = std::fs::remove_dir_all(&out_dir);
}
