//! Ten-stat marginal elasticity, speed breakpoint, equivalent stat weights & cross-tier potential curve scanner.
//!
//! Answers core numerical design questions directly from full 10v10 simulated combat:
//! 1. **Marginal Stat Elasticity**: What is `ΔWinRate / +1% budget`, `ΔWinRate / +1 Gem Level`, and
//!    `ΔWinRate / +1 Grade-A Sub-Affix` across all 10 combat attributes and gear tiers (Safe Lv6,
//!    Potential Lv8, Potential Lv10)? Where do diminishing returns or non-linear inflection points appear?
//! 2. **Per-Class Equivalent Stat Weights**: For each of the 4 classes (Tianjian, Xuanlei, Lingxu, Jishi),
//!    how many points of PATK / MATK / HP / PDEF / MDEF / Crit% / SealHit% equal 1 point of Speed?
//!    Which sub-affixes or gems are over-budget or undervalued?
//! 3. **Speed Breakpoint Ladder**: Fine-grained `[-45 .. +45]` SPD scan for both whole-team speed and
//!    sealer (`Lingxu`) 1st-speed duels, measuring Turn-1 Hero First-Actor Initiative % and steepest
//!    `ΔWinRate per +10 SPD` step to diagnose `Liufeng` (`15/lv`) and speed-enlightenment tuning.
//! 4. **Cross-Tier Potential Suppression Curve**: Safe Lv6 vs C / B / Safe6 / Potential Lv7..10
//!    winrate curve, average turns, first-kill turn, and `< 4`-turn blitz rate.

use std::fs;
use std::path::Path;

use game_core::{BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData, GemKind, Grade};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, CombatStats};
use thiserror::Error;

use crate::arena::{ArenaError, ArenaMatchConfig};
use crate::balance::ab_test::{
    collapse_mirror_pairs, first_kill_value, paired_delta_stats, spec_a_win_indicator, tiebreak_hp,
    PairedMetricDelta,
};
use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::opponents::ArenaController;
use crate::scenario::{expand_scenario_matches, ScenarioError, ScenarioSpec, TeamTemplateSpec};
use crate::telemetry::{SingleBattleTelemetry, TelemetryAccumulator};

#[derive(Debug, Error)]
pub enum SensitivityError {
    #[error("scenario error: {0}")]
    Scenario(#[from] ScenarioError),
    #[error("arena error: {0}")]
    Arena(#[from] ArenaError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid sensitivity config: {0}")]
    InvalidConfig(String),
}

/// All 10 combat stats exposed by equipment, gems, affixes, and enlightenments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerturbStat {
    Hp,
    Mp,
    Patk,
    Pdef,
    Matk,
    Mdef,
    Spd,
    CritPct,
    SealHitPct,
    SealResistPct,
}

impl PerturbStat {
    pub const ALL: [Self; 10] = [
        Self::Hp,
        Self::Mp,
        Self::Patk,
        Self::Pdef,
        Self::Matk,
        Self::Mdef,
        Self::Spd,
        Self::CritPct,
        Self::SealHitPct,
        Self::SealResistPct,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Hp => "hp",
            Self::Mp => "mp",
            Self::Patk => "patk",
            Self::Pdef => "pdef",
            Self::Matk => "matk",
            Self::Mdef => "mdef",
            Self::Spd => "spd",
            Self::CritPct => "crit_pct",
            Self::SealHitPct => "seal_hit_pct",
            Self::SealResistPct => "seal_resist_pct",
        }
    }

    pub const fn cn_name(self) -> &'static str {
        match self {
            Self::Hp => "气血(HP)",
            Self::Mp => "灵力(MP)",
            Self::Patk => "物攻(PATK)",
            Self::Pdef => "物防(PDEF)",
            Self::Matk => "法攻(MATK)",
            Self::Mdef => "法防(MDEF)",
            Self::Spd => "速度(SPD)",
            Self::CritPct => "暴击率(Crit%)",
            Self::SealHitPct => "封印命中(SealHit%)",
            Self::SealResistPct => "抗封(SealRes%)",
        }
    }

    pub const fn is_pct_point(self) -> bool {
        matches!(self, Self::CritPct | Self::SealHitPct | Self::SealResistPct)
    }

    pub const fn gem_kind(self) -> Option<GemKind> {
        match self {
            Self::Hp => Some(GemKind::Changsheng),
            Self::Patk => Some(GemKind::Chiyang),
            Self::Pdef => Some(GemKind::Xuantie),
            Self::Matk => Some(GemKind::Xuanling),
            Self::Mdef => Some(GemKind::Biyu),
            Self::Spd => Some(GemKind::Liufeng),
            Self::Mp | Self::CritPct | Self::SealHitPct | Self::SealResistPct => None,
        }
    }

    pub const fn affix_id(self) -> &'static str {
        match self {
            Self::Hp => "affix_hp",
            Self::Mp => "affix_mp",
            Self::Patk => "affix_patk",
            Self::Pdef => "affix_pdef",
            Self::Matk => "affix_matk",
            Self::Mdef => "affix_mdef",
            Self::Spd => "affix_spd",
            Self::CritPct => "affix_crit",
            Self::SealHitPct => "affix_seal_hit",
            Self::SealResistPct => "affix_seal_resist",
        }
    }

    pub fn read(self, s: &CombatStats) -> f64 {
        match self {
            Self::Hp => s.hp as f64,
            Self::Mp => s.mp as f64,
            Self::Patk => s.patk as f64,
            Self::Pdef => s.pdef as f64,
            Self::Matk => s.matk as f64,
            Self::Mdef => s.mdef as f64,
            Self::Spd => s.spd as f64,
            Self::CritPct => s.crit_pct as f64,
            Self::SealHitPct => s.seal_hit_pct as f64,
            Self::SealResistPct => s.seal_resist_pct as f64,
        }
    }

    /// Apply an equal-budget percentage perturbation (`pct`, e.g. `+5.0` = `+5%` of raw stat or `+5pp`
    /// for percentage stats). Returns the actual absolute delta applied.
    pub fn apply_pct_budget(self, s: &mut CombatStats, pct: f64) -> f64 {
        let before = self.read(s);
        let delta = if self.is_pct_point() {
            pct.round() as i32
        } else {
            (before * pct / 100.0).round() as i32
        };
        self.apply_absolute_delta(s, delta)
    }

    /// Apply an exact integer delta to the stat (clamped to valid combat bounds).
    /// Returns the actual applied delta (`after - before`).
    pub fn apply_absolute_delta(self, s: &mut CombatStats, delta: i32) -> f64 {
        let before = self.read(s);
        match self {
            Self::Hp => s.hp = (s.hp as i64 + delta as i64).max(1) as u32,
            Self::Mp => s.mp = (s.mp as i64 + delta as i64).max(1) as u32,
            Self::Patk => s.patk = (s.patk as i64 + delta as i64).max(1) as u32,
            Self::Pdef => s.pdef = (s.pdef as i64 + delta as i64).max(1) as u32,
            Self::Matk => s.matk = (s.matk as i64 + delta as i64).max(1) as u32,
            Self::Mdef => s.mdef = (s.mdef as i64 + delta as i64).max(1) as u32,
            Self::Spd => s.spd = (s.spd as i64 + delta as i64).max(1) as u32,
            Self::CritPct => {
                s.crit_pct = (s.crit_pct as i32 + delta).clamp(0, 100) as u16;
            }
            Self::SealHitPct => {
                s.seal_hit_pct = (s.seal_hit_pct as i32 + delta).clamp(0, 100) as u16;
            }
            Self::SealResistPct => {
                s.seal_resist_pct = (s.seal_resist_pct as i32 + delta).clamp(0, 100) as u16;
            }
        }
        self.read(s) - before
    }
}

/// Which heroes on the candidate side receive the perturbation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PerturbTarget {
    AllHeroes,
    FirstOfClass(ClassId),
}

#[derive(Debug, Clone, Copy)]
enum PerturbOp {
    PctBudget { stat: PerturbStat, pct: f64 },
    Absolute { stat: PerturbStat, delta: i32 },
}

/// Configuration for a full multi-dimensional sensitivity scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensitivityConfig {
    pub tiers: Vec<GearTierPreset>,
    pub perturb_pcts: Vec<f64>,
    pub class_matrix_budget_pct: f64,
    pub speed_deltas_team: Vec<i32>,
    pub speed_deltas_sealer: Vec<i32>,
    pub run_class_matrix: bool,
    pub run_speed_breakpoints: bool,
    pub run_potential_curve: bool,
    pub battles_per_point: usize,
    pub seed: u64,
}

impl Default for SensitivityConfig {
    fn default() -> Self {
        Self {
            tiers: vec![
                GearTierPreset::SafeLv6,
                GearTierPreset::PotentialLv8,
                GearTierPreset::PotentialLv10,
            ],
            perturb_pcts: vec![3.0, 6.0, 10.0],
            class_matrix_budget_pct: 8.0,
            speed_deltas_team: vec![-45, -30, -20, -15, -10, -5, 0, 5, 10, 15, 20, 30, 45],
            speed_deltas_sealer: vec![-30, -20, -15, -10, -5, 0, 5, 10, 15, 20, 30],
            run_class_matrix: true,
            run_speed_breakpoints: true,
            run_potential_curve: true,
            battles_per_point: 64,
            seed: 2026_6006,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatCurvePoint {
    pub budget_pct: f64,
    pub avg_stat_delta: f64,
    pub winrate_delta: PairedMetricDelta,
    pub delta_wr_per_1pct: f64,
    pub avg_turns_delta: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierStatElasticity {
    pub tier: GearTierPreset,
    pub tier_label: String,
    pub stat: PerturbStat,
    pub stat_key: String,
    pub stat_name: String,
    pub baseline_avg_stat: f64,
    pub points: Vec<StatCurvePoint>,
    /// Headline marginal elasticity (`ΔWinRate% per +1% budget`) across scanned perturbation steps.
    pub headline_delta_wr_per_1pct: f64,
    /// Estimated `ΔWinRate%` per +1 level of the corresponding gem (when socketable as a gem).
    pub delta_wr_per_1_gem_level: Option<f64>,
    /// Estimated `ΔWinRate%` per +1 midpoint sub-affix of this tier's equipment grade.
    pub delta_wr_per_1_affix: f64,
    /// Ratio of upper-budget slope to lower-budget slope (`< 0.70`: diminishing, `> 1.30`: convex/breakpoint).
    pub diminishing_ratio: f64,
    pub verdict: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierElasticitySummary {
    pub tier: GearTierPreset,
    pub tier_label: String,
    pub stats: Vec<TierStatElasticity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassStatCell {
    pub class_id: ClassId,
    pub class_name: String,
    pub stat: PerturbStat,
    pub stat_key: String,
    pub stat_name: String,
    pub baseline_avg_stat: f64,
    pub avg_stat_delta: f64,
    pub winrate_delta: PairedMetricDelta,
    pub delta_wr_per_1pct: f64,
    pub delta_wr_per_1_point: f64,
    pub delta_wr_per_1_affix: f64,
    pub delta_wr_per_1_gem_level: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatEquivItem {
    pub stat_key: String,
    pub stat_name: String,
    /// How many points of this stat provide the same ΔWR as 1 point of the anchor stat (Speed).
    /// `None` if this stat has negligible or non-positive elasticity for the class.
    pub points_per_1_anchor: Option<f64>,
    pub delta_wr_per_1_affix: f64,
    /// Normalized affix value relative to median positive affix on this class (`>1.8` over-budget, `<0.35` weak).
    pub affix_value_ratio: f64,
    pub affix_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassEquivWeights {
    pub class_id: ClassId,
    pub class_name: String,
    pub anchor_stat_key: String,
    pub anchor_delta_wr_per_point: f64,
    pub equivalents: Vec<StatEquivItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedBreakpointPoint {
    pub speed_delta: i32,
    pub winrate_delta: PairedMetricDelta,
    /// Percentage of battles where the Candidate side acted first among heroes on Turn 1.
    pub first_turn_lead_rate_pct: f64,
    pub avg_turns: f64,
    pub avg_first_kill_turn: f64,
    /// Local slope (`ΔWR% per +10 SPD`) relative to previous ladder step.
    pub marginal_wr_per_10_spd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedBreakpointReport {
    pub tier: GearTierPreset,
    pub tier_label: String,
    pub team_curve: Vec<SpeedBreakpointPoint>,
    pub sealer_curve: Vec<SpeedBreakpointPoint>,
    pub team_steepest_window: String,
    pub team_max_wr_per_10_spd: f64,
    pub sealer_steepest_window: String,
    pub sealer_max_wr_per_10_spd: f64,
    pub liufeng_diagnosis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PotentialTierPoint {
    pub candidate_tier: GearTierPreset,
    pub tier_label: String,
    pub gem_level: u8,
    pub potential_bonus_pct: f32,
    pub winrate_vs_safe6: PairedMetricDelta,
    pub avg_turns: f64,
    pub avg_first_kill_turn: f64,
    pub blitz_under_4_turns_pct: f64,
    pub health_verdict: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensitivityReport {
    pub scenario_id: String,
    pub battles_per_point: usize,
    pub seed: u64,
    pub tier_elasticities: Vec<TierElasticitySummary>,
    pub class_matrix_tier: Option<GearTierPreset>,
    pub class_matrix: Vec<ClassStatCell>,
    pub class_equiv_weights: Vec<ClassEquivWeights>,
    pub speed_breakpoints: Option<SpeedBreakpointReport>,
    pub potential_curve: Vec<PotentialTierPoint>,
}

impl SensitivityReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena 十维属性边际价值与临界点敏感度报告 (`{}`)\n\n",
            self.scenario_id
        ));
        md.push_str(&format!(
            "- **每探测点镜像 CRN 场次**: `{}` | **Base Seed**: `{}`\n\n",
            self.battles_per_point, self.seed
        ));

        // Section 1: Multi-tier 10-stat elasticity
        md.push_str("## 1. 跨装备档位 · 十维属性边际胜率弹性（ΔWR / +1% 预算）\n\n");
        for ts in &self.tier_elasticities {
            md.push_str(&format!("### 档位：`{}`\n\n", ts.tier_label));
            md.push_str("| 排名 | 属性 | 基线均值 | 主弹性 (ΔWR/+1%) | ΔWR/1级宝石 | ΔWR/1条副词条 | 曲线斜率比 | 诊断 |\n");
            md.push_str("| :---: | :--- | :---: | :---: | :---: | :---: | :---: | :--- |\n");
            for (idx, st) in ts.stats.iter().enumerate() {
                let gem_col = st
                    .delta_wr_per_1_gem_level
                    .map(|v| format!("{:+.2}%", v))
                    .unwrap_or_else(|| "—".into());
                md.push_str(&format!(
                    "| {} | {} | {:.1} | **{:+.2}%** | {} | {:+.2}% | {:.2}x | {} |\n",
                    idx + 1,
                    st.stat_name,
                    st.baseline_avg_stat,
                    st.headline_delta_wr_per_1pct,
                    gem_col,
                    st.delta_wr_per_1_affix,
                    st.diminishing_ratio,
                    st.verdict,
                ));
            }
            md.push('\n');
        }

        // Section 2: Per-class matrix & equivalent stat weights
        if !self.class_equiv_weights.is_empty() {
            md.push_str(&format!(
                "## 2. 分职业 × 十维属性等效权重与副词条含金量审计（基准档位：`{}`）\n\n",
                self.class_matrix_tier
                    .map(|t| t.label())
                    .unwrap_or("Safe Lv6")
            ));

            // Compact 4x10 matrix (ΔWR / +1% single-hero budget)
            md.push_str("### 2.1 单英雄微扰边际弹性矩阵（ΔWR% / +1% 预算）\n\n");
            md.push_str("| 职业 | HP | MP | PATK | PDEF | MATK | MDEF | SPD | Crit% | SealHit% | SealRes% |\n");
            md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n");
            for cid in [
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Lingxu,
                ClassId::Jishi,
            ] {
                let cname = class_cn_name(cid);
                let mut row = format!("| {} |", cname);
                for st in PerturbStat::ALL {
                    let val = self
                        .class_matrix
                        .iter()
                        .find(|c| c.class_id == cid && c.stat == st)
                        .map(|c| format!(" {:+.2}% |", c.delta_wr_per_1pct))
                        .unwrap_or_else(|| " — |".into());
                    row.push_str(&val);
                }
                row.push('\n');
                md.push_str(&row);
            }
            md.push('\n');

            md.push_str("### 2.2 分职业等效属性换算表（锚点：1 点速度 SPD）\n\n");
            for eq in &self.class_equiv_weights {
                md.push_str(&format!(
                    "#### {}（锚点 `1 {}` ≈ `{:+.4}% ΔWR`）\n\n",
                    eq.class_name, eq.anchor_stat_key, eq.anchor_delta_wr_per_point
                ));
                md.push_str("| 属性 | 1 点 SPD 等效数值 | ΔWR / 1 条副词条 | 副词条含金量比 | 评级 |\n");
                md.push_str("| :--- | :---: | :---: | :---: | :---: |\n");
                for item in &eq.equivalents {
                    let eq_str = item
                        .points_per_1_anchor
                        .map(|v| format!("{:.1}", v))
                        .unwrap_or_else(|| "收益极低/非正向".into());
                    md.push_str(&format!(
                        "| {} | {} | {:+.2}% | {:.2}x | {} |\n",
                        item.stat_name,
                        eq_str,
                        item.delta_wr_per_1_affix,
                        item.affix_value_ratio,
                        item.affix_tag,
                    ));
                }
                md.push('\n');
            }
        }

        // Section 3: Speed breakpoint ladder
        if let Some(sb) = &self.speed_breakpoints {
            md.push_str(&format!(
                "## 3. 速度一速临界点（Breakpoint）与流风石诊断（`{}`）\n\n",
                sb.tier_label
            ));
            md.push_str(&format!(
                "- **全队速度最陡峭阶跃窗口**：`{}`（`{:+.2}% ΔWR / +10 SPD`）\n",
                sb.team_steepest_window, sb.team_max_wr_per_10_spd
            ));
            md.push_str(&format!(
                "- **凌虚封系一速最陡峭窗口**：`{}`（`{:+.2}% ΔWR / +10 SPD`）\n",
                sb.sealer_steepest_window, sb.sealer_max_wr_per_10_spd
            ));
            md.push_str(&format!("- **流风石（15 SPD/级）诊断**：{}\n\n", sb.liufeng_diagnosis));

            md.push_str("### 3.1 全队速度梯度曲线\n\n");
            md.push_str("| ΔSPD | Δ胜率 (95% CI) | 显著性 | T1 英雄一速率 | 平均回合 | 首杀回合 | 局部斜率 (ΔWR/+10 SPD) |\n");
            md.push_str("| :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n");
            for pt in &sb.team_curve {
                let slope = pt
                    .marginal_wr_per_10_spd
                    .map(|v| format!("{:+.2}%", v))
                    .unwrap_or_else(|| "—".into());
                md.push_str(&format!(
                    "| {:+} | {:+.2}% [{:+.2}%, {:+.2}%] | {} | {:.1}% | {:.2} | {:.2} | {} |\n",
                    pt.speed_delta,
                    pt.winrate_delta.delta_mean,
                    pt.winrate_delta.ci95_low,
                    pt.winrate_delta.ci95_high,
                    pt.winrate_delta.significance,
                    pt.first_turn_lead_rate_pct,
                    pt.avg_turns,
                    pt.avg_first_kill_turn,
                    slope,
                ));
            }
            md.push('\n');

            md.push_str("### 3.2 凌虚封系单体一速梯度曲线\n\n");
            md.push_str("| 凌虚 ΔSPD | Δ胜率 (95% CI) | 显著性 | T1 英雄一速率 | 平均回合 | 局部斜率 (ΔWR/+10 SPD) |\n");
            md.push_str("| :---: | :---: | :---: | :---: | :---: | :---: |\n");
            for pt in &sb.sealer_curve {
                let slope = pt
                    .marginal_wr_per_10_spd
                    .map(|v| format!("{:+.2}%", v))
                    .unwrap_or_else(|| "—".into());
                md.push_str(&format!(
                    "| {:+} | {:+.2}% [{:+.2}%, {:+.2}%] | {} | {:.1}% | {:.2} | {} |\n",
                    pt.speed_delta,
                    pt.winrate_delta.delta_mean,
                    pt.winrate_delta.ci95_low,
                    pt.winrate_delta.ci95_high,
                    pt.winrate_delta.significance,
                    pt.first_turn_lead_rate_pct,
                    pt.avg_turns,
                    slope,
                ));
            }
            md.push('\n');
        }

        // Section 4: Cross-tier potential suppression curve
        if !self.potential_curve.is_empty() {
            md.push_str("## 4. 潜能跨档位压制曲线（对阵基准：`Safe Lv6 (Grade A)`）\n\n");
            md.push_str("| 对手档位 | 宝石级 | 潜能主属性加成 | 对 Safe Lv6 胜率 (95% CI) | 平均回合 | 首杀回合 | <=3回合速杀率 | 健康度判定 |\n");
            md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |\n");
            for pt in &self.potential_curve {
                md.push_str(&format!(
                    "| {} | Lv{} | +{:.0}% | **{:.2}%** (Δ{:+.2}% [{:+.2}%, {:+.2}%]) | {:.2} | {:.2} | {:.1}% | {} |\n",
                    pt.tier_label,
                    pt.gem_level,
                    pt.potential_bonus_pct,
                    pt.winrate_vs_safe6.candidate_mean,
                    pt.winrate_vs_safe6.delta_mean,
                    pt.winrate_vs_safe6.ci95_low,
                    pt.winrate_vs_safe6.ci95_high,
                    pt.avg_turns,
                    pt.avg_first_kill_turn,
                    pt.blitz_under_4_turns_pct,
                    pt.health_verdict,
                ));
            }
            md.push('\n');
        }

        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(), SensitivityError> {
        fs::create_dir_all(out_dir)?;
        let json_path = out_dir.join(format!("sensitivity_{}_report.json", self.scenario_id));
        let md_path = out_dir.join(format!("sensitivity_{}_report.md", self.scenario_id));
        fs::write(
            json_path,
            serde_json::to_string_pretty(self).expect("serialize sensitivity report"),
        )?;
        fs::write(md_path, self.render_markdown())?;
        Ok(())
    }
}

struct MatchObs {
    tel: SingleBattleTelemetry,
    turn1_first_hero_side: Option<BattleSide>,
    baseline_stat_sum: f64,
    stat_delta_sum: f64,
    perturbed_units: usize,
}

/// Execute the complete multi-dimensional sensitivity scan on `base_scenario`.
pub fn run_sensitivity_scan(
    data: &GameData,
    base_scenario: &ScenarioSpec,
    cfg: &SensitivityConfig,
) -> Result<SensitivityReport, SensitivityError> {
    if cfg.tiers.is_empty() {
        return Err(SensitivityError::InvalidConfig(
            "at least one tier must be specified".into(),
        ));
    }
    if cfg.perturb_pcts.is_empty() {
        return Err(SensitivityError::InvalidConfig(
            "at least one perturb_pct must be specified".into(),
        ));
    }
    let even_battles = if cfg.battles_per_point < 2 {
        2
    } else {
        cfg.battles_per_point - (cfg.battles_per_point % 2)
    };

    // 1. Multi-tier 10-stat marginal elasticity
    let mut tier_elasticities = Vec::with_capacity(cfg.tiers.len());
    let mut primary_tier_ctrl: Option<(GearTierPreset, Vec<ArenaMatchConfig>, Vec<MatchObs>)> =
        None;

    for (t_idx, &tier) in cfg.tiers.iter().enumerate() {
        let tier_sc = scenario_with_tier(base_scenario, tier);
        let tier_seed = cfg.seed ^ ((t_idx as u64 + 1).wrapping_mul(0x517C_C1B7_2722_0A95));
        let (configs, _) = expand_scenario_matches(&tier_sc, Some(even_battles), Some(tier_seed));

        // Precompute symmetric baseline control matches ONCE per tier!
        let ctrl_obs = run_batch_perturbed(data, &configs, None)?;

        let mut tier_stats = Vec::with_capacity(PerturbStat::ALL.len());
        for (s_idx, &stat) in PerturbStat::ALL.iter().enumerate() {
            let mut curve_pts = Vec::with_capacity(cfg.perturb_pcts.len());
            let mut baseline_avg = 0.0f64;

            for (p_idx, &pct) in cfg.perturb_pcts.iter().enumerate() {
                let cand_obs = run_batch_perturbed(
                    data,
                    &configs,
                    Some((PerturbTarget::AllHeroes, PerturbOp::PctBudget { stat, pct })),
                )?;
                let (b_avg, d_avg) = average_stat_and_delta(&cand_obs);
                baseline_avg = b_avg;
                let (wr_delta, turns_delta) = compare_against_ctrl(
                    &ctrl_obs,
                    &cand_obs,
                    tier_seed ^ ((s_idx as u64) << 12) ^ (p_idx as u64 + 1),
                );
                let per_1pct = if pct.abs() > 1e-9 {
                    round2(wr_delta.delta_mean / pct)
                } else {
                    0.0
                };
                curve_pts.push(StatCurvePoint {
                    budget_pct: pct,
                    avg_stat_delta: round2(d_avg),
                    winrate_delta: wr_delta,
                    delta_wr_per_1pct: per_1pct,
                    avg_turns_delta: turns_delta.delta_mean,
                });
            }

            let headline = weighted_headline_elasticity(&curve_pts);
            let dim_ratio = compute_diminishing_ratio(&curve_pts);
            let wr_per_point = estimate_wr_per_point(&curve_pts);
            let gem_val = stat.gem_kind().and_then(|gk| gem_value_per_level(data, gk));
            let wr_per_gem = gem_val.map(|v| round2(wr_per_point * v));
            let affix_mid = affix_midpoint(data, stat.affix_id(), tier.equip_grade());
            let wr_per_affix = round2(wr_per_point * affix_mid);

            let verdict = classify_elasticity(headline, dim_ratio);
            tier_stats.push(TierStatElasticity {
                tier,
                tier_label: tier.label().to_string(),
                stat,
                stat_key: stat.key().to_string(),
                stat_name: stat.cn_name().to_string(),
                baseline_avg_stat: round2(baseline_avg),
                points: curve_pts,
                headline_delta_wr_per_1pct: round2(headline),
                delta_wr_per_1_gem_level: wr_per_gem,
                delta_wr_per_1_affix: wr_per_affix,
                diminishing_ratio: round2(dim_ratio),
                verdict,
            });
        }

        tier_stats.sort_by(|a, b| {
            b.headline_delta_wr_per_1pct
                .total_cmp(&a.headline_delta_wr_per_1pct)
                .then_with(|| a.stat_key.cmp(&b.stat_key))
        });

        tier_elasticities.push(TierElasticitySummary {
            tier,
            tier_label: tier.label().to_string(),
            stats: tier_stats,
        });

        if t_idx == 0 {
            primary_tier_ctrl = Some((tier, configs, ctrl_obs));
        }
    }

    let (primary_tier, primary_configs, primary_ctrl) =
        primary_tier_ctrl.expect("non-empty tiers");

    // 2. Per-class x 10-stat elasticity & equivalent weights (on primary tier)
    let mut class_matrix = Vec::new();
    let mut class_equiv_weights = Vec::new();
    let class_matrix_tier = if cfg.run_class_matrix {
        let pct = cfg.class_matrix_budget_pct.max(1.0);
        let grade = primary_tier.equip_grade();
        let classes = [
            ClassId::Tianjian,
            ClassId::Xuanlei,
            ClassId::Lingxu,
            ClassId::Jishi,
        ];

        for (c_idx, &cid) in classes.iter().enumerate() {
            let mut class_cells = Vec::with_capacity(PerturbStat::ALL.len());
            for (s_idx, &stat) in PerturbStat::ALL.iter().enumerate() {
                let cand_obs = run_batch_perturbed(
                    data,
                    &primary_configs,
                    Some((
                        PerturbTarget::FirstOfClass(cid),
                        PerturbOp::PctBudget { stat, pct },
                    )),
                )?;
                let (b_avg, d_avg) = average_stat_and_delta(&cand_obs);
                let (wr_delta, _) = compare_against_ctrl(
                    &primary_ctrl,
                    &cand_obs,
                    cfg.seed ^ 0xA000 ^ ((c_idx as u64) << 8) ^ (s_idx as u64),
                );
                let per_1pct = round2(wr_delta.delta_mean / pct);
                let per_point = if d_avg.abs() > 1e-6 {
                    wr_delta.delta_mean / d_avg
                } else {
                    0.0
                };
                let affix_mid = affix_midpoint(data, stat.affix_id(), grade);
                let per_affix = round2(per_point * affix_mid);
                let per_gem = stat
                    .gem_kind()
                    .and_then(|gk| gem_value_per_level(data, gk))
                    .map(|v| round2(per_point * v));

                class_cells.push(ClassStatCell {
                    class_id: cid,
                    class_name: class_cn_name(cid).to_string(),
                    stat,
                    stat_key: stat.key().to_string(),
                    stat_name: stat.cn_name().to_string(),
                    baseline_avg_stat: round2(b_avg),
                    avg_stat_delta: round2(d_avg),
                    winrate_delta: wr_delta,
                    delta_wr_per_1pct: per_1pct,
                    delta_wr_per_1_point: round4(per_point),
                    delta_wr_per_1_affix: per_affix,
                    delta_wr_per_1_gem_level: per_gem,
                });
            }

            class_equiv_weights.push(build_class_equiv_weights(cid, &class_cells));
            class_matrix.extend(class_cells);
        }
        Some(primary_tier)
    } else {
        None
    };

    // 3. Speed breakpoint curves (Team-wide + Lingxu 1st-speed sealer duel)
    let speed_breakpoints = if cfg.run_speed_breakpoints {
        let team_curve = scan_speed_ladder(
            data,
            &primary_configs,
            &primary_ctrl,
            PerturbTarget::AllHeroes,
            &cfg.speed_deltas_team,
            cfg.seed ^ 0x5D01,
        )?;
        let sealer_curve = scan_speed_ladder(
            data,
            &primary_configs,
            &primary_ctrl,
            PerturbTarget::FirstOfClass(ClassId::Lingxu),
            &cfg.speed_deltas_sealer,
            cfg.seed ^ 0x5D02,
        )?;
        let (team_win, team_slope) = find_steepest_speed_window(&team_curve);
        let (sealer_win, sealer_slope) = find_steepest_speed_window(&sealer_curve);
        let liufeng_diag = diagnose_liufeng(data, team_slope, sealer_slope, &team_curve);

        Some(SpeedBreakpointReport {
            tier: primary_tier,
            tier_label: primary_tier.label().to_string(),
            team_curve,
            sealer_curve,
            team_steepest_window: team_win,
            team_max_wr_per_10_spd: round2(team_slope),
            sealer_steepest_window: sealer_win,
            sealer_max_wr_per_10_spd: round2(sealer_slope),
            liufeng_diagnosis: liufeng_diag,
        })
    } else {
        None
    };

    // 4. Cross-tier potential suppression curve vs Safe Lv6
    let potential_curve = if cfg.run_potential_curve {
        scan_potential_curve(
            data,
            base_scenario,
            even_battles,
            cfg.seed ^ 0x7070,
        )?
    } else {
        Vec::new()
    };

    Ok(SensitivityReport {
        scenario_id: base_scenario.id.clone(),
        battles_per_point: even_battles,
        seed: cfg.seed,
        tier_elasticities,
        class_matrix_tier,
        class_matrix,
        class_equiv_weights,
        speed_breakpoints,
        potential_curve,
    })
}

fn scenario_with_tier(base: &ScenarioSpec, tier: GearTierPreset) -> ScenarioSpec {
    let mut sc = base.clone();
    sc.mirror_swap = true;
    let rotation = TeamTemplateSpec::CompRotation {
        comps: vec![
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            TeamCompPreset::FlexXuanlei,
            TeamCompPreset::FlexJishi,
        ],
        tier,
    };
    sc.team_a = rotation.clone();
    sc.team_b = rotation;
    sc
}

fn run_batch_perturbed(
    data: &GameData,
    configs: &[ArenaMatchConfig],
    perturb: Option<(PerturbTarget, PerturbOp)>,
) -> Result<Vec<MatchObs>, ArenaError> {
    configs
        .par_iter()
        .enumerate()
        .map(|(i, cfg)| {
            let cand_side = if (i % 2) == 0 {
                BattleSide::TeamA
            } else {
                BattleSide::TeamB
            };
            run_single_perturbed_match(data, cfg, cand_side, perturb)
        })
        .collect()
}

fn run_single_perturbed_match(
    data: &GameData,
    cfg: &ArenaMatchConfig,
    candidate_side: BattleSide,
    perturb: Option<(PerturbTarget, PerturbOp)>,
) -> Result<MatchObs, ArenaError> {
    let mut units: Vec<BattleUnitInit> = Vec::with_capacity(cfg.team_a.len() + cfg.team_b.len());
    let mut baseline_stat_sum = 0.0f64;
    let mut stat_delta_sum = 0.0f64;
    let mut perturbed_units = 0usize;

    let mut apply_side = |side: BattleSide,
                          specs: &[crate::loadout::HeroLoadoutSpec],
                          mult: u64,
                          offset: u64|
     -> Result<(), ArenaError> {
        let mut class_hit = false;
        for (slot, spec) in specs.iter().enumerate() {
            let unit_seed = cfg
                .seed
                .wrapping_mul(mult)
                .wrapping_add(slot as u64 * offset + if side == BattleSide::TeamA { 1 } else { 501 });
            let mut built = build_hero_loadout(data, side, slot as u8, spec, unit_seed)?;
            if side == candidate_side {
                if let Some((target, op)) = perturb {
                    let should_apply = match target {
                        PerturbTarget::AllHeroes => true,
                        PerturbTarget::FirstOfClass(cid) => {
                            if !class_hit && spec.class_id == cid {
                                class_hit = true;
                                true
                            } else {
                                false
                            }
                        }
                    };
                    if should_apply {
                        let (base_v, delta_v) = match op {
                            PerturbOp::PctBudget { stat, pct } => {
                                let b = stat.read(&built.unit_init.stats);
                                let d = stat.apply_pct_budget(&mut built.unit_init.stats, pct);
                                (b, d)
                            }
                            PerturbOp::Absolute { stat, delta } => {
                                let b = stat.read(&built.unit_init.stats);
                                let d = stat.apply_absolute_delta(&mut built.unit_init.stats, delta);
                                (b, d)
                            }
                        };
                        baseline_stat_sum += base_v;
                        stat_delta_sum += delta_v;
                        perturbed_units += 1;
                    }
                }
            }
            units.push(built.unit_init);
        }
        Ok(())
    };

    apply_side(BattleSide::TeamA, &cfg.team_a, 0x9E37_79B9_7F4A_7C15, 97)?;
    apply_side(BattleSide::TeamB, &cfg.team_b, 0xBF58_476D_1CE4_E5B9, 131)?;

    let mut init = BattleInitState::new(cfg.battle_id, cfg.context.clone(), cfg.seed, units);
    init.max_turns = cfg.max_turns.max(1);
    let mut engine = BattleEngine::new(init, data)?;
    let mut ctrl_a = ArenaController::new(
        cfg.policy_a.clone(),
        BattleSide::TeamA,
        cfg.seed ^ 0xA5A5_0001,
    );
    let mut ctrl_b = ArenaController::new(
        cfg.policy_b.clone(),
        BattleSide::TeamB,
        cfg.seed ^ 0x5A5A_0002,
    );

    let mut acc = TelemetryAccumulator::new();
    let mut scratch = Vec::with_capacity(64);
    let mut turns = 0u16;
    let mut winner = None;
    let mut turn1_first_hero_side = None;

    for _ in 0..cfg.max_turns.max(1) {
        if engine.is_finished() {
            break;
        }
        for (u, cmd) in ctrl_a.decide_turn(&engine, data) {
            let _ = engine.submit_command(u, cmd);
        }
        for (u, cmd) in ctrl_b.decide_turn(&engine, data) {
            let _ = engine.submit_command(u, cmd);
        }
        let summary = engine.resolve_turn_headless(data, &mut scratch)?;
        turns = summary.turn;
        if turns == 1 && turn1_first_hero_side.is_none() {
            turn1_first_hero_side = extract_first_hero_actor_side(&scratch);
        }
        ctrl_a.observe_turn(summary.turn, &scratch);
        ctrl_b.observe_turn(summary.turn, &scratch);
        acc.observe_events(data, summary.turn, &scratch, Some(&engine));
        if summary.finished {
            winner = summary.winner;
            break;
        }
    }

    let decided_by_turn_cap = winner.is_none() && turns >= cfg.max_turns;
    if winner.is_none() {
        winner = tiebreak_hp(&engine);
    }
    let tel = acc.finalize(
        &engine,
        cfg.battle_id,
        cfg.seed,
        turns,
        winner,
        decided_by_turn_cap,
        None,
    );

    Ok(MatchObs {
        tel,
        turn1_first_hero_side,
        baseline_stat_sum,
        stat_delta_sum,
        perturbed_units,
    })
}

fn extract_first_hero_actor_side(events: &[BattleEvent]) -> Option<BattleSide> {
    for ev in events {
        let actor = match ev {
            BattleEvent::SkillCast { actor, .. }
            | BattleEvent::ArtifactCast { actor, .. }
            | BattleEvent::DamageDealt { actor, .. }
            | BattleEvent::Healed { actor, .. } => Some(*actor),
            _ => None,
        };
        if let Some(u) = actor {
            if u.slot < 5 {
                return Some(u.side);
            }
        }
    }
    None
}

fn average_stat_and_delta(obs: &[MatchObs]) -> (f64, f64) {
    let mut base = 0.0f64;
    let mut delta = 0.0f64;
    let mut cnt = 0usize;
    for o in obs {
        base += o.baseline_stat_sum;
        delta += o.stat_delta_sum;
        cnt += o.perturbed_units;
    }
    if cnt == 0 {
        (0.0, 0.0)
    } else {
        (base / cnt as f64, delta / cnt as f64)
    }
}

fn compare_against_ctrl(
    ctrl: &[MatchObs],
    cand: &[MatchObs],
    boot_seed: u64,
) -> (PairedMetricDelta, PairedMetricDelta) {
    let n = ctrl.len().min(cand.len());
    let mut wr_b = Vec::with_capacity(n);
    let mut wr_c = Vec::with_capacity(n);
    let mut t_b = Vec::with_capacity(n);
    let mut t_c = Vec::with_capacity(n);

    for i in 0..n {
        let cand_on_b = (i % 2) == 1;
        wr_b.push(spec_a_win_indicator(ctrl[i].tel.winner, cand_on_b) * 100.0);
        wr_c.push(spec_a_win_indicator(cand[i].tel.winner, cand_on_b) * 100.0);
        t_b.push(ctrl[i].tel.turns as f64);
        t_c.push(cand[i].tel.turns as f64);
    }

    let wr_b_cl = collapse_mirror_pairs(&wr_b);
    let wr_c_cl = collapse_mirror_pairs(&wr_c);
    let t_b_cl = collapse_mirror_pairs(&t_b);
    let t_c_cl = collapse_mirror_pairs(&t_c);

    let wr_stat = paired_delta_stats("candidate_winrate_pct", &wr_b_cl, &wr_c_cl, boot_seed ^ 0x11);
    let t_stat = paired_delta_stats("avg_turns", &t_b_cl, &t_c_cl, boot_seed ^ 0x22);
    (wr_stat, t_stat)
}

fn scan_speed_ladder(
    data: &GameData,
    configs: &[ArenaMatchConfig],
    ctrl_obs: &[MatchObs],
    target: PerturbTarget,
    deltas: &[i32],
    seed: u64,
) -> Result<Vec<SpeedBreakpointPoint>, ArenaError> {
    let mut sorted = deltas.to_vec();
    sorted.sort_unstable();
    sorted.dedup();

    let mut out: Vec<SpeedBreakpointPoint> = Vec::with_capacity(sorted.len());
    for (idx, &spd_delta) in sorted.iter().enumerate() {
        let cand_obs = if spd_delta == 0 {
            run_batch_perturbed(data, configs, None)?
        } else {
            run_batch_perturbed(
                data,
                configs,
                Some((
                    target,
                    PerturbOp::Absolute {
                        stat: PerturbStat::Spd,
                        delta: spd_delta,
                    },
                )),
            )?
        };

        let (wr_delta, _) = compare_against_ctrl(ctrl_obs, &cand_obs, seed ^ (idx as u64 + 1));
        let lead_hits = cand_obs
            .iter()
            .enumerate()
            .filter(|(i, o)| {
                let cand_side = if (i % 2) == 0 {
                    BattleSide::TeamA
                } else {
                    BattleSide::TeamB
                };
                o.turn1_first_hero_side == Some(cand_side)
            })
            .count();
        let lead_pct = if cand_obs.is_empty() {
            0.0
        } else {
            (lead_hits as f64 / cand_obs.len() as f64) * 100.0
        };
        let avg_turns = cand_obs.iter().map(|o| o.tel.turns as f64).sum::<f64>()
            / cand_obs.len().max(1) as f64;
        let avg_fk = cand_obs.iter().map(|o| first_kill_value(&o.tel)).sum::<f64>()
            / cand_obs.len().max(1) as f64;

        let marginal = out.last().map(|prev| {
            let d_spd = (spd_delta - prev.speed_delta) as f64;
            if d_spd.abs() > 1e-6 {
                round2(((wr_delta.delta_mean - prev.winrate_delta.delta_mean) / d_spd) * 10.0)
            } else {
                0.0
            }
        });

        out.push(SpeedBreakpointPoint {
            speed_delta: spd_delta,
            winrate_delta: wr_delta,
            first_turn_lead_rate_pct: round2(lead_pct),
            avg_turns: round2(avg_turns),
            avg_first_kill_turn: round2(avg_fk),
            marginal_wr_per_10_spd: marginal,
        });
    }
    Ok(out)
}

fn find_steepest_speed_window(curve: &[SpeedBreakpointPoint]) -> (String, f64) {
    let mut best_window = "N/A".to_string();
    let mut best_slope = 0.0f64;
    for pair in curve.windows(2) {
        if let Some(s) = pair[1].marginal_wr_per_10_spd {
            if s > best_slope {
                best_slope = s;
                best_window = format!("{:+} -> {:+} SPD", pair[0].speed_delta, pair[1].speed_delta);
            }
        }
    }
    (best_window, best_slope)
}

fn diagnose_liufeng(
    data: &GameData,
    team_max_slope: f64,
    sealer_max_slope: f64,
    team_curve: &[SpeedBreakpointPoint],
) -> String {
    let liufeng_val = gem_value_per_level(data, GemKind::Liufeng).unwrap_or(15.0);
    let plus15 = team_curve
        .iter()
        .find(|p| p.speed_delta == 15)
        .map(|p| p.winrate_delta.delta_mean);
    let minus15 = team_curve
        .iter()
        .find(|p| p.speed_delta == -15)
        .map(|p| p.winrate_delta.delta_mean);
    let swing_1lv = match (plus15, minus15) {
        (Some(p), Some(m)) => (p - m) * 0.5,
        _ => team_max_slope * (liufeng_val / 10.0),
    };
    if swing_1lv >= 12.0 || team_max_slope >= 10.0 {
        format!(
            "速度偏强告警：1 级流风石 ({:.0} SPD) 平均撬动 ~{:.1}% 胜率（全队峰值 {:.1}%/10SPD，封系峰值 {:.1}%/10SPD），建议评估回调流风石至 11~13/级 或扩大速度乱敏区间",
            liufeng_val, swing_1lv, team_max_slope, sealer_max_slope
        )
    } else if swing_1lv >= 5.0 {
        format!(
            "速度高价值健康区：1 级流风石 ({:.0} SPD) 撬动 ~{:.1}% 胜率（全队峰值 {:.1}%/10SPD，封系峰值 {:.1}%/10SPD），具备清晰一速博弈体感",
            liufeng_val, swing_1lv, team_max_slope, sealer_max_slope
        )
    } else {
        format!(
            "速度收益温和：1 级流风石 ({:.0} SPD) 撬动 ~{:.1}% 胜率（全队峰值 {:.1}%/10SPD），速度未形成过度垄断",
            liufeng_val, swing_1lv, team_max_slope
        )
    }
}

fn scan_potential_curve(
    data: &GameData,
    base_scenario: &ScenarioSpec,
    even_battles: usize,
    seed: u64,
) -> Result<Vec<PotentialTierPoint>, ArenaError> {
    let tiers = [
        GearTierPreset::StarterC,
        GearTierPreset::StandardB,
        GearTierPreset::SafeLv6,
        GearTierPreset::PotentialLv7,
        GearTierPreset::PotentialLv8,
        GearTierPreset::PotentialLv9,
        GearTierPreset::PotentialLv10,
    ];
    let comps = vec![
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    // Control baseline: SafeLv6 vs SafeLv6
    let safe_sc = scenario_with_tier(base_scenario, GearTierPreset::SafeLv6);
    let (safe_cfgs, _) = expand_scenario_matches(&safe_sc, Some(even_battles), Some(seed));
    let safe_ctrl = run_batch_perturbed(data, &safe_cfgs, None)?;

    let mut out = Vec::with_capacity(tiers.len());
    for (idx, &tier) in tiers.iter().enumerate() {
        let mut vs_sc = base_scenario.clone();
        vs_sc.mirror_swap = true;
        vs_sc.team_a = TeamTemplateSpec::CompRotation {
            comps: comps.clone(),
            tier,
        };
        vs_sc.team_b = TeamTemplateSpec::CompRotation {
            comps: comps.clone(),
            tier: GearTierPreset::SafeLv6,
        };
        let (cfgs, _) = expand_scenario_matches(&vs_sc, Some(even_battles), Some(seed));
        let obs = run_batch_perturbed(data, &cfgs, None)?;

        let (wr_delta, _) = compare_against_ctrl(&safe_ctrl, &obs, seed ^ (idx as u64 + 101));
        let avg_turns = obs.iter().map(|o| o.tel.turns as f64).sum::<f64>() / obs.len().max(1) as f64;
        let avg_fk =
            obs.iter().map(|o| first_kill_value(&o.tel)).sum::<f64>() / obs.len().max(1) as f64;
        let blitz = obs.iter().filter(|o| o.tel.turns <= 3).count() as f64
            / obs.len().max(1) as f64
            * 100.0;

        let pot_pct = data
            .gems
            .potential_bonus_pct_by_level
            .iter()
            .find(|p| p.gem_level == tier.gem_level())
            .map(|p| p.extra_main_stat_pct)
            .unwrap_or(0.0);

        let verdict = classify_potential_health(tier, wr_delta.candidate_mean, avg_turns, blitz);

        out.push(PotentialTierPoint {
            candidate_tier: tier,
            tier_label: tier.label().to_string(),
            gem_level: tier.gem_level(),
            potential_bonus_pct: pot_pct,
            winrate_vs_safe6: wr_delta,
            avg_turns: round2(avg_turns),
            avg_first_kill_turn: round2(avg_fk),
            blitz_under_4_turns_pct: round2(blitz),
            health_verdict: verdict,
        });
    }
    Ok(out)
}

fn classify_potential_health(
    tier: GearTierPreset,
    wr_pct: f64,
    avg_turns: f64,
    blitz_pct: f64,
) -> String {
    match tier {
        GearTierPreset::StarterC | GearTierPreset::StandardB => {
            if wr_pct < 35.0 {
                "低档自然劣势（养成阶梯有效）".into()
            } else {
                "低档差距偏小".into()
            }
        }
        GearTierPreset::SafeLv6 => "镜像基线 (50%)".into(),
        _ => {
            if blitz_pct >= 25.0 || avg_turns < 3.5 {
                "秒杀红线告警（回合过短、无博弈空间）".into()
            } else if wr_pct >= 92.0 && avg_turns < 5.5 {
                "重度压制（建议适当收敛潜能加成或提高防御收益）".into()
            } else if wr_pct >= 62.0 {
                "健康付费/销毁体感优势（保留多回合博弈）".into()
            } else {
                "优势偏弱（潜能投入回报不足）".into()
            }
        }
    }
}

fn build_class_equiv_weights(cid: ClassId, cells: &[ClassStatCell]) -> ClassEquivWeights {
    // Use Speed as canonical anchor; fallback to highest positive elasticity stat if needed
    let spd_cell = cells.iter().find(|c| c.stat == PerturbStat::Spd);
    let anchor = spd_cell
        .filter(|c| c.delta_wr_per_1_point > 0.005)
        .or_else(|| {
            cells
                .iter()
                .max_by(|a, b| a.delta_wr_per_1_point.total_cmp(&b.delta_wr_per_1_point))
        })
        .expect("non-empty class cells");

    let mut pos_affixes: Vec<f64> = cells
        .iter()
        .map(|c| c.delta_wr_per_1_affix)
        .filter(|&v| v > 0.05)
        .collect();
    pos_affixes.sort_by(f64::total_cmp);
    let median_affix = if pos_affixes.is_empty() {
        1.0
    } else {
        pos_affixes[pos_affixes.len() / 2]
    };

    let mut equivalents: Vec<StatEquivItem> = cells
        .iter()
        .map(|c| {
            let pts_per_anchor = if anchor.delta_wr_per_1_point > 1e-5
                && c.delta_wr_per_1_point > 1e-5
            {
                Some(round2(anchor.delta_wr_per_1_point / c.delta_wr_per_1_point))
            } else {
                None
            };
            let ratio = if median_affix > 1e-6 {
                c.delta_wr_per_1_affix / median_affix
            } else {
                0.0
            };
            let tag = if ratio >= 1.8 {
                "超模必追词条"
            } else if ratio >= 0.65 {
                "核心等价词条"
            } else if ratio > 0.20 {
                "偏弱次选词条"
            } else {
                "边缘/无效词条"
            }
            .to_string();

            StatEquivItem {
                stat_key: c.stat_key.clone(),
                stat_name: c.stat_name.clone(),
                points_per_1_anchor: pts_per_anchor,
                delta_wr_per_1_affix: c.delta_wr_per_1_affix,
                affix_value_ratio: round2(ratio),
                affix_tag: tag,
            }
        })
        .collect();

    equivalents.sort_by(|a, b| {
        b.delta_wr_per_1_affix
            .total_cmp(&a.delta_wr_per_1_affix)
            .then_with(|| a.stat_key.cmp(&b.stat_key))
    });

    ClassEquivWeights {
        class_id: cid,
        class_name: class_cn_name(cid).to_string(),
        anchor_stat_key: anchor.stat_key.clone(),
        anchor_delta_wr_per_point: anchor.delta_wr_per_1_point,
        equivalents,
    }
}

fn weighted_headline_elasticity(points: &[StatCurvePoint]) -> f64 {
    if points.is_empty() {
        return 0.0;
    }
    let mut num = 0.0;
    let mut den = 0.0;
    for p in points {
        let w = p.budget_pct.abs().max(0.1);
        num += p.delta_wr_per_1pct * w;
        den += w;
    }
    num / den
}

fn estimate_wr_per_point(points: &[StatCurvePoint]) -> f64 {
    // Prefer the highest-signal perturbation point (largest budget_pct) for point-slope stability
    let best = points
        .iter()
        .max_by(|a, b| a.budget_pct.total_cmp(&b.budget_pct));
    match best {
        Some(p) if p.avg_stat_delta.abs() > 1e-6 => p.winrate_delta.delta_mean / p.avg_stat_delta,
        _ => 0.0,
    }
}

fn compute_diminishing_ratio(points: &[StatCurvePoint]) -> f64 {
    if points.len() < 2 {
        return 1.0;
    }
    let first = points[0].delta_wr_per_1pct;
    let last = points[points.len() - 1].delta_wr_per_1pct;
    if first.abs() < 0.15 {
        1.0
    } else {
        (last / first).clamp(-5.0, 5.0)
    }
}

fn classify_elasticity(headline: f64, dim_ratio: f64) -> String {
    if headline >= 2.5 {
        if dim_ratio > 1.3 {
            "超强势核心项（存在正向阈值阶跃）".into()
        } else {
            "超强势核心属性（高杠杆优先级）".into()
        }
    } else if headline >= 0.8 {
        if dim_ratio < 0.7 {
            "有效主力属性（高预算段收益递减）".into()
        } else {
            "稳定主力属性（收益线性健康）".into()
        }
    } else if headline >= 0.2 {
        "温和辅助属性".into()
    } else {
        "低敏/边际溢价不足（建议评估增强或重做词条）".into()
    }
}

fn gem_value_per_level(data: &GameData, kind: GemKind) -> Option<f64> {
    data.gems
        .gems
        .iter()
        .find(|g| g.kind == kind)
        .map(|g| g.value_per_level as f64)
}

fn affix_midpoint(data: &GameData, affix_id: &str, grade: Grade) -> f64 {
    let Some(af) = data.equipment.affix_pool.iter().find(|a| a.id == affix_id) else {
        return 1.0;
    };
    let r = af.ranges.for_grade(grade);
    0.5 * (r.min as f64 + r.max as f64)
}

fn class_cn_name(cid: ClassId) -> &'static str {
    match cid {
        ClassId::Tianjian => "天剑阁 (物理爆发)",
        ClassId::Xuanlei => "玄雷宗 (法系群攻)",
        ClassId::Lingxu => "凌虚殿 (高速封印)",
        ClassId::Jishi => "济世堂 (治疗保命)",
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}
