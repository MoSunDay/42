//! Unified 7-stat combat panel calculator for Characters (fixed aptitude = 100)
//! and Summon Pets (pure aptitude linear formula, zero growth rate, strictly weaker than geared humans).

use std::collections::HashMap;

use game_data::{ClassId, EnlightenmentSchool, GameData, StatKind};
use shared_proto::{CombatStats, EquipSnapshot};

use crate::error::CoreError;

/// Character five-dimensional aptitude — always fixed at 100 (no level-grinding or growth-rate bloat).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharAptitude {
    pub vit: u16,
    pub str_: u16,
    pub mag: u16,
    pub end: u16,
    pub agi: u16,
}

impl CharAptitude {
    pub const FIXED_100: Self = Self {
        vit: 100,
        str_: 100,
        mag: 100,
        end: 100,
        agi: 100,
    };
}

/// Helper to add a flat stat bonus to a `CombatStats` panel.
pub fn add_stat(stats: &mut CombatStats, kind: StatKind, amount: u32) {
    match kind {
        StatKind::Hp => stats.hp = stats.hp.saturating_add(amount),
        StatKind::Mp => stats.mp = stats.mp.saturating_add(amount),
        StatKind::Patk => stats.patk = stats.patk.saturating_add(amount),
        StatKind::Pdef => stats.pdef = stats.pdef.saturating_add(amount),
        StatKind::Matk => stats.matk = stats.matk.saturating_add(amount),
        StatKind::Mdef => stats.mdef = stats.mdef.saturating_add(amount),
        StatKind::Spd => stats.spd = stats.spd.saturating_add(amount),
        StatKind::CritPct => stats.crit_pct = stats.crit_pct.saturating_add(amount as u16),
        StatKind::SealHitPct => stats.seal_hit_pct = stats.seal_hit_pct.saturating_add(amount as u16),
        StatKind::SealResistPct => {
            stats.seal_resist_pct = stats.seal_resist_pct.saturating_add(amount as u16)
        }
        StatKind::HealPct => stats.heal_pct = stats.heal_pct.saturating_add(amount as u16),
    }
}

/// Compute a naked character's baseline stats using fixed aptitude 100 and class stat weights.
pub fn compute_character_base_stats(
    data: &GameData,
    class_id: ClassId,
) -> Result<CombatStats, CoreError> {
    let cls = data.class(class_id).ok_or(CoreError::UnknownClass(class_id))?;
    let c = &data.classes.base_stat_constants;
    let w = &cls.stat_weights;
    let a = CharAptitude::FIXED_100;

    let base_spd = c.spd_per_aptitude * a.agi as f32 * w.spd;
    let spd_with_passive = base_spd * (1.0 + cls.passive.speed_bonus_pct / 100.0);

    Ok(CombatStats {
        hp: (c.hp_per_aptitude * a.vit as f32 * w.hp).round() as u32,
        mp: (c.mp_per_aptitude * a.mag as f32 * w.mp).round() as u32,
        patk: (c.patk_per_aptitude * a.str_ as f32 * w.patk).round() as u32,
        pdef: (c.pdef_per_aptitude * a.end as f32 * w.pdef).round() as u32,
        matk: (c.matk_per_aptitude * a.mag as f32 * w.matk).round() as u32,
        mdef: (c.mdef_per_aptitude * a.end as f32 * w.mdef).round() as u32,
        spd: spd_with_passive.round() as u32,
        crit_pct: cls.passive.crit_bonus_pct.round() as u16,
        seal_hit_pct: 0,
        seal_resist_pct: 0,
        heal_pct: cls.passive.heal_bonus_pct.round() as u16,
    })
}

/// Look up extra potential main-stat bonus % for gem levels > 6.
pub fn potential_bonus_pct(data: &GameData, potential_active: bool, gem_level: u8) -> f32 {
    if !potential_active || gem_level <= data.gems.max_safe_level {
        return 0.0;
    }
    data.gems
        .potential_bonus_pct_by_level
        .iter()
        .find(|p| p.gem_level == gem_level)
        .map(|p| p.extra_main_stat_pct)
        .unwrap_or(0.0)
}

/// Compute a naked un-sected wanderer's (`散修`) neutral baseline stats (fixed aptitude 100, 1.0 weights, zero sect passive).
pub fn compute_wanderer_base_stats(data: &GameData) -> CombatStats {
    let c = &data.classes.base_stat_constants;
    let a = CharAptitude::FIXED_100;
    CombatStats {
        hp: (c.hp_per_aptitude * a.vit as f32).round() as u32,
        mp: (c.mp_per_aptitude * a.mag as f32).round() as u32,
        patk: (c.patk_per_aptitude * a.str_ as f32).round() as u32,
        pdef: (c.pdef_per_aptitude * a.end as f32).round() as u32,
        matk: (c.matk_per_aptitude * a.mag as f32).round() as u32,
        mdef: (c.mdef_per_aptitude * a.end as f32).round() as u32,
        spd: (c.spd_per_aptitude * a.agi as f32).round() as u32,
        crit_pct: 0,
        seal_hit_pct: 0,
        seal_resist_pct: 0,
        heal_pct: 0,
    }
}

/// Compute an un-sected wanderer's (`散修`) full combat stats (fixed aptitude 100 + equipped gear/gems/burn/enlightenment).
pub fn compute_wanderer_stats(
    data: &GameData,
    equipped: &[EquipSnapshot],
) -> Result<CombatStats, CoreError> {
    let base = compute_wanderer_base_stats(data);
    apply_equipped_gear_to_stats(data, base, 0.0, equipped)
}

/// Compute a character's full combat stats: fixed aptitude 100 + class weights + equipped gear
/// (primary/secondary + random affixes + gems + potential activation bonus + enlightenment & 2/4/6 resonance).
pub fn compute_character_stats(
    data: &GameData,
    class_id: ClassId,
    equipped: &[EquipSnapshot],
) -> Result<CombatStats, CoreError> {
    let cls = data.class(class_id).ok_or(CoreError::UnknownClass(class_id))?;
    let base = compute_character_base_stats(data, class_id)?;
    apply_equipped_gear_to_stats(data, base, cls.passive.speed_bonus_pct, equipped)
}

fn apply_equipped_gear_to_stats(
    data: &GameData,
    mut stats: CombatStats,
    speed_bonus_pct: f32,
    equipped: &[EquipSnapshot],
) -> Result<CombatStats, CoreError> {
    let mut flat_spd_from_gear: u32 = 0;
    let mut school_counts: HashMap<EnlightenmentSchool, u8> = HashMap::new();

    for item in equipped.iter().filter(|e| e.equipped && e.identified) {
        let slot_spec = data
            .equipment
            .slots
            .iter()
            .find(|s| s.slot == item.slot)
            .ok_or(CoreError::UnknownEquipSlot(item.slot))?;

        let burn_pct = if item.burn_active {
            data.equipment.burn_rules.burn_stat_bonus_pct
        } else {
            0.0
        };
        let total_mult =
            1.0 + (potential_bonus_pct(data, item.potential_active, item.gem_level) + burn_pct) / 100.0;
        let prim_val = (item.primary_value as f32 * total_mult).round() as u32;
        let sec_val = (item.secondary_value as f32 * total_mult).round() as u32;

        if slot_spec.primary_stat == StatKind::Spd {
            flat_spd_from_gear += prim_val;
        } else {
            add_stat(&mut stats, slot_spec.primary_stat, prim_val);
        }
        if slot_spec.secondary_stat == StatKind::Spd {
            flat_spd_from_gear += sec_val;
        } else {
            add_stat(&mut stats, slot_spec.secondary_stat, sec_val);
        }

        // Random sub-affixes
        for afx in &item.affixes {
            let spec = data
                .equipment
                .affix_pool
                .iter()
                .find(|a| a.id == afx.affix_id)
                .ok_or_else(|| CoreError::UnknownAffix(afx.affix_id.clone()))?;
            if spec.stat == StatKind::Spd {
                flat_spd_from_gear += afx.value;
            } else {
                add_stat(&mut stats, spec.stat, afx.value);
            }
        }

        // Socketed gem
        if let Some(gem_kind) = item.gem_kind {
            if item.gem_level > 0 {
                let gem_spec = data
                    .gems
                    .gems
                    .iter()
                    .find(|g| g.kind == gem_kind)
                    .ok_or(CoreError::UnknownGem(gem_kind))?;
                let gem_val = gem_spec.value_per_level.saturating_mul(item.gem_level as u32);
                if gem_spec.stat == StatKind::Spd {
                    flat_spd_from_gear += gem_val;
                } else {
                    add_stat(&mut stats, gem_spec.stat, gem_val);
                }
            }
        }

        // Enlightenment single-piece stat & school counter
        if let Some(enl) = &item.enlightenment {
            let school_spec = data
                .enlightenment
                .schools
                .iter()
                .find(|s| s.school == enl.school)
                .ok_or(CoreError::UnknownEnlightenmentSchool(enl.school))?;
            if school_spec.primary_stat == StatKind::Spd {
                flat_spd_from_gear += enl.value;
            } else {
                add_stat(&mut stats, school_spec.primary_stat, enl.value);
            }
            *school_counts.entry(enl.school).or_insert(0) += 1;
        }
    }

    // Apply 2/4/6-piece enlightenment resonance bonuses
    for (school, count) in school_counts {
        if let Some(school_spec) = data.enlightenment.schools.iter().find(|s| s.school == school) {
            for res in &school_spec.resonances {
                if count >= res.pieces {
                    if res.stat == StatKind::Spd {
                        flat_spd_from_gear += res.bonus_value;
                    } else {
                        add_stat(&mut stats, res.stat, res.bonus_value);
                    }
                }
            }
        }
    }

    // Apply class speed passive consistently to gear speed as well
    let scaled_gear_spd =
        (flat_spd_from_gear as f32 * (1.0 + speed_bonus_pct / 100.0)).round() as u32;
    stats.spd = stats.spd.saturating_add(scaled_gear_spd);

    Ok(stats)
}

/// Compute a summon pet's stats using pure aptitude linear scaling (NO growth rate, NO equipment).
pub fn compute_pet_stats(
    data: &GameData,
    archetype_id: &str,
    aptitude: u16,
) -> Result<CombatStats, CoreError> {
    let arch = data
        .pet(archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(archetype_id.to_string()))?;
    let c = &data.pets.stat_constants;
    let rm = &arch.role_multipliers;
    let apt = aptitude as f32;

    let mut stats = CombatStats {
        hp: (c.hp_per_aptitude * apt * rm.hp).round() as u32,
        mp: (c.mp_per_aptitude * apt * rm.mp).round() as u32,
        patk: (c.patk_per_aptitude * apt * rm.patk).round() as u32,
        pdef: (c.pdef_per_aptitude * apt * rm.pdef).round() as u32,
        matk: (c.matk_per_aptitude * apt * rm.matk).round() as u32,
        mdef: (c.mdef_per_aptitude * apt * rm.mdef).round() as u32,
        spd: (c.spd_per_aptitude * apt * rm.spd).round() as u32,
        crit_pct: 0,
        seal_hit_pct: 0,
        seal_resist_pct: 0,
        heal_pct: 0,
    };

    for t in &arch.traits {
        match t.as_str() {
            "phys_crit" | "magic_crit" => stats.crit_pct += 6,
            "seal_resist" => stats.seal_resist_pct += 10,
            _ => {}
        }
    }
    Ok(stats)
}

/// Compute a summon pet's full combat stats including structured passive pet skills (<= 9 slots)
/// and optional World-Guild-War Burn (`+10%` across all 7 base stats).
pub fn compute_pet_stats_full(
    data: &GameData,
    archetype_id: &str,
    aptitude: u16,
    skills: &[String],
    burn_active: bool,
) -> Result<CombatStats, CoreError> {
    let arch = data
        .pet(archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(archetype_id.to_string()))?;
    let c = &data.pets.stat_constants;
    let rm = &arch.role_multipliers;
    let apt = aptitude as f32;

    let base = CombatStats {
        hp: (c.hp_per_aptitude * apt * rm.hp).round() as u32,
        mp: (c.mp_per_aptitude * apt * rm.mp).round() as u32,
        patk: (c.patk_per_aptitude * apt * rm.patk).round() as u32,
        pdef: (c.pdef_per_aptitude * apt * rm.pdef).round() as u32,
        matk: (c.matk_per_aptitude * apt * rm.matk).round() as u32,
        mdef: (c.mdef_per_aptitude * apt * rm.mdef).round() as u32,
        spd: (c.spd_per_aptitude * apt * rm.spd).round() as u32,
        crit_pct: 0,
        seal_hit_pct: 0,
        seal_resist_pct: 0,
        heal_pct: 0,
    };

    if skills.is_empty() && !burn_active {
        return compute_pet_stats(data, archetype_id, aptitude);
    }
    Ok(crate::pet_rating::apply_pet_passive_skills_and_burn(
        data,
        base,
        skills,
        burn_active,
    ))
}
