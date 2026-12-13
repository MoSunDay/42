//! Full-Battle Chinese Replay Coach (`coach.rs`).
//!
//! Deterministically replays any `game_core::BattleReplay`, evaluates every turn against
//! `TacticalOracle` (Neural-Guided SM-MCTS), computes the full win-probability curve,
//! detects critical turning points & blunders (`ΔV <= -8%`) with mechanistic Chinese
//! attribution, and exports JSON + Markdown + self-contained offline interactive HTML!

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use game_core::battle::{has_status, is_any_sealed, opposite_side, BattleEngine, BattleReplay};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TurnCommand, UnitRef};

use crate::oracle::analyzer::{
    classify_plan_theme_zh, explain_plan_commands, OraclePerspective, OraclePlanOption,
    OracleTurnAnalysis, TacticalOracle,
};
use crate::search::NeuralGuidanceContext;

/// Blunder severity classification based on win-probability regret `ΔV = actual - optimal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnDecisionGrade {
    /// `ΔV > -1.5%`
    Optimal,
    /// `-4.0% < ΔV <= -1.5%`
    Good,
    /// `-8.0% < ΔV <= -4.0%`
    Mistake,
    /// `ΔV <= -8.0%` (critical Blunder!)
    Blunder,
}

impl TurnDecisionGrade {
    pub fn from_delta_pct(delta_pct: f32, blunder_threshold_pct: f32) -> Self {
        if delta_pct <= -blunder_threshold_pct.abs() {
            Self::Blunder
        } else if delta_pct <= -4.0 {
            Self::Mistake
        } else if delta_pct <= -1.5 {
            Self::Good
        } else {
            Self::Optimal
        }
    }

    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Optimal => "精准最优",
            Self::Good => "稳健良好",
            Self::Mistake => "节奏瑕疵",
            Self::Blunder => "重大失误 (Blunder)",
        }
    }
}

/// Configuration for `TacticalOracle::analyze_replay`.
#[derive(Debug, Clone)]
pub struct ReplayCoachConfig {
    pub focus_side: BattleSide,
    pub perspective: OraclePerspective,
    pub simulations_per_turn: u32,
    pub blunder_threshold_pct: f32,
    pub seed: u64,
}

impl Default for ReplayCoachConfig {
    fn default() -> Self {
        Self {
            focus_side: BattleSide::TeamA,
            perspective: OraclePerspective::Omniscient,
            simulations_per_turn: 48,
            blunder_threshold_pct: 8.0,
            seed: 2026_2602,
        }
    }
}

/// Per-turn coaching breakdown comparing actual played commands vs Top-3 Oracle alternatives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnCoachSummary {
    pub turn: u16,
    pub optimal_win_prob: f32,
    pub actual_win_prob: f32,
    /// `actual_win_prob - optimal_win_prob` in percentage points (`<= 0` when suboptimal).
    pub delta_v_pct: f32,
    pub grade: TurnDecisionGrade,
    pub actual_theme_zh: String,
    pub optimal_theme_zh: String,
    pub diagnosis_zh: String,
    pub top_plans: Vec<OraclePlanOption>,
    pub oracle: OracleTurnAnalysis,
}

/// Highlighted major blunder (`ΔV <= -8%`) with concrete mechanistic diagnosis & best fix.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlunderEvent {
    pub turn: u16,
    pub delta_v_pct: f32,
    pub optimal_win_prob: f32,
    pub actual_win_prob: f32,
    pub reason_zh: String,
    pub recommended_fix_zh: String,
}

/// Highlighted match turning point (largest inter-turn win-probability swing).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurningPointEvent {
    pub turn: u16,
    pub prev_win_prob: f32,
    pub next_win_prob: f32,
    pub swing_pct: f32,
    pub note_zh: String,
}

/// Complete post-match Replay Coach report (JSON + Markdown + interactive HTML).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayCoachReport {
    pub battle_id: u64,
    pub replay_digest_hex: String,
    pub focus_side: BattleSide,
    pub total_turns: u16,
    pub winner: Option<BattleSide>,
    pub elapsed_secs: f64,
    pub mean_accuracy_score: f32,
    pub mean_delta_v_pct: f32,
    pub optimal_turn_count: usize,
    pub mistake_turn_count: usize,
    pub blunder_turn_count: usize,
    pub win_prob_curve: Vec<(u16, f32, f32)>,
    pub turning_points: Vec<TurningPointEvent>,
    pub blunders: Vec<BlunderEvent>,
    pub turns: Vec<TurnCoachSummary>,
    pub executive_summary_zh: String,
}

/// File paths produced by `ReplayCoachReport::write_bundle`.
#[derive(Debug, Clone)]
pub struct CoachBundlePaths {
    pub json_path: PathBuf,
    pub md_path: PathBuf,
    pub html_path: PathBuf,
}

impl TacticalOracle {
    /// Run full turn-by-turn optimal-solution Replay Coaching on any `BattleReplay`.
    pub fn analyze_replay(
        replay: &BattleReplay,
        data: &GameData,
        guidance: &NeuralGuidanceContext,
        cfg: &ReplayCoachConfig,
    ) -> Result<ReplayCoachReport, String> {
        let t0 = Instant::now();
        let focus = cfg.focus_side;
        let opp = opposite_side(focus);

        // 1. Deterministically replay `BattleReplay` once to capture pre-turn BattleEngine states
        let mut engine = BattleEngine::new(replay.init_state.clone(), data)
            .map_err(|e| format!("replay init failed: {e}"))?;
        #[allow(clippy::type_complexity)]
        let mut captured: Vec<(u16, BattleEngine, Vec<(UnitRef, TurnCommand)>, Vec<(UnitRef, TurnCommand)>)> =
            Vec::with_capacity(replay.turn_commands.len());

        let mut final_winner = None;
        for tc in &replay.turn_commands {
            if engine.is_finished() {
                break;
            }
            let pre_state = engine.clone();
            let my_cmds: Vec<(UnitRef, TurnCommand)> = tc
                .commands
                .iter()
                .filter(|(u, _)| u.side == focus)
                .cloned()
                .collect();
            let opp_cmds: Vec<(UnitRef, TurnCommand)> = tc
                .commands
                .iter()
                .filter(|(u, _)| u.side == opp)
                .cloned()
                .collect();
            captured.push((tc.turn, pre_state, my_cmds, opp_cmds));

            for (u, cmd) in &tc.commands {
                let _ = engine.submit_command(*u, cmd.clone());
            }
            let res = engine
                .resolve_turn(data)
                .map_err(|e| format!("replay turn {} failed: {e}", tc.turn))?;
            if res.finished {
                final_winner = res.winner;
                break;
            }
        }

        // 2. Analyze every turn in parallel via Rayon (Neural-Guided SM-MCTS + CRN paired actual eval)
        let turns: Vec<TurnCoachSummary> = captured
            .into_par_iter()
            .map(|(turn, pre_eng, my_cmds, opp_cmds)| {
                let turn_seed =
                    cfg.seed ^ ((turn as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let oracle = TacticalOracle::analyze_engine_turn(
                    &pre_eng,
                    data,
                    guidance,
                    focus,
                    cfg.perspective,
                    cfg.simulations_per_turn,
                    turn_seed,
                );

                // Fair CRN comparison between ACTUAL played plan and Rank #1 OPTIMAL plan against
                // the actual opponent response (plus 1-turn neural lookahead) so `ΔV` is unbiased!
                let optimal_cmds: Vec<(UnitRef, TurnCommand)> = oracle
                    .top_plans
                    .first()
                    .map(|p| {
                        p.unit_commands
                            .iter()
                            .map(|u| (u.actor, u.command.clone()))
                            .collect()
                    })
                    .unwrap_or_else(|| my_cmds.clone());

                let (opt_crn, act_crn) = evaluate_pair_crn_value(
                    &pre_eng,
                    data,
                    guidance,
                    focus,
                    &optimal_cmds,
                    &my_cmds,
                    &opp_cmds,
                    turn_seed ^ 0xBEEF_2602,
                );

                // Anchor optimal win prob on Oracle MCTS V*(s) and shift actual by CRN difference
                let optimal_v = oracle.current_win_prob.clamp(0.0, 1.0);
                let raw_diff = if my_cmds == optimal_cmds {
                    0.0
                } else {
                    (act_crn - opt_crn).min(0.02)
                };
                let actual_v = (optimal_v + raw_diff).clamp(0.0, 1.0);
                let delta_v_pct = ((actual_v - optimal_v) * 100.0 * 10.0).round() / 10.0;
                let grade =
                    TurnDecisionGrade::from_delta_pct(delta_v_pct, cfg.blunder_threshold_pct);

                let actual_theme_zh =
                    classify_plan_theme_zh("actual_played", &my_cmds, &pre_eng, data, focus);
                let optimal_theme_zh = oracle
                    .top_plans
                    .first()
                    .map(|p| p.tactical_theme_zh.clone())
                    .unwrap_or_else(|| actual_theme_zh.clone());

                let diagnosis_zh = diagnose_turn_discrepancy_zh(
                    turn,
                    &pre_eng,
                    data,
                    focus,
                    &my_cmds,
                    &optimal_cmds,
                    delta_v_pct,
                    &actual_theme_zh,
                    &optimal_theme_zh,
                );

                TurnCoachSummary {
                    turn,
                    optimal_win_prob: optimal_v,
                    actual_win_prob: actual_v,
                    delta_v_pct,
                    grade,
                    actual_theme_zh,
                    optimal_theme_zh,
                    diagnosis_zh,
                    top_plans: oracle.top_plans.clone(),
                    oracle,
                }
            })
            .collect();

        // 3. Aggregate Blunders, Turning Points, Win-Rate Curve & Accuracy Score
        let mut blunders = Vec::new();
        let mut optimal_cnt = 0usize;
        let mut mistake_cnt = 0usize;
        let mut blunder_cnt = 0usize;
        let mut delta_sum = 0.0f32;
        let mut win_prob_curve = Vec::with_capacity(turns.len());

        for t in &turns {
            win_prob_curve.push((t.turn, t.optimal_win_prob, t.actual_win_prob));
            delta_sum += t.delta_v_pct;
            match t.grade {
                TurnDecisionGrade::Optimal => optimal_cnt += 1,
                TurnDecisionGrade::Good => {}
                TurnDecisionGrade::Mistake => mistake_cnt += 1,
                TurnDecisionGrade::Blunder => {
                    blunder_cnt += 1;
                    let fix = t
                        .top_plans
                        .first()
                        .map(|p| p.summary_zh.clone())
                        .unwrap_or_else(|| t.optimal_theme_zh.clone());
                    blunders.push(BlunderEvent {
                        turn: t.turn,
                        delta_v_pct: t.delta_v_pct,
                        optimal_win_prob: t.optimal_win_prob,
                        actual_win_prob: t.actual_win_prob,
                        reason_zh: t.diagnosis_zh.clone(),
                        recommended_fix_zh: fix,
                    });
                }
            }
        }

        let mut turning_points = Vec::new();
        for w in turns.windows(2) {
            let swing = (w[1].optimal_win_prob - w[0].optimal_win_prob) * 100.0;
            if swing.abs() >= 6.0 {
                let dir = if swing > 0.0 { "我方胜率大幅攀升" } else { "局势急转直下" };
                turning_points.push(TurningPointEvent {
                    turn: w[0].turn,
                    prev_win_prob: w[0].optimal_win_prob,
                    next_win_prob: w[1].optimal_win_prob,
                    swing_pct: (swing * 10.0).round() / 10.0,
                    note_zh: format!(
                        "第 {} -> {} 回合{} ({:+.1}%)：实战执行「{}」，最优解为「{}」。",
                        w[0].turn,
                        w[1].turn,
                        dir,
                        swing,
                        w[0].actual_theme_zh,
                        w[0].optimal_theme_zh
                    ),
                });
            }
        }
        turning_points.sort_by(|a, b| b.swing_pct.abs().total_cmp(&a.swing_pct.abs()));
        turning_points.truncate(4);

        let n_turns = turns.len().max(1) as f32;
        let mean_delta = (delta_sum / n_turns * 100.0).round() / 100.0;
        let accuracy = (100.0 + mean_delta * 2.5).clamp(0.0, 100.0);

        let win_str = match final_winner {
            Some(w) if w == focus => "胜利",
            Some(_) => "落败",
            None => "平局/达到上限回合",
        };
        let executive_summary_zh = format!(
            "本场 10v10 历时 {} 回合（结果：{}），AI 复盘综合精准度 {:.1}/100（平均每回合胜率损失 ΔV {:+.2}%）。\
             共识别 {} 个精准最优回合、{} 个节奏瑕疵与 {} 次重大失误（Blunder, ΔV <= -{:.0}%）。{}",
            turns.len(),
            win_str,
            accuracy,
            mean_delta,
            optimal_cnt,
            mistake_cnt,
            blunder_cnt,
            cfg.blunder_threshold_pct,
            if let Some(first_b) = blunders.first() {
                format!(" 最关键失误位于第 {} 回合（ΔV {:+.1}%）：{}", first_b.turn, first_b.delta_v_pct, first_b.reason_zh)
            } else {
                " 全场未出现超过阈值的重大战略漏招，整体人宠协同执行扎实。".to_string()
            }
        );

        Ok(ReplayCoachReport {
            battle_id: replay.init_state.battle_id,
            replay_digest_hex: replay.digest_hex(),
            focus_side: focus,
            total_turns: turns.len() as u16,
            winner: final_winner,
            elapsed_secs: (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            mean_accuracy_score: (accuracy * 10.0).round() / 10.0,
            mean_delta_v_pct: mean_delta,
            optimal_turn_count: optimal_cnt,
            mistake_turn_count: mistake_cnt,
            blunder_turn_count: blunder_cnt,
            win_prob_curve,
            turning_points,
            blunders,
            turns,
            executive_summary_zh,
        })
    }
}

impl ReplayCoachReport {
    /// Export complete JSON + Chinese Markdown + self-contained offline interactive HTML bundle.
    pub fn write_bundle(&self, out_dir: &Path) -> Result<CoachBundlePaths, String> {
        fs::create_dir_all(out_dir).map_err(|e| format!("create dir failed: {e}"))?;
        let json_path = out_dir.join("coach_report.json");
        let md_path = out_dir.join("coach_report.md");
        let html_path = out_dir.join("coach_report.html");

        let json_str = serde_json::to_string_pretty(self).map_err(|e| format!("json: {e}"))?;
        fs::write(&json_path, json_str).map_err(|e| format!("write json: {e}"))?;
        fs::write(&md_path, self.render_markdown()).map_err(|e| format!("write md: {e}"))?;
        fs::write(&html_path, self.render_html()).map_err(|e| format!("write html: {e}"))?;

        Ok(CoachBundlePaths {
            json_path,
            md_path,
            html_path,
        })
    }

    pub fn render_markdown(&self) -> String {
        let mut md = format!(
            "# 仙盟斩道 · 10v10 AI 中文复盘教练报告（战局 #{}）\n\n\
             - **Replay SHA-256**: `{}` | **复盘视角**: `{:?}` | **耗时**: `{:.2}s`\n\
             - **综合精准度评分**: **`{:.1} / 100`** | **均值 ΔV**: `{:+.2}%` | **精准最优**: `{}` | **瑕疵**: `{}` | **重大失误 (Blunder)**: **`{}`**\n\
             - **教练总结**: {}\n\n",
            self.battle_id,
            &self.replay_digest_hex[..16.min(self.replay_digest_hex.len())],
            self.focus_side,
            self.elapsed_secs,
            self.mean_accuracy_score,
            self.mean_delta_v_pct,
            self.optimal_turn_count,
            self.mistake_turn_count,
            self.blunder_turn_count,
            self.executive_summary_zh
        );

        md.push_str("## 一、逐回合胜率曲线与失误评级\n\n");
        md.push_str("| 回合 | 最优胜率 V* | 实战胜率 V | 胜率损失 ΔV | 评级 | 实战思路 | 最优解方案 |\n");
        md.push_str("| :---: | :---: | :---: | :---: | :---: | :--- | :--- |\n");
        for t in &self.turns {
            md.push_str(&format!(
                "| 第 {} 回合 | {:.1}% | {:.1}% | `{:+.1}%` | **{}** | {} | {} |\n",
                t.turn,
                t.optimal_win_prob * 100.0,
                t.actual_win_prob * 100.0,
                t.delta_v_pct,
                t.grade.label_zh(),
                t.actual_theme_zh,
                t.optimal_theme_zh
            ));
        }

        if !self.turning_points.is_empty() {
            md.push_str("\n## 二、关键胜负转折回合\n\n");
            for tp in &self.turning_points {
                md.push_str(&format!("- {}\n", tp.note_zh));
            }
        }

        md.push_str("\n## 三、重大失误清单（Blunder：`ΔV <= -8%`）与 Top-3 替代解\n\n");
        if self.blunders.is_empty() {
            md.push_str("- 本场未出现 `ΔV <= -8%` 的重大失误。\n");
        } else {
            for b in &self.blunders {
                md.push_str(&format!(
                    "### 第 {} 回合 Blunder（`ΔV {:+.1}%`：`{:.1}% -> {:.1}%`）\n\
                     - **归因诊断**: {}\n\
                     - **推荐最优修正**: {}\n\n",
                    b.turn,
                    b.delta_v_pct,
                    b.optimal_win_prob * 100.0,
                    b.actual_win_prob * 100.0,
                    b.reason_zh,
                    b.recommended_fix_zh
                ));
            }
        }

        // Include detailed Top-3 plans for worst 2 turns so human coaches see concrete commands
        let mut worst_turns: Vec<&TurnCoachSummary> = self.turns.iter().collect();
        worst_turns.sort_by(|a, b| a.delta_v_pct.total_cmp(&b.delta_v_pct));
        md.push_str("\n## 四、重点回合 Top-3 备选方案拆解\n\n");
        for t in worst_turns.into_iter().take(2) {
            md.push_str(&format!(
                "### 第 {} 回合（实战 ΔV `{:+.1}%`）\n- **诊断**: {}\n",
                t.turn, t.delta_v_pct, t.diagnosis_zh
            ));
            for p in &t.top_plans {
                md.push_str(&format!(
                    "  - **#{} {}**（胜率 `{:.1}%`, `ΔV {:+.1}%`）：{}\n",
                    p.rank,
                    p.tactical_theme_zh,
                    p.expected_win_prob * 100.0,
                    p.delta_vs_best_pct,
                    p.summary_zh
                ));
            }
            md.push('\n');
        }

        md
    }

    /// Render a completely offline, zero-CDN interactive HTML report with inline SVG win-rate chart.
    pub fn render_html(&self) -> String {
        let w = 780.0f64;
        let h = 240.0f64;
        let pad_l = 48.0;
        let pad_r = 24.0;
        let pad_t = 22.0;
        let pad_b = 34.0;
        let plot_w = w - pad_l - pad_r;
        let plot_h = h - pad_t - pad_b;
        let n = self.turns.len().max(1);

        let mut opt_pts = String::new();
        let mut act_pts = String::new();
        let mut markers = String::new();
        for (i, t) in self.turns.iter().enumerate() {
            let x = pad_l
                + if n > 1 {
                    (i as f64 / (n - 1) as f64) * plot_w
                } else {
                    plot_w * 0.5
                };
            let y_opt = pad_t + (1.0 - t.optimal_win_prob as f64) * plot_h;
            let y_act = pad_t + (1.0 - t.actual_win_prob as f64) * plot_h;
            opt_pts.push_str(&format!("{x:.1},{y_opt:.1} "));
            act_pts.push_str(&format!("{x:.1},{y_act:.1} "));

            let color = match t.grade {
                TurnDecisionGrade::Blunder => "#ef4444",
                TurnDecisionGrade::Mistake => "#f59e0b",
                _ => "#38bdf8",
            };
            let radius = if t.grade == TurnDecisionGrade::Blunder { 5.5 } else { 3.5 };
            markers.push_str(&format!(
                "<circle cx=\"{x:.1}\" cy=\"{y_act:.1}\" r=\"{radius}\" fill=\"{color}\"><title>T{}: V*={:.1}% 实战={:.1}% (ΔV {:+.1}%)</title></circle>",
                t.turn,
                t.optimal_win_prob * 100.0,
                t.actual_win_prob * 100.0,
                t.delta_v_pct
            ));
        }

        let mut turn_rows = String::new();
        for t in &self.turns {
            let badge_cls = match t.grade {
                TurnDecisionGrade::Optimal => "badge-ok",
                TurnDecisionGrade::Good => "badge-good",
                TurnDecisionGrade::Mistake => "badge-warn",
                TurnDecisionGrade::Blunder => "badge-err",
            };
            let mut alt_html = String::new();
            for p in &t.top_plans {
                alt_html.push_str(&format!(
                    "<div class=\"alt-plan\"><b>#{} {}</b> (胜率 {:.1}%, ΔV {:+.1}%) — {}</div>",
                    p.rank,
                    escape_html(&p.tactical_theme_zh),
                    p.expected_win_prob * 100.0,
                    p.delta_vs_best_pct,
                    escape_html(&p.summary_zh)
                ));
            }
            turn_rows.push_str(&format!(
                "<tr><td>T{}</td><td>{:.1}%</td><td>{:.1}%</td><td class=\"mono\">{:+.1}%</td>\
                 <td><span class=\"badge {badge_cls}\">{}</span></td>\
                 <td><b>{}</b><div class=\"diag\">{}</div>{alt_html}</td></tr>",
                t.turn,
                t.optimal_win_prob * 100.0,
                t.actual_win_prob * 100.0,
                t.delta_v_pct,
                t.grade.label_zh(),
                escape_html(&t.actual_theme_zh),
                escape_html(&t.diagnosis_zh),
            ));
        }

        let mut blunder_cards = String::new();
        if self.blunders.is_empty() {
            blunder_cards.push_str("<div class=\"card ok-card\">全场零重大失误（无 ΔV <= -8% 回合）。</div>");
        } else {
            for b in &self.blunders {
                blunder_cards.push_str(&format!(
                    "<div class=\"card err-card\"><h4>第 {} 回合重大失误 (ΔV {:+.1}%)</h4>\
                     <p><b>归因：</b>{}</p><p><b>最优解建议：</b>{}</p></div>",
                    b.turn,
                    b.delta_v_pct,
                    escape_html(&b.reason_zh),
                    escape_html(&b.recommended_fix_zh)
                ));
            }
        }

        format!(
            "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"/>\
             <title>仙盟斩道 AI 复盘教练 - 战局 #{bid}</title>\
             <style>\
             body{{background:#0f172a;color:#e2e8f0;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;margin:0;padding:24px;line-height:1.6}}\
             .wrap{{max-width:1080px;margin:0 auto}}\
             h1,h2{{color:#f8fafc}} .sub{{color:#94a3b8;font-size:14px}}\
             .kpi-grid{{display:grid;grid-template-columns:repeat(4,1fr);gap:12px;margin:18px 0}}\
             .kpi{{background:#1e293b;border:1px solid #334155;border-radius:10px;padding:14px}}\
             .kpi .v{{font-size:24px;font-weight:700;color:#38bdf8}} .kpi .k{{font-size:12px;color:#94a3b8}}\
             .chart-box{{background:#1e293b;border:1px solid #334155;border-radius:10px;padding:16px;margin:18px 0}}\
             .card{{background:#1e293b;border-radius:10px;padding:14px;margin:10px 0;border-left:4px solid #38bdf8}}\
             .err-card{{border-left-color:#ef4444}} .ok-card{{border-left-color:#22c55e}}\
             table{{width:100%;border-collapse:collapse;background:#1e293b;border-radius:10px;overflow:hidden}}\
             th,td{{padding:10px 12px;border-bottom:1px solid #334155;text-align:left;vertical-align:top;font-size:13px}}\
             th{{background:#0b1220;color:#cbd5e1}} .mono{{font-family:monospace}}\
             .badge{{padding:2px 8px;border-radius:999px;font-size:12px;font-weight:600;white-space:nowrap}}\
             .badge-ok{{background:#14532d;color:#86efac}} .badge-good{{background:#1e3a8a;color:#93c5fd}}\
             .badge-warn{{background:#78350f;color:#fde68a}} .badge-err{{background:#7f1d1d;color:#fca5a5}}\
             .diag{{color:#cbd5e1;margin:4px 0}} .alt-plan{{color:#94a3b8;font-size:12px;margin-top:3px}}\
             </style></head><body><div class=\"wrap\">\
             <h1>仙盟斩道 · 当下最优解 AI 中文复盘教练</h1>\
             <div class=\"sub\">战局 #{bid} · Replay SHA-256: {dig} · 视角: {side:?} · 复盘耗时: {el:.2}s</div>\
             <div class=\"kpi-grid\">\
               <div class=\"kpi\"><div class=\"k\">综合精准度评分</div><div class=\"v\">{acc:.1} / 100</div></div>\
               <div class=\"kpi\"><div class=\"k\">平均每回合 ΔV</div><div class=\"v\">{dv:+.2}%</div></div>\
               <div class=\"kpi\"><div class=\"k\">精准最优回合</div><div class=\"v\">{opt} / {tot}</div></div>\
               <div class=\"kpi\"><div class=\"k\">重大失误 (Blunder)</div><div class=\"v\" style=\"color:#f87171\">{bl}</div></div>\
             </div>\
             <div class=\"card\"><b>教练总评：</b>{exec}</div>\
             <div class=\"chart-box\">\
               <h2>胜率波动曲线（虚线=最优解 V*，实线=实战 V，红点=Blunder）</h2>\
               <svg viewBox=\"0 0 {w} {h}\" width=\"100%\" height=\"240\">\
                 <line x1=\"{pad_l}\" y1=\"{mid_y}\" x2=\"{rx}\" y2=\"{mid_y}\" stroke=\"#475569\" stroke-dasharray=\"4,4\"/>\
                 <text x=\"8\" y=\"{pad_t}\" fill=\"#94a3b8\" font-size=\"11\">100%</text>\
                 <text x=\"12\" y=\"{mid_y}\" fill=\"#94a3b8\" font-size=\"11\">50%</text>\
                 <text x=\"18\" y=\"{bot_y}\" fill=\"#94a3b8\" font-size=\"11\">0%</text>\
                 <polyline fill=\"none\" stroke=\"#22c55e\" stroke-width=\"2\" stroke-dasharray=\"5,3\" points=\"{opt_pts}\"/>\
                 <polyline fill=\"none\" stroke=\"#38bdf8\" stroke-width=\"2.5\" points=\"{act_pts}\"/>\
                 {markers}\
               </svg>\
             </div>\
             <h2>重大失误清单（Blunder）</h2>{blunder_cards}\
             <h2>逐回合详情与 Top-3 替代方案</h2>\
             <table><thead><tr><th>回合</th><th>V*</th><th>实战 V</th><th>ΔV</th><th>评级</th><th>实战归因与 Top-3 最优解</th></tr></thead>\
             <tbody>{turn_rows}</tbody></table></div></body></html>",
            bid = self.battle_id,
            dig = &self.replay_digest_hex[..16.min(self.replay_digest_hex.len())],
            side = self.focus_side,
            el = self.elapsed_secs,
            acc = self.mean_accuracy_score,
            dv = self.mean_delta_v_pct,
            opt = self.optimal_turn_count,
            tot = self.total_turns,
            bl = self.blunder_turn_count,
            exec = escape_html(&self.executive_summary_zh),
            mid_y = pad_t + plot_h * 0.5,
            bot_y = pad_t + plot_h,
            rx = w - pad_r,
        )
    }
}

/// Evaluate optimal vs actual played commands under identical paired CRN chance seeds.
#[allow(clippy::too_many_arguments)]
fn evaluate_pair_crn_value(
    engine: &BattleEngine,
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    side: BattleSide,
    optimal_cmds: &[(UnitRef, TurnCommand)],
    actual_cmds: &[(UnitRef, TurnCommand)],
    opp_cmds: &[(UnitRef, TurnCommand)],
    seed: u64,
) -> (f32, f32) {
    let mut scratch = Vec::with_capacity(64);
    let mut eval_one = |cmds: &[(UnitRef, TurnCommand)]| -> f32 {
        let mut sum = 0.0f32;
        for rep in 0..2u64 {
            let s = seed.wrapping_add(rep.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut sim = engine.clone_for_fair_simulation(s);
            for (u, c) in cmds {
                let _ = sim.submit_command(*u, c.clone());
            }
            for (u, c) in opp_cmds {
                let _ = sim.submit_command(*u, c.clone());
            }
            let _ = sim.resolve_turn_headless(data, &mut scratch);
            sum += guidance.evaluate_state_value(&sim, side, 0.45);
        }
        sum * 0.5
    };
    (eval_one(optimal_cmds), eval_one(actual_cmds))
}

/// Mechanistic Chinese Blunder Attribution comparing actual played commands vs Top-1 optimal plan.
#[allow(clippy::too_many_arguments)]
fn diagnose_turn_discrepancy_zh(
    turn: u16,
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    actual_cmds: &[(UnitRef, TurnCommand)],
    optimal_cmds: &[(UnitRef, TurnCommand)],
    delta_v_pct: f32,
    actual_theme: &str,
    optimal_theme: &str,
) -> String {
    if delta_v_pct > -1.5 {
        return format!("第 {turn} 回合实战执行「{actual_theme}」与当下最优解高度一致，人宠协同节奏精准。");
    }

    let opp = opposite_side(side);
    let mut reasons = Vec::new();

    // 1. Check missed pre-cleanse on a sealed core hero
    for slot in 0..5u8 {
        if let Some(h) = engine.unit(UnitRef { side, slot }) {
            if h.alive && is_any_sealed(&h.statuses) {
                let opt_cleansed = optimal_cmds.iter().any(|(_, c)| {
                    matches!(
                        c,
                        TurnCommand::UseMedicine { medicine_id, target }
                            if medicine_id.contains("cleanse") && *target == h.unit_ref
                    ) || matches!(
                        c,
                        TurnCommand::UseSkill { skill_id, target }
                            if skill_id.contains("cleanse") && *target == h.unit_ref
                    )
                });
                let act_cleansed = actual_cmds.iter().any(|(_, c)| {
                    matches!(
                        c,
                        TurnCommand::UseMedicine { medicine_id, target }
                            if medicine_id.contains("cleanse") && *target == h.unit_ref
                    ) || matches!(
                        c,
                        TurnCommand::UseSkill { skill_id, target }
                            if skill_id.contains("cleanse") && *target == h.unit_ref
                    )
                });
                if opt_cleansed && !act_cleansed {
                    reasons.push(format!(
                        "配速/辅助未及时给被封印核心 {}[{}] 解封，错失同回合爆发机会",
                        h.name, slot
                    ));
                }
            }
        }
    }

    // 2. Check medicine resistance saturation waste (feeding >=2 non-revive meds same turn)
    let mut meds_per_target: BTreeMap<u8, usize> = BTreeMap::new();
    for (_, c) in actual_cmds {
        if let TurnCommand::UseMedicine {
            medicine_id,
            target,
        } = c
        {
            if target.side == side && !medicine_id.contains("revive") {
                *meds_per_target.entry(target.slot).or_default() += 1;
            }
        }
    }
    for (slot, cnt) in meds_per_target {
        let already = engine
            .unit(UnitRef { side, slot })
            .map_or(0, |u| u.medicine_tracker.turn_used as usize);
        if already + cnt >= 3 {
            reasons.push(format!(
                "同回合对己方[{}]连续第 {} 次喂血/解控，触发高额药抗衰减浪费",
                slot,
                already + cnt
            ));
        }
    }

    // 3. Check missed high-rage interrupt (Suohun Bell)
    let enemy_high_rage = (0..5u8).find(|&slot| {
        engine
            .unit(UnitRef { side: opp, slot })
            .is_some_and(|u| u.alive && u.rage >= 100)
    });
    if let Some(eslot) = enemy_high_rage {
        let has_drain = |cmds: &[(UnitRef, TurnCommand)]| {
            cmds.iter().any(|(a, c)| {
                if let TurnCommand::UseArtifact { artifact_slot, .. } = c {
                    engine
                        .unit(*a)
                        .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                        .and_then(|i| data.artifact(&i.artifact_id))
                        .is_some_and(|s| s.effect_key == "drain_rage")
                } else {
                    false
                }
            })
        };
        if has_drain(optimal_cmds) && !has_drain(actual_cmds) {
            reasons.push(format!(
                "未施放锁魂铃控怒打断敌方高怒单位[{}]，放任敌方核心大法器出手",
                eslot
            ));
        }
    }

    // 4. Check missed stealth perception or pet resummon
    let enemy_stealth = (5..10u8).any(|slot| {
        engine
            .unit(UnitRef { side: opp, slot })
            .is_some_and(|u| u.alive && has_status(&u.statuses, "stealth"))
    });
    if enemy_stealth && optimal_theme.contains("反隐") && !actual_theme.contains("反隐") {
        reasons.push("未优先调度感知宠反隐狙杀敌方隐身单位".into());
    }
    let opt_summon = optimal_cmds
        .iter()
        .any(|(_, c)| matches!(c, TurnCommand::SummonPet { .. }));
    let act_summon = actual_cmds
        .iter()
        .any(|(_, c)| matches!(c, TurnCommand::SummonPet { .. }));
    if opt_summon && !act_summon {
        reasons.push("前排缺宠时未及时补召召唤兽，导致站场与功能协同断档".into());
    }

    // 5. Fallback general tactical contrast
    if reasons.is_empty() {
        let opt_exp = explain_plan_commands(optimal_cmds, engine, data);
        let key_fix = opt_exp
            .iter()
            .find(|e| !matches!(e.command, TurnCommand::Defend | TurnCommand::BasicAttack { .. }))
            .map(|e| format!("{}施放{}→{}", e.actor_name, e.action_label_zh, e.target_label_zh))
            .unwrap_or_else(|| optimal_theme.to_string());
        reasons.push(format!(
            "实战采用「{actual_theme}」未能最大化当前收益，最优解应切换「{optimal_theme}」（核心：{key_fix}）"
        ));
    }

    format!(
        "第 {turn} 回合胜率损失 ΔV {:+.1}%：{}。",
        delta_v_pct,
        reasons.join("；")
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
