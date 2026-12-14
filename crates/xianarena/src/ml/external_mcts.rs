//! External Dynamic-Weight Neural-Guided SM-MCTS Policy (`ExternalNeuralMctsPolicy`).
//!
//! Calls frozen DynaReason (`POST /prior_value`) ONCE per turn to obtain exact per-unit
//! neural priors `P(a|s)` across all 10 units + coordinated greedy plan + root value `V_neural(s)`
//! + `<kb_cite>` provenance, then runs Decoupled-PUCT Simultaneous-Move MCTS inside fair
//!   `BattleEngine` simulations (light 48-sim `< 80ms` or deep 256-sim 2-turn rollout).

use std::collections::HashMap;
use std::time::Instant;

use game_ai::{
    BattlePolicy, CombatProfile, PartialBattleView, StrategyConfig, TeamDecisionPlanner,
    TeamPolicyOutput, UnitPolicyDecision,
};
use game_core::battle::opposite_side;
use serde::Deserialize;
use shared_proto::{TurnCommand, UnitRef};

use crate::dataset::schema::{extract_partial_obs, FogOfWarTracker};
use crate::ml::external_policy::{
    enumerate_unit_actions, ExternalHttpPolicy, ExternalTurnRequest, UnitLegalWire,
};
use crate::search::legal::{JointActionProposer, ProposalConfig};
use crate::search::sm_mcts::{evaluate_leaf_value, terminal_win_value};

#[derive(Debug, Clone, Deserialize)]
struct PriorEntryWire {
    action_idx: usize,
    logit: f32,
    #[serde(default)]
    requires_pre_cleanse: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct UnitPriorWire {
    slot: u8,
    prior: Vec<PriorEntryWire>,
}

#[derive(Debug, Clone, Deserialize)]
struct ChoiceWire {
    slot: u8,
    action_idx: usize,
}

#[derive(Debug, Clone, Deserialize)]
struct ExternalPriorValueResp {
    #[serde(default)]
    choices: Vec<ChoiceWire>,
    per_unit: Vec<UnitPriorWire>,
    #[serde(default)]
    value_estimate: f32,
}

/// Neural-Guided SM-MCTS policy driven by external DynaReason dynamic-weight priors (`P`, `V`).
pub struct ExternalNeuralMctsPolicy {
    id: String,
    http: ExternalHttpPolicy,
    sims: usize,
    fog: Option<FogOfWarTracker>,
    last_turn: u16,
}

impl ExternalNeuralMctsPolicy {
    pub fn new(id: impl Into<String>, endpoint: impl Into<String>, sims: usize) -> Self {
        let lbl = id.into();
        let http = ExternalHttpPolicy::new(lbl.clone(), endpoint);
        Self {
            id: lbl,
            http,
            sims: sims.max(8),
            fog: None,
            last_turn: 0,
        }
    }
}

fn cmd_key(cmd: &TurnCommand) -> String {
    match cmd {
        TurnCommand::BasicAttack { target } => format!("basic:{}", target.slot),
        TurnCommand::Defend => "defend".into(),
        TurnCommand::Protect { ally } => format!("protect:{}", ally.slot),
        TurnCommand::SummonPet { loadout_slot } => format!("summon:{loadout_slot}"),
        TurnCommand::UseSkill { skill_id, target } => format!("skill:{skill_id}:{}", target.slot),
        TurnCommand::UseArtifact {
            artifact_slot,
            target,
        } => format!("art:{artifact_slot}:{}", target.slot),
        TurnCommand::UseMedicine {
            medicine_id,
            target,
        } => format!("med:{medicine_id}:{}", target.slot),
        TurnCommand::Retreat => "retreat".into(),
        TurnCommand::CapturePet { .. } => "capture_pet".into(),
    }
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-12.0, 12.0)).exp())
}

impl BattlePolicy for ExternalNeuralMctsPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let t0 = Instant::now();
        let side = view.side;
        let opp = opposite_side(side);
        let engine = view.engine;
        let data = view.data;
        let seed = view.budget.seed;

        if self.fog.is_none() || engine.turn() <= self.last_turn {
            self.fog = Some(FogOfWarTracker::new(side));
        }
        self.last_turn = engine.turn();
        let fog = self.fog.as_mut().unwrap();
        let obs = extract_partial_obs(engine, side, fog);

        let mut unit_legal = Vec::with_capacity(obs.ally_units.len());
        let mut cmd_table: Vec<(u8, Vec<TurnCommand>)> = Vec::with_capacity(obs.ally_units.len());
        let ally_info: HashMap<u8, (bool, bool, f32, bool)> = obs.ally_units.iter().map(|u| {
            let hp_r = u.hp as f32 / u.max_hp.max(1) as f32;
            let sealed = u.statuses.iter().any(|s| {
                let k = s.key.to_ascii_lowercase();
                (k.contains("seal") || k.contains("chaos")) && !k.contains("immune")
            });
            (u.unit_ref.slot, (u.alive, u.is_pet, hp_r, sealed))
        }).collect();
        for ally in &obs.ally_units {
            let (raw_wires, cmds) = enumerate_unit_actions(engine, data, side, ally);
            if raw_wires.is_empty() { continue; }
            let mut wires: Vec<_> = raw_wires.into_iter().filter(|w| {
                if w.kind != "medicine" || !w.target_is_ally { return true; }
                let Some(&(alive, is_pet, hp_r, sealed)) = ally_info.get(&w.target_slot) else { return true; };
                let cid = w.card_id.as_str();
                if cid.contains("revive") && !cid.contains("all") { return !alive; }
                if cid.contains("cleanse") { return alive && sealed; }
                if cid.contains("mp") { return alive; }
                alive && hp_r < (if is_pet { 0.30 } else { 0.88 })
            }).collect();
            if wires.is_empty() { wires = enumerate_unit_actions(engine, data, side, ally).0; }
            unit_legal.push(UnitLegalWire { slot: ally.unit_ref.slot, actions: wires });
            cmd_table.push((ally.unit_ref.slot, cmds));
        }

        let req = ExternalTurnRequest {
            battle_id: seed, turn: engine.turn(), observer_side: format!("{side:?}"),
            ally_units: &obs.ally_units, enemy_units: &obs.enemy_units, unit_legal,
        };
        let body = serde_json::to_string(&req).expect("serialize ExternalTurnRequest");
        let t_http0 = Instant::now();
        let resp_text = self.http.post_json("/prior_value", &body)
            .unwrap_or_else(|e| panic!("ExternalNeuralMctsPolicy '{}' failed: {e}", self.id));
        let pv: ExternalPriorValueResp = serde_json::from_str(&resp_text)
            .unwrap_or_else(|e| panic!("parse /prior_value failed: {e}; raw={resp_text}"));
        let http_ms = t_http0.elapsed().as_secs_f64() * 1000.0;

        let mut prior_map: HashMap<(u8, String), f32> = HashMap::with_capacity(256);
        let mut dr_greedy: Vec<(UnitRef, TurnCommand)> = Vec::with_capacity(pv.per_unit.len());
        let mut alt_swaps: Vec<(f32, u8, TurnCommand)> = Vec::new();
        for up in &pv.per_unit {
            let Some((_, cmds)) = cmd_table.iter().find(|(s, _)| *s == up.slot) else { continue; };
            for pe in &up.prior {
                if let Some(cmd) = cmds.get(pe.action_idx) { prior_map.insert((up.slot, cmd_key(cmd)), pe.logit); }
            }
            let chosen_idx = pv.choices.iter().find(|c| c.slot == up.slot).map(|c| c.action_idx)
                .or_else(|| up.prior.iter().find(|p| !p.requires_pre_cleanse).or_else(|| up.prior.first()).map(|p| p.action_idx));
            if let Some(ci) = chosen_idx {
                if let Some(cmd) = cmds.get(ci) { dr_greedy.push((UnitRef { side, slot: up.slot }, cmd.clone())); }
                let top_lg = up.prior.iter().find(|p| p.action_idx == ci).map(|p| p.logit).unwrap_or(0.0);
                if let Some(alt) = up.prior.iter().find(|p| p.action_idx != ci && !p.requires_pre_cleanse && p.logit <= top_lg + 1e-4) {
                    if let Some(alt_cmd) = cmds.get(alt.action_idx) { alt_swaps.push((alt.logit - top_lg, up.slot, alt_cmd.clone())); }
                }
            }
        }
        alt_swaps.sort_by(|a, b| b.0.total_cmp(&a.0));

        let is_deep = self.sims >= 128;
        let max_k = if is_deep { 12 } else { 6 };
        let opp_k = if is_deep { 5 } else { 3 };
        let pcfg = ProposalConfig {
            max_joint_candidates: max_k,
            per_unit_top_k: if is_deep { 5 } else { 3 },
            seed: seed ^ 0xD1A0,
            ..Default::default()
        };

        let t_prop0 = Instant::now();
        let prior_fn = |actor: UnitRef, cmd: &TurnCommand| -> f32 {
            (prior_map.get(&(actor.slot, cmd_key(cmd))).copied().unwrap_or(-2.2) * 1.45).clamp(-12.0, 12.0)
        };
        let prop_a = JointActionProposer::propose_team_candidates_with_prior(engine, data, side, &pcfg, Some(&prior_fn));
        let opp_cfg = ProposalConfig { max_joint_candidates: opp_k, per_unit_top_k: 3, seed: seed ^ 0xBEEF, ..Default::default() };
        let prop_b = JointActionProposer::propose_team_candidates(engine, data, opp, &opp_cfg);
        let prop_ms = t_prop0.elapsed().as_secs_f64() * 1000.0;

        // Assemble candidate plans: [0] coordinated DynaReason greedy, [1..2] neural top-2 swaps,
        // [rest] neural-guided JointActionProposer macro combos.
        // Use exact joint log-likelihood SUM across units (not mean!) so a single-unit KB blunder
        // (e.g. skipping SummonPet or violating medicine resistance) is never diluted by 10x.
        let mut plans_a: Vec<Vec<(UnitRef, TurnCommand)>> = Vec::with_capacity(max_k + 1);
        let mut scores_a: Vec<f32> = Vec::with_capacity(max_k + 1);
        let eval_plan_sum = |plan: &[(UnitRef, TurnCommand)]| -> f32 {
            plan.iter()
                .map(|(a, c)| prior_map.get(&(a.slot, cmd_key(c))).copied().unwrap_or(-2.5))
                .sum::<f32>()
        };

        if !dr_greedy.is_empty() {
            let s0 = eval_plan_sum(&dr_greedy);
            plans_a.push(dr_greedy.clone());
            scores_a.push(s0);
            for (_gap, sw_slot, sw_cmd) in alt_swaps.into_iter().take(if is_deep { 3 } else { 2 }) {
                let mut mutated = dr_greedy.clone();
                if let Some(entry) = mutated.iter_mut().find(|(u, _)| u.slot == sw_slot) {
                    entry.1 = sw_cmd;
                    let sm = eval_plan_sum(&mutated);
                    plans_a.push(mutated);
                    scores_a.push(sm);
                }
            }
        }
        for c in &prop_a.joint_candidates {
            if plans_a.len() >= max_k {
                break;
            }
            let sn = eval_plan_sum(&c.commands);
            plans_a.push(c.commands.clone());
            scores_a.push(sn);
        }

        let max_s = scores_a.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut priors_a: Vec<f32> = scores_a
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let raw = ((s - max_s) / 2.40).clamp(-8.0, 0.0).exp();
                let floor = if i == 0 { 0.32 } else { 0.06 };
                raw.max(floor)
            })
            .collect();
        let sum_pa: f32 = priors_a.iter().sum::<f32>().max(1e-6);
        for p in &mut priors_a {
            *p /= sum_pa;
        }
        let v_root_01 = ((pv.value_estimate + 1.0) * 0.5).clamp(0.05, 0.95);
        let base_s = scores_a.first().copied().unwrap_or(max_s);
        let plan_neural_v: Vec<f32> = scores_a
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let coord_b = if i == 0 { 0.35 } else { 0.0 };
                (0.42 * v_root_01 + 0.58 * sigmoid((*s - base_s + coord_b) * 0.55)).clamp(0.0, 1.0)
            })
            .collect();

        let plans_b: Vec<Vec<(UnitRef, TurnCommand)>> = prop_b
            .joint_candidates
            .iter()
            .take(opp_k)
            .map(|c| c.commands.clone())
            .collect();
        let k_a = plans_a.len().max(1);
        let k_b = plans_b.len().max(1);
        let p_b_u = 1.0 / k_b as f32;

        // Decoupled-PUCT Simultaneous-Move MCTS inside fair BattleEngine simulations
        let mut n_a = vec![0.0f32; k_a];
        let mut w_a = vec![0.0f32; k_a];
        let mut n_b = vec![0.0f32; k_b];
        let mut w_b = vec![0.0f32; k_b];
        let mut scratch = Vec::with_capacity(64);
        let rollout_strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
        let rollout_turns = if is_deep { 1usize } else { 0usize };
        let c_puct = if is_deep { 1.18f32 } else { 1.10f32 };
        let sim_w = if is_deep { 0.78f32 } else { 0.48f32 };
        let neu_w = 1.0 - sim_w;

        let t_sim0 = Instant::now();
        for sim in 0..self.sims {
            let sq = ((sim + 1) as f32).sqrt();
            let ia = (0..k_a)
                .max_by(|&i, &j| {
                    let qi = if n_a[i] > 0.0 { w_a[i] / n_a[i] } else { plan_neural_v[i] };
                    let qj = if n_a[j] > 0.0 { w_a[j] / n_a[j] } else { plan_neural_v[j] };
                    let ui = qi + c_puct * priors_a[i] * sq / (1.0 + n_a[i]);
                    let uj = qj + c_puct * priors_a[j] * sq / (1.0 + n_a[j]);
                    ui.total_cmp(&uj)
                })
                .unwrap_or(0);
            let ib = (0..k_b)
                .max_by(|&i, &j| {
                    let qi = if n_b[i] > 0.0 { w_b[i] / n_b[i] } else { 1.0 - v_root_01 };
                    let qj = if n_b[j] > 0.0 { w_b[j] / n_b[j] } else { 1.0 - v_root_01 };
                    let ui = qi + c_puct * p_b_u * sq / (1.0 + n_b[i]);
                    let uj = qj + c_puct * p_b_u * sq / (1.0 + n_b[j]);
                    ui.total_cmp(&uj)
                })
                .unwrap_or(0);

            let sim_seed = seed
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add((sim as u64 + 1) * 1009);
            let mut sim_eng = engine.clone_for_fair_simulation(sim_seed);
            for (u, cmd) in &plans_a[ia] {
                let _ = sim_eng.submit_command(*u, cmd.clone());
            }
            if let Some(pb) = plans_b.get(ib) {
                for (u, cmd) in pb {
                    let _ = sim_eng.submit_command(*u, cmd.clone());
                }
            }
            let _ = sim_eng.resolve_turn_headless(data, &mut scratch);
            for _ in 0..rollout_turns {
                if sim_eng.is_finished() {
                    break;
                }
                let ca = TeamDecisionPlanner::decide_team_turn_with_strategy(
                    &sim_eng,
                    data,
                    side,
                    &rollout_strat,
                );
                let cb = TeamDecisionPlanner::decide_team_turn_with_strategy(
                    &sim_eng,
                    data,
                    opp,
                    &rollout_strat,
                );
                for (u, a) in ca.decisions {
                    let _ = sim_eng.submit_command(u, a.command);
                }
                for (u, a) in cb.decisions {
                    let _ = sim_eng.submit_command(u, a.command);
                }
                let _ = sim_eng.resolve_turn_headless(data, &mut scratch);
            }
            let v_leaf = terminal_win_value(&sim_eng, side)
                .unwrap_or_else(|| sim_w * evaluate_leaf_value(&sim_eng, side) + neu_w * plan_neural_v[ia]);
            n_a[ia] += 1.0;
            w_a[ia] += v_leaf;
            n_b[ib] += 1.0;
            w_b[ib] += 1.0 - v_leaf;
        }

        let sims_ms = t_sim0.elapsed().as_secs_f64() * 1000.0;
        let best_i = (0..k_a)
            .max_by(|&i, &j| {
                let qi = if n_a[i] > 0.0 { w_a[i] / n_a[i] } else { 0.0 };
                let qj = if n_a[j] > 0.0 { w_a[j] / n_a[j] } else { 0.0 };
                n_a[i].total_cmp(&n_a[j]).then_with(|| qi.total_cmp(&qj))
            })
            .unwrap_or(0);
        if std::env::var_os("MCTS_PROFILE").is_some() {
            eprintln!("MCTS_PROFILE sims={} http={:.1}ms prop={:.1}ms sim={:.1}ms tot={:.1}ms best_i={}/{} n_a={:?}",
                self.sims, http_ms, prop_ms, sims_ms, t0.elapsed().as_secs_f64() * 1000.0, best_i, k_a, n_a);
        }
        let best_q = if n_a[best_i] > 0.0 { w_a[best_i] / n_a[best_i] } else { v_root_01 };
        let mut decisions: Vec<UnitPolicyDecision> = plans_a
            .get(best_i).cloned().unwrap_or_default().into_iter()
            .map(|(actor, command)| UnitPolicyDecision {
                actor, command, score: best_q,
                reason: format!("dynareason_mcts(sims={})", self.sims),
                action_probs: vec![],
            })
            .collect();
        decisions.sort_by_key(|d| d.actor.slot);
        TeamPolicyOutput {
            policy_id: self.id.clone(), decisions,
            value_estimate: Some(best_q * 2.0 - 1.0),
            elapsed_us: t0.elapsed().as_micros() as u64,
            fallback_triggered: false, illegal_repairs: 0,
        }
    }
}
