//! Full-stack acceptance test for TODO #51:
//! - 1,000 online headless agents against live `RunningGateway` with RPC `P99 < 100ms`
//! - 24h accelerated live ecosystem: 12 spontaneous guilds, all 7 daily-capped activities,
//!   A+ Market supply/demand waves & S-grade 「太虚定灵玉」 bidding (0 C/B bypass)
//! - Human + Agent Hybrid 5v5 Guild War end-to-end: Lv8 potential activation, 10-slot artifacts,
//!   PVP -1 charge consumption, atomic settlement destruction (including market-listed evasion) vs
//!   Human 「太虚定灵玉」 renewal, victory auction bidding, and M06 one-way PVP clearing privilege
//! - Compute cost & 10-epoch economy stability bill + readable Markdown report generation

use agent_fleet::{
    format_acceptance_report_md, run_ecosystem_acceptance_audit, EcosystemAuditConfig,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thousand_agent_active_ecosystem_and_human_agent_hybrid_guild_war_acceptance() {
    let report = run_ecosystem_acceptance_audit(&EcosystemAuditConfig {
        agent_count: 1_000,
        concurrent_5v5_battles: 24,
        daily_cost_budget_usd: 30.0,
    })
    .await;

    // 1. Zero redline violations & global pass
    assert_eq!(report.redline_violations, 0, "must have ZERO core redline violations");
    assert!(
        report.all_acceptance_gates_passed,
        "all acceptance gates must pass: {report:#?}"
    );

    // 2. 1,000 online agents + P99 < 100ms
    assert_eq!(report.fleet.online_agents, 1_000);
    assert!(report.fleet.reconnect_successes >= 3);
    assert!(report.fleet.concurrent_5v5_battles_completed >= 24);
    assert!(
        report.latency.p99_ms < 100.0,
        "server RPC P99 latency exceeded 100ms: {:.2}ms",
        report.latency.p99_ms
    );

    // 3. 24h accelerated live ecosystem: >=10 guilds, 7/7 activities, A+ Market waves & C/B block
    assert_eq!(report.ecosystem_24h.spontaneous_guilds_created, 12);
    assert!(report.ecosystem_24h.all_seven_activities_covered);
    assert_eq!(report.ecosystem_24h.market.cb_listings_rejected, 1);
    assert!(report.ecosystem_24h.market.a_plus_trades_settled >= 4);
    assert!(
        report.ecosystem_24h.market.a_equip_peak_price_silver
            > report.ecosystem_24h.market.a_equip_open_price_silver
    );

    // 4. Human + Agent Hybrid Guild War end-to-end
    let hw = &report.hybrid_guild_war;
    assert_eq!(hw.contested_map_id, "M06");
    assert_eq!(hw.human_potential_weapon_lv, 8);
    assert_eq!(hw.human_artifact_slots_equipped, 10);
    assert!(hw.hybrid_battle_winner_is_human_guild);
    assert!(hw.pvp_artifact_casts_recorded >= 1);
    assert_eq!(hw.settlement_destroyed_count, 2);
    assert_eq!(hw.settlement_extended_count, 1);
    assert!(hw.human_jade_weapon_survived);
    assert!(hw.enemy_market_evasion_destroyed);
    assert!(hw.non_owner_pvp_blocked_by_privilege);
    assert!(hw.owner_one_way_pvp_clearing_started);
    assert!(hw.victory_auction_winning_bid_silver > 0);
    assert!(hw.victory_auction_tax_burned_silver > 0);

    // 5. Compute budget bill & 10-epoch economy stability
    assert!(report.compute_bill.within_budget_pass);
    assert!(report.compute_bill.estimated_daily_cost_usd <= 30.0);
    assert!(report.economy_10_epoch.healthy_no_runaway_inflation);

    // 6. Readable Chinese Markdown report contains every required acceptance section
    let md = format_acceptance_report_md(&report);
    for needle in [
        "《仙盟斩道》千人 Agent 生态与算力压测验收报告",
        "PASS (符合上线标准)",
        "千人并发网关压测与延迟指标",
        "24 小时加速拟真生态",
        "人机混编帮战",
        "每日千人 Agent 算力与 Token 成本账单",
        "10 周期经济通胀曲线",
    ] {
        assert!(md.contains(needle), "acceptance report missing section `{needle}`");
    }
}
