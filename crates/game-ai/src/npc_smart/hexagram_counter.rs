//! Fair public-event counter-play helpers for high-star (`5★+`) 六十四卦 Sovereign AI:
//! precision `锁魂镇岳铃` rage sniping, coordinated corpse-camping, and pre-emptive defense.

use game_core::battle::BattleEngine;
use game_core::BattleUnit;
use game_data::{ClassId, GameData};
use shared_proto::{TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::features::{BattleFeatures, UnitFeature};
use crate::lethal::LethalEstimator;
use crate::utility::ScoredAction;

pub(super) fn pick_precision_rage_snipe(
    data: &GameData,
    unit: &BattleUnit,
    feat: &UnitFeature,
    high_rage_opponents: &[(u16, UnitRef)],
    blackboard: &TeamBlackboard,
) -> Option<ScoredAction> {
    if feat.is_pet
        || feat.is_resting
        || feat.is_sealed_all
        || feat.is_sealed_artifact
        || !matches!(feat.class_id, Some(ClassId::Lingxu | ClassId::Jishi))
    {
        return None;
    }
    let bell_slot = (0..10u8).find(|&s| {
        unit.artifacts
            .get(s as usize)
            .is_some_and(|a| a.artifact_id == "art_suohun_bell")
    })?;
    let bell_cost = data.artifact("art_suohun_bell").map(|s| s.rage_cost).unwrap_or(40);
    if unit.rage < bell_cost {
        return None;
    }
    let &(prio, rage_tgt) = high_rage_opponents
        .iter()
        .find(|(_, u)| !blackboard.is_rage_drain_planned(*u))?;
    let snipe_score = if prio >= 140 { 235.0 } else { 168.0 };
    Some(ScoredAction {
        command: TurnCommand::UseArtifact {
            artifact_slot: bell_slot,
            target: rage_tgt,
        },
        score: snipe_score,
        reason: "hexagram_precision_rage_snipe",
        intent: ActionIntent::RageDrain(rage_tgt),
    })
}

pub(super) fn pick_preemptive_defense(
    data: &GameData,
    unit: &BattleUnit,
    actor: UnitRef,
    feat: &UnitFeature,
    threat_ref: UnitRef,
    blackboard: &TeamBlackboard,
) -> Option<ScoredAction> {
    if feat.is_pet
        && threat_ref != actor
        && (unit.has_pet_trait("guardian_shield") || unit.has_pet_trait("iron_shell"))
        && !blackboard.planned_phys_immune_targets.contains(&threat_ref)
    {
        return Some(ScoredAction {
            command: TurnCommand::Protect { ally: threat_ref },
            score: 210.0,
            reason: "hexagram_pet_preemptive_protect",
            intent: ActionIntent::PhysWard(Some(threat_ref)),
        });
    }
    if feat.class_id == Some(ClassId::Jishi)
        && !feat.is_sealed_all
        && !feat.is_sealed_magic
        && !blackboard.planned_phys_immune_targets.contains(&threat_ref)
    {
        if unit.talent_rank("js_phys_immune_ward") > 0
            && unit.mp >= data.skill("jishi_phys_ward").map(|s| s.mp_cost).unwrap_or(125)
        {
            return Some(ScoredAction {
                command: TurnCommand::UseSkill {
                    skill_id: "jishi_phys_ward".into(),
                    target: threat_ref,
                },
                score: 220.0,
                reason: "hexagram_jishi_preemptive_phys_immune",
                intent: ActionIntent::PhysWard(Some(threat_ref)),
            });
        }
        if unit.mp >= data.skill("jishi_shield_heal").map(|s| s.mp_cost).unwrap_or(95) {
            return Some(ScoredAction {
                command: TurnCommand::UseSkill {
                    skill_id: "jishi_shield_heal".into(),
                    target: threat_ref,
                },
                score: 205.0,
                reason: "hexagram_jishi_preemptive_shield",
                intent: ActionIntent::SingleHeal {
                    target: threat_ref,
                    expected_heal: 900,
                },
            });
        }
    }
    None
}

pub(super) fn pick_corpse_camp_finisher(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    actor: UnitRef,
    feat: &UnitFeature,
    corpse_targets: &[UnitRef],
) -> Option<ScoredAction> {
    let unit = engine.unit(actor)?;
    let target = *corpse_targets.first()?;

    if !feat.is_pet && !feat.is_sealed_artifact {
        let preferred_art = if feat.class_id == Some(ClassId::Tianjian) {
            "art_pojun_sword"
        } else {
            "art_lihuo_lamp"
        };
        if let Some(slot) = (0..10u8).find(|&s| {
            unit.artifacts
                .get(s as usize)
                .is_some_and(|a| a.artifact_id == preferred_art)
        }) {
            if let Some(spec) = data.artifact(preferred_art) {
                if unit.rage >= spec.rage_cost {
                    let est = LethalEstimator::estimate_artifact(
                        engine, features, blackboard, actor, target, spec,
                    );
                    if est.expected_damage > 0 {
                        return Some(ScoredAction {
                            command: TurnCommand::UseArtifact {
                                artifact_slot: slot,
                                target,
                            },
                            score: 156.0,
                            reason: "hexagram_corpse_camp_artifact",
                            intent: ActionIntent::FocusDamage {
                                target,
                                expected_dmg: est.expected_damage,
                            },
                        });
                    }
                }
            }
        }
    }

    if !feat.is_pet && !feat.is_sealed_magic {
        let skill_id = match feat.class_id {
            Some(ClassId::Tianjian) => "tianjian_pierce_star",
            Some(ClassId::Xuanlei) => "xuanlei_sky_thunder",
            _ => return None,
        };
        if let Some(sk) = data.skill(skill_id) {
            if unit.mp >= sk.mp_cost {
                let est = LethalEstimator::estimate_skill(
                    engine, data, features, blackboard, actor, target, sk,
                );
                if est.expected_damage > 0 {
                    return Some(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: sk.id.clone(),
                            target,
                        },
                        score: 148.0,
                        reason: "hexagram_corpse_camp_skill",
                        intent: ActionIntent::FocusDamage {
                            target,
                            expected_dmg: est.expected_damage,
                        },
                    });
                }
            }
        }
    }

    if feat.is_pet {
        let est = LethalEstimator::estimate_basic_attack(engine, features, blackboard, actor, target);
        if est.expected_damage > 0 {
            return Some(ScoredAction {
                command: TurnCommand::BasicAttack { target },
                score: 140.0,
                reason: "hexagram_pet_corpse_camp",
                intent: ActionIntent::FocusDamage {
                    target,
                    expected_dmg: est.expected_damage,
                },
            });
        }
    }
    None
}
