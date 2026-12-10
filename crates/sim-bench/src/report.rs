//! Markdown & JSON report formatters for `sim-bench` combat & economy Monte Carlo simulations.

use serde::{Deserialize, Serialize};

use crate::combat_sim::CombatTierReport;
use crate::economy_sim::EconomySimReport;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullSimReport {
    pub safe_lv6_combat: CombatTierReport,
    pub potential_lv8_combat: CombatTierReport,
    pub economy_10_epoch: EconomySimReport,
}

pub fn format_markdown_report(rep: &FullSimReport) -> String {
    let mut md = String::new();
    md.push_str("# 《仙盟问道》纯 Rust 战斗平衡与 10 期经济蒙特卡洛模拟报告 (`sim-bench`)\n\n");

    for tier_rep in [&rep.safe_lv6_combat, &rep.potential_lv8_combat] {
        md.push_str(&format!(
            "## 战斗模拟：{}\n\n",
            tier_rep.tier.label()
        ));
        md.push_str(&format!(
            "- **模拟场次**: {} 场 | **TeamA 胜率**: {:.2}% | **平局**: {} | **平均回合数**: {:.2} | **45%~55% 平衡达标**: `{}`\n\n",
            tier_rep.battles_simulated,
            tier_rep.team_a_winrate_pct,
            tier_rep.draws,
            tier_rep.avg_turns,
            tier_rep.balanced_45_55_pass
        ));

        md.push_str("| 均衡阵容（第五变阵位） | 胜率 (%) |\n| :--- | :---: |\n");
        for (comp, wr) in &tier_rep.comp_winrates_pct {
            md.push_str(&format!("| {comp} | {wr:.2}% |\n"));
        }
        md.push('\n');

        md.push_str("| 核心战术法器 | 施放次数 | 施放占比 (%) | 施放方胜率 (%) | 胜负贡献度 (Δ%) |\n| :--- | :---: | :---: | :---: | :---: |\n");
        for (aid, st) in &tier_rep.top_artifacts {
            md.push_str(&format!(
                "| `{aid}` | {} | {:.2}% | {:.2}% | {:+.2}% |\n",
                st.casts, st.usage_share_pct, st.winrate_when_cast_pct, st.win_contribution_delta_pct
            ));
        }
        md.push('\n');
    }

    let ec = &rep.economy_10_epoch;
    md.push_str(&format!(
        "## 多周期经济消耗模拟（{} 活跃玩家 / {} 帮派 / {} 期帮战）\n\n",
        ec.config.players, ec.config.guilds, ec.config.epochs
    ));
    md.push_str(&format!(
        "- **总潜能销毁率**: {:.2}% | **总定灵玉续期率**: {:.2}% | **单帮单期平均太虚定灵玉产出**: {:.3} 枚 | **法器充能供需比**: {:.3} | **第 10 期人均 Lv1 宝石余量**: {:.1} | **无恶性通胀健康达标**: `{}`\n\n",
        ec.overall_destruction_rate_pct,
        ec.overall_jade_renewal_rate_pct,
        ec.avg_jades_per_guild_per_epoch,
        ec.avg_artifact_supply_demand_ratio,
        ec.final_epoch_gem_stock_per_player,
        ec.healthy_no_runaway_inflation
    ));

    md.push_str("| 周期 | 人均Lv1宝石余量 | 潜能激活件数 | 激活占比 | 销毁件数 | 定灵玉顺延 | 销毁率 | 续期率 | 玉产出 | 期末玉存量 | 法器供需比 | 税收回收银两 |\n");
    md.push_str("| :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n");
    for ep in &ec.epochs {
        md.push_str(&format!(
            "| 第 {} 期 | {:.1} | {} | {:.1}% | {} | {} | {:.1}% | {:.1}% | {} | {} | {:.3} | {} |\n",
            ep.epoch,
            ep.avg_lv1_gem_stock_per_player,
            ep.potential_active_pieces,
            ep.potential_activation_ratio_pct,
            ep.gear_destroyed,
            ep.gear_extended_by_jade,
            ep.destruction_rate_pct,
            ep.jade_renewal_rate_pct,
            ep.taixu_jade_minted,
            ep.taixu_jade_stock_end,
            ep.artifact_supply_demand_ratio,
            ep.silver_tax_sunk
        ));
    }
    md
}
