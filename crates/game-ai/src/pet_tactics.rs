//! Pure-functional Pet System v2 tactical awareness for `game-ai`:
//! - Counter-loop targeting bonuses (`洞虚` vs stealthed, `断生` vs revive/last-stand,
//!   `镇邪` vs wraith soul, `潜袭` vs thorns/counter)
//! - Smart active casting for all 4 paired general active spells & 8 active special pet skills

use game_core::battle::BattleEngine;
use game_data::{GameData, PetSkillCategory, PetSkillTier, SkillKind, TargetScope};
use shared_proto::{TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::features::{BattleFeatures, UnitFeature};
use crate::utility::ScoredAction;
use crate::weights::UtilityWeights;

fn has_family(skills: &[String], fam: &str) -> bool {
    let low = format!("{fam}_low");
    let high = format!("{fam}_high");
    skills.iter().any(|s| s == fam || s == &low || s == &high)
}

/// Pure counter-loop targeting bonus applied to pet attacks and offensive pet skills.
pub fn pet_counter_targeting_bonus(actor: &UnitFeature, target: &UnitFeature) -> f32 {
    if !actor.is_pet {
        return 0.0;
    }
    let mut bonus = 0.0f32;

    // 1. 洞虚 (perception) counter vs stealthed enemies
    if target.is_stealthed && (actor.has_perception || has_family(&actor.pet_skills, "p_perception")) {
        bonus += 42.0;
    }

    // 2. 断生 (judgment) counter vs 金莲续命 / 留魂
    if has_family(&actor.pet_skills, "p_judgment")
        && (has_family(&target.pet_skills, "p_revive_lotus")
            || has_family(&target.pet_skills, "p_last_stand"))
    {
        bonus += 34.0;
    }

    // 3. 镇邪 (exorcism) counter vs 幽冥魂
    if has_family(&actor.pet_skills, "p_exorcism") && has_family(&target.pet_skills, "p_undying_wraith") {
        bonus += 38.0;
    }

    // 4. 潜袭 (ambush) bypass vs 棘返 / 回锋; penalize non-ambush physical hits into thorns
    let target_has_thorns = has_family(&target.pet_skills, "p_thorns")
        || has_family(&target.pet_skills, "p_riposte");
    if target_has_thorns {
        if has_family(&actor.pet_skills, "p_ambush") {
            bonus += 28.0;
        } else if actor.effective_patk >= actor.effective_matk {
            bonus -= 14.0;
        }
    }

    // 5. Burned enemy pets hit 10% harder — elevate priority slightly
    if target.pet_burn_active {
        bonus += 16.0;
    }

    bonus
}

/// Evaluate all structured Pet System v2 active skills equipped on `actor`
/// (4 general active magic pairs + 8 active special pet skills) and push scored candidates.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_pet_v2_active_skills(
    engine: &BattleEngine,
    data: &GameData,
    _features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    weights: &UtilityWeights,
    actor: UnitRef,
    feat: &UnitFeature,
    enemies: &[&UnitFeature],
    allies: &[&UnitFeature],
    candidates: &mut Vec<ScoredAction>,
) -> usize {
    if !feat.is_pet || feat.pet_skills.is_empty() {
        return 0;
    }
    let Some(unit) = engine.unit(actor) else {
        return 0;
    };
    let mut added = 0usize;

    for sid in &feat.pet_skills {
        let Some(entry) = data.pet_skills.find_skill(sid) else {
            continue;
        };
        let Some(prof) = entry.active else {
            continue;
        };
        if unit.skill_cooldown(sid) > 0 || unit.mp < prof.mp_cost {
            continue;
        }

        let tier_mult = match entry.tier {
            PetSkillTier::Special => 1.24,
            PetSkillTier::High => 1.12,
            PetSkillTier::Low => 1.0,
        };

        match prof.target {
            TargetScope::AllySingle | TargetScope::AllyMulti => {
                if let Some((target, score, reason)) =
                    score_support_pet_skill(sid, prof.kind, allies, blackboard)
                {
                    candidates.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: sid.clone(),
                            target,
                        },
                        score: score * tier_mult * weights.pet_skill_scale,
                        reason,
                        intent: if prof.kind == SkillKind::Cleanse {
                            ActionIntent::Cleanse(target)
                        } else {
                            ActionIntent::Support
                        },
                    });
                    added += 1;
                }
            }
            TargetScope::EnemySingle | TargetScope::EnemyMulti => {
                for enemy in enemies {
                    if !enemy.alive {
                        continue;
                    }
                    if enemy.is_stealthed
                        && !feat.has_perception
                        && !has_family(&feat.pet_skills, "p_perception")
                        && sid != "sp_ninefold_flare"
                    {
                        continue;
                    }
                    if prof.kind == SkillKind::PhysicalAttack && enemy.is_phys_immune {
                        continue;
                    }
                    if prof.kind == SkillKind::MagicAttack && enemy.is_magic_immune {
                        continue;
                    }
                    let score = score_offensive_pet_skill(
                        sid,
                        entry.category,
                        prof.kind,
                        prof.power_pct,
                        prof.max_targets,
                        feat,
                        enemy,
                        enemies,
                        blackboard,
                    );
                    candidates.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: sid.clone(),
                            target: enemy.unit_ref,
                        },
                        score: score * tier_mult * weights.pet_skill_scale,
                        reason: if entry.tier == PetSkillTier::Special {
                            "pet_special_skill"
                        } else {
                            "pet_general_active_magic"
                        },
                        intent: ActionIntent::FocusDamage {
                            target: enemy.unit_ref,
                            expected_dmg: ((feat.effective_patk.max(feat.effective_matk))
                                * (prof.power_pct / 100.0))
                                .round() as u32,
                        },
                    });
                    added += 1;
                }
            }
            _ => {}
        }
    }
    added
}

fn score_support_pet_skill(
    sid: &str,
    kind: SkillKind,
    allies: &[&UnitFeature],
    blackboard: &TeamBlackboard,
) -> Option<(UnitRef, f32, &'static str)> {
    if sid == "sp_gale_purify" || kind == SkillKind::Cleanse {
        let best = allies
            .iter()
            .filter(|a| a.alive && (a.is_any_sealed() || a.has_debuff))
            .filter(|a| !blackboard.is_cleanse_planned(a.unit_ref))
            .max_by(|a, b| {
                let pa: f32 = if !a.is_pet { 100.0 } else { 40.0 }
                    + if a.is_any_sealed() { 55.0 } else if a.is_anti_heal && a.hp_pct < 0.75 { 48.0 } else { 15.0 };
                let pb: f32 = if !b.is_pet { 100.0 } else { 40.0 }
                    + if b.is_any_sealed() { 55.0 } else if b.is_anti_heal && b.hp_pct < 0.75 { 48.0 } else { 15.0 };
                pa.total_cmp(&pb)
            })?;
        return Some((best.unit_ref, 148.0, "pet_special_gale_purify"));
    }

    if sid == "sp_bastion_oath" {
        let best = allies
            .iter()
            .filter(|a| a.alive && !a.is_pet)
            .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))?;
        // Shields bypass -70% anti_heal cut, making Bastion Oath ideal for freshly revived heroes!
        let wound_shield_bonus = if best.is_anti_heal && best.hp_pct < 0.75 { 24.0 } else { 0.0 };
        let urgency = (if best.hp_pct < 0.65 { 132.0 } else { 88.0 }) + wound_shield_bonus;
        return Some((best.unit_ref, urgency, "pet_special_bastion_oath"));
    }

    if sid == "sp_jade_aegis" {
        let wounded = allies.iter().filter(|a| a.alive && a.hp_pct < 0.85).count();
        let anti_healed = allies.iter().filter(|a| a.alive && !a.is_pet && a.is_anti_heal).count();
        let best = allies
            .iter()
            .filter(|a| a.alive)
            .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))?;
        let base = (if wounded >= 2 { 134.0 } else { 96.0 }) + if anti_healed > 0 { 18.0 } else { 0.0 };
        return Some((best.unit_ref, base, "pet_special_jade_aegis"));
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn score_offensive_pet_skill(
    sid: &str,
    _cat: PetSkillCategory,
    kind: SkillKind,
    power_pct: f32,
    max_targets: u8,
    actor: &UnitFeature,
    target: &UnitFeature,
    enemies: &[&UnitFeature],
    blackboard: &TeamBlackboard,
) -> f32 {
    let alive_enemies = enemies.iter().filter(|e| e.alive).count().max(1);
    let eff_targets = (max_targets as usize).min(alive_enemies) as f32;
    let atk = if kind == SkillKind::PhysicalAttack {
        actor.effective_patk
    } else {
        actor.effective_matk
    };
    let focus_bonus = if blackboard.focus_kill_target == Some(target.unit_ref) {
        26.0
    } else {
        0.0
    };
    let execute_bonus = if target.is_corpse_camp_priority {
        32.0
    } else if !target.is_pet && target.hp_pct < 0.45 {
        16.0
    } else {
        0.0
    };
    let mut score = 58.0
        + (power_pct * 0.32 * eff_targets.min(3.0))
        + (atk / 22.0)
        + if !target.is_pet { 16.0 } else { 8.0 }
        + if target.is_anti_heal && target.hp_pct < 0.65 { 18.0 } else { 0.0 }
        + focus_bonus
        + execute_bonus
        + pet_counter_targeting_bonus(actor, target);

    match sid {
        "sp_dragon_rend" => {
            if target.effective_pdef > actor.effective_patk * 0.70 {
                score += 28.0; // armor-shred true damage sweet spot
            }
            if target.hp_pct < 0.45 {
                score += 24.0; // finisher heal trigger
            }
        }
        "sp_ninefold_flare" => {
            if target.hp_pct < 0.45 || target.is_stealthed {
                score += 32.0; // low-HP/stealth +18% finisher bonus
            }
        }
        "sp_blade_tempest" => {
            if alive_enemies >= 3 {
                score += 26.0;
            }
        }
        "sp_karma_duality" => {
            if target.hp_pct > 0.35 && !target.is_pet {
                score += 24.0;
            }
        }
        "sp_soul_siphon_strike" => {
            if !target.is_pet && (target.rage >= 60 || target.predicted_major_artifact_ready) {
                score += 42.0; // deny enemy rage/artifact cast!
            }
        }
        "p_aoe_thunder_high" | "p_aoe_thunder_low" | "p_aoe_flame_high" | "p_aoe_flame_low" => {
            if alive_enemies >= 2 {
                score += 18.0 * (eff_targets - 1.0);
            }
        }
        "p_single_frost_high" | "p_single_frost_low" => {
            if !target.is_pet && target.effective_speed >= actor.effective_speed {
                score += 16.0; // slow high-speed hero
            }
        }
        "p_single_rock_high" | "p_single_rock_low"
            if target.effective_mdef > 320.0 => {
                score += 14.0; // shred high mdef
            }
        _ => {}
    }
    score
}
