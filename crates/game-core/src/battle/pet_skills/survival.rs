//! Pure survival general pet skill resolution
//! (`金莲续命 / 留魂 ↔ 断生`, `幽冥魂 ↔ 镇邪`, `吐纳`, `高阶·澄明` auto-cleanse).

use game_data::PetSkillTier;
use shared_proto::BattleEvent;

use crate::battle::unit::BattleUnit;
use crate::medicines::is_debuff_status;

use super::{general_family_tier, is_undying_wraith};

/// Attacker-side counter context passed into fatal-damage survival resolution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SurvivalContext {
    pub attacker_judgment_tier: Option<PetSkillTier>,
    pub attacker_has_exorcism: bool,
}

impl SurvivalContext {
    pub fn from_attacker(attacker: Option<&BattleUnit>) -> Self {
        let Some(u) = attacker else {
            return Self::default();
        };
        Self {
            attacker_judgment_tier: general_family_tier(u, "p_judgment"),
            attacker_has_exorcism: general_family_tier(u, "p_exorcism").is_some(),
        }
    }
}

/// `(chance_pct, hp_ratio)` for `金莲续命` (`15%/50%` low, `25%/75%` high, or legacy `blessed_revive_*`),
/// strictly suppressed when countered by `断生` (`Low` cancels Low; `High` cancels Low & High).
pub fn pet_revive_lotus_params(
    unit: &BattleUnit,
    judgment_tier: Option<PetSkillTier>,
) -> Option<(f32, f32)> {
    if !unit.pet_blessed_revive_available {
        return None;
    }
    let (tier, chance, ratio) = match general_family_tier(unit, "p_revive_lotus") {
        Some(PetSkillTier::High | PetSkillTier::Special) => (PetSkillTier::High, 25.0, 0.75),
        Some(PetSkillTier::Low) => (PetSkillTier::Low, 15.0, 0.50),
        None if unit.has_pet_trait("blessed_revive_med") => (PetSkillTier::High, 25.0, 0.55),
        None if unit.has_pet_trait("blessed_revive_low") => (PetSkillTier::Low, 15.0, 0.40),
        None => return None,
    };
    let blocked = match judgment_tier {
        Some(PetSkillTier::High | PetSkillTier::Special) => true,
        Some(PetSkillTier::Low) => tier == PetSkillTier::Low,
        None => false,
    };
    if blocked {
        None
    } else {
        Some((chance, ratio))
    }
}

/// `留魂` 1-HP survive chance (`25%` low / `38%` high), suppressed by `断生` (`Low` cancels Low; `High` cancels both).
pub fn pet_last_stand_chance(
    unit: &BattleUnit,
    judgment_tier: Option<PetSkillTier>,
) -> Option<f32> {
    let tier = general_family_tier(unit, "p_last_stand")?;
    let blocked = match judgment_tier {
        Some(PetSkillTier::High | PetSkillTier::Special) => true,
        Some(PetSkillTier::Low) => tier == PetSkillTier::Low,
        None => false,
    };
    if blocked {
        return None;
    }
    Some(match tier {
        PetSkillTier::Low => 25.0,
        PetSkillTier::High | PetSkillTier::Special => 38.0,
    })
}

/// `幽冥魂` corpse-countdown turns (`5` low / `3` high) unless banished by `镇邪` (`p_exorcism`).
pub fn pet_wraith_revive_turns(unit: &BattleUnit, attacker_has_exorcism: bool) -> Option<u8> {
    if attacker_has_exorcism {
        return None;
    }
    match general_family_tier(unit, "p_undying_wraith") {
        Some(PetSkillTier::Low) => Some(5),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some(3),
        None => None,
    }
}

/// `吐纳` end-of-turn recovery percentages `(hp_pct, mp_pct)` (`4%/6%` low, `8%/12%` high).
pub fn pet_regen_pcts(unit: &BattleUnit) -> Option<(f32, f32)> {
    match general_family_tier(unit, "p_regen") {
        Some(PetSkillTier::Low) => Some((4.0, 6.0)),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some((8.0, 12.0)),
        None => None,
    }
}

/// Apply end-of-turn pet survival & support ticks on a single unit:
/// 1. `幽冥魂` countdown tick & 100% HP resurrection when reaching 0
/// 2. `吐纳` end-of-turn HP + MP recovery (skipped HP heal if `幽冥魂` or `anti_heal`)
/// 3. `高阶·澄明` auto-cleanse of 1 non-seal debuff
pub fn apply_end_of_turn_pet_survival(unit: &mut BattleUnit, events: &mut Vec<BattleEvent>) {
    // 1. 幽冥魂 resurrection countdown while down on field
    if !unit.alive && unit.wraith_revive_turns > 0 {
        unit.wraith_revive_turns -= 1;
        if unit.wraith_revive_turns == 0 {
            unit.alive = true;
            unit.hp = unit.stats.hp;
            unit.shield = 0;
            unit.statuses.clear();
            events.push(BattleEvent::Revived {
                actor: unit.unit_ref,
                target: unit.unit_ref,
                hp_restored: unit.hp,
            });
        }
        return;
    }

    if !unit.alive {
        return;
    }

    // 2. 吐纳 HP & MP regeneration
    if let Some((hp_pct, mp_pct)) = pet_regen_pcts(unit) {
        if !is_undying_wraith(unit) {
            let heal = ((unit.stats.hp as f32)
                * (hp_pct / 100.0)
                * crate::battle::status::anti_heal_multiplier(&unit.statuses))
                .round()
                .max(1.0) as u32;
            let before = unit.hp;
            unit.hp = unit.hp.saturating_add(heal).min(unit.stats.hp);
            let actual = unit.hp.saturating_sub(before);
            if actual > 0 {
                events.push(BattleEvent::Healed {
                    actor: unit.unit_ref,
                    target: unit.unit_ref,
                    amount: actual,
                });
            }
        }
        let mp_gain = ((unit.stats.mp as f32) * (mp_pct / 100.0)).round().max(1.0) as u32;
        let before_mp = unit.mp;
        unit.mp = unit.mp.saturating_add(mp_gain).min(unit.stats.mp);
        let actual_mp = unit.mp.saturating_sub(before_mp);
        if actual_mp > 0 {
            events.push(BattleEvent::MpChanged {
                target: unit.unit_ref,
                delta: actual_mp as i32,
            });
        }
    }

    // 3. 高阶·澄明 auto-cleanse 1 non-seal debuff at end of turn
    if general_family_tier(unit, "p_clear_mind") == Some(PetSkillTier::High) {
        if let Some(pos) = unit.statuses.iter().position(|s| is_debuff_status(&s.key)) {
            let removed = unit.statuses.remove(pos);
            events.push(BattleEvent::StatusCleansed {
                actor: unit.unit_ref,
                target: unit.unit_ref,
                removed_keys: vec![removed.key],
            });
        }
    }
}
