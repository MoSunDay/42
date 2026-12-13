//! Startup redline validator for the 32-species Pet Catalog (`pets.toml` + `pets_catalog.toml`)
//! and 3-factor Pet Composite Rating Formula (`天资 + 技能个数 + 技能等级`).

use std::collections::{HashMap, HashSet};

use crate::schema::{PetRole, StatKind};
use crate::validate::{check_non_overlapping_grades, DataValidationError};
use crate::GameData;

const TABLE: &str = "pets.toml";

const KNOWN_LEGACY_PET_TRAITS: &[&str] = &[
    "swift_feed",
    "blessed_revive_low",
    "blessed_revive_med",
    "stealth_opening",
    "iron_shell",
    "anti_crit",
    "magic_burst",
    "magic_crit",
    "perception",
    "double_strike",
    "phys_crit",
    "vampiric",
    "guardian_shield",
    "thorns_counter",
    "seal_resist",
];

fn err(msg: impl Into<String>) -> DataValidationError {
    DataValidationError {
        table: TABLE,
        message: msg.into(),
    }
}

pub fn validate_pets(
    data: &GameData,
    ref_human_hp: f32,
    ref_human_offense: f32,
    ref_human_defense: f32,
    errors: &mut Vec<DataValidationError>,
) {
    if data.pets.max_loadout_slots != 20 || data.pets.max_battle_summons != 5 {
        errors.push(err("Pets must allow 20 carried loadout slots and 5 battle summons"));
    }
    if data.pets.min_archetypes < 30 {
        errors.push(err(format!(
            "min_archetypes must be >= 30, got {}",
            data.pets.min_archetypes
        )));
    }
    if data.pets.archetypes.len() < data.pets.min_archetypes {
        errors.push(err(format!(
            "Expected >= {} pet archetypes, got {}",
            data.pets.min_archetypes,
            data.pets.archetypes.len()
        )));
    }
    if (data.pets.burn_stat_bonus_pct - 10.0).abs() > f32::EPSILON {
        errors.push(err(format!(
            "burn_stat_bonus_pct must be 10.0, got {}",
            data.pets.burn_stat_bonus_pct
        )));
    }

    validate_rating_formula(data, errors);

    let cap_ratio = data.pets.max_ratio_vs_geared_human;
    let map_ids: HashSet<&str> = data.maps.maps.iter().map(|m| m.id.as_str()).collect();
    let act_ids: HashSet<&str> = data
        .activities
        .activities
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    let special_ids: HashSet<&str> = data
        .pet_skills
        .special_skills
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    let family_ids: HashSet<&str> = data
        .pet_skills
        .general_families
        .iter()
        .map(|f| f.family_id.as_str())
        .collect();

    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut pet_skill_ids = HashSet::new();
    let mut role_counts: HashMap<PetRole, usize> = HashMap::new();
    let mut special_carriers: HashMap<&str, usize> = HashMap::new();

    for pet in &data.pets.archetypes {
        if pet.id.trim().is_empty() || !seen_ids.insert(pet.id.as_str()) {
            errors.push(err(format!("invalid or duplicate pet archetype id '{}'", pet.id)));
        }
        if pet.name.trim().is_empty() || !seen_names.insert(pet.name.as_str()) {
            errors.push(err(format!("invalid or duplicate pet archetype name '{}'", pet.name)));
        }
        if pet.skeleton_family.trim().is_empty() {
            errors.push(err(format!("pet '{}' missing skeleton_family", pet.id)));
        }
        *role_counts.entry(pet.role).or_insert(0) += 1;

        check_non_overlapping_grades(TABLE, &pet.id, &pet.aptitude_ranges, errors);

        for tr in &pet.traits {
            if !KNOWN_LEGACY_PET_TRAITS.contains(&tr.as_str()) {
                errors.push(err(format!("Pet {} declares unknown trait '{}'", pet.id, tr)));
            }
        }

        if pet.source_maps.is_empty() && pet.source_activities.is_empty() {
            errors.push(err(format!(
                "Pet '{}' must bind at least one source_map or source_activity",
                pet.id
            )));
        }
        for mid in &pet.source_maps {
            if !map_ids.contains(mid.as_str()) {
                errors.push(err(format!("Pet '{}' references unknown map '{}'", pet.id, mid)));
            }
        }
        for aid in &pet.source_activities {
            if !act_ids.contains(aid.as_str()) {
                errors.push(err(format!(
                    "Pet '{}' references unknown activity '{}'",
                    pet.id, aid
                )));
            }
        }

        if let Some(sp_id) = &pet.innate_special_skill {
            if !special_ids.contains(sp_id.as_str()) {
                errors.push(err(format!(
                    "Pet '{}' references unknown innate_special_skill '{}'",
                    pet.id, sp_id
                )));
            } else {
                *special_carriers.entry(sp_id.as_str()).or_insert(0) += 1;
            }
        }
        if pet.innate_general_pool.len() < 3 {
            errors.push(err(format!(
                "Pet '{}' must define >= 3 innate_general_pool families, got {}",
                pet.id,
                pet.innate_general_pool.len()
            )));
        }
        for fam in &pet.innate_general_pool {
            if !family_ids.contains(fam.as_str()) {
                errors.push(err(format!(
                    "Pet '{}' references unknown general skill family '{}'",
                    pet.id, fam
                )));
            }
        }

        for ps in &pet.active_skills {
            if !pet_skill_ids.insert(ps.id.as_str()) {
                errors.push(err(format!("Duplicate pet active skill id '{}'", ps.id)));
            }
            if data.skill(&ps.id).is_some() {
                errors.push(err(format!(
                    "Pet active skill id '{}' collides with a class skill",
                    ps.id
                )));
            }
            if ps.hits == 0 || ps.max_targets == 0 || ps.speed_factor <= 0.0 {
                errors.push(err(format!(
                    "Pet skill '{}' has invalid hits/max_targets/speed_factor",
                    ps.id
                )));
            }
        }

        // Strict <= 82% geared human ceiling at maximum aptitude
        let max_apt_ratio = (pet.aptitude_ranges.jia.max.max(data.pets.rating_formula.aptitude_max as u32)
            as f32)
            / 100.0;
        let sc = &data.pets.stat_constants;
        let rm = &pet.role_multipliers;
        let max_hp = sc.hp_per_aptitude * 100.0 * max_apt_ratio * rm.hp;
        let max_off = (sc.patk_per_aptitude * 100.0 * max_apt_ratio * rm.patk)
            .max(sc.matk_per_aptitude * 100.0 * max_apt_ratio * rm.matk);
        let max_def = (sc.pdef_per_aptitude * 100.0 * max_apt_ratio * rm.pdef)
            .max(sc.mdef_per_aptitude * 100.0 * max_apt_ratio * rm.mdef);

        if max_hp > ref_human_hp * cap_ratio {
            errors.push(err(format!(
                "Pet {} max HP ({max_hp:.0}) exceeds {:.0}% of geared human HP ({ref_human_hp:.0})",
                pet.id,
                cap_ratio * 100.0
            )));
        }
        if max_off > ref_human_offense * cap_ratio {
            errors.push(err(format!(
                "Pet {} max Offense ({max_off:.0}) exceeds {:.0}% of geared human Offense ({ref_human_offense:.0})",
                pet.id,
                cap_ratio * 100.0
            )));
        }
        if max_def > ref_human_defense * cap_ratio {
            errors.push(err(format!(
                "Pet {} max Defense ({max_def:.0}) exceeds {:.0}% of geared human Defense ({ref_human_defense:.0})",
                pet.id,
                cap_ratio * 100.0
            )));
        }
    }

    // All 5 tactical roles must be well represented (>= 5 species each)
    for role in [
        PetRole::SpeedSupport,
        PetRole::TurtleTank,
        PetRole::MagicFinisher,
        PetRole::PhysicalBurst,
        PetRole::ShieldGuard,
    ] {
        let count = role_counts.get(&role).copied().unwrap_or(0);
        if count < 5 {
            errors.push(err(format!(
                "PetRole {:?} must have >= 5 species, got {count}",
                role
            )));
        }
    }

    // Every special skill must have >= 2 native carrier species
    for sp in &data.pet_skills.special_skills {
        let carriers = special_carriers.get(sp.id.as_str()).copied().unwrap_or(0);
        if carriers < 2 {
            errors.push(err(format!(
                "Special skill '{}' ({}) must have >= 2 native pet archetypes, got {carriers}",
                sp.id, sp.name
            )));
        }
    }

    let _ = StatKind::Hp; // keep import clean if extended later
}

fn validate_rating_formula(data: &GameData, errors: &mut Vec<DataValidationError>) {
    let rf = &data.pets.rating_formula;
    if rf.aptitude_min >= rf.aptitude_max {
        errors.push(err(format!(
            "rating_formula aptitude_min ({}) must be < aptitude_max ({})",
            rf.aptitude_min, rf.aptitude_max
        )));
    }
    let expected_len = data.pet_skills.max_skills_per_pet + 1;
    if rf.skill_count_scores.len() != expected_len {
        errors.push(err(format!(
            "rating_formula skill_count_scores len must be {expected_len}, got {}",
            rf.skill_count_scores.len()
        )));
    }
    for w in rf.skill_count_scores.windows(2) {
        if w[1] < w[0] {
            errors.push(err("rating_formula skill_count_scores must be monotonically non-decreasing"));
            break;
        }
    }
    if !(rf.low_skill_score < rf.high_skill_score && rf.high_skill_score < rf.special_skill_score) {
        errors.push(err(
            "rating_formula skill tier scores must satisfy low < high < special",
        ));
    }
    let max_score = rf.max_possible_score(
        data.pet_skills.max_skills_per_pet,
        data.pet_skills.max_special_skills_per_pet,
    );
    if !(rf.threshold_wu == 0
        && rf.threshold_wu < rf.threshold_ding
        && rf.threshold_ding < rf.threshold_bing
        && rf.threshold_bing < rf.threshold_yi
        && rf.threshold_yi < rf.threshold_jia
        && rf.threshold_jia <= max_score)
    {
        errors.push(err(format!(
            "rating_formula thresholds must satisfy 0 == wu < ding < bing < yi < jia <= {max_score}"
        )));
    }
}
