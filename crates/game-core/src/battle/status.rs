//! Unified deterministic status effect model (seals, debuffs, buffs, shields, rest, counter-stance, DoTs).

use serde::{Deserialize, Serialize};
use shared_proto::StatusEffectView;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusEffect {
    pub key: String,
    pub remaining_turns: u8,
    pub value: u32,
}

impl StatusEffect {
    pub fn new(key: impl Into<String>, remaining_turns: u8, value: u32) -> Self {
        Self {
            key: key.into(),
            remaining_turns,
            value,
        }
    }

    pub fn to_view(&self) -> StatusEffectView {
        StatusEffectView {
            key: self.key.clone(),
            remaining_turns: self.remaining_turns,
            value: self.value,
        }
    }

    pub fn from_view(view: StatusEffectView) -> Self {
        Self {
            key: view.key,
            remaining_turns: view.remaining_turns,
            value: view.value,
        }
    }
}

/// Insert or refresh a status effect deterministically (takes max remaining turns & latest potency).
pub fn apply_or_refresh_status(
    statuses: &mut Vec<StatusEffect>,
    key: impl Into<String>,
    turns: u8,
    value: u32,
) {
    if turns == 0 {
        return;
    }
    let key = key.into();
    if let Some(existing) = statuses.iter_mut().find(|s| s.key == key) {
        existing.remaining_turns = existing.remaining_turns.max(turns);
        existing.value = value;
    } else {
        statuses.push(StatusEffect {
            key,
            remaining_turns: turns,
            value,
        });
    }
}

pub fn has_status(statuses: &[StatusEffect], key: &str) -> bool {
    statuses.iter().any(|s| s.key == key && s.remaining_turns > 0)
}

pub fn is_sealed_all(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "seal_both")
}

pub fn is_sealed_magic(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "seal_magic_and_shred")
        || has_status(statuses, "seal_magic_artifact_and_shred")
}

pub fn is_sealed_artifact(statuses: &[StatusEffect]) -> bool {
    is_sealed_all(statuses)
        || has_status(statuses, "seal_artifact")
        || has_status(statuses, "seal_magic_artifact_and_shred")
}

pub fn is_sealed_medicine(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "seal_medicine")
}

pub fn is_sealed_magic_and_artifact(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "seal_magic_artifact_and_shred")
}

pub fn is_confused(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "chaos")
}

pub fn is_any_sealed(statuses: &[StatusEffect]) -> bool {
    is_sealed_all(statuses)
        || is_sealed_magic(statuses)
        || is_confused(statuses)
        || has_status(statuses, "seal_artifact")
        || has_status(statuses, "seal_medicine")
}

pub fn is_phys_immune(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "phys_immune") || has_status(statuses, "hexagram_yang_ward")
}

pub fn is_magic_immune(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "magic_immune") || has_status(statuses, "hexagram_yin_ward")
}

pub fn magic_crit_bonus_pct(statuses: &[StatusEffect]) -> f32 {
    if has_status(statuses, "matk_crit_up") {
        15.0
    } else {
        0.0
    }
}

pub fn is_resting(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "rest")
}

/// Duration in turns of Heavy Injury (`重伤` / `anti_heal`) automatically applied whenever a downed unit is revived.
pub const REVIVE_ANTI_HEAL_TURNS: u8 = 3;
/// Percentage by which Heavy Injury (`重伤` / `anti_heal`) reduces all incoming medical / healing / revive HP effects.
pub const ANTI_HEAL_REDUCTION_PCT: u32 = 70;
/// Residual healing multiplier under Heavy Injury (`1.0 - 0.70 = 0.30`).
pub const ANTI_HEAL_HEAL_MULT: f32 = 0.30;

pub fn is_anti_heal(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "anti_heal")
}

/// Pure multiplier (`0.30` if `anti_heal` is active, else `1.00`) applied uniformly to all healing & revive HP restoration.
pub fn anti_heal_multiplier(statuses: &[StatusEffect]) -> f32 {
    if is_anti_heal(statuses) {
        ANTI_HEAL_HEAL_MULT
    } else {
        1.0
    }
}

/// Apply or reset 3-turn Heavy Injury (`重伤` / `anti_heal`) on a freshly revived unit.
/// Non-stacking (keeps single entry with `-70%` potency) and resettable (`remaining_turns = max(existing, 3)`).
pub fn apply_revive_anti_heal(statuses: &mut Vec<StatusEffect>) {
    apply_or_refresh_status(
        statuses,
        "anti_heal",
        REVIVE_ANTI_HEAL_TURNS,
        ANTI_HEAL_REDUCTION_PCT,
    );
}

pub fn is_seal_immune(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "seal_immune")
}

pub fn has_counter_stance(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "counter_stance")
}

pub fn is_stealthed(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "stealth")
}

pub fn has_perception_status(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "perception")
}

pub fn is_taunting(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "pet_taunt_guard")
}

pub fn is_dazed(statuses: &[StatusEffect]) -> bool {
    has_status(statuses, "dazed")
}

/// Extra healing reduction percentage (`0.0..=50.0`) from `瘴毒` (`venom_anti_heal`).
pub fn venom_anti_heal_pct(statuses: &[StatusEffect]) -> f32 {
    statuses
        .iter()
        .filter(|s| s.key == "venom_anti_heal" && s.remaining_turns > 0)
        .map(|s| s.value as f32)
        .fold(0.0f32, f32::max)
        .clamp(0.0, 50.0)
}

/// Net speed percentage modifier from active buffs/debuffs (clamped to `[-60.0, +100.0]`).
pub fn speed_modifier_pct(statuses: &[StatusEffect]) -> f32 {
    let mut mod_pct = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "ally_spd_up" | "ally_all_spd_up" | "tower_swift_affix" | "taixu_spd_up" => {
                mod_pct += s.value as f32;
            }
            "tower_sword_intent" => mod_pct += (s.value as f32) * 0.5,
            "enemy_spd_down" | "spd_down" => mod_pct -= s.value as f32,
            _ => {}
        }
    }
    mod_pct.clamp(-60.0, 100.0)
}

/// Net physical attack percentage modifier (clamped to `[-60.0, +100.0]`).
pub fn patk_modifier_pct(statuses: &[StatusEffect]) -> f32 {
    let mut mod_pct = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "patk_pdef_up" | "ally_patk_up" | "tower_sword_intent" | "taixu_dmg_up"
            | "sparring_enlightened" => mod_pct += s.value as f32,
            "enemy_all_patk_down" | "enemy_dmg_down" | "patk_down" | "dmg_down" => {
                mod_pct -= s.value as f32;
            }
            _ => {}
        }
    }
    mod_pct.clamp(-60.0, 100.0)
}

/// Net physical defense percentage modifier (clamped to `[-65.0, +100.0]`).
pub fn pdef_modifier_pct(statuses: &[StatusEffect]) -> f32 {
    let mut mod_pct = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "patk_pdef_up" | "ally_pdef_up" | "ally_all_pdef_up" => mod_pct += s.value as f32,
            "delayed_strike" => mod_pct += 35.0,
            "def_down_major" => mod_pct -= if s.value > 0 { s.value as f32 } else { 25.0 },
            "seal_magic_and_shred" | "seal_magic_artifact_and_shred" => mod_pct -= 15.0,
            "enemy_pdef_down" | "pdef_down" => mod_pct -= s.value as f32,
            _ => {}
        }
    }
    mod_pct.clamp(-65.0, 100.0)
}

/// Net magic attack percentage modifier (clamped to `[-60.0, +100.0]`).
pub fn matk_modifier_pct(statuses: &[StatusEffect]) -> f32 {
    let mut mod_pct = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "matk_mdef_up" | "matk_crit_up" | "tower_sword_intent" | "taixu_dmg_up"
            | "sparring_enlightened" => mod_pct += s.value as f32,
            "enemy_dmg_down" | "matk_down" | "dmg_down" => mod_pct -= s.value as f32,
            _ => {}
        }
    }
    mod_pct.clamp(-60.0, 100.0)
}

/// Net magic defense percentage modifier (clamped to `[-65.0, +100.0]`).
pub fn mdef_modifier_pct(statuses: &[StatusEffect]) -> f32 {
    let mut mod_pct = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "matk_mdef_up" | "ally_mdef_up" => mod_pct += s.value as f32,
            "def_down_major" => mod_pct -= if s.value > 0 { s.value as f32 } else { 25.0 },
            "seal_magic_and_shred" | "seal_magic_artifact_and_shred" => mod_pct -= 15.0,
            "mdef_down" => mod_pct -= if s.value > 0 { s.value as f32 } else { 18.0 },
            _ => {}
        }
    }
    mod_pct.clamp(-65.0, 100.0)
}

/// Active physical damage reduction % (e.g., 混沌玄黄钟 / 剑心护体 / 不动如山).
pub fn phys_dmg_reduce_pct(statuses: &[StatusEffect]) -> f32 {
    let mut reduce = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "phys_dmg_reduce_and_shield" | "pet_taunt_guard" => reduce += s.value as f32,
            "counter_stance" => reduce += 25.0,
            _ => {}
        }
    }
    reduce.clamp(0.0, 75.0)
}

/// Active magic damage reduction % (e.g., 两仪玄光镜 / 不动如山).
pub fn magic_dmg_reduce_pct(statuses: &[StatusEffect]) -> f32 {
    let mut reduce = 0.0f32;
    for s in statuses {
        match s.key.as_str() {
            "magic_dmg_reduce" | "pet_taunt_guard" => reduce += s.value as f32,
            _ => {}
        }
    }
    reduce.clamp(0.0, 75.0)
}

/// Total end-of-turn DoT damage from burn / poison / bleed.
pub fn end_of_turn_dot_damage(statuses: &[StatusEffect]) -> u32 {
    statuses
        .iter()
        .filter(|s| matches!(s.key.as_str(), "burn" | "poison" | "bleed"))
        .map(|s| s.value)
        .fold(0u32, u32::saturating_add)
}

/// Decrement all status durations by 1 at end of turn, removing expired entries.
pub fn tick_end_of_turn_statuses(statuses: &mut Vec<StatusEffect>) -> Vec<String> {
    let mut expired = Vec::new();
    statuses.retain_mut(|s| {
        if s.remaining_turns <= 1 {
            expired.push(s.key.clone());
            false
        } else {
            s.remaining_turns -= 1;
            true
        }
    });
    expired
}

/// Extra physical crit chance bonus from encounter blessings (`taixu_crit_up`).
pub fn phys_crit_bonus_pct(statuses: &[StatusEffect]) -> f32 {
    statuses
        .iter()
        .filter(|s| s.key == "taixu_crit_up" && s.remaining_turns > 0)
        .map(|s| s.value as f32)
        .fold(0.0f32, |a, b| a + b)
        .clamp(0.0, 50.0)
}

/// Multiplicative incoming physical damage vulnerability from encounter rules (e.g. 破卦虚弱 / 阴卦物易伤).
pub fn phys_dmg_taken_mult(statuses: &[StatusEffect]) -> f32 {
    let mut bonus = 0.0f32;
    for s in statuses {
        if s.remaining_turns == 0 {
            continue;
        }
        match s.key.as_str() {
            "hexagram_exposed" | "hexagram_yin_phys_vuln" => bonus += s.value as f32,
            _ => {}
        }
    }
    (1.0 + bonus / 100.0).clamp(1.0, 2.0)
}

/// Multiplicative incoming magic damage vulnerability from encounter rules (e.g. 破卦虚弱 / 阳卦法易伤).
pub fn magic_dmg_taken_mult(statuses: &[StatusEffect]) -> f32 {
    let mut bonus = 0.0f32;
    for s in statuses {
        if s.remaining_turns == 0 {
            continue;
        }
        match s.key.as_str() {
            "hexagram_exposed" | "hexagram_yang_magic_vuln" => bonus += s.value as f32,
            _ => {}
        }
    }
    (1.0 + bonus / 100.0).clamp(1.0, 2.0)
}
