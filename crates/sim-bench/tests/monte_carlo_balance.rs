//! Integration & acceptance tests for `sim-bench`:
//! - Pure-Rust `rayon`-parallel 5v5 combat balance simulation (`Safe Lv6` & `Potential Lv8`)
//! - 500-player × 10-guild × 10-epoch consumption-cycle economy simulation
//! - Readable Markdown & JSON report generation & deterministic replayability

use game_data::GameData;
use sim_bench::{
    format_markdown_report, run_combat_balance_sim, run_economy_sim, run_full_benchmark,
    EconomySimConfig, FullSimReport, GearTier,
};

#[test]
fn combat_balance_safe_lv6_and_potential_lv8_converge_and_are_deterministic() {
    let data = GameData::load_embedded().expect("load embedded game-data");

    // 160 battles = 10 full symmetric rounds across all 16 (comp_a, comp_b) pairings (fast in debug)
    let safe_a = run_combat_balance_sim(&data, GearTier::SafeLv6, 160, 20_26_49);
    let safe_b = run_combat_balance_sim(&data, GearTier::SafeLv6, 160, 20_26_49);
    assert_eq!(safe_a.team_a_wins, safe_b.team_a_wins, "combat sim must be deterministic");
    assert_eq!(safe_a.team_b_wins, safe_b.team_b_wins);
    assert_eq!(safe_a.avg_turns, safe_b.avg_turns);

    let pot8 = run_combat_balance_sim(&data, GearTier::PotentialLv8, 160, 20_26_49 ^ 0xA5A5_5A5A);

    for rep in [&safe_a, &pot8] {
        assert_eq!(rep.battles_simulated, 160);
        assert!(
            (40.0..=60.0).contains(&rep.team_a_winrate_pct),
            "{:?} side symmetry drifted: {:.2}%",
            rep.tier,
            rep.team_a_winrate_pct
        );
        assert!(
            rep.avg_turns >= 3.0 && rep.avg_turns <= 28.0,
            "{:?} avg turns out of range: {:.2}",
            rep.tier,
            rep.avg_turns
        );
        assert_eq!(rep.comp_winrates_pct.len(), 4);
        assert_eq!(rep.class_winrates_pct.len(), 4);
        for (comp, wr) in &rep.comp_winrates_pct {
            assert!(
                (35.0..=65.0).contains(wr),
                "{:?} comp {comp} winrate extreme at N=160: {wr:.2}%",
                rep.tier
            );
        }
        assert_eq!(rep.top_artifacts.len(), 12, "all 12 core tactical artifacts tracked");
        let total_casts: u64 = rep.top_artifacts.values().map(|s| s.casts).sum();
        assert!(
            total_casts >= 100,
            "{:?} expected active tactical artifact usage, got {total_casts}",
            rep.tier
        );
        // Verify both offensive and control/defensive artifacts participate in Lv6 & Lv8
        assert!(
            rep.top_artifacts["art_pojun_sword"].casts > 0
                && rep.top_artifacts["art_lihuo_lamp"].casts > 0
                && rep.top_artifacts["art_suohun_bell"].casts > 0,
            "{:?} expected key artifacts cast across both gear tiers",
            rep.tier
        );
    }
}

#[test]
fn economy_10_epoch_500_players_no_runaway_inflation() {
    let data = GameData::load_embedded().expect("load embedded game-data");
    let cfg = EconomySimConfig::default();
    assert_eq!(cfg.players, 500);
    assert_eq!(cfg.guilds, 10);
    assert_eq!(cfg.epochs, 10);

    let rep = run_economy_sim(&data, &cfg);
    assert_eq!(rep.epochs.len(), 10);
    assert!(
        rep.healthy_no_runaway_inflation,
        "10-epoch economy must be healthy with no runaway inflation: {rep:#?}"
    );
    assert!(
        rep.overall_destruction_rate_pct >= 85.0,
        "guild war destruction rate must stay >= 85%, got {:.2}%",
        rep.overall_destruction_rate_pct
    );
    assert!(
        rep.overall_jade_renewal_rate_pct > 0.0 && rep.overall_jade_renewal_rate_pct < 15.0,
        "Taixu Jade renewal must remain scarce yet active, got {:.2}%",
        rep.overall_jade_renewal_rate_pct
    );
    assert!(
        rep.avg_jades_per_guild_per_epoch > 0.0 && rep.avg_jades_per_guild_per_epoch <= 1.0,
        "Taixu Jade scarcity violated: {:.3} per guild per epoch",
        rep.avg_jades_per_guild_per_epoch
    );
    assert!(
        (0.65..=1.85).contains(&rep.avg_artifact_supply_demand_ratio),
        "artifact supply/demand ratio out of healthy band: {:.3}",
        rep.avg_artifact_supply_demand_ratio
    );
    assert!(
        rep.final_epoch_gem_stock_per_player < 220.0,
        "epoch-10 gem stock should plateau without runaway hoarding, got {:.1}",
        rep.final_epoch_gem_stock_per_player
    );

    // Verify Epoch 2..10 all have real potential activations, destructions & silver tax sinks
    for ep in &rep.epochs[1..] {
        assert!(ep.potential_active_pieces >= 400, "epoch {} potential active too low", ep.epoch);
        assert!(ep.gear_destroyed >= 380, "epoch {} destruction too low", ep.epoch);
        assert!(ep.silver_tax_sunk > 0, "epoch {} must sink silver tax", ep.epoch);
    }
    // Verify steady-state plateau across Epochs 3..10 (no runaway upward drift!)
    let ep3_stock = rep.epochs[2].avg_lv1_gem_stock_per_player;
    let ep10_stock = rep.epochs[9].avg_lv1_gem_stock_per_player;
    assert!(
        (ep10_stock - ep3_stock).abs() < 25.0,
        "gem stock failed to stabilize at plateau: ep3={ep3_stock:.1}, ep10={ep10_stock:.1}"
    );

    // Confirm deterministic economy repeatability
    let rep2 = run_economy_sim(&data, &cfg);
    assert_eq!(rep.final_epoch_gem_stock_per_player, rep2.final_epoch_gem_stock_per_player);
    assert_eq!(rep.overall_destruction_rate_pct, rep2.overall_destruction_rate_pct);
}

#[test]
fn markdown_and_json_report_formatters_are_complete() {
    let data = GameData::load_embedded().expect("load embedded game-data");
    let full = run_full_benchmark(&data, 32, &EconomySimConfig::default(), 20_26_49);

    let md = format_markdown_report(&full);
    for needle in [
        "Safe Lv6 (Grade A)",
        "Potential Lv8 (Grade S, +22%)",
        "均衡阵容（第五变阵位）",
        "核心战术法器",
        "胜负贡献度 (Δ%)",
        "多周期经济消耗模拟",
        "总潜能销毁率",
        "总定灵玉续期率",
        "法器充能供需比",
        "第 10 期",
    ] {
        assert!(md.contains(needle), "markdown report missing `{needle}`");
    }

    let json = serde_json::to_string_pretty(&full).expect("serialize JSON report");
    let decoded: FullSimReport = serde_json::from_str(&json).expect("deserialize JSON report");
    assert_eq!(decoded.safe_lv6_combat.battles_simulated, 32);
    assert_eq!(decoded.potential_lv8_combat.battles_simulated, 32);
    assert_eq!(decoded.economy_10_epoch.epochs.len(), 10);
}
