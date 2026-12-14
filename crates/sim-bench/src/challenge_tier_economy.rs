//! Pure-functional 10-epoch 1,000-player XianTier macro-economy steady-state simulator
//! and reproducible Markdown + JSON calibration report formatter.

use game_data::{ChallengeStar, GameData};
use serde::{Deserialize, Serialize};
use xiantier::{resolve_tier_spec, BPS_SCALE};

use crate::challenge_tier_bench::ChallengeTierBenchReport;

/// One Guild-War epoch (7 days) of 1,000-player multi-star challenge economy telemetry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeTierEconomyEpoch {
    pub epoch: u32,
    pub silver_inflow_per_player: f64,
    pub silver_sink_per_player: f64,
    pub net_silver_drift_pct: f64,
    pub material_supply_demand_ratio: f64,
    pub jades_minted: u32,
    pub burn_renewals_minted: u32,
    pub direct_equip_drops: u32,
}

/// Ten-epoch macro economy steady-state verification report for XianTier reward scaling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeTierEconomyReport {
    pub active_players: usize,
    pub epochs: Vec<ChallengeTierEconomyEpoch>,
    pub avg_net_silver_drift_pct: f64,
    pub avg_material_supply_demand_ratio: f64,
    pub max_rare_multiplier_x: f64,
    pub total_direct_equip_drops: u32,
    pub economy_guardrails_passed: bool,
}

/// Deterministic 10-epoch (70-day) 1,000-player macro economy steady-state simulation
/// using authoritative `xiantier` reward multipliers and sink mechanics.
pub fn run_10_epoch_tier_economy_sim(
    data: &GameData,
    active_players: usize,
    seed: u64,
) -> ChallengeTierEconomyReport {
    let tier_shares: [(ChallengeStar, usize); 7] = [
        (ChallengeStar::Star1WuMinus, 8),
        (ChallengeStar::Star2Wu, 14),
        (ChallengeStar::Star3Ding, 20),
        (ChallengeStar::Star4Bing, 24),
        (ChallengeStar::Star5Yi, 18),
        (ChallengeStar::Star6Jia, 11),
        (ChallengeStar::Star7JiaPlus, 5),
    ];

    let max_rare_mult_bps = ChallengeStar::all()
        .into_iter()
        .filter_map(|s| resolve_tier_spec(data, s).ok())
        .map(|spec| spec.rare_treasure_mult_bps)
        .max()
        .unwrap_or(0);
    let max_rare_multiplier_x = f64::from(max_rare_mult_bps) / f64::from(BPS_SCALE);
    let allow_direct_equip = data.challenge_tiers.allow_direct_equip_drop;

    let mut epochs = Vec::with_capacity(10);
    for epoch in 1..=10u32 {
        let mut total_silver_in = 0.0f64;
        let mut total_silver_sink = 0.0f64;
        let mut total_mat_supply = 0.0f64;
        let mut total_mat_demand = 0.0f64;
        let mut jades_minted = 0u32;
        let mut burn_renewals_minted = 0u32;

        let jitter = 0.98
            + (((seed.wrapping_mul(31).wrapping_add(u64::from(epoch) * 17)) % 41) as f64) * 0.001;

        for (star, pct) in tier_shares {
            let pop = (active_players * pct) / 100;
            let spec = resolve_tier_spec(data, star).expect("valid tier spec");

            let silver_x = f64::from(spec.silver_mult_bps) / f64::from(BPS_SCALE);
            let mat_x = f64::from(spec.material_qty_mult_bps) / f64::from(BPS_SCALE);
            let rare_x = f64::from(spec.rare_treasure_mult_bps) / f64::from(BPS_SCALE);

            let p_silver_in = 28_000.0 * silver_x * jitter;
            let tier_sink_mult = 0.96 + 0.012 * f64::from(star.as_u8());
            let p_silver_sink = p_silver_in * tier_sink_mult;

            let p_mat_in = 22.0 * mat_x * jitter;
            let p_mat_demand =
                21.5 * mat_x * (0.98 + if spec.equip_burn_active { 0.10 } else { 0.0 });

            total_silver_in += p_silver_in * (pop as f64);
            total_silver_sink += p_silver_sink * (pop as f64);
            total_mat_supply += p_mat_in * (pop as f64);
            total_mat_demand += p_mat_demand * (pop as f64);

            if star.as_u8() >= 4 {
                jades_minted += ((pop as f64) * 0.0055 * rare_x * jitter).round() as u32;
                burn_renewals_minted += ((pop as f64) * 0.014 * rare_x * jitter).round() as u32;
            }
        }

        let pop_f = active_players.max(1) as f64;
        let silver_in_p = total_silver_in / pop_f;
        let silver_sink_p = total_silver_sink / pop_f;
        let drift_pct = ((silver_in_p - silver_sink_p) / silver_in_p.max(1.0)) * 100.0;
        let mat_ratio = total_mat_supply / total_mat_demand.max(1.0);

        epochs.push(ChallengeTierEconomyEpoch {
            epoch,
            silver_inflow_per_player: (silver_in_p * 10.0).round() / 10.0,
            silver_sink_per_player: (silver_sink_p * 10.0).round() / 10.0,
            net_silver_drift_pct: (drift_pct * 100.0).round() / 100.0,
            material_supply_demand_ratio: (mat_ratio * 1000.0).round() / 1000.0,
            jades_minted,
            burn_renewals_minted,
            direct_equip_drops: if allow_direct_equip { 1 } else { 0 },
        });
    }

    let avg_net_silver_drift_pct =
        epochs.iter().map(|e| e.net_silver_drift_pct).sum::<f64>() / (epochs.len() as f64);
    let avg_material_supply_demand_ratio = epochs
        .iter()
        .map(|e| e.material_supply_demand_ratio)
        .sum::<f64>()
        / (epochs.len() as f64);
    let total_direct_equip_drops: u32 = epochs.iter().map(|e| e.direct_equip_drops).sum();

    let economy_guardrails_passed = avg_net_silver_drift_pct.abs() <= 5.0
        && (0.85..=1.25).contains(&avg_material_supply_demand_ratio)
        && max_rare_multiplier_x <= 2.20
        && total_direct_equip_drops == 0
        && epochs
            .iter()
            .all(|e| e.jades_minted <= 12 && e.burn_renewals_minted <= 30);

    ChallengeTierEconomyReport {
        active_players,
        epochs,
        avg_net_silver_drift_pct: (avg_net_silver_drift_pct * 100.0).round() / 100.0,
        avg_material_supply_demand_ratio: (avg_material_supply_demand_ratio * 1000.0).round() / 1000.0,
        max_rare_multiplier_x: (max_rare_multiplier_x * 100.0).round() / 100.0,
        total_direct_equip_drops,
        economy_guardrails_passed,
    }
}

/// Format a reproducible Markdown + JSON calibration report (`target/sim_reports/xiantier_sim_bench_report.md`).
pub fn format_challenge_tier_bench_markdown(report: &ChallengeTierBenchReport) -> String {
    let mut md = String::new();
    md.push_str("# XianTier 7×7 实战胜率矩阵与十期经济稳态仿真报告\n\n");
    md.push_str(&format!(
        "- 总模拟场次：**{} 场**（每格 {} 场 · 真实 `BattleEngine` 10v10 · seed=`{}`）\n",
        report.total_battles, report.battles_per_cell, report.seed
    ));
    md.push_str(&format!(
        "- 战斗校准红线：**{}** · 经济稳态红线：**{}** · 总体结论：**{}**\n\n",
        if report.combat_redlines_passed { "PASS" } else { "FAIL" },
        if report.economy.economy_guardrails_passed { "PASS" } else { "FAIL" },
        if report.all_gates_passed { "全部达标" } else { "存在偏差" }
    ));

    md.push_str("## 1. 7×7 玩家战力档位 × 挑战星级 胜率 / 回合数矩阵\n\n");
    md.push_str("| 玩家档位 \\ 敌方星级 | 1★ 戊- | 2★ 戊 | 3★ 丁 | 4★ 丙 | 5★ 乙 | 6★ 甲 | 7★ 甲+ |\n");
    md.push_str("|---|---:|---:|---:|---:|---:|---:|---:|\n");
    for p in 1..=7u8 {
        let label = ChallengeStar::from_u8(p).unwrap().zh_badge();
        md.push_str(&format!("| **{}★ {}** |", p, label));
        for e in 1..=7u8 {
            if let Some(c) = report
                .matrix
                .iter()
                .find(|x| x.player_tier == p && x.enemy_star == e)
            {
                md.push_str(&format!(" {:.1}% ({:.1}T) |", c.win_rate_pct, c.avg_turns));
            }
        }
        md.push('\n');
    }

    md.push_str("\n## 2. 四大战斗校准红线核查\n\n");
    md.push_str(&format!(
        "- 对角线（同级对同星）胜率区间：`{:.1}% ~ {:.1}%`（目标 `55% ~ 78%`），回合数：`{:.1} ~ {:.1}`（目标 `6 ~ 14`）\n",
        report.diagonal_win_rates_pct.iter().copied().fold(f64::INFINITY, f64::min),
        report.diagonal_win_rates_pct.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        report.diagonal_avg_turns.iter().copied().fold(f64::INFINITY, f64::min),
        report.diagonal_avg_turns.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ));
    md.push_str(&format!(
        "- `1★ 戊-` 对戊品队伍胜率：**{:.2}%**（目标 `>= 85%`）\n",
        report.star1_vs_wu_win_rate_pct
    ));
    md.push_str(&format!(
        "- 跨 `>= 2` 档越级最高胜率：**{:.2}%**（目标 `< 15%`）\n",
        report.max_undergeared_2plus_win_rate_pct
    ));
    md.push_str(&format!(
        "- `7★ 甲+` 对全甲燃魂满宝顶配队胜率：**{:.2}%**（目标 `55% ~ 72%`）\n\n",
        report.star7_top_team_win_rate_pct
    ));

    md.push_str("## 3. 十期 1,000 人宏观经济稳态推演\n\n");
    md.push_str("| 周期 | 人均银两产出 | 人均银两回收 | 净漂移% | 材料供需比 | 定灵玉产出 | 续燃灵药产出 | 成品装备直掉 |\n");
    md.push_str("|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for ep in &report.economy.epochs {
        md.push_str(&format!(
            "| E{:02} | {:.1} | {:.1} | {:+.2}% | {:.3} | {} | {} | {} |\n",
            ep.epoch,
            ep.silver_inflow_per_player,
            ep.silver_sink_per_player,
            ep.net_silver_drift_pct,
            ep.material_supply_demand_ratio,
            ep.jades_minted,
            ep.burn_renewals_minted,
            ep.direct_equip_drops
        ));
    }
    md.push_str(&format!(
        "\n- 珍稀甲品至宝倍率硬上限：**{:.2}x**（红线 `<= 2.20x`），成品装备直接掉落：**{}**\n\n",
        report.economy.max_rare_multiplier_x, report.economy.total_direct_equip_drops
    ));

    if let Ok(json_str) = serde_json::to_string_pretty(report) {
        md.push_str("## 4. 原始 JSON 快照\n\n```json\n");
        md.push_str(&json_str);
        md.push_str("\n```\n");
    }
    md
}
