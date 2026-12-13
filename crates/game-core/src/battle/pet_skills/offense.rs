//! Pure physical & magic offensive general pet skill calculations
//! (`叠刃/潜袭/汲血/霸力↔厚土/衔尾/凌锋/燃怨/蕴灵/迭法/潮涌/遁形↔洞虚/断生/镇邪/轻身`).

use game_data::PetSkillTier;

use crate::battle::unit::BattleUnit;

use super::{general_family_tier, is_undying_wraith, unit_has_perception};

/// Basic-attack physical combo parameters `(combo_chance_pct, hit1_scale, hit2_scale)`
/// for `p_phys_combo` (`叠刃`: 45%/-15%, `高阶·叠刃`: 55%/-10%) or legacy `double_strike` (35%, 1.0/0.65).
pub fn phys_basic_combo_params(actor: &BattleUnit) -> Option<(f32, f32, f32)> {
    match general_family_tier(actor, "p_phys_combo") {
        Some(PetSkillTier::High) => Some((55.0, 0.90, 0.90)),
        Some(PetSkillTier::Low) => Some((45.0, 0.85, 0.85)),
        Some(PetSkillTier::Special) => Some((55.0, 0.90, 0.90)),
        None if actor.has_pet_trait("double_strike") => Some((35.0, 1.00, 0.65)),
        None => None,
    }
}

/// Composite physical damage multiplier from all attacker & target general pet skills.
pub fn phys_damage_mult(
    actor: &BattleUnit,
    target: &BattleUnit,
    current_turn: u16,
    actor_from_stealth: bool,
) -> f32 {
    let mut mult = 1.0f32;

    // 潜袭 (+5% / +10% physical damage)
    match general_family_tier(actor, "p_ambush") {
        Some(PetSkillTier::Low) => mult *= 1.05,
        Some(PetSkillTier::High | PetSkillTier::Special) => mult *= 1.10,
        None => {}
    }

    // 凌锋 (+12% first 2 turns / +20% first 3 turns after entering field)
    if let Some(tier) = general_family_tier(actor, "p_momentum") {
        let turns_on_field = current_turn.saturating_sub(actor.summoned_on_turn);
        let (limit, bonus) = match tier {
            PetSkillTier::Low => (2u16, 1.12f32),
            PetSkillTier::High | PetSkillTier::Special => (3u16, 1.20f32),
        };
        if turns_on_field <= limit {
            mult *= bonus;
        }
    }

    // 燃怨 (low HP scaling up to +15% / +28%)
    if let Some(tier) = general_family_tier(actor, "p_vengeance") {
        let missing_ratio =
            1.0 - (actor.hp as f32 / actor.stats.hp.max(1) as f32).clamp(0.0, 1.0);
        let max_bonus = match tier {
            PetSkillTier::Low => 0.15f32,
            PetSkillTier::High | PetSkillTier::Special => 0.28f32,
        };
        mult *= 1.0 + missing_ratio * max_bonus;
    }

    // 遁形 penalty while stealthed (-15% low / -10% high)
    if actor_from_stealth || actor.is_stealthed() {
        match general_family_tier(actor, "p_stealth") {
            Some(PetSkillTier::Low) => mult *= 0.85,
            Some(PetSkillTier::High | PetSkillTier::Special) => mult *= 0.90,
            None => {}
        }
    }

    // 霸力 ↔ 厚土 counter loop (-8% vs low 厚土, -12% vs high 厚土)
    if general_family_tier(actor, "p_might").is_some() {
        match general_family_tier(target, "p_iron_guard") {
            Some(PetSkillTier::Low) => mult *= 0.92,
            Some(PetSkillTier::High | PetSkillTier::Special) => mult *= 0.88,
            None => {}
        }
    }

    mult * shared_offense_counter_mult(actor, target)
}

/// Composite magic damage multiplier from `蕴灵` (+10%/+20%) and shared counter passives.
pub fn magic_damage_mult(actor: &BattleUnit, target: &BattleUnit) -> f32 {
    let mut mult = match general_family_tier(actor, "p_magic_amp") {
        Some(PetSkillTier::Low) => 1.10f32,
        Some(PetSkillTier::High | PetSkillTier::Special) => 1.20f32,
        None => 1.00f32,
    };
    mult *= shared_offense_counter_mult(actor, target);
    mult
}

/// Shared counter multipliers applicable to BOTH physical and magic damage:
/// - `洞虚` vs stealthed (+8% / +18%, or legacy perception +10%)
/// - `断生` vs `金莲续命` / `留魂` (+15% / +25%)
/// - `镇邪` vs `幽冥魂` (+50% / +100%)
pub fn shared_offense_counter_mult(actor: &BattleUnit, target: &BattleUnit) -> f32 {
    let mut mult = 1.0f32;

    if target.is_stealthed() {
        match general_family_tier(actor, "p_perception") {
            Some(PetSkillTier::Low) => mult *= 1.08,
            Some(PetSkillTier::High | PetSkillTier::Special) => mult *= 1.18,
            None if unit_has_perception(actor) => mult *= 1.10,
            None => {}
        }
    }

    let target_has_survival_revive = general_family_tier(target, "p_revive_lotus").is_some()
        || general_family_tier(target, "p_last_stand").is_some()
        || target.has_pet_trait("blessed_revive_low")
        || target.has_pet_trait("blessed_revive_med");
    if target_has_survival_revive {
        match general_family_tier(actor, "p_judgment") {
            Some(PetSkillTier::Low) => mult *= 1.15,
            Some(PetSkillTier::High | PetSkillTier::Special) => mult *= 1.25,
            None => {}
        }
    }

    if is_undying_wraith(target) {
        match general_family_tier(actor, "p_exorcism") {
            Some(PetSkillTier::Low) => mult *= 1.50,
            Some(PetSkillTier::High | PetSkillTier::Special) => mult *= 2.00,
            None => {}
        }
    }

    mult
}

/// Magic damage variance range `(min_mult, max_mult)` for `潮涌` (`[0.85, 1.20]` / `[0.85, 1.35]`)
/// vs default `[0.96, 1.04]`.
pub fn magic_variance_range(actor: &BattleUnit) -> (f32, f32) {
    match general_family_tier(actor, "p_magic_flux") {
        Some(PetSkillTier::Low) => (0.85, 1.20),
        Some(PetSkillTier::High | PetSkillTier::Special) => (0.85, 1.35),
        None => (0.96, 1.04),
    }
}

/// Active magic combo follow-up `(chance_pct, dmg_ratio)` from `迭法` (`20%/50%`, `30%/55%`).
pub fn pet_magic_combo_params(actor: &BattleUnit) -> Option<(f32, f32)> {
    match general_family_tier(actor, "p_magic_combo") {
        Some(PetSkillTier::Low) => Some((20.0, 0.50)),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some((30.0, 0.55)),
        None => None,
    }
}

/// Physical lifesteal percentage (`汲血`: 20%/30%, fallback legacy `vampiric`: 20%).
/// Strictly `0` against targets with `幽冥魂` (`p_undying_wraith`).
pub fn pet_lifesteal_pct(actor: &BattleUnit, target: &BattleUnit) -> u32 {
    if is_undying_wraith(target) {
        return 0;
    }
    match general_family_tier(actor, "p_lifesteal") {
        Some(PetSkillTier::Low) => 20,
        Some(PetSkillTier::High | PetSkillTier::Special) => 30,
        None if actor.has_pet_trait("vampiric") => 20,
        None => 0,
    }
}

/// `衔尾` pursuit parameters `(chance_pct, dmg_scale)` when basic attack defeats target (max 1/turn).
pub fn pet_pursuit_params(actor: &BattleUnit) -> Option<(f32, f32)> {
    if actor.pursuit_used_this_turn {
        return None;
    }
    match general_family_tier(actor, "p_pursuit") {
        Some(PetSkillTier::Low) => Some((60.0, 0.70)),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some((100.0, 0.85)),
        None => None,
    }
}

/// Net physical dodge probability (%) from `轻身` (`p_agile_evade`: +8%/+15% dodge & accuracy)
/// offset by attacker's `轻身` accuracy and `高阶·洞虚` (+10% accuracy vs stealthed targets).
pub fn pet_phys_dodge_chance(actor: &BattleUnit, target: &BattleUnit) -> f32 {
    let dodge = match general_family_tier(target, "p_agile_evade") {
        Some(PetSkillTier::Low) => 8.0f32,
        Some(PetSkillTier::High | PetSkillTier::Special) => 15.0f32,
        None => 0.0f32,
    };
    if dodge <= 0.0 {
        return 0.0;
    }
    let mut acc = match general_family_tier(actor, "p_agile_evade") {
        Some(PetSkillTier::Low) => 8.0f32,
        Some(PetSkillTier::High | PetSkillTier::Special) => 15.0f32,
        None => 0.0f32,
    };
    if target.is_stealthed()
        && general_family_tier(actor, "p_perception") == Some(PetSkillTier::High)
    {
        acc += 10.0;
    }
    (dodge - acc).max(0.0)
}
