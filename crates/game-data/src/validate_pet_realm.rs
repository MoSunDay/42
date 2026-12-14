//! Startup redline validator for `pet_realm.toml` and `L01` expansion map registration.
//!
//! Enforces:
//! - Target pet realm map exists in `expansion_maps` with `MapCategory::PetRealm` & `is_pvp == false`
//! - Hourly visible spawn enforces `interval_secs == 3600`, `min_grade >= Grade::Bing`,
//!   `require_victory_for_capture == true`, valid Bing/Yi/Jia weights summing to 10,000 bps,
//!   and in-bounds unique spawn anchors
//! - Hidden encounter step curve, random skill distribution, and capture rate curves stay strictly valid

use std::collections::HashSet;

use crate::validate::DataValidationError;
use crate::{GameData, Grade, ItemDomainRef, MapCategory};

const TABLE: &str = "pet_realm.toml";
const BPS_TOTAL: u32 = 10_000;
const CANONICAL_HOURLY_SECS: u64 = 3_600;

pub fn validate_pet_realm(data: &GameData, errors: &mut Vec<DataValidationError>) {
    let cfg = &data.pet_realm;

    // 1. Registered PetRealm expansion map & region sets
    let realm_map = data.expansion_map(&cfg.map_id);
    match realm_map {
        None => errors.push(DataValidationError::new(
            TABLE,
            format!("Pet realm map_id {} is missing from maps.toml expansion_maps", cfg.map_id),
        )),
        Some(em) => {
            if em.category != MapCategory::PetRealm {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("Pet realm map {} must have category pet_realm", em.id),
                ));
            }
            if em.is_pvp {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("Pet realm map {} must be a safe non-PVP sanctuary", em.id),
                ));
            }
            if em.min_width < 48 || em.min_height < 36 {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!(
                        "Pet realm map {} dimensions {}x{} below minimum 48x36",
                        em.id, em.min_width, em.min_height
                    ),
                ));
            }
        }
    }

    if cfg.safe_region_kinds.is_empty() || cfg.encounter_region_kinds.is_empty() {
        errors.push(DataValidationError::new(
            TABLE,
            "safe_region_kinds and encounter_region_kinds must both be non-empty",
        ));
    }
    let safe_set: HashSet<&str> = cfg.safe_region_kinds.iter().map(String::as_str).collect();
    for kind in &cfg.encounter_region_kinds {
        if safe_set.contains(kind.as_str()) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Region kind {kind} cannot appear in both safe_region_kinds and encounter_region_kinds"),
            ));
        }
    }

    // Strict foreign-key validation into loot_tables.toml & XianItem ItemCatalog
    for (field, tid) in [
        ("hidden_loot_table_id", cfg.hidden_loot_table_id.as_str()),
        ("hourly_boss_loot_table_id", cfg.hourly_boss_loot_table_id.as_str()),
    ] {
        if tid.trim().is_empty() || data.loot_table(tid).is_none() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("{field} references unknown loot table {tid}"),
            ));
        }
    }
    match data.item_def(&cfg.lure_incense_item_id).map(|d| &d.domain_ref) {
        Some(ItemDomainRef::PetLureIncense { .. }) => {}
        _ => errors.push(DataValidationError::new(
            TABLE,
            format!(
                "lure_incense_item_id {} must reference a PetLureIncense ItemDef",
                cfg.lure_incense_item_id
            ),
        )),
    }
    if cfg.lure_incense_duration_secs == 0 {
        errors.push(DataValidationError::new(
            TABLE,
            "lure_incense_duration_secs must be > 0",
        ));
    }

    validate_hidden_encounter(data, errors);
    validate_hourly_spawn(data, realm_map.map(|m| (m.min_width, m.min_height)), errors);
    validate_capture_rules(data, errors);
}

fn validate_hidden_encounter(data: &GameData, errors: &mut Vec<DataValidationError>) {
    let h = &data.pet_realm.hidden_encounter;
    if h.grace_steps == 0 || h.pity_steps <= h.grace_steps {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "Invalid hidden_encounter step curve: grace_steps={} must be >= 1 and < pity_steps={}",
                h.grace_steps, h.pity_steps
            ),
        ));
    }
    if h.base_step_trigger_bps == 0 || u32::from(h.base_step_trigger_bps) > BPS_TOTAL {
        errors.push(DataValidationError::new(
            TABLE,
            "base_step_trigger_bps must be in 1..=10000",
        ));
    }
    if h.wild_pet_chance_bps == 0
        || u32::from(h.wild_pet_chance_bps) + u32::from(h.lure_bonus_bps) > BPS_TOTAL
    {
        errors.push(DataValidationError::new(
            TABLE,
            "wild_pet_chance_bps must be > 0 and wild_pet_chance_bps + lure_bonus_bps <= 10000",
        ));
    }
    if u32::from(h.double_wild_chance_bps) > BPS_TOTAL {
        errors.push(DataValidationError::new(
            TABLE,
            "double_wild_chance_bps must be <= 10000",
        ));
    }
    let max_pet_skills = data.pet_skills.max_skills_per_pet;
    if h.min_random_skills == 0
        || h.min_random_skills > h.max_random_skills
        || h.max_random_skills > max_pet_skills
    {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "Random skill bounds {}..={} invalid (must lie in 1..={})",
                h.min_random_skills, h.max_random_skills, max_pet_skills
            ),
        ));
    } else {
        let expected_len = h.max_random_skills - h.min_random_skills + 1;
        if h.skill_count_weights_bps.len() != expected_len {
            errors.push(DataValidationError::new(
                TABLE,
                format!(
                    "skill_count_weights_bps length {} must match range size {}",
                    h.skill_count_weights_bps.len(),
                    expected_len
                ),
            ));
        }
        let w_sum: u32 = h.skill_count_weights_bps.iter().map(|&w| u32::from(w)).sum();
        if w_sum != BPS_TOTAL {
            errors.push(DataValidationError::new(
                TABLE,
                format!("skill_count_weights_bps must sum to 10000 bps (got {w_sum})"),
            ));
        }
    }
    let tier_sum = u32::from(h.low_skill_weight_bps)
        + u32::from(h.high_skill_weight_bps)
        + u32::from(h.special_skill_weight_bps);
    if tier_sum != BPS_TOTAL || h.low_skill_weight_bps == 0 || h.high_skill_weight_bps == 0 {
        errors.push(DataValidationError::new(
            TABLE,
            format!("Random skill tier weights must be > 0 and sum to 10000 bps (got {tier_sum})"),
        ));
    }
    if h.full_yield_daily_encounters == 0
        || h.reduced_yield_daily_encounters <= h.full_yield_daily_encounters
        || h.floor_yield_bps > h.reduced_yield_bps
        || u32::from(h.reduced_yield_bps) > BPS_TOTAL
    {
        errors.push(DataValidationError::new(
            TABLE,
            "Invalid daily fatigue thresholds or yield basis points",
        ));
    }
}

fn validate_hourly_spawn(
    data: &GameData,
    map_dims: Option<(u16, u16)>,
    errors: &mut Vec<DataValidationError>,
) {
    let s = &data.pet_realm.hourly_spawn;
    if s.interval_secs != CANONICAL_HOURLY_SECS {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "hourly_spawn.interval_secs must be {} (1 hour), got {}",
                CANONICAL_HOURLY_SECS, s.interval_secs
            ),
        ));
    }
    if s.lifetime_secs == 0 || s.lifetime_secs > s.interval_secs {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "hourly_spawn.lifetime_secs ({}) must be in 1..={}",
                s.lifetime_secs, s.interval_secs
            ),
        ));
    }
    if s.spawns_per_wave == 0 {
        errors.push(DataValidationError::new(
            TABLE,
            "hourly_spawn.spawns_per_wave must be >= 1",
        ));
    }
    if s.min_grade < Grade::Bing {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "hourly_spawn.min_grade must be >= Grade::Bing (丙品及以上红线), got {:?}",
                s.min_grade
            ),
        ));
    }
    if !s.require_victory_for_capture {
        errors.push(DataValidationError::new(
            TABLE,
            "hourly_spawn.require_victory_for_capture must be true to prevent capture-and-retreat cheese",
        ));
    }
    let grade_sum = u32::from(s.grade_weight_bing_bps)
        + u32::from(s.grade_weight_yi_bps)
        + u32::from(s.grade_weight_jia_bps);
    if grade_sum != BPS_TOTAL
        || s.grade_weight_bing_bps == 0
        || s.grade_weight_yi_bps == 0
        || s.grade_weight_jia_bps == 0
    {
        errors.push(DataValidationError::new(
            TABLE,
            format!(
                "hourly_spawn Bing/Yi/Jia weights must each be > 0 and sum to 10000 bps (got {grade_sum})"
            ),
        ));
    }
    if s.guardian_formations.is_empty() {
        errors.push(DataValidationError::new(
            TABLE,
            "hourly_spawn.guardian_formations must contain at least 1 challenging NPC formation",
        ));
    }
    let mut seen_forms = HashSet::new();
    for fid in &s.guardian_formations {
        if fid.trim().is_empty() || !seen_forms.insert(fid.as_str()) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Invalid or duplicate guardian formation {fid}"),
            ));
        }
    }
    if s.spawn_anchors.is_empty() {
        errors.push(DataValidationError::new(
            TABLE,
            "hourly_spawn.spawn_anchors must contain at least 1 coordinate",
        ));
    }
    let mut seen_coords = HashSet::new();
    for anc in &s.spawn_anchors {
        if anc.label.trim().is_empty() {
            errors.push(DataValidationError::new(
                TABLE,
                "hourly_spawn anchor label must not be empty",
            ));
        }
        if !seen_coords.insert((anc.x, anc.y)) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Duplicate hourly_spawn anchor coordinate ({}, {})", anc.x, anc.y),
            ));
        }
        if let Some((mw, mh)) = map_dims {
            if anc.x >= mw || anc.y >= mh {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!(
                        "hourly_spawn anchor ({}, {}) out of map bounds {}x{}",
                        anc.x, anc.y, mw, mh
                    ),
                ));
            }
        }
    }
}

fn validate_capture_rules(data: &GameData, errors: &mut Vec<DataValidationError>) {
    let c = &data.pet_realm.capture_rules;
    if !(c.speed_factor.is_finite() && c.speed_factor > 0.0 && c.speed_factor <= 2.5) {
        errors.push(DataValidationError::new(
            TABLE,
            "capture_rules.speed_factor must be finite and in (0.0, 2.5]",
        ));
    }
    if c.min_rate_bps == 0
        || c.min_rate_bps >= c.max_rate_bps
        || u32::from(c.max_rate_bps) > BPS_TOTAL
    {
        errors.push(DataValidationError::new(
            TABLE,
            "capture_rules min_rate_bps / max_rate_bps bounds invalid",
        ));
    }
    if c.base_rate_full_hp_bps == 0
        || u32::from(c.base_rate_full_hp_bps) + u32::from(c.max_low_hp_bonus_bps) > BPS_TOTAL
    {
        errors.push(DataValidationError::new(
            TABLE,
            "capture_rules base_rate_full_hp_bps + max_low_hp_bonus_bps must be in 1..=10000",
        ));
    }
    if c.low_hp_floor_pct == 0 || c.low_hp_floor_pct >= 100 {
        errors.push(DataValidationError::new(
            TABLE,
            "capture_rules.low_hp_floor_pct must be in 1..=99",
        ));
    }
    let mods = [
        c.grade_mod_wu_bps,
        c.grade_mod_ding_bps,
        c.grade_mod_bing_bps,
        c.grade_mod_yi_bps,
        c.grade_mod_jia_bps,
    ];
    if !mods.windows(2).all(|w| w[0] > w[1]) {
        errors.push(DataValidationError::new(
            TABLE,
            format!("capture_rules grade modifiers must strictly decrease Wu -> Jia (got {mods:?})"),
        ));
    }
    if c.tools.is_empty() {
        errors.push(DataValidationError::new(
            TABLE,
            "capture_rules.tools must configure at least 1 capture tool",
        ));
    }
    let mut seen_tools = HashSet::new();
    for tool in &c.tools {
        if tool.item_def_id.trim().is_empty() || !seen_tools.insert(tool.item_def_id.as_str()) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Invalid or duplicate capture tool {}", tool.item_def_id),
            ));
        }
        if tool.bonus_bps == 0
            || u32::from(tool.bonus_bps) + u32::from(tool.bing_plus_bonus_bps) > BPS_TOTAL
        {
            errors.push(DataValidationError::new(
                TABLE,
                format!("Capture tool {} bonus_bps out of valid range", tool.item_def_id),
            ));
        }
        match data.item_def(&tool.item_def_id).map(|d| &d.domain_ref) {
            Some(ItemDomainRef::PetCaptureTool { bonus_bps, bing_plus_bonus_bps })
                if *bonus_bps == tool.bonus_bps && *bing_plus_bonus_bps == tool.bing_plus_bonus_bps => {}
            Some(ItemDomainRef::PetCaptureTool { .. }) => errors.push(DataValidationError::new(
                TABLE,
                format!("Capture tool {} bonus bps mismatches XianItem domain_ref", tool.item_def_id),
            )),
            _ => errors.push(DataValidationError::new(
                TABLE,
                format!("Capture tool {} must reference a PetCaptureTool ItemDef", tool.item_def_id),
            )),
        }
    }
}
