//! Automated numerical tuning advisor (`TuningAdvisor`), candidate patch synthesizer,
//! multi-format diagnostic bundle, and versioned experiment archive (`data/sim_runs/<run_id>/`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::{GameData, GemKind};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::balance::ab_test::{run_multi_patch_ab, AbError, AbEvalMode, MultiPatchAbReport};
use crate::balance::meta_solver::{
    run_meta_analysis, MetaAnalysisReport, MetaError, MetaSolverConfig,
};
use crate::balance::patch::{BalancePatch, GemPatch, PotentialLevelPatch};
use crate::balance::report_html::render_balance_dashboard_html;
use crate::balance::sensitivity::{
    run_sensitivity_scan, PerturbStat, SensitivityConfig, SensitivityError, SensitivityReport,
};
use crate::loadout::GearTierPreset;
use crate::scenario::{resolve_scenario, ScenarioError};

#[derive(Debug, Error)]
pub enum AdvisorError {
    #[error("scenario error: {0}")]
    Scenario(#[from] ScenarioError),
    #[error("sensitivity error: {0}")]
    Sensitivity(#[from] SensitivityError),
    #[error("meta error: {0}")]
    Meta(#[from] MetaError),
    #[error("A/B error: {0}")]
    Ab(#[from] AbError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Configurable design-health targets evaluated by `TuningAdvisor`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthTargets {
    pub avg_turns_min: f64,
    pub avg_turns_max: f64,
    pub max_speed_vs_def_gem_ratio: f64,
    pub max_potential_blitz_pct: f64,
    pub max_single_archetype_nash_pct: f64,
    pub min_effective_meta_archetypes: f64,
    pub min_stat_affix_elasticity: f64,
}

impl Default for HealthTargets {
    fn default() -> Self {
        Self {
            avg_turns_min: 8.0,
            avg_turns_max: 16.0,
            max_speed_vs_def_gem_ratio: 2.0,
            max_potential_blitz_pct: 20.0,
            max_single_archetype_nash_pct: 60.0,
            min_effective_meta_archetypes: 2.5,
            min_stat_affix_elasticity: 0.15,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TuningPriority {
    P0Critical,
    P1High,
    P2Medium,
    P3Info,
}

impl TuningPriority {
    pub const fn label(self) -> &'static str {
        match self {
            Self::P0Critical => "P0·严重",
            Self::P1High => "P1·高优",
            Self::P2Medium => "P2·中优",
            Self::P3Info => "P3·参考",
        }
    }

    pub const fn badge_class(self) -> &'static str {
        match self {
            Self::P0Critical => "p0",
            Self::P1High => "p1",
            Self::P2Medium => "p2",
            Self::P3Info => "p3",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuningRecommendation {
    pub priority: TuningPriority,
    pub category: String,
    pub title: String,
    pub evidence: String,
    pub suggested_direction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceRunMetadata {
    pub run_id: String,
    pub created_unix_secs: u64,
    pub git_commit: String,
    pub scenario_id: String,
    pub primary_tier: GearTierPreset,
    pub primary_tier_label: String,
    pub patch_ids: Vec<String>,
    pub seed: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalRunSummary {
    pub run_id: String,
    pub created_unix_secs: u64,
    pub git_commit: String,
    pub primary_tier_label: String,
    pub health_score: f64,
    pub top_stat_key: String,
    pub top_stat_elasticity: f64,
    pub pot8_vs_safe6_wr: Option<f64>,
    pub meta_n_eff: f64,
    pub top_nash_pct: f64,
    pub dead_artifact_count: usize,
    pub p0_p1_issue_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceReportConfig {
    pub scenario_id: String,
    pub sensitivity: SensitivityConfig,
    pub meta: MetaSolverConfig,
    pub candidate_patches: Vec<BalancePatch>,
    pub ab_mode: AbEvalMode,
    pub ab_battles: usize,
    pub targets: HealthTargets,
    pub run_id_override: Option<String>,
}

impl Default for BalanceReportConfig {
    fn default() -> Self {
        Self {
            scenario_id: "guild_war_safe_lv6".into(),
            sensitivity: SensitivityConfig::default(),
            meta: MetaSolverConfig::default(),
            candidate_patches: Vec::new(),
            ab_mode: AbEvalMode::HeadToHeadGear,
            ab_battles: 64,
            targets: HealthTargets::default(),
            run_id_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceDiagnosticBundle {
    pub metadata: BalanceRunMetadata,
    pub targets: HealthTargets,
    pub health_score: f64,
    pub recommendations: Vec<TuningRecommendation>,
    pub suggested_patch: BalancePatch,
    pub suggested_patch_toml: String,
    pub sensitivity: SensitivityReport,
    pub meta: MetaAnalysisReport,
    pub ab_comparison: Option<MultiPatchAbReport>,
    pub history: Vec<HistoricalRunSummary>,
}

#[derive(Debug, Clone)]
pub struct WrittenBundlePaths {
    pub out_dir: PathBuf,
    pub md_path: PathBuf,
    pub json_path: PathBuf,
    pub html_path: PathBuf,
    pub patch_toml_path: PathBuf,
    pub meta_json_path: PathBuf,
    pub archive_index_path: Option<PathBuf>,
}

/// End-to-end balance diagnostic runner: Sensitivity + Meta + optional A/B + TuningAdvisor.
pub fn run_full_balance_diagnostic(
    data: &GameData,
    cfg: &BalanceReportConfig,
    archive_root: Option<&Path>,
) -> Result<BalanceDiagnosticBundle, AdvisorError> {
    let scenario = resolve_scenario(&cfg.scenario_id)?;
    let sensitivity = run_sensitivity_scan(data, &scenario, &cfg.sensitivity)?;
    let meta = run_meta_analysis(data, &cfg.meta)?;

    let ab_comparison = if !cfg.candidate_patches.is_empty() {
        Some(run_multi_patch_ab(
            data,
            &cfg.candidate_patches,
            &scenario,
            cfg.ab_mode,
            cfg.ab_battles,
            cfg.sensitivity.seed ^ 0xAB00,
            false,
        )?)
    } else {
        None
    };

    let primary_tier = cfg
        .sensitivity
        .tiers
        .first()
        .copied()
        .unwrap_or(cfg.meta.tier);

    let (recommendations, health_score, suggested_patch) = analyze_and_advise(
        data,
        &sensitivity,
        &meta,
        ab_comparison.as_ref(),
        &cfg.targets,
    );
    let suggested_patch_toml =
        toml::to_string_pretty(&suggested_patch).unwrap_or_else(|_| "# serialize error".into());

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let run_id = cfg.run_id_override.clone().unwrap_or_else(|| {
        format!(
            "run_{}_{:?}",
            now_secs,
            primary_tier
        )
        .to_ascii_lowercase()
    });
    let metadata = BalanceRunMetadata {
        run_id,
        created_unix_secs: now_secs,
        git_commit: detect_git_commit(),
        scenario_id: scenario.id.clone(),
        primary_tier,
        primary_tier_label: primary_tier.label().to_string(),
        patch_ids: cfg.candidate_patches.iter().map(|p| p.id.clone()).collect(),
        seed: cfg.sensitivity.seed,
    };

    let history = archive_root
        .map(load_archive_history)
        .unwrap_or_default();

    Ok(BalanceDiagnosticBundle {
        metadata,
        targets: cfg.targets.clone(),
        health_score,
        recommendations,
        suggested_patch,
        suggested_patch_toml,
        sensitivity,
        meta,
        ab_comparison,
        history,
    })
}

/// Core rule-based `TuningAdvisor`: inspects elasticity, speed breakpoints, potential curve,
/// Meta Nash/AlphaRank diversity, and component audits to generate prioritized evidence-backed actions.
pub fn analyze_and_advise(
    data: &GameData,
    sens: &SensitivityReport,
    meta: &MetaAnalysisReport,
    ab: Option<&MultiPatchAbReport>,
    targets: &HealthTargets,
) -> (Vec<TuningRecommendation>, f64, BalancePatch) {
    let mut recs: Vec<TuningRecommendation> = Vec::new();
    let mut score = 100.0f64;

    let mut patch = BalancePatch {
        id: "advisor_suggested_tuning".into(),
        name: "XianArena TuningAdvisor 自动建议调优草案".into(),
        description: "由十维敏感度与演化 Meta 诊断自动生成的候选数值微调补丁（供 xianarena ab 复测）".into(),
        ..Default::default()
    };

    // 1. Speed vs Defense gem leverage check
    if let Some(primary) = sens.tier_elasticities.first() {
        let spd_gem = primary
            .stats
            .iter()
            .find(|s| s.stat == PerturbStat::Spd)
            .and_then(|s| s.delta_wr_per_1_gem_level)
            .unwrap_or(0.0);
        let pdef_gem = primary
            .stats
            .iter()
            .find(|s| s.stat == PerturbStat::Pdef)
            .and_then(|s| s.delta_wr_per_1_gem_level)
            .unwrap_or(0.0);
        let mdef_gem = primary
            .stats
            .iter()
            .find(|s| s.stat == PerturbStat::Mdef)
            .and_then(|s| s.delta_wr_per_1_gem_level)
            .unwrap_or(0.0);
        let def_best = pdef_gem.max(mdef_gem).max(0.25);
        let ratio = spd_gem / def_best;

        if spd_gem >= 2.0 && ratio >= targets.max_speed_vs_def_gem_ratio {
            score -= 14.0;
            recs.push(TuningRecommendation {
                priority: TuningPriority::P1High,
                category: "gem_stat_balance".into(),
                title: format!(
                    "流风石速度边际收益显著高于防御宝石（{:.1}x）",
                    ratio
                ),
                evidence: format!(
                    "{} 档位下 1 级流风石 (SPD) ≈ {:+.2}% ΔWR，而玄铁晶 (PDEF) 仅 {:+.2}%、碧玉髓 (MDEF) 仅 {:+.2}%。",
                    primary.tier_label, spd_gem, pdef_gem, mdef_gem
                ),
                suggested_direction: "建议将流风石单级速度回调 13%~20%（15 -> 12~13），同时将玄铁晶与碧玉髓由 22/级 上调至 28~32/级，拉平攻速与生存宝石含金量。".into(),
            });
            let cur_spd = data
                .gems
                .gems
                .iter()
                .find(|g| g.kind == GemKind::Liufeng)
                .map(|g| g.value_per_level)
                .unwrap_or(15);
            let cur_def = data
                .gems
                .gems
                .iter()
                .find(|g| g.kind == GemKind::Biyu)
                .map(|g| g.value_per_level)
                .unwrap_or(22);
            patch.gems.push(GemPatch {
                kind: GemKind::Liufeng,
                value_per_level: Some((cur_spd as f32 * 0.80).round().max(1.0) as u32),
                value_mult: None,
                value_add: None,
            });
            patch.gems.push(GemPatch {
                kind: GemKind::Xuantie,
                value_per_level: Some((cur_def as f32 * 1.28).round() as u32),
                value_mult: None,
                value_add: None,
            });
            patch.gems.push(GemPatch {
                kind: GemKind::Biyu,
                value_per_level: Some((cur_def as f32 * 1.28).round() as u32),
                value_mult: None,
                value_add: None,
            });
        }

        // 2. Dead / zero-elasticity affixes (e.g. Safe Lv6 seal cap overflow or MP excess)
        let dead_stats: Vec<String> = primary
            .stats
            .iter()
            .filter(|s| s.headline_delta_wr_per_1pct.abs() < targets.min_stat_affix_elasticity)
            .map(|s| format!("{}({:+.2}%)", s.stat_name, s.headline_delta_wr_per_1pct))
            .collect();
        if !dead_stats.is_empty() {
            score -= (dead_stats.len() as f64 * 2.5).min(12.0);
            let seal_zero = primary
                .stats
                .iter()
                .any(|s| s.stat == PerturbStat::SealHitPct && s.headline_delta_wr_per_1pct.abs() < 0.05)
                && primary
                    .stats
                    .iter()
                    .any(|s| s.stat == PerturbStat::SealResistPct && s.headline_delta_wr_per_1pct.abs() < 0.05);
            let dir = if seal_zero {
                "检测到封印命中在 85% 硬上限处溢出（导致 SealHit%/SealRes% 在 Safe Lv6 双双呈 0% 死词条）：建议略降基础封印命中 5%~8% 或提升低档装备/人物默认抗封 8%~12%，并核查 MP 消耗节奏与防御减伤公式。".into()
            } else {
                "建议上调低敏感度副词条数值区间，或在技能公式中强化对应属性收益，避免打造出无体感废词条。".into()
            };
            recs.push(TuningRecommendation {
                priority: if seal_zero {
                    TuningPriority::P1High
                } else {
                    TuningPriority::P2Medium
                },
                category: "dead_stat_elasticity".into(),
                title: format!(
                    "{} 档存在 {} 项低敏/零边际收益属性",
                    primary.tier_label,
                    dead_stats.len()
                ),
                evidence: format!("边际弹性低于 {:.2}%/1% 的属性：{}", targets.min_stat_affix_elasticity, dead_stats.join("、")),
                suggested_direction: dir,
            });
        }
    }

    // 3. Potential cross-tier blitz redline check
    let blitz_tiers: Vec<_> = sens
        .potential_curve
        .iter()
        .filter(|p| {
            matches!(
                p.candidate_tier,
                GearTierPreset::PotentialLv7
                    | GearTierPreset::PotentialLv8
                    | GearTierPreset::PotentialLv9
                    | GearTierPreset::PotentialLv10
            ) && (p.blitz_under_4_turns_pct > targets.max_potential_blitz_pct
                || p.avg_turns < targets.avg_turns_min * 0.65)
        })
        .collect();
    if !blitz_tiers.is_empty() {
        score -= 18.0;
        let summary: Vec<String> = blitz_tiers
            .iter()
            .map(|p| {
                format!(
                    "Lv{} (胜率 {:.1}%, 均 {:.2} 回合, <=3回合速杀 {:.1}%)",
                    p.gem_level,
                    p.winrate_vs_safe6.candidate_mean,
                    p.avg_turns,
                    p.blitz_under_4_turns_pct
                )
            })
            .collect();
        recs.push(TuningRecommendation {
            priority: TuningPriority::P0Critical,
            category: "potential_curve".into(),
            title: format!("潜能 Lv8~Lv10 跨档位速杀超红线（{} 档告警）", blitz_tiers.len()),
            evidence: format!(
                "对阵 Safe Lv6 触发 <=3 回合速杀率 > {:.0}% 或回合过短：{}",
                targets.max_potential_blitz_pct,
                summary.join("；")
            ),
            suggested_direction: "建议将潜能主属性加成曲线平滑收敛（Lv8: 22%->16%、Lv9: 35%->26%、Lv10: 50%->38%），或在甲品潜能段同步加强生存端收益，确保高潜能有显著优势且维持 6~10 回合博弈体验。".into(),
        });
        for (lv, pct) in [(8u8, 16.0f32), (9, 26.0), (10, 38.0)] {
            patch.potential_levels.push(PotentialLevelPatch {
                gem_level: lv,
                extra_main_stat_pct: pct,
            });
        }
    }

    // 4. Battle turn pacing check (baseline Safe Lv6)
    if let Some(s6) = sens
        .potential_curve
        .iter()
        .find(|p| p.candidate_tier == GearTierPreset::SafeLv6)
    {
        if s6.avg_turns < targets.avg_turns_min {
            score -= 8.0;
            recs.push(TuningRecommendation {
                priority: TuningPriority::P2Medium,
                category: "pace_and_turns".into(),
                title: format!(
                    "10v10 镜像对局节奏偏快（平均 {:.2} 回合 < 目标下限 {:.1}）",
                    s6.avg_turns, targets.avg_turns_min
                ),
                evidence: format!(
                    "Safe Lv6 镜像均回合 {:.2}，首杀回合 T{:.2}（<=3 回合速杀占比 {:.1}%）。",
                    s6.avg_turns, s6.avg_first_kill_turn, s6.blitz_under_4_turns_pct
                ),
                suggested_direction: "建议提升铠甲/头盔双防与气血基础值 10%~15%（或微调首回合点杀爆发倍率），将 10v10 帮战拉回 8~14 回合黄金博弈区间。".into(),
            });
        } else if s6.avg_turns > targets.avg_turns_max {
            score -= 6.0;
            recs.push(TuningRecommendation {
                priority: TuningPriority::P2Medium,
                category: "pace_and_turns".into(),
                title: format!(
                    "10v10 镜像对局节奏偏拖沓（平均 {:.2} 回合 > 目标上限 {:.1}）",
                    s6.avg_turns, targets.avg_turns_max
                ),
                evidence: format!("Safe Lv6 镜像均回合 {:.2}。", s6.avg_turns),
                suggested_direction: "建议略降治疗/护盾系数或提高后期破防与重伤覆盖率，避免过度膀胱局。".into(),
            });
        }
    }

    // 5. Meta diversity / single-archetype dominance check
    if let Some(top) = meta.builds.first() {
        if top.nash_share_pct > targets.max_single_archetype_nash_pct
            || meta.effective_archetypes < targets.min_effective_meta_archetypes
        {
            score -= 16.0;
            recs.push(TuningRecommendation {
                priority: TuningPriority::P0Critical,
                category: "meta_dominance".into(),
                title: format!("演化 Meta 出现单极收敛风险（N_eff={:.2}）", meta.effective_archetypes),
                evidence: format!(
                    "#1「{}」Elo={:.0}，Nash 占比 {:.1}%（阈值 <= {:.0}%），AlphaRank {:.1}%，最差对局 {:.1}%。",
                    top.name, top.elo, top.nash_share_pct, targets.max_single_archetype_nash_pct, top.alpharank_share_pct, top.min_matchup_winrate_pct
                ),
                suggested_direction: "建议针对榜首套路核心点化/宝石/宠编队做定向温和回调，并强化克制阵营生存与反打能力，恢复 N_eff >= 3.0 的多极克制生态。".into(),
            });
        } else {
            recs.push(TuningRecommendation {
                priority: TuningPriority::P3Info,
                category: "meta_health".into(),
                title: format!(
                    "演化 Meta 呈现健康多元克制生态（N_eff={:.2}，{} 组 RPS 克制环）",
                    meta.effective_archetypes,
                    meta.rps_cycles_detected.len()
                ),
                evidence: format!(
                    "Nash 最高占比 {:.1}%，Shannon 归一化多样性 {:.1}%，可剥削度 {:.4}。",
                    top.nash_share_pct,
                    meta.normalized_diversity * 100.0,
                    meta.nash_exploitability
                ),
                suggested_direction: "当前主流流派互有克制，可在保持核心架构稳定前提下优先清理零出场冷门部件。".into(),
            });
        }
    }

    // 6. Dead (zero-cast) artifacts check
    let dead_arts: Vec<&str> = meta
        .artifact_audit
        .iter()
        .filter(|a| a.casts_per_battle.unwrap_or(0.0) == 0.0)
        .map(|a| a.id.as_str())
        .collect();
    if !dead_arts.is_empty() {
        score -= ((dead_arts.len() as f64) * 1.0).min(15.0);
        let preview = dead_arts.iter().take(6).copied().collect::<Vec<_>>().join(", ");
        recs.push(TuningRecommendation {
            priority: if dead_arts.len() >= 10 {
                TuningPriority::P1High
            } else {
                TuningPriority::P2Medium
            },
            category: "dead_artifacts".into(),
            title: format!("{} / 24 件战术法器在循环赛中 0 次释放", dead_arts.len()),
            evidence: format!(
                "零释放法器代表：{}{}。",
                preview,
                if dead_arts.len() > 6 { " 等" } else { "" }
            ),
            suggested_direction: "需并行排查两条路径：(1) 降低冷门法器怒气消耗或提高触发收益；(2) 在专项 03 的 game-ai 效用函数中补齐对应战术法器的决策评分，避免 AI 长期只放少数高频法器。".into(),
        });
    }

    // 7. Underused / zero-pick pets or talents
    let dead_pets: Vec<String> = meta
        .pet_audit
        .iter()
        .filter(|p| p.pick_rate_pct < 1.0)
        .map(|p| format!("{}({})", p.name, p.id))
        .collect();
    let dead_talents: Vec<String> = meta
        .talent_audit
        .iter()
        .filter(|t| t.pick_rate_pct < 1.0)
        .map(|t| format!("{}({})", t.name, t.id))
        .collect();
    if !dead_pets.is_empty() || !dead_talents.is_empty() {
        score -= 6.0;
        recs.push(TuningRecommendation {
            priority: TuningPriority::P2Medium,
            category: "dead_pet_or_talent".into(),
            title: format!(
                "存在边缘化召唤兽（{}）或冷门天赋分支（{}）",
                dead_pets.len(),
                dead_talents.len()
            ),
            evidence: format!(
                "零首发宠：[{}]；零选取天赋：[{}]。",
                dead_pets.join(", "),
                dead_talents.join(", ")
            ),
            suggested_direction: "建议在 Meta 环境中加强护主/防守反击型召唤兽（如墨玉玄傀）与功能型天赋（如断药玄篆、玄雷护身）的数值触发回报，提升构筑多样性。".into(),
        });
    }

    // 8. Optional Patch A/B recap
    if let Some(ab_rep) = ab {
        if let Some(best) = ab_rep.results.first() {
            recs.push(TuningRecommendation {
                priority: TuningPriority::P3Info,
                category: "patch_ab_summary".into(),
                title: format!(
                    "已纳入 {} 份候选补丁 CRN A/B 实测（最大杠杆：`{}`）",
                    ab_rep.results.len(),
                    best.patch_id
                ),
                evidence: format!(
                    "`{}` ({}) 带来 ΔWR = {:+.2}% [{:+.2}%, {:+.2}%] ({}, p={:.4})。",
                    best.patch_id,
                    best.patch_name,
                    best.winrate_delta.delta_mean,
                    best.winrate_delta.ci95_low,
                    best.winrate_delta.ci95_high,
                    best.winrate_delta.significance,
                    best.winrate_delta.p_value
                ),
                suggested_direction: "可结合上述自动生成的 suggested_patch.toml 进行下一轮多补丁 CRN 配对回归验证。".into(),
            });
        }
    }

    recs.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.category.cmp(&b.category)));
    let final_score = score.clamp(0.0, 100.0);
    (recs, (final_score * 10.0).round() / 10.0, patch)
}

impl BalanceDiagnosticBundle {
    pub fn to_history_summary(&self) -> HistoricalRunSummary {
        let (top_stat_key, top_stat_el) = self
            .sensitivity
            .tier_elasticities
            .first()
            .and_then(|t| t.stats.first())
            .map(|s| (s.stat_key.clone(), s.headline_delta_wr_per_1pct))
            .unwrap_or_else(|| ("none".into(), 0.0));
        let pot8_wr = self
            .sensitivity
            .potential_curve
            .iter()
            .find(|p| p.candidate_tier == GearTierPreset::PotentialLv8)
            .map(|p| p.winrate_vs_safe6.candidate_mean);
        let top_nash = self
            .meta
            .builds
            .first()
            .map(|b| b.nash_share_pct)
            .unwrap_or(0.0);
        let dead_arts = self
            .meta
            .artifact_audit
            .iter()
            .filter(|a| a.casts_per_battle.unwrap_or(0.0) == 0.0)
            .count();
        let p0_p1 = self
            .recommendations
            .iter()
            .filter(|r| matches!(r.priority, TuningPriority::P0Critical | TuningPriority::P1High))
            .count();

        HistoricalRunSummary {
            run_id: self.metadata.run_id.clone(),
            created_unix_secs: self.metadata.created_unix_secs,
            git_commit: self.metadata.git_commit.clone(),
            primary_tier_label: self.metadata.primary_tier_label.clone(),
            health_score: self.health_score,
            top_stat_key,
            top_stat_elasticity: top_stat_el,
            pot8_vs_safe6_wr: pot8_wr,
            meta_n_eff: self.meta.effective_archetypes,
            top_nash_pct: top_nash,
            dead_artifact_count: dead_arts,
            p0_p1_issue_count: p0_p1,
        }
    }

    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena 自动化数值调优诊断总报告 (`{}`)\n\n",
            self.metadata.run_id
        ));
        md.push_str(&format!(
            "- **场景**: `{}` | **基准档位**: `{}` | **Git Commit**: `{}` | **Seed**: `{}`\n",
            self.metadata.scenario_id,
            self.metadata.primary_tier_label,
            self.metadata.git_commit,
            self.metadata.seed
        ));
        md.push_str(&format!(
            "- **综合数值平衡健康分**: **`{:.1} / 100`** | **Meta 有效流派数**: `{:.2}` | **建议条数**: `{}`\n\n",
            self.health_score,
            self.meta.effective_archetypes,
            self.recommendations.len()
        ));

        md.push_str("## 一、优先级数值调优方向清单（TuningAdvisor）\n\n");
        md.push_str("| 优先级 | 维度 | 核心诊断 | 量化证据 | 建议调整方向 |\n");
        md.push_str("| :---: | :--- | :--- | :--- | :--- |\n");
        for r in &self.recommendations {
            md.push_str(&format!(
                "| **{}** | `{}` | {} | {} | {} |\n",
                r.priority.label(),
                r.category,
                r.title,
                r.evidence,
                r.suggested_direction,
            ));
        }
        md.push('\n');

        md.push_str("## 二、自动生成的候选调优补丁草案 (`suggested_patch.toml`)\n\n");
        md.push_str("```toml\n");
        md.push_str(&self.suggested_patch_toml);
        md.push_str("\n```\n\n");

        if !self.history.is_empty() {
            md.push_str("## 三、历史版本归档趋势对比\n\n");
            md.push_str("| Run ID | Commit | 健康分 | Top 属性弹性 | Pot8 胜率 | Meta N_eff | 零释放法器 | P0/P1 告警 |\n");
            md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n");
            for h in self.history.iter().rev().take(10) {
                let pot8 = h
                    .pot8_vs_safe6_wr
                    .map(|v| format!("{:.1}%", v))
                    .unwrap_or_else(|| "—".into());
                md.push_str(&format!(
                    "| `{}` | `{}` | {:.1} | `{}` ({:+.2}%) | {} | {:.2} | {} | {} |\n",
                    h.run_id,
                    h.git_commit,
                    h.health_score,
                    h.top_stat_key,
                    h.top_stat_elasticity,
                    pot8,
                    h.meta_n_eff,
                    h.dead_artifact_count,
                    h.p0_p1_issue_count,
                ));
            }
            md.push('\n');
        }

        if let Some(ab) = &self.ab_comparison {
            md.push_str("---\n\n");
            md.push_str(&ab.render_markdown());
        }
        md.push_str("---\n\n");
        md.push_str(&self.sensitivity.render_markdown());
        md.push_str("---\n\n");
        md.push_str(&self.meta.render_markdown());
        md
    }

    pub fn render_html(&self) -> String {
        render_balance_dashboard_html(self)
    }

    /// Persist all bundle files (`balance_report.md`, `balance_metrics.json`,
    /// `balance_dashboard.html`, `suggested_patch.toml`, `run_meta.json`) to `out_dir`,
    /// and optionally archive & append to `<archive_root>/index.json`.
    pub fn write_bundle(
        &self,
        out_dir: &Path,
        archive_root: Option<&Path>,
    ) -> Result<WrittenBundlePaths, AdvisorError> {
        fs::create_dir_all(out_dir)?;
        let md_path = out_dir.join("balance_report.md");
        let json_path = out_dir.join("balance_metrics.json");
        let html_path = out_dir.join("balance_dashboard.html");
        let patch_toml_path = out_dir.join("suggested_patch.toml");
        let meta_json_path = out_dir.join("run_meta.json");

        let md = self.render_markdown();
        let json = serde_json::to_string_pretty(self)?;
        let html = self.render_html();
        let meta_json = serde_json::to_string_pretty(&self.metadata)?;

        fs::write(&md_path, &md)?;
        fs::write(&json_path, &json)?;
        fs::write(&html_path, &html)?;
        fs::write(&patch_toml_path, &self.suggested_patch_toml)?;
        fs::write(&meta_json_path, &meta_json)?;

        let archive_index_path = if let Some(root) = archive_root {
            fs::create_dir_all(root)?;
            let run_dir = root.join(&self.metadata.run_id);
            if run_dir != out_dir {
                fs::create_dir_all(&run_dir)?;
                fs::write(run_dir.join("balance_report.md"), &md)?;
                fs::write(run_dir.join("balance_metrics.json"), &json)?;
                fs::write(run_dir.join("balance_dashboard.html"), &html)?;
                fs::write(run_dir.join("suggested_patch.toml"), &self.suggested_patch_toml)?;
                fs::write(run_dir.join("run_meta.json"), &meta_json)?;
            }
            let mut idx = load_archive_history(root);
            let cur = self.to_history_summary();
            idx.retain(|h| h.run_id != cur.run_id);
            idx.push(cur);
            let idx_path = root.join("index.json");
            fs::write(&idx_path, serde_json::to_string_pretty(&idx)?)?;
            Some(idx_path)
        } else {
            None
        };

        Ok(WrittenBundlePaths {
            out_dir: out_dir.to_path_buf(),
            md_path,
            json_path,
            html_path,
            patch_toml_path,
            meta_json_path,
            archive_index_path,
        })
    }
}

pub fn load_archive_history(archive_root: &Path) -> Vec<HistoricalRunSummary> {
    let idx_path = archive_root.join("index.json");
    fs::read_to_string(idx_path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<HistoricalRunSummary>>(&s).ok())
        .unwrap_or_default()
}

fn detect_git_commit() -> String {
    Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}
