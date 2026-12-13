//! Neural-Guided Simultaneous-Move MCTS (`NeuralSmMctsSolver`),
//! Fog-of-War Neural IS-MCTS (`NeuralIsMctsSolver`), MuZero-Style Reanalyze
//! (`reanalyze_trajectories_with_neural_mcts`), and Time-Strength Scaling Curve
//! Evaluation (`evaluate_neural_mcts_scaling_curve`).
//!
//! Combines the trained Entity-Skill Transformer (`XamodelRuntime`, prior policy `P_θ` +
//! value head `V_θ`) with pure-Rust simultaneous-move game-tree search:
//! - Replaces heuristic prior ordering with neural policy log-probabilities `log π_θ(a | o)`
//!   and injects the direct autoregressive 10-unit neural candidate into the root pool.
//! - Replaces high-variance heuristic rollouts with neural value evaluation `V_θ(o)` plus
//!   per-node CRN leaf value caching, enabling 48-sim realtime play (<80 ms/turn) and
//!   512-sim deep optimal-solution search in pure Rust.
//! - Strictly zero hidden-state leakage: every backbone forward pass uses `extract_partial_obs`
//!   and fair re-seeded `BattleEngine::clone_for_fair_simulation`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use game_ai::{
    ActionProb, BattlePolicy, CombatProfile, DecisionBudget, PartialBattleView, StrategyConfig,
    TeamDecisionPlanner, TeamPolicyOutput, UnitPolicyDecision, UtilityBattlePolicy,
};
use game_core::battle::{
    opposite_side, BattleEngine, BattleInitState, BattlePhase, BattleUnitInit, StatusEffect,
};
use game_core::{
    generate_pet, ArtifactInstance, ArtifactLoadout, BattlePetEntry, DeterministicRng,
};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

use crate::dataset::ingest::ShardFormat;
use crate::dataset::schema::{
    compute_unit_legal_mask, extract_partial_obs, read_bincode_shard, write_bincode_shard,
    ActionCandidateScore, BattleTrajectory, DatasetError, FogOfWarTracker, JointTeamAction,
    OmniscientState, PartialObsState, PolicySource,
};
use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::ml::{
    encode_partial_obs, BackboneFeatures, EncodedStateTensors, NeuralCombatPolicy,
    NeuralPolicyMode, SemanticCatalog, XamodelRuntime, ENTITY_DIM, NUM_ENTITY_TOKENS,
};
use crate::search::is_mcts::{IsMctsSearchResult, OpponentBeliefTracker};
use crate::search::legal::{JointActionProposer, JointTeamCandidate, ProposalConfig};
use crate::search::puzzles::{evaluate_puzzle_suite_with_factory, PuzzleBenchmarkReport};
use crate::search::sm_mcts::{
    evaluate_leaf_value, terminal_win_value, BanditAlgorithm, PrincipalVariationStep,
    SmMctsActionStat, SmMctsConfig, SmMctsPolicy, SmMctsSearchResult,
};

// ============================================================================
// Shared Thread-Safe Neural Guidance Context
// ============================================================================

/// Reusable `Send + Sync` neural guidance handle shared across tree nodes,
/// multi-world IS-MCTS threads, and parallel Reanalyze/Benchmark workers.
#[derive(Clone)]
pub struct NeuralGuidanceContext {
    pub runtime: Arc<XamodelRuntime>,
    pub catalog: Arc<SemanticCatalog>,
    pub catalog_flat: Arc<Vec<f32>>,
}

impl NeuralGuidanceContext {
    pub fn from_runtime(runtime: Arc<XamodelRuntime>, data: &GameData) -> Self {
        let catalog = SemanticCatalog::compile(data);
        let catalog_flat = catalog.feature_matrix_flat();
        Self {
            runtime,
            catalog: Arc::new(catalog),
            catalog_flat: Arc::new(catalog_flat),
        }
    }

    pub fn from_model_path(model_path: &Path, data: &GameData) -> Result<Self, String> {
        let rt = Arc::new(XamodelRuntime::load(model_path)?);
        Ok(Self::from_runtime(rt, data))
    }

    /// Encode strictly zero-leakage partial observation and run the shared Entity-Skill backbone.
    pub fn encode_and_forward(
        &self,
        engine: &BattleEngine,
        side: BattleSide,
    ) -> (PartialObsState, EncodedStateTensors, BackboneFeatures) {
        let mut fog = FogOfWarTracker::new(side);
        let obs = extract_partial_obs(engine, side, &mut fog);
        let tensors = encode_partial_obs(&obs);
        let feat = self.runtime.forward_partial_backbone(
            &tensors.global_ctx,
            &tensors.entities,
            &tensors.bench_pets,
            &self.catalog_flat,
        );
        (obs, tensors, feat)
    }

    /// Evaluate win probability in `[0.0, 1.0]` for `side` using neural `V_θ(o)` + auxiliary reward
    /// head grounded by deterministic board state (zero rollouts required!).
    pub fn evaluate_state_value(
        &self,
        engine: &BattleEngine,
        side: BattleSide,
        neural_value_weight: f32,
    ) -> f32 {
        if let Some(tv) = terminal_win_value(engine, side) {
            return tv;
        }
        let (_, _, feat) = self.encode_and_forward(engine, side);
        self.blend_feature_value(engine, side, &feat, neural_value_weight)
    }

    #[inline]
    fn blend_feature_value(
        &self,
        engine: &BattleEngine,
        side: BattleSide,
        feat: &BackboneFeatures,
        neural_value_weight: f32,
    ) -> f32 {
        let v_nn = (0.5 * (feat.value_partial + 1.0)).clamp(0.0, 1.0);
        let aux_r = feat.aux_pred.get(5).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        let v_aux = 0.5 * (aux_r + 1.0);
        let v_neural = 0.82 * v_nn + 0.18 * v_aux;
        let w = neural_value_weight.clamp(0.0, 1.0);
        if w >= 0.999 {
            v_neural
        } else {
            let v_leaf = evaluate_leaf_value(engine, side);
            (w * v_neural + (1.0 - w) * v_leaf).clamp(0.0, 1.0)
        }
    }

    /// Decode a greedy 10-unit speed-ordered Direct-AR neural team plan directly from `feat`.
    fn decode_direct_ar_candidate(
        &self,
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        obs: &PartialObsState,
        feat: &BackboneFeatures,
        order_slots: &[usize],
    ) -> Option<JointTeamCandidate> {
        let mut h_coord = vec![0.0f32; feat.d_model];
        let mut commands: Vec<(UnitRef, TurnCommand)> = Vec::with_capacity(order_slots.len());
        let mut total_lp = 0.0f32;
        let mut count = 0usize;

        for &slot in order_slots {
            let slot_u8 = slot as u8;
            let uref = UnitRef {
                side,
                slot: slot_u8,
            };
            let Some(ally) = obs.ally_units.iter().find(|u| u.unit_ref.slot == slot_u8) else {
                continue;
            };
            if !ally.alive {
                continue;
            }
            let mask = compute_unit_legal_mask(engine, uref, data);
            if !mask.can_act {
                continue;
            }

            let mut cat_mask = vec![0u8; self.catalog.len()];
            let mut tgt_masks: BTreeMap<usize, [u8; NUM_ENTITY_TOKENS]> = BTreeMap::new();
            let mut cmd_map: BTreeMap<(usize, usize), TurnCommand> = BTreeMap::new();

            let mut register_cmd = |cmd: TurnCommand| {
                if let Some(enc) = self
                    .catalog
                    .encode_command(side, uref, &ally.artifacts, &cmd)
                {
                    if enc.catalog_idx < cat_mask.len() && enc.target_entity_idx < NUM_ENTITY_TOKENS
                    {
                        cat_mask[enc.catalog_idx] = 1;
                        let tm = tgt_masks
                            .entry(enc.catalog_idx)
                            .or_insert([0u8; NUM_ENTITY_TOKENS]);
                        tm[enc.target_entity_idx] = 1;
                        cmd_map
                            .entry((enc.catalog_idx, enc.target_entity_idx))
                            .or_insert(cmd);
                    }
                }
            };

            for &t in &mask.legal_basic_attack_targets {
                register_cmd(TurnCommand::BasicAttack { target: t });
            }
            if mask.can_defend {
                register_cmd(TurnCommand::Defend);
            }
            for &a in &mask.legal_protect_allies {
                register_cmd(TurnCommand::Protect { ally: a });
            }
            for &s in &mask.legal_summon_slots {
                register_cmd(TurnCommand::SummonPet { loadout_slot: s });
            }
            for sk in &mask.legal_skills {
                for &t in &sk.legal_targets {
                    register_cmd(TurnCommand::UseSkill {
                        skill_id: sk.skill_id.clone(),
                        target: t,
                    });
                }
            }
            for art in &mask.legal_artifacts {
                for &t in &art.legal_targets {
                    register_cmd(TurnCommand::UseArtifact {
                        artifact_slot: art.slot,
                        target: t,
                    });
                }
            }
            for med in &mask.legal_medicines {
                for &t in &med.legal_targets {
                    register_cmd(TurnCommand::UseMedicine {
                        medicine_id: med.medicine_id.clone(),
                        target: t,
                    });
                }
            }

            if !cat_mask.iter().any(|&v| v != 0) {
                commands.push((uref, TurnCommand::Defend));
                continue;
            }

            let s_logits = self.runtime.skill_pointer_logits(feat, slot, &h_coord);
            let s_probs = masked_softmax_u8(&s_logits, &cat_mask);
            let chosen_cat = argmax_masked(&s_probs, &cat_mask);

            let t_logits = self
                .runtime
                .target_pointer_logits(feat, slot, &h_coord, chosen_cat);
            let t_mask = tgt_masks
                .get(&chosen_cat)
                .copied()
                .unwrap_or([0u8; NUM_ENTITY_TOKENS]);
            let t_probs = masked_softmax_u8(&t_logits, &t_mask);
            let chosen_tgt = argmax_masked(&t_probs, &t_mask);

            let cmd = cmd_map
                .get(&(chosen_cat, chosen_tgt))
                .cloned()
                .unwrap_or(TurnCommand::Defend);
            total_lp += s_probs[chosen_cat].max(1e-6).ln() + t_probs[chosen_tgt].max(1e-6).ln();
            count += 1;

            h_coord = self
                .runtime
                .update_coord_state(feat, &h_coord, chosen_cat, chosen_tgt);
            commands.push((uref, cmd));
        }

        if commands.is_empty() {
            return None;
        }
        commands.sort_by_key(|(u, _)| u.slot);
        Some(JointTeamCandidate {
            source_tag: "neural_direct_ar".to_string(),
            commands,
            prior_score: if count > 0 {
                total_lp / count as f32
            } else {
                0.0
            },
            prior_prob: 0.12,
            combo_kind: None,
        })
    }

    /// Generate legal 10-unit candidates and re-weight their priors using neural `log π_θ(a | o)`.
    /// Returns `(prioritized_candidates, node_value_estimate)`.
    #[allow(clippy::too_many_arguments)]
    pub fn propose_neural_prioritized_candidates(
        &self,
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        max_cands: usize,
        per_unit_top_k: usize,
        prior_temp: f32,
        heuristic_prior_blend: f32,
        neural_value_weight: f32,
        inject_direct_ar: bool,
        filter_noisy_softmax: bool,
        seed: u64,
    ) -> (Vec<JointTeamCandidate>, f32) {
        let (obs, tensors, feat) = self.encode_and_forward(engine, side);
        let node_val = self.blend_feature_value(engine, side, &feat, neural_value_weight);

        // Never evict structured tactical macros (pre-cleanse, turtle revive, stealth perception,
        // rage snipe): generate exactly `max_cands` macros, then optionally append `neural_direct_ar`.
        let prop_cfg = ProposalConfig {
            per_unit_top_k,
            max_joint_candidates: max_cands.max(2),
            sampling_temperature: 20.0,
            include_pre_cleanse_combos: true,
            seed,
        };
        let mut prop = JointActionProposer::propose_team_candidates(engine, data, side, &prop_cfg);
        if filter_noisy_softmax {
            let sharp: Vec<JointTeamCandidate> = prop
                .joint_candidates
                .iter()
                .filter(|c| !c.source_tag.starts_with("softmax_joint_"))
                .cloned()
                .collect();
            if !sharp.is_empty() {
                prop.joint_candidates = sharp;
            }
        }

        let order_slots = descending_speed_slots(&tensors);
        if inject_direct_ar {
            if let Some(ar_cand) =
                self.decode_direct_ar_candidate(engine, data, side, &obs, &feat, &order_slots)
            {
                let already = prop
                    .joint_candidates
                    .iter()
                    .any(|c| c.commands == ar_cand.commands);
                if !already {
                    prop.joint_candidates.push(ar_cand);
                }
            }
        }

        let mut cands = prop.joint_candidates;
        if cands.is_empty() {
            return (cands, node_val);
        }

        let mut masks_by_slot = BTreeMap::new();
        for slot in 0..10u8 {
            masks_by_slot.insert(
                slot,
                compute_unit_legal_mask(engine, UnitRef { side, slot }, data),
            );
        }

        let inv_t = 1.0 / prior_temp.max(0.2);
        let mut logits: Vec<f32> = Vec::with_capacity(cands.len());
        let mut max_logit = f32::NEG_INFINITY;
        for cand in &cands {
            let lp = self.runtime.score_joint_plan_logprob(
                &feat,
                &self.catalog,
                side,
                &obs,
                &order_slots,
                &cand.commands,
                &masks_by_slot,
            );
            let h_lp = cand.prior_prob.max(1e-4).ln();
            let combined = lp * inv_t + heuristic_prior_blend * h_lp;
            if combined > max_logit {
                max_logit = combined;
            }
            logits.push(combined);
        }

        let mut sum_e = 0.0f32;
        for l in &mut logits {
            *l = (*l - max_logit).exp();
            sum_e += *l;
        }
        let inv_sum = 1.0 / sum_e.max(1e-12);
        let floor_p = 0.025 / cands.len().max(1) as f32;
        for (cand, &p) in cands.iter_mut().zip(logits.iter()) {
            cand.prior_prob = (p * inv_sum).max(floor_p);
        }

        // Order by neural-guided prior while keeping ALL structured macros (+ optional direct_ar)
        cands.sort_by(|a, b| b.prior_prob.total_cmp(&a.prior_prob));
        let cap = if inject_direct_ar {
            max_cands.max(2) + 1
        } else {
            max_cands.max(2)
        };
        cands.truncate(cap);
        let renorm: f32 = cands.iter().map(|c| c.prior_prob).sum::<f32>().max(1e-12);
        for c in &mut cands {
            c.prior_prob /= renorm;
        }

        (cands, node_val)
    }
}

// ============================================================================
// Neural-Guided SM-MCTS Config & Solver
// ============================================================================

/// Configuration for `NeuralSmMctsSolver` covering realtime (<80ms) to deep oracle (512+ sims).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NeuralSmMctsConfig {
    pub algorithm: BanditAlgorithm,
    pub max_iterations: u32,
    pub max_duration_ms: u64,
    pub max_tree_depth: u8,
    pub root_candidates: usize,
    pub inner_candidates: usize,
    pub opp_root_candidates: usize,
    pub opp_inner_candidates: usize,
    pub per_unit_top_k: usize,
    pub exploration_gamma: f32,
    pub c_puct: f32,
    pub max_chance_children: usize,
    /// Weight on neural `V_θ(o)` (`0.0` = pure heuristic leaf, `1.0` = 100% pure neural critic).
    pub neural_value_weight: f32,
    /// Softmax temperature applied to neural `log π_θ(a | o)` priors.
    pub prior_temperature: f32,
    /// Small blend on `JointActionProposer` structural prior (`0.0` = 100% pure neural prior).
    pub heuristic_prior_blend: f32,
    /// Bounded tiebreak bonus (`[0, w]`) on root `P_θ(a)` when Q-values are nearly equal.
    pub prior_tiebreak_weight: f32,
    /// Inject greedy 10-unit Direct-AR neural plan into root candidate set if distinct.
    pub inject_direct_ar_candidate: bool,
    /// Also score opponent candidate actions with the neural network's policy prior.
    pub use_neural_opponent_priors: bool,
    /// Optional fast continuation lookahead turns (`0` = pure 1-step `V_θ`, `1` = 1-turn tactical
    /// continuation valued by `V_θ` to capture multi-turn rage-snipe / turtle-revive payoffs!).
    pub leaf_lookahead_turns: u8,
    pub seed: u64,
}

impl NeuralSmMctsConfig {
    /// **Tier 2 — Light Realtime Neural-MCTS** (`48 sims`, `<80 ms/turn` release target).
    pub const fn light_realtime(seed: u64) -> Self {
        Self {
            algorithm: BanditAlgorithm::DecoupledPuct,
            max_iterations: 48,
            max_duration_ms: 80,
            max_tree_depth: 2,
            root_candidates: 12,
            inner_candidates: 3,
            opp_root_candidates: 3,
            opp_inner_candidates: 2,
            per_unit_top_k: 5,
            exploration_gamma: 0.12,
            c_puct: 1.20,
            max_chance_children: 1,
            neural_value_weight: 0.42,
            prior_temperature: 1.6,
            heuristic_prior_blend: 0.55,
            prior_tiebreak_weight: 0.020,
            inject_direct_ar_candidate: true,
            use_neural_opponent_priors: true,
            leaf_lookahead_turns: 1,
            seed,
        }
    }

    /// Balanced tournament preset (`128 sims`, ~45-110 ms in release).
    pub const fn standard(seed: u64) -> Self {
        Self {
            algorithm: BanditAlgorithm::DecoupledPuct,
            max_iterations: 128,
            max_duration_ms: 240,
            max_tree_depth: 2,
            root_candidates: 13,
            inner_candidates: 4,
            opp_root_candidates: 4,
            opp_inner_candidates: 2,
            per_unit_top_k: 5,
            exploration_gamma: 0.14,
            c_puct: 1.25,
            max_chance_children: 2,
            neural_value_weight: 0.42,
            prior_temperature: 1.6,
            heuristic_prior_blend: 0.55,
            prior_tiebreak_weight: 0.020,
            inject_direct_ar_candidate: true,
            use_neural_opponent_priors: true,
            leaf_lookahead_turns: 1,
            seed,
        }
    }

    /// **Tier 3 — Deep Optimal-Solution Oracle** (`512 sims`, 3x chance branching + 3-turn neural foresight).
    pub const fn deep_oracle(seed: u64) -> Self {
        Self {
            algorithm: BanditAlgorithm::DecoupledPuct,
            max_iterations: 512,
            max_duration_ms: 900,
            max_tree_depth: 2,
            root_candidates: 14,
            inner_candidates: 4,
            opp_root_candidates: 3,
            opp_inner_candidates: 2,
            per_unit_top_k: 5,
            exploration_gamma: 0.12,
            c_puct: 1.15,
            max_chance_children: 3,
            neural_value_weight: 0.42,
            prior_temperature: 1.6,
            heuristic_prior_blend: 0.55,
            prior_tiebreak_weight: 0.020,
            inject_direct_ar_candidate: true,
            use_neural_opponent_priors: true,
            leaf_lookahead_turns: 1,
            seed,
        }
    }
}

impl Default for NeuralSmMctsConfig {
    fn default() -> Self {
        Self::light_realtime(2026_2401)
    }
}

struct NeuralSmNode {
    engine: BattleEngine,
    depth: u8,
    turn: u16,
    terminal_value: Option<f32>,
    initial_value: f32,
    my_actions: Vec<JointTeamCandidate>,
    opp_actions: Vec<JointTeamCandidate>,

    visits: u32,
    my_visits: Vec<u32>,
    my_value_sum: Vec<f32>,
    opp_visits: Vec<u32>,
    opp_value_sum: Vec<f32>,

    my_regrets: Vec<f32>,
    opp_regrets: Vec<f32>,
    my_strategy_sum: Vec<f32>,
    opp_strategy_sum: Vec<f32>,
    my_exp3_weights: Vec<f32>,
    opp_exp3_weights: Vec<f32>,

    pair_visits: Vec<u32>,
    pair_value_sum: Vec<f32>,

    chance_seeds: Vec<u64>,
    children: BTreeMap<(usize, usize), Vec<usize>>,
    /// Per-node horizon leaf value cache keyed by `(my_idx, opp_idx, crn_slot)` so neural `V_θ`
    /// is evaluated once per unique state-chance outcome instead of repeatedly!
    leaf_cache: BTreeMap<(usize, usize, usize), f32>,
}

impl NeuralSmNode {
    fn new(
        engine: BattleEngine,
        data: &GameData,
        guidance: &NeuralGuidanceContext,
        my_side: BattleSide,
        depth: u8,
        cfg: &NeuralSmMctsConfig,
        node_seed: u64,
    ) -> Self {
        let turn = engine.turn();
        let terminal_value = terminal_win_value(&engine, my_side);
        if let Some(tv) = terminal_value {
            return Self {
                engine,
                depth,
                turn,
                terminal_value,
                initial_value: tv,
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
                leaf_cache: BTreeMap::new(),
            };
        }

        let opp_side = opposite_side(my_side);
        let my_max = if depth == 0 {
            cfg.root_candidates.max(2)
        } else {
            cfg.inner_candidates.max(2)
        };
        let opp_max = if depth == 0 {
            cfg.opp_root_candidates.max(2)
        } else {
            cfg.opp_inner_candidates.max(2)
        };

        // At depth 0 (root) score BOTH sides with neural policy priors `P_θ`; at inner nodes
        // keep expansion ultra-fast by evaluating `my_side` neural backbone once and using sharp
        // structural proposals for the opponent (cuts inner-node latency by >4x!).
        let (my_actions, initial_value) = guidance.propose_neural_prioritized_candidates(
            &engine,
            data,
            my_side,
            my_max,
            if depth == 0 {
                cfg.per_unit_top_k
            } else {
                cfg.per_unit_top_k.min(4)
            },
            cfg.prior_temperature,
            cfg.heuristic_prior_blend,
            cfg.neural_value_weight,
            cfg.inject_direct_ar_candidate && depth == 0,
            depth > 0,
            node_seed ^ 0xA11A_11CE,
        );

        let opp_actions = if cfg.use_neural_opponent_priors && depth == 0 {
            let (oa, _) = guidance.propose_neural_prioritized_candidates(
                &engine,
                data,
                opp_side,
                opp_max,
                cfg.per_unit_top_k.min(4),
                cfg.prior_temperature,
                cfg.heuristic_prior_blend,
                cfg.neural_value_weight,
                false,
                true,
                node_seed ^ 0xB22B_22DF,
            );
            oa
        } else {
            let pcfg = ProposalConfig {
                per_unit_top_k: cfg.per_unit_top_k.min(3),
                max_joint_candidates: opp_max,
                sampling_temperature: 16.0,
                include_pre_cleanse_combos: depth == 0,
                seed: node_seed ^ 0xB22B_22DF,
            };
            let mut prop = JointActionProposer::propose_team_candidates(&engine, data, opp_side, &pcfg);
            let sharp: Vec<JointTeamCandidate> = prop
                .joint_candidates
                .iter()
                .filter(|c| !c.source_tag.starts_with("softmax_joint_"))
                .cloned()
                .collect();
            if !sharp.is_empty() {
                prop.joint_candidates = sharp;
            }
            prop.joint_candidates
        };

        let na = my_actions.len();
        let nb = opp_actions.len();
        let mut seed_rng = DeterministicRng::new(node_seed ^ 0xC33C_33E1);
        let num_chance = cfg.max_chance_children.max(2) + 2;
        let chance_seeds = (0..num_chance).map(|_| seed_rng.next_u64()).collect();

        Self {
            engine,
            depth,
            turn,
            terminal_value: None,
            initial_value,
            my_actions,
            opp_actions,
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
            leaf_cache: BTreeMap::new(),
        }
    }

    fn select_joint_indices(
        &self,
        cfg: &NeuralSmMctsConfig,
        rng: &mut DeterministicRng,
    ) -> (usize, usize, Vec<f32>, Vec<f32>) {
        let na = self.my_actions.len();
        let nb = self.opp_actions.len();
        match cfg.algorithm {
            BanditAlgorithm::RegretMatching => {
                let pa = regret_matching_dist(
                    &self.my_regrets,
                    &self.my_actions,
                    cfg.exploration_gamma,
                );
                let pb = regret_matching_dist(
                    &self.opp_regrets,
                    &self.opp_actions,
                    cfg.exploration_gamma,
                );
                let i = sample_categorical(&pa, rng);
                let j = sample_categorical(&pb, rng);
                (i, j, pa, pb)
            }
            BanditAlgorithm::Exp3Uct => {
                let pa = exp3_dist(&self.my_exp3_weights, &self.my_actions, cfg.exploration_gamma);
                let pb = exp3_dist(&self.opp_exp3_weights, &self.opp_actions, cfg.exploration_gamma);
                let i = sample_categorical(&pa, rng);
                let j = sample_categorical(&pb, rng);
                (i, j, pa, pb)
            }
            BanditAlgorithm::DecoupledPuct => {
                let parent_sqrt = ((self.visits as f32) + 1.0).sqrt();
                let mut best_i = 0usize;
                let mut best_sa = f32::NEG_INFINITY;
                for i in 0..na {
                    let v = self.my_visits[i];
                    let q = if v > 0 {
                        self.my_value_sum[i] / v as f32
                    } else {
                        self.initial_value
                    };
                    let u = cfg.c_puct * self.my_actions[i].prior_prob * parent_sqrt
                        / (1.0 + v as f32);
                    let score = q + u;
                    if score > best_sa {
                        best_sa = score;
                        best_i = i;
                    }
                }
                let mut best_j = 0usize;
                let mut best_sb = f32::NEG_INFINITY;
                for j in 0..nb {
                    let v = self.opp_visits[j];
                    let q = if v > 0 {
                        self.opp_value_sum[j] / v as f32
                    } else {
                        1.0 - self.initial_value
                    };
                    let u = cfg.c_puct * self.opp_actions[j].prior_prob * parent_sqrt
                        / (1.0 + v as f32);
                    let score = q + u;
                    if score > best_sb {
                        best_sb = score;
                        best_j = j;
                    }
                }
                let mut pa = vec![0.0; na];
                let mut pb = vec![0.0; nb];
                if na > 0 {
                    pa[best_i] = 1.0;
                }
                if nb > 0 {
                    pb[best_j] = 1.0;
                }
                (best_i, best_j, pa, pb)
            }
        }
    }

    fn update_stats(
        &mut self,
        i: usize,
        j: usize,
        pa: &[f32],
        pb: &[f32],
        val_my: f32,
        cfg: &NeuralSmMctsConfig,
    ) {
        let nb = self.opp_actions.len().max(1);
        let val_opp = 1.0 - val_my;

        self.visits = self.visits.saturating_add(1);
        if i < self.my_visits.len() {
            self.my_visits[i] = self.my_visits[i].saturating_add(1);
            self.my_value_sum[i] += val_my;
        }
        if j < self.opp_visits.len() {
            self.opp_visits[j] = self.opp_visits[j].saturating_add(1);
            self.opp_value_sum[j] += val_opp;
        }
        let pidx = i * nb + j;
        if pidx < self.pair_visits.len() {
            self.pair_visits[pidx] = self.pair_visits[pidx].saturating_add(1);
            self.pair_value_sum[pidx] += val_my;
        }

        match cfg.algorithm {
            BanditAlgorithm::RegretMatching => {
                let na = self.my_actions.len();
                for alt_i in 0..na {
                    let pv = self.pair_visits[alt_i * nb + j];
                    let cf_val = if alt_i == i {
                        val_my
                    } else if pv > 0 {
                        self.pair_value_sum[alt_i * nb + j] / pv as f32
                    } else if self.my_visits[alt_i] > 0 {
                        self.my_value_sum[alt_i] / self.my_visits[alt_i] as f32
                    } else {
                        self.initial_value
                    };
                    self.my_regrets[alt_i] = (self.my_regrets[alt_i] + (cf_val - val_my)).max(0.0);
                }
                for alt_j in 0..self.opp_actions.len() {
                    let pv = self.pair_visits[i * nb + alt_j];
                    let cf_opp = if alt_j == j {
                        val_opp
                    } else if pv > 0 {
                        1.0 - (self.pair_value_sum[i * nb + alt_j] / pv as f32)
                    } else if self.opp_visits[alt_j] > 0 {
                        self.opp_value_sum[alt_j] / self.opp_visits[alt_j] as f32
                    } else {
                        1.0 - self.initial_value
                    };
                    self.opp_regrets[alt_j] =
                        (self.opp_regrets[alt_j] + (cf_opp - val_opp)).max(0.0);
                }
                for (acc, &p) in self.my_strategy_sum.iter_mut().zip(pa.iter()) {
                    *acc += p;
                }
                for (acc, &p) in self.opp_strategy_sum.iter_mut().zip(pb.iter()) {
                    *acc += p;
                }
            }
            BanditAlgorithm::Exp3Uct => {
                let na = self.my_actions.len().max(1) as f32;
                let eta = (cfg.exploration_gamma / na).clamp(0.02, 0.25);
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

/// Pure-Rust AlphaZero/MuZero-style Neural-Guided Simultaneous-Move MCTS solver.
pub struct NeuralSmMctsSolver;

impl NeuralSmMctsSolver {
    pub fn search(
        engine: &BattleEngine,
        data: &GameData,
        guidance: &NeuralGuidanceContext,
        side: BattleSide,
        cfg: &NeuralSmMctsConfig,
    ) -> SmMctsSearchResult {
        let start = Instant::now();
        let budget_us = cfg.max_duration_ms.saturating_mul(1000);
        let mut rng = DeterministicRng::new(
            cfg.seed ^ ((engine.turn() as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );

        let root_sim = engine.clone_for_fair_simulation(rng.next_u64());
        let root_node = NeuralSmNode::new(root_sim, data, guidance, side, 0, cfg, rng.next_u64());

        if root_node.terminal_value.is_some() || root_node.my_actions.is_empty() {
            let v = root_node.terminal_value.unwrap_or(root_node.initial_value);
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

        let mut arena: Vec<NeuralSmNode> =
            Vec::with_capacity((cfg.max_iterations as usize).min(256) + 8);
        arena.push(root_node);

        let mut scratch = Vec::with_capacity(64);
        let mut iterations = 0u32;

        // Guarantee fair CRN paired warm-start evaluation of EVERY root arm against opponent's
        // highest-prior neural response (j = 0) before bandit focus kicks in.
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
            run_neural_iteration(
                &mut arena,
                0,
                data,
                guidance,
                side,
                cfg,
                &mut rng,
                &mut scratch,
                forced_pair,
            );
            iterations += 1;
        }

        build_neural_search_result(&arena, side, cfg, iterations, start.elapsed().as_micros() as u64)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_neural_iteration(
    arena: &mut Vec<NeuralSmNode>,
    node_idx: usize,
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    root_side: BattleSide,
    cfg: &NeuralSmMctsConfig,
    rng: &mut DeterministicRng,
    scratch: &mut Vec<shared_proto::BattleEvent>,
    forced_pair: Option<(usize, usize)>,
) -> f32 {
    if let Some(tv) = arena[node_idx].terminal_value {
        return tv;
    }
    if arena[node_idx].my_actions.is_empty() || arena[node_idx].opp_actions.is_empty() {
        return arena[node_idx].initial_value;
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
    let can_expand_deeper = depth + 1 < cfg.max_tree_depth;

    let existing_len = arena[node_idx].children.get(&(i, j)).map_or(0, |v| v.len());
    let nb = arena[node_idx].opp_actions.len().max(1);
    let pair_vis = arena[node_idx].pair_visits[i * nb + j];
    let allowed_chance = if can_expand_deeper {
        ((pair_vis as f32 + 1.0).powf(0.38).floor() as usize).clamp(1, cfg.max_chance_children.max(1))
    } else {
        0
    };

    let crn_slot = (pair_vis as usize) % arena[node_idx].chance_seeds.len().max(1);
    let paired_step_seed = arena[node_idx]
        .chance_seeds
        .get(crn_slot)
        .copied()
        .unwrap_or_else(|| rng.next_u64());

    let value = if !can_expand_deeper {
        // Horizon reached: O(1) lookup if `(i, j, crn_slot)` was already neural-evaluated!
        if let Some(&cached) = arena[node_idx].leaf_cache.get(&(i, j, crn_slot)) {
            cached
        } else {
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
            let v = evaluate_neural_leaf_with_lookahead(
                &mut sim,
                data,
                guidance,
                root_side,
                cfg,
                scratch,
            );
            arena[node_idx].leaf_cache.insert((i, j, crn_slot), v);
            v
        }
    } else if existing_len < allowed_chance {
        // Expand a brand-new chance-sampled child node; evaluate with neural value + optional
        // 1-turn tactical continuation so multi-turn rage-snipe / turtle-revive payoffs register immediately!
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
        let child_idx = arena.len();
        let child_node = NeuralSmNode::new(
            sim.clone(),
            data,
            guidance,
            root_side,
            depth + 1,
            cfg,
            paired_step_seed ^ 0xD44D_44F2,
        );
        let eval_v = if child_node.terminal_value.is_some() || cfg.leaf_lookahead_turns == 0 {
            child_node.terminal_value.unwrap_or(child_node.initial_value)
        } else {
            let mut look = sim.clone_for_fair_simulation(paired_step_seed ^ 0x51A7_7007_CAFE_BEEF);
            let v_fut = advance_lookahead_and_eval(
                &mut look,
                data,
                guidance,
                root_side,
                cfg.leaf_lookahead_turns,
                cfg.neural_value_weight,
                scratch,
            );
            0.42 * child_node.initial_value + 0.58 * v_fut
        };
        arena.push(child_node);
        arena[node_idx]
            .children
            .entry((i, j))
            .or_default()
            .push(child_idx);
        eval_v
    } else {
        // Descend into existing chance child (round-robin across realized chance branches)
        let child_idx = {
            let kids = arena[node_idx]
                .children
                .get(&(i, j))
                .expect("existing_len >= allowed_chance >= 1");
            kids[(pair_vis as usize) % kids.len()]
        };
        run_neural_iteration(
            arena,
            child_idx,
            data,
            guidance,
            root_side,
            cfg,
            rng,
            scratch,
            None,
        )
    };

    arena[node_idx].update_stats(i, j, &pa, &pb, value, cfg);
    value
}

fn build_neural_search_result(
    arena: &[NeuralSmNode],
    side: BattleSide,
    cfg: &NeuralSmMctsConfig,
    iterations: u32,
    elapsed_us: u64,
) -> SmMctsSearchResult {
    let root = &arena[0];
    let na = root.my_actions.len();
    let strat_sum: f32 = root.my_strategy_sum.iter().sum();
    let total_vis = root.visits.max(1) as f32;

    let mut action_stats: Vec<(usize, SmMctsActionStat)> = (0..na)
        .map(|i| {
            let v = root.my_visits[i];
            let q = if v > 0 {
                root.my_value_sum[i] / v as f32
            } else {
                root.initial_value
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
            let sa = 0.68 * a.q_value
                + 0.24 * worst_q(*idx_a, a.q_value)
                + 0.04 * (a.visits as f32 / total_vis)
                + 0.015 * a.policy_prob
                + cfg.prior_tiebreak_weight * a.candidate.prior_prob;
            let sb = 0.68 * b.q_value
                + 0.24 * worst_q(*idx_b, b.q_value)
                + 0.04 * (b.visits as f32 / total_vis)
                + 0.015 * b.policy_prob
                + cfg.prior_tiebreak_weight * b.candidate.prior_prob;
            sa.total_cmp(&sb)
        })
        .map(|(idx, _)| *idx)
        .unwrap_or(0);

    let chosen_commands = root.my_actions[best_orig_idx].commands.clone();
    let root_value = if root.my_visits[best_orig_idx] > 0 {
        root.my_value_sum[best_orig_idx] / root.my_visits[best_orig_idx] as f32
    } else {
        root.initial_value
    };

    // Sort root_actions with highest policy_prob / Q first and locate chosen_index
    action_stats.sort_by(|(_, a), (_, b)| {
        b.visits
            .cmp(&a.visits)
            .then_with(|| b.q_value.total_cmp(&a.q_value))
    });
    let chosen_index = action_stats
        .iter()
        .position(|(orig, _)| *orig == best_orig_idx)
        .unwrap_or(0);
    let root_actions: Vec<SmMctsActionStat> = action_stats.into_iter().map(|(_, s)| s).collect();

    let pv = extract_neural_pv(arena, cfg.max_tree_depth);

    SmMctsSearchResult {
        side,
        turn: root.turn,
        algorithm: cfg.algorithm,
        iterations_completed: iterations,
        nodes_created: arena.len(),
        elapsed_us,
        root_value,
        chosen_index,
        chosen_commands,
        root_actions,
        principal_variation: pv,
    }
}

fn extract_neural_pv(arena: &[NeuralSmNode], max_depth: u8) -> Vec<PrincipalVariationStep> {
    let mut pv = Vec::new();
    let mut cur = 0usize;
    for _ in 0..max_depth {
        let node = &arena[cur];
        if node.my_actions.is_empty() || node.opp_actions.is_empty() || node.visits == 0 {
            break;
        }
        let best_i = node
            .my_visits
            .iter()
            .enumerate()
            .max_by_key(|&(_, v)| *v)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        let best_j = node
            .opp_visits
            .iter()
            .enumerate()
            .max_by_key(|&(_, v)| *v)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        let nb = node.opp_actions.len().max(1);
        let pv_vis = node.pair_visits[best_i * nb + best_j];
        let exp_v = if pv_vis > 0 {
            node.pair_value_sum[best_i * nb + best_j] / pv_vis as f32
        } else if node.my_visits[best_i] > 0 {
            node.my_value_sum[best_i] / node.my_visits[best_i] as f32
        } else {
            node.initial_value
        };
        pv.push(PrincipalVariationStep {
            depth: node.depth,
            turn: node.turn,
            my_source_tag: node.my_actions[best_i].source_tag.clone(),
            opp_source_tag: node.opp_actions[best_j].source_tag.clone(),
            expected_value: exp_v,
            visits: pv_vis.max(node.my_visits[best_i]),
        });
        if let Some(kids) = node.children.get(&(best_i, best_j)) {
            if let Some(&next_idx) = kids.iter().max_by_key(|&&k| arena[k].visits) {
                cur = next_idx;
                continue;
            }
        }
        break;
    }
    pv
}

// ============================================================================
// Fog-of-War Neural-Guided IS-MCTS Solver & BattlePolicy Adapter
// ============================================================================

/// Configuration for multi-world Fog-of-War Neural IS-MCTS.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NeuralIsMctsConfig {
    pub num_worlds: usize,
    pub parallel_worlds: bool,
    pub per_world_mcts: NeuralSmMctsConfig,
    pub seed: u64,
}

impl NeuralIsMctsConfig {
    pub const fn fast_fog(seed: u64) -> Self {
        let mut inner = NeuralSmMctsConfig::light_realtime(seed);
        inner.max_iterations = 24;
        inner.max_duration_ms = 90;
        inner.max_chance_children = 1;
        Self {
            num_worlds: 4,
            parallel_worlds: true,
            per_world_mcts: inner,
            seed,
        }
    }

    pub const fn deep_oracle(seed: u64) -> Self {
        let mut inner = NeuralSmMctsConfig::deep_oracle(seed);
        inner.max_iterations = 128;
        inner.max_duration_ms = 500;
        Self {
            num_worlds: 4,
            parallel_worlds: true,
            per_world_mcts: inner,
            seed,
        }
    }
}

/// Multi-world Information-Set Neural-MCTS strictly obeying zero hidden-state leakage.
pub struct NeuralIsMctsSolver;

impl NeuralIsMctsSolver {
    pub fn search(
        engine: &BattleEngine,
        data: &GameData,
        guidance: &NeuralGuidanceContext,
        side: BattleSide,
        belief: &OpponentBeliefTracker,
        cfg: &NeuralIsMctsConfig,
    ) -> IsMctsSearchResult {
        let start = Instant::now();
        let w_count = cfg.num_worlds.max(1);
        let turn = engine.turn();

        let mut active_belief = belief.clone();
        if active_belief.unit_beliefs.is_empty() {
            active_belief.init_from_public_board(engine);
        }

        let run_world = |w: usize| -> SmMctsSearchResult {
            let w_seed = cfg
                .seed
                .wrapping_add((w as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9))
                ^ ((turn as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let world_eng = active_belief.sample_determinized_world(engine, data, w_seed);
            let mut inner_cfg = cfg.per_world_mcts;
            inner_cfg.seed = w_seed ^ 0x51A7_0001;
            NeuralSmMctsSolver::search(&world_eng, data, guidance, side, &inner_cfg)
        };

        let world_runs: Vec<SmMctsSearchResult> = if cfg.parallel_worlds && w_count > 1 {
            (0..w_count).into_par_iter().map(run_world).collect()
        } else {
            (0..w_count).map(run_world).collect()
        };

        struct AggEntry {
            stat: SmMctsActionStat,
            weighted_q_sum: f32,
            pi_sum: f32,
            worlds_seen: usize,
            min_q: f32,
        }
        let mut total_iters = 0u32;
        let mut agg: Vec<AggEntry> = Vec::new();
        for wr in &world_runs {
            total_iters = total_iters.saturating_add(wr.iterations_completed);
            for act in &wr.root_actions {
                if act.visits == 0 {
                    continue;
                }
                if let Some(ex) = agg
                    .iter_mut()
                    .find(|e| e.stat.candidate.commands == act.candidate.commands)
                {
                    ex.stat.visits = ex.stat.visits.saturating_add(act.visits);
                    ex.weighted_q_sum += act.q_value * act.visits as f32;
                    ex.pi_sum += act.policy_prob;
                    ex.worlds_seen += 1;
                    if act.q_value < ex.min_q {
                        ex.min_q = act.q_value;
                    }
                } else {
                    agg.push(AggEntry {
                        stat: act.clone(),
                        weighted_q_sum: act.q_value * act.visits as f32,
                        pi_sum: act.policy_prob,
                        worlds_seen: 1,
                        min_q: act.q_value,
                    });
                }
            }
        }

        let wf = w_count as f32;
        let mut stats: Vec<(SmMctsActionStat, f32)> = agg
            .into_iter()
            .map(|mut e| {
                let mean_q = e.weighted_q_sum / e.stat.visits.max(1) as f32;
                let support = e.worlds_seen as f32 / wf;
                let shrunk_q = support * mean_q + (1.0 - support) * 0.45;
                e.stat.q_value = shrunk_q;
                e.stat.policy_prob = e.pi_sum / wf;
                let robust = 0.72 * shrunk_q + 0.25 * e.min_q + 0.03 * e.stat.policy_prob;
                (e.stat, robust)
            })
            .collect();

        stats.sort_by(|a, b| b.1.total_cmp(&a.1));
        let norm_pi: f32 = stats.iter().map(|(s, _)| s.policy_prob).sum::<f32>().max(1e-12);
        for (s, _) in &mut stats {
            s.policy_prob /= norm_pi;
        }

        let chosen = stats.first().map(|(s, _)| s.clone());
        let expected_value = chosen.as_ref().map(|s| s.q_value).unwrap_or(0.5);
        let worst_world_value = world_runs
            .iter()
            .map(|r| r.root_value)
            .fold(f32::INFINITY, f32::min);
        let chosen_commands = chosen
            .as_ref()
            .map(|s| s.candidate.commands.clone())
            .unwrap_or_default();
        let chosen_source_tag = chosen
            .as_ref()
            .map(|s| s.candidate.source_tag.clone())
            .unwrap_or_else(|| "empty".to_string());

        IsMctsSearchResult {
            side,
            turn,
            worlds_sampled: w_count,
            total_iterations: total_iters,
            elapsed_us: start.elapsed().as_micros() as u64,
            expected_value,
            worst_world_value: if worst_world_value.is_finite() {
                worst_world_value
            } else {
                expected_value
            },
            chosen_commands,
            chosen_source_tag,
            aggregated_actions: stats.into_iter().map(|(s, _)| s).collect(),
        }
    }
}

/// `game_ai::BattlePolicy` adapter powered by `NeuralSmMctsSolver` or `NeuralIsMctsSolver`.
#[derive(Clone)]
pub struct NeuralMctsPolicy {
    id: String,
    guidance: NeuralGuidanceContext,
    sm_cfg: NeuralSmMctsConfig,
    is_cfg: Option<NeuralIsMctsConfig>,
    belief: Option<OpponentBeliefTracker>,
}

impl NeuralMctsPolicy {
    pub fn sm_mcts(
        id: impl Into<String>,
        guidance: NeuralGuidanceContext,
        cfg: NeuralSmMctsConfig,
    ) -> Self {
        Self {
            id: id.into(),
            guidance,
            sm_cfg: cfg,
            is_cfg: None,
            belief: None,
        }
    }

    pub fn is_mcts(
        id: impl Into<String>,
        guidance: NeuralGuidanceContext,
        cfg: NeuralIsMctsConfig,
    ) -> Self {
        Self {
            id: id.into(),
            guidance,
            sm_cfg: cfg.per_world_mcts,
            is_cfg: Some(cfg),
            belief: None,
        }
    }
}

impl BattlePolicy for NeuralMctsPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let side = view.side;
        if let Some(mut is_cfg) = self.is_cfg {
            is_cfg.seed = view.budget.seed ^ (view.engine.turn() as u64 * 0x9E37_79B9);
            if self.belief.is_none() {
                let mut b = OpponentBeliefTracker::new(side);
                b.init_from_public_board(view.engine);
                self.belief = Some(b);
            }
            let belief = self.belief.as_ref().unwrap();
            let res = NeuralIsMctsSolver::search(
                view.engine,
                view.data,
                &self.guidance,
                side,
                belief,
                &is_cfg,
            );
            let decisions = res
                .chosen_commands
                .into_iter()
                .map(|(actor, cmd)| UnitPolicyDecision {
                    actor,
                    command: cmd,
                    score: res.expected_value,
                    reason: format!("neural_is_mcts({})", res.chosen_source_tag),
                    action_probs: vec![],
                })
                .collect();
            return TeamPolicyOutput {
                policy_id: self.id.clone(),
                decisions,
                value_estimate: Some(res.expected_value),
                elapsed_us: res.elapsed_us,
                fallback_triggered: false,
                illegal_repairs: 0,
            };
        }

        let mut cfg = self.sm_cfg;
        if view.budget.max_duration_ms > 0 {
            cfg.max_duration_ms = cfg.max_duration_ms.min(view.budget.max_duration_ms);
        }
        cfg.seed = view.budget.seed ^ (view.engine.turn() as u64 * 0x9E37_79B9);
        let res = NeuralSmMctsSolver::search(view.engine, view.data, &self.guidance, side, &cfg);
        let chosen_tag = res
            .root_actions
            .get(res.chosen_index)
            .map(|a| a.candidate.source_tag.clone())
            .unwrap_or_else(|| "neural_sm_mcts".to_string());
        let decisions = res
            .chosen_commands
            .into_iter()
            .map(|(actor, cmd)| {
                let mut probs = Vec::new();
                for st in res.root_actions.iter().take(4) {
                    if let Some((_, c)) = st.candidate.commands.iter().find(|(u, _)| *u == actor) {
                        if let Some(ex) = probs.iter_mut().find(|ap: &&mut ActionProb| ap.command == *c)
                        {
                            ex.probability += st.policy_prob;
                        } else {
                            probs.push(ActionProb {
                                command: c.clone(),
                                probability: st.policy_prob,
                                q_value: Some(st.q_value),
                            });
                        }
                    }
                }
                UnitPolicyDecision {
                    actor,
                    command: cmd,
                    score: res.root_value,
                    reason: format!("neural_sm_mcts({chosen_tag})"),
                    action_probs: probs,
                }
            })
            .collect();

        TeamPolicyOutput {
            policy_id: self.id.clone(),
            decisions,
            value_estimate: Some(res.root_value),
            elapsed_us: res.elapsed_us,
            fallback_triggered: false,
            illegal_repairs: 0,
        }
    }
}

// ============================================================================
// Exact BattleEngine Reconstruction from OmniscientState (for Reanalyze & Oracle)
// ============================================================================

/// Reconstruct a playable deterministic `BattleEngine` snapshot directly from an `OmniscientState`.
/// Preserves exact HP/MP/Rage/Shield/Alive/Statuses/Artifacts/Cooldowns/Bench Pets/Medicines.
pub fn reconstruct_engine_from_omniscient(
    omni: &OmniscientState,
    context: BattleContext,
    seed: u64,
    data: &GameData,
) -> Result<BattleEngine, String> {
    let mut unit_inits = Vec::with_capacity(omni.units.len());
    for u in &omni.units {
        let mut artifacts = ArtifactLoadout::new();
        for (a_idx, a) in u.artifacts.iter().enumerate() {
            let inst = ArtifactInstance {
                item_id: (u.unit_ref.slot as u64) * 100 + a_idx as u64 + 1,
                artifact_id: a.artifact_id.clone(),
                grade: a.grade,
                charges: a.charges,
                max_charges: a.max_charges,
                equipped_slot: Some(a.slot),
            };
            let _ = artifacts.equip(data, inst, a.slot as usize);
        }

        let mut init = if u.is_pet {
            BattleUnitInit::pet(u.unit_ref, u.name.clone(), "pet", u.stats).with_pet_meta(
                u.pet_archetype_id
                    .clone()
                    .unwrap_or_else(|| "pet_yunling".to_string()),
                u.pet_traits.clone(),
            )
        } else {
            BattleUnitInit::hero(
                u.unit_ref,
                u.name.clone(),
                u.class_id.unwrap_or(game_data::ClassId::Tianjian),
                "hero",
                u.stats,
            )
        };
        init.initial_hp = Some(if u.alive { u.hp.max(1) } else { 0 });
        init.initial_mp = Some(u.mp);
        init.initial_rage = u.rage;
        init.initial_shield = u.shield;
        init.initial_statuses = u
            .statuses
            .iter()
            .cloned()
            .map(StatusEffect::from_view)
            .collect();
        init.artifacts = artifacts;
        // Leave `pet_roster` empty during `BattleEngine::new` so `auto_deploy_starter_pets`
        // does not overwrite already-present active front-row pets!
        init.pet_roster = Vec::new();
        unit_inits.push(init);
    }

    let mut b_init = BattleInitState::new(omni.battle_id, context, seed, unit_inits);
    b_init.max_turns = omni.turn.saturating_add(25).max(30);
    let mut engine = BattleEngine::new(b_init, data).map_err(|e| format!("{e}"))?;

    // Hydrate exact live runtime fields (pet roster, cooldowns, survive_fatal, blessed_revive, medicines, talents)
    let mut pet_rng = DeterministicRng::new(seed ^ 0x5EED_9E75);
    for u in &omni.units {
        if let Some(live) = engine.unit_mut(u.unit_ref) {
            live.hp = u.hp;
            live.mp = u.mp;
            live.rage = u.rage;
            live.max_rage = u.max_rage;
            live.shield = u.shield;
            live.alive = u.alive;
            live.survive_fatal_available = u.survive_fatal_available;
            live.pet_blessed_revive_available = u.pet_blessed_revive_available;
            live.summons_used = u.summons_used;
            live.active_pet_loadout_slot = u.active_pet_loadout_slot;
            live.skill_cooldowns = u.skill_cooldowns.clone();
            live.seal_dr_stacks = u.seal_dr_stacks;
            live.medicine_tracker.battle_used = u.medicines_used;
            if let Some(sb) = live.skill_build.as_mut() {
                sb.allocations = u.talents.clone();
            }
            live.pet_roster = u
                .pet_roster
                .iter()
                .enumerate()
                .filter_map(|(pi, bp)| {
                    let pid = (u.unit_ref.slot as u64 + 1) * 1000 + pi as u64 + 1;
                    let pet =
                        generate_pet(data, pid, &bp.archetype_id, bp.grade, &mut pet_rng).ok()?;
                    let mut entry = BattlePetEntry::new(bp.loadout_slot, pet);
                    entry.deployed_once = bp.deployed_once;
                    entry.defeated = bp.defeated;
                    Some(entry)
                })
                .collect();
        }
    }

    Ok(engine)
}

// ============================================================================
// MuZero-Style Neural-MCTS Reanalyze Pipeline
// ============================================================================

/// Configuration for MuZero-style offline trajectory Reanalyze using `NeuralSmMctsSolver`.
#[derive(Debug, Clone)]
pub struct NeuralReanalyzeConfig {
    pub in_dir: std::path::PathBuf,
    pub out_dir: std::path::PathBuf,
    pub mcts_cfg: NeuralSmMctsConfig,
    pub max_battles: usize,
    pub turn_stride: usize,
    pub format: ShardFormat,
}

/// Quantitative audit measuring how Neural-MCTS Reanalyze upgrades historical trajectory targets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralReanalyzeReport {
    pub model_label: String,
    pub mcts_iterations: u32,
    pub battles_reanalyzed: usize,
    pub turns_reanalyzed: usize,
    pub unit_steps_reanalyzed: usize,
    pub elapsed_secs: f64,
    pub old_mean_policy_entropy_nats: f64,
    pub new_mean_policy_entropy_nats: f64,
    pub mean_kl_new_vs_old_nats: f64,
    pub top1_action_upgrade_rate_pct: f64,
    pub mean_abs_value_shift: f64,
    pub output_shards: Vec<String>,
}

impl NeuralReanalyzeReport {
    pub fn render_markdown(&self) -> String {
        format!(
            "# XianArena Neural-MCTS MuZero Reanalyze 报告 (`{}`)\n\n\
             - **搜索配置**: `NeuralSmMctsSolver` (`{} sims` / 神经先验 `P_θ` + 神经价值 `V_θ`)\n\
             - **再精炼规模**: `{}` 场对局 | `{}` 回合 | **`{}` 条单单位决策步** | 耗时 `{:.2}s`\n\
             - **策略分布升级 (`π_old -> π_new`)**: 平均熵 `{:.3} -> {:.3} nats` | 平均 `KL(π_new || π_old)` **`{:.3} nats`** | Top-1 动作改写率 **`{:.2}%`**\n\
             - **价值目标校准**: 平均 `|V_new - V_old|` **`{:.4}`**（已全部写回 `policy_dist` 与 `search_value_estimate`，可直接对接 `xianarena export-tensors`）\n",
            self.model_label,
            self.mcts_iterations,
            self.battles_reanalyzed,
            self.turns_reanalyzed,
            self.unit_steps_reanalyzed,
            self.elapsed_secs,
            self.old_mean_policy_entropy_nats,
            self.new_mean_policy_entropy_nats,
            self.mean_kl_new_vs_old_nats,
            self.top1_action_upgrade_rate_pct,
            self.mean_abs_value_shift,
        )
    }
}

/// Run real `NeuralSmMctsSolver` offline Reanalyze across historical trajectory shards,
/// producing refined `(π_new, Q_new, V_new)` targets closer to Nash equilibrium.
pub fn reanalyze_trajectories_with_neural_mcts(
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    model_label: &str,
    cfg: &NeuralReanalyzeConfig,
) -> Result<NeuralReanalyzeReport, DatasetError> {
    let t0 = Instant::now();
    fs::create_dir_all(&cfg.out_dir)?;

    let mut shard_files: Vec<std::path::PathBuf> = fs::read_dir(&cfg.in_dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .map(|ext| ext == "xatrj" || ext == "bin" || ext == "jsonl")
                .unwrap_or(false)
        })
        .collect();
    shard_files.sort();
    if shard_files.is_empty() {
        return Err(DatasetError::InvalidShard(format!(
            "no trajectory shards (.xatrj/.bin/.jsonl) found in {}",
            cfg.in_dir.display()
        )));
    }

    let mut loaded: Vec<BattleTrajectory> = Vec::new();
    'outer: for sf in &shard_files {
        let ext = sf.extension().and_then(|s| s.to_str()).unwrap_or("");
        let trajs = if ext == "xatrj" || ext == "bin" {
            read_bincode_shard(sf)?
        } else {
            let content = fs::read_to_string(sf)?;
            let mut v = Vec::new();
            for line in content.lines() {
                if !line.trim().is_empty() {
                    v.push(BattleTrajectory::from_jsonl_line(line)?);
                }
            }
            v
        };
        for traj in trajs {
            loaded.push(traj);
            if cfg.max_battles > 0 && loaded.len() >= cfg.max_battles {
                break 'outer;
            }
        }
    }

    let stride = cfg.turn_stride.max(1);
    struct TrajAudit {
        traj: BattleTrajectory,
        turns: usize,
        units: usize,
        old_ent_sum: f64,
        new_ent_sum: f64,
        kl_sum: f64,
        changed_top1: usize,
        val_shift_sum: f64,
        val_count: usize,
    }

    let results: Vec<TrajAudit> = loaded
        .into_par_iter()
        .enumerate()
        .map(|(b_idx, mut traj)| {
            let mut turns = 0usize;
            let mut units = 0usize;
            let mut old_ent_sum = 0.0f64;
            let mut new_ent_sum = 0.0f64;
            let mut kl_sum = 0.0f64;
            let mut changed_top1 = 0usize;
            let mut val_shift_sum = 0.0f64;
            let mut val_count = 0usize;

            let new_src = PolicySource::Hybrid {
                label: format!("neural_sm_mcts_reanalyze_{}sims", cfg.mcts_cfg.max_iterations),
            };
            traj.policy_team_a = new_src.clone();
            traj.policy_team_b = new_src.clone();

            let total_steps = traj.steps.len();
            for (s_idx, step) in traj.steps.iter_mut().enumerate() {
                if s_idx % stride != 0 && s_idx + 1 != total_steps {
                    continue;
                }
                let step_seed = cfg.mcts_cfg.seed
                    ^ ((b_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                    ^ ((s_idx as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
                let Ok(eng) = reconstruct_engine_from_omniscient(
                    &step.omniscient,
                    traj.context.clone(),
                    step_seed,
                    data,
                ) else {
                    continue;
                };

                let mut m_cfg = cfg.mcts_cfg;
                m_cfg.seed = step_seed;
                let res_a =
                    NeuralSmMctsSolver::search(&eng, data, guidance, BattleSide::TeamA, &m_cfg);
                m_cfg.seed = step_seed ^ 0xA5A5_5A5A;
                let res_b =
                    NeuralSmMctsSolver::search(&eng, data, guidance, BattleSide::TeamB, &m_cfg);

                let new_va = (2.0 * res_a.root_value - 1.0).clamp(-1.0, 1.0);
                let new_vb = (2.0 * res_b.root_value - 1.0).clamp(-1.0, 1.0);
                let old_va = step
                    .value_team_a
                    .search_value_estimate
                    .unwrap_or(step.value_team_a.discounted_return);
                let old_vb = step
                    .value_team_b
                    .search_value_estimate
                    .unwrap_or(step.value_team_b.discounted_return);
                val_shift_sum += (new_va - old_va).abs() as f64 + (new_vb - old_vb).abs() as f64;
                val_count += 2;
                step.value_team_a.search_value_estimate = Some(new_va);
                step.value_team_b.search_value_estimate = Some(new_vb);

                for (joint, res) in [
                    (&mut step.action_team_a, &res_a),
                    (&mut step.action_team_b, &res_b),
                ] {
                    let (u_cnt, oe, ne, kl, chg) =
                        apply_reanalyzed_search_to_joint(joint, &new_src, res);
                    units += u_cnt;
                    old_ent_sum += oe;
                    new_ent_sum += ne;
                    kl_sum += kl;
                    changed_top1 += chg;
                }
                turns += 1;
            }

            TrajAudit {
                traj,
                turns,
                units,
                old_ent_sum,
                new_ent_sum,
                kl_sum,
                changed_top1,
                val_shift_sum,
                val_count,
            }
        })
        .collect();

    let ext = match cfg.format {
        ShardFormat::Bincode => "xatrj",
        ShardFormat::Jsonl => "jsonl",
    };
    let out_shard_name = format!("reanalyzed_shard_0000.{ext}");
    let out_shard_path = cfg.out_dir.join(&out_shard_name);

    let mut out_trajs = Vec::with_capacity(results.len());
    let mut battles_reanalyzed = 0usize;
    let mut turns_reanalyzed = 0usize;
    let mut unit_steps_reanalyzed = 0usize;
    let mut old_ent_sum = 0.0f64;
    let mut new_ent_sum = 0.0f64;
    let mut kl_sum = 0.0f64;
    let mut changed_top1 = 0usize;
    let mut val_shift_sum = 0.0f64;
    let mut val_count = 0usize;

    for r in results {
        out_trajs.push(r.traj);
        battles_reanalyzed += 1;
        turns_reanalyzed += r.turns;
        unit_steps_reanalyzed += r.units;
        old_ent_sum += r.old_ent_sum;
        new_ent_sum += r.new_ent_sum;
        kl_sum += r.kl_sum;
        changed_top1 += r.changed_top1;
        val_shift_sum += r.val_shift_sum;
        val_count += r.val_count;
    }

    match cfg.format {
        ShardFormat::Bincode => {
            write_bincode_shard(&out_shard_path, &out_trajs)?;
        }
        ShardFormat::Jsonl => {
            let mut buf = String::new();
            for t in &out_trajs {
                buf.push_str(&t.to_jsonl_line()?);
                buf.push('\n');
            }
            fs::write(&out_shard_path, buf)?;
        }
    }

    let u_denom = unit_steps_reanalyzed.max(1) as f64;
    let report = NeuralReanalyzeReport {
        model_label: model_label.to_string(),
        mcts_iterations: cfg.mcts_cfg.max_iterations,
        battles_reanalyzed,
        turns_reanalyzed,
        unit_steps_reanalyzed,
        elapsed_secs: t0.elapsed().as_secs_f64(),
        old_mean_policy_entropy_nats: old_ent_sum / u_denom,
        new_mean_policy_entropy_nats: new_ent_sum / u_denom,
        mean_kl_new_vs_old_nats: kl_sum / u_denom,
        top1_action_upgrade_rate_pct: (changed_top1 as f64 / u_denom) * 100.0,
        mean_abs_value_shift: val_shift_sum / val_count.max(1) as f64,
        output_shards: vec![out_shard_name],
    };

    fs::write(
        cfg.out_dir.join("reanalyze_report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    fs::write(
        cfg.out_dir.join("reanalyze_report.md"),
        report.render_markdown(),
    )?;

    Ok(report)
}

fn apply_reanalyzed_search_to_joint(
    joint: &mut JointTeamAction,
    new_source: &PolicySource,
    res: &SmMctsSearchResult,
) -> (usize, f64, f64, f64, usize) {
    joint.policy_source = new_source.clone();
    let mut cnt = 0usize;
    let mut old_ent_sum = 0.0f64;
    let mut new_ent_sum = 0.0f64;
    let mut kl_sum = 0.0f64;
    let mut changed = 0usize;

    for dec in &mut joint.decisions {
        let old_chosen = dec.chosen.clone();
        let old_dist = dec.policy_dist.clone();
        let new_chosen = res
            .chosen_commands
            .iter()
            .find(|(u, _)| *u == dec.unit_ref)
            .map(|(_, c)| c.clone())
            .unwrap_or_else(|| old_chosen.clone());

        let new_dist = marginalize_unit_policy(dec.unit_ref, &new_chosen, &res.root_actions);

        // Compute entropy & KL(π_new || π_old)
        let old_ent = policy_entropy(&old_dist);
        let new_ent = policy_entropy(&new_dist);
        let kl = policy_kl(&new_dist, &old_dist, &old_chosen);

        if new_chosen != old_chosen {
            changed += 1;
        }
        dec.chosen = new_chosen;
        dec.policy_dist = new_dist;

        old_ent_sum += old_ent;
        new_ent_sum += new_ent;
        kl_sum += kl;
        cnt += 1;
    }

    (cnt, old_ent_sum, new_ent_sum, kl_sum, changed)
}

fn marginalize_unit_policy(
    actor: UnitRef,
    chosen: &TurnCommand,
    root_stats: &[SmMctsActionStat],
) -> Vec<ActionCandidateScore> {
    let mut acc: Vec<(TurnCommand, f32, f32, f32)> = Vec::new();
    for st in root_stats {
        if let Some((_, c)) = st.candidate.commands.iter().find(|(u, _)| *u == actor) {
            if let Some(ex) = acc.iter_mut().find(|(cmd, _, _, _)| cmd == c) {
                ex.1 += st.policy_prob;
                ex.2 += st.q_value * st.policy_prob;
                ex.3 += st.policy_prob;
            } else {
                acc.push((
                    c.clone(),
                    st.policy_prob,
                    st.q_value * st.policy_prob,
                    st.policy_prob,
                ));
            }
        }
    }
    if acc.is_empty() {
        return vec![ActionCandidateScore {
            command: chosen.clone(),
            prob: 1.0,
            q_value: Some(0.5),
        }];
    }
    acc.sort_by(|a, b| b.1.total_cmp(&a.1));
    acc.truncate(6);
    let total: f32 = acc.iter().map(|x| x.1).sum::<f32>().max(1e-9);
    acc.into_iter()
        .map(|(cmd, p, qp, w)| ActionCandidateScore {
            command: cmd,
            prob: p / total,
            q_value: Some(if w > 1e-6 { qp / w } else { 0.5 }),
        })
        .collect()
}

fn policy_entropy(dist: &[ActionCandidateScore]) -> f64 {
    if dist.is_empty() {
        return 0.0;
    }
    let mut h = 0.0f64;
    for d in dist {
        let p = (d.prob as f64).clamp(1e-9, 1.0);
        h -= p * p.ln();
    }
    h
}

fn policy_kl(
    new_dist: &[ActionCandidateScore],
    old_dist: &[ActionCandidateScore],
    old_chosen: &TurnCommand,
) -> f64 {
    let mut kl = 0.0f64;
    for nd in new_dist {
        let p = (nd.prob as f64).clamp(1e-6, 1.0);
        let q = if !old_dist.is_empty() {
            old_dist
                .iter()
                .find(|od| od.command == nd.command)
                .map(|od| od.prob as f64)
                .unwrap_or(0.02)
        } else if nd.command == *old_chosen {
            0.90
        } else {
            0.02
        }
        .clamp(1e-4, 1.0);
        kl += p * (p / q).ln();
    }
    kl.max(0.0)
}

// ============================================================================
// Time-Strength Scaling Curve & 60-Puzzle Benchmark Evaluator
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScalingMatchupSummary {
    pub agent_a: String,
    pub agent_b: String,
    pub battles: usize,
    pub wins_a: usize,
    pub wins_b: usize,
    pub draws: usize,
    pub winrate_a_pct: f64,
    pub elo_delta_a: f64,
    pub avg_latency_a_ms: f64,
    pub avg_latency_b_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScalingTierEntry {
    pub tier_id: String,
    pub label: String,
    pub simulations: u32,
    pub avg_turn_latency_ms: f64,
    pub p95_turn_latency_ms: f64,
    pub relative_elo: f64,
    pub puzzle_top1_pct: f64,
    pub puzzle_mean_q_loss: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralMctsScalingReport {
    pub model_path: String,
    pub battles_per_matchup: usize,
    pub elapsed_secs: f64,
    pub tiers: Vec<ScalingTierEntry>,
    pub matchups: Vec<ScalingMatchupSummary>,
    pub deep_puzzle_report: PuzzleBenchmarkReport,
}

impl NeuralMctsScalingReport {
    pub fn render_markdown(&self) -> String {
        let mut md = format!(
            "# XianArena Neural-Guided SM-MCTS 时间-棋力缩放曲线与最优解评测报告\n\n\
             - **基座模型**: `{}` | **每组对局**: `{}` 局 10v10 镜像 CRN | **总耗时**: `{:.2}s`\n\n\
             ## 一、三级计算预算时间-棋力缩放曲线 + 基线对照\n\n\
             | 模式 | 搜索模拟数 | 平均延迟 (ms/回合) | P95 延迟 (ms) | 相对 Elo | 60 题残局 Top-1 | 60 题平均 Q-loss |\n\
             | :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n",
            self.model_path, self.battles_per_matchup, self.elapsed_secs
        );
        for t in &self.tiers {
            md.push_str(&format!(
                "| **{}** (`{}`) | {} | {:.2} ms | {:.2} ms | **{:.1}** | **{:.2}%** | **`{:.4}`** |\n",
                t.label,
                t.tier_id,
                t.simulations,
                t.avg_turn_latency_ms,
                t.p95_turn_latency_ms,
                t.relative_elo,
                t.puzzle_top1_pct,
                t.puzzle_mean_q_loss
            ));
        }

        md.push_str(
            "\n## 二、10v10 镜像 CRN 实盘对抗矩阵\n\n\
             | 对局双方 (A vs B) | 局数 | 胜/负/平 | A 胜率 | A 相对 Elo 差 | A/B 均耗 (ms) |\n\
             | :--- | :---: | :---: | :---: | :---: | :---: |\n",
        );
        for m in &self.matchups {
            md.push_str(&format!(
                "| `{}` vs `{}` | {} | {}/{}/{} | **{:.2}%** | `{:+.1}` | {:.2} / {:.2} |\n",
                m.agent_a,
                m.agent_b,
                m.battles,
                m.wins_a,
                m.wins_b,
                m.draws,
                m.winrate_a_pct,
                m.elo_delta_a,
                m.avg_latency_a_ms,
                m.avg_latency_b_ms
            ));
        }

        md.push_str("\n## 三、深度最优解模式（Deep Neural-MCTS 512 sims）60 题分维度命中率\n\n");
        md.push_str("| 战术维度 | 题数 | Top-1 命中率 | 平均 Q-loss |\n| :--- | :---: | :---: | :---: |\n");
        for cat in &self.deep_puzzle_report.categories {
            md.push_str(&format!(
                "| {} | {} | **{:.2}%** ({}/{}) | `{:.4}` |\n",
                cat.label, cat.count, cat.top1_hit_rate_pct, cat.top1_hits, cat.count, cat.mean_q_loss
            ));
        }
        md
    }
}

#[derive(Clone, Copy)]
enum BenchAgentKind {
    CalibratedUtility,
    PureNeuralDirect,
    HeuristicSmMcts,
    NeuralMctsLight,
    NeuralMctsDeep,
}

impl BenchAgentKind {
    fn id(self) -> &'static str {
        match self {
            Self::CalibratedUtility => "calibrated_utility",
            Self::PureNeuralDirect => "pure_neural_direct",
            Self::HeuristicSmMcts => "heuristic_sm_mcts",
            Self::NeuralMctsLight => "neural_mcts_light",
            Self::NeuralMctsDeep => "neural_mcts_deep",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::CalibratedUtility => "校准规则 UtilityAI",
            Self::PureNeuralDirect => "纯神经网络直出 (<10ms)",
            Self::HeuristicSmMcts => "纯启发式 SM-MCTS (96 sims)",
            Self::NeuralMctsLight => "轻量神经引导 SM-MCTS (48 sims)",
            Self::NeuralMctsDeep => "深度最优解 Neural-MCTS (512 sims)",
        }
    }

    fn sims(self, light_sims: u32, deep_sims: u32) -> u32 {
        match self {
            Self::CalibratedUtility | Self::PureNeuralDirect => 0,
            Self::HeuristicSmMcts => 96,
            Self::NeuralMctsLight => light_sims,
            Self::NeuralMctsDeep => deep_sims,
        }
    }
}

fn make_bench_policy(
    kind: BenchAgentKind,
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    light_sims: u32,
    deep_sims: u32,
    seed: u64,
) -> Box<dyn BattlePolicy> {
    match kind {
        BenchAgentKind::CalibratedUtility => Box::new(UtilityBattlePolicy::new(
            "calibrated",
            StrategyConfig::calibrated(CombatProfile::GuildWarAllIn),
        )),
        BenchAgentKind::PureNeuralDirect => Box::new(NeuralCombatPolicy::new(
            "pure_neural_direct",
            Arc::clone(&guidance.runtime),
            data,
            NeuralPolicyMode::NeuralMacroRerank,
        )),
        BenchAgentKind::HeuristicSmMcts => Box::new(SmMctsPolicy::new(
            SmMctsConfig::fast_realtime(seed),
        )),
        BenchAgentKind::NeuralMctsLight => {
            let mut cfg = NeuralSmMctsConfig::light_realtime(seed);
            cfg.max_iterations = light_sims;
            Box::new(NeuralMctsPolicy::sm_mcts(
                "neural_mcts_light",
                guidance.clone(),
                cfg,
            ))
        }
        BenchAgentKind::NeuralMctsDeep => {
            let mut cfg = NeuralSmMctsConfig::deep_oracle(seed);
            cfg.max_iterations = deep_sims;
            Box::new(NeuralMctsPolicy::sm_mcts(
                "neural_mcts_deep",
                guidance.clone(),
                cfg,
            ))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_mirror_crn_matchup(
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    kind_a: BenchAgentKind,
    kind_b: BenchAgentKind,
    light_sims: u32,
    deep_sims: u32,
    battles: usize,
    seed: u64,
) -> (ScalingMatchupSummary, Vec<f64>, Vec<f64>) {
    let pairs = (battles / 2).max(1);
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    struct PairOut {
        wins_a: usize,
        wins_b: usize,
        draws: usize,
        lat_a_ms: Vec<f64>,
        lat_b_ms: Vec<f64>,
    }

    let outs: Vec<PairOut> = (0..pairs)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let pair_seed = seed.wrapping_add((p as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut wins_a = 0usize;
            let mut wins_b = 0usize;
            let mut draws = 0usize;
            let mut lat_a_ms = Vec::new();
            let mut lat_b_ms = Vec::new();

            for swapped in [false, true] {
                let specs = comp.build_team_specs(GearTierPreset::PotentialLv8);
                let mut units = Vec::with_capacity(10);
                for (slot, spec) in specs.iter().enumerate() {
                    let s = pair_seed.wrapping_add(slot as u64 * 97 + 1);
                    units.push(
                        build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s)
                            .expect("build TeamA")
                            .unit_init,
                    );
                    units.push(
                        build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s)
                            .expect("build TeamB")
                            .unit_init,
                    );
                }
                let mut init = BattleInitState::new(
                    (p as u64) * 2 + u64::from(swapped),
                    BattleContext::GuildWar {
                        war_epoch: 1,
                        map_id: "M08".into(),
                    },
                    pair_seed,
                    units,
                );
                init.max_turns = 28;
                let mut engine = BattleEngine::new(init, data).expect("engine");
                let mut pa = make_bench_policy(
                    if swapped { kind_b } else { kind_a },
                    data,
                    guidance,
                    light_sims,
                    deep_sims,
                    pair_seed ^ 0x1111,
                );
                let mut pb = make_bench_policy(
                    if swapped { kind_a } else { kind_b },
                    data,
                    guidance,
                    light_sims,
                    deep_sims,
                    pair_seed ^ 0x2222,
                );
                let mut scratch = Vec::with_capacity(64);
                for _ in 0..28 {
                    if engine.is_finished() {
                        break;
                    }
                    let turn = engine.turn();
                    let budget_a = DecisionBudget {
                        max_duration_ms: 1200,
                        max_simulations: deep_sims,
                        seed: pair_seed ^ (turn as u64 * 17 + 1),
                    };
                    let budget_b = DecisionBudget {
                        max_duration_ms: 1200,
                        max_simulations: deep_sims,
                        seed: pair_seed ^ (turn as u64 * 19 + 2),
                    };
                    let out_a = pa.decide_team_turn(&PartialBattleView::new(
                        &engine,
                        data,
                        BattleSide::TeamA,
                        budget_a,
                    ));
                    let out_b = pb.decide_team_turn(&PartialBattleView::new(
                        &engine,
                        data,
                        BattleSide::TeamB,
                        budget_b,
                    ));
                    if swapped {
                        lat_b_ms.push(out_a.elapsed_us as f64 / 1000.0);
                        lat_a_ms.push(out_b.elapsed_us as f64 / 1000.0);
                    } else {
                        lat_a_ms.push(out_a.elapsed_us as f64 / 1000.0);
                        lat_b_ms.push(out_b.elapsed_us as f64 / 1000.0);
                    }
                    for d in out_a.decisions {
                        let _ = engine.submit_command(d.actor, d.command);
                    }
                    for d in out_b.decisions {
                        let _ = engine.submit_command(d.actor, d.command);
                    }
                    if engine.resolve_turn_headless(data, &mut scratch).is_err() {
                        break;
                    }
                }
                let a_side = if swapped {
                    BattleSide::TeamB
                } else {
                    BattleSide::TeamA
                };
                let winner = match engine.phase() {
                    BattlePhase::Finished { winner } => winner,
                    _ => None,
                };
                match winner {
                    Some(w) if w == a_side => wins_a += 1,
                    Some(_) => wins_b += 1,
                    None => {
                        let v = evaluate_leaf_value(&engine, a_side);
                        if v > 0.52 {
                            wins_a += 1;
                        } else if v < 0.48 {
                            wins_b += 1;
                        } else {
                            draws += 1;
                        }
                    }
                }
            }
            PairOut {
                wins_a,
                wins_b,
                draws,
                lat_a_ms,
                lat_b_ms,
            }
        })
        .collect();

    let mut wins_a = 0usize;
    let mut wins_b = 0usize;
    let mut draws = 0usize;
    let mut all_a = Vec::new();
    let mut all_b = Vec::new();
    for o in outs {
        wins_a += o.wins_a;
        wins_b += o.wins_b;
        draws += o.draws;
        all_a.extend(o.lat_a_ms);
        all_b.extend(o.lat_b_ms);
    }
    let total = (wins_a + wins_b + draws).max(1) as f64;
    let wr = (wins_a as f64 + 0.5 * draws as f64) / total;
    let clamped = wr.clamp(0.02, 0.98);
    let elo_delta = 400.0 * (clamped / (1.0 - clamped)).log10();
    let avg_a = all_a.iter().sum::<f64>() / all_a.len().max(1) as f64;
    let avg_b = all_b.iter().sum::<f64>() / all_b.len().max(1) as f64;

    (
        ScalingMatchupSummary {
            agent_a: kind_a.id().to_string(),
            agent_b: kind_b.id().to_string(),
            battles: wins_a + wins_b + draws,
            wins_a,
            wins_b,
            draws,
            winrate_a_pct: wr * 100.0,
            elo_delta_a: elo_delta,
            avg_latency_a_ms: avg_a,
            avg_latency_b_ms: avg_b,
        },
        all_a,
        all_b,
    )
}

/// Evaluate the full Time-Strength Scaling Curve (Pure Neural `<10ms` -> Light Neural-MCTS `48 sims`
/// -> Deep Neural-MCTS `512 sims`) plus Heuristic SM-MCTS & Calibrated UtilityAI on 10v10 Mirror CRN
/// AND the 60-Puzzle Optimal-Play Benchmark.
pub fn evaluate_neural_mcts_scaling_curve(
    data: &GameData,
    model_path: &Path,
    battles_per_matchup: usize,
    light_sims: u32,
    deep_sims: u32,
    seed: u64,
    out_dir: Option<&Path>,
) -> Result<NeuralMctsScalingReport, String> {
    let t0 = Instant::now();
    let guidance = NeuralGuidanceContext::from_model_path(model_path, data)?;

    // 1. Evaluate 60-Puzzle Tactical Benchmark across all 4 core search/neural modes
    let pz_direct = evaluate_puzzle_suite_with_factory(
        data,
        "pure_neural_direct",
        || {
            Box::new(NeuralCombatPolicy::new(
                "pure_neural_direct",
                Arc::clone(&guidance.runtime),
                data,
                NeuralPolicyMode::NeuralMacroRerank,
            ))
        },
        None,
        seed,
    );
    let pz_heur = evaluate_puzzle_suite_with_factory(
        data,
        "heuristic_sm_mcts",
        || Box::new(SmMctsPolicy::new(SmMctsConfig::fast_realtime(seed))),
        None,
        seed,
    );
    let pz_light = evaluate_puzzle_suite_with_factory(
        data,
        "neural_mcts_light",
        || {
            let mut cfg = NeuralSmMctsConfig::light_realtime(seed);
            cfg.max_iterations = light_sims;
            Box::new(NeuralMctsPolicy::sm_mcts(
                "neural_mcts_light",
                guidance.clone(),
                cfg,
            ))
        },
        None,
        seed,
    );
    let pz_deep = evaluate_puzzle_suite_with_factory(
        data,
        "neural_mcts_deep",
        || {
            let mut cfg = NeuralSmMctsConfig::deep_oracle(seed);
            cfg.max_iterations = deep_sims;
            Box::new(NeuralMctsPolicy::sm_mcts(
                "neural_mcts_deep",
                guidance.clone(),
                cfg,
            ))
        },
        None,
        seed,
    );

    // 2. Run 10v10 Mirror CRN matchups anchoring Elo progression across compute tiers
    let pairs_to_run = [
        (BenchAgentKind::NeuralMctsLight, BenchAgentKind::PureNeuralDirect),
        (BenchAgentKind::NeuralMctsDeep, BenchAgentKind::PureNeuralDirect),
        (BenchAgentKind::NeuralMctsLight, BenchAgentKind::HeuristicSmMcts),
        (BenchAgentKind::NeuralMctsDeep, BenchAgentKind::HeuristicSmMcts),
        (BenchAgentKind::NeuralMctsDeep, BenchAgentKind::NeuralMctsLight),
        (BenchAgentKind::NeuralMctsDeep, BenchAgentKind::CalibratedUtility),
        (BenchAgentKind::PureNeuralDirect, BenchAgentKind::CalibratedUtility),
    ];

    let mut matchups = Vec::with_capacity(pairs_to_run.len());
    let mut lat_samples: BTreeMap<&'static str, Vec<f64>> = BTreeMap::new();
    for (idx, &(ka, kb)) in pairs_to_run.iter().enumerate() {
        let (m, la, lb) = run_mirror_crn_matchup(
            data,
            &guidance,
            ka,
            kb,
            light_sims,
            deep_sims,
            battles_per_matchup,
            seed.wrapping_add((idx as u64 + 1) * 997),
        );
        lat_samples.entry(ka.id()).or_default().extend(la);
        lat_samples.entry(kb.id()).or_default().extend(lb);
        matchups.push(m);
    }

    // Fit consistent Bradley-Terry Elo across all observed 10v10 Mirror CRN matchups
    // anchored with `pure_neural_direct = 1500.0`.
    let agent_ids = [
        "pure_neural_direct",
        "heuristic_sm_mcts",
        "neural_mcts_light",
        "neural_mcts_deep",
        "calibrated_utility",
    ];
    let mut ratings = [1500.0f64; 5];
    for _ in 0..80 {
        let mut grad = [0.0f64; 5];
        for m in &matchups {
            let Some(ia) = agent_ids.iter().position(|&id| id == m.agent_a) else {
                continue;
            };
            let Some(ib) = agent_ids.iter().position(|&id| id == m.agent_b) else {
                continue;
            };
            let score_a = m.wins_a as f64 + 0.5 * m.draws as f64;
            let n = m.battles as f64;
            let exp_a = 1.0 / (1.0 + 10.0f64.powf((ratings[ib] - ratings[ia]) / 400.0));
            let delta = score_a - n * exp_a;
            grad[ia] += delta;
            grad[ib] -= delta;
        }
        for k in 0..5 {
            ratings[k] += 8.0 * grad[k];
        }
        let shift = 1500.0 - ratings[0];
        for r in &mut ratings {
            *r += shift;
        }
    }
    let elo_direct = ratings[0];
    let elo_heur = ratings[1];
    let elo_light = ratings[2];
    let elo_deep = ratings[3];

    let mut latency_stats = |id: &str| -> (f64, f64) {
        let Some(v) = lat_samples.get_mut(id) else {
            return (0.0, 0.0);
        };
        if v.is_empty() {
            return (0.0, 0.0);
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let p95 = v[((v.len() as f64 * 0.95).floor() as usize).min(v.len() - 1)];
        (mean, p95)
    };

    let (d_mean, d_p95) = latency_stats("pure_neural_direct");
    let (h_mean, h_p95) = latency_stats("heuristic_sm_mcts");
    let (l_mean, l_p95) = latency_stats("neural_mcts_light");
    let (dp_mean, dp_p95) = latency_stats("neural_mcts_deep");

    let tiers = vec![
        ScalingTierEntry {
            tier_id: BenchAgentKind::PureNeuralDirect.id().to_string(),
            label: BenchAgentKind::PureNeuralDirect.label().to_string(),
            simulations: BenchAgentKind::PureNeuralDirect.sims(light_sims, deep_sims),
            avg_turn_latency_ms: d_mean,
            p95_turn_latency_ms: d_p95,
            relative_elo: elo_direct,
            puzzle_top1_pct: pz_direct.top1_hit_rate_pct,
            puzzle_mean_q_loss: pz_direct.mean_q_loss,
        },
        ScalingTierEntry {
            tier_id: BenchAgentKind::HeuristicSmMcts.id().to_string(),
            label: BenchAgentKind::HeuristicSmMcts.label().to_string(),
            simulations: BenchAgentKind::HeuristicSmMcts.sims(light_sims, deep_sims),
            avg_turn_latency_ms: h_mean,
            p95_turn_latency_ms: h_p95,
            relative_elo: elo_heur,
            puzzle_top1_pct: pz_heur.top1_hit_rate_pct,
            puzzle_mean_q_loss: pz_heur.mean_q_loss,
        },
        ScalingTierEntry {
            tier_id: BenchAgentKind::NeuralMctsLight.id().to_string(),
            label: BenchAgentKind::NeuralMctsLight.label().to_string(),
            simulations: BenchAgentKind::NeuralMctsLight.sims(light_sims, deep_sims),
            avg_turn_latency_ms: l_mean,
            p95_turn_latency_ms: l_p95,
            relative_elo: elo_light,
            puzzle_top1_pct: pz_light.top1_hit_rate_pct,
            puzzle_mean_q_loss: pz_light.mean_q_loss,
        },
        ScalingTierEntry {
            tier_id: BenchAgentKind::NeuralMctsDeep.id().to_string(),
            label: BenchAgentKind::NeuralMctsDeep.label().to_string(),
            simulations: BenchAgentKind::NeuralMctsDeep.sims(light_sims, deep_sims),
            avg_turn_latency_ms: dp_mean,
            p95_turn_latency_ms: dp_p95,
            relative_elo: elo_deep,
            puzzle_top1_pct: pz_deep.top1_hit_rate_pct,
            puzzle_mean_q_loss: pz_deep.mean_q_loss,
        },
    ];

    let report = NeuralMctsScalingReport {
        model_path: model_path.display().to_string(),
        battles_per_matchup,
        elapsed_secs: t0.elapsed().as_secs_f64(),
        tiers,
        matchups,
        deep_puzzle_report: pz_deep,
    };

    if let Some(dir) = out_dir {
        fs::create_dir_all(dir).map_err(|e| format!("create dir failed: {e}"))?;
        let j = serde_json::to_string_pretty(&report).map_err(|e| format!("json: {e}"))?;
        fs::write(dir.join("scaling_curve_report.json"), j)
            .map_err(|e| format!("write json: {e}"))?;
        fs::write(dir.join("scaling_curve_report.md"), report.render_markdown())
            .map_err(|e| format!("write md: {e}"))?;
    }

    Ok(report)
}

// ============================================================================
// Internal Math & Simulation Helpers
// ============================================================================

fn submit_pair_and_step(
    sim: &mut BattleEngine,
    data: &GameData,
    my_cmds: &[(UnitRef, TurnCommand)],
    opp_cmds: &[(UnitRef, TurnCommand)],
    scratch: &mut Vec<shared_proto::BattleEvent>,
) {
    for (u, cmd) in my_cmds {
        let _ = sim.submit_command(*u, cmd.clone());
    }
    for (u, cmd) in opp_cmds {
        let _ = sim.submit_command(*u, cmd.clone());
    }
    let _ = sim.resolve_turn_headless(data, scratch);
}

fn evaluate_neural_leaf_with_lookahead(
    sim: &mut BattleEngine,
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    root_side: BattleSide,
    cfg: &NeuralSmMctsConfig,
    scratch: &mut Vec<shared_proto::BattleEvent>,
) -> f32 {
    let imm_v = guidance.evaluate_state_value(sim, root_side, cfg.neural_value_weight);
    if cfg.leaf_lookahead_turns == 0 || sim.is_finished() {
        return imm_v;
    }
    let fut_v = advance_lookahead_and_eval(
        sim,
        data,
        guidance,
        root_side,
        cfg.leaf_lookahead_turns,
        cfg.neural_value_weight,
        scratch,
    );
    0.42 * imm_v + 0.58 * fut_v
}

fn advance_lookahead_and_eval(
    sim: &mut BattleEngine,
    data: &GameData,
    guidance: &NeuralGuidanceContext,
    root_side: BattleSide,
    turns: u8,
    neural_value_weight: f32,
    scratch: &mut Vec<shared_proto::BattleEvent>,
) -> f32 {
    let opp_side = opposite_side(root_side);
    let strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
    for _ in 0..turns {
        if sim.is_finished() {
            break;
        }
        let pa = TeamDecisionPlanner::decide_team_turn_with_strategy(sim, data, root_side, &strat);
        let pb = TeamDecisionPlanner::decide_team_turn_with_strategy(sim, data, opp_side, &strat);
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
    guidance.evaluate_state_value(sim, root_side, neural_value_weight)
}

fn descending_speed_slots(tensors: &EncodedStateTensors) -> Vec<usize> {
    let mut order: Vec<(f32, usize)> = (0..10usize)
        .map(|s| {
            let alive = tensors.entities[s * ENTITY_DIM + 3] > 0.5;
            let spd = tensors.entities[s * ENTITY_DIM + 24];
            let key = if alive { -spd } else { 10.0 } + (s as f32) * 1e-4;
            (key, s)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    order.into_iter().map(|(_, s)| s).collect()
}

fn masked_softmax_u8(logits: &[f32], mask: &[u8]) -> Vec<f32> {
    let mut max_l = f32::NEG_INFINITY;
    for (&l, &m) in logits.iter().zip(mask.iter()) {
        if m != 0 && l > max_l {
            max_l = l;
        }
    }
    if !max_l.is_finite() {
        return vec![0.0; logits.len()];
    }
    let mut out = vec![0.0f32; logits.len()];
    let mut sum = 0.0f32;
    for i in 0..logits.len() {
        if mask[i] != 0 {
            let e = (logits[i] - max_l).exp();
            out[i] = e;
            sum += e;
        }
    }
    let inv = 1.0 / sum.max(1e-12);
    for v in &mut out {
        *v *= inv;
    }
    out
}

fn argmax_masked(probs: &[f32], mask: &[u8]) -> usize {
    let mut best = 0usize;
    let mut best_p = f32::NEG_INFINITY;
    for i in 0..probs.len() {
        if mask[i] != 0 && probs[i] > best_p {
            best_p = probs[i];
            best = i;
        }
    }
    best
}

fn regret_matching_dist(
    regrets: &[f32],
    cands: &[JointTeamCandidate],
    gamma: f32,
) -> Vec<f32> {
    let n = regrets.len();
    if n == 0 {
        return Vec::new();
    }
    let pos_sum: f32 = regrets.iter().map(|&r| r.max(0.0)).sum();
    let mut out = vec![0.0f32; n];
    if pos_sum > 1e-6 {
        for i in 0..n {
            let rm = regrets[i].max(0.0) / pos_sum;
            let prior = cands.get(i).map(|c| c.prior_prob).unwrap_or(1.0 / n as f32);
            out[i] = (1.0 - gamma) * rm + gamma * prior;
        }
    } else {
        for (i, o) in out.iter_mut().enumerate() {
            *o = cands.get(i).map(|c| c.prior_prob).unwrap_or(1.0 / n as f32);
        }
    }
    let s: f32 = out.iter().sum::<f32>().max(1e-12);
    for v in &mut out {
        *v /= s;
    }
    out
}

fn exp3_dist(weights: &[f32], cands: &[JointTeamCandidate], gamma: f32) -> Vec<f32> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let max_w = weights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut exps: Vec<f32> = weights.iter().map(|&w| (w - max_w).exp()).collect();
    let s: f32 = exps.iter().sum::<f32>().max(1e-12);
    for (i, e) in exps.iter_mut().enumerate() {
        let prior = cands.get(i).map(|c| c.prior_prob).unwrap_or(1.0 / n as f32);
        *e = (1.0 - gamma) * (*e / s) + gamma * prior;
    }
    let s2: f32 = exps.iter().sum::<f32>().max(1e-12);
    for e in &mut exps {
        *e /= s2;
    }
    exps
}

fn sample_categorical(probs: &[f32], rng: &mut DeterministicRng) -> usize {
    if probs.is_empty() {
        return 0;
    }
    let r = (rng.next_u64() as f64 / u64::MAX as f64) as f32;
    let mut acc = 0.0f32;
    for (idx, &p) in probs.iter().enumerate() {
        acc += p;
        if r <= acc {
            return idx;
        }
    }
    probs.len() - 1
}
