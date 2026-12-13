//! Declarative Boss Phase Mechanism Script Engine (`BossScript`) for:
//! - 五岳诛邪 (Five Peaks Purge — 5 distinct puzzle/mechanic stages)
//! - 九重问道塔 (Nine Heavens Tower — 10 milestone guardian bosses at floors 5..=50)
//!
//! Blends top-priority declarative mechanic hooks with the `Elite` Utility AI + `TeamBlackboard`
//! for all regular turns and sidekicks.

use std::collections::BTreeSet;

use game_core::battle::{apply_or_refresh_status, unit_key, BattleEngine};
use game_core::{
    compute_character_base_stats, generate_pet, ArtifactInstance, ArtifactLoadout, BattleUnitInit,
    DeterministicRng, SkillBuild,
};
use game_data::{ClassId, GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, TalentAllocation, TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::{ArtifactBudgetPolicy, CombatProfile};
use crate::class_ai::StrategyConfig;
use crate::features::BattleFeatures;
use crate::utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};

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
        let mut forced_cmds: std::collections::BTreeMap<(u8, u8), ScoredAction> =
            std::collections::BTreeMap::new();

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

fn trigger_matches(
    engine: &BattleEngine,
    boss_side: BattleSide,
    turn: u16,
    trigger: &BossTrigger,
) -> bool {
    match trigger {
        BossTrigger::OnTurnStart { turn: t } => turn == *t,
        BossTrigger::OnOddTurn => turn % 2 == 1,
        BossTrigger::OnEvenTurn => turn.is_multiple_of(2),
        BossTrigger::OnTurnInterval { every, offset } => {
            *every > 0 && turn >= *offset && (turn - *offset).is_multiple_of(*every)
        }
        BossTrigger::OnHpBelow { boss_slot, pct } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *boss_slot,
            };
            engine.unit(u_ref).is_some_and(|u| {
                u.alive && ((u.hp as u64 * 100) / u.stats.hp.max(1) as u64) <= (*pct as u64)
            })
        }
        BossTrigger::OnAllyDied { watched_slot } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *watched_slot,
            };
            engine.unit(u_ref).is_some_and(|u| !u.alive)
        }
        BossTrigger::OnRageThreshold {
            boss_slot,
            min_rage,
        } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *boss_slot,
            };
            engine
                .unit(u_ref)
                .is_some_and(|u| u.alive && u.rage >= *min_rage)
        }
    }
}

fn resolve_target_policy(
    engine: &BattleEngine,
    boss_side: BattleSide,
    actor: UnitRef,
    policy: BossTargetPolicy,
) -> UnitRef {
    let features = BattleFeatures::extract(engine, &GameData::load_embedded().unwrap(), boss_side);
    match policy {
        BossTargetPolicy::SelfUnit => actor,
        BossTargetPolicy::LowestHpEnemy => features
            .alive_enemies()
            .into_iter()
            .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
            .map(|u| u.unit_ref)
            .unwrap_or(actor),
        BossTargetPolicy::HighestThreatEnemy => features
            .alive_enemies()
            .into_iter()
            .max_by(|a, b| a.threat_score.total_cmp(&b.threat_score))
            .map(|u| u.unit_ref)
            .unwrap_or(actor),
        BossTargetPolicy::LowestHpAlly => features
            .alive_allies()
            .into_iter()
            .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
            .map(|u| u.unit_ref)
            .unwrap_or(actor),
        BossTargetPolicy::SpecificAllySlot(s) => UnitRef {
            side: boss_side,
            slot: s,
        },
    }
}

fn apply_directive(
    engine: &mut BattleEngine,
    data: &GameData,
    boss_side: BattleSide,
    directive: &BossActionDirective,
    forced: &mut std::collections::BTreeMap<(u8, u8), ScoredAction>,
) -> bool {
    match directive {
        BossActionDirective::ApplyPhaseAura {
            actor_slot,
            status_key,
            turns,
            value,
            bonus_rage,
        } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *actor_slot,
            };
            let Some(u) = engine.unit_mut(u_ref) else {
                return false;
            };
            if !u.alive {
                return false;
            }
            if !status_key.is_empty() && *turns > 0 {
                apply_or_refresh_status(&mut u.statuses, status_key.clone(), *turns, *value);
            }
            if *bonus_rage != 0 {
                let _ = u.change_rage(*bonus_rage);
            }
            true
        }
        BossActionDirective::ForceSkill {
            actor_slot,
            skill_id,
            target_policy,
        } => {
            let actor = UnitRef {
                side: boss_side,
                slot: *actor_slot,
            };
            if forced.contains_key(&unit_key(actor)) {
                return false;
            }
            let can_cast = engine.unit(actor).is_some_and(|u| {
                u.alive
                    && !game_core::battle::is_resting(&u.statuses)
                    && !game_core::battle::is_sealed_all(&u.statuses)
                    && !game_core::battle::is_sealed_magic(&u.statuses)
                    && data.skill(skill_id).is_some_and(|sk| u.mp >= sk.mp_cost)
            });
            if !can_cast {
                return false;
            }
            let target = resolve_target_policy(engine, boss_side, actor, *target_policy);
            forced.insert(
                unit_key(actor),
                ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill_id.clone(),
                        target,
                    },
                    score: 500.0,
                    reason: "boss_script_force_skill",
                    intent: ActionIntent::AoEDamage,
                },
            );
            true
        }
        BossActionDirective::ForceArtifact {
            actor_slot,
            artifact_slot,
            target_policy,
        } => {
            let actor = UnitRef {
                side: boss_side,
                slot: *actor_slot,
            };
            if forced.contains_key(&unit_key(actor)) {
                return false;
            }
            let can_cast = engine.unit(actor).is_some_and(|u| {
                u.alive
                    && !game_core::battle::is_resting(&u.statuses)
                    && !game_core::battle::is_sealed_all(&u.statuses)
                    && !game_core::battle::is_sealed_artifact(&u.statuses)
                    && u.artifacts
                        .get(*artifact_slot as usize)
                        .and_then(|a| data.artifact(&a.artifact_id))
                        .is_some_and(|spec| u.rage >= spec.rage_cost)
            });
            if !can_cast {
                return false;
            }
            let target = resolve_target_policy(engine, boss_side, actor, *target_policy);
            forced.insert(
                unit_key(actor),
                ScoredAction {
                    command: TurnCommand::UseArtifact {
                        artifact_slot: *artifact_slot,
                        target,
                    },
                    score: 520.0,
                    reason: "boss_script_force_artifact",
                    intent: ActionIntent::GroupHeal,
                },
            );
            true
        }
        BossActionDirective::SummonGuardian {
            owner_slot,
            loadout_slot,
        } => {
            let owner = UnitRef {
                side: boss_side,
                slot: *owner_slot,
            };
            if forced.contains_key(&unit_key(owner)) {
                return false;
            }
            if engine.validate_summon_pet(data, owner, *loadout_slot).is_err() {
                return false;
            }
            forced.insert(
                unit_key(owner),
                ScoredAction {
                    command: TurnCommand::SummonPet {
                        loadout_slot: *loadout_slot,
                    },
                    score: 510.0,
                    reason: "boss_script_summon_guardian",
                    intent: ActionIntent::SummonPet,
                },
            );
            true
        }
        BossActionDirective::ReviveTwinIfPartnerAlive {
            twin_a_slot,
            twin_b_slot,
        } => {
            let a_ref = UnitRef {
                side: boss_side,
                slot: *twin_a_slot,
            };
            let b_ref = UnitRef {
                side: boss_side,
                slot: *twin_b_slot,
            };
            let a_alive = engine.unit(a_ref).is_some_and(|u| u.alive);
            let b_alive = engine.unit(b_ref).is_some_and(|u| u.alive);
            let (reviver, fallen) = match (a_alive, b_alive) {
                (true, false) => (a_ref, b_ref),
                (false, true) => (b_ref, a_ref),
                _ => return false, // Both alive or BOTH defeated (puzzle solved!)
            };
            if forced.contains_key(&unit_key(reviver)) {
                return false;
            }
            // If reviver is sealed, twin revive is cleanly interrupted by player control!
            let sealed = engine.unit(reviver).is_some_and(|u| {
                game_core::battle::is_sealed_all(&u.statuses)
                    || game_core::battle::is_sealed_artifact(&u.statuses)
            });
            if sealed {
                return false;
            }
            // Twin uses equipped 返魂招灵篆 (slot 0) or revival medicine to resurrect partner
            let has_revive_art = engine.unit(reviver).is_some_and(|u| {
                u.artifacts
                    .get(0)
                    .is_some_and(|a| a.artifact_id == "art_fanhun_talisman")
                    && u.rage >= 120
            });
            let cmd = if has_revive_art {
                TurnCommand::UseArtifact {
                    artifact_slot: 0,
                    target: fallen,
                }
            } else if let Some(revive_med_id) = crate::item_selector::select_battle_medicine_id(
                data,
                game_data::ItemSubCategory::HealHp,
                true,
            ) {
                TurnCommand::UseMedicine {
                    medicine_id: revive_med_id,
                    target: fallen,
                }
            } else {
                return false;
            };
            forced.insert(
                unit_key(reviver),
                ScoredAction {
                    command: cmd,
                    score: 540.0,
                    reason: "boss_script_twin_revive",
                    intent: ActionIntent::Revive(fallen),
                },
            );
            true
        }
    }
}

// ============================================================================
// 1. 五岳诛邪 (Five Peaks Purge — Stages 1..=5)
// ============================================================================

/// Spawn one of the 5 Five Peaks Purge (`五岳诛邪`) puzzle Boss encounters + its declarative `BossScript`.
pub fn build_five_peaks_encounter(
    data: &GameData,
    stage: u8,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, BossScript) {
    let mut rng = DeterministicRng::new(seed ^ (stage as u64 * 0x5555));
    let scale = 0.85 + (stage.clamp(1, 5) as f32 - 1.0) * 0.08;

    match stage.clamp(1, 5) {
        1 => {
            // Stage 1: 东岳泰山 · 玄冰赤焰双煞 (Twin Frost/Flame Revive Puzzle)
            let units = vec![
                boss_unit(data, side, 0, ClassId::Xuanlei, "东岳·玄冰煞", scale * 1.15, &["art_fanhun_talisman"], &[], &mut rng),
                boss_unit(data, side, 1, ClassId::Tianjian, "东岳·赤焰煞", scale * 1.15, &["art_fanhun_talisman"], &[], &mut rng),
                boss_unit(data, side, 2, ClassId::Lingxu, "泰山·霜风侍", scale * 0.85, &[], &[], &mut rng),
                boss_unit(data, side, 3, ClassId::Jishi, "泰山·松灵医", scale * 0.85, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_1".into(),
                title: "东岳泰山·玄冰赤焰双煞".into(),
                rules: vec![
                    BossRule {
                        id: "twin_a_died_revive".into(),
                        trigger: BossTrigger::OnAllyDied { watched_slot: 0 },
                        one_shot: false,
                        telegraph_banner: "【双煞共生】赤焰煞感应同源陨落，试图唤起玄冰煞！".into(),
                        directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                            twin_a_slot: 0,
                            twin_b_slot: 1,
                        },
                    },
                    BossRule {
                        id: "twin_b_died_revive".into(),
                        trigger: BossTrigger::OnAllyDied { watched_slot: 1 },
                        one_shot: false,
                        telegraph_banner: "【双煞共生】玄冰煞感应同源陨落，试图唤起赤焰煞！".into(),
                        directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                            twin_a_slot: 0,
                            twin_b_slot: 1,
                        },
                    },
                ],
            };
            (units, script)
        }
        2 => {
            // Stage 2: 西岳华山 · 阴阳剑阵灵尊 (Odd/Even Physical Counter vs Magic Ward Switch)
            let units = vec![
                boss_unit(data, side, 0, ClassId::Tianjian, "西岳·阴阳剑尊", scale * 1.25, &["art_pojun_sword"], &[], &mut rng),
                boss_unit(data, side, 1, ClassId::Tianjian, "华山·青锋卫", scale * 0.90, &[], &[], &mut rng),
                boss_unit(data, side, 2, ClassId::Xuanlei, "华山·紫霞法", scale * 0.90, &[], &[], &mut rng),
                boss_unit(data, side, 3, ClassId::Jishi, "华山·玉泉医", scale * 0.88, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_2".into(),
                title: "西岳华山·阴阳剑阵灵尊".into(),
                rules: vec![
                    BossRule {
                        id: "odd_turn_phys_counter".into(),
                        trigger: BossTrigger::OnOddTurn,
                        one_shot: false,
                        telegraph_banner: "【奇数阳阵】阴阳剑尊开启物理防反姿态，宜用法术集火！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "counter_stance".into(),
                            turns: 1,
                            value: 25,
                            bonus_rage: 0,
                        },
                    },
                    BossRule {
                        id: "even_turn_magic_ward".into(),
                        trigger: BossTrigger::OnEvenTurn,
                        one_shot: false,
                        telegraph_banner: "【偶数阴阵】阴阳剑尊张开玄光法障，宜用物理破阵！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "magic_dmg_reduce".into(),
                            turns: 1,
                            value: 40,
                            bonus_rage: 0,
                        },
                    },
                ],
            };
            (units, script)
        }
        3 => {
            // Stage 3: 南岳衡山 · 赤霄祭坛司命 (Altar Rage Charge -> Interruptible via 锁魂镇岳铃!)
            let mut boss = boss_unit(
                data,
                side,
                0,
                ClassId::Xuanlei,
                "南岳·赤霄司命",
                scale * 1.22,
                &["art_lihuo_lamp"],
                &[],
                &mut rng,
            );
            boss.initial_rage = 60;
            let units = vec![
                boss,
                boss_unit(data, side, 1, ClassId::Lingxu, "衡山·朱火封", scale * 0.90, &[], &[], &mut rng),
                boss_unit(data, side, 2, ClassId::Xuanlei, "衡山·祭坛使", scale * 0.90, &[], &[], &mut rng),
                boss_unit(data, side, 3, ClassId::Jishi, "衡山·丹鼎医", scale * 0.88, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_3".into(),
                title: "南岳衡山·赤霄祭坛司命".into(),
                rules: vec![
                    BossRule {
                        id: "altar_rage_charge".into(),
                        trigger: BossTrigger::OnTurnInterval { every: 2, offset: 1 },
                        one_shot: false,
                        telegraph_banner: "【赤霄祭坛蓄力】司命汲取地火战意 +45，可用锁魂镇岳铃打断！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: String::new(),
                            turns: 0,
                            value: 0,
                            bonus_rage: 45,
                        },
                    },
                    BossRule {
                        id: "altar_rage_burst".into(),
                        trigger: BossTrigger::OnRageThreshold {
                            boss_slot: 0,
                            min_rage: 100,
                        },
                        one_shot: false,
                        telegraph_banner: "【赤霄天罚】祭坛战意盈满，释放离火双曜爆发！".into(),
                        directive: BossActionDirective::ForceArtifact {
                            actor_slot: 0,
                            artifact_slot: 0,
                            target_policy: BossTargetPolicy::LowestHpEnemy,
                        },
                    },
                ],
            };
            (units, script)
        }
        4 => {
            // Stage 4: 北岳恒山 · 玄冥封脉星君 (70% & 40% Phase Shifts + Summon Guardian!)
            let units = vec![
                boss_unit(
                    data,
                    side,
                    0,
                    ClassId::Lingxu,
                    "北岳·玄冥星君",
                    scale * 1.25,
                    &["art_taiqing_vase"],
                    &["pet_yunling", "pet_moyu_golem", "pet_xuanjia_turtle"],
                    &mut rng,
                ),
                boss_unit(data, side, 1, ClassId::Tianjian, "恒山·寒霜剑", scale * 0.92, &[], &[], &mut rng),
                boss_unit(data, side, 2, ClassId::Xuanlei, "恒山·冰魄法", scale * 0.92, &[], &[], &mut rng),
                boss_unit(data, side, 3, ClassId::Jishi, "恒山·霜华医", scale * 0.90, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_4".into(),
                title: "北岳恒山·玄冥封脉星君".into(),
                rules: vec![
                    BossRule {
                        id: "phase_70_guardian".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 70,
                        },
                        one_shot: true,
                        telegraph_banner: "【玄冥转相·70%】星君召出墨玉护法玄傀！".into(),
                        directive: BossActionDirective::SummonGuardian {
                            owner_slot: 0,
                            loadout_slot: 1,
                        },
                    },
                    BossRule {
                        id: "phase_40_cleanse".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 40,
                        },
                        one_shot: true,
                        telegraph_banner: "【玄冥绝境·40%】星君激活玄霜护道并汲满战意！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "patk_pdef_up".into(),
                            turns: 3,
                            value: 15,
                            bonus_rage: 60,
                        },
                    },
                ],
            };
            (units, script)
        }
        _ => {
            // Stage 5: 中岳嵩山 · 五岳镇厄魔尊 (Combined 70%/40% Phases + Guardian Summon + Rage Burst)
            let mut boss = boss_unit(
                data,
                side,
                0,
                ClassId::Tianjian,
                "中岳·五岳镇厄尊",
                scale * 1.30,
                &["art_pojun_sword", "art_xuanhuang_bell"],
                &["pet_cangyuan_chi", "pet_moyu_golem"],
                &mut rng,
            );
            boss.initial_rage = 70;
            let units = vec![
                boss,
                boss_unit(data, side, 1, ClassId::Lingxu, "嵩山·镇魔封", scale * 0.95, &["art_suohun_bell"], &[], &mut rng),
                boss_unit(data, side, 2, ClassId::Xuanlei, "嵩山·岳雷法", scale * 0.95, &[], &[], &mut rng),
                boss_unit(data, side, 3, ClassId::Jishi, "嵩山·灵岳医", scale * 0.95, &["art_ganlin_chalice"], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_5".into(),
                title: "中岳嵩山·五岳镇厄魔尊".into(),
                rules: vec![
                    BossRule {
                        id: "overlord_70_guardian".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 70,
                        },
                        one_shot: true,
                        telegraph_banner: "【五岳震荡·70%】镇厄尊召出墨玉玄傀护法！".into(),
                        directive: BossActionDirective::SummonGuardian {
                            owner_slot: 0,
                            loadout_slot: 1,
                        },
                    },
                    BossRule {
                        id: "overlord_40_aura".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 40,
                        },
                        one_shot: true,
                        telegraph_banner: "【五岳狂怒·40%】镇厄尊战意暴涨，速以锁魂镇岳铃压制！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "ally_patk_up".into(),
                            turns: 3,
                            value: 15,
                            bonus_rage: 40,
                        },
                    },
                    BossRule {
                        id: "overlord_rage_burst".into(),
                        trigger: BossTrigger::OnRageThreshold {
                            boss_slot: 0,
                            min_rage: 110,
                        },
                        one_shot: false,
                        telegraph_banner: "【岳裂破军】镇厄尊倾泻破军双锋剑斩杀！".into(),
                        directive: BossActionDirective::ForceArtifact {
                            actor_slot: 0,
                            artifact_slot: 0,
                            target_policy: BossTargetPolicy::LowestHpEnemy,
                        },
                    },
                ],
            };
            (units, script)
        }
    }
}

// ============================================================================
// 2. 九重问道塔 (Nine Heavens Tower — 10 Milestone Guardian Bosses: Floors 5..=50)
// ============================================================================

pub const TOWER_GUARDIAN_FLOORS: [u8; 10] = [5, 10, 15, 20, 25, 30, 35, 40, 45, 50];

/// Spawn the milestone Guardian Boss squad + `BossScript` for floors `5, 10, ..., 50`.
pub fn build_tower_guardian_encounter(
    data: &GameData,
    floor: u8,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, BossScript) {
    let tier = ((floor.clamp(5, 50) / 5) as usize).clamp(1, 10);
    let scale = 0.72 + (tier as f32 - 1.0) * 0.055; // Smooth progression from 0.72x (F5) to 1.215x (F50)
    let mut rng = DeterministicRng::new(seed ^ (floor as u64 * 0x9999));

    let (title, boss_cls, mechanic_idx): (&str, ClassId, usize) = match tier {
        1 => ("问道第5层·青竹剑侍", ClassId::Tianjian, 0),
        2 => ("问道第10层·玄墨符师", ClassId::Lingxu, 1),
        3 => ("问道第15层·赤炎丹使", ClassId::Jishi, 2),
        4 => ("问道第20层·雷音鼓将", ClassId::Xuanlei, 3),
        5 => ("问道第25层·冰火双童", ClassId::Xuanlei, 4),
        6 => ("问道第30层·玄甲巨傀", ClassId::Tianjian, 5),
        7 => ("问道第35层·祭坛星官", ClassId::Xuanlei, 6),
        8 => ("问道第40层·四象护法", ClassId::Lingxu, 7),
        9 => ("问道第45层·太虚剑灵", ClassId::Tianjian, 8),
        _ => ("问道第50层·九霄玄尊", ClassId::Xuanlei, 9),
    };

    let mut units = vec![
        boss_unit(
            data,
            side,
            0,
            boss_cls,
            title,
            scale * 1.18,
            &["art_pojun_sword", "art_lihuo_lamp", "art_fanhun_talisman"],
            &["pet_yunling", "pet_moyu_golem"],
            &mut rng,
        ),
        boss_unit(
            data,
            side,
            1,
            ClassId::Tianjian,
            "守塔剑卫",
            scale * 0.85,
            &["art_fanhun_talisman"],
            &[],
            &mut rng,
        ),
        boss_unit(
            data,
            side,
            2,
            ClassId::Xuanlei,
            "守塔雷侍",
            scale * 0.85,
            &[],
            &[],
            &mut rng,
        ),
        boss_unit(
            data,
            side,
            3,
            ClassId::Jishi,
            "守塔灵医",
            scale * 0.82,
            &[],
            &[],
            &mut rng,
        ),
    ];

    let rules = match mechanic_idx {
        0 => vec![BossRule {
            id: "f05_guard_50".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 50 },
            one_shot: true,
            telegraph_banner: "【青竹剑意】守关剑侍半血激发剑心护体！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "counter_stance".into(),
                turns: 1,
                value: 25,
                bonus_rage: 15,
            },
        }],
        1 => vec![BossRule {
            id: "f10_speed_60".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 60 },
            one_shot: true,
            telegraph_banner: "【玄墨提速】符师激发风行提速阵！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "ally_spd_up".into(),
                turns: 3,
                value: 15,
                bonus_rage: 20,
            },
        }],
        2 => vec![BossRule {
            id: "f15_shield_70".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
            one_shot: true,
            telegraph_banner: "【丹火护元】丹使展开物防增益！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "patk_pdef_up".into(),
                turns: 3,
                value: 15,
                bonus_rage: 20,
            },
        }],
        3 => vec![
            BossRule {
                id: "f20_odd_counter".into(),
                trigger: BossTrigger::OnOddTurn,
                one_shot: false,
                telegraph_banner: "【雷鼓阳响】奇数回合防反强化！".into(),
                directive: BossActionDirective::ApplyPhaseAura {
                    actor_slot: 0,
                    status_key: "counter_stance".into(),
                    turns: 1,
                    value: 25,
                    bonus_rage: 0,
                },
            },
            BossRule {
                id: "f20_even_ward".into(),
                trigger: BossTrigger::OnEvenTurn,
                one_shot: false,
                telegraph_banner: "【雷鼓阴鸣】偶数回合法防强化！".into(),
                directive: BossActionDirective::ApplyPhaseAura {
                    actor_slot: 0,
                    status_key: "magic_dmg_reduce".into(),
                    turns: 1,
                    value: 35,
                    bonus_rage: 0,
                },
            },
        ],
        4 => vec![
            BossRule {
                id: "f25_twin_a".into(),
                trigger: BossTrigger::OnAllyDied { watched_slot: 0 },
                one_shot: false,
                telegraph_banner: "【冰火同心】双童尝试彼此复生！".into(),
                directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                    twin_a_slot: 0,
                    twin_b_slot: 1,
                },
            },
            BossRule {
                id: "f25_twin_b".into(),
                trigger: BossTrigger::OnAllyDied { watched_slot: 1 },
                one_shot: false,
                telegraph_banner: "【冰火同心】双童尝试彼此复生！".into(),
                directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                    twin_a_slot: 0,
                    twin_b_slot: 1,
                },
            },
        ],
        5 => vec![BossRule {
            id: "f30_summon_70".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
            one_shot: true,
            telegraph_banner: "【巨傀唤卫】玄甲巨傀召唤墨玉护法！".into(),
            directive: BossActionDirective::SummonGuardian {
                owner_slot: 0,
                loadout_slot: 1,
            },
        }],
        6 => {
            units[0].initial_rage = 65;
            vec![
                BossRule {
                    id: "f35_charge".into(),
                    trigger: BossTrigger::OnTurnInterval { every: 2, offset: 1 },
                    one_shot: false,
                    telegraph_banner: "【星官蓄怒】战意蓄能 +35，可被削怒打断！".into(),
                    directive: BossActionDirective::ApplyPhaseAura {
                        actor_slot: 0,
                        status_key: String::new(),
                        turns: 0,
                        value: 0,
                        bonus_rage: 35,
                    },
                },
                BossRule {
                    id: "f35_burst".into(),
                    trigger: BossTrigger::OnRageThreshold {
                        boss_slot: 0,
                        min_rage: 100,
                    },
                    one_shot: false,
                    telegraph_banner: "【星辉天降】星官倾泻离火双曜！".into(),
                    directive: BossActionDirective::ForceArtifact {
                        actor_slot: 0,
                        artifact_slot: 1,
                        target_policy: BossTargetPolicy::LowestHpEnemy,
                    },
                },
            ]
        }
        7 => vec![BossRule {
            id: "f40_aura_70".into(),
            trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
            one_shot: true,
            telegraph_banner: "【四象共振】护法开启双防灵阵！".into(),
            directive: BossActionDirective::ApplyPhaseAura {
                actor_slot: 0,
                status_key: "matk_mdef_up".into(),
                turns: 3,
                value: 15,
                bonus_rage: 30,
            },
        }],
        8 => vec![
            BossRule {
                id: "f45_aura_40".into(),
                trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 40 },
                one_shot: true,
                telegraph_banner: "【太虚剑魄】40% 血量激发高额暴怒！".into(),
                directive: BossActionDirective::ApplyPhaseAura {
                    actor_slot: 0,
                    status_key: "ally_patk_up".into(),
                    turns: 3,
                    value: 15,
                    bonus_rage: 50,
                },
            },
            BossRule {
                id: "f45_burst".into(),
                trigger: BossTrigger::OnRageThreshold {
                    boss_slot: 0,
                    min_rage: 100,
                },
                one_shot: false,
                telegraph_banner: "【太虚破军】剑灵倾泻破军双锋剑！".into(),
                directive: BossActionDirective::ForceArtifact {
                    actor_slot: 0,
                    artifact_slot: 0,
                    target_policy: BossTargetPolicy::LowestHpEnemy,
                },
            },
        ],
        _ => {
            units[0].initial_rage = 65;
            vec![
                BossRule {
                    id: "f50_summon_70".into(),
                    trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 70 },
                    one_shot: true,
                    telegraph_banner: "【九霄召卫·70%】玄尊唤出墨玉护法！".into(),
                    directive: BossActionDirective::SummonGuardian {
                        owner_slot: 0,
                        loadout_slot: 1,
                    },
                },
                BossRule {
                    id: "f50_phase_40".into(),
                    trigger: BossTrigger::OnHpBelow { boss_slot: 0, pct: 40 },
                    one_shot: true,
                    telegraph_banner: "【九霄天劫·40%】玄尊法攻提升并积蓄战意！".into(),
                    directive: BossActionDirective::ApplyPhaseAura {
                        actor_slot: 0,
                        status_key: "matk_mdef_up".into(),
                        turns: 3,
                        value: 15,
                        bonus_rage: 45,
                    },
                },
                BossRule {
                    id: "f50_rage_burst".into(),
                    trigger: BossTrigger::OnRageThreshold {
                        boss_slot: 0,
                        min_rage: 110,
                    },
                    one_shot: false,
                    telegraph_banner: "【九霄离火】玄尊释放离火双曜灯！".into(),
                    directive: BossActionDirective::ForceArtifact {
                        actor_slot: 0,
                        artifact_slot: 1,
                        target_policy: BossTargetPolicy::HighestThreatEnemy,
                    },
                },
            ]
        }
    };

    let script = BossScript {
        encounter_id: format!("nine_heavens_floor_{floor:02}"),
        title: title.to_string(),
        rules,
    };
    (units, script)
}

#[allow(clippy::too_many_arguments)]
fn boss_unit(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    cid: ClassId,
    name: &str,
    scale: f32,
    artifact_ids: &[&str],
    pet_ids: &[&str],
    rng: &mut DeterministicRng,
) -> BattleUnitInit {
    let mut stats = compute_character_base_stats(data, cid).unwrap();
    stats.hp = (stats.hp as f32 * scale * 1.25).round() as u32;
    stats.mp = (stats.mp as f32 * 1.40).round() as u32;
    stats.patk = (stats.patk as f32 * scale).round() as u32;
    stats.matk = (stats.matk as f32 * scale).round() as u32;
    stats.pdef = (stats.pdef as f32 * scale).round() as u32;
    stats.mdef = (stats.mdef as f32 * scale).round() as u32;

    let cls = data.class(cid).unwrap();
    let build = match cid {
        ClassId::Tianjian => SkillBuild::validate_and_create(
            data,
            cid,
            &[TalentAllocation { talent_id: "tj_single_focus".into(), rank: 2 }],
        )
        .unwrap(),
        ClassId::Xuanlei => SkillBuild::validate_and_create(
            data,
            cid,
            &[TalentAllocation { talent_id: "xl_aoe_focus".into(), rank: 2 }],
        )
        .unwrap(),
        _ => SkillBuild::base_only(cid),
    };

    let mut loadout = ArtifactLoadout::new();
    for (idx, &aid) in artifact_ids.iter().enumerate() {
        let spec = data.artifact(aid).unwrap();
        let inst = ArtifactInstance::new(
            data,
            70_000 + (slot as u64) * 50 + idx as u64,
            aid,
            spec.max_grade,
            10,
        )
        .unwrap();
        loadout.equip(data, inst, idx).unwrap();
    }

    let pets = pet_ids
        .iter()
        .enumerate()
        .map(|(i, pid)| generate_pet(data, 80_000 + (slot as u64) * 10 + i as u64, pid, Grade::Bing, rng).unwrap())
        .collect();

    let mut u = BattleUnitInit::hero(
        UnitRef { side, slot },
        name,
        cid,
        cls.hero_asset_id.clone(),
        stats,
    )
    .with_build(build)
    .with_artifacts(loadout)
    .with_pet_roster(pets);
    u.initial_rage = 45;
    u
}
