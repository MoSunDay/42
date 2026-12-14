//! Declarative Boss Script types & runtime for Five Peaks Purge and Nine Heavens Tower.

use std::collections::{BTreeMap, BTreeSet};

use game_core::battle::{unit_key, BattleEngine};
use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::BattleSide;

use crate::blackboard::TeamBlackboard;
use crate::budget::{ArtifactBudgetPolicy, CombatProfile};
use crate::class_ai::StrategyConfig;
use crate::features::BattleFeatures;
use crate::utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};

use super::eval::{apply_directive, trigger_matches};

/// Declarative condition that activates a `BossRule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BossTrigger {
    OnTurnStart { turn: u16 },
    OnOddTurn,
    OnEvenTurn,
    OnTurnInterval { every: u16, offset: u16 },
    OnHpBelow { boss_slot: u8, pct: u8 },
    OnAllyDied { watched_slot: u8 },
    OnRageThreshold { boss_slot: u8, min_rage: u16 },
}

/// Target selection helper for scripted boss attacks/buffs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BossTargetPolicy {
    SelfUnit,
    LowestHpEnemy,
    HighestThreatEnemy,
    LowestHpAlly,
    SpecificAllySlot(u8),
}

/// Concrete scripted effect or forced turn command executed when a `BossRule` triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BossActionDirective {
    ForceSkill {
        actor_slot: u8,
        skill_id: String,
        target_policy: BossTargetPolicy,
    },
    ForceArtifact {
        actor_slot: u8,
        artifact_slot: u8,
        target_policy: BossTargetPolicy,
    },
    ApplyPhaseAura {
        actor_slot: u8,
        status_key: String,
        turns: u8,
        value: u32,
        bonus_rage: i16,
    },
    SummonGuardian {
        owner_slot: u8,
        loadout_slot: u8,
    },
    /// If one twin died while the partner is alive & unsealed, the surviving twin casts revive!
    ReviveTwinIfPartnerAlive {
        twin_a_slot: u8,
        twin_b_slot: u8,
    },
}

/// Single declarative rule inside a `BossScript`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BossRule {
    pub id: String,
    pub trigger: BossTrigger,
    pub one_shot: bool,
    pub telegraph_banner: String,
    pub directive: BossActionDirective,
}

/// Complete encounter mechanic script attached to a Five Peaks stage or Tower milestone floor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BossScript {
    pub encounter_id: String,
    pub title: String,
    pub rules: Vec<BossRule>,
}

/// Per-battle runtime state tracking one-shot phase triggers and emitted telegraph banners.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BossScriptRuntime {
    pub fired_one_shots: BTreeSet<usize>,
    pub telegraphs: Vec<(u16, String)>,
    pub triggered_rule_ids: Vec<(u16, String)>,
}

impl BossScriptRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluate boss mechanic rules first (highest priority), applying phase auras and collecting
    /// forced commands; then smoothly fall back to `Elite` Utility AI + `TeamBlackboard` for all
    /// remaining NPC units and regular turns.
    pub fn decide_boss_turn(
        &mut self,
        engine: &mut BattleEngine,
        data: &GameData,
        boss_side: BattleSide,
        script: &BossScript,
    ) -> TeamTurnPlan {
        let turn = engine.turn();
        let mut forced_cmds: BTreeMap<(u8, u8), ScoredAction> =
            BTreeMap::new();

        // Pre-pass: evaluate declarative triggers against current public state
        for (idx, rule) in script.rules.iter().enumerate() {
            if rule.one_shot && self.fired_one_shots.contains(&idx) {
                continue;
            }
            if !trigger_matches(engine, boss_side, turn, &rule.trigger) {
                continue;
            }

            let applied = apply_directive(
                engine,
                data,
                boss_side,
                &rule.directive,
                &mut forced_cmds,
            );
            if applied {
                if rule.one_shot {
                    self.fired_one_shots.insert(idx);
                }
                self.telegraphs.push((turn, rule.telegraph_banner.clone()));
                self.triggered_rule_ids.push((turn, rule.id.clone()));
            }
        }

        // Now extract fresh features (reflecting any newly applied phase auras!) and plan remaining NPCs
        let features = BattleFeatures::extract(engine, data, boss_side);
        let strategy = StrategyConfig {
            profile: CombatProfile::Balanced,
            focus_role: None,
            aggressiveness: 1.10,
            artifact_budget_override: Some(ArtifactBudgetPolicy::PveFree),
            weights: crate::UtilityWeights::legacy_baseline(),
        };
        let budget = strategy.resolve_budget(&features);
        let mut blackboard = TeamBlackboard::new();
        let mut decisions = Vec::new();

        for actor in features.ally_decision_order() {
            let best = if let Some(forced) = forced_cmds.remove(&unit_key(actor)) {
                forced
            } else {
                TeamDecisionPlanner::decide_single_unit_with_strategy(
                    engine,
                    data,
                    &features,
                    &blackboard,
                    budget,
                    &strategy,
                    actor,
                )
            };
            blackboard.commit(&best.intent);
            decisions.push((actor, best));
        }

        TeamTurnPlan {
            decisions,
            blackboard,
        }
    }
}

