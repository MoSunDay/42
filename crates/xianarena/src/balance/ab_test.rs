//! Common Random Numbers (CRN) paired A/B statistical evaluation & multi-patch ranking.
//!
//! Supports two complementary evaluation modes:
//! 1. `AbEvalMode::ScenarioGlobal`: evaluates the same scenario under Baseline `GameData` vs
//!    Patched `GameData` (measuring global impact on SpecA winrate, avg turns, first-kill turn,
//!    pet damage share, resource consumption, etc.).
//! 2. `AbEvalMode::HeadToHeadGear`: directly pits Patched-Gear/Pet loadouts against Baseline-Gear
//!    loadouts in mirror-swapped CRN 10v10 battles to quantify the exact power delta (`ΔWinRate`,
//!    Bootstrap 95% CI, two-sided p-value) of an equipment/gem/potential/enlightenment/pet tweak.

use std::fs;
use std::path::Path;

use game_core::{BattleEngine, BattleInitState, DeterministicRng};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, UnitRef};
use thiserror::Error;

use crate::arena::{ArenaError, ArenaMatchConfig};
use crate::balance::patch::{apply_balance_patch, BalancePatch, PatchError, PatchedGameData};
use crate::loadout::build_hero_loadout;
use crate::opponents::ArenaController;
use crate::scenario::{expand_scenario_matches, run_scenario, ScenarioError, ScenarioSpec};
use crate::telemetry::{SingleBattleTelemetry, TelemetryAccumulator};

#[derive(Debug, Error)]
pub enum AbError {
    #[error("patch error: {0}")]
    Patch(#[from] PatchError),
    #[error("scenario error: {0}")]
    Scenario(#[from] ScenarioError),
    #[error("arena error: {0}")]
    Arena(#[from] ArenaError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbEvalMode {
    /// Apply patch globally to the entire scenario and measure paired deltas vs baseline.
    ScenarioGlobal,
    /// Pit Patched-loaded team directly against Baseline-loaded team (mirror-swapped CRN).
    HeadToHeadGear,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedMetricDelta {
    pub metric: String,
    pub baseline_mean: f64,
    pub candidate_mean: f64,
    pub delta_mean: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
    pub z_score: f64,
    pub p_value: f64,
    pub significance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SinglePatchAbReport {
    pub patch_id: String,
    pub patch_name: String,
    pub scenario_id: String,
    pub mode: AbEvalMode,
    pub battles_paired: usize,
    pub redlines_passed: bool,
    pub redline_warnings: Vec<String>,
    pub changes_applied: Vec<String>,
    /// Primary headline winrate delta (in percentage points):
    /// - `ScenarioGlobal`: `candidate_spec_a_wr - baseline_spec_a_wr`
    /// - `HeadToHeadGear`: `patched_team_wr - 50.0`
    pub winrate_delta: PairedMetricDelta,
    pub avg_turns_delta: PairedMetricDelta,
    pub first_kill_turn_delta: PairedMetricDelta,
    pub pet_dmg_share_delta: PairedMetricDelta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiPatchAbReport {
    pub scenario_id: String,
    pub mode: AbEvalMode,
    pub battles_per_patch: usize,
    pub seed: u64,
    pub results: Vec<SinglePatchAbReport>,
}

impl MultiPatchAbReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena 数值补丁 CRN 配对 A/B 评估报告 (`{}`)\n\n",
            self.scenario_id
        ));
        md.push_str(&format!(
            "- **评估模式**: `{:?}` | **每补丁配对场次**: `{}` | **Base Seed**: `{}`\n\n",
            self.mode, self.battles_per_patch, self.seed
        ));
        md.push_str("| 排名 | 补丁 ID | 名称 | 红线 | Δ胜率 (95% CI) | 显著性 | Δ回合数 | Δ首杀回合 | Δ宠伤占比 |\n");
        md.push_str("| :---: | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n");
        for (idx, r) in self.results.iter().enumerate() {
            let red = if r.redlines_passed { "PASS" } else { "WARN" };
            md.push_str(&format!(
                "| {} | `{}` | {} | {} | {:+.2}% [{:+.2}%, {:+.2}%] | {} (p={:.4}) | {:+.2} | {:+.2} | {:+.2}% |\n",
                idx + 1,
                r.patch_id,
                r.patch_name,
                red,
                r.winrate_delta.delta_mean,
                r.winrate_delta.ci95_low,
                r.winrate_delta.ci95_high,
                r.winrate_delta.significance,
                r.winrate_delta.p_value,
                r.avg_turns_delta.delta_mean,
                r.first_kill_turn_delta.delta_mean,
                r.pet_dmg_share_delta.delta_mean,
            ));
        }
        md.push('\n');
        for r in &self.results {
            md.push_str(&format!("## 补丁明细：`{}` ({})\n\n", r.patch_id, r.patch_name));
            if !r.redline_warnings.is_empty() {
                md.push_str("> **红线告警**：\n");
                for w in &r.redline_warnings {
                    md.push_str(&format!("> - {w}\n"));
                }
                md.push('\n');
            }
            for ch in &r.changes_applied {
                md.push_str(&format!("- `{ch}`\n"));
            }
            md.push('\n');
        }
        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(), AbError> {
        fs::create_dir_all(out_dir)?;
        let json_path = out_dir.join(format!("ab_{}_report.json", self.scenario_id));
        let md_path = out_dir.join(format!("ab_{}_report.md", self.scenario_id));
        fs::write(
            json_path,
            serde_json::to_string_pretty(self).expect("serialize AB report"),
        )?;
        fs::write(md_path, self.render_markdown())?;
        Ok(())
    }
}

/// Evaluate one `BalancePatch` against `base_data` on `scenario` using CRN pairing.
pub fn run_patch_ab(
    base_data: &GameData,
    patch: &BalancePatch,
    scenario: &ScenarioSpec,
    mode: AbEvalMode,
    battles: usize,
    seed: u64,
    strict_redlines: bool,
) -> Result<SinglePatchAbReport, AbError> {
    let patched = apply_balance_patch(base_data, patch, strict_redlines)?;
    match mode {
        AbEvalMode::ScenarioGlobal => {
            eval_scenario_global_ab(base_data, &patched, scenario, battles, seed)
        }
        AbEvalMode::HeadToHeadGear => {
            eval_head_to_head_gear_ab(base_data, &patched, scenario, battles, seed)
        }
    }
}

/// Evaluate & rank multiple candidate patches against the exact same baseline & CRN seeds.
pub fn run_multi_patch_ab(
    base_data: &GameData,
    patches: &[BalancePatch],
    scenario: &ScenarioSpec,
    mode: AbEvalMode,
    battles: usize,
    seed: u64,
    strict_redlines: bool,
) -> Result<MultiPatchAbReport, AbError> {
    let mut results = Vec::with_capacity(patches.len());
    for p in patches {
        results.push(run_patch_ab(
            base_data,
            p,
            scenario,
            mode,
            battles,
            seed,
            strict_redlines,
        )?);
    }
    // Sort by absolute winrate effect descending so strongest numerical levers rise to top
    results.sort_by(|a, b| {
        b.winrate_delta
            .delta_mean
            .abs()
            .total_cmp(&a.winrate_delta.delta_mean.abs())
            .then_with(|| a.patch_id.cmp(&b.patch_id))
    });
    Ok(MultiPatchAbReport {
        scenario_id: scenario.id.clone(),
        mode,
        battles_per_patch: battles,
        seed,
        results,
    })
}

fn eval_scenario_global_ab(
    base_data: &GameData,
    patched: &PatchedGameData,
    scenario: &ScenarioSpec,
    battles: usize,
    seed: u64,
) -> Result<SinglePatchAbReport, AbError> {
    let (_, swapped) = expand_scenario_matches(scenario, Some(battles), Some(seed));
    let (_, base_tels) = run_scenario(base_data, scenario, Some(battles), Some(seed))?;
    let (_, patch_tels) = run_scenario(&patched.data, scenario, Some(battles), Some(seed))?;

    let wr_base: Vec<f64> = base_tels
        .iter()
        .zip(swapped.iter())
        .map(|(t, &sw)| spec_a_win_indicator(t.winner, sw) * 100.0)
        .collect();
    let wr_patch: Vec<f64> = patch_tels
        .iter()
        .zip(swapped.iter())
        .map(|(t, &sw)| spec_a_win_indicator(t.winner, sw) * 100.0)
        .collect();

    let turns_base: Vec<f64> = base_tels.iter().map(|t| t.turns as f64).collect();
    let turns_patch: Vec<f64> = patch_tels.iter().map(|t| t.turns as f64).collect();

    let fk_base: Vec<f64> = base_tels.iter().map(first_kill_value).collect();
    let fk_patch: Vec<f64> = patch_tels.iter().map(first_kill_value).collect();

    let pet_base: Vec<f64> = base_tels.iter().map(pet_dmg_share_pct).collect();
    let pet_patch: Vec<f64> = patch_tels.iter().map(pet_dmg_share_pct).collect();

    let (wr_b, wr_p, t_b, t_p, fk_b, fk_p, pet_b, pet_p) =
        if scenario.mirror_swap && base_tels.len() >= 2 {
            (
                collapse_mirror_pairs(&wr_base),
                collapse_mirror_pairs(&wr_patch),
                collapse_mirror_pairs(&turns_base),
                collapse_mirror_pairs(&turns_patch),
                collapse_mirror_pairs(&fk_base),
                collapse_mirror_pairs(&fk_patch),
                collapse_mirror_pairs(&pet_base),
                collapse_mirror_pairs(&pet_patch),
            )
        } else {
            (
                wr_base, wr_patch, turns_base, turns_patch, fk_base, fk_patch, pet_base, pet_patch,
            )
        };

    Ok(SinglePatchAbReport {
        patch_id: patched.patch_id.clone(),
        patch_name: patched.patch_name.clone(),
        scenario_id: scenario.id.clone(),
        mode: AbEvalMode::ScenarioGlobal,
        battles_paired: base_tels.len(),
        redlines_passed: patched.redlines_passed,
        redline_warnings: patched.redline_warnings.clone(),
        changes_applied: patched.changes_applied.clone(),
        winrate_delta: paired_delta_stats(
            "spec_a_winrate_pct",
            &wr_b,
            &wr_p,
            seed ^ 0xB001,
        ),
        avg_turns_delta: paired_delta_stats(
            "avg_turns",
            &t_b,
            &t_p,
            seed ^ 0xB002,
        ),
        first_kill_turn_delta: paired_delta_stats(
            "first_kill_turn",
            &fk_b,
            &fk_p,
            seed ^ 0xB003,
        ),
        pet_dmg_share_delta: paired_delta_stats(
            "pet_dmg_share_pct",
            &pet_b,
            &pet_p,
            seed ^ 0xB004,
        ),
    })
}

fn eval_head_to_head_gear_ab(
    base_data: &GameData,
    patched: &PatchedGameData,
    scenario: &ScenarioSpec,
    battles: usize,
    seed: u64,
) -> Result<SinglePatchAbReport, AbError> {
    // Force mirror-swapped pairs (2k, 2k+1) sharing identical CRN seeds so Patched plays
    // TeamA in 2k and TeamB in 2k+1; cluster-averaging each pair removes side-bias variance
    // and yields strictly i.i.d. observations for paired z-test and bootstrap CI.
    let even_battles = if battles < 2 { 2 } else { battles - (battles % 2) };
    let mut mirrored = scenario.clone();
    mirrored.mirror_swap = true;
    let (configs, _) = expand_scenario_matches(&mirrored, Some(even_battles), Some(seed));

    let outcomes: Result<Vec<(SingleBattleTelemetry, SingleBattleTelemetry, bool)>, ArenaError> =
        configs
            .par_iter()
            .enumerate()
            .map(|(i, cfg)| {
                let patched_on_team_a = (i % 2) == 0;
                // Baseline symmetric control match (both teams built from base_data)
                let ctrl_tel = run_mixed_data_match(base_data, base_data, base_data, cfg)?;
                // Direct showdown: Patched-built loadouts vs Baseline-built loadouts
                let h2h_tel = if patched_on_team_a {
                    run_mixed_data_match(&patched.data, base_data, base_data, cfg)?
                } else {
                    run_mixed_data_match(base_data, &patched.data, base_data, cfg)?
                };
                Ok((ctrl_tel, h2h_tel, patched_on_team_a))
            })
            .collect();
    let pairs = outcomes?;

    let mut wr_base = Vec::with_capacity(pairs.len());
    let mut wr_patch = Vec::with_capacity(pairs.len());
    let mut turns_base = Vec::with_capacity(pairs.len());
    let mut turns_patch = Vec::with_capacity(pairs.len());
    let mut fk_base = Vec::with_capacity(pairs.len());
    let mut fk_patch = Vec::with_capacity(pairs.len());
    let mut pet_base = Vec::with_capacity(pairs.len());
    let mut pet_patch = Vec::with_capacity(pairs.len());

    for (ctrl, h2h, patched_on_a) in &pairs {
        // Measure Patched side win indicator vs symmetric 50% control on the same side!
        wr_base.push(spec_a_win_indicator(ctrl.winner, !*patched_on_a) * 100.0);
        wr_patch.push(spec_a_win_indicator(h2h.winner, !*patched_on_a) * 100.0);
        turns_base.push(ctrl.turns as f64);
        turns_patch.push(h2h.turns as f64);
        fk_base.push(first_kill_value(ctrl));
        fk_patch.push(first_kill_value(h2h));
        pet_base.push(pet_dmg_share_pct(ctrl));
        pet_patch.push(pet_dmg_share_pct(h2h));
    }

    let wr_b = collapse_mirror_pairs(&wr_base);
    let wr_p = collapse_mirror_pairs(&wr_patch);
    let t_b = collapse_mirror_pairs(&turns_base);
    let t_p = collapse_mirror_pairs(&turns_patch);
    let fk_b = collapse_mirror_pairs(&fk_base);
    let fk_p = collapse_mirror_pairs(&fk_patch);
    let pet_b = collapse_mirror_pairs(&pet_base);
    let pet_p = collapse_mirror_pairs(&pet_patch);

    Ok(SinglePatchAbReport {
        patch_id: patched.patch_id.clone(),
        patch_name: patched.patch_name.clone(),
        scenario_id: scenario.id.clone(),
        mode: AbEvalMode::HeadToHeadGear,
        battles_paired: pairs.len(),
        redlines_passed: patched.redlines_passed,
        redline_warnings: patched.redline_warnings.clone(),
        changes_applied: patched.changes_applied.clone(),
        winrate_delta: paired_delta_stats(
            "patched_vs_base_winrate_pct",
            &wr_b,
            &wr_p,
            seed ^ 0xC001,
        ),
        avg_turns_delta: paired_delta_stats(
            "avg_turns",
            &t_b,
            &t_p,
            seed ^ 0xC002,
        ),
        first_kill_turn_delta: paired_delta_stats(
            "first_kill_turn",
            &fk_b,
            &fk_p,
            seed ^ 0xC003,
        ),
        pet_dmg_share_delta: paired_delta_stats(
            "pet_dmg_share_pct",
            &pet_b,
            &pet_p,
            seed ^ 0xC004,
        ),
    })
}

/// Build TeamA from `data_a`, TeamB from `data_b`, and resolve battle deterministically under `rules_data`.
fn run_mixed_data_match(
    data_a: &GameData,
    data_b: &GameData,
    rules_data: &GameData,
    cfg: &ArenaMatchConfig,
) -> Result<SingleBattleTelemetry, ArenaError> {
    let mut units = Vec::with_capacity(cfg.team_a.len() + cfg.team_b.len());
    for (slot, spec) in cfg.team_a.iter().enumerate() {
        let unit_seed = cfg
            .seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        let built = build_hero_loadout(data_a, BattleSide::TeamA, slot as u8, spec, unit_seed)?;
        units.push(built.unit_init);
    }
    for (slot, spec) in cfg.team_b.iter().enumerate() {
        let unit_seed = cfg
            .seed
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(slot as u64 * 131 + 501);
        let built = build_hero_loadout(data_b, BattleSide::TeamB, slot as u8, spec, unit_seed)?;
        units.push(built.unit_init);
    }

    let mut init = BattleInitState::new(cfg.battle_id, cfg.context.clone(), cfg.seed, units);
    init.max_turns = cfg.max_turns.max(1);
    let mut engine = BattleEngine::new(init, rules_data)?;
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

    for _ in 0..cfg.max_turns.max(1) {
        if engine.is_finished() {
            break;
        }
        for (u, cmd) in ctrl_a.decide_turn(&engine, rules_data) {
            let _ = engine.submit_command(u, cmd);
        }
        for (u, cmd) in ctrl_b.decide_turn(&engine, rules_data) {
            let _ = engine.submit_command(u, cmd);
        }
        let summary = engine.resolve_turn_headless(rules_data, &mut scratch)?;
        turns = summary.turn;
        ctrl_a.observe_turn(summary.turn, &scratch);
        ctrl_b.observe_turn(summary.turn, &scratch);
        acc.observe_events(rules_data, summary.turn, &scratch, Some(&engine));
        if summary.finished {
            winner = summary.winner;
            break;
        }
    }
    let decided_by_turn_cap = winner.is_none() && turns >= cfg.max_turns;
    if winner.is_none() {
        winner = tiebreak_hp(&engine);
    }
    Ok(acc.finalize(
        &engine,
        cfg.battle_id,
        cfg.seed,
        turns,
        winner,
        decided_by_turn_cap,
        None,
    ))
}

pub(crate) fn tiebreak_hp(engine: &BattleEngine) -> Option<BattleSide> {
    let mut hp_a = 0.0f64;
    let mut hp_b = 0.0f64;
    for slot in 0..10u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamA,
            slot,
        }) {
            if u.alive {
                hp_a += u.hp as f64 / u.stats.hp.max(1) as f64;
            }
        }
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamB,
            slot,
        }) {
            if u.alive {
                hp_b += u.hp as f64 / u.stats.hp.max(1) as f64;
            }
        }
    }
    if (hp_a - hp_b).abs() > 0.01 {
        Some(if hp_a > hp_b {
            BattleSide::TeamA
        } else {
            BattleSide::TeamB
        })
    } else {
        None
    }
}

pub(crate) fn collapse_mirror_pairs(vals: &[f64]) -> Vec<f64> {
    vals.as_chunks::<2>().0.iter()
        .map(|pair| 0.5 * (pair[0] + pair[1]))
        .collect()
}

pub(crate) fn spec_a_win_indicator(winner: Option<BattleSide>, swapped: bool) -> f64 {
    match (winner, swapped) {
        (Some(BattleSide::TeamA), false) | (Some(BattleSide::TeamB), true) => 1.0,
        (Some(BattleSide::TeamB), false) | (Some(BattleSide::TeamA), true) => 0.0,
        (None, _) => 0.5,
    }
}

pub(crate) fn first_kill_value(t: &SingleBattleTelemetry) -> f64 {
    match (t.team_a.first_kill_turn, t.team_b.first_kill_turn) {
        (Some(a), Some(b)) => a.min(b) as f64,
        (Some(a), None) => a as f64,
        (None, Some(b)) => b as f64,
        (None, None) => t.turns as f64,
    }
}

fn pet_dmg_share_pct(t: &SingleBattleTelemetry) -> f64 {
    let total = t.team_a.total_damage_dealt + t.team_b.total_damage_dealt;
    let pet = t.team_a.pet_damage_dealt + t.team_b.pet_damage_dealt;
    if total == 0 {
        0.0
    } else {
        (pet as f64 / total as f64) * 100.0
    }
}

/// Compute paired CRN mean delta, deterministic Bootstrap 95% CI, z-score, and two-sided p-value.
pub fn paired_delta_stats(
    metric: &str,
    baseline: &[f64],
    candidate: &[f64],
    boot_seed: u64,
) -> PairedMetricDelta {
    let n = baseline.len().min(candidate.len());
    if n == 0 {
        return PairedMetricDelta {
            metric: metric.to_string(),
            baseline_mean: 0.0,
            candidate_mean: 0.0,
            delta_mean: 0.0,
            ci95_low: 0.0,
            ci95_high: 0.0,
            z_score: 0.0,
            p_value: 1.0,
            significance: "ns".into(),
        };
    }

    let nf = n as f64;
    let base_mean = baseline[..n].iter().sum::<f64>() / nf;
    let cand_mean = candidate[..n].iter().sum::<f64>() / nf;
    let diffs: Vec<f64> = (0..n).map(|i| candidate[i] - baseline[i]).collect();
    let delta_mean = diffs.iter().sum::<f64>() / nf;

    let var = if n > 1 {
        diffs
            .iter()
            .map(|d| (d - delta_mean).powi(2))
            .sum::<f64>()
            / (nf - 1.0)
    } else {
        0.0
    };
    let se = (var / nf).sqrt();
    let (z_score, p_value) = if se > 1e-12 {
        let z = delta_mean / se;
        (z, two_sided_normal_p(z))
    } else if delta_mean.abs() > 1e-9 {
        (delta_mean.signum() * 99.0, 0.0)
    } else {
        (0.0, 1.0)
    };

    // Deterministic Bootstrap 95% CI (2000 resamples)
    const RESAMPLES: usize = 2000;
    let mut rng = DeterministicRng::new(boot_seed);
    let mut boot_means = Vec::with_capacity(RESAMPLES);
    for _ in 0..RESAMPLES {
        let mut sum = 0.0f64;
        for _ in 0..n {
            sum += diffs[rng.gen_index(n)];
        }
        boot_means.push(sum / nf);
    }
    boot_means.sort_by(f64::total_cmp);
    let ci95_low = boot_means[(RESAMPLES as f64 * 0.025) as usize];
    let ci95_high = boot_means[(RESAMPLES as f64 * 0.975) as usize];

    let significance = if p_value < 0.001 {
        "***"
    } else if p_value < 0.01 {
        "**"
    } else if p_value < 0.05 {
        "*"
    } else {
        "ns"
    }
    .to_string();

    let r2 = |v: f64| (v * 100.0).round() / 100.0;
    let r4 = |v: f64| (v * 10000.0).round() / 10000.0;

    PairedMetricDelta {
        metric: metric.to_string(),
        baseline_mean: r2(base_mean),
        candidate_mean: r2(cand_mean),
        delta_mean: r2(delta_mean),
        ci95_low: r2(ci95_low),
        ci95_high: r2(ci95_high),
        z_score: r2(z_score),
        p_value: r4(p_value),
        significance,
    }
}

/// Pure-Rust Abramowitz & Stegun 7.1.26 complementary error function approximation (max err < 1.5e-7).
fn erfc_approx(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.5 * z);
    let poly = t
        * (-z * z - 1.26551223
            + t * (1.00002368
                + t * (0.37409196
                    + t * (0.09678418
                        + t * (-0.18628806
                            + t * (0.27886807
                                + t * (-1.13520398
                                    + t * (1.48851587
                                        + t * (-0.82215223 + t * 0.17087277)))))))))
            .exp();
    if x >= 0.0 {
        poly.clamp(0.0, 2.0)
    } else {
        (2.0 - poly).clamp(0.0, 2.0)
    }
}

fn two_sided_normal_p(z: f64) -> f64 {
    erfc_approx(z.abs() / std::f64::consts::SQRT_2).clamp(0.0, 1.0)
}
