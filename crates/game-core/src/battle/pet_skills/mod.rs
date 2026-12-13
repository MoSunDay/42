//! Pure-functional combat helpers for the 38 paired general pet skill families (76 Low/High skills)
//! and tactical counter loops (`遁形↔洞虚`, `续命/留魂↔断生`, `幽冥魂↔镇邪`, `棘返/回锋↔潜袭`, `霸力↔厚土`).

pub mod defense_control;
pub mod offense;
pub mod special;
pub mod special_rare;
pub mod survival;

use game_data::{GameData, PetSkillTier, SkillSpec};

use crate::battle::status::apply_or_refresh_status;
use crate::battle::unit::BattleUnit;

pub use defense_control::{
    pet_aoe_evade_reduce_pct, pet_fortitude_magic_halve, pet_ignores_counter_and_thorns,
    pet_is_anti_crit, pet_magic_ward_reduce_pct, pet_riposte_params, pet_swift_feed_params,
    pet_thorns_params,
};
pub use offense::{
    magic_damage_mult, magic_variance_range, pet_lifesteal_pct, pet_magic_combo_params,
    pet_phys_dodge_chance, pet_pursuit_params, phys_basic_combo_params, phys_damage_mult,
};
pub use special::{
    has_special_pet_skill, is_custom_special_pet_skill, resolve_special_active_pet_skill,
    side_index,
};
pub use survival::{
    apply_end_of_turn_pet_survival, pet_last_stand_chance, pet_regen_pcts,
    pet_revive_lotus_params, pet_wraith_revive_turns, SurvivalContext,
};

/// Extra probabilistic proc metadata carried by active general pet spells (`落电术/焚焰术/凝霜诀/陨石诀`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetActiveExtras {
    pub status_chance_pct: f32,
    pub status_value: u32,
    pub rage_drain_chance_pct: f32,
    pub rage_drain_amount: i16,
}

impl Default for PetActiveExtras {
    fn default() -> Self {
        Self {
            status_chance_pct: 100.0,
            status_value: 0,
            rage_drain_chance_pct: 0.0,
            rage_drain_amount: 0,
        }
    }
}

/// Return the highest owned tier (`High` > `Low`) for a general pet skill family on `unit`.
pub fn general_family_tier(unit: &BattleUnit, family_id: &str) -> Option<PetSkillTier> {
    let high_len = family_id.len() + 5;
    let low_len = family_id.len() + 4;
    let mut found_low = false;
    for sid in &unit.pet_skills {
        if sid.len() == high_len && sid.starts_with(family_id) && sid.ends_with("_high") {
            return Some(PetSkillTier::High);
        }
        if sid.len() == low_len && sid.starts_with(family_id) && sid.ends_with("_low") {
            found_low = true;
        }
    }
    if found_low {
        Some(PetSkillTier::Low)
    } else {
        None
    }
}

/// Return true if `unit` owns `p_undying_wraith_low` or `p_undying_wraith_high` (幽冥魂).
pub fn is_undying_wraith(unit: &BattleUnit) -> bool {
    general_family_tier(unit, "p_undying_wraith").is_some()
}

/// Return true if `unit` owns `p_clear_mind_low` or `p_clear_mind_high` (澄明).
pub fn has_clear_mind(unit: &BattleUnit) -> bool {
    general_family_tier(unit, "p_clear_mind").is_some()
}

/// Return true if `unit` converts physical basic attacks into magic attacks (`p_magic_amp` or legacy `magic_burst`).
pub fn uses_magic_basic_attack(unit: &BattleUnit) -> bool {
    general_family_tier(unit, "p_magic_amp").is_some() || unit.has_pet_trait("magic_burst")
}

/// Return true if `unit` ignores enemy stealth (`p_perception`, legacy `perception`, or status).
pub fn unit_has_perception(unit: &BattleUnit) -> bool {
    general_family_tier(unit, "p_perception").is_some()
        || unit.has_pet_trait("perception")
        || crate::battle::status::has_perception_status(&unit.statuses)
}

/// Speed multiplier bonus granted by `p_stealth_high` (`高阶·遁形`: +5% speed).
pub fn stealth_speed_bonus_pct(unit: &BattleUnit) -> f32 {
    if general_family_tier(unit, "p_stealth") == Some(PetSkillTier::High) {
        5.0
    } else {
        0.0
    }
}

/// Apply opening-turn passive effects when a pet enters battle (`遁形` stealth, `灵甲` shield & def buff,
/// and `金莲续命` revival availability). Safe & idempotent when `pet_skills` is empty (falls back to legacy traits).
pub fn apply_pet_entry_passives(unit: &mut BattleUnit) {
    if !unit.is_pet {
        return;
    }

    // 1. 金莲续命 availability
    if general_family_tier(unit, "p_revive_lotus").is_some()
        || unit.has_pet_trait("blessed_revive_low")
        || unit.has_pet_trait("blessed_revive_med")
    {
        unit.pet_blessed_revive_available = true;
    }

    // 2. 遁形 (stealth 2T low / 3T high)
    if let Some(tier) = general_family_tier(unit, "p_stealth") {
        let turns = match tier {
            PetSkillTier::Low => 2,
            PetSkillTier::High | PetSkillTier::Special => 3,
        };
        apply_or_refresh_status(&mut unit.statuses, "stealth", turns, 1);
    } else if unit.has_pet_trait("stealth_opening")
        && !crate::battle::status::is_stealthed(&unit.statuses)
    {
        apply_or_refresh_status(&mut unit.statuses, "stealth", 2, 1);
    }

    // 3. 灵甲 (opening barrier: 12% HP shield + 2T pdef +8% low / 20% HP shield + 3T pdef/mdef +12% high)
    if let Some(tier) = general_family_tier(unit, "p_opening_barrier") {
        let (shield_pct, def_val, turns, include_mdef) = match tier {
            PetSkillTier::Low => (0.12f32, 8u32, 2u8, false),
            PetSkillTier::High | PetSkillTier::Special => (0.20f32, 12u32, 3u8, true),
        };
        let shield = (unit.stats.hp as f32 * shield_pct).round().max(120.0) as u32;
        unit.shield = unit.shield.max(shield);
        apply_or_refresh_status(&mut unit.statuses, "shield", turns, shield);
        apply_or_refresh_status(&mut unit.statuses, "ally_pdef_up", turns, def_val);
        if include_mdef {
            apply_or_refresh_status(&mut unit.statuses, "ally_mdef_up", turns, def_val);
        }
    }
}

/// Resolve one of the 4 active general pet spell pairs (`落电术/焚焰术/凝霜诀/陨石诀`) owned by `actor_unit`.
pub fn resolve_general_active_pet_skill(
    data: &GameData,
    actor_unit: &BattleUnit,
    skill_id: &str,
) -> Option<(SkillSpec, u8, PetActiveExtras)> {
    if !actor_unit.pet_skills.iter().any(|s| s == skill_id) {
        return None;
    }
    for fam in &data.pet_skills.general_families {
        let (tier_spec, is_high) = if fam.low.id == skill_id {
            (&fam.low, false)
        } else if fam.high.id == skill_id {
            (&fam.high, true)
        } else {
            continue;
        };
        let active = tier_spec.active.as_ref()?;
        let spec = SkillSpec {
            id: tier_spec.id.clone(),
            name: tier_spec.name.clone(),
            kind: active.kind,
            target: active.target,
            max_targets: active.max_targets,
            mp_cost: active.mp_cost,
            power_pct: active.power_pct,
            hits: active.hits.max(1),
            speed_factor: active.speed_factor,
            rest_after_use: false,
            ignore_def_pct: active.ignore_def_pct,
            status_effect: active.status_effect.clone(),
            status_turns: active.status_turns.max(tier_spec.turns),
            required_talent: None,
            vfx_asset_id: fam.vfx_asset_id.clone(),
            description: tier_spec.description.clone(),
        };
        let extras = if fam.family_id == "p_aoe_thunder" && is_high {
            PetActiveExtras {
                status_chance_pct: 0.0,
                status_value: 0,
                rage_drain_chance_pct: tier_spec.chance_pct,
                rage_drain_amount: tier_spec.secondary_pct.round() as i16,
            }
        } else {
            PetActiveExtras {
                status_chance_pct: if tier_spec.chance_pct > 0.0 {
                    tier_spec.chance_pct
                } else {
                    100.0
                },
                status_value: tier_spec.secondary_pct.round().max(0.0) as u32,
                rage_drain_chance_pct: 0.0,
                rage_drain_amount: 0,
            }
        };
        return Some((spec, active.cooldown_turns, extras));
    }
    None
}
