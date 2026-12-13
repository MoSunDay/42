//! Strong-Model + Exploiter Driven Equipment Balance Regression CI Closed Loop (`neural_ci.rs`).
//!
//! Closes the ultimate XianArena flywheel (TODO #28):
//! - Evaluates any candidate `BalancePatch` simultaneously from **three perspectives**:
//!   1. `rule`: Ordinary Player Perspective (Calibrated UtilityAI)
//!   2. `model`: Top Optimal-Play Perspective (PSRO Champion Neural Model with live patched `SemanticCatalog`)
//!   3. `exploiter`: Adversarial Exploiter Perspective (PSRO / Fast-Adapted Exploiter hunting broken combos)
//! - Detects "low-rank weak, high-rank broken" (`低段弱/高段超模`) mechanic skew between Rule AI and
//!   Strong Model, measures Patched-vs-Baseline power inflation, checks turn-pace collapse & redlines,
//!   and optionally triggers lightweight Fast Adaptation (`ml/combat_model/fast_adapt_patch.py`) on major patches.
//! - Emits CI PASS/FAIL gate verdict + JSON / Chinese Markdown / self-contained offline SVG HTML report.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use game_ai::{
    BattlePolicy, CombatProfile, DecisionBudget, PartialBattleView, StrategyConfig,
    UtilityBattlePolicy,
};
use game_core::battle::{BattleEngine, BattleInitState, BattlePhase};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide};

use crate::balance::patch::{apply_balance_patch, BalancePatch, PatchedGameData};
use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::ml::{NeuralCombatPolicy, NeuralPolicyMode, SemanticCatalog, XamodelRuntime};
use crate::search::evaluate_leaf_value;

/// Selectable evaluation engines for `--policy-suite rule,model,exploiter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicySuiteMember {
    Rule,
    Model,
    Exploiter,
}

impl PolicySuiteMember {
    pub fn parse_list(csv: &str) -> Vec<Self> {
        let mut out = Vec::new();
        for tok in csv.split(',') {
            match tok.trim().to_ascii_lowercase().as_str() {
                "rule" | "utility" => {
                    if !out.contains(&Self::Rule) {
                        out.push(Self::Rule);
                    }
                }
                "model" | "champion" | "neural" => {
                    if !out.contains(&Self::Model) {
                        out.push(Self::Model);
                    }
                }
                "exploiter" | "league"
                    if !out.contains(&Self::Exploiter) => {
                        out.push(Self::Exploiter);
                    }
                _ => {}
            }
        }
        if out.is_empty() {
            vec![Self::Rule, Self::Model, Self::Exploiter]
        } else {
            out
        }
    }
}

/// Deterministic CI release redlines for numerical patches.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BalanceCiGateThresholds {
    pub min_class_wr_pct: f64,
    pub max_class_wr_pct: f64,
    pub max_class_spread_pct: f64,
    pub max_rule_vs_model_skew_pct: f64,
    pub max_exploiter_wr_pct: f64,
    pub max_power_inflation_ab_wr_pct: f64,
    pub min_avg_turns: f64,
}

impl Default for BalanceCiGateThresholds {
    fn default() -> Self {
        Self {
            min_class_wr_pct: 32.0,
            max_class_wr_pct: 68.0,
            max_class_spread_pct: 32.0,
            max_rule_vs_model_skew_pct: 36.0,
            max_exploiter_wr_pct: 68.0,
            max_power_inflation_ab_wr_pct: 68.0,
            min_avg_turns: 4.5,
        }
    }
}

/// Configuration for `run_balance_regression_ci`.
#[derive(Debug, Clone)]
pub struct BalanceCiConfig {
    pub champion_model_path: PathBuf,
    pub exploiter_model_path: PathBuf,
    pub policy_suite: Vec<PolicySuiteMember>,
    pub gear_tier: GearTierPreset,
    pub battles_per_pair: usize,
    pub ab_battles: usize,
    pub enable_fast_adapt: bool,
    pub major_patch_l1_threshold: f32,
    pub fast_adapt_steps: usize,
    pub thresholds: BalanceCiGateThresholds,
    pub seed: u64,
    pub out_dir: PathBuf,
}

impl Default for BalanceCiConfig {
    fn default() -> Self {
        Self {
            champion_model_path: PathBuf::from("data/models/league_psro_v1/main_agent_fp32.xamodel"),
            exploiter_model_path: PathBuf::from(
                "data/models/league_psro_v1/main_exploiter_fp32.xamodel",
            ),
            policy_suite: vec![
                PolicySuiteMember::Rule,
                PolicySuiteMember::Model,
                PolicySuiteMember::Exploiter,
            ],
            gear_tier: GearTierPreset::PotentialLv8,
            battles_per_pair: 8,
            ab_battles: 24,
            enable_fast_adapt: false,
            major_patch_l1_threshold: 0.25,
            fast_adapt_steps: 12,
            thresholds: BalanceCiGateThresholds::default(),
            seed: 2026_2801,
            out_dir: PathBuf::from("data/balance_ci/latest"),
        }
    }
}

/// Per-class-composition balance snapshot comparing Rule AI vs Strong Model vs Exploiter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassDualPerspectiveRow {
    pub comp_id: String,
    pub comp_label_zh: String,
    pub base_rule_wr_pct: f64,
    pub patched_rule_wr_pct: f64,
    pub base_model_wr_pct: f64,
    pub patched_model_wr_pct: f64,
    /// `patched_model_wr - patched_rule_wr` (large positive = low-rank weak / high-rank broken!)
    pub skill_ceiling_skew_pct: f64,
    pub exploiter_wr_vs_champion_pct: f64,
    pub skew_alert_zh: Option<String>,
}

/// Patched-vs-Baseline direct A/B power inflation & pace audit under Rule and Model engines.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DualEngineAbAudit {
    pub rule_patched_vs_base_wr_pct: f64,
    pub model_patched_vs_base_wr_pct: f64,
    pub base_avg_turns_rule: f64,
    pub patched_avg_turns_rule: f64,
    pub base_avg_turns_model: f64,
    pub patched_avg_turns_model: f64,
    pub base_class_spread_rule_pct: f64,
    pub patched_class_spread_rule_pct: f64,
    pub base_class_spread_model_pct: f64,
    pub patched_class_spread_model_pct: f64,
}

/// Fast-adaptation fine-tuning proof emitted when a major patch triggers rapid adaptation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastAdaptProof {
    pub triggered: bool,
    pub reason_zh: String,
    pub adaptation_steps: usize,
    pub elapsed_sec: f64,
    pub catalog_l1_delta: f64,
    pub modified_semantic_tokens: usize,
    pub zero_shot_skill_top1_pct: f64,
    pub adapted_skill_top1_pct: f64,
    pub zero_shot_skill_ce: f64,
    pub adapted_skill_ce: f64,
    pub policy_kl_adaptation_shift_nats: f64,
    pub adapted_exploiter_wr_vs_champion_pct: Option<f64>,
}

/// Individual CI pass/fail gate item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CiGateCheck {
    pub gate_id: String,
    pub label_zh: String,
    pub passed: bool,
    pub observed: String,
    pub threshold: String,
    pub detail_zh: String,
}

/// Complete TODO #28 Strong-Model + Exploiter Balance Regression CI Report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceCiReport {
    pub patch_id: String,
    pub patch_name: String,
    pub patch_description: String,
    pub changes_applied: Vec<String>,
    pub game_data_redlines_passed: bool,
    pub game_data_redline_warnings: Vec<String>,
    pub policy_suite: Vec<PolicySuiteMember>,
    pub semantic_catalog_l1_delta: f32,
    pub modified_semantic_tokens: usize,
    pub elapsed_secs: f64,
    pub ab_audit: DualEngineAbAudit,
    pub class_rows: Vec<ClassDualPerspectiveRow>,
    pub exploiter_max_wr_pct: f64,
    pub exploiter_most_vulnerable_comp: String,
    pub fast_adapt: Option<FastAdaptProof>,
    pub gate_checks: Vec<CiGateCheck>,
    pub ci_passed: bool,
    pub verdict_summary_zh: String,
}

/// Paths written by `BalanceCiReport::write_bundle`.
#[derive(Debug, Clone)]
pub struct BalanceCiBundlePaths {
    pub json_path: PathBuf,
    pub md_path: PathBuf,
    pub html_path: PathBuf,
}

/// Run the full Strong-Model + Exploiter + Rule-AI Balance Regression CI Gate on a `BalancePatch`.
pub fn run_balance_regression_ci(
    base_data: &GameData,
    patch: &BalancePatch,
    cfg: &BalanceCiConfig,
) -> Result<BalanceCiReport, String> {
    let t0 = Instant::now();
    fs::create_dir_all(&cfg.out_dir).map_err(|e| format!("mkdir out_dir: {e}"))?;

    let patched: PatchedGameData =
        apply_balance_patch(base_data, patch, false).map_err(|e| format!("apply patch: {e}"))?;

    // 1. Measure live cross-patch SemanticCatalog drift (detects major skill/artifact/item shifts)
    let base_cat = SemanticCatalog::compile(base_data);
    let patch_cat = SemanticCatalog::compile(&patched.data);
    let base_flat = base_cat.feature_matrix_flat();
    let patch_flat = patch_cat.feature_matrix_flat();
    let mut cat_l1 = 0.0f32;
    let mut mod_tokens = 0usize;
    let sem_dim = crate::ml::SEMANTIC_DIM;
    for ci in 0..base_cat.len().min(patch_cat.len()) {
        let mut tdiff = 0.0f32;
        for d in 0..sem_dim {
            tdiff += (patch_flat[ci * sem_dim + d] - base_flat[ci * sem_dim + d]).abs();
        }
        cat_l1 += tdiff;
        if tdiff > 1e-5 {
            mod_tokens += 1;
        }
    }

    // 2. Load PSRO Champion & Exploiter models once (re-compiling live `SemanticCatalog` for patched data!)
    let want_rule = cfg.policy_suite.contains(&PolicySuiteMember::Rule);
    let want_model = cfg.policy_suite.contains(&PolicySuiteMember::Model);
    let want_exploiter = cfg.policy_suite.contains(&PolicySuiteMember::Exploiter);

    let champ_rt = if want_model || want_exploiter {
        Some(Arc::new(XamodelRuntime::load(&cfg.champion_model_path)?))
    } else {
        None
    };
    let mut exp_rt = if want_exploiter {
        Some(Arc::new(XamodelRuntime::load(&cfg.exploiter_model_path)?))
    } else {
        None
    };

    // 3. Optional Fast Adaptation Fine-Tuning on major patches (`fast_adapt_patch.py`)
    let mut fast_adapt_proof: Option<FastAdaptProof> = None;
    let should_adapt = cfg.enable_fast_adapt
        || (want_exploiter && cat_l1 >= cfg.major_patch_l1_threshold && cfg.fast_adapt_steps > 0);
    if should_adapt && want_exploiter {
        if let Some(proof) = try_run_fast_adapt_hook(
            &cfg.exploiter_model_path,
            &base_flat,
            &patch_flat,
            &cfg.out_dir,
            cfg.fast_adapt_steps,
            cfg.seed ^ 0x28FA,
            cat_l1,
            mod_tokens,
        ) {
            // If fast adaptation produced a fresh adapted Exploiter, load it for adversarial audit!
            let adapted_path = cfg.out_dir.join("fast_adapt/adapted_exploiter.xamodel");
            if adapted_path.exists() {
                if let Ok(rt) = XamodelRuntime::load(&adapted_path) {
                    exp_rt = Some(Arc::new(rt));
                }
            }
            fast_adapt_proof = Some(proof);
        }
    }

    // 4. Evaluate 4-class Round-Robin Winrates under BOTH Baseline & Patched `GameData`
    let comps = [
        (TeamCompPreset::FlexLingxu, "flex_lingxu", "双灵虚控场阵"),
        (TeamCompPreset::FlexTianjian, "flex_tianjian", "双天剑点杀阵"),
        (TeamCompPreset::FlexXuanlei, "flex_xuanlei", "双玄雷法爆阵"),
        (TeamCompPreset::FlexJishi, "flex_jishi", "双济世铁桶阵"),
    ];

    let (base_rule_wrs, base_rule_turns) = if want_rule {
        eval_comp_round_robin_rule(
            base_data,
            &comps,
            cfg.gear_tier,
            cfg.battles_per_pair,
            cfg.seed ^ 0x1001,
        )
    } else {
        ([50.0; 4], 12.0)
    };
    let (patch_rule_wrs, patch_rule_turns) = if want_rule {
        eval_comp_round_robin_rule(
            &patched.data,
            &comps,
            cfg.gear_tier,
            cfg.battles_per_pair,
            cfg.seed ^ 0x1001,
        )
    } else {
        ([50.0; 4], 12.0)
    };

    let (base_model_wrs, base_model_turns) = if let Some(ref rt) = champ_rt {
        if want_model {
            eval_comp_round_robin_neural(
                base_data,
                Arc::clone(rt),
                &comps,
                cfg.gear_tier,
                cfg.battles_per_pair,
                cfg.seed ^ 0x2002,
            )
        } else {
            ([50.0; 4], 12.0)
        }
    } else {
        ([50.0; 4], 12.0)
    };
    let (patch_model_wrs, patch_model_turns) = if let Some(ref rt) = champ_rt {
        if want_model {
            eval_comp_round_robin_neural(
                &patched.data,
                Arc::clone(rt),
                &comps,
                cfg.gear_tier,
                cfg.battles_per_pair,
                cfg.seed ^ 0x2002,
            )
        } else {
            ([50.0; 4], 12.0)
        }
    } else {
        ([50.0; 4], 12.0)
    };

    // 5. Direct Patched-vs-Baseline Power Inflation A/B (TeamA uses Patched stats, TeamB uses Baseline!)
    let rule_ab_wr = if want_rule {
        eval_patched_vs_base_ab(
            base_data,
            &patched.data,
            None,
            cfg.gear_tier,
            cfg.ab_battles,
            cfg.seed ^ 0x3003,
        )
    } else {
        50.0
    };
    let model_ab_wr = if let Some(ref rt) = champ_rt {
        if want_model {
            eval_patched_vs_base_ab(
                base_data,
                &patched.data,
                Some(Arc::clone(rt)),
                cfg.gear_tier,
                cfg.ab_battles,
                cfg.seed ^ 0x3003,
            )
        } else {
            50.0
        }
    } else {
        50.0
    };

    // 6. Adversarial Exploiter Probe against PSRO Champion under Patched `GameData`
    let exploiter_wrs = if let (Some(ref c_rt), Some(ref e_rt)) = (&champ_rt, &exp_rt) {
        if want_exploiter {
            eval_exploiter_vs_champion_by_comp(
                &patched.data,
                Arc::clone(e_rt),
                Arc::clone(c_rt),
                &comps,
                cfg.gear_tier,
                cfg.battles_per_pair.max(4),
                cfg.seed ^ 0x4004,
            )
        } else {
            [50.0; 4]
        }
    } else {
        [50.0; 4]
    };

    if let Some(ref mut fp) = fast_adapt_proof {
        let mean_exp = exploiter_wrs.iter().sum::<f64>() / 4.0;
        fp.adapted_exploiter_wr_vs_champion_pct = Some((mean_exp * 10.0).round() / 10.0);
    }

    // 7. Build Dual-Perspective Class Rows & Detect Skill-Ceiling Skew (`低段弱/高段超模`)
    let mut class_rows = Vec::with_capacity(4);
    let mut max_skew = 0.0f64;
    let mut max_exp_wr = 0.0f64;
    let mut worst_exp_comp = String::from("none");

    for i in 0..4 {
        let skew = patch_model_wrs[i] - patch_rule_wrs[i];
        if skew.abs() > max_skew {
            max_skew = skew.abs();
        }
        if exploiter_wrs[i] > max_exp_wr {
            max_exp_wr = exploiter_wrs[i];
            worst_exp_comp = comps[i].2.to_string();
        }
        let skew_alert_zh = if skew >= 10.0 {
            Some(format!(
                "【低段弱/高段超模预警】{} 在强模型最优解视角下胜率高出规则 AI {:+.1}%，顶级玩家存在超模风险！",
                comps[i].2, skew
            ))
        } else if skew <= -10.0 {
            Some(format!(
                "【新手虚高/高段偏弱】{} 在规则 AI 胜率偏高，但被强模型反制低 {:+.1}%。",
                comps[i].2, skew
            ))
        } else {
            None
        };
        class_rows.push(ClassDualPerspectiveRow {
            comp_id: comps[i].1.to_string(),
            comp_label_zh: comps[i].2.to_string(),
            base_rule_wr_pct: round1(base_rule_wrs[i]),
            patched_rule_wr_pct: round1(patch_rule_wrs[i]),
            base_model_wr_pct: round1(base_model_wrs[i]),
            patched_model_wr_pct: round1(patch_model_wrs[i]),
            skill_ceiling_skew_pct: round1(skew),
            exploiter_wr_vs_champion_pct: round1(exploiter_wrs[i]),
            skew_alert_zh,
        });
    }

    let spread_of = |wrs: &[f64; 4]| -> f64 {
        let mn = wrs.iter().copied().fold(f64::INFINITY, f64::min);
        let mx = wrs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        mx - mn
    };

    let ab_audit = DualEngineAbAudit {
        rule_patched_vs_base_wr_pct: round1(rule_ab_wr),
        model_patched_vs_base_wr_pct: round1(model_ab_wr),
        base_avg_turns_rule: round2(base_rule_turns),
        patched_avg_turns_rule: round2(patch_rule_turns),
        base_avg_turns_model: round2(base_model_turns),
        patched_avg_turns_model: round2(patch_model_turns),
        base_class_spread_rule_pct: round1(spread_of(&base_rule_wrs)),
        patched_class_spread_rule_pct: round1(spread_of(&patch_rule_wrs)),
        base_class_spread_model_pct: round1(spread_of(&base_model_wrs)),
        patched_class_spread_model_pct: round1(spread_of(&patch_model_wrs)),
    };

    // 8. Evaluate Strict CI Release Gate Checks
    let th = cfg.thresholds;
    let model_min_wr = patch_model_wrs
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let model_max_wr = patch_model_wrs
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let model_spread = ab_audit.patched_class_spread_model_pct;
    let rule_spread_ok =
        ab_audit.patched_class_spread_rule_pct <= ab_audit.base_class_spread_rule_pct + 2.0;
    let max_ab_inflation = ab_audit
        .rule_patched_vs_base_wr_pct
        .max(ab_audit.model_patched_vs_base_wr_pct);
    let min_turns = ab_audit
        .patched_avg_turns_rule
        .min(ab_audit.patched_avg_turns_model);

    let base_max_skew = (0..4)
        .map(|i| (base_model_wrs[i] - base_rule_wrs[i]).abs())
        .fold(0.0f64, f64::max);
    let max_high_elo_skew = class_rows
        .iter()
        .map(|r| r.skill_ceiling_skew_pct.max(0.0))
        .fold(0.0f64, f64::max);
    let skew_worsening = max_skew - base_max_skew;
    let skew_passed =
        max_high_elo_skew <= th.max_rule_vs_model_skew_pct && skew_worsening <= 15.0;
    let gate_checks = vec![
        CiGateCheck {
            gate_id: "game_data_redlines".into(),
            label_zh: "数值硬红线校验 (validate_game_data)".into(),
            passed: patched.redlines_passed,
            observed: if patched.redlines_passed {
                "0 违规".into()
            } else {
                format!("{} 项红线警告", patched.redline_warnings.len())
            },
            threshold: "0 违规".into(),
            detail_zh: if patched.redlines_passed {
                "装备/宝石/潜能/召唤兽/法器全部满足基础数值红线。".into()
            } else {
                patched.redline_warnings.join("；")
            },
        },
        CiGateCheck {
            gate_id: "dual_engine_power_inflation".into(),
            label_zh: "双引擎数值膨胀红线 (补丁 vs 原版 A/B)".into(),
            passed: max_ab_inflation <= th.max_power_inflation_ab_wr_pct,
            observed: format!(
                "规则 {:.1}% / 强模型 {:.1}%",
                ab_audit.rule_patched_vs_base_wr_pct, ab_audit.model_patched_vs_base_wr_pct
            ),
            threshold: format!("<= {:.1}%", th.max_power_inflation_ab_wr_pct),
            detail_zh: if max_ab_inflation <= th.max_power_inflation_ab_wr_pct {
                "补丁整体强度处于可控温和调优区间，无数值膨胀。".into()
            } else {
                format!(
                    "补丁导致整体战力显著膨胀（最高 {:.1}% 碾压原版），需回回调优幅度！",
                    max_ab_inflation
                )
            },
        },
        CiGateCheck {
            gate_id: "class_balance_envelope".into(),
            label_zh: "四职业胜率健康包络与双视角极差".into(),
            passed: model_min_wr >= th.min_class_wr_pct
                && model_max_wr <= th.max_class_wr_pct
                && model_spread <= th.max_class_spread_pct
                && rule_spread_ok,
            observed: format!(
                "强模型 [{:.1}%, {:.1}%] 极差 {:.1}% | 规则极差 {:.1}%->{:.1}%",
                model_min_wr,
                model_max_wr,
                model_spread,
                ab_audit.base_class_spread_rule_pct,
                ab_audit.patched_class_spread_rule_pct
            ),
            threshold: format!(
                "强模型 [{:.0}%, {:.0}%] 极差<={:.0}% 且规则极差不恶化",
                th.min_class_wr_pct, th.max_class_wr_pct, th.max_class_spread_pct
            ),
            detail_zh: if model_spread <= th.max_class_spread_pct
                && model_min_wr >= th.min_class_wr_pct
                && model_max_wr <= th.max_class_wr_pct
                && rule_spread_ok
            {
                "强模型顶级最优解下四职业胜率分布均衡，且规则 AI 视角极差保持稳定或收敛。".into()
            } else {
                "检测到强模型下职业超模/垫底或规则视角极差恶化，请调整对应职业技能/装备主属性！".into()
            },
        },
        CiGateCheck {
            gate_id: "skill_ceiling_skew".into(),
            label_zh: "低段弱/高段超模偏移门禁 (Model - Rule)".into(),
            passed: skew_passed,
            observed: format!(
                "高段正向超模 +{:.1}% (总偏移增量 {:+.1}%)",
                max_high_elo_skew, skew_worsening
            ),
            threshold: format!("高段正向 <= +{:.1}% 且增量 <= +15.0%", th.max_rule_vs_model_skew_pct),
            detail_zh: if skew_passed {
                "普通玩家视角与顶级最优解视角未引入新的高段位机制超模分歧。".into()
            } else {
                "补丁导致强模型高段位正向超模或加剧高低段胜率撕裂，禁止合入！".into()
            },
        },
        CiGateCheck {
            gate_id: "exploiter_robustness".into(),
            label_zh: "Exploiter 破坏性套路防线".into(),
            passed: max_exp_wr <= th.max_exploiter_wr_pct,
            observed: format!("{:.1}% (最脆弱阵容: {})", max_exp_wr, worst_exp_comp),
            threshold: format!("<= {:.1}%", th.max_exploiter_wr_pct),
            detail_zh: if max_exp_wr <= th.max_exploiter_wr_pct {
                "Exploiter 未在新补丁下发现可碾压主力模型的破坏性套路。".into()
            } else {
                format!(
                    "Exploiter 在「{}」下针对主力模型取得 {:.1}% 胜率，疑似存在新版本破坏性套路！",
                    worst_exp_comp, max_exp_wr
                )
            },
        },
        CiGateCheck {
            gate_id: "turn_pace_health".into(),
            label_zh: "战斗回合节奏健康门禁 (防秒杀崩盘)".into(),
            passed: min_turns >= th.min_avg_turns,
            observed: format!(
                "规则 {:.2} 回合 / 强模型 {:.2} 回合",
                ab_audit.patched_avg_turns_rule, ab_audit.patched_avg_turns_model
            ),
            threshold: format!(">= {:.1} 回合", th.min_avg_turns),
            detail_zh: if min_turns >= th.min_avg_turns {
                "10v10 战斗保留充裕的多回合博弈空间。".into()
            } else {
                "补丁导致爆发过快、回合数骤降，严重破坏策略纵深！".into()
            },
        },
    ];

    let ci_passed = gate_checks.iter().all(|g| g.passed);
    let failed_labels: Vec<&str> = gate_checks
        .iter()
        .filter(|g| !g.passed)
        .map(|g| g.label_zh.as_str())
        .collect();
    let verdict_summary_zh = if ci_passed {
        format!(
            "CI 放行 (PASS)：补丁「{}」顺利通过全部 {} 项强模型 + Exploiter + 规则 AI 平衡门禁（补丁 vs 原版 A/B 规则 {:.1}% / 强模型 {:.1}%，最大高段偏移 {:.1}%，Exploiter 峰值 {:.1}%），推荐进入灰度发布。",
            patched.patch_name,
            gate_checks.len(),
            ab_audit.rule_patched_vs_base_wr_pct,
            ab_audit.model_patched_vs_base_wr_pct,
            max_skew,
            max_exp_wr
        )
    } else {
        format!(
            "CI 拦截 (FAIL)：补丁「{}」触发 {} 项平衡红线（{}），禁止直接合入生产数值表！",
            patched.patch_name,
            failed_labels.len(),
            failed_labels.join("、")
        )
    };

    let report = BalanceCiReport {
        patch_id: patched.patch_id,
        patch_name: patched.patch_name,
        patch_description: patch.description.clone(),
        changes_applied: patched.changes_applied,
        game_data_redlines_passed: patched.redlines_passed,
        game_data_redline_warnings: patched.redline_warnings,
        policy_suite: cfg.policy_suite.clone(),
        semantic_catalog_l1_delta: (cat_l1 * 1000.0).round() / 1000.0,
        modified_semantic_tokens: mod_tokens,
        elapsed_secs: round2(t0.elapsed().as_secs_f64()),
        ab_audit,
        class_rows,
        exploiter_max_wr_pct: round1(max_exp_wr),
        exploiter_most_vulnerable_comp: worst_exp_comp,
        fast_adapt: fast_adapt_proof,
        gate_checks,
        ci_passed,
        verdict_summary_zh,
    };

    let _ = report.write_bundle(&cfg.out_dir)?;
    Ok(report)
}

impl BalanceCiReport {
    pub fn write_bundle(&self, out_dir: &Path) -> Result<BalanceCiBundlePaths, String> {
        fs::create_dir_all(out_dir).map_err(|e| format!("mkdir: {e}"))?;
        let json_path = out_dir.join("balance_ci_report.json");
        let md_path = out_dir.join("balance_ci_report.md");
        let html_path = out_dir.join("balance_ci_report.html");
        fs::write(
            &json_path,
            serde_json::to_string_pretty(self).map_err(|e| format!("json: {e}"))?,
        )
        .map_err(|e| format!("write json: {e}"))?;
        fs::write(&md_path, self.render_markdown()).map_err(|e| format!("write md: {e}"))?;
        fs::write(&html_path, self.render_html()).map_err(|e| format!("write html: {e}"))?;
        Ok(BalanceCiBundlePaths {
            json_path,
            md_path,
            html_path,
        })
    }

    pub fn render_markdown(&self) -> String {
        let mut md = format!(
            "# 仙盟斩道 · 强模型 + Exploiter 装备数值平衡回归 CI 报告\n\n\
             - **候选补丁**: `{}` — **{}**\n\
             - **CI 门禁结论**: **{}** | **耗时**: `{:.2}s` | **语义目录 L1 偏移**: `{:.3}`（影响 `{}` 个机制向量）\n\
             - **总评**: {}\n\n\
             ## 一、六维发布门禁审计\n\n\
             | 门禁项 | 结果 | 实测值 | 红线标准 | 说明 |\n\
             | :--- | :---: | :---: | :---: | :--- |\n",
            self.patch_id,
            self.patch_name,
            if self.ci_passed { "PASS (准予发布)" } else { "FAIL (拦截阻断)" },
            self.elapsed_secs,
            self.semantic_catalog_l1_delta,
            self.modified_semantic_tokens,
            self.verdict_summary_zh
        );
        for g in &self.gate_checks {
            md.push_str(&format!(
                "| {} | **{}** | `{}` | `{}` | {} |\n",
                g.label_zh,
                if g.passed { "PASS" } else { "FAIL" },
                g.observed,
                g.threshold,
                g.detail_zh
            ));
        }

        md.push_str(
            "\n## 二、双引擎三视角（规则 AI vs 强模型 vs Exploiter）四职业平衡对照\n\n\
             | 阵容体系 | 原版(规则) | 补丁(规则) | 原版(强模型) | 补丁(强模型) | 高段偏移 (Model-Rule) | Exploiter vs 主力 |\n\
             | :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n",
        );
        for r in &self.class_rows {
            md.push_str(&format!(
                "| {} | {:.1}% | **{:.1}%** | {:.1}% | **{:.1}%** | `{:+.1}%` | **{:.1}%** |\n",
                r.comp_label_zh,
                r.base_rule_wr_pct,
                r.patched_rule_wr_pct,
                r.base_model_wr_pct,
                r.patched_model_wr_pct,
                r.skill_ceiling_skew_pct,
                r.exploiter_wr_vs_champion_pct
            ));
        }

        let ab = &self.ab_audit;
        md.push_str(&format!(
            "\n## 三、补丁 vs 原版 A/B 战力膨胀与回合节奏对比\n\n\
             - **普通玩家视角（规则 AI）**：补丁队 vs 原版队胜率 **`{:.1}%`** | 回合均长 `{:.2} -> {:.2}` | 四职业极差 `{:.1}% -> {:.1}%`\n\
             - **顶级最优解视角（强模型）**：补丁队 vs 原版队胜率 **`{:.1}%`** | 回合均长 `{:.2} -> {:.2}` | 四职业极差 `{:.1}% -> {:.1}%`\n",
            ab.rule_patched_vs_base_wr_pct,
            ab.base_avg_turns_rule,
            ab.patched_avg_turns_rule,
            ab.base_class_spread_rule_pct,
            ab.patched_class_spread_rule_pct,
            ab.model_patched_vs_base_wr_pct,
            ab.base_avg_turns_model,
            ab.patched_avg_turns_model,
            ab.base_class_spread_model_pct,
            ab.patched_class_spread_model_pct
        ));

        if let Some(ref fa) = self.fast_adapt {
            md.push_str(&format!(
                "\n## 四、大补丁快速微调适应度证明 (Fast Adaptation)\n\n\
                 - **触发原因**: {}（`{} steps`，耗时 `{:.2}s`）\n\
                 - **适应前后表现**: 零样本技能 Top-1 `{:.2}%` (CE `{:.4}`) → 快适后 **`{:.2}%`** (CE **`{:.4}`**) | 策略 KL 偏移 `{:.5} nats`\n",
                fa.reason_zh,
                fa.adaptation_steps,
                fa.elapsed_sec,
                fa.zero_shot_skill_top1_pct,
                fa.zero_shot_skill_ce,
                fa.adapted_skill_top1_pct,
                fa.adapted_skill_ce,
                fa.policy_kl_adaptation_shift_nats
            ));
        }

        if !self.changes_applied.is_empty() {
            md.push_str("\n## 五、生效数值改动明细\n\n");
            for c in &self.changes_applied {
                md.push_str(&format!("- `{c}`\n"));
            }
        }
        md
    }

    pub fn render_html(&self) -> String {
        let mut bars = String::new();
        for (i, r) in self.class_rows.iter().enumerate() {
            let x0 = 55.0 + (i as f64) * 165.0;
            let h_rule = (r.patched_rule_wr_pct / 100.0) * 160.0;
            let h_mod = (r.patched_model_wr_pct / 100.0) * 160.0;
            let h_exp = (r.exploiter_wr_vs_champion_pct / 100.0) * 160.0;
            bars.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"32\" height=\"{:.1}\" fill=\"#38bdf8\" rx=\"4\"/>\
                 <rect x=\"{:.1}\" y=\"{:.1}\" width=\"32\" height=\"{:.1}\" fill=\"#a855f7\" rx=\"4\"/>\
                 <rect x=\"{:.1}\" y=\"{:.1}\" width=\"32\" height=\"{:.1}\" fill=\"#f97316\" rx=\"4\"/>\
                 <text x=\"{:.1}\" y=\"202\" fill=\"#cbd5e1\" font-size=\"12\" text-anchor=\"middle\">{}</text>",
                x0,
                182.0 - h_rule,
                h_rule,
                x0 + 36.0,
                182.0 - h_mod,
                h_mod,
                x0 + 72.0,
                182.0 - h_exp,
                h_exp,
                x0 + 52.0,
                r.comp_label_zh
            ));
        }

        let mut gate_rows = String::new();
        for g in &self.gate_checks {
            let cls = if g.passed { "pass" } else { "fail" };
            gate_rows.push_str(&format!(
                "<tr><td>{}</td><td><span class=\"tag {cls}\">{}</span></td><td><code>{}</code></td><td><code>{}</code></td><td>{}</td></tr>",
                g.label_zh,
                if g.passed { "PASS" } else { "FAIL" },
                g.observed,
                g.threshold,
                g.detail_zh
            ));
        }

        format!(
            "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"/>\
             <title>XianArena 强模型数值平衡 CI - {pid}</title>\
             <style>\
             body{{background:#0f172a;color:#e2e8f0;font-family:sans-serif;padding:24px;margin:0}}\
             .wrap{{max-width:1020px;margin:0 auto}} .banner{{padding:16px;border-radius:10px;margin:14px 0;font-weight:600}}\
             .ok{{background:#14532d;color:#bbf7d0}} .bad{{background:#7f1d1d;color:#fecaca}}\
             .box{{background:#1e293b;border:1px solid #334155;border-radius:10px;padding:16px;margin:14px 0}}\
             table{{width:100%;border-collapse:collapse}} th,td{{padding:9px 10px;border-bottom:1px solid #334155;text-align:left;font-size:13px}}\
             .tag{{padding:2px 8px;border-radius:999px;font-weight:700;font-size:12px}}\
             .pass{{background:#166534;color:#86efac}} .fail{{background:#991b1b;color:#fca5a5}}\
             </style></head><body><div class=\"wrap\">\
             <h1>仙盟斩道 · 强模型 + Exploiter 装备数值平衡回归 CI</h1>\
             <div>补丁：<code>{pid}</code> ({pname}) · 耗时 {el:.2}s</div>\
             <div class=\"banner {bcls}\">{verdict}</div>\
             <div class=\"box\"><h2>三视角四职业胜率对比（蓝=规则 AI | 紫=强模型 | 橙=Exploiter）</h2>\
             <svg viewBox=\"0 0 740 220\" width=\"100%\" height=\"220\">\
               <line x1=\"40\" y1=\"102\" x2=\"710\" y2=\"102\" stroke=\"#64748b\" stroke-dasharray=\"4,4\"/>\
               <text x=\"6\" y=\"106\" fill=\"#94a3b8\" font-size=\"11\">50%</text>\
               {bars}\
             </svg></div>\
             <div class=\"box\"><h2>六维发布门禁清单</h2>\
             <table><thead><tr><th>门禁项</th><th>状态</th><th>实测</th><th>红线</th><th>诊断</th></tr></thead>\
             <tbody>{gate_rows}</tbody></table></div></div></body></html>",
            pid = self.patch_id,
            pname = self.patch_name,
            el = self.elapsed_secs,
            bcls = if self.ci_passed { "ok" } else { "bad" },
            verdict = self.verdict_summary_zh
        )
    }
}

// ============================================================================
// Internal Parallel Dual-Engine Evaluators & Fast-Adaptation Hook
// ============================================================================

fn eval_comp_round_robin_rule(
    data: &GameData,
    comps: &[(TeamCompPreset, &str, &str); 4],
    tier: GearTierPreset,
    battles_per_pair: usize,
    seed: u64,
) -> ([f64; 4], f64) {
    eval_comp_round_robin_impl(data, None, comps, tier, battles_per_pair, seed)
}

fn eval_comp_round_robin_neural(
    data: &GameData,
    rt: Arc<XamodelRuntime>,
    comps: &[(TeamCompPreset, &str, &str); 4],
    tier: GearTierPreset,
    battles_per_pair: usize,
    seed: u64,
) -> ([f64; 4], f64) {
    eval_comp_round_robin_impl(data, Some(rt), comps, tier, battles_per_pair, seed)
}

fn eval_comp_round_robin_impl(
    data: &GameData,
    neural_rt: Option<Arc<XamodelRuntime>>,
    comps: &[(TeamCompPreset, &str, &str); 4],
    tier: GearTierPreset,
    battles_per_pair: usize,
    seed: u64,
) -> ([f64; 4], f64) {
    let mut matchups = Vec::new();
    let pairs = (battles_per_pair / 2).max(1);
    for i in 0..4usize {
        for j in (i + 1)..4usize {
            for p in 0..pairs {
                matchups.push((i, j, p));
            }
        }
    }

    let results: Vec<(usize, usize, f64, f64, u32)> = matchups
        .into_par_iter()
        .map(|(i, j, p)| {
            let s = seed
                .wrapping_add(((i * 17 + j * 31 + p * 7) as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (s1, t1) = run_one_ci_battle(
                data,
                data,
                comps[i].0,
                comps[j].0,
                tier,
                neural_rt.as_ref().map(Arc::clone),
                neural_rt.as_ref().map(Arc::clone),
                s,
            );
            let (s2, t2) = run_one_ci_battle(
                data,
                data,
                comps[j].0,
                comps[i].0,
                tier,
                neural_rt.as_ref().map(Arc::clone),
                neural_rt.as_ref().map(Arc::clone),
                s,
            );
            let score_i = s1 + (1.0 - s2);
            let score_j = (1.0 - s1) + s2;
            (i, j, score_i, score_j, t1 + t2)
        })
        .collect();

    let mut wins = [0.0f64; 4];
    let mut games = [0.0f64; 4];
    let mut total_turns = 0u64;
    let mut total_battles = 0u64;
    for (i, j, si, sj, turns) in results {
        wins[i] += si;
        games[i] += 2.0;
        wins[j] += sj;
        games[j] += 2.0;
        total_turns += turns as u64;
        total_battles += 2;
    }
    let mut wrs = [50.0f64; 4];
    for k in 0..4 {
        wrs[k] = (wins[k] / games[k].max(1.0)) * 100.0;
    }
    let avg_turns = total_turns as f64 / total_battles.max(1) as f64;
    (wrs, avg_turns)
}

fn eval_patched_vs_base_ab(
    base_data: &GameData,
    patched_data: &GameData,
    neural_rt: Option<Arc<XamodelRuntime>>,
    tier: GearTierPreset,
    battles: usize,
    seed: u64,
) -> f64 {
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let pairs = (battles / 2).max(2);
    let scores: Vec<f64> = (0..pairs)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let s = seed.wrapping_add((p as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
            // TeamA built from Patched GameData, TeamB built from Baseline GameData!
            let (s1, _) = run_one_ci_battle(
                patched_data,
                base_data,
                comp,
                comp,
                tier,
                neural_rt.as_ref().map(Arc::clone),
                neural_rt.as_ref().map(Arc::clone),
                s,
            );
            // Swapped sides under identical CRN seed
            let (s2, _) = run_one_ci_battle(
                base_data,
                patched_data,
                comp,
                comp,
                tier,
                neural_rt.as_ref().map(Arc::clone),
                neural_rt.as_ref().map(Arc::clone),
                s,
            );
            0.5 * (s1 + (1.0 - s2))
        })
        .collect();
    (scores.iter().sum::<f64>() / scores.len().max(1) as f64) * 100.0
}

fn eval_exploiter_vs_champion_by_comp(
    patched_data: &GameData,
    exp_rt: Arc<XamodelRuntime>,
    champ_rt: Arc<XamodelRuntime>,
    comps: &[(TeamCompPreset, &str, &str); 4],
    tier: GearTierPreset,
    battles_per_comp: usize,
    seed: u64,
) -> [f64; 4] {
    let pairs = (battles_per_comp / 2).max(2);
    let mut out = [50.0f64; 4];
    for (ci, &(comp, _, _)) in comps.iter().enumerate() {
        let scores: Vec<f64> = (0..pairs)
            .into_par_iter()
            .map(|p| {
                let s = seed
                    .wrapping_add(((ci * 37 + p) as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let (s1, _) = run_one_ci_battle(
                    patched_data,
                    patched_data,
                    comp,
                    comp,
                    tier,
                    Some(Arc::clone(&exp_rt)),
                    Some(Arc::clone(&champ_rt)),
                    s,
                );
                let (s2, _) = run_one_ci_battle(
                    patched_data,
                    patched_data,
                    comp,
                    comp,
                    tier,
                    Some(Arc::clone(&champ_rt)),
                    Some(Arc::clone(&exp_rt)),
                    s,
                );
                0.5 * (s1 + (1.0 - s2))
            })
            .collect();
        out[ci] = (scores.iter().sum::<f64>() / scores.len().max(1) as f64) * 100.0;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn run_one_ci_battle(
    data_a: &GameData,
    data_b: &GameData,
    comp_a: TeamCompPreset,
    comp_b: TeamCompPreset,
    tier: GearTierPreset,
    rt_a: Option<Arc<XamodelRuntime>>,
    rt_b: Option<Arc<XamodelRuntime>>,
    seed: u64,
) -> (f64, u32) {
    let specs_a = comp_a.build_team_specs(tier);
    let specs_b = comp_b.build_team_specs(tier);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        let s = seed.wrapping_add(slot as u64 * 97 + 1);
        units.push(
            build_hero_loadout(data_a, BattleSide::TeamA, slot as u8, spec, s)
                .expect("hero A")
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        let s = seed.wrapping_add(slot as u64 * 97 + 1);
        units.push(
            build_hero_loadout(data_b, BattleSide::TeamB, slot as u8, spec, s)
                .expect("hero B")
                .unit_init,
        );
    }
    let mut init = BattleInitState::new(
        seed,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = 22;
    // Resolve using `data_a` rules/skills (for A/B comparisons, team stats already reflect each side's equipment/gems!)
    let mut engine = BattleEngine::new(init, data_a).expect("ci engine");
    let mut pa: Box<dyn BattlePolicy> = match rt_a {
        Some(rt) => Box::new(NeuralCombatPolicy::new(
            "ci_neural_a",
            rt,
            data_a,
            NeuralPolicyMode::DirectAr,
        )),
        None => Box::new(UtilityBattlePolicy::new(
            "ci_rule_a",
            StrategyConfig::calibrated(CombatProfile::GuildWarAllIn),
        )),
    };
    let mut pb: Box<dyn BattlePolicy> = match rt_b {
        Some(rt) => Box::new(NeuralCombatPolicy::new(
            "ci_neural_b",
            rt,
            data_b,
            NeuralPolicyMode::DirectAr,
        )),
        None => Box::new(UtilityBattlePolicy::new(
            "ci_rule_b",
            StrategyConfig::calibrated(CombatProfile::GuildWarAllIn),
        )),
    };
    let mut scratch = Vec::with_capacity(64);
    let mut turns = 0u32;
    for _ in 0..22 {
        if engine.is_finished() {
            break;
        }
        turns += 1;
        let t = engine.turn();
        let oa = pa.decide_team_turn(&PartialBattleView::new(
            &engine,
            data_a,
            BattleSide::TeamA,
            DecisionBudget::realtime_npc(seed ^ (t as u64 * 17)),
        ));
        let ob = pb.decide_team_turn(&PartialBattleView::new(
            &engine,
            data_b,
            BattleSide::TeamB,
            DecisionBudget::realtime_npc(seed ^ (t as u64 * 23)),
        ));
        for d in oa.decisions {
            let _ = engine.submit_command(d.actor, d.command);
        }
        for d in ob.decisions {
            let _ = engine.submit_command(d.actor, d.command);
        }
        if engine.resolve_turn_headless(data_a, &mut scratch).is_err() {
            break;
        }
    }
    let score = match engine.phase() {
        BattlePhase::Finished {
            winner: Some(BattleSide::TeamA),
        } => 1.0,
        BattlePhase::Finished {
            winner: Some(BattleSide::TeamB),
        } => 0.0,
        _ => {
            let v = evaluate_leaf_value(&engine, BattleSide::TeamA);
            if v > 0.52 {
                1.0
            } else if v < 0.48 {
                0.0
            } else {
                0.5
            }
        }
    };
    (score, turns)
}

#[allow(clippy::too_many_arguments)]
fn try_run_fast_adapt_hook(
    base_exploiter_path: &Path,
    base_cat_flat: &[f32],
    patch_cat_flat: &[f32],
    out_dir: &Path,
    steps: usize,
    seed: u64,
    cat_l1: f32,
    mod_tokens: usize,
) -> Option<FastAdaptProof> {
    let script = Path::new("ml/combat_model/fast_adapt_patch.py");
    let tensor_dir = Path::new("data/tensors/teacher_mcts_512_v1");
    if !script.exists() || !tensor_dir.exists() || !base_exploiter_path.exists() {
        return None;
    }
    let fa_dir = out_dir.join("fast_adapt");
    let _ = fs::create_dir_all(&fa_dir);
    let base_c = fa_dir.join("base_catalog.f32");
    let patch_c = fa_dir.join("patch_catalog.f32");
    let write_f32 = |p: &Path, slice: &[f32]| -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(slice.len() * 4);
        for &v in slice {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        fs::write(p, bytes)
    };
    write_f32(&base_c, base_cat_flat).ok()?;
    write_f32(&patch_c, patch_cat_flat).ok()?;

    let out = Command::new("python3")
        .args([
            script.to_str()?,
            "--base-model",
            base_exploiter_path.to_str()?,
            "--base-catalog",
            base_c.to_str()?,
            "--patched-catalog",
            patch_c.to_str()?,
            "--tensors",
            tensor_dir.to_str()?,
            "--out",
            fa_dir.to_str()?,
            "--steps",
            &steps.to_string(),
            "--seed",
            &seed.to_string(),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(FastAdaptProof {
        triggered: true,
        reason_zh: format!(
            "大补丁语义偏移 L1={cat_l1:.3}（变更 {mod_tokens} 个技能/法器机制特征），自动触发轻量快适微调"
        ),
        adaptation_steps: v["adaptation_steps"].as_u64().unwrap_or(steps as u64) as usize,
        elapsed_sec: v["elapsed_sec"].as_f64().unwrap_or(0.0),
        catalog_l1_delta: v["catalog_l1_delta"].as_f64().unwrap_or(cat_l1 as f64),
        modified_semantic_tokens: v["modified_semantic_tokens"]
            .as_u64()
            .unwrap_or(mod_tokens as u64) as usize,
        zero_shot_skill_top1_pct: v["zero_shot_skill_top1_pct"].as_f64().unwrap_or(0.0),
        adapted_skill_top1_pct: v["adapted_skill_top1_pct"].as_f64().unwrap_or(0.0),
        zero_shot_skill_ce: v["zero_shot_skill_ce"].as_f64().unwrap_or(0.0),
        adapted_skill_ce: v["adapted_skill_ce"].as_f64().unwrap_or(0.0),
        policy_kl_adaptation_shift_nats: v["policy_kl_adaptation_shift_nats"]
            .as_f64()
            .unwrap_or(0.0),
        adapted_exploiter_wr_vs_champion_pct: None,
    })
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
