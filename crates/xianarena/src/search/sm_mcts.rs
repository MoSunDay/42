//! Pure-Rust 10v10 Simultaneous-Move Monte Carlo Tree Search (`SM-MCTS`) solver.
//!
//! Designed specifically for 《仙盟斩道》's simultaneous-submission, speed-ordered,
//! stochastic (speed jitter, seal hit/resist, crits, blessed revive) 10v10 combat:
//! - Simultaneous-move matrix nodes supporting **Regret Matching+ (RM+)**, **Exp3-UCT**,
//!   and **Decoupled PUCT** for mixed-strategy equilibrium play.
//! - Progressive chance sampling across fair re-seeded `BattleEngine::clone_for_fair_simulation`
//!   branches (strictly zero peeking into hidden opponent commands or future battle RNG).
//! - Rich multi-factor tactical leaf evaluation (`evaluate_leaf_value`) + bounded fast rollouts
//!   yielding 3–5 turns of genuine multi-turn tactical foresight.
//! - Strict wall-clock & iteration budget enforcement, Top-K `π_MCTS` & `Q(s, a)` reporting,
//!   Principal Variation (PV) extraction, and full `game_ai::BattlePolicy` adapter.

use std::collections::BTreeMap;
use std::time::Instant;

use game_ai::{
    ActionProb, BattlePolicy, CombatProfile, PartialBattleView, StrategyConfig, TeamDecisionPlanner,
    TeamPolicyOutput, UnitPolicyDecision,
};
use game_core::battle::{
    has_status, is_any_sealed, is_anti_heal, is_phys_immune, is_resting, is_sealed_all,
    opposite_side, BattleEngine,
};
use game_core::{DeterministicRng, MAX_BATTLE_MEDICINES};
use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TurnCommand, UnitRef};

use crate::search::legal::{JointActionProposer, JointTeamCandidate, ProposalConfig};

/// Simultaneous-move bandit algorithm used inside each tree node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BanditAlgorithm {
    /// Counterfactual Regret Matching+ (RM+) with prior-smoothed exploration — converges to
    /// coarse correlated / Nash equilibrium on zero-sum simultaneous matrix subgames.
    RegretMatching,
    /// Exp3 exponential-weight exploration for simultaneous-move MCTS.
    Exp3Uct,
    /// Decoupled PUCT with calibrated / neural policy priors (fast convergence with strong priors).
    DecoupledPuct,
}

/// Configuration knobs for `SmMctsSolver`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SmMctsConfig {
    pub algorithm: BanditAlgorithm,
    pub max_iterations: u32,
    pub max_duration_ms: u64,
    pub max_tree_depth: u8,
    pub rollout_depth: u8,
    pub root_candidates: usize,
    pub inner_candidates: usize,
    pub per_unit_top_k: usize,
    pub exploration_gamma: f32,
    pub c_puct: f32,
    pub max_chance_children: usize,
    pub seed: u64,
}

impl SmMctsConfig {
    /// Fast realtime preset (~25–60ms in release) suitable for smart NPC / online play.
    pub const fn fast_realtime(seed: u64) -> Self {
        Self {
            algorithm: BanditAlgorithm::DecoupledPuct,
            max_iterations: 96,
            max_duration_ms: 150,
            max_tree_depth: 2,
            rollout_depth: 2,
            root_candidates: 10,
            inner_candidates: 4,
            per_unit_top_k: 5,
            exploration_gamma: 0.14,
            c_puct: 1.15,
            max_chance_children: 2,
            seed,
        }
    }

    /// Deep tactical preset (150–500ms in release) for puzzles, Oracle coaching & Teacher dataset generation.
    pub const fn tactical_oracle(seed: u64) -> Self {
        Self {
            algorithm: BanditAlgorithm::RegretMatching,
            max_iterations: 320,
            max_duration_ms: 450,
            max_tree_depth: 3,
            rollout_depth: 2,
            root_candidates: 14,
            inner_candidates: 5,
            per_unit_top_k: 5,
            exploration_gamma: 0.15,
            c_puct: 1.25,
            max_chance_children: 2,
            seed,
        }
    }
}

impl Default for SmMctsConfig {
    fn default() -> Self {
        Self::fast_realtime(2026_1401)
    }
}

/// Root-level search statistics for one 10-unit joint candidate action (`π_MCTS` & `Q`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmMctsActionStat {
    pub candidate: JointTeamCandidate,
    pub visits: u32,
    pub q_value: f32,
    pub policy_prob: f32,
}

/// One step along the Principal Variation (most-visited multi-turn equilibrium line).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrincipalVariationStep {
    pub depth: u8,
    pub turn: u16,
    pub my_source_tag: String,
    pub opp_source_tag: String,
    pub expected_value: f32,
    pub visits: u32,
}

/// Full explainable output from a single `SmMctsSolver::search` invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmMctsSearchResult {
    pub side: BattleSide,
    pub turn: u16,
    pub algorithm: BanditAlgorithm,
    pub iterations_completed: u32,
    pub nodes_created: usize,
    pub elapsed_us: u64,
    /// Estimated win probability for `side` in `[0.0, 1.0]`.
    pub root_value: f32,
    pub chosen_index: usize,
    pub chosen_commands: Vec<(UnitRef, TurnCommand)>,
    pub root_actions: Vec<SmMctsActionStat>,
    pub principal_variation: Vec<PrincipalVariationStep>,
}

/// Internal simultaneous-move matrix tree node stored inside an arena `Vec<SmNode>`.
struct SmNode {
    engine: BattleEngine,
    depth: u8,
    turn: u16,
    terminal_value: Option<f32>,
    my_actions: Vec<JointTeamCandidate>,
    opp_actions: Vec<JointTeamCandidate>,

    // Per-arm statistics
    visits: u32,
    my_visits: Vec<u32>,
    my_value_sum: Vec<f32>,
    opp_visits: Vec<u32>,
    opp_value_sum: Vec<f32>,

    // Simultaneous RM+ & Exp3 state
    my_regrets: Vec<f32>,
    opp_regrets: Vec<f32>,
    my_strategy_sum: Vec<f32>,
    opp_strategy_sum: Vec<f32>,
    my_exp3_weights: Vec<f32>,
    opp_exp3_weights: Vec<f32>,

    // Joint (i, j) empirical payoff matrix (for counterfactual regret updates)
    pair_visits: Vec<u32>,
    pair_value_sum: Vec<f32>,

    // Shared fair CRN chance seeds for variance-reduced arm comparison (zero peeking!)
    chance_seeds: Vec<u64>,

    // Chance-sampled child nodes keyed by (my_idx, opp_idx)
    children: BTreeMap<(usize, usize), Vec<usize>>,
}

impl SmNode {
    fn new(
        engine: BattleEngine,
        data: &GameData,
        my_side: BattleSide,
        depth: u8,
        cfg: &SmMctsConfig,
        node_seed: u64,
    ) -> Self {
        let turn = engine.turn();
        let terminal_value = terminal_win_value(&engine, my_side);
        if terminal_value.is_some() {
            return Self {
                engine,
                depth,
                turn,
                terminal_value,
                my_actions: Vec::new(),
                opp_actions: Vec::new(),
                visits: 0,
                my_visits: Vec::new(),
                my_value_sum: Vec::new(),
                opp_visits: Vec::new(),
                opp_value_sum: Vec::new(),
                my_regrets: Vec::new(),
                opp_regrets: Vec::new(),
                my_strategy_sum: Vec::new(),
                opp_strategy_sum: Vec::new(),
                my_exp3_weights: Vec::new(),
                opp_exp3_weights: Vec::new(),
                pair_visits: Vec::new(),
                pair_value_sum: Vec::new(),
                chance_seeds: Vec::new(),
                children: BTreeMap::new(),
            };
        }

        let opp_side = opposite_side(my_side);
        let max_cands = if depth == 0 {
            cfg.root_candidates.max(2)
        } else {
            cfg.inner_candidates.max(2)
        };
        let prop_cfg_my = ProposalConfig {
            per_unit_top_k: cfg.per_unit_top_k,
            max_joint_candidates: max_cands,
            sampling_temperature: 22.0,
            include_pre_cleanse_combos: true,
            seed: node_seed ^ 0xA11A_11CE,
        };
        let prop_cfg_opp = ProposalConfig {
            per_unit_top_k: cfg.per_unit_top_k.min(4),
            max_joint_candidates: if depth == 0 {
                (max_cands / 2).clamp(3, 5)
            } else {
                cfg.inner_candidates.clamp(2, 3)
            },
            sampling_temperature: 16.0,
            include_pre_cleanse_combos: true,
            seed: node_seed ^ 0xB22B_22DF,
        };

        let my_prop = JointActionProposer::propose_team_candidates(
            &engine,
            data,
            my_side,
            &prop_cfg_my,
        );
        let mut opp_prop = JointActionProposer::propose_team_candidates(
            &engine,
            data,
            opp_side,
            &prop_cfg_opp,
        );
        // Keep opponent model razor-sharp: never let noisy random softmax opponent blunders
        // trick SM-MCTS into risky lines (unless no structured plans exist).
        let sharp_opp: Vec<JointTeamCandidate> = opp_prop
            .joint_candidates
            .iter()
            .filter(|c| !c.source_tag.starts_with("softmax_joint_"))
            .cloned()
            .collect();
        if !sharp_opp.is_empty() {
            opp_prop.joint_candidates = sharp_opp;
        }

        let na = my_prop.joint_candidates.len().max(1);
        let nb = opp_prop.joint_candidates.len().max(1);

        // Pre-draw fair CRN chance seeds for paired arm comparisons at this node
        let mut seed_rng = DeterministicRng::new(node_seed ^ 0xC0DE_5EED);
        let chance_seeds: Vec<u64> = (0..16).map(|_| seed_rng.next_u64()).collect();

        Self {
            engine,
            depth,
            turn,
            terminal_value: None,
            my_actions: my_prop.joint_candidates,
            opp_actions: opp_prop.joint_candidates,
            visits: 0,
            my_visits: vec![0; na],
            my_value_sum: vec![0.0; na],
            opp_visits: vec![0; nb],
            opp_value_sum: vec![0.0; nb],
            my_regrets: vec![0.0; na],
            opp_regrets: vec![0.0; nb],
            my_strategy_sum: vec![0.0; na],
            opp_strategy_sum: vec![0.0; nb],
            my_exp3_weights: vec![0.0; na],
            opp_exp3_weights: vec![0.0; nb],
            pair_visits: vec![0; na * nb],
            pair_value_sum: vec![0.0; na * nb],
            chance_seeds,
            children: BTreeMap::new(),
        }
    }

    fn select_joint_indices(
        &self,
        cfg: &SmMctsConfig,
        rng: &mut DeterministicRng,
    ) -> (usize, usize, Vec<f32>, Vec<f32>) {
        let na = self.my_actions.len();
        let nb = self.opp_actions.len();
        if na == 0 || nb == 0 {
            return (0, 0, vec![1.0], vec![1.0]);
        }

        match cfg.algorithm {
            BanditAlgorithm::RegretMatching => {
                let pa = rm_distribution(&self.my_regrets, &self.my_actions, cfg.exploration_gamma);
                let pb =
                    rm_distribution(&self.opp_regrets, &self.opp_actions, cfg.exploration_gamma);
                let i = sample_categorical(&pa, rng);
                let j = sample_categorical(&pb, rng);
                (i, j, pa, pb)
            }
            BanditAlgorithm::Exp3Uct => {
                let pa = exp3_distribution(
                    &self.my_exp3_weights,
                    &self.my_actions,
                    cfg.exploration_gamma,
                );
                let pb = exp3_distribution(
                    &self.opp_exp3_weights,
                    &self.opp_actions,
                    cfg.exploration_gamma,
                );
                let i = sample_categorical(&pa, rng);
                let j = sample_categorical(&pb, rng);
                (i, j, pa, pb)
            }
            BanditAlgorithm::DecoupledPuct => {
                let i = select_puct_arm(
                    self.visits,
                    &self.my_visits,
                    &self.my_value_sum,
                    &self.my_actions,
                    cfg.c_puct,
                );
                let j = select_puct_arm(
                    self.visits,
                    &self.opp_visits,
                    &self.opp_value_sum,
                    &self.opp_actions,
                    cfg.c_puct,
                );
                let mut pa = vec![0.0; na];
                let mut pb = vec![0.0; nb];
                pa[i] = 1.0;
                pb[j] = 1.0;
                (i, j, pa, pb)
            }
        }
    }

    fn update_stats(
        &mut self,
        cfg: &SmMctsConfig,
        i: usize,
        j: usize,
        pa: &[f32],
        pb: &[f32],
        val_my: f32,
    ) {
        let val_opp = 1.0 - val_my;
        let nb = self.opp_actions.len().max(1);

        self.visits = self.visits.saturating_add(1);
        if i < self.my_visits.len() {
            self.my_visits[i] = self.my_visits[i].saturating_add(1);
            self.my_value_sum[i] += val_my;
        }
        if j < self.opp_visits.len() {
            self.opp_visits[j] = self.opp_visits[j].saturating_add(1);
            self.opp_value_sum[j] += val_opp;
        }
        let cell = i * nb + j;
        if cell < self.pair_visits.len() {
            self.pair_visits[cell] = self.pair_visits[cell].saturating_add(1);
            self.pair_value_sum[cell] += val_my;
        }

        match cfg.algorithm {
            BanditAlgorithm::RegretMatching => {
                // Accumulate average strategy for equilibrium readout
                for (acc, &p) in self.my_strategy_sum.iter_mut().zip(pa.iter()) {
                    *acc += p;
                }
                for (acc, &p) in self.opp_strategy_sum.iter_mut().zip(pb.iter()) {
                    *acc += p;
                }
                // RM+ regret update against observed column j (for my side) and row i (for opp side)
                let na = self.my_actions.len();
                for k in 0..na {
                    let c_kj = k * nb + j;
                    let est_q = if self.pair_visits[c_kj] > 0 {
                        self.pair_value_sum[c_kj] / self.pair_visits[c_kj] as f32
                    } else if self.my_visits[k] > 0 {
                        self.my_value_sum[k] / self.my_visits[k] as f32
                    } else {
                        0.5 + (self.my_actions[k].prior_prob - 1.0 / na as f32) * 0.35
                    };
                    self.my_regrets[k] = (self.my_regrets[k] + (est_q - val_my)).max(0.0);
                }
                for m in 0..nb {
                    let c_im = i * nb + m;
                    let est_q_opp = if self.pair_visits[c_im] > 0 {
                        1.0 - (self.pair_value_sum[c_im] / self.pair_visits[c_im] as f32)
                    } else if self.opp_visits[m] > 0 {
                        self.opp_value_sum[m] / self.opp_visits[m] as f32
                    } else {
                        0.5 + (self.opp_actions[m].prior_prob - 1.0 / nb as f32) * 0.35
                    };
                    self.opp_regrets[m] = (self.opp_regrets[m] + (est_q_opp - val_opp)).max(0.0);
                }
            }
            BanditAlgorithm::Exp3Uct => {
                let eta = cfg.exploration_gamma / (self.my_actions.len().max(1) as f32);
                let pi = pa.get(i).copied().unwrap_or(1.0).max(0.02);
                let pj = pb.get(j).copied().unwrap_or(1.0).max(0.02);
                if i < self.my_exp3_weights.len() {
                    self.my_exp3_weights[i] =
                        (self.my_exp3_weights[i] + eta * (val_my / pi)).min(40.0);
                }
                if j < self.opp_exp3_weights.len() {
                    self.opp_exp3_weights[j] =
                        (self.opp_exp3_weights[j] + eta * (val_opp / pj)).min(40.0);
                }
                for (acc, &p) in self.my_strategy_sum.iter_mut().zip(pa.iter()) {
                    *acc += p;
                }
                for (acc, &p) in self.opp_strategy_sum.iter_mut().zip(pb.iter()) {
                    *acc += p;
                }
            }
            BanditAlgorithm::DecoupledPuct => {
                if i < self.my_strategy_sum.len() {
                    self.my_strategy_sum[i] += 1.0;
                }
                if j < self.opp_strategy_sum.len() {
                    self.opp_strategy_sum[j] += 1.0;
                }
            }
        }
    }
}

/// Pure-Rust 10v10 Simultaneous-Move MCTS solver.
pub struct SmMctsSolver;

impl SmMctsSolver {
    /// Run simultaneous-move MCTS from `engine` for `side` using default heuristic leaf evaluator.
    pub fn search(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        cfg: &SmMctsConfig,
    ) -> SmMctsSearchResult {
        Self::search_with_evaluator(engine, data, side, cfg, &evaluate_leaf_value)
    }

    /// Run simultaneous-move MCTS with an injectable leaf evaluator `V(s) -> [0, 1]`
    /// (allowing future Neural Value Networks to drop straight into the search engine!).
    pub fn search_with_evaluator(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        cfg: &SmMctsConfig,
        leaf_eval: &dyn Fn(&BattleEngine, BattleSide) -> f32,
    ) -> SmMctsSearchResult {
        let start = Instant::now();
        let budget_us = cfg.max_duration_ms.saturating_mul(1000);
        let mut rng = DeterministicRng::new(
            cfg.seed
                ^ ((engine.turn() as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );

        let root_sim = engine.clone_for_fair_simulation(rng.next_u64());
        let root_node = SmNode::new(root_sim, data, side, 0, cfg, rng.next_u64());

        if root_node.terminal_value.is_some() || root_node.my_actions.is_empty() {
            let v = root_node
                .terminal_value
                .unwrap_or_else(|| leaf_eval(engine, side));
            return SmMctsSearchResult {
                side,
                turn: engine.turn(),
                algorithm: cfg.algorithm,
                iterations_completed: 0,
                nodes_created: 1,
                elapsed_us: start.elapsed().as_micros() as u64,
                root_value: v,
                chosen_index: 0,
                chosen_commands: Vec::new(),
                root_actions: Vec::new(),
                principal_variation: Vec::new(),
            };
        }

        let mut arena: Vec<SmNode> = Vec::with_capacity((cfg.max_iterations as usize).min(512) + 8);
        arena.push(root_node);

        let mut scratch = Vec::with_capacity(64);
        let rollout_strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
        let mut iterations = 0u32;

        // First guarantee fair CRN warm-start evaluation of EVERY root arm against opponent's
        // strongest baseline prior (j=0) so every candidate gets paired variance-reduced baseline signal!
        let min_warmup = (arena[0].my_actions.len() as u32).min(cfg.max_iterations);

        for iter in 0..cfg.max_iterations {
            if iter >= min_warmup
                && budget_us > 0
                && (start.elapsed().as_micros() as u64) >= budget_us
            {
                break;
            }

            let forced_pair = if iter < min_warmup {
                Some((iter as usize, 0usize))
            } else {
                None
            };
            run_one_iteration(
                &mut arena,
                0,
                data,
                side,
                cfg,
                &rollout_strat,
                leaf_eval,
                &mut rng,
                &mut scratch,
                forced_pair,
            );
            iterations += 1;
        }

        build_search_result(&arena, side, cfg, iterations, start.elapsed().as_micros() as u64)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_one_iteration(
    arena: &mut Vec<SmNode>,
    node_idx: usize,
    data: &GameData,
    root_side: BattleSide,
    cfg: &SmMctsConfig,
    rollout_strat: &StrategyConfig,
    leaf_eval: &dyn Fn(&BattleEngine, BattleSide) -> f32,
    rng: &mut DeterministicRng,
    scratch: &mut Vec<shared_proto::BattleEvent>,
    forced_pair: Option<(usize, usize)>,
) -> f32 {
    if let Some(term_v) = arena[node_idx].terminal_value {
        return term_v;
    }
    if arena[node_idx].my_actions.is_empty() || arena[node_idx].opp_actions.is_empty() {
        return leaf_eval(&arena[node_idx].engine, root_side);
    }

    let (mut i, mut j, mut pa, mut pb) = arena[node_idx].select_joint_indices(cfg, rng);
    if let Some((fi, fj)) = forced_pair {
        if fi < arena[node_idx].my_actions.len() {
            i = fi;
            if i < pa.len() && pa[i] < 0.05 {
                pa[i] = 0.25;
            }
        }
        if fj < arena[node_idx].opp_actions.len() {
            j = fj;
            if j < pb.len() && pb[j] < 0.05 {
                pb[j] = 0.25;
            }
        }
    }

    let depth = arena[node_idx].depth;
    let can_expand_deeper = depth < cfg.max_tree_depth;

    // Decide whether to spawn a new chance-sampled child or descend an existing child
    let existing_len = arena[node_idx]
        .children
        .get(&(i, j))
        .map_or(0, |v| v.len());
    let nb = arena[node_idx].opp_actions.len().max(1);
    let pair_vis = arena[node_idx].pair_visits[i * nb + j];
    let allowed_chance = if can_expand_deeper {
        ((pair_vis as f32 + 1.0).powf(0.40).floor() as usize).clamp(1, cfg.max_chance_children.max(1))
    } else {
        0
    };

    // Draw CRN-paired fair chance seed for `(i, j)` visit slot `k` so competing arms at the
    // same node are compared under identical speed-jitter/crit realizations!
    let crn_slot = (pair_vis as usize) % arena[node_idx].chance_seeds.len().max(1);
    let paired_step_seed = arena[node_idx]
        .chance_seeds
        .get(crn_slot)
        .copied()
        .unwrap_or_else(|| rng.next_u64());
    let paired_rollout_seed = paired_step_seed ^ 0x51A7_7007_CAFE_BEEF;

    let value = if !can_expand_deeper {
        // Depth horizon reached: resolve 1 step + discounted fast rollout + leaf value
        let mut sim = arena[node_idx]
            .engine
            .clone_for_fair_simulation(paired_step_seed);
        submit_pair_and_step(
            &mut sim,
            data,
            &arena[node_idx].my_actions[i].commands,
            &arena[node_idx].opp_actions[j].commands,
            scratch,
        );
        let immediate_v = terminal_win_value(&sim, root_side).unwrap_or_else(|| leaf_eval(&sim, root_side));
        if cfg.rollout_depth == 0 || sim.is_finished() {
            immediate_v
        } else {
            let future_v = rollout_and_eval(
                &mut sim,
                data,
                root_side,
                cfg.rollout_depth,
                rollout_strat,
                leaf_eval,
                scratch,
            );
            0.40 * immediate_v + 0.60 * future_v
        }
    } else if existing_len < allowed_chance {
        // Spawn a new CRN chance-sampled tree child and evaluate via discounted bounded rollout!
        let mut child_eng = arena[node_idx]
            .engine
            .clone_for_fair_simulation(paired_step_seed);
        submit_pair_and_step(
            &mut child_eng,
            data,
            &arena[node_idx].my_actions[i].commands,
            &arena[node_idx].opp_actions[j].commands,
            scratch,
        );

        let immediate_v =
            terminal_win_value(&child_eng, root_side).unwrap_or_else(|| leaf_eval(&child_eng, root_side));
        let val = if cfg.rollout_depth == 0 || child_eng.is_finished() {
            immediate_v
        } else {
            let mut rollout_eng = child_eng.clone_for_fair_simulation(paired_rollout_seed);
            let future_v = rollout_and_eval(
                &mut rollout_eng,
                data,
                root_side,
                cfg.rollout_depth,
                rollout_strat,
                leaf_eval,
                scratch,
            );
            0.40 * immediate_v + 0.60 * future_v
        };

        let child_node = SmNode::new(
            child_eng,
            data,
            root_side,
            depth + 1,
            cfg,
            paired_step_seed ^ 0x1357_9BDF,
        );
        let child_idx = arena.len();
        arena.push(child_node);
        arena[node_idx]
            .children
            .entry((i, j))
            .or_default()
            .push(child_idx);
        val
    } else {
        // Traverse least-visited chance child for balanced chance expectation
        let child_list = &arena[node_idx].children[&(i, j)];
        let child_idx = *child_list
            .iter()
            .min_by_key(|&&c| arena[c].visits)
            .unwrap_or(&child_list[0]);
        run_one_iteration(
            arena,
            child_idx,
            data,
            root_side,
            cfg,
            rollout_strat,
            leaf_eval,
            rng,
            scratch,
            None,
        )
    };

    arena[node_idx].update_stats(cfg, i, j, &pa, &pb, value);
    value
}

fn submit_pair_and_step(
    sim: &mut BattleEngine,
    data: &GameData,
    my_cmds: &[(UnitRef, TurnCommand)],
    opp_cmds: &[(UnitRef, TurnCommand)],
    scratch: &mut Vec<shared_proto::BattleEvent>,
) {
    if sim.is_finished() {
        return;
    }
    for (u, c) in my_cmds {
        let _ = sim.submit_command(*u, c.clone());
    }
    for (u, c) in opp_cmds {
        let _ = sim.submit_command(*u, c.clone());
    }
    let _ = sim.resolve_turn_headless(data, scratch);
}

fn rollout_and_eval(
    sim: &mut BattleEngine,
    data: &GameData,
    root_side: BattleSide,
    rollout_depth: u8,
    rollout_strat: &StrategyConfig,
    leaf_eval: &dyn Fn(&BattleEngine, BattleSide) -> f32,
    scratch: &mut Vec<shared_proto::BattleEvent>,
) -> f32 {
    if let Some(term) = terminal_win_value(sim, root_side) {
        return term;
    }
    let opp_side = opposite_side(root_side);
    for _ in 0..rollout_depth {
        if sim.is_finished() {
            break;
        }
        let pa = TeamDecisionPlanner::decide_team_turn_with_strategy(
            sim,
            data,
            root_side,
            rollout_strat,
        );
        let pb = TeamDecisionPlanner::decide_team_turn_with_strategy(
            sim,
            data,
            opp_side,
            rollout_strat,
        );
        for (u, a) in pa.decisions {
            let _ = sim.submit_command(u, a.command);
        }
        for (u, a) in pb.decisions {
            let _ = sim.submit_command(u, a.command);
        }
        if sim.resolve_turn_headless(data, scratch).is_err() {
            break;
        }
    }
    terminal_win_value(sim, root_side).unwrap_or_else(|| leaf_eval(sim, root_side))
}

fn build_search_result(
    arena: &[SmNode],
    side: BattleSide,
    cfg: &SmMctsConfig,
    iterations: u32,
    elapsed_us: u64,
) -> SmMctsSearchResult {
    let root = &arena[0];
    let na = root.my_actions.len();

    // Compute robust policy distribution π_MCTS combining visits/RM average strategy and Q-value
    let strat_sum: f32 = root.my_strategy_sum.iter().sum();
    let total_vis = root.visits.max(1) as f32;

    let mut action_stats: Vec<(usize, SmMctsActionStat)> = (0..na)
        .map(|i| {
            let v = root.my_visits[i];
            let q = if v > 0 {
                root.my_value_sum[i] / v as f32
            } else {
                0.5
            };
            let pi = match cfg.algorithm {
                BanditAlgorithm::RegretMatching | BanditAlgorithm::Exp3Uct if strat_sum > 1e-6 => {
                    root.my_strategy_sum[i] / strat_sum
                }
                _ => v as f32 / total_vis,
            };
            (
                i,
                SmMctsActionStat {
                    candidate: root.my_actions[i].clone(),
                    visits: v,
                    q_value: q,
                    policy_prob: pi,
                },
            )
        })
        .collect();

    // Choose best arm using robust Q blended with worst-observed strong-opponent response
    // (prevents selecting brittle arms that only beat weak opponent lines!)
    let nb = root.opp_actions.len().max(1);
    let best_orig_idx = action_stats
        .iter()
        .max_by(|(idx_a, a), (idx_b, b)| {
            let worst_q = |idx: usize, fallback: f32| -> f32 {
                let mut w = f32::INFINITY;
                for j in 0..nb {
                    let pv = root.pair_visits[idx * nb + j];
                    if pv > 0 {
                        let pq = root.pair_value_sum[idx * nb + j] / pv as f32;
                        if pq < w {
                            w = pq;
                        }
                    }
                }
                if w.is_finite() { w } else { fallback }
            };
            let score_a = 0.72 * a.q_value
                + 0.24 * worst_q(*idx_a, a.q_value)
                + 0.03 * (a.visits as f32 / total_vis)
                + 0.01 * a.policy_prob;
            let score_b = 0.72 * b.q_value
                + 0.24 * worst_q(*idx_b, b.q_value)
                + 0.03 * (b.visits as f32 / total_vis)
                + 0.01 * b.policy_prob;
            score_a.total_cmp(&score_b)
        })
        .map(|(idx, _)| *idx)
        .unwrap_or(0);

    let chosen_commands = root.my_actions[best_orig_idx].commands.clone();
    let root_value = action_stats
        .iter()
        .find(|(idx, _)| *idx == best_orig_idx)
        .map(|(_, s)| s.q_value)
        .unwrap_or(0.5);

    // Sort root_actions descending by visits then Q for clean explainability
    action_stats.sort_by(|(_, a), (_, b)| {
        b.visits
            .cmp(&a.visits)
            .then_with(|| b.q_value.total_cmp(&a.q_value))
    });
    let chosen_sorted_idx = action_stats
        .iter()
        .position(|(orig_idx, _)| *orig_idx == best_orig_idx)
        .unwrap_or(0);
    let root_actions: Vec<SmMctsActionStat> =
        action_stats.into_iter().map(|(_, s)| s).collect();

    // Extract Principal Variation following the most-visited expanded joint pair down the tree
    let mut pv = Vec::new();
    let mut cur = 0usize;
    while cur < arena.len() {
        let node = &arena[cur];
        if node.terminal_value.is_some()
            || node.my_actions.is_empty()
            || node.opp_actions.is_empty()
        {
            break;
        }
        // Prefer the most-visited joint pair `(i, j)` that has an expanded child; fallback to max marginals
        let (best_i, best_j, next_child) = node
            .children
            .iter()
            .filter_map(|(&(i, j), chs)| {
                let top_c = *chs.iter().max_by_key(|&&c| arena[c].visits)?;
                let cell_v = node.pair_visits[i * node.opp_actions.len().max(1) + j];
                Some((i, j, top_c, cell_v, arena[top_c].visits))
            })
            .max_by_key(|&(_, _, _, cv, chv)| (chv, cv))
            .map(|(i, j, c, _, _)| (i, j, Some(c)))
            .unwrap_or_else(|| {
                let bi = (0..node.my_actions.len())
                    .max_by_key(|&i| node.my_visits[i])
                    .unwrap_or(0);
                let bj = (0..node.opp_actions.len())
                    .max_by_key(|&j| node.opp_visits[j])
                    .unwrap_or(0);
                (bi, bj, None)
            });

        let q = if node.my_visits[best_i] > 0 {
            node.my_value_sum[best_i] / node.my_visits[best_i] as f32
        } else {
            0.5
        };
        pv.push(PrincipalVariationStep {
            depth: node.depth,
            turn: node.turn,
            my_source_tag: node.my_actions[best_i].source_tag.clone(),
            opp_source_tag: node.opp_actions[best_j].source_tag.clone(),
            expected_value: q,
            visits: node.visits,
        });
        let Some(next_idx) = next_child else {
            break;
        };
        cur = next_idx;
    }

    SmMctsSearchResult {
        side,
        turn: root.turn,
        algorithm: cfg.algorithm,
        iterations_completed: iterations,
        nodes_created: arena.len(),
        elapsed_us,
        root_value,
        chosen_index: chosen_sorted_idx,
        chosen_commands,
        root_actions,
        principal_variation: pv,
    }
}

// ============================================================================
// Rich Multi-Factor 10v10 Tactical Leaf Evaluator (`V_heur(s) -> [0.0, 1.0]`)
// ============================================================================

/// Exact terminal outcome (`1.0` win, `0.0` loss, `0.5` draw) if battle has concluded.
pub fn terminal_win_value(engine: &BattleEngine, side: BattleSide) -> Option<f32> {
    match engine.phase() {
        game_core::battle::BattlePhase::Finished { winner } => Some(match winner {
            Some(w) if w == side => 1.0,
            Some(_) => 0.0,
            None => 0.5,
        }),
        _ => None,
    }
}

/// Fast, rich tactical leaf value estimator for 10v10 combat (`V_heur(s) ∈ (0.0, 1.0)`).
///
/// Captures all 7 core tactical dimensions:
/// 1. Alive heroes (role-weighted) & survival threshold
/// 2. Effective HP (`hp + shield`) with non-linear danger-zone penalty (`< 35% HP`)
/// 3. Rage economy & major-artifact breakpoints (`>= 125` / `>= 150` on Jishi/Lingxu)
/// 4. Remaining 5-pet reserve summon pool & live pet board control
/// 5. Remaining medicine capacity (10-use cap) & MP sustain
/// 6. Control/debuff lock states (`seal_both`, `seal_magic`, `anti_heal`, `resting`)
/// 7. Active team tempo buffs (`ally_all_spd_up`, `ally_spd_up`, `patk_pdef_up`, `matk_mdef_up`, wards)
pub fn evaluate_leaf_value(engine: &BattleEngine, side: BattleSide) -> f32 {
    if let Some(term) = terminal_win_value(engine, side) {
        return term;
    }
    let opp = opposite_side(side);
    let my_score = evaluate_side_tactical_strength(engine, side);
    let opp_score = evaluate_side_tactical_strength(engine, opp);
    let diff = my_score - opp_score;
    1.0 / (1.0 + (-diff / 340.0).exp())
}

fn evaluate_side_tactical_strength(engine: &BattleEngine, side: BattleSide) -> f32 {
    let mut score = 0.0f32;
    let mut alive_heroes = 0usize;

    for slot in 0..10u8 {
        let u_ref = UnitRef { side, slot };
        let Some(u) = engine.unit(u_ref) else {
            continue;
        };
        if !u.alive {
            continue;
        }
        let max_hp = u.stats.hp.max(1) as f32;
        let hp_pct = (u.hp as f32 / max_hp).clamp(0.0, 1.0);
        let shield_pct = (u.shield as f32 / max_hp).min(0.45);
        let mp_pct = if u.stats.mp > 0 {
            (u.mp as f32 / u.stats.mp as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };

        if !u.is_pet {
            alive_heroes += 1;
            let role_base = match u.class_id {
                Some(ClassId::Jishi) => 165.0,
                Some(ClassId::Lingxu) => 155.0,
                Some(ClassId::Tianjian) => 152.0,
                Some(ClassId::Xuanlei) => 150.0,
                None => 125.0,
            };
            // Concave HP curve penalizes low-HP heroes vulnerable to 1-turn execution
            let hp_value = hp_pct.sqrt() * 105.0 + shield_pct * 65.0;
            let danger_pen = if hp_pct < 0.35 { -28.0 } else { 0.0 };

            // Rage economy + major-artifact breakpoint bonus on supports/healers
            let mut rage_val = (u.rage as f32).min(150.0) * 0.16;
            if matches!(u.class_id, Some(ClassId::Jishi | ClassId::Lingxu)) {
                if u.rage >= 150 {
                    rage_val += 22.0;
                } else if u.rage >= 125 {
                    rage_val += 11.0;
                }
            }

            // Remaining 5-pet reserve pool & medicine budget
            let alive_reserves = u.pet_roster.iter().filter(|e| !e.defeated).count();
            let remaining_summons = 5usize
                .saturating_sub(u.summons_used as usize)
                .min(alive_reserves);
            let reserve_val = remaining_summons as f32 * 9.0;
            let med_rem = MAX_BATTLE_MEDICINES.saturating_sub(u.medicine_tracker.battle_used);
            let med_val = (med_rem as f32) * 1.4;
            let mp_pen = if mp_pct < 0.18 { -22.0 } else { 0.0 };

            // Statuses & permanent/multi-turn team tempo buffs
            let mut status_val = 0.0f32;
            if is_sealed_all(&u.statuses) {
                status_val -= 48.0;
            } else if is_any_sealed(&u.statuses) {
                status_val -= 34.0;
            }
            if is_resting(&u.statuses) {
                status_val -= 24.0;
            }
            if is_anti_heal(&u.statuses) {
                status_val -= if hp_pct < 0.60 { 30.0 } else { 22.0 };
            }
            if is_phys_immune(&u.statuses) {
                status_val += 20.0;
            }
            if has_status(&u.statuses, "ally_all_spd_up") {
                status_val += 22.0;
            }
            if has_status(&u.statuses, "ally_spd_up") {
                status_val += 16.0;
            }
            if has_status(&u.statuses, "patk_pdef_up") {
                status_val += 18.0;
            }
            if has_status(&u.statuses, "matk_mdef_up") {
                status_val += 16.0;
            }
            if has_status(&u.statuses, "magic_dmg_reduce")
                || has_status(&u.statuses, "phys_dmg_reduce_and_shield")
            {
                status_val += 18.0;
            }
            if has_status(&u.statuses, "enemy_all_patk_down") {
                status_val -= 10.0;
            }

            score += role_base + hp_value + danger_pen + rage_val + reserve_val + med_val + mp_pen + status_val;
        } else {
            // Active front-row summon pet contribution (calibrated to ~0.7x fully-geared hero presence)
            let pet_base = 60.0 + hp_pct * 44.0 + shield_pct * 26.0;
            let stealth_val = if u.is_stealthed() { 12.0 } else { 0.0 };
            let taunt_val = if u.is_taunting() { 16.0 } else { 0.0 };
            let anti_heal_pen = if is_anti_heal(&u.statuses) { -14.0 } else { 0.0 };
            score += pet_base + stealth_val + taunt_val + anti_heal_pen;
        }
    }

    if alive_heroes == 0 {
        score -= 1500.0;
    }
    score
}

// ============================================================================
// Bandit Distribution Helpers
// ============================================================================

fn rm_distribution(
    regrets: &[f32],
    cands: &[JointTeamCandidate],
    gamma: f32,
) -> Vec<f32> {
    let n = regrets.len().max(1);
    let pos_sum: f32 = regrets.iter().map(|&r| r.max(0.0)).sum();
    let g = gamma.clamp(0.02, 0.50);
    (0..n)
        .map(|i| {
            let prior = cands.get(i).map_or(1.0 / n as f32, |c| c.prior_prob);
            let rm_p = if pos_sum > 1e-6 {
                regrets[i].max(0.0) / pos_sum
            } else {
                prior
            };
            (1.0 - g) * rm_p + g * prior
        })
        .collect()
}

fn exp3_distribution(
    log_weights: &[f32],
    cands: &[JointTeamCandidate],
    gamma: f32,
) -> Vec<f32> {
    let n = log_weights.len().max(1);
    let max_w = log_weights
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = log_weights
        .iter()
        .map(|&w| (w - max_w).clamp(-20.0, 0.0).exp())
        .collect();
    let sum_e: f32 = exps.iter().sum::<f32>().max(1e-9);
    let g = gamma.clamp(0.02, 0.50);
    (0..n)
        .map(|i| {
            let prior = cands.get(i).map_or(1.0 / n as f32, |c| c.prior_prob);
            (1.0 - g) * (exps[i] / sum_e) + g * prior
        })
        .collect()
}

fn select_puct_arm(
    parent_visits: u32,
    arm_visits: &[u32],
    arm_value_sum: &[f32],
    cands: &[JointTeamCandidate],
    c_puct: f32,
) -> usize {
    let sqrt_n = ((parent_visits as f32) + 1.0).sqrt();
    let mut best_idx = 0usize;
    let mut best_score = f32::NEG_INFINITY;
    for i in 0..cands.len() {
        let n_i = arm_visits[i];
        let q = if n_i > 0 {
            arm_value_sum[i] / n_i as f32
        } else {
            0.52 // slight optimistic prior before first visit
        };
        let u = c_puct * cands[i].prior_prob * sqrt_n / (1.0 + n_i as f32);
        let s = q + u;
        if s > best_score {
            best_score = s;
            best_idx = i;
        }
    }
    best_idx
}

fn sample_categorical(probs: &[f32], rng: &mut DeterministicRng) -> usize {
    let total: f32 = probs.iter().sum::<f32>().max(1e-9);
    let mut draw = rng.gen_f32() * total;
    for (i, &p) in probs.iter().enumerate() {
        if draw <= p {
            return i;
        }
        draw -= p;
    }
    probs.len().saturating_sub(1)
}

// ============================================================================
// `game_ai::BattlePolicy` Adapter for `SmMctsSolver`
// ============================================================================

/// Stateful `BattlePolicy` wrapper around `SmMctsSolver`, directly pluggable into
/// `FallbackGuardedPolicy`, `ArenaController`, and future Oracle / Teacher pipelines.
#[derive(Debug, Clone)]
pub struct SmMctsPolicy {
    id: String,
    cfg: SmMctsConfig,
    last_result: Option<SmMctsSearchResult>,
}

impl SmMctsPolicy {
    pub fn new(cfg: SmMctsConfig) -> Self {
        Self {
            id: format!("sm_mcts_{:?}_{}", cfg.algorithm, cfg.max_iterations).to_ascii_lowercase(),
            cfg,
            last_result: None,
        }
    }

    pub fn last_search_result(&self) -> Option<&SmMctsSearchResult> {
        self.last_result.as_ref()
    }
}

impl BattlePolicy for SmMctsPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let mut turn_cfg = self.cfg;
        if view.budget.max_duration_ms > 0 {
            turn_cfg.max_duration_ms = turn_cfg.max_duration_ms.min(view.budget.max_duration_ms);
        }
        if view.budget.max_simulations > 0 {
            turn_cfg.max_iterations = turn_cfg.max_iterations.min(view.budget.max_simulations);
        }
        turn_cfg.seed = self.cfg.seed ^ view.budget.seed;

        let res = SmMctsSolver::search(view.engine, view.data, view.side, &turn_cfg);

        // Compute marginal per-unit action probabilities aggregated across root π_MCTS
        let mut decisions = Vec::with_capacity(res.chosen_commands.len());
        for &(actor, ref cmd) in &res.chosen_commands {
            let mut marginals: Vec<(TurnCommand, f32, f32)> = Vec::new();
            for stat in &res.root_actions {
                if let Some((_, c)) = stat.candidate.commands.iter().find(|(u, _)| *u == actor) {
                    if let Some(entry) = marginals.iter_mut().find(|(ec, _, _)| ec == c) {
                        entry.1 += stat.policy_prob;
                        entry.2 = entry.2.max(stat.q_value);
                    } else {
                        marginals.push((c.clone(), stat.policy_prob, stat.q_value));
                    }
                }
            }
            marginals.sort_by(|a, b| b.1.total_cmp(&a.1));
            let action_probs: Vec<ActionProb> = marginals
                .into_iter()
                .take(6)
                .map(|(c, p, q)| ActionProb {
                    command: c,
                    probability: p,
                    q_value: Some(q),
                })
                .collect();
            let reason = res
                .root_actions
                .get(res.chosen_index)
                .map(|s| s.candidate.source_tag.clone())
                .unwrap_or_else(|| "sm_mcts_best".into());

            decisions.push(UnitPolicyDecision {
                actor,
                command: cmd.clone(),
                score: res.root_value * 100.0,
                reason,
                action_probs,
            });
        }

        let out = TeamPolicyOutput {
            policy_id: self.id.clone(),
            decisions,
            value_estimate: Some(res.root_value),
            elapsed_us: res.elapsed_us,
            fallback_triggered: false,
            illegal_repairs: 0,
        };
        self.last_result = Some(res);
        out
    }
}
