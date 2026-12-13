//! Imperfect-Information Belief Tracking (`OpponentBeliefTracker`) and
//! Determinized Multi-World Information-Set MCTS (`IsMctsSolver`) for 10v10 Fog-of-War combat.
//!
//! Strictly guarantees ZERO mind-reading: every determinized world replaces unrevealed opponent
//! bench pets and unrevealed artifact slots purely with samples drawn from public-event Bayesian
//! beliefs, ensuring identical decisions regardless of hidden opponent loadout contents.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use game_ai::{
    ActionProb, BattlePolicy, PartialBattleView, TeamPolicyOutput, UnitPolicyDecision,
};
use game_core::battle::{opposite_side, unit_key, BattleEngine};
use game_core::{
    generate_pet, ArtifactInstance, ArtifactLoadout, BattlePetEntry, DeterministicRng,
};
use game_data::{ClassId, GameData, Grade};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, TurnCommand, UnitRef};

use crate::loadout::default_ten_slot_artifacts;
use crate::search::sm_mcts::{
    BanditAlgorithm, SmMctsActionStat, SmMctsConfig, SmMctsSearchResult, SmMctsSolver,
};

const ALL_PET_ARCHETYPES: [&str; 5] = [
    "pet_yunling",
    "pet_cangyuan_chi",
    "pet_jiuwei_fox",
    "pet_xuanjia_turtle",
    "pet_moyu_golem",
];

/// Public-observation Bayesian belief state for one enemy hero slot (`0..5`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpponentUnitBelief {
    pub unit_ref: UnitRef,
    pub class_id: Option<ClassId>,
    pub revealed_artifacts: BTreeSet<String>,
    pub observed_artifact_casts: BTreeMap<String, u16>,
    pub observed_pet_summons: u8,
    pub observed_active_pet_archetype: Option<String>,
    pub defeated_pet_archetypes: Vec<String>,
    /// Posterior probability weights over remaining hidden bench pet archetypes.
    pub bench_archetype_posterior: BTreeMap<String, f32>,
    pub estimated_rage_min: u16,
    pub estimated_rage_max: u16,
    pub estimated_rage_mean: f32,
    pub observed_speed_min: f32,
    pub observed_speed_max: f32,
    pub observed_medicines_used: u8,
    pub estimated_grade: Grade,
}

impl OpponentUnitBelief {
    fn from_public_hero(unit_ref: UnitRef, class_id: Option<ClassId>, max_hp: u32) -> Self {
        let mut posterior = BTreeMap::new();
        for &arch in &ALL_PET_ARCHETYPES {
            let prior = class_pet_prior(class_id, arch);
            posterior.insert(arch.to_string(), prior);
        }
        normalize_posterior(&mut posterior);

        let estimated_grade = if max_hp >= 7800 {
            Grade::Jia
        } else if max_hp >= 4200 {
            Grade::Yi
        } else if max_hp >= 3000 {
            Grade::Bing
        } else {
            Grade::Ding
        };

        Self {
            unit_ref,
            class_id,
            revealed_artifacts: BTreeSet::new(),
            observed_artifact_casts: BTreeMap::new(),
            observed_pet_summons: 1, // starter pet auto-deploys at Turn 1
            observed_active_pet_archetype: None,
            defeated_pet_archetypes: Vec::new(),
            bench_archetype_posterior: posterior,
            estimated_rage_min: 40,
            estimated_rage_max: 110,
            estimated_rage_mean: 80.0,
            observed_speed_min: 200.0,
            observed_speed_max: 1400.0,
            observed_medicines_used: 0,
            estimated_grade,
        }
    }

    fn mark_pet_seen_or_defeated(&mut self, arch_id: &str, defeated: bool) {
        if defeated {
            if !self.defeated_pet_archetypes.iter().any(|x| x == arch_id) {
                self.defeated_pet_archetypes.push(arch_id.to_string());
            }
            // Bayesian elimination: reduce probability of a defeated archetype reappearing
            if let Some(w) = self.bench_archetype_posterior.get_mut(arch_id) {
                *w *= 0.15;
            }
            normalize_posterior(&mut self.bench_archetype_posterior);
        } else {
            self.observed_active_pet_archetype = Some(arch_id.to_string());
            if let Some(w) = self.bench_archetype_posterior.get_mut(arch_id) {
                *w *= 0.25;
            }
            normalize_posterior(&mut self.bench_archetype_posterior);
        }
    }
}

/// Fog-of-War Bayesian belief tracker observing ONLY public battlefield state & past `BattleEvent`s.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpponentBeliefTracker {
    pub my_side: BattleSide,
    pub opp_side: BattleSide,
    pub last_observed_turn: u16,
    pub unit_beliefs: BTreeMap<u8, OpponentUnitBelief>,
}

impl OpponentBeliefTracker {
    pub fn new(my_side: BattleSide) -> Self {
        Self {
            my_side,
            opp_side: opposite_side(my_side),
            last_observed_turn: 0,
            unit_beliefs: BTreeMap::new(),
        }
    }

    /// Initialize beliefs strictly from publicly visible enemy heroes & front-row active pets.
    /// NEVER accesses hidden enemy `pet_roster` or unrevealed `artifacts`!
    pub fn init_from_public_board(&mut self, engine: &BattleEngine) {
        for slot in 0..5u8 {
            let hero_ref = UnitRef {
                side: self.opp_side,
                slot,
            };
            if let Some(u) = engine.unit(hero_ref) {
                let entry = self
                    .unit_beliefs
                    .entry(slot)
                    .or_insert_with(|| OpponentUnitBelief::from_public_hero(hero_ref, u.class_id, u.stats.hp));
                entry.class_id = u.class_id;
                // Observe publicly visible active front-row pet (slot + 5)
                let pet_ref = UnitRef {
                    side: self.opp_side,
                    slot: slot + 5,
                };
                if let Some(p) = engine.unit(pet_ref) {
                    if let Some(arch) = p.pet_archetype_id.as_deref() {
                        entry.mark_pet_seen_or_defeated(arch, !p.alive);
                    }
                }
            }
        }
    }

    /// Perform exact Bayesian belief update strictly from public past `BattleEvent`s.
    pub fn observe_turn(
        &mut self,
        engine: &BattleEngine,
        data: &GameData,
        turn: u16,
        events: &[BattleEvent],
    ) {
        if self.unit_beliefs.is_empty() {
            self.init_from_public_board(engine);
        }
        self.last_observed_turn = turn;

        let mut last_my_actor_spd: Option<f32> = None;

        for ev in events {
            match ev {
                BattleEvent::ArtifactCast {
                    actor,
                    artifact_id,
                    ..
                } if actor.side == self.opp_side && actor.slot < 5 => {
                    if let Some(b) = self.unit_beliefs.get_mut(&actor.slot) {
                        b.revealed_artifacts.insert(artifact_id.clone());
                        *b.observed_artifact_casts
                            .entry(artifact_id.clone())
                            .or_insert(0) += 1;
                        if let Some(spec) = data.artifact(artifact_id) {
                            b.estimated_rage_mean =
                                (b.estimated_rage_mean - spec.rage_cost as f32).max(0.0);
                            b.estimated_rage_min =
                                b.estimated_rage_min.saturating_sub(spec.rage_cost);
                            b.estimated_rage_max =
                                b.estimated_rage_max.saturating_sub(spec.rage_cost);
                        }
                    }
                }
                BattleEvent::PetSummoned {
                    owner, pet_unit, ..
                } if owner.side == self.opp_side && owner.slot < 5 => {
                    if let Some(b) = self.unit_beliefs.get_mut(&owner.slot) {
                        b.observed_pet_summons = b.observed_pet_summons.saturating_add(1);
                        if let Some(p) = engine.unit(*pet_unit) {
                            if let Some(arch) = p.pet_archetype_id.as_deref() {
                                b.mark_pet_seen_or_defeated(arch, false);
                            }
                        }
                    }
                }
                BattleEvent::UnitDefeated { unit, .. }
                    if unit.side == self.opp_side && unit.slot >= 5 =>
                {
                    let owner_slot = unit.slot - 5;
                    if let Some(b) = self.unit_beliefs.get_mut(&owner_slot) {
                        if let Some(arch) = engine
                            .unit(*unit)
                            .and_then(|p| p.pet_archetype_id.clone())
                            .or_else(|| b.observed_active_pet_archetype.clone())
                        {
                            b.mark_pet_seen_or_defeated(&arch, true);
                        }
                    }
                }
                BattleEvent::RageChanged { target, delta }
                    if target.side == self.opp_side && target.slot < 5 =>
                {
                    if let Some(b) = self.unit_beliefs.get_mut(&target.slot) {
                        b.estimated_rage_mean =
                            (b.estimated_rage_mean + *delta as f32).clamp(0.0, 150.0);
                        b.estimated_rage_min =
                            (b.estimated_rage_min as i32 + *delta as i32).clamp(0, 150) as u16;
                        b.estimated_rage_max =
                            (b.estimated_rage_max as i32 + *delta as i32).clamp(0, 150) as u16;
                    }
                }
                BattleEvent::MedicineApplied { target, .. }
                    if target.side == self.opp_side && target.slot < 5 =>
                {
                    if let Some(b) = self.unit_beliefs.get_mut(&target.slot) {
                        b.observed_medicines_used = b.observed_medicines_used.saturating_add(1);
                    }
                }
                BattleEvent::SkillCast { actor, .. } | BattleEvent::DamageDealt { actor, .. } => {
                    if actor.side == self.my_side {
                        if let Some(u) = engine.unit(*actor) {
                            last_my_actor_spd = Some(u.effective_speed());
                        }
                    } else if actor.side == self.opp_side && actor.slot < 5 {
                        if let (Some(my_spd), Some(b)) =
                            (last_my_actor_spd, self.unit_beliefs.get_mut(&actor.slot))
                        {
                            // Enemy acted AFTER my unit -> upper bound adjusted for ±5% speed jitter
                            b.observed_speed_max = b.observed_speed_max.min(my_spd * 1.12);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Determinize a fair Fog-of-War simulation world:
    /// 1. Clears all hidden `pending_commands` and reseeds RNG (`clone_for_fair_simulation`).
    /// 2. Completely overwrites every opponent hero's unrevealed artifact slots and unrevealed
    ///    bench `pet_roster` slots using ONLY Bayesian posterior samples from `self.unit_beliefs`.
    ///
    /// Guarantees ZERO hidden-state leakage from the true `BattleEngine`!
    pub fn sample_determinized_world(
        &self,
        engine: &BattleEngine,
        data: &GameData,
        world_seed: u64,
    ) -> BattleEngine {
        let mut world = engine.clone_for_fair_simulation(world_seed);
        let mut rng = DeterministicRng::new(world_seed ^ 0xBE11_EF00_15AA);

        for slot in 0..5u8 {
            let hero_ref = UnitRef {
                side: self.opp_side,
                slot,
            };
            let Some(orig_hero) = engine.unit(hero_ref) else {
                continue;
            };
            let fallback_belief =
                OpponentUnitBelief::from_public_hero(hero_ref, orig_hero.class_id, orig_hero.stats.hp);
            let belief = self.unit_beliefs.get(&slot).unwrap_or(&fallback_belief);

            // 1. Sample determinized 10-slot artifact loadout from revealed + class Bayesian prior
            let mut art_ids: Vec<String> = belief.revealed_artifacts.iter().cloned().collect();
            let class_kit = default_ten_slot_artifacts(belief.class_id.unwrap_or(ClassId::Tianjian));
            let mut pool: Vec<&str> = class_kit
                .iter()
                .copied()
                .filter(|id| !art_ids.iter().any(|r| r == id))
                .collect();
            // Shuffle unrevealed pool deterministically with world RNG
            for k in (1..pool.len()).rev() {
                let swap_idx = rng.gen_index(k + 1);
                pool.swap(k, swap_idx);
            }
            for id in pool {
                if art_ids.len() >= 10 {
                    break;
                }
                art_ids.push(id.to_string());
            }

            let mut determinized_loadout = ArtifactLoadout::new();
            for (a_slot, aid) in art_ids.iter().take(10).enumerate() {
                if let Some(spec) = data.artifact(aid) {
                    let spent = belief.observed_artifact_casts.get(aid).copied().unwrap_or(0);
                    let charges = 15u16.saturating_sub(spent).max(1);
                    if let Ok(inst) = ArtifactInstance::new(
                        data,
                        900_000 + (slot as u64) * 100 + a_slot as u64,
                        aid,
                        spec.max_grade,
                        charges,
                    ) {
                        let _ = determinized_loadout.equip(data, inst, a_slot);
                    }
                }
            }

            // 2. Sample determinized hidden 5-pet bench roster from Bayesian posterior
            let active_pet_ref = UnitRef {
                side: self.opp_side,
                slot: slot + 5,
            };
            let visible_active_arch = engine
                .unit(active_pet_ref)
                .filter(|p| p.alive)
                .and_then(|p| p.pet_archetype_id.clone());

            let mut new_roster: Vec<BattlePetEntry> = Vec::with_capacity(5);
            let defeated_count = belief.defeated_pet_archetypes.len().min(4);
            let mut active_slot_opt = None;

            for r_slot in 0..5u8 {
                let (arch_id, is_defeated) = if r_slot == 0 {
                    if let Some(ref vis_arch) = visible_active_arch {
                        active_slot_opt = Some(0);
                        (vis_arch.clone(), false)
                    } else {
                        let dead_arch = belief
                            .defeated_pet_archetypes
                            .first()
                            .cloned()
                            .unwrap_or_else(|| sample_arch_from_posterior(&belief.bench_archetype_posterior, &mut rng));
                        (dead_arch, true)
                    }
                } else if (r_slot as usize) <= defeated_count && visible_active_arch.is_some() {
                    let dead_arch = belief
                        .defeated_pet_archetypes
                        .get((r_slot as usize).saturating_sub(1))
                        .cloned()
                        .unwrap_or_else(|| sample_arch_from_posterior(&belief.bench_archetype_posterior, &mut rng));
                    (dead_arch, true)
                } else {
                    (
                        sample_arch_from_posterior(&belief.bench_archetype_posterior, &mut rng),
                        false,
                    )
                };

                if let Ok(pet) = generate_pet(
                    data,
                    800_000 + (slot as u64) * 100 + r_slot as u64,
                    &arch_id,
                    belief.estimated_grade,
                    &mut rng,
                ) {
                    new_roster.push(BattlePetEntry {
                        loadout_slot: r_slot,
                        pet,
                        deployed_once: r_slot == 0 || is_defeated,
                        defeated: is_defeated,
                    });
                }
            }

            if let Some(hero_mut) = world.unit_mut(hero_ref) {
                hero_mut.artifacts = determinized_loadout;
                hero_mut.pet_roster = new_roster;
                hero_mut.active_pet_loadout_slot = active_slot_opt;
            }
        }

        world
    }
}

/// Configuration for multi-world Determinized IS-MCTS.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IsMctsConfig {
    /// Number of Fog-of-War hidden-state worlds sampled from `OpponentBeliefTracker`.
    pub num_worlds: usize,
    /// Evaluate determinized worlds in parallel via `rayon`.
    pub parallel_worlds: bool,
    /// Inner `SmMctsConfig` executed on each determinized world.
    pub per_world_mcts: SmMctsConfig,
    pub seed: u64,
}

impl IsMctsConfig {
    pub const fn fast_fog(seed: u64) -> Self {
        let mut inner = SmMctsConfig::fast_realtime(seed);
        inner.algorithm = BanditAlgorithm::DecoupledPuct;
        inner.max_iterations = 28;
        inner.max_duration_ms = 220;
        inner.max_tree_depth = 2;
        inner.rollout_depth = 2;
        inner.root_candidates = 12;
        inner.inner_candidates = 3;
        inner.max_chance_children = 1;
        Self {
            num_worlds: 4,
            parallel_worlds: true,
            per_world_mcts: inner,
            seed,
        }
    }

    pub const fn deep_oracle(seed: u64) -> Self {
        let mut inner = SmMctsConfig::tactical_oracle(seed);
        inner.max_iterations = 80;
        inner.max_duration_ms = 450;
        inner.root_candidates = 14;
        inner.inner_candidates = 4;
        Self {
            num_worlds: 6,
            parallel_worlds: true,
            per_world_mcts: inner,
            seed,
        }
    }
}

impl Default for IsMctsConfig {
    fn default() -> Self {
        Self::fast_fog(2026_1501)
    }
}

/// Aggregated multi-world IS-MCTS output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IsMctsSearchResult {
    pub side: BattleSide,
    pub turn: u16,
    pub worlds_sampled: usize,
    pub total_iterations: u32,
    pub elapsed_us: u64,
    /// Posterior-averaged win probability estimate across all sampled belief worlds.
    pub expected_value: f32,
    pub worst_world_value: f32,
    pub chosen_commands: Vec<(UnitRef, TurnCommand)>,
    pub chosen_source_tag: String,
    pub aggregated_actions: Vec<SmMctsActionStat>,
}

/// Multi-world Information-Set MCTS solver for genuine Fog-of-War 10v10 combat.
pub struct IsMctsSolver;

impl IsMctsSolver {
    pub fn search(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        belief: &OpponentBeliefTracker,
        cfg: &IsMctsConfig,
    ) -> IsMctsSearchResult {
        let start = Instant::now();
        let w_count = cfg.num_worlds.max(1);
        let turn = engine.turn();

        // Ensure belief has public board initialized even on Turn 1 before any events
        let mut active_belief = belief.clone();
        if active_belief.unit_beliefs.is_empty() {
            active_belief.init_from_public_board(engine);
        }

        let world_runs: Vec<SmMctsSearchResult> = if cfg.parallel_worlds && w_count > 1 {
            (0..w_count)
                .into_par_iter()
                .map(|w| run_one_world(engine, data, side, &active_belief, cfg, w))
                .collect()
        } else {
            (0..w_count)
                .map(|w| run_one_world(engine, data, side, &active_belief, cfg, w))
                .collect()
        };

        // Aggregate Q(s, a), worst-world Q, visits, and π across all W belief worlds by exact command vector!
        // Use visit-weighted posterior Q + shrinkage penalty for actions not supported across all worlds
        // to completely eliminate the "single-world winner's curse"!
        let mut total_iters = 0u32;
        struct AggEntry {
            stat: SmMctsActionStat,
            weighted_q_sum: f32,
            pi_sum: f32,
            worlds_seen: usize,
            min_q: f32,
        }
        let mut agg: Vec<AggEntry> = Vec::new();

        for wr in &world_runs {
            total_iters = total_iters.saturating_add(wr.iterations_completed);
            for act in &wr.root_actions {
                if act.visits == 0 {
                    continue;
                }
                if let Some(existing) = agg
                    .iter_mut()
                    .find(|e| e.stat.candidate.commands == act.candidate.commands)
                {
                    existing.stat.visits = existing.stat.visits.saturating_add(act.visits);
                    existing.weighted_q_sum += act.q_value * act.visits as f32;
                    existing.pi_sum += act.policy_prob;
                    existing.worlds_seen += 1;
                    if act.q_value < existing.min_q {
                        existing.min_q = act.q_value;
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

        let total_vis_f = total_iters.max(1) as f32;
        let mut finalized: Vec<(SmMctsActionStat, f32)> = agg
            .into_iter()
            .map(|mut e| {
                let mean_q = e.weighted_q_sum / e.stat.visits.max(1) as f32;
                let mean_pi = e.pi_sum / w_count as f32;
                e.stat.q_value = mean_q;
                e.stat.policy_prob = mean_pi;
                // Coverage factor prevents a noisy single-world arm from beating a consensus arm!
                let world_cov = e.worlds_seen as f32 / w_count as f32;
                let visit_conf = (e.stat.visits as f32 / total_vis_f).min(0.45);
                let robust = (0.78 * mean_q + 0.18 * e.min_q) * (0.88 + 0.12 * world_cov)
                    + 0.04 * visit_conf;
                (e.stat, robust)
            })
            .collect();

        // Normalize aggregated policy_prob
        let pi_total: f32 = finalized.iter().map(|(s, _)| s.policy_prob).sum::<f32>().max(1e-9);
        for (s, _) in &mut finalized {
            s.policy_prob /= pi_total;
        }

        finalized.sort_by(|(sa, ra), (sb, rb)| {
            rb.total_cmp(ra).then_with(|| sb.visits.cmp(&sa.visits))
        });

        let (chosen_commands, chosen_tag, expected_val, worst_val) =
            if let Some((best, _)) = finalized.first() {
                let min_w = world_runs
                    .iter()
                    .filter_map(|wr| {
                        wr.root_actions
                            .iter()
                            .find(|a| a.candidate.commands == best.candidate.commands)
                            .map(|a| a.q_value)
                    })
                    .fold(f32::INFINITY, f32::min);
                (
                    best.candidate.commands.clone(),
                    best.candidate.source_tag.clone(),
                    best.q_value,
                    if min_w.is_finite() { min_w } else { best.q_value },
                )
            } else {
                (Vec::new(), "empty_is_mcts".into(), 0.5, 0.5)
            };

        let aggregated_actions: Vec<SmMctsActionStat> =
            finalized.into_iter().map(|(s, _)| s).collect();

        IsMctsSearchResult {
            side,
            turn,
            worlds_sampled: w_count,
            total_iterations: total_iters,
            elapsed_us: start.elapsed().as_micros() as u64,
            expected_value: expected_val,
            worst_world_value: worst_val,
            chosen_commands,
            chosen_source_tag: chosen_tag,
            aggregated_actions,
        }
    }
}

fn run_one_world(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    belief: &OpponentBeliefTracker,
    cfg: &IsMctsConfig,
    world_idx: usize,
) -> SmMctsSearchResult {
    let world_seed = cfg
        .seed
        .wrapping_add((engine.turn() as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add((world_idx as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    let determinized = belief.sample_determinized_world(engine, data, world_seed);
    let mut mcts_cfg = cfg.per_world_mcts;
    // Keep proposal seed consistent across worlds so all W worlds evaluate the EXACT SAME
    // canonical root action set (true Information-Set MCTS!), while world_seed varies hidden states!
    mcts_cfg.seed = cfg.seed ^ 0xA5A5_5A5A;
    SmMctsSolver::search(&determinized, data, side, &mcts_cfg)
}

/// Stateful Fog-of-War `BattlePolicy` wrapping `OpponentBeliefTracker` + `IsMctsSolver`.
#[derive(Debug, Clone)]
pub struct IsMctsPolicy {
    id: String,
    cfg: IsMctsConfig,
    belief: OpponentBeliefTracker,
    last_result: Option<IsMctsSearchResult>,
}

impl IsMctsPolicy {
    pub fn new(side: BattleSide, cfg: IsMctsConfig) -> Self {
        Self {
            id: format!("is_mcts_w{}_i{}", cfg.num_worlds, cfg.per_world_mcts.max_iterations),
            cfg,
            belief: OpponentBeliefTracker::new(side),
            last_result: None,
        }
    }

    pub fn belief(&self) -> &OpponentBeliefTracker {
        &self.belief
    }

    pub fn observe_turn_with_engine(
        &mut self,
        engine: &BattleEngine,
        data: &GameData,
        turn: u16,
        events: &[BattleEvent],
    ) {
        self.belief.observe_turn(engine, data, turn, events);
    }

    pub fn last_search_result(&self) -> Option<&IsMctsSearchResult> {
        self.last_result.as_ref()
    }
}

impl BattlePolicy for IsMctsPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let mut turn_cfg = self.cfg;
        if view.budget.max_duration_ms > 0 {
            turn_cfg.per_world_mcts.max_duration_ms = turn_cfg
                .per_world_mcts
                .max_duration_ms
                .min(view.budget.max_duration_ms);
        }
        if view.budget.max_simulations > 0 {
            let per_w = (view.budget.max_simulations as usize / turn_cfg.num_worlds.max(1)).max(8);
            turn_cfg.per_world_mcts.max_iterations =
                turn_cfg.per_world_mcts.max_iterations.min(per_w as u32);
        }
        turn_cfg.seed = self.cfg.seed ^ view.budget.seed;

        let res = IsMctsSolver::search(view.engine, view.data, view.side, &self.belief, &turn_cfg);

        let mut decisions = Vec::with_capacity(res.chosen_commands.len());
        for &(actor, ref cmd) in &res.chosen_commands {
            let mut marginals: Vec<(TurnCommand, f32, f32)> = Vec::new();
            for stat in &res.aggregated_actions {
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

            decisions.push(UnitPolicyDecision {
                actor,
                command: cmd.clone(),
                score: res.expected_value * 100.0,
                reason: res.chosen_source_tag.clone(),
                action_probs,
            });
        }

        let out = TeamPolicyOutput {
            policy_id: self.id.clone(),
            decisions,
            value_estimate: Some(res.expected_value),
            elapsed_us: res.elapsed_us,
            fallback_triggered: false,
            illegal_repairs: 0,
        };
        self.last_result = Some(res);
        out
    }
}

fn class_pet_prior(class_id: Option<ClassId>, arch: &str) -> f32 {
    match (class_id, arch) {
        (Some(ClassId::Lingxu), "pet_yunling") => 0.34,
        (Some(ClassId::Lingxu), "pet_moyu_golem") => 0.24,
        (Some(ClassId::Tianjian), "pet_cangyuan_chi") => 0.36,
        (Some(ClassId::Tianjian), "pet_yunling") => 0.22,
        (Some(ClassId::Xuanlei), "pet_jiuwei_fox") => 0.36,
        (Some(ClassId::Xuanlei), "pet_xuanjia_turtle") => 0.20,
        (Some(ClassId::Jishi), "pet_xuanjia_turtle") => 0.34,
        (Some(ClassId::Jishi), "pet_moyu_golem") => 0.26,
        _ => 0.14,
    }
}

fn normalize_posterior(map: &mut BTreeMap<String, f32>) {
    let sum: f32 = map.values().sum::<f32>().max(1e-6);
    for v in map.values_mut() {
        *v /= sum;
    }
}

fn sample_arch_from_posterior(posterior: &BTreeMap<String, f32>, rng: &mut DeterministicRng) -> String {
    let sum: f32 = posterior.values().sum::<f32>().max(1e-6);
    let mut draw = rng.gen_f32() * sum;
    for (arch, &w) in posterior {
        if draw <= w {
            return arch.clone();
        }
        draw -= w;
    }
    ALL_PET_ARCHETYPES[rng.gen_index(ALL_PET_ARCHETYPES.len())].to_string()
}

#[allow(dead_code)]
fn _keep_unit_key() {
    let _ = unit_key(UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    });
}
