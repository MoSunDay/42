use game_data::{EnlightenmentSchool, GameData};
use xianarena::balance::meta_solver::{
    run_meta_analysis, solve_alpharank, solve_bradley_terry_elo, solve_zero_sum_nash,
    EnlightenmentMetaStyle, MetaSolverConfig,
};
use xianarena::balance::patch::{apply_balance_patch, BalancePatch, EnlightenmentPatch};
use xianarena::loadout::GearTierPreset;

#[test]
fn game_theoretic_solvers_are_exact_on_rps_and_dominant_payoff_matrices() {
    // 1. Symmetric Rock-Paper-Scissors: every strategy must get 1/3 Nash, 1/3 AlphaRank, 1500 Elo
    let rps = vec![
        vec![0.5, 0.8, 0.2],
        vec![0.2, 0.5, 0.8],
        vec![0.8, 0.2, 0.5],
    ];
    let elos = solve_bradley_terry_elo(&rps);
    let (nash, expl) = solve_zero_sum_nash(&rps, 4000);
    let ar = solve_alpharank(&rps, 20.0, 50);

    assert!(expl < 0.01, "RPS Nash exploitability too high: {expl}");
    for i in 0..3 {
        assert!((elos[i] - 1500.0).abs() < 1.0);
        assert!((nash[i] - 1.0 / 3.0).abs() < 0.02);
        assert!((ar[i] - 1.0 / 3.0).abs() < 0.01);
    }

    // 2. Strictly dominant strategy #0 beats #1 (90%) and #2 (95%)
    let dom = vec![
        vec![0.50, 0.90, 0.95],
        vec![0.10, 0.50, 0.60],
        vec![0.05, 0.40, 0.50],
    ];
    let elos_d = solve_bradley_terry_elo(&dom);
    let (nash_d, expl_d) = solve_zero_sum_nash(&dom, 4000);
    let ar_d = solve_alpharank(&dom, 20.0, 50);

    assert!(elos_d[0] > elos_d[1] + 250.0 && elos_d[1] > elos_d[2]);
    assert!(nash_d[0] > 0.95, "dominant strategy must take >95% Nash: {:?}", nash_d);
    assert!(expl_d < 0.02);
    assert!(ar_d[0] > 0.98, "dominant strategy must take >98% AlphaRank: {:?}", ar_d);
}

#[test]
fn evolutionary_meta_solver_runs_full_audit_on_baseline_and_catches_injected_op_enlightenment() {
    let base = GameData::load_embedded().unwrap();

    // 1. Baseline Meta exploration & component audit
    let base_cfg = MetaSolverConfig {
        tier: GearTierPreset::SafeLv6,
        max_turns: 24,
        generations: 1,
        offspring_per_gen: 4,
        evo_battles_per_anchor: 6,
        top_k: 5,
        rr_battles_per_pair: 8,
        alpharank_alpha: 20.0,
        seed: 2026_7100,
    };
    let base_rep = run_meta_analysis(&base, &base_cfg).expect("baseline meta run must succeed");
    assert_eq!(base_rep.builds.len(), 5);
    assert_eq!(base_rep.payoff_matrix_pct.len(), 5);
    assert!(base_rep.candidates_evaluated >= 12);
    assert!(base_rep.nash_exploitability < 0.05);

    let nash_sum: f64 = base_rep.builds.iter().map(|b| b.nash_share_pct).sum();
    let ar_sum: f64 = base_rep.builds.iter().map(|b| b.alpharank_share_pct).sum();
    assert!((nash_sum - 100.0).abs() < 0.5, "Nash sum={nash_sum}");
    assert!((ar_sum - 100.0).abs() < 0.5, "AlphaRank sum={ar_sum}");

    // Full component coverage
    assert_eq!(base_rep.artifact_audit.len(), 24);
    assert_eq!(base_rep.enlightenment_audit.len(), 4);
    assert_eq!(base_rep.talent_audit.len(), 18);
    assert_eq!(base_rep.pet_audit.len(), base.pets.archetypes.len());
    assert_eq!(base_rep.affix_audit.len(), 10);

    // Markdown & JSON artifact export
    let out_dir = std::env::temp_dir().join("xianarena_test_meta_out");
    base_rep.write_artifacts(&out_dir).unwrap();
    assert!(out_dir.join("meta_safelv6_report.json").exists());
    assert!(out_dir.join("meta_safelv6_report.md").exists());
    let _ = std::fs::remove_dir_all(&out_dir);

    // 2. Acceptance redline: Inject an artificially overpowered patch ("炎阳点化 +500% 攻击")
    //    and confirm the Meta solver automatically discovers a Yanyang-core build as #1!
    let op_patch = BalancePatch {
        id: "injected_op_yanyang".into(),
        name: "人为注入超模补丁（炎阳 6 件套 +500% 物攻）".into(),
        enlightenments: vec![EnlightenmentPatch {
            school: EnlightenmentSchool::Yanyang,
            range_mult: Some(6.0),
            resonance_2_val: Some(250),
            resonance_4_val: Some(40),
            resonance_6_val: Some(3000),
        }],
        ..Default::default()
    };
    let patched = apply_balance_patch(&base, &op_patch, false).unwrap();

    let op_cfg = MetaSolverConfig {
        tier: GearTierPreset::SafeLv6,
        max_turns: 24,
        generations: 1,
        offspring_per_gen: 4,
        evo_battles_per_anchor: 6,
        top_k: 5,
        rr_battles_per_pair: 8,
        alpharank_alpha: 20.0,
        seed: 2026_7200,
    };
    let op_rep = run_meta_analysis(&patched.data, &op_cfg).expect("OP meta run must succeed");
    let champion = &op_rep.builds[0];
    let uses_yanyang = matches!(
        champion.genome.enlightenment,
        EnlightenmentMetaStyle::AllYanyang6
            | EnlightenmentMetaStyle::Hybrid4And2Speed
            | EnlightenmentMetaStyle::RoleDefault
    );
    assert!(
        uses_yanyang,
        "OP Yanyang patch must propel a Yanyang-core build to #1, got: {}",
        champion.name
    );
    assert!(
        champion.avg_winrate_pct >= 60.0,
        "OP Yanyang #1 build should strongly outperform field, got {:.1}% ({})",
        champion.avg_winrate_pct,
        champion.name
    );
    let yanyang_audit = op_rep
        .enlightenment_audit
        .iter()
        .find(|e| e.id == "enlighten_yanyang")
        .unwrap();
    assert!(
        yanyang_audit.nash_weighted_share_pct >= 50.0,
        "Yanyang Nash share must dominate under OP patch, got {:.1}%",
        yanyang_audit.nash_weighted_share_pct
    );
}
