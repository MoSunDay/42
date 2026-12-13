//! Heterogeneous opponent policy pool for 10v10 arena evaluation.
//!
//! Unifies all rule/smart-NPC controllers behind a single serializable `PolicySpec`
//! and stateful `ArenaController`, ready for future `SearchSolver` and `NeuralPolicy` plugins.

use game_ai::{
    decide_hexagram_sovereign_turn, decide_star_mansion_turn, BattleFeatures, BattlePolicy,
    CombatProfile, DecisionBudget, DifficultyNpcPolicy, DifficultyTier, PartialBattleView,
    PlayerTelemetryTracker, StarMansionFormation, StrategyConfig, TeamDecisionPlanner,
    UtilityWeights,
};
use game_core::battle::{is_sealed_all, is_sealed_artifact, is_sealed_magic, BattleEngine};
use game_core::DeterministicRng;
use game_data::{ClassId, GameData, TargetScope};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, TurnCommand, UnitRef};

use crate::search::{
    BanditAlgorithm, IsMctsConfig, IsMctsSolver, OpponentBeliefTracker, SmMctsConfig, SmMctsSolver,
};

/// Declarative, TOML/JSON-serializable policy selector for one team in an arena scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolicySpec {
    /// Guild-war all-in Utility AI (`CombatProfile::GuildWarAllIn`).
    UtilityGuildWar,
    /// Data-calibrated Guild-war Utility AI (`UtilityWeights::calibrated_v1()`).
    UtilityCalibratedGuildWar,
    /// Balanced Utility AI (`CombatProfile::Balanced`).
    UtilityBalanced,
    /// Conservative artifact-saving Utility AI (`CombatProfile::Conservative`).
    UtilityConservative,
    /// Custom focus-role & aggressiveness Utility AI.
    UtilityFocus {
        profile: CombatProfile,
        focus_role: Option<ClassId>,
        aggressiveness: f32,
    },
    /// 二十八宿 themed elite formation NPC AI.
    StarMansion { formation: StarMansionFormation },
    /// 六十四卦 full-artifact smart NPC AI backed by fair public-event `PlayerTelemetryTracker`.
    HexagramSovereign,
    /// Controllable 5-tier Smart NPC difficulty (`Novice`/`Standard`/`Elite`/`Master`/`Grandmaster`).
    NpcDifficulty { tier: DifficultyTier },
    /// Pure-Rust Simultaneous-Move MCTS solver (RM+ / Exp3-UCT / Decoupled PUCT).
    SmMcts {
        algorithm: BanditAlgorithm,
        max_iterations: u32,
        max_duration_ms: u64,
    },
    /// Fog-of-War multi-world Determinized Information-Set MCTS solver.
    IsMcts {
        num_worlds: usize,
        per_world_iterations: u32,
    },
    /// Deterministic uniform-random legal action baseline (sanity floor for Elo/strength calibration).
    RandomLegal,
}

impl PolicySpec {
    pub fn label(&self) -> String {
        match self {
            Self::UtilityGuildWar => "UtilityGuildWar".into(),
            Self::UtilityCalibratedGuildWar => "UtilityCalibratedGuildWar".into(),
            Self::UtilityBalanced => "UtilityBalanced".into(),
            Self::UtilityConservative => "UtilityConservative".into(),
            Self::UtilityFocus {
                profile,
                focus_role,
                aggressiveness,
            } => format!("UtilityFocus({profile:?},focus={focus_role:?},agg={aggressiveness:.2})"),
            Self::StarMansion { formation } => format!("StarMansion({formation:?})"),
            Self::HexagramSovereign => "HexagramSovereign".into(),
            Self::NpcDifficulty { tier } => format!("NpcDifficulty({tier:?})"),
            Self::SmMcts {
                algorithm,
                max_iterations,
                ..
            } => format!("SmMcts({algorithm:?},iters={max_iterations})"),
            Self::IsMcts {
                num_worlds,
                per_world_iterations,
            } => format!("IsMcts(w={num_worlds},iters={per_world_iterations})"),
            Self::RandomLegal => "RandomLegal".into(),
        }
    }
}

/// Stateful per-side decision controller executing one `PolicySpec` across a 10v10 battle.
#[derive(Debug)]
pub struct ArenaController {
    spec: PolicySpec,
    side: BattleSide,
    tracker: PlayerTelemetryTracker,
    belief: OpponentBeliefTracker,
    difficulty_policy: Option<DifficultyNpcPolicy>,
    rng: DeterministicRng,
    turn_counter: u64,
    seed: u64,
}

impl ArenaController {
    pub fn new(spec: PolicySpec, side: BattleSide, seed: u64) -> Self {
        let difficulty_policy = match &spec {
            PolicySpec::NpcDifficulty { tier } => Some(DifficultyNpcPolicy::new(*tier)),
            _ => None,
        };
        Self {
            spec,
            side,
            tracker: PlayerTelemetryTracker::new(),
            belief: OpponentBeliefTracker::new(side),
            difficulty_policy,
            rng: DeterministicRng::new(seed),
            turn_counter: 0,
            seed,
        }
    }

    pub fn spec(&self) -> &PolicySpec {
        &self.spec
    }

    /// Observe public turn events after `resolve_turn` (strictly zero peeking into hidden commands).
    pub fn observe_turn(&mut self, turn: u16, events: &[BattleEvent]) {
        if matches!(self.spec, PolicySpec::HexagramSovereign) {
            self.tracker.observe_turn(self.side, turn, events);
        }
        if let Some(dp) = &mut self.difficulty_policy {
            dp.observe_turn(self.side, turn, events);
        }
    }

    /// Produce commands for all alive units on `self.side` for the current turn.
    pub fn decide_turn(
        &mut self,
        engine: &BattleEngine,
        data: &GameData,
    ) -> Vec<(UnitRef, TurnCommand)> {
        match &self.spec {
            PolicySpec::UtilityGuildWar => {
                let strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
                TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, self.side, &strat)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::UtilityCalibratedGuildWar => {
                let strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn)
                    .with_weights(UtilityWeights::calibrated_v1());
                TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, self.side, &strat)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::UtilityBalanced => {
                let strat = StrategyConfig::from_profile(CombatProfile::Balanced);
                TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, self.side, &strat)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::UtilityConservative => {
                let strat = StrategyConfig::from_profile(CombatProfile::Conservative);
                TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, self.side, &strat)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::UtilityFocus {
                profile,
                focus_role,
                aggressiveness,
            } => {
                let mut strat =
                    StrategyConfig::from_profile(*profile).with_aggressiveness(*aggressiveness);
                if let Some(role) = focus_role {
                    strat = strat.with_focus_role(*role);
                }
                TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, self.side, &strat)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::StarMansion { formation } => {
                decide_star_mansion_turn(engine, data, self.side, *formation)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::HexagramSovereign => {
                decide_hexagram_sovereign_turn(engine, data, self.side, &self.tracker)
                    .decisions
                    .into_iter()
                    .map(|(u, a)| (u, a.command))
                    .collect()
            }
            PolicySpec::NpcDifficulty { tier } => {
                self.turn_counter = self.turn_counter.saturating_add(1);
                let budget = DecisionBudget::realtime_npc(
                    self.seed
                        .wrapping_add(self.turn_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
                )
                .with_max_duration_ms(tier.profile().default_budget_ms);
                let view = PartialBattleView::new(engine, data, self.side, budget);
                let policy = self
                    .difficulty_policy
                    .get_or_insert_with(|| DifficultyNpcPolicy::new(*tier));
                policy.decide_team_turn(&view).into_commands()
            }
            PolicySpec::SmMcts {
                algorithm,
                max_iterations,
                max_duration_ms,
            } => {
                self.turn_counter = self.turn_counter.saturating_add(1);
                let mut cfg = SmMctsConfig::fast_realtime(
                    self.seed
                        .wrapping_add(self.turn_counter.wrapping_mul(0xBF58_476D_1CE4_E5B9)),
                );
                cfg.algorithm = *algorithm;
                cfg.max_iterations = *max_iterations;
                cfg.max_duration_ms = *max_duration_ms;
                SmMctsSolver::search(engine, data, self.side, &cfg).chosen_commands
            }
            PolicySpec::IsMcts {
                num_worlds,
                per_world_iterations,
            } => {
                self.turn_counter = self.turn_counter.saturating_add(1);
                let mut cfg = IsMctsConfig::fast_fog(
                    self.seed
                        .wrapping_add(self.turn_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
                );
                cfg.num_worlds = *num_worlds;
                cfg.per_world_mcts.max_iterations = *per_world_iterations;
                IsMctsSolver::search(engine, data, self.side, &self.belief, &cfg).chosen_commands
            }
            PolicySpec::RandomLegal => self.decide_random_legal(engine, data),
        }
    }

    fn decide_random_legal(
        &mut self,
        engine: &BattleEngine,
        data: &GameData,
    ) -> Vec<(UnitRef, TurnCommand)> {
        let features = BattleFeatures::extract(engine, data, self.side);
        let allies: Vec<UnitRef> = features.alive_allies().into_iter().map(|u| u.unit_ref).collect();
        let dead_allies: Vec<UnitRef> = features
            .dead_allies()
            .into_iter()
            .map(|u| u.unit_ref)
            .collect();

        let mut decisions = Vec::with_capacity(allies.len());
        for &actor in &allies {
            let Some(u) = engine.unit(actor) else {
                continue;
            };
            let enemies: Vec<UnitRef> = features
                .targetable_enemies_for(actor)
                .into_iter()
                .map(|e| e.unit_ref)
                .collect();

            let mut cmds = vec![TurnCommand::Defend];

            if !is_sealed_all(&u.statuses) {
                for &en in &enemies {
                    cmds.push(TurnCommand::BasicAttack { target: en });
                }
            }

            if !is_sealed_all(&u.statuses) && !is_sealed_magic(&u.statuses) {
                if u.is_pet {
                    if let Some(arch) = u.pet_archetype_id.as_deref() {
                        for ps in data.pet_skills_for(arch) {
                            if u.mp >= ps.mp_cost && u.skill_cooldown(&ps.id) == 0 {
                                push_skill_targets(
                                    &ps.id,
                                    ps.target,
                                    actor,
                                    &enemies,
                                    &allies,
                                    &dead_allies,
                                    &mut cmds,
                                );
                            }
                        }
                    }
                } else if let Some(cid) = u.class_id {
                    if let Some(cls) = data.class(cid) {
                        for sk in &cls.skills {
                            if sk
                                .required_talent
                                .as_deref()
                                .is_some_and(|t| u.talent_rank(t) == 0)
                            {
                                continue;
                            }
                            if u.mp >= sk.mp_cost {
                                push_skill_targets(
                                    &sk.id,
                                    sk.target,
                                    actor,
                                    &enemies,
                                    &allies,
                                    &dead_allies,
                                    &mut cmds,
                                );
                            }
                        }
                    }
                }
            }

            if !u.is_pet && !is_sealed_all(&u.statuses) && !is_sealed_artifact(&u.statuses) {
                for slot_idx in 0..10u8 {
                    if let Some(inst) = u.artifacts.get(slot_idx as usize) {
                        if let Some(spec) = data.artifact(&inst.artifact_id) {
                            let has_charge = !engine.context().is_pvp()
                                || inst.charges >= data.artifacts.pvp_charge_cost_per_cast;
                            if u.rage >= spec.rage_cost && has_charge {
                                let tgt = match spec.target {
                                    TargetScope::EnemySingle
                                    | TargetScope::EnemyMulti
                                    | TargetScope::EnemyAll => enemies.first().copied(),
                                    TargetScope::AllyDeadSingle | TargetScope::AllyDeadAll => {
                                        dead_allies.first().copied()
                                    }
                                    _ => Some(actor),
                                };
                                if let Some(target) = tgt {
                                    cmds.push(TurnCommand::UseArtifact {
                                        artifact_slot: slot_idx,
                                        target,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            let pick = self.rng.gen_index(cmds.len());
            decisions.push((actor, cmds.swap_remove(pick)));
        }
        decisions
    }
}

fn push_skill_targets(
    skill_id: &str,
    scope: TargetScope,
    actor: UnitRef,
    enemies: &[UnitRef],
    allies: &[UnitRef],
    dead_allies: &[UnitRef],
    out: &mut Vec<TurnCommand>,
) {
    match scope {
        TargetScope::SelfOnly => out.push(TurnCommand::UseSkill {
            skill_id: skill_id.to_string(),
            target: actor,
        }),
        TargetScope::EnemySingle | TargetScope::EnemyMulti | TargetScope::EnemyAll => {
            if let Some(&target) = enemies.first() {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target,
                });
            }
        }
        TargetScope::AllySingle | TargetScope::AllyMulti | TargetScope::AllyAll => {
            if let Some(&target) = allies.first() {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target,
                });
            }
        }
        TargetScope::AllyDeadSingle | TargetScope::AllyDeadAll => {
            if let Some(&target) = dead_allies.first() {
                out.push(TurnCommand::UseSkill {
                    skill_id: skill_id.to_string(),
                    target,
                });
            }
        }
    }
}
