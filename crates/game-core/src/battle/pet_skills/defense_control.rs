//! Pure defense, counter, medicine-speed, and on-hit control general pet skill helpers
//! (`守正 / 避灵 / 轻身群攻减伤 / 棘返 / 回锋 ↔ 潜袭 / 灵递 / 蚀灵 / 瘴毒 / 震荡`).

use game_data::PetSkillTier;
use shared_proto::{BattleEvent, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::status::apply_or_refresh_status;
use crate::battle::unit::BattleUnit;

use super::{general_family_tier, is_undying_wraith};

/// `潜袭` ignores target's `棘返` (thorns) and `回锋` (riposte).
pub fn pet_ignores_counter_and_thorns(actor: &BattleUnit) -> bool {
    general_family_tier(actor, "p_ambush").is_some()
}

/// `守正` (or legacy `anti_crit`) grants 100% physical & magic crit immunity.
pub fn pet_is_anti_crit(target: &BattleUnit) -> bool {
    general_family_tier(target, "p_fortitude").is_some() || target.has_pet_trait("anti_crit")
}

/// `守正` magic damage burst-mitigation proc `(chance_pct, dmg_multiplier)` (`8% -> 0.50x`, `15% -> 0.40x`).
pub fn pet_fortitude_magic_halve(target: &BattleUnit) -> Option<(f32, f32)> {
    match general_family_tier(target, "p_fortitude") {
        Some(PetSkillTier::Low) => Some((8.0, 0.50)),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some((15.0, 0.40)),
        None => None,
    }
}

/// `避灵` permanent incoming magic damage reduction (`12%` low / `22%` high).
pub fn pet_magic_ward_reduce_pct(target: &BattleUnit) -> f32 {
    match general_family_tier(target, "p_magic_ward") {
        Some(PetSkillTier::Low) => 12.0,
        Some(PetSkillTier::High | PetSkillTier::Special) => 22.0,
        None => 0.0,
    }
}

/// `高阶·轻身` reduces incoming multi-target AoE damage by `8%`.
pub fn pet_aoe_evade_reduce_pct(target: &BattleUnit, is_aoe: bool) -> f32 {
    if is_aoe && general_family_tier(target, "p_agile_evade") == Some(PetSkillTier::High) {
        8.0
    } else {
        0.0
    }
}

/// `棘返` melee thorns proc `(chance_pct, reflect_ratio)` (`25%/25%` low, `35%/40%` high,
/// or legacy `thorns_counter` `100%/20%`). Triggers combo break when `p_thorns` fires!
pub fn pet_thorns_params(target: &BattleUnit) -> Option<(f32, f32, bool)> {
    match general_family_tier(target, "p_thorns") {
        Some(PetSkillTier::Low) => Some((25.0, 0.25, true)),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some((35.0, 0.40, true)),
        None if target.has_pet_trait("thorns_counter") => Some((100.0, 0.20, false)),
        None => None,
    }
}

/// `回锋` melee counter-attack proc `(chance_pct, patk_ratio)` (`20%/75%` low, `30%/100%` high).
pub fn pet_riposte_params(target: &BattleUnit) -> Option<(f32, f32)> {
    match general_family_tier(target, "p_riposte") {
        Some(PetSkillTier::Low) => Some((20.0, 0.75)),
        Some(PetSkillTier::High | PetSkillTier::Special) => Some((30.0, 1.00)),
        None => None,
    }
}

/// `灵递` medicine action `(speed_factor, heal_bonus_mult)`:
/// Low `(1.15, 1.00)`, High `(1.25, 1.10)`, legacy `swift_feed` `(1.20, 1.00)`, default `(1.10, 1.00)`.
pub fn pet_swift_feed_params(actor: &BattleUnit) -> (f32, f32) {
    match general_family_tier(actor, "p_swift_feed") {
        Some(PetSkillTier::Low) => (1.15, 1.00),
        Some(PetSkillTier::High | PetSkillTier::Special) => (1.25, 1.10),
        None if actor.has_pet_trait("swift_feed") => (1.20, 1.00),
        None => (1.10, 1.00),
    }
}

impl BattleEngine {
    /// Apply on-hit tactical control passives from `actor` onto `target` after dealing `dealt_hp`:
    /// 1. `蚀灵` (`p_mana_drain`): drains 15%/30% of `dealt_hp` as MP (+5 rage on High for non-pet)
    /// 2. `瘴毒` (`p_venom`): 25%/35% poison 2T/3T (5%/8% max HP DoT + -10%/-15% heal received)
    /// 3. `震荡` (`p_daze`): if `dealt_hp > 25%/20%` target max HP, 20%/30% interrupt remaining action
    pub(in crate::battle) fn apply_pet_on_hit_control_passives(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        dealt_hp: u32,
        events: &mut Vec<BattleEvent>,
    ) {
        if dealt_hp == 0 || actor == target {
            return;
        }
        let (mana_tier, venom_tier, daze_tier) = match self.units.get(&unit_key(actor)) {
            Some(a) if a.alive => (
                general_family_tier(a, "p_mana_drain"),
                general_family_tier(a, "p_venom"),
                general_family_tier(a, "p_daze"),
            ),
            _ => return,
        };
        if mana_tier.is_none() && venom_tier.is_none() && daze_tier.is_none() {
            return;
        }
        let (target_alive, target_max_hp, target_is_wraith, target_is_pet) =
            match self.units.get(&unit_key(target)) {
                Some(t) => (t.alive, t.stats.hp, is_undying_wraith(t), t.is_pet),
                None => return,
            };
        if !target_alive {
            return;
        }

        // 1. 蚀灵 (MP drain + High rage drain)
        if let Some(tier) = mana_tier {
            let (mp_ratio, rage_loss) = match tier {
                PetSkillTier::Low => (0.15f32, 0i16),
                PetSkillTier::High | PetSkillTier::Special => (0.30f32, 5i16),
            };
            let mp_drain = ((dealt_hp as f32) * mp_ratio).round().max(1.0) as u32;
            if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
                let actual_mp = tgt.mp.min(mp_drain);
                tgt.mp = tgt.mp.saturating_sub(actual_mp);
                if actual_mp > 0 {
                    events.push(BattleEvent::MpChanged {
                        target,
                        delta: -(actual_mp as i32),
                    });
                }
                if rage_loss > 0 && !target_is_pet {
                    let delta = tgt.change_rage(-rage_loss);
                    if delta != 0 {
                        events.push(BattleEvent::RageChanged { target, delta });
                    }
                }
            }
        }

        // 幽冥魂 is immune to all debuffs & control effects
        if target_is_wraith {
            return;
        }

        // 2. 瘴毒 (poison DoT + anti-heal debuff)
        if let Some(tier) = venom_tier {
            let (chance, dot_pct, anti_heal_pct, turns) = match tier {
                PetSkillTier::Low => (25.0f32, 5.0f32, 10u32, 2u8),
                PetSkillTier::High | PetSkillTier::Special => (35.0f32, 8.0f32, 15u32, 3u8),
            };
            if self.rng.gen_pct() < chance {
                let dot = ((target_max_hp as f32) * (dot_pct / 100.0))
                    .round()
                    .max(1.0) as u32;
                if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
                    apply_or_refresh_status(&mut tgt.statuses, "poison", turns, dot);
                    apply_or_refresh_status(
                        &mut tgt.statuses,
                        "venom_anti_heal",
                        turns,
                        anti_heal_pct,
                    );
                }
                events.push(BattleEvent::StatusApplied {
                    actor,
                    target,
                    status_key: "poison".into(),
                    turns,
                    resisted: false,
                });
            }
        }

        // 3. 震荡 (interrupt unacted command this turn when single-hit > 25% / 20% target max HP)
        if let Some(tier) = daze_tier {
            let (threshold_pct, chance) = match tier {
                PetSkillTier::Low => (0.25f32, 20.0f32),
                PetSkillTier::High | PetSkillTier::Special => (0.20f32, 30.0f32),
            };
            let hit_ratio = dealt_hp as f32 / target_max_hp.max(1) as f32;
            if hit_ratio > threshold_pct && self.rng.gen_pct() < chance {
                if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
                    apply_or_refresh_status(&mut tgt.statuses, "dazed", 1, 1);
                }
                events.push(BattleEvent::StatusApplied {
                    actor,
                    target,
                    status_key: "dazed".into(),
                    turns: 1,
                    resisted: false,
                });
            }
        }
    }
}
