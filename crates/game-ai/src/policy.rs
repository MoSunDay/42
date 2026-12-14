//! Unified `BattlePolicy` abstraction, 5-tier controllable difficulty NPC system,
//! legality sanitizer, and strict latency-budget timeout circuit breaker.
//!
//! Keeps `crates/game-ai` 100% pure Rust and `wasm32-unknown-unknown` compatible while allowing
//! rule-based, data-calibrated, scripted boss, SM-MCTS search, and ONNX neural policies to plug in
//! interchangeably across `game-server`, `agent-fleet`, and `crates/xianarena`.

use std::collections::BTreeSet;

use game_core::battle::{
    has_status, is_any_sealed, is_resting, is_sealed_all, is_sealed_artifact, is_sealed_magic,
    is_sealed_medicine, opposite_side, unit_key, BattleEngine,
};
use game_core::{DeterministicRng, MAX_BATTLE_MEDICINES};
use game_data::{ClassId, GameData, TargetScope};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::boss_script::{BossScript, BossScriptRuntime};
use crate::budget::CombatProfile;
use crate::class_ai::StrategyConfig;
use crate::features::BattleFeatures;
use crate::npc_smart::{
    decide_hexagram_sovereign_turn, decide_star_mansion_turn, PlayerTelemetryTracker,
    StarMansionFormation,
};
use crate::utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};
use crate::weights::UtilityWeights;

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
struct MonotonicTimer(std::time::Instant);

#[cfg(not(target_arch = "wasm32"))]
impl MonotonicTimer {
    fn start() -> Self {
        Self(std::time::Instant::now())
    }

    fn elapsed_us(self) -> u64 {
        self.0.elapsed().as_micros() as u64
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
struct MonotonicTimer;

#[cfg(target_arch = "wasm32")]
impl MonotonicTimer {
    fn start() -> Self {
        Self
    }

    fn elapsed_us(self) -> u64 {
        0
    }
}

/// Time, simulation, and RNG budget supplied to a `BattlePolicy` for one turn decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionBudget {
    /// Strict wall-clock budget in milliseconds before circuit-breaker fallback activates.
    pub max_duration_ms: u64,
    /// Optional simulation/rollout cap for search/lookahead policies.
    pub max_simulations: u32,
    /// Deterministic per-turn seed for temperature sampling or fair rollouts.
    pub seed: u64,
}

impl DecisionBudget {
    pub const fn realtime_npc(seed: u64) -> Self {
        Self {
            max_duration_ms: 15,
            max_simulations: 16,
            seed,
        }
    }

    pub const fn with_max_duration_ms(mut self, ms: u64) -> Self {
        self.max_duration_ms = ms;
        self
    }

    pub const fn with_max_simulations(mut self, sims: u32) -> Self {
        self.max_simulations = sims;
        self
    }
}

impl Default for DecisionBudget {
    fn default() -> Self {
        Self::realtime_npc(2026_1201)
    }
}

/// Read-only partial-information battlefield view supplied to every `BattlePolicy`.
///
/// Guarantees fair play: policies inspect only public battlefield state, own roster/artifacts,
/// public past events (`public_telemetry`), and legal action sets — never unrevealed opponent commands.
pub struct PartialBattleView<'a> {
    pub engine: &'a BattleEngine,
    pub data: &'a GameData,
    pub side: BattleSide,
    pub turn: u16,
    pub budget: DecisionBudget,
    pub public_telemetry: Option<&'a PlayerTelemetryTracker>,
}

impl<'a> PartialBattleView<'a> {
    pub fn new(
        engine: &'a BattleEngine,
        data: &'a GameData,
        side: BattleSide,
        budget: DecisionBudget,
    ) -> Self {
        Self {
            engine,
            data,
            side,
            turn: engine.turn(),
            budget,
            public_telemetry: None,
        }
    }

    pub fn with_telemetry(mut self, telemetry: &'a PlayerTelemetryTracker) -> Self {
        self.public_telemetry = Some(telemetry);
        self
    }

    pub fn extract_features(&self) -> BattleFeatures {
        BattleFeatures::extract(self.engine, self.data, self.side)
    }

    pub fn alive_ally_units(&self) -> Vec<UnitRef> {
        self.engine.alive_units_on_side(self.side)
    }

    /// Enumerate authoritative legal `TurnCommand`s for `actor` under `BattleEngine` rules.
    pub fn legal_commands_for(&self, actor: UnitRef) -> Vec<TurnCommand> {
        let Some(u) = self.engine.unit(actor) else {
            return vec![TurnCommand::Defend];
        };
        if !u.alive || is_resting(&u.statuses) {
            return vec![TurnCommand::Defend];
        }

        let mut out = vec![TurnCommand::Defend];
        let opp_side = opposite_side(actor.side);
        let perception = u.has_perception();

        let enemies: Vec<UnitRef> = self
            .engine
            .alive_units_on_side(opp_side)
            .into_iter()
            .filter(|&e| {
                self.engine
                    .unit(e)
                    .is_some_and(|eu| perception || !eu.is_stealthed())
            })
            .collect();
        let allies = self.engine.alive_units_on_side(actor.side);
        let dead_heroes: Vec<UnitRef> = (0..5u8)
            .map(|slot| UnitRef {
                side: actor.side,
                slot,
            })
            .filter(|&r| self.engine.unit(r).is_some_and(|au| !au.alive && !au.is_pet))
            .collect();

        // 1. BasicAttack (unless double-sealed)
        if !is_sealed_all(&u.statuses) {
            for &en in &enemies {
                out.push(TurnCommand::BasicAttack { target: en });
            }
        }

        // 2. Class skills / pet active skills
        if !is_sealed_all(&u.statuses) && !is_sealed_magic(&u.statuses) {
            if u.is_pet {
                if let Some(arch) = u.pet_archetype_id.as_deref() {
                    for ps in self.data.pet_skills_for(arch) {
                        if u.mp >= ps.mp_cost && u.skill_cooldown(&ps.id) == 0 {
                            push_legal_skill_targets(
                                &ps.id,
                                ps.target,
                                actor,
                                &enemies,
                                &allies,
                                &dead_heroes,
                                &mut out,
                            );
                        }
                    }
                }
                for sid in &u.pet_skills {
                    if let Some(prof) = self.data.pet_skills.find_skill(sid).and_then(|e| e.active) {
                        if u.mp >= prof.mp_cost && u.skill_cooldown(sid) == 0 {
                            push_legal_skill_targets(
                                sid,
                                prof.target,
                                actor,
                                &enemies,
                                &allies,
                                &dead_heroes,
                                &mut out,
                            );
                        }
                    }
                }
            } else if let Some(cid) = u.class_id {
                if let Some(cls) = self.data.class(cid) {
                    for sk in &cls.skills {
                        if sk
                            .required_talent
                            .as_deref()
                            .is_some_and(|req| u.talent_rank(req) == 0)
                        {
                            continue;
                        }
                        if u.mp >= sk.mp_cost {
                            push_legal_skill_targets(
                                &sk.id,
                                sk.target,
                                actor,
                                &enemies,
                                &allies,
                                &dead_heroes,
                                &mut out,
                            );
                        }
                    }
                }
            }
        }

        // 3. Equipped tactical artifacts (heroes only)
        if !u.is_pet && !is_sealed_all(&u.statuses) && !is_sealed_artifact(&u.statuses) {
            for slot_idx in 0..10u8 {
                let Some(inst) = u.artifacts.get(slot_idx as usize) else {
                    continue;
                };
                let Some(spec) = self.data.artifact(&inst.artifact_id) else {
                    continue;
                };
                let charge_ok = !self.engine.context().is_pvp()
                    || inst.charges >= self.data.artifacts.pvp_charge_cost_per_cast;
                if u.rage < spec.rage_cost || !charge_ok {
                    continue;
                }
                match spec.target {
                    TargetScope::SelfOnly | TargetScope::AllyAll => {
                        out.push(TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        });
                    }
                    TargetScope::EnemySingle => {
                        for &en in &enemies {
                            out.push(TurnCommand::UseArtifact {
                                artifact_slot: slot_idx,
                                target: en,
                            });
                        }
                    }
                    TargetScope::EnemyMulti | TargetScope::EnemyAll => {
                        if let Some(&first_en) = enemies.first() {
                            out.push(TurnCommand::UseArtifact {
                                artifact_slot: slot_idx,
                                target: first_en,
                            });
                        }
                    }
                    TargetScope::AllySingle | TargetScope::AllyMulti => {
                        for &al in &allies {
                            out.push(TurnCommand::UseArtifact {
                                artifact_slot: slot_idx,
                                target: al,
                            });
                        }
                    }
                    TargetScope::AllyDeadSingle => {
                        for &dead in &dead_heroes {
                            out.push(TurnCommand::UseArtifact {
                                artifact_slot: slot_idx,
                                target: dead,
                            });
                        }
                    }
                    TargetScope::AllyDeadAll => {
                        if !dead_heroes.is_empty() {
                            out.push(TurnCommand::UseArtifact {
                                artifact_slot: slot_idx,
                                target: actor,
                            });
                        }
                    }
                }
            }
        }

        // 4. Medicines (respecting TARGET's medicine seal & 10-use battle cap; allowed even if actor is sealed_both!)
        for med in &self.data.medicines.medicines {
            if med.can_revive {
                for &dead in &dead_heroes {
                    if let Some(du) = self.engine.unit(dead) {
                        if !is_sealed_medicine(&du.statuses)
                            && du.medicine_tracker.battle_used < MAX_BATTLE_MEDICINES
                        {
                            out.push(TurnCommand::UseMedicine {
                                medicine_id: med.id.clone(),
                                target: dead,
                            });
                        }
                    }
                }
            } else {
                for &al in &allies {
                    if let Some(au) = self.engine.unit(al) {
                        if !au.is_pet
                            && !is_sealed_medicine(&au.statuses)
                            && au.medicine_tracker.battle_used < MAX_BATTLE_MEDICINES
                        {
                            out.push(TurnCommand::UseMedicine {
                                medicine_id: med.id.clone(),
                                target: al,
                            });
                        }
                    }
                }
            }
        }

        // 5. Summon reserve pet (heroes only, < max_battle_summons)
        if !u.is_pet && u.summons_used < self.data.pets.max_battle_summons {
            for entry in &u.pet_roster {
                if !entry.defeated && u.active_pet_loadout_slot != Some(entry.loadout_slot) {
                    out.push(TurnCommand::SummonPet {
                        loadout_slot: entry.loadout_slot,
                    });
                }
            }
        }

        // 6. Protect alive teammate
        for &al in &allies {
            if al != actor {
                out.push(TurnCommand::Protect { ally: al });
            }
        }

        out
    }

    /// Authoritative fast check verifying whether `cmd` is strictly legal for `actor` this turn.
    pub fn is_command_legal(&self, actor: UnitRef, cmd: &TurnCommand) -> bool {
        let Some(u) = self.engine.unit(actor) else {
            return false;
        };
        if !u.alive {
            return false;
        }
        if is_resting(&u.statuses) {
            return matches!(cmd, TurnCommand::Defend);
        }

        let opp_side = opposite_side(actor.side);
        let perception = u.has_perception();

        match cmd {
            TurnCommand::Defend => true,
            TurnCommand::Retreat => !u.is_pet,
            TurnCommand::Protect { ally } => {
                *ally != actor
                    && ally.side == actor.side
                    && self.engine.unit(*ally).is_some_and(|au| au.alive)
            }
            TurnCommand::BasicAttack { target } => {
                !is_sealed_all(&u.statuses)
                    && target.side == opp_side
                    && self
                        .engine
                        .unit(*target)
                        .is_some_and(|tu| tu.alive && (perception || !tu.is_stealthed()))
            }
            TurnCommand::UseSkill { skill_id, target } => {
                if is_sealed_all(&u.statuses) || is_sealed_magic(&u.statuses) {
                    return false;
                }
                let scope_opt = if u.is_pet {
                    u.pet_archetype_id
                        .as_deref()
                        .and_then(|arch| {
                            self.data
                                .pet_skills_for(arch)
                                .iter()
                                .find(|ps| ps.id == *skill_id)
                                .filter(|ps| u.mp >= ps.mp_cost && u.skill_cooldown(&ps.id) == 0)
                                .map(|ps| ps.target)
                        })
                        .or_else(|| {
                            u.pet_skills
                                .iter()
                                .any(|sid| sid == skill_id)
                                .then(|| {
                                    self.data
                                        .pet_skills
                                        .find_skill(skill_id)
                                        .and_then(|e| e.active)
                                        .filter(|prof| {
                                            u.mp >= prof.mp_cost && u.skill_cooldown(skill_id) == 0
                                        })
                                        .map(|prof| prof.target)
                                })
                                .flatten()
                        })
                } else {
                    u.class_id.and_then(|cid| {
                        self.data.class(cid).and_then(|cls| {
                            cls.skills
                                .iter()
                                .find(|sk| sk.id == *skill_id)
                                .filter(|sk| {
                                    u.mp >= sk.mp_cost
                                        && sk
                                            .required_talent
                                            .as_deref()
                                            .is_none_or(|req| u.talent_rank(req) > 0)
                                })
                                .map(|sk| sk.target)
                        })
                    })
                };
                let Some(scope) = scope_opt else {
                    return false;
                };
                self.target_matches_scope(actor, *target, scope, perception)
            }
            TurnCommand::UseArtifact {
                artifact_slot,
                target,
            } => {
                if u.is_pet || is_sealed_all(&u.statuses) || is_sealed_artifact(&u.statuses) {
                    return false;
                }
                let Some(inst) = u.artifacts.get(*artifact_slot as usize) else {
                    return false;
                };
                let Some(spec) = self.data.artifact(&inst.artifact_id) else {
                    return false;
                };
                let charge_ok = !self.engine.context().is_pvp()
                    || inst.charges >= self.data.artifacts.pvp_charge_cost_per_cast;
                if u.rage < spec.rage_cost || !charge_ok {
                    return false;
                }
                self.target_matches_scope(actor, *target, spec.target, perception)
            }
            TurnCommand::UseMedicine {
                medicine_id,
                target,
            } => {
                if target.side != actor.side {
                    return false;
                }
                let Some(med) = self.data.medicine(medicine_id) else {
                    return false;
                };
                let Some(tu) = self.engine.unit(*target) else {
                    return false;
                };
                if is_sealed_medicine(&tu.statuses)
                    || tu.medicine_tracker.battle_used >= MAX_BATTLE_MEDICINES
                {
                    return false;
                }
                if med.can_revive {
                    !tu.alive && !tu.is_pet
                } else {
                    tu.alive && !tu.is_pet
                }
            }
            TurnCommand::SummonPet { loadout_slot } => {
                !u.is_pet
                    && u.summons_used < self.data.pets.max_battle_summons
                    && u.active_pet_loadout_slot != Some(*loadout_slot)
                    && u.pet_roster
                        .iter()
                        .any(|e| e.loadout_slot == *loadout_slot && !e.defeated)
            }
            TurnCommand::CapturePet { target, .. } => {
                !u.is_pet
                    && target.side != actor.side
                    && self.engine.unit(*target).is_some_and(|tu| tu.alive && tu.is_pet)
            }
        }
    }

    fn target_matches_scope(
        &self,
        actor: UnitRef,
        target: UnitRef,
        scope: TargetScope,
        perception: bool,
    ) -> bool {
        let opp_side = opposite_side(actor.side);
        match scope {
            TargetScope::SelfOnly => target == actor,
            TargetScope::EnemySingle | TargetScope::EnemyMulti => {
                target.side == opp_side
                    && self
                        .engine
                        .unit(target)
                        .is_some_and(|tu| tu.alive && (perception || !tu.is_stealthed()))
            }
            TargetScope::EnemyAll => {
                target == actor
                    || (target.side == opp_side
                        && self.engine.unit(target).is_some_and(|tu| tu.alive))
            }
            TargetScope::AllySingle | TargetScope::AllyMulti | TargetScope::AllyAll => {
                target.side == actor.side && self.engine.unit(target).is_some_and(|au| au.alive)
            }
            TargetScope::AllyDeadSingle => {
                target.side == actor.side
                    && self
                        .engine
                        .unit(target)
                        .is_some_and(|au| !au.alive && !au.is_pet)
            }
            TargetScope::AllyDeadAll => {
                target == actor
                    || (target.side == actor.side
                        && self
                            .engine
                            .unit(target)
                            .is_some_and(|au| !au.alive && !au.is_pet))
            }
        }
    }
}

fn push_legal_skill_targets(
    skill_id: &str,
    scope: TargetScope,
    actor: UnitRef,
    enemies: &[UnitRef],
    allies: &[UnitRef],
    dead_heroes: &[UnitRef],
    out: &mut Vec<TurnCommand>,
) {
    match scope {
        TargetScope::SelfOnly | TargetScope::AllyAll => {
            out.push(TurnCommand::UseSkill {
                skill_id: skill_id.to_string(),
                target: actor,
            });
        }
        TargetScope::EnemySingle => {
            for &en in enemies {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target: en,
                });
            }
        }
        TargetScope::EnemyMulti | TargetScope::EnemyAll => {
            if let Some(&first_en) = enemies.first() {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target: first_en,
                });
            }
        }
        TargetScope::AllySingle => {
            for &al in allies {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target: al,
                });
            }
        }
        TargetScope::AllyMulti => {
            if let Some(&first_al) = allies.first() {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target: first_al,
                });
            }
        }
        TargetScope::AllyDeadSingle => {
            for &dead in dead_heroes {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target: dead,
                });
            }
        }
        TargetScope::AllyDeadAll => {
            if !dead_heroes.is_empty() {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target: actor,
                });
            }
        }
    }
}

/// Action probability entry (`π(a|s)`) optionally exposed for training, distillation, and UI coaching.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionProb {
    pub command: TurnCommand,
    pub probability: f32,
    pub q_value: Option<f32>,
}

/// One unit's chosen command plus optional policy distribution and human-readable tactical rationale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitPolicyDecision {
    pub actor: UnitRef,
    pub command: TurnCommand,
    pub score: f32,
    pub reason: String,
    pub action_probs: Vec<ActionProb>,
}

/// Complete team-level turn output returned by any `BattlePolicy`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamPolicyOutput {
    pub policy_id: String,
    pub decisions: Vec<UnitPolicyDecision>,
    /// Estimated win probability for `view.side` in `[0.0, 1.0]`.
    pub value_estimate: Option<f32>,
    /// Wall-clock planning time in microseconds (0 on `wasm32`).
    pub elapsed_us: u64,
    /// True when the circuit breaker fell back to fast calibrated utility AI due to timeout/error.
    pub fallback_triggered: bool,
    /// Number of illegal commands caught and deterministically repaired by the legality sanitizer.
    pub illegal_repairs: usize,
}

impl TeamPolicyOutput {
    pub fn into_commands(self) -> Vec<(UnitRef, TurnCommand)> {
        self.decisions
            .into_iter()
            .map(|d| (d.actor, d.command))
            .collect()
    }
}

/// Error returned by fallible search / neural backends when a circuit-breaker fallback is needed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyFailure {
    Timeout { elapsed_ms: u64, budget_ms: u64 },
    BackendUnavailable(String),
    InvalidOutput(String),
}

/// Unified policy interface for all 10v10 controllers:
/// rule AI, calibrated NPCs, scripted bosses, SM-MCTS / IS-MCTS search solvers, and ONNX neural nets.
pub trait BattlePolicy: Send {
    fn policy_id(&self) -> &str;

    /// Observe public turn events after `resolve_turn` (strictly zero peeking into hidden commands).
    fn observe_turn(&mut self, _side: BattleSide, _turn: u16, _events: &[BattleEvent]) {}

    /// Fallible turn planning hook allowing search/neural backends to explicitly signal timeout or failure.
    fn try_decide_team_turn(
        &mut self,
        view: &PartialBattleView<'_>,
    ) -> Result<TeamPolicyOutput, PolicyFailure> {
        Ok(self.decide_team_turn(view))
    }

    /// Produce a complete 10-unit team decision for `view.side`.
    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput;
}

// ============================================================================
// Board Value Heuristic (0.0..=1.0 Win Probability Estimate)
// ============================================================================

/// Fast read-only board advantage evaluator (positive favors `side`).
pub fn evaluate_board_score(engine: &BattleEngine, side: BattleSide) -> f32 {
    let opp = opposite_side(side);
    let my_score = side_material_score(engine, side);
    let opp_score = side_material_score(engine, opp);
    my_score - opp_score
}

/// Smooth win-probability estimate in `(0.0, 1.0)` derived from `evaluate_board_score`.
pub fn estimate_board_value(engine: &BattleEngine, side: BattleSide) -> f32 {
    let diff = evaluate_board_score(engine, side);
    1.0 / (1.0 + (-diff / 320.0).exp())
}

fn side_material_score(engine: &BattleEngine, side: BattleSide) -> f32 {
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
        let hp_pct = if u.stats.hp > 0 {
            (u.hp as f32 / u.stats.hp as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let shield_bonus = if u.stats.hp > 0 {
            (u.shield as f32 / u.stats.hp as f32).min(0.4) * 55.0
        } else {
            0.0
        };

        if !u.is_pet {
            alive_heroes += 1;
            let role_val = match u.class_id {
                Some(ClassId::Jishi) => 155.0,
                Some(ClassId::Lingxu) => 148.0,
                Some(ClassId::Tianjian) => 146.0,
                Some(ClassId::Xuanlei) => 144.0,
                None => 120.0,
            };
            score += role_val + hp_pct * 95.0 + shield_bonus;
            score += (u.rage as f32).min(150.0) * 0.14;

            if is_any_sealed(&u.statuses) {
                score -= 42.0;
            }
            if is_resting(&u.statuses) {
                score -= 22.0;
            }
            if has_status(&u.statuses, "ally_all_spd_up") {
                score += 18.0;
            }
            if has_status(&u.statuses, "ally_spd_up") {
                score += 14.0;
            }
            if has_status(&u.statuses, "patk_pdef_up") || has_status(&u.statuses, "matk_mdef_up") {
                score += 15.0;
            }
            if has_status(&u.statuses, "magic_dmg_reduce")
                || has_status(&u.statuses, "phys_dmg_reduce_and_shield")
            {
                score += 16.0;
            }
            if has_status(&u.statuses, "anti_heal") {
                score -= 16.0;
            }
        } else {
            score += 52.0 + hp_pct * 38.0 + shield_bonus * 0.4;
            if u.is_taunting() {
                score += 12.0;
            }
        }
    }

    if alive_heroes == 0 {
        score -= 1200.0;
    }
    score
}

// ============================================================================
// Adapters for Existing `game-ai` Planners & Controllers
// ============================================================================

/// Adapter wrapping `TeamDecisionPlanner` + `StrategyConfig` + optional Softmax sampling.
#[derive(Debug, Clone)]
pub struct UtilityBattlePolicy {
    id: String,
    strategy: StrategyConfig,
    temperature: f32,
    blunder_rate: f32,
}

impl UtilityBattlePolicy {
    pub fn new(id: impl Into<String>, strategy: StrategyConfig) -> Self {
        Self {
            id: id.into(),
            strategy,
            temperature: 0.0,
            blunder_rate: 0.0,
        }
    }

    pub fn calibrated_guild_war() -> Self {
        Self::new(
            "utility_calibrated_guild_war",
            StrategyConfig::calibrated(CombatProfile::GuildWarAllIn),
        )
    }

    pub fn legacy_guild_war() -> Self {
        Self::new(
            "utility_legacy_guild_war",
            StrategyConfig::from_profile(CombatProfile::GuildWarAllIn),
        )
    }

    pub fn with_temperature(mut self, tau: f32) -> Self {
        self.temperature = tau.max(0.0);
        self
    }

    pub fn with_blunder_rate(mut self, rate: f32) -> Self {
        self.blunder_rate = rate.clamp(0.0, 0.95);
        self
    }
}

impl BattlePolicy for UtilityBattlePolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();
        let mut rng = DeterministicRng::new(
            view.budget
                .seed
                .wrapping_add((view.turn as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );
        let features = view.extract_features();
        let budget = self.strategy.resolve_budget(&features);
        let mut blackboard = TeamBlackboard::new();
        if self.strategy.weights.coordinated_focus_bonus > 0.0 {
            blackboard.focus_kill_target = plan_default_focus(&features);
        }

        let mut decisions = Vec::new();
        for actor in features.ally_decision_order() {
            let candidates = TeamDecisionPlanner::score_single_unit_candidates(
                view.engine,
                view.data,
                &features,
                &blackboard,
                budget,
                &self.strategy,
                actor,
            );
            let (chosen, probs) = select_candidate_with_softmax(
                view,
                actor,
                candidates,
                self.temperature,
                self.blunder_rate,
                &mut rng,
            );
            blackboard.commit(&chosen.intent);
            decisions.push(UnitPolicyDecision {
                actor,
                command: chosen.command,
                score: chosen.score,
                reason: chosen.reason.to_string(),
                action_probs: probs,
            });
        }

        TeamPolicyOutput {
            policy_id: self.id.clone(),
            decisions,
            value_estimate: Some(estimate_board_value(view.engine, view.side)),
            elapsed_us: timer.elapsed_us(),
            fallback_triggered: false,
            illegal_repairs: 0,
        }
    }
}

/// Adapter wrapping 二十八宿 (`StarMansionFormation`) elite formation AI.
#[derive(Debug, Clone)]
pub struct StarMansionPolicy {
    id: String,
    formation: StarMansionFormation,
}

impl StarMansionPolicy {
    pub fn new(formation: StarMansionFormation) -> Self {
        Self {
            id: format!("star_mansion_{formation:?}"),
            formation,
        }
    }
}

impl BattlePolicy for StarMansionPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();
        let plan = decide_star_mansion_turn(view.engine, view.data, view.side, self.formation);
        plan_to_policy_output(
            &self.id,
            plan,
            view.engine,
            view.side,
            timer.elapsed_us(),
        )
    }
}

/// Adapter wrapping 六十四卦 (`HexagramSovereign`) fair public-event telemetry counter AI.
#[derive(Debug, Clone)]
pub struct HexagramSovereignPolicy {
    id: String,
    tracker: PlayerTelemetryTracker,
}

impl HexagramSovereignPolicy {
    pub fn new() -> Self {
        Self {
            id: "hexagram_sovereign".into(),
            tracker: PlayerTelemetryTracker::new(),
        }
    }

    pub fn tracker(&self) -> &PlayerTelemetryTracker {
        &self.tracker
    }
}

impl Default for HexagramSovereignPolicy {
    fn default() -> Self {
        Self::new()
    }
}

impl BattlePolicy for HexagramSovereignPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn observe_turn(&mut self, side: BattleSide, turn: u16, events: &[BattleEvent]) {
        self.tracker.observe_turn(side, turn, events);
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();
        let tracker = view.public_telemetry.unwrap_or(&self.tracker);
        let plan = decide_hexagram_sovereign_turn(view.engine, view.data, view.side, tracker);
        plan_to_policy_output(
            &self.id,
            plan,
            view.engine,
            view.side,
            timer.elapsed_us(),
        )
    }
}

/// Adapter wrapping declarative `BossScript` + `BossScriptRuntime` phase encounters.
#[derive(Debug, Clone)]
pub struct BossScriptPolicy {
    id: String,
    script: BossScript,
    runtime: BossScriptRuntime,
}

impl BossScriptPolicy {
    pub fn new(script: BossScript) -> Self {
        let id = format!("boss_script_{}", script.encounter_id);
        Self {
            id,
            script,
            runtime: BossScriptRuntime::new(),
        }
    }

    pub fn runtime(&self) -> &BossScriptRuntime {
        &self.runtime
    }

    /// Execute boss turn directly on a live mutable `BattleEngine` (for PVE phase auras that
    /// mutate boss statuses) and return a unified `TeamPolicyOutput`.
    pub fn decide_boss_turn_mut(
        &mut self,
        engine: &mut BattleEngine,
        data: &GameData,
        side: BattleSide,
    ) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();
        let plan = self.runtime.decide_boss_turn(engine, data, side, &self.script);
        plan_to_policy_output(&self.id, plan, engine, side, timer.elapsed_us())
    }
}

impl BattlePolicy for BossScriptPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();
        let mut sim = view.engine.clone_for_fair_simulation(view.budget.seed ^ 0xB055);
        let plan = self
            .runtime
            .decide_boss_turn(&mut sim, view.data, view.side, &self.script);
        plan_to_policy_output(
            &self.id,
            plan,
            view.engine,
            view.side,
            timer.elapsed_us(),
        )
    }
}

// ============================================================================
// 5-Tier Controllable Difficulty NPC System
// ============================================================================

/// 5-tier controllable NPC intelligence gradient spanning casual encounters through optimal play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifficultyTier {
    /// Tier 1 — 新手历练：高温度采样 + 偶发失误 + 保守法器阀，友好可上手
    Novice,
    /// Tier 2 — 江湖标准：中温度采样 + 均衡规则，具备基本封/奶/输出意识
    Standard,
    /// Tier 3 — 二十八宿·精英：零噪声原版工程四职业黑板协同 + 五级危机状态机
    Elite,
    /// Tier 4 — 六十四卦·宗师：数据驱动进化校准权重（256场 CRN 63.67% 胜率压制原版）
    Master,
    /// Tier 5 — 演武最优解·大宗师：校准权重 + 公平公开事件反制 + 1-Ply 联合前瞻精炼
    Grandmaster,
}

impl DifficultyTier {
    pub const fn all() -> [Self; 5] {
        [
            Self::Novice,
            Self::Standard,
            Self::Elite,
            Self::Master,
            Self::Grandmaster,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Novice => "Novice (新手历练)",
            Self::Standard => "Standard (江湖标准)",
            Self::Elite => "Elite (二十八宿·精英)",
            Self::Master => "Master (六十四卦·宗师)",
            Self::Grandmaster => "Grandmaster (演武最优解·大宗师)",
        }
    }

    pub const fn profile(self) -> DifficultyProfile {
        match self {
            Self::Novice => DifficultyProfile {
                tier: self,
                combat_profile: CombatProfile::Conservative,
                use_calibrated_weights: false,
                temperature: 95.0,
                blunder_rate: 0.28,
                use_sovereign_counters: false,
                lookahead_plans: 0,
                lookahead_rollouts: 0,
                default_budget_ms: 5,
            },
            Self::Standard => DifficultyProfile {
                tier: self,
                combat_profile: CombatProfile::Balanced,
                use_calibrated_weights: false,
                temperature: 42.0,
                blunder_rate: 0.04,
                use_sovereign_counters: false,
                lookahead_plans: 0,
                lookahead_rollouts: 0,
                default_budget_ms: 5,
            },
            Self::Elite => DifficultyProfile {
                tier: self,
                combat_profile: CombatProfile::GuildWarAllIn,
                use_calibrated_weights: false,
                temperature: 0.0,
                blunder_rate: 0.0,
                use_sovereign_counters: false,
                lookahead_plans: 0,
                lookahead_rollouts: 0,
                default_budget_ms: 8,
            },
            Self::Master => DifficultyProfile {
                tier: self,
                combat_profile: CombatProfile::GuildWarAllIn,
                use_calibrated_weights: true,
                temperature: 0.0,
                blunder_rate: 0.0,
                use_sovereign_counters: false,
                lookahead_plans: 0,
                lookahead_rollouts: 0,
                default_budget_ms: 10,
            },
            Self::Grandmaster => DifficultyProfile {
                tier: self,
                combat_profile: CombatProfile::GuildWarAllIn,
                use_calibrated_weights: true,
                temperature: 0.0,
                blunder_rate: 0.0,
                use_sovereign_counters: true,
                lookahead_plans: 5,
                lookahead_rollouts: 2,
                default_budget_ms: 25,
            },
        }
    }
}

/// Declarative difficulty tuning knob table for one `DifficultyTier`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DifficultyProfile {
    pub tier: DifficultyTier,
    pub combat_profile: CombatProfile,
    pub use_calibrated_weights: bool,
    pub temperature: f32,
    pub blunder_rate: f32,
    pub use_sovereign_counters: bool,
    pub lookahead_plans: usize,
    pub lookahead_rollouts: usize,
    pub default_budget_ms: u64,
}

/// Controllable 5-tier Smart NPC policy implementing `BattlePolicy`.
#[derive(Debug, Clone)]
pub struct DifficultyNpcPolicy {
    id: String,
    profile: DifficultyProfile,
    tracker: PlayerTelemetryTracker,
}

impl DifficultyNpcPolicy {
    pub fn new(tier: DifficultyTier) -> Self {
        Self::from_profile(tier.profile())
    }

    pub fn from_profile(profile: DifficultyProfile) -> Self {
        Self {
            id: format!("npc_difficulty_{:?}", profile.tier).to_lowercase(),
            profile,
            tracker: PlayerTelemetryTracker::new(),
        }
    }

    pub fn tier(&self) -> DifficultyTier {
        self.profile.tier
    }

    pub fn profile(&self) -> DifficultyProfile {
        self.profile
    }
}

impl BattlePolicy for DifficultyNpcPolicy {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn observe_turn(&mut self, side: BattleSide, turn: u16, events: &[BattleEvent]) {
        if self.profile.use_sovereign_counters {
            self.tracker.observe_turn(side, turn, events);
        }
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();

        if self.profile.lookahead_plans == 0 {
            let weights = if self.profile.use_calibrated_weights {
                UtilityWeights::calibrated_v1()
            } else {
                UtilityWeights::legacy_baseline()
            };
            let strat = StrategyConfig::from_profile(self.profile.combat_profile).with_weights(weights);
            let mut util = UtilityBattlePolicy::new(&self.id, strat)
                .with_temperature(self.profile.temperature)
                .with_blunder_rate(self.profile.blunder_rate);
            let mut out = util.decide_team_turn(view);
            out.elapsed_us = timer.elapsed_us();
            return out;
        }

        // Grandmaster tier: calibrated weights + fair telemetry counters + fast 1-ply lookahead
        let tracker = view.public_telemetry.unwrap_or(&self.tracker);
        let base_plan = build_calibrated_sovereign_plan(view, tracker, None);

        // Honor tight latency budgets by skipping lookahead if budget is < 2ms or simulations == 0
        if view.budget.max_duration_ms < 2 || view.budget.max_simulations == 0 {
            return plan_to_policy_output(
                &self.id,
                base_plan,
                view.engine,
                view.side,
                timer.elapsed_us(),
            );
        }

        let mut candidate_plans: Vec<(&'static str, TeamTurnPlan)> =
            Vec::with_capacity(self.profile.lookahead_plans);
        candidate_plans.push(("gm_calibrated_sovereign", base_plan));

        let focus_variants: [(&'static str, StrategyConfig); 4] = [
            (
                "gm_focus_xuanlei",
                StrategyConfig::calibrated(CombatProfile::GuildWarAllIn)
                    .with_focus_role(ClassId::Xuanlei),
            ),
            (
                "gm_focus_tianjian",
                StrategyConfig::calibrated(CombatProfile::GuildWarAllIn)
                    .with_focus_role(ClassId::Tianjian),
            ),
            (
                "gm_focus_lingxu",
                StrategyConfig::calibrated(CombatProfile::GuildWarAllIn)
                    .with_focus_role(ClassId::Lingxu),
            ),
            (
                "gm_focus_jishi",
                StrategyConfig::calibrated(CombatProfile::GuildWarAllIn)
                    .with_focus_role(ClassId::Jishi),
            ),
        ];

        for (tag, strat) in focus_variants
            .into_iter()
            .take(self.profile.lookahead_plans.saturating_sub(1))
        {
            let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
                view.engine,
                view.data,
                view.side,
                &strat,
            );
            // Deduplicate identical command vectors so we never waste simulations
            let already_present = candidate_plans.iter().any(|(_, existing)| {
                existing.decisions.len() == plan.decisions.len()
                    && existing
                        .decisions
                        .iter()
                        .zip(plan.decisions.iter())
                        .all(|((u1, a1), (u2, a2))| u1 == u2 && a1.command == a2.command)
            });
            if !already_present {
                candidate_plans.push((tag, plan));
            }
        }

        // Predict opponent response fairly using ONLY public battlefield state
        let opp_side = opposite_side(view.side);
        let opp_strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
        let opp_plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
            view.engine,
            view.data,
            opp_side,
            &opp_strat,
        );
        let opp_cmds: Vec<(UnitRef, TurnCommand)> = opp_plan
            .decisions
            .into_iter()
            .map(|(u, a)| (u, a.command))
            .collect();

        let rollouts = self
            .profile
            .lookahead_rollouts
            .max(1)
            .min(view.budget.max_simulations as usize);
        let budget_soft_limit_us = view.budget.max_duration_ms.saturating_mul(700);
        let mut scratch = Vec::with_capacity(48);

        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        let mut sims_used = 0u32;

        for (idx, (_, plan)) in candidate_plans.iter().enumerate() {
            if idx > 0
                && (sims_used >= view.budget.max_simulations
                    || (budget_soft_limit_us > 0 && timer.elapsed_us() >= budget_soft_limit_us))
            {
                break;
            }
            let mut val_sum = 0.0f32;
            let mut count = 0usize;
            for r in 0..rollouts {
                let sim_seed = view
                    .budget
                    .seed
                    .wrapping_add((view.turn as u64).wrapping_mul(10_007))
                    .wrapping_add((r as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let mut sim = view.engine.clone_for_fair_simulation(sim_seed);
                for (u, a) in &plan.decisions {
                    let _ = sim.submit_command(*u, a.command.clone());
                }
                for (u, cmd) in &opp_cmds {
                    let _ = sim.submit_command(*u, cmd.clone());
                }
                if sim.resolve_turn_headless(view.data, &mut scratch).is_ok() {
                    val_sum += evaluate_board_score(&sim, view.side);
                    count += 1;
                }
                sims_used = sims_used.saturating_add(1);
            }
            if count > 0 {
                let avg = val_sum / count as f32;
                if avg > best_val {
                    best_val = avg;
                    best_idx = idx;
                }
            }
        }

        let (_, chosen_plan) = candidate_plans.swap_remove(best_idx);
        let mut out = plan_to_policy_output(
            &self.id,
            chosen_plan,
            view.engine,
            view.side,
            timer.elapsed_us(),
        );
        if best_val.is_finite() {
            out.value_estimate = Some(1.0 / (1.0 + (-best_val / 320.0).exp()));
        }
        out
    }
}

/// Build a calibrated Guild-War plan augmented with fair `PlayerTelemetryTracker` counter-plays
/// (corpse-camp prioritization on revived opponents & pre-emptive `jishi_phys_ward` / pet `Protect`).
fn build_calibrated_sovereign_plan(
    view: &PartialBattleView<'_>,
    tracker: &PlayerTelemetryTracker,
    focus_override: Option<ClassId>,
) -> TeamTurnPlan {
    let mut strategy = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
    if let Some(role) = focus_override {
        strategy = strategy.with_focus_role(role);
    }
    let features = view.extract_features();
    let budget = strategy.resolve_budget(&features);
    let mut blackboard = TeamBlackboard::new();
    blackboard.focus_kill_target = plan_sovereign_focus(&features, tracker);

    let threatened_ally = tracker
        .predicted_player_focus_on_me
        .and_then(|u| features.unit(u))
        .filter(|f| f.alive && !f.is_pet && f.hp_pct < 0.68)
        .map(|f| f.unit_ref);

    let mut decisions = Vec::new();
    for actor in features.ally_decision_order() {
        let mut best = TeamDecisionPlanner::decide_single_unit_with_strategy(
            view.engine,
            view.data,
            &features,
            &blackboard,
            budget,
            &strategy,
            actor,
        );

        // Pre-emptive Jishi physical immunity ward on heavily focused ally when no emergency revive
        if let (Some(threat_ref), Some(feat), Some(unit)) = (
            threatened_ally,
            features.unit(actor),
            view.engine.unit(actor),
        ) {
            if !feat.is_resting
                && !feat.is_sealed_all
                && !feat.is_sealed_magic
                && feat.class_id == Some(ClassId::Jishi)
                && features.my_summary.dead_heroes == 0
                && best.score < 165.0
                && !blackboard.planned_phys_immune_targets.contains(&threat_ref)
                && unit.talent_rank("js_phys_immune_ward") > 0
                && features.enemy_summary.phys_dps_count > 0
            {
                let mp_cost = view
                    .data
                    .skill("jishi_phys_ward")
                    .map(|s| s.mp_cost)
                    .unwrap_or(125);
                if unit.mp >= mp_cost {
                    best = ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: "jishi_phys_ward".into(),
                            target: threat_ref,
                        },
                        score: 170.0,
                        reason: "gm_preemptive_phys_ward",
                        intent: ActionIntent::PhysWard(Some(threat_ref)),
                    };
                }
            }
        }

        blackboard.commit(&best.intent);
        decisions.push((actor, best));
    }

    TeamTurnPlan {
        decisions,
        blackboard,
    }
}

fn plan_sovereign_focus(
    features: &BattleFeatures,
    tracker: &PlayerTelemetryTracker,
) -> Option<UnitRef> {
    // Priority 1: Immediately corpse-camp any opponent revived on the prior turn!
    if let Some(revived) = features
        .alive_enemies()
        .into_iter()
        .find(|e| {
            !e.is_pet
                && !e.is_stealthed
                && !e.is_phys_immune
                && tracker.recently_revived_opponents.contains(&e.unit_ref)
        })
    {
        return Some(revived.unit_ref);
    }
    plan_default_focus(features)
}

fn plan_default_focus(features: &BattleFeatures) -> Option<UnitRef> {
    let alive = features.alive_enemies();
    alive
        .iter()
        .copied()
        .filter(|e| !e.is_pet && !e.is_stealthed && !e.is_phys_immune)
        .max_by(|a, b| {
            let score_of = |e: &crate::features::UnitFeature| -> f32 {
                let role_w = match e.class_id {
                    Some(ClassId::Xuanlei) => 46.0,
                    Some(ClassId::Tianjian) => 44.0,
                    Some(ClassId::Lingxu) => 30.0,
                    Some(ClassId::Jishi) => 22.0,
                    None => 0.0,
                };
                let fragility = (1.0 - e.hp_pct) * 115.0
                    + (7500.0 - e.effective_ehp().min(7500) as f32) / 110.0;
                let camp = if e.is_corpse_camp_priority { 48.0 } else { 0.0 };
                let ward_pen = if e.has_phys_ward || e.has_magic_ward {
                    -12.0
                } else {
                    0.0
                };
                role_w + fragility + camp + ward_pen
            };
            score_of(a).total_cmp(&score_of(b))
        })
        .map(|e| e.unit_ref)
}

// ============================================================================
// Strict Latency-Budget Timeout Circuit Breaker & Legality Sanitizer
// ============================================================================

/// Safety wrapper around any experimental / search / neural `BattlePolicy`.
///
/// Guarantees:
/// 1. **Timeout & Failure Circuit Breaker**: if `primary` returns `Err(PolicyFailure::*)`, exceeds
///    `view.budget.max_duration_ms`, or omits alive allies, seamlessly falls back to `< 1ms`
///    calibrated `UtilityBattlePolicy` (`fallback_triggered = true`).
/// 2. **Mandatory Legality Sanitizer**: validates every emitted `(actor, TurnCommand)` against
///    `view.is_command_legal`, repairing any illegal command via fast utility fallback so zero
///    illegal commands ever reach `game-server` or `agent-fleet`.
pub struct FallbackGuardedPolicy<P: BattlePolicy> {
    id: String,
    primary: P,
    fallback: UtilityBattlePolicy,
    enforce_wall_clock_deadline: bool,
}

impl<P: BattlePolicy> FallbackGuardedPolicy<P> {
    pub fn new(primary: P) -> Self {
        let id = format!("guarded({})", primary.policy_id());
        Self {
            id,
            primary,
            fallback: UtilityBattlePolicy::calibrated_guild_war(),
            enforce_wall_clock_deadline: true,
        }
    }

    pub fn with_fallback(mut self, fallback: UtilityBattlePolicy) -> Self {
        self.fallback = fallback;
        self
    }

    pub fn with_wall_clock_enforcement(mut self, enabled: bool) -> Self {
        self.enforce_wall_clock_deadline = enabled;
        self
    }

    pub fn primary(&self) -> &P {
        &self.primary
    }

    pub fn primary_mut(&mut self) -> &mut P {
        &mut self.primary
    }
}

impl<P: BattlePolicy> BattlePolicy for FallbackGuardedPolicy<P> {
    fn policy_id(&self) -> &str {
        &self.id
    }

    fn observe_turn(&mut self, side: BattleSide, turn: u16, events: &[BattleEvent]) {
        self.primary.observe_turn(side, turn, events);
        self.fallback.observe_turn(side, turn, events);
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let timer = MonotonicTimer::start();
        let budget_us = view.budget.max_duration_ms.saturating_mul(1000);
        let alive_allies: BTreeSet<(u8, u8)> = view
            .alive_ally_units()
            .into_iter()
            .map(unit_key)
            .collect();

        let primary_res = self.primary.try_decide_team_turn(view);
        let primary_elapsed_us = timer.elapsed_us();

        let timed_out = self.enforce_wall_clock_deadline
            && budget_us > 0
            && primary_elapsed_us > budget_us;

        let mut output = match primary_res {
            Ok(out) if !timed_out && !out.decisions.is_empty() => out,
            _ => {
                let mut fb = self.fallback.decide_team_turn(view);
                fb.fallback_triggered = true;
                fb.elapsed_us = timer.elapsed_us();
                return fb;
            }
        };

        // Verify all alive allies are covered and every single command is strictly legal!
        let mut seen: BTreeSet<(u8, u8)> = BTreeSet::new();
        let mut repaired_count = 0usize;
        let mut sanitized = Vec::with_capacity(alive_allies.len());
        let mut fallback_cache: Option<TeamTurnPlan> = None;

        for mut dec in output.decisions {
            let key = unit_key(dec.actor);
            if !alive_allies.contains(&key) || !seen.insert(key) {
                repaired_count += 1;
                continue;
            }
            if !view.is_command_legal(dec.actor, &dec.command) {
                repaired_count += 1;
                let plan = fallback_cache.get_or_insert_with(|| {
                    TeamDecisionPlanner::decide_team_turn_with_strategy(
                        view.engine,
                        view.data,
                        view.side,
                        &self.fallback.strategy,
                    )
                });
                let repair_cmd = plan
                    .decisions
                    .iter()
                    .find(|(u, _)| *u == dec.actor)
                    .map(|(_, a)| a.command.clone())
                    .filter(|c| view.is_command_legal(dec.actor, c))
                    .unwrap_or(TurnCommand::Defend);
                dec.command = repair_cmd;
                dec.reason = "sanitizer_illegal_command_repair".into();
            }
            sanitized.push(dec);
        }

        // Fill any missing alive allies cleanly from calibrated fallback
        if seen.len() < alive_allies.len() {
            let plan = fallback_cache.get_or_insert_with(|| {
                TeamDecisionPlanner::decide_team_turn_with_strategy(
                    view.engine,
                    view.data,
                    view.side,
                    &self.fallback.strategy,
                )
            });
            for (u, a) in &plan.decisions {
                if alive_allies.contains(&unit_key(*u)) && seen.insert(unit_key(*u)) {
                    repaired_count += 1;
                    let cmd = if view.is_command_legal(*u, &a.command) {
                        a.command.clone()
                    } else {
                        TurnCommand::Defend
                    };
                    sanitized.push(UnitPolicyDecision {
                        actor: *u,
                        command: cmd,
                        score: a.score,
                        reason: "sanitizer_missing_ally_fill".into(),
                        action_probs: Vec::new(),
                    });
                }
            }
        }

        output.decisions = sanitized;
        output.illegal_repairs = output.illegal_repairs.saturating_add(repaired_count);
        output.elapsed_us = timer.elapsed_us();
        if output.value_estimate.is_none() {
            output.value_estimate = Some(estimate_board_value(view.engine, view.side));
        }
        output
    }
}

// ============================================================================
// Softmax Sampling & Conversion Helpers
// ============================================================================

fn select_candidate_with_softmax(
    view: &PartialBattleView<'_>,
    actor: UnitRef,
    mut candidates: Vec<ScoredAction>,
    temperature: f32,
    blunder_rate: f32,
    rng: &mut DeterministicRng,
) -> (ScoredAction, Vec<ActionProb>) {
    if candidates.is_empty() {
        let fb = ScoredAction {
            command: TurnCommand::Defend,
            score: 0.0,
            reason: "fallback_defend",
            intent: ActionIntent::Defend,
        };
        let probs = vec![ActionProb {
            command: TurnCommand::Defend,
            probability: 1.0,
            q_value: Some(0.0),
        }];
        return (fb, probs);
    }

    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));

    // Compute calibrated Softmax distribution π over top candidates (tau=18 for diagnostic π when deterministic)
    let eval_tau = if temperature > 1e-3 { temperature } else { 18.0 };
    let max_s = candidates[0].score;
    let exps: Vec<f32> = candidates
        .iter()
        .map(|c| ((c.score - max_s) / eval_tau).clamp(-30.0, 0.0).exp())
        .collect();
    let sum_exp: f32 = exps.iter().sum::<f32>().max(1e-9);
    let probs: Vec<ActionProb> = candidates
        .iter()
        .zip(exps.iter())
        .take(8)
        .map(|(c, &e)| ActionProb {
            command: c.command.clone(),
            probability: e / sum_exp,
            q_value: Some(c.score),
        })
        .collect();

    // Novice/Standard intentional human-like blunder sampling (strictly legal actions only!)
    if blunder_rate > 0.0 && rng.gen_f32() < blunder_rate {
        let legal = view.legal_commands_for(actor);
        if !legal.is_empty() {
            let pick_cmd = legal[rng.gen_index(legal.len())].clone();
            let chosen = ScoredAction {
                command: pick_cmd,
                score: 0.0,
                reason: "difficulty_controlled_blunder",
                intent: ActionIntent::Support,
            };
            return (chosen, probs);
        }
    }

    if temperature <= 1e-3 {
        let chosen = candidates.swap_remove(0);
        return (chosen, probs);
    }

    // Sample according to Softmax(score / temperature)
    let mut draw = rng.gen_f32() * sum_exp;
    let mut chosen_idx = 0usize;
    for (idx, &w) in exps.iter().enumerate() {
        if draw <= w {
            chosen_idx = idx;
            break;
        }
        draw -= w;
    }
    let chosen = candidates.swap_remove(chosen_idx);
    (chosen, probs)
}

fn plan_to_policy_output(
    policy_id: &str,
    plan: TeamTurnPlan,
    engine: &BattleEngine,
    side: BattleSide,
    elapsed_us: u64,
) -> TeamPolicyOutput {
    let decisions = plan
        .decisions
        .into_iter()
        .map(|(actor, act)| UnitPolicyDecision {
            actor,
            command: act.command.clone(),
            score: act.score,
            reason: act.reason.to_string(),
            action_probs: vec![ActionProb {
                command: act.command,
                probability: 1.0,
                q_value: Some(act.score),
            }],
        })
        .collect();
    TeamPolicyOutput {
        policy_id: policy_id.to_string(),
        decisions,
        value_estimate: Some(estimate_board_value(engine, side)),
        elapsed_us,
        fallback_triggered: false,
        illegal_repairs: 0,
    }
}
