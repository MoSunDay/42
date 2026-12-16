//! Pure-functional Pet Progression Realm (`L01`) redline gate evaluator & Markdown report formatter.

use std::fmt::Write as _;

use game_data::GameData;

use crate::pet_realm_bench::{
    PetRealmEconomyReport, PetRealmFullBenchReport, PetRealmHiddenBenchReport,
    PetRealmHourlyBattleBenchReport,
};

/// Evaluate every difficulty, capture, distribution, and 10-epoch economy redline gate.
pub fn evaluate_pet_realm_gates(
    data: &GameData,
    hidden: &PetRealmHiddenBenchReport,
    hourly: &PetRealmHourlyBattleBenchReport,
    econ: &PetRealmEconomyReport,
) -> Vec<String> {
    let mut fails = Vec::new();
    let cfg = &data.pet_realm.hidden_encounter;

    if hidden.min_steps_observed < cfg.grace_steps || hidden.max_steps_observed > cfg.pity_steps {
        fails.push(format!(
            "hidden step bounds [{}, {}] breached [{}, {}]",
            hidden.min_steps_observed, hidden.max_steps_observed, cfg.grace_steps, cfg.pity_steps
        ));
    }
    if hidden.distinct_archetypes_seen != data.pets.archetypes.len() {
        fails.push(format!(
            "hidden 10k covered only {}/{} archetypes",
            hidden.distinct_archetypes_seen,
            data.pets.archetypes.len()
        ));
    }
    if hidden.archetype_cv_pct > 18.0 {
        fails.push(format!("32-archetype CV {:.2}% > 18%", hidden.archetype_cv_pct));
    }
    if !(31.0..=39.0).contains(&hidden.baseline_wild_encounter_rate_pct)
        || !(51.0..=59.0).contains(&hidden.lured_wild_encounter_rate_pct)
    {
        fails.push(format!(
            "wild rate baseline={:.2}% / lured={:.2}% out of expected [31..39]/[51..59]",
            hidden.baseline_wild_encounter_rate_pct, hidden.lured_wild_encounter_rate_pct
        ));
    }
    let rf = &data.pets.rating_formula;
    if hidden.min_aptitude_observed < rf.aptitude_min || hidden.max_aptitude_observed > rf.aptitude_max {
        fails.push(format!(
            "aptitude [{}, {}] breached [{}, {}]",
            hidden.min_aptitude_observed, hidden.max_aptitude_observed,
            rf.aptitude_min, rf.aptitude_max
        ));
    }
    if hourly.non_bing_plus_hourly_leaks > 0 {
        fails.push(format!("hourly Bing+ leaked {} Wu/Ding pets", hourly.non_bing_plus_hourly_leaks));
    }
    if hourly.escrow_integrity_violations > 0 {
        fails.push(format!("escrow integrity violations = {}", hourly.escrow_integrity_violations));
    }
    if !(55.0..=78.0).contains(&hourly.geared_winrate_pct) {
        fails.push(format!(
            "formed squad hourly winrate {:.2}% outside target [55.0%, 78.0%]",
            hourly.geared_winrate_pct
        ));
    }
    if hourly.bare_winrate_pct >= 25.0 {
        fails.push(format!(
            "bare low-tier squad winrate {:.2}% >= 25.0% challenge floor",
            hourly.bare_winrate_pct
        ));
    }
    if !(6.0..=14.0).contains(&hourly.geared_avg_turns) {
        fails.push(format!(
            "formed squad avg turns {:.2} outside target [6.0, 14.0]",
            hourly.geared_avg_turns
        ));
    }
    if hourly.geared_accidental_wild_kill_pct >= 2.0 {
        fails.push(format!(
            "accidental wild-pet kill rate {:.2}% >= 2.0%",
            hourly.geared_accidental_wild_kill_pct
        ));
    }
    if hourly.geared_captured_and_won_pct < 45.0 {
        fails.push(format!(
            "captured-and-won rate {:.2}% < 45.0%",
            hourly.geared_captured_and_won_pct
        ));
    }
    if !econ.economy_guardrails_passed {
        fails.push(format!(
            "10-epoch economy guardrail failed: drift={:.2}%, wash_sd={:.2}, upg_sd={:.2}, max_price_dev={:.2}%",
            econ.avg_net_silver_drift_pct,
            econ.avg_wash_pill_sd_ratio,
            econ.avg_upgrade_pill_sd_ratio,
            econ.max_price_deviation_pct
        ));
    }
    fails
}

/// Format a reproducible Markdown calibration report covering all three Pet Realm dimensions.
pub fn format_pet_realm_bench_markdown(rep: &PetRealmFullBenchReport) -> String {
    let mut md = String::with_capacity(4096);
    let h = &rep.hidden_10k;
    let b = &rep.hourly_battles;
    let e = &rep.economy_10_epoch;
    let _ = writeln!(md, "# 万灵栖境 (`L01`) 蒙特卡洛仿真与十期经济校准报告\n");
    let _ = writeln!(
        md,
        "- Seed: `{}` | 门禁总判定: **{}**\n",
        rep.seed,
        if rep.all_gates_passed { "PASS" } else { "FAIL" }
    );
    let _ = writeln!(md, "## 1. 万次暗雷遇敌统计 (`{}` 次)", h.encounters_simulated);
    let _ = writeln!(
        md,
        "- 步数曲线: 均值 `{:.2}` 步 (范围 `[{}..={}]`) | 野生率: 基准 `{:.2}%` / 引灵香 `{:.2}%` / 双宠 `{:.2}%`",
        h.avg_steps_per_encounter,
        h.min_steps_observed,
        h.max_steps_observed,
        h.baseline_wild_encounter_rate_pct,
        h.lured_wild_encounter_rate_pct,
        h.double_wild_rate_among_wild_pct
    );
    let _ = writeln!(
        md,
        "- 图鉴均衡: `{}` 原型全覆盖 (min `{}`, max `{}`, CV `{:.2}%`) | 天资 `[{}..={}]` 均值 `{:.2}`",
        h.distinct_archetypes_seen,
        h.archetype_min_count,
        h.archetype_max_count,
        h.archetype_cv_pct,
        h.min_aptitude_observed,
        h.max_aptitude_observed,
        h.avg_aptitude
    );
    let _ = writeln!(
        md,
        "- 技能/品阶: 低 `{:.1}%` / 高 `{:.1}%` / 特技 `{:.1}%` | 自然丙+ `{:.2}%` | 高技胚间隔 `{:.2}` 场/只\n",
        h.low_skill_share_pct,
        h.high_skill_share_pct,
        h.special_skill_share_pct,
        h.natural_bing_plus_rate_pct,
        h.avg_encounters_per_high_skill_seed
    );
    let _ = writeln!(
        md,
        "## 2. 整点明雷护灵使团实打校准 (`{}` 成型场 + `{}` 裸装对照场)",
        b.geared_battles, b.bare_battles
    );
    let _ = writeln!(
        md,
        "- **成型队总胜率**: `{:.2}%` (目标 `55%–78%`) | **裸装队胜率**: `{:.2}%` (目标 `<25%`)",
        b.geared_winrate_pct, b.bare_winrate_pct
    );
    let _ = writeln!(
        md,
        "- **平均回合**: `{:.2}` (目标 `6–14`) | **捕获并胜出**: `{:.2}%` | **误杀率**: `{:.2}%` (<2%) | 托管违规 `{}` | 丙+漏检 `{}`\n",
        b.geared_avg_turns,
        b.geared_captured_and_won_pct,
        b.geared_accidental_wild_kill_pct,
        b.escrow_integrity_violations,
        b.non_bing_plus_hourly_leaks
    );
    let _ = writeln!(md, "| 维度分组 | 场次 | 胜率 | 平均回合 | 尝试捕捉 | 捕获并胜出 | 误杀率 |");
    let _ = writeln!(md, "| :--- | ---: | ---: | ---: | ---: | ---: | ---: |");
    for r in b.by_party_size.iter().chain(&b.by_wild_grade).chain(&b.by_formation) {
        let _ = writeln!(
            md,
            "| {} | {} | {:.2}% | {:.2} | {:.2}% | {:.2}% | {:.2}% |",
            r.label, r.battles, r.winrate_pct, r.avg_turns, r.capture_attempt_pct, r.captured_and_won_pct, r.accidental_wild_kill_pct
        );
    }
    let _ = writeln!(
        md,
        "\n## 3. 十期宠物经济稳态压测 (`{}` 活跃角色 × `{}` 期)",
        e.active_players,
        e.epochs.len()
    );
    let _ = writeln!(
        md,
        "- 银两净漂移均值: `{:+.2}%` | 洗髓丹供需比: `{:.2}` | 化灵丹供需比: `{:.2}` | 丙/乙/甲终期价指: `{:.2}/{:.2}/{:.2}` (最大偏离 `{:.2}%`)",
        e.avg_net_silver_drift_pct,
        e.avg_wash_pill_sd_ratio,
        e.avg_upgrade_pill_sd_ratio,
        e.final_bing_price_index,
        e.final_yi_price_index,
        e.final_jia_price_index,
        e.max_price_deviation_pct
    );
    let _ = writeln!(md, "\n| 周期 | 暗雷总数 | 明雷捕获 | 人均银两入 | 人均银两沉 | 银两漂移 | 洗髓供需 | 化灵供需 | 丙/乙/甲价指 |");
    let _ = writeln!(md, "| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    for ep in &e.epochs {
        let _ = writeln!(
            md,
            "| E{} | {} | {} | {:.0} | {:.0} | {:+.1}% | {:.2} | {:.2} | {:.2}/{:.2}/{:.2} |",
            ep.epoch,
            ep.hidden_encounters_total,
            ep.hourly_boss_captures,
            ep.silver_inflow_per_player,
            ep.silver_sink_per_player,
            ep.net_silver_drift_pct,
            ep.wash_pill_sd_ratio,
            ep.upgrade_pill_sd_ratio,
            ep.bing_price_index,
            ep.yi_price_index,
            ep.jia_price_index
        );
    }
    if !rep.gate_failures.is_empty() {
        let _ = writeln!(md, "\n### 未通过门禁");
        for f in &rep.gate_failures {
            let _ = writeln!(md, "- {f}");
        }
    }
    md
}
