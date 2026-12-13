//! 1-Ply lightweight combat damage & lethal probability estimator (`LethalEstimator`).
//!
//! Mirrors `game-core` damage formulas (including `SkillBuild` route multipliers, shield breaking,
//! sealed bonus, physical/magic immunity, and team focus incoming damage on `TeamBlackboard`).

use game_core::battle::{magic_dmg_reduce_pct, phys_dmg_reduce_pct, BattleEngine};
use game_data::{ArtifactSpec, GameData, SkillKind, SkillSpec};
use shared_proto::UnitRef;

use crate::blackboard::TeamBlackboard;
use crate::features::BattleFeatures;

/// Estimated 1-ply single-target outcome used by utility scoring and kill-focus coordination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LethalEstimate {
    pub expected_damage: u32,
    pub min_damage: u32,
    pub max_damage: u32,
    pub remaining_ehp_before: u32,
    pub lethal_probability: f32,
    pub guaranteed_kill: bool,
    pub overkill_waste: u32,
}

pub struct LethalEstimator;

impl LethalEstimator {
    /// Estimate expected basic-attack damage from `actor` onto `target`.
    pub fn estimate_basic_attack(
        engine: &BattleEngine,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        actor: UnitRef,
        target: UnitRef,
    ) -> LethalEstimate {
        let (Some(a), Some(t), Some(a_unit), Some(t_unit)) = (
            features.unit(actor),
            features.unit(target),
            engine.unit(actor),
            engine.unit(target),
        ) else {
            return zero_estimate(0);
        };
        if !t.alive {
            return zero_estimate(0);
        }

        let is_magic_pet = a_unit.has_pet_trait("magic_burst");
        if (!is_magic_pet && t.is_phys_immune) || (is_magic_pet && t.is_magic_immune) {
            return zero_estimate(remaining_ehp(t, blackboard));
        }

        let base = if is_magic_pet {
            let magic_red = magic_dmg_reduce_pct(&t_unit.statuses);
            let raw = (a.effective_matk * 1.15 - t.effective_mdef * 0.55)
                .max(a.effective_matk * 0.22)
                .max(1.0);
            raw * (1.0 - magic_red / 100.0).max(0.25)
        } else {
            let phys_red = (phys_dmg_reduce_pct(&t_unit.statuses) + t_unit.iron_shell_reduce_pct()).min(75.0);
            let raw = (a.effective_patk * 1.15 - t.effective_pdef * 0.55)
                .max(a.effective_patk * 0.18)
                .max(1.0);
            let double_strike_ev = if a_unit.has_pet_trait("double_strike") {
                1.0 + 0.35 * 0.65
            } else {
                1.0
            };
            raw * (1.0 - phys_red / 100.0).max(0.25) * double_strike_ev
        };
        let perception_mult = if a.has_perception && t.is_stealthed {
            1.10
        } else {
            1.0
        };
        let crit_ev = if t_unit.has_pet_trait("anti_crit") {
            1.0
        } else {
            1.0 + (a_unit.stats.crit_pct as f32 / 100.0) * 0.50
        };
        let party_mult = a_unit.party_damage_dealt_mult() * t_unit.party_damage_taken_mult();
        finalize_estimate(
            base * perception_mult * party_mult,
            crit_ev,
            remaining_ehp(t, blackboard),
        )
    }

    /// Estimate expected 1-ply damage of a class `SkillSpec` against `target`.
    pub fn estimate_skill(
        engine: &BattleEngine,
        _data: &GameData,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        actor: UnitRef,
        target: UnitRef,
        skill: &SkillSpec,
    ) -> LethalEstimate {
        let (Some(a), Some(t), Some(a_unit), Some(t_unit)) = (
            features.unit(actor),
            features.unit(target),
            engine.unit(actor),
            engine.unit(target),
        ) else {
            return zero_estimate(0);
        };
        if !t.alive {
            return zero_estimate(0);
        }
        let rem = remaining_ehp(t, blackboard);

        match skill.kind {
            SkillKind::PhysicalAttack => {
                if t.is_phys_immune {
                    return zero_estimate(rem);
                }
                let single_rank = a_unit.talent_rank("tj_single_focus");
                let aoe_rank = a_unit.talent_rank("tj_aoe_focus");
                let exec_rank = a_unit.talent_rank("tj_execute_fury");
                let is_single = skill.max_targets == 1;
                let talent_scale = if is_single {
                    1.0 + 0.08 * single_rank as f32
                } else {
                    1.0 + 0.10 * aoe_rank as f32
                };
                let ignore_def =
                    skill.ignore_def_pct + if is_single { 4.0 * single_rank as f32 } else { 0.0 };
                let eff_pdef = t.effective_pdef * (1.0 - ignore_def / 100.0).max(0.0);
                let phys_red = (phys_dmg_reduce_pct(&t_unit.statuses) + t_unit.iron_shell_reduce_pct()).min(75.0);
                let exec_mult = if t.hp_pct < 0.45 && exec_rank > 0 {
                    1.0 + 0.10 * exec_rank as f32
                } else {
                    1.0
                };
                let perception_mult = if a.has_perception && t.is_stealthed {
                    1.10
                } else {
                    1.0
                };
                let base_raw = (a.effective_patk * 1.15 - eff_pdef * 0.55)
                    .max(a.effective_patk * 0.22)
                    .max(1.0);
                let expected_base = base_raw
                    * (skill.power_pct / 100.0)
                    * talent_scale
                    * exec_mult
                    * perception_mult
                    * (1.0 - phys_red / 100.0).max(0.25)
                    * a_unit.party_damage_dealt_mult()
                    * t_unit.party_damage_taken_mult();
                let crit_ev = if t_unit.has_pet_trait("anti_crit") {
                    1.0
                } else {
                    1.0 + (a_unit.stats.crit_pct as f32 / 100.0) * 0.50
                };
                finalize_estimate(expected_base, crit_ev, rem)
            }
            SkillKind::MagicAttack => {
                if t.is_magic_immune {
                    return zero_estimate(rem);
                }
                let eff_mdef = t.effective_mdef * (1.0 - skill.ignore_def_pct / 100.0).max(0.0);
                let magic_red = magic_dmg_reduce_pct(&t_unit.statuses);
                let fixed_floor = if skill.id == "lingxu_taiyi_thunder" {
                    240.0
                } else {
                    0.0
                };
                let base_raw = (a.effective_matk * 1.12 - eff_mdef * 0.52 + fixed_floor)
                    .max(a.effective_matk * 0.25 + fixed_floor)
                    .max(1.0);
                let sealed_mult =
                    if skill.status_effect.as_deref() == Some("bonus_vs_sealed") && t.is_any_sealed() {
                        1.35
                    } else {
                        1.0
                    };
                let shield_mult =
                    if skill.status_effect.as_deref() == Some("double_vs_shield") && t.shield > 0 {
                        2.0
                    } else {
                        1.0
                    };
                let talent_mult = match skill.id.as_str() {
                    "xuanlei_sky_thunder" | "xuanlei_karma_flame" | "xuanlei_mana_drain_bolt" => {
                        1.0 + 0.09 * a_unit.talent_rank("xl_aoe_focus") as f32
                    }
                    "xuanlei_chiyang_lotus" | "xuanlei_shield_breaker" => {
                        1.0 + 0.10 * a_unit.talent_rank("xl_single_burst") as f32
                    }
                    "lingxu_taiyi_thunder" => {
                        1.0 + 0.12 * a_unit.talent_rank("lx_thunder_focus") as f32
                    }
                    "jishi_lotus_wrath" => {
                        1.0 + 0.15 * a_unit.talent_rank("js_magic_aoe_wrath") as f32
                    }
                    _ => 1.0,
                };
                let perception_mult = if a.has_perception && t.is_stealthed {
                    1.10
                } else {
                    1.0
                };
                let expected_base = base_raw
                    * (skill.power_pct / 100.0)
                    * talent_mult
                    * sealed_mult
                    * shield_mult
                    * perception_mult
                    * (1.0 - magic_red / 100.0).max(0.25)
                    * a_unit.party_damage_dealt_mult()
                    * t_unit.party_damage_taken_mult();
                let crit_ev = if t_unit.has_pet_trait("anti_crit") {
                    1.0
                } else {
                    1.0 + (a_unit.effective_magic_crit_pct() / 100.0) * 0.45
                };
                finalize_estimate(expected_base, crit_ev, rem)
            }
            _ => zero_estimate(rem),
        }
    }

    /// Estimate expected 1-ply damage of an offensive tactic artifact (`double_phys_strike`,
    /// `armor_pierce_phys`, `double_magic_strike`).
    pub fn estimate_artifact(
        engine: &BattleEngine,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        actor: UnitRef,
        target: UnitRef,
        spec: &ArtifactSpec,
    ) -> LethalEstimate {
        let (Some(a), Some(t), Some(a_unit), Some(t_unit)) = (
            features.unit(actor),
            features.unit(target),
            engine.unit(actor),
            engine.unit(target),
        ) else {
            return zero_estimate(0);
        };
        if !t.alive {
            return zero_estimate(0);
        }
        let rem = remaining_ehp(t, blackboard);

        match spec.effect_key.as_str() {
            "double_phys_strike" | "armor_pierce_phys" => {
                if t.is_phys_immune {
                    return zero_estimate(rem);
                }
                let ignore = if spec.effect_key == "armor_pierce_phys" {
                    45.0
                } else {
                    0.0
                };
                let eff_pdef = t.effective_pdef * (1.0 - ignore / 100.0);
                let phys_red = (phys_dmg_reduce_pct(&t_unit.statuses) + t_unit.iron_shell_reduce_pct()).min(75.0);
                let base_raw = (a.effective_patk * 1.15 - eff_pdef * 0.55)
                    .max(a.effective_patk * 0.22)
                    .max(1.0);
                let expected_base = base_raw
                    * (spec.power_pct / 100.0)
                    * (1.0 - phys_red / 100.0).max(0.25)
                    * a_unit.party_damage_dealt_mult()
                    * t_unit.party_damage_taken_mult();
                let crit_ev = 1.0 + (a_unit.stats.crit_pct as f32 / 100.0) * 0.50;
                finalize_estimate(expected_base, crit_ev, rem)
            }
            "double_magic_strike" => {
                if t.is_magic_immune {
                    return zero_estimate(rem);
                }
                let eff_mdef = t.effective_mdef * 0.90;
                let magic_red = magic_dmg_reduce_pct(&t_unit.statuses);
                let base_raw = (a.effective_matk * 1.12 - eff_mdef * 0.52)
                    .max(a.effective_matk * 0.25)
                    .max(1.0);
                let expected_base = base_raw
                    * (spec.power_pct / 100.0)
                    * (1.0 - magic_red / 100.0).max(0.25)
                    * a_unit.party_damage_dealt_mult()
                    * t_unit.party_damage_taken_mult();
                let crit_ev = 1.0 + (a_unit.effective_magic_crit_pct() / 100.0) * 0.45;
                finalize_estimate(expected_base, crit_ev, rem)
            }
            _ => zero_estimate(rem),
        }
    }
}

fn remaining_ehp(t: &crate::features::UnitFeature, blackboard: &TeamBlackboard) -> u32 {
    let planned = blackboard.planned_damage_on(t.unit_ref);
    t.effective_ehp().saturating_sub(planned)
}

fn zero_estimate(rem: u32) -> LethalEstimate {
    LethalEstimate {
        expected_damage: 0,
        min_damage: 0,
        max_damage: 0,
        remaining_ehp_before: rem,
        lethal_probability: 0.0,
        guaranteed_kill: false,
        overkill_waste: 0,
    }
}

fn finalize_estimate(base: f32, crit_ev: f32, rem_ehp: u32) -> LethalEstimate {
    let min_dmg = (base * 0.96).round().max(1.0) as u32;
    let exp_dmg = (base * crit_ev).round().max(1.0) as u32;
    let max_dmg = (base * 1.50 * 1.04).round().max(1.0) as u32;

    let (lethal_probability, guaranteed_kill) = if rem_ehp == 0 {
        (0.0, false) // already overkilled by earlier allies!
    } else if min_dmg >= rem_ehp {
        (1.0, true)
    } else if exp_dmg >= rem_ehp {
        (0.75, false)
    } else if max_dmg >= rem_ehp {
        (0.30, false)
    } else {
        ((exp_dmg as f32 / rem_ehp as f32).clamp(0.0, 0.25), false)
    };
    let overkill_waste = exp_dmg.saturating_sub(rem_ehp);

    LethalEstimate {
        expected_damage: exp_dmg,
        min_damage: min_dmg,
        max_damage: max_dmg,
        remaining_ehp_before: rem_ehp,
        lethal_probability,
        guaranteed_kill,
        overkill_waste,
    }
}
