//! Startup redline invariant validator for `GameData`.
//!
//! Guarantees that illegal balance/economic configurations fail loudly at startup/CI.

use std::collections::HashSet;

use crate::schema::*;
use crate::GameData;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataValidationError {
    pub table: &'static str,
    pub message: String,
}

impl DataValidationError {
    pub(crate) fn new(table: &'static str, msg: impl Into<String>) -> Self {
        Self {
            table,
            message: msg.into(),
        }
    }
}

pub(crate) fn check_non_overlapping_grades(
    table: &'static str,
    label: &str,
    ranges: &GradeStatRanges,
    errors: &mut Vec<DataValidationError>,
) {
    let wu = ranges.wu_range();
    let pairs = [
        ("戊(Wu)", wu),
        ("丁(Ding)", ranges.ding),
        ("丙(Bing)", ranges.bing),
        ("乙(Yi)", ranges.yi),
        ("甲(Jia)", ranges.jia),
    ];
    for (g, r) in pairs {
        if r.min > r.max {
            errors.push(DataValidationError::new(
                table,
                format!("{label} grade {g} has min {} > max {}", r.min, r.max),
            ));
        }
    }
    if !(wu.max < ranges.ding.min
        && ranges.ding.max < ranges.bing.min
        && ranges.bing.max < ranges.yi.min
        && ranges.yi.max < ranges.jia.min)
    {
        errors.push(DataValidationError::new(
            table,
            format!(
                "{label} grade inversion detected: 戊={:?}, 丁={:?}, 丙={:?}, 乙={:?}, 甲={:?}",
                wu, ranges.ding, ranges.bing, ranges.yi, ranges.jia
            ),
        ));
    }
}

pub fn validate_game_data(data: &GameData) -> Result<(), Vec<DataValidationError>> {
    let mut errors = Vec::new();

    // ------------------------------------------------------------------------
    // 1. Maps: strictly 50% PVP, conquerable iff PVP
    // ------------------------------------------------------------------------
    let map_ids: HashSet<&str> = data.maps.maps.iter().map(|m| m.id.as_str()).collect();
    if map_ids.len() != data.maps.maps.len() {
        errors.push(DataValidationError::new("maps.toml", "Duplicate map IDs detected"));
    }
    let total_maps = data.maps.maps.len();
    let pvp_maps = data.maps.maps.iter().filter(|m| m.is_pvp).count();
    if total_maps == 0 || !total_maps.is_multiple_of(2) || pvp_maps * 2 != total_maps {
        errors.push(DataValidationError::new(
            "maps.toml",
            format!("PVP maps must be exactly 50% of total maps (got {pvp_maps}/{total_maps})"),
        ));
    }
    for m in &data.maps.maps {
        if m.conquerable && !m.is_pvp {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Safe map {} cannot be conquerable", m.id),
            ));
        }
        if m.is_main_city && m.is_pvp {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Main city {} must be non-PVP", m.id),
            ));
        }
    }
    let mut all_map_ids = map_ids.clone();
    let mut all_grid_ids: HashSet<&str> = data.maps.maps.iter().map(|m| m.map_grid_id.as_str()).collect();
    for em in &data.maps.expansion_maps {
        if !all_map_ids.insert(em.id.as_str()) {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Duplicate expansion map ID '{}'", em.id),
            ));
        }
        if em.map_grid_id.is_empty() || !all_grid_ids.insert(em.map_grid_id.as_str()) {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Invalid or duplicate expansion map_grid_id '{}'", em.map_grid_id),
            ));
        }
        if em.bgm_asset_id.is_empty() {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Expansion map '{}' missing bgm_asset_id", em.id),
            ));
        }
        if !map_ids.contains(em.parent_hub_id.as_str()) {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Expansion map '{}' references unknown parent_hub_id '{}'", em.id, em.parent_hub_id),
            ));
        }
        if em.min_width < 32 || em.min_height < 24 {
            errors.push(DataValidationError::new(
                "maps.toml",
                format!("Expansion map '{}' below launch minimum dimensions ({}x{})", em.id, em.min_width, em.min_height),
            ));
        }
    }

    // ------------------------------------------------------------------------
    // 2. Activities: all 7 distinct daily-capped modes with valid map bindings
    // ------------------------------------------------------------------------
    let activity_ids: HashSet<&str> = data.activities.activities.iter().map(|a| a.id.as_str()).collect();
    if data.activities.activities.len() < 7 {
        errors.push(DataValidationError::new(
            "activities.toml",
            format!("Expected >= 7 activities, got {}", data.activities.activities.len()),
        ));
    }
    for act in &data.activities.activities {
        if act.daily_limit == 0 {
            errors.push(DataValidationError::new(
                "activities.toml",
                format!("Activity {} must have daily_limit > 0", act.id),
            ));
        }
        if act.allowed_maps.is_empty() {
            errors.push(DataValidationError::new(
                "activities.toml",
                format!("Activity {} must bind at least one map", act.id),
            ));
        }
        for mid in &act.allowed_maps {
            match data.map(mid) {
                None => errors.push(DataValidationError::new(
                    "activities.toml",
                    format!("Activity {} references unknown map {}", act.id, mid),
                )),
                Some(m) if act.pvp_maps_only && !m.is_pvp => errors.push(DataValidationError::new(
                    "activities.toml",
                    format!("PVP-only activity {} references safe map {}", act.id, mid),
                )),
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------------
    // 3. Classes, 24 base-1 core skills + branching talent routes (fixed aptitude 100)
    // ------------------------------------------------------------------------
    if data.classes.character_base_aptitude != 100 {
        errors.push(DataValidationError::new(
            "classes.toml",
            format!(
                "character_base_aptitude must be 100, got {}",
                data.classes.character_base_aptitude
            ),
        ));
    }
    if data.classes.default_skill_rank != 1 {
        errors.push(DataValidationError::new(
            "classes.toml",
            format!(
                "default_skill_rank must be 1 (all core skills start at rank 1), got {}",
                data.classes.default_skill_rank
            ),
        ));
    }
    if data.classes.bonus_skill_points == 0 {
        errors.push(DataValidationError::new(
            "classes.toml",
            "bonus_skill_points must be > 0 for tactical route specialization",
        ));
    }
    if data.classes.classes.len() != 4 {
        errors.push(DataValidationError::new(
            "classes.toml",
            format!("Expected 4 classes, got {}", data.classes.classes.len()),
        ));
    }
    let mut total_core_skills = 0usize;
    let mut seen_skills = HashSet::new();
    let mut seen_skill_vfx = HashSet::new();
    let mut seen_talents = HashSet::new();
    for cls in &data.classes.classes {
        let core_count = cls
            .skills
            .iter()
            .filter(|s| s.required_talent.is_none())
            .count();
        if core_count != 6 {
            errors.push(DataValidationError::new(
                "classes.toml",
                format!(
                    "Class {:?} expected 6 base-1 core skills, got {core_count}",
                    cls.id
                ),
            ));
        }
        let class_talent_ids: HashSet<&str> = cls.talents.iter().map(|t| t.id.as_str()).collect();
        let class_skill_ids: HashSet<&str> = cls.skills.iter().map(|s| s.id.as_str()).collect();
        if cls.talents.len() < 4 {
            errors.push(DataValidationError::new(
                "classes.toml",
                format!(
                    "Class {:?} must define >= 4 specialization talents, got {}",
                    cls.id,
                    cls.talents.len()
                ),
            ));
        }
        let max_rank_sum: u32 = cls.talents.iter().map(|t| t.max_rank as u32).sum();
        if max_rank_sum <= data.classes.bonus_skill_points as u32 {
            errors.push(DataValidationError::new(
                "classes.toml",
                format!(
                    "Class {:?} talent max_rank sum ({max_rank_sum}) must exceed bonus_skill_points ({}) so choices are meaningful",
                    cls.id, data.classes.bonus_skill_points
                ),
            ));
        }
        for t in &cls.talents {
            if !seen_talents.insert(t.id.as_str()) {
                errors.push(DataValidationError::new(
                    "classes.toml",
                    format!("Duplicate talent id {}", t.id),
                ));
            }
            if t.max_rank == 0 {
                errors.push(DataValidationError::new(
                    "classes.toml",
                    format!("Talent {} must have max_rank >= 1", t.id),
                ));
            }
            for ex in &t.exclusive_with {
                if !class_talent_ids.contains(ex.as_str()) {
                    errors.push(DataValidationError::new(
                        "classes.toml",
                        format!("Talent {} references unknown exclusive talent {}", t.id, ex),
                    ));
                }
            }
            if let Some(unlock) = &t.unlocks_skill {
                if !class_skill_ids.contains(unlock.as_str()) {
                    errors.push(DataValidationError::new(
                        "classes.toml",
                        format!("Talent {} unlocks unknown skill {}", t.id, unlock),
                    ));
                }
            }
        }
        for s in &cls.skills {
            if s.required_talent.is_none() {
                total_core_skills += 1;
            } else if let Some(req) = &s.required_talent {
                if !class_talent_ids.contains(req.as_str()) {
                    errors.push(DataValidationError::new(
                        "classes.toml",
                        format!("Skill {} requires unknown talent {}", s.id, req),
                    ));
                }
            }
            if !seen_skills.insert(s.id.as_str()) {
                errors.push(DataValidationError::new(
                    "classes.toml",
                    format!("Duplicate skill id {}", s.id),
                ));
            }
            if s.mp_cost == 0 {
                errors.push(DataValidationError::new(
                    "classes.toml",
                    format!("Skill {} must have mp_cost > 0", s.id),
                ));
            }
            if s.vfx_asset_id.trim().is_empty() {
                errors.push(DataValidationError::new(
                    "classes.toml",
                    format!("Skill {} must specify a non-empty vfx_asset_id", s.id),
                ));
            } else if !seen_skill_vfx.insert(s.vfx_asset_id.as_str()) {
                errors.push(DataValidationError::new(
                    "classes.toml",
                    format!(
                        "Skill {} reuses duplicate vfx_asset_id '{}' (all 26 active skills must have unique VFX)",
                        s.id, s.vfx_asset_id
                    ),
                ));
            }
        }
    }
    if total_core_skills != 24 {
        errors.push(DataValidationError::new(
            "classes.toml",
            format!("Expected 24 total base-1 core active skills, got {total_core_skills}"),
        ));
    }

    // ------------------------------------------------------------------------
    // 4. Equipment: level-free, 6 slots, strictly fixed 戊 < 丁 < 丙 < 乙 < 甲 stats,
    //    craft+identify only, +10% burn renewal rules, and 36+ distinct 3D appearances
    // ------------------------------------------------------------------------
    crate::validate_equipment::validate_equipment_and_appearances(
        data,
        &map_ids,
        &activity_ids,
        &mut errors,
    );

    // ------------------------------------------------------------------------
    // 5. Gems, 6-level safe gate, 7-10 potential, S-grade Taixu Spirit Anchor Jade
    // ------------------------------------------------------------------------
    if data.gems.max_safe_level != 6 {
        errors.push(DataValidationError::new(
            "gems.toml",
            format!("max_safe_level must be 6, got {}", data.gems.max_safe_level),
        ));
    }
    if data.gems.max_potential_level <= data.gems.max_safe_level {
        errors.push(DataValidationError::new(
            "gems.toml",
            "max_potential_level must exceed max_safe_level",
        ));
    }
    let mut prev_bonus = 0.0f32;
    for lvl in (data.gems.max_safe_level + 1)..=data.gems.max_potential_level {
        match data
            .gems
            .potential_bonus_pct_by_level
            .iter()
            .find(|b| b.gem_level == lvl)
        {
            None => errors.push(DataValidationError::new(
                "gems.toml",
                format!("Missing potential bonus entry for gem level {lvl}"),
            )),
            Some(b) => {
                if b.extra_main_stat_pct <= prev_bonus {
                    errors.push(DataValidationError::new(
                        "gems.toml",
                        format!("Potential bonus at level {lvl} must strictly increase"),
                    ));
                }
                prev_bonus = b.extra_main_stat_pct;
            }
        }
    }
    if data.gems.spirit_anchor_jade.grade != Grade::Jia {
        errors.push(DataValidationError::new(
            "gems.toml",
            "Taixu Spirit Anchor Jade must be Grade::Jia (甲品)",
        ));
    }
    if data.gems.spirit_anchor_jade.max_extensions.is_some() {
        errors.push(DataValidationError::new(
            "gems.toml",
            "Taixu Spirit Anchor Jade must allow unlimited renewals (max_extensions = None)",
        ));
    }
    if data.gems.gems.len() != 6 {
        errors.push(DataValidationError::new(
            "gems.toml",
            format!("Expected 6 gem types, got {}", data.gems.gems.len()),
        ));
    }
    for gem in &data.gems.gems {
        if gem.source_maps.is_empty() && gem.source_activities.is_empty() {
            errors.push(DataValidationError::new(
                "gems.toml",
                format!("Gem {} must have at least one map or activity source", gem.id),
            ));
        }
        for mid in &gem.source_maps {
            if !map_ids.contains(mid.as_str()) {
                errors.push(DataValidationError::new(
                    "gems.toml",
                    format!("Gem {} references unknown map {mid}", gem.id),
                ));
            }
        }
        for aid in &gem.source_activities {
            if !activity_ids.contains(aid.as_str()) {
                errors.push(DataValidationError::new(
                    "gems.toml",
                    format!("Gem {} references unknown activity {aid}", gem.id),
                ));
            }
        }
    }

    // ------------------------------------------------------------------------
    // 6. Enlightenment
    // ------------------------------------------------------------------------
    if data.enlightenment.schools.len() != 4 {
        errors.push(DataValidationError::new(
            "enlightenment.toml",
            format!("Expected 4 enlightenment schools, got {}", data.enlightenment.schools.len()),
        ));
    }
    for s in &data.enlightenment.schools {
        check_non_overlapping_grades("enlightenment.toml", &s.id, &s.ranges, &mut errors);
        let pieces: Vec<u8> = s.resonances.iter().map(|r| r.pieces).collect();
        if pieces != vec![2, 4, 6] {
            errors.push(DataValidationError::new(
                "enlightenment.toml",
                format!("School {} resonances must be [2, 4, 6], got {:?}", s.id, pieces),
            ));
        }
    }

    // ------------------------------------------------------------------------
    // 7. Artifacts (24 classic tactics, max 10 slots, PVP -1 charge, PVE 0)
    // ------------------------------------------------------------------------
    if data.artifacts.max_equipped != 10 {
        errors.push(DataValidationError::new(
            "artifacts.toml",
            format!("max_equipped must be 10, got {}", data.artifacts.max_equipped),
        ));
    }
    if data.artifacts.pvp_charge_cost_per_cast != 1 || data.artifacts.pve_charge_cost_per_cast != 0 {
        errors.push(DataValidationError::new(
            "artifacts.toml",
            "Artifacts must cost 1 charge in PVP and 0 in PVE",
        ));
    }
    if data.artifacts.artifacts.len() != 24 {
        errors.push(DataValidationError::new(
            "artifacts.toml",
            format!("Expected 24 classic tactic artifacts, got {}", data.artifacts.artifacts.len()),
        ));
    }
    let mut seen_artifacts = HashSet::new();
    for art in &data.artifacts.artifacts {
        if !seen_artifacts.insert(art.id.as_str()) {
            errors.push(DataValidationError::new(
                "artifacts.toml",
                format!("Duplicate artifact id {}", art.id),
            ));
        }
        if art.min_grade > art.max_grade {
            errors.push(DataValidationError::new(
                "artifacts.toml",
                format!("Artifact {} has min_grade > max_grade", art.id),
            ));
        }
        if art.source_maps.is_empty() && art.source_activities.is_empty() {
            errors.push(DataValidationError::new(
                "artifacts.toml",
                format!("Artifact {} must bind a map or activity source", art.id),
            ));
        }
        for mid in &art.source_maps {
            if !map_ids.contains(mid.as_str()) {
                errors.push(DataValidationError::new(
                    "artifacts.toml",
                    format!("Artifact {} references unknown map {mid}", art.id),
                ));
            }
        }
        for aid in &art.source_activities {
            if !activity_ids.contains(aid.as_str()) {
                errors.push(DataValidationError::new(
                    "artifacts.toml",
                    format!("Artifact {} references unknown activity {aid}", art.id),
                ));
            }
        }
    }

    // ------------------------------------------------------------------------
    // 8. Pets: 5 archetypes, 5 battle summons, pure aptitude, STRICTLY < geared human
    // ------------------------------------------------------------------------
    // ------------------------------------------------------------------------
    // 8. Pets: >= 30 archetypes (32), 5 roles, 10 special carriers, rating_formula & <= 82% ceiling
    // ------------------------------------------------------------------------
    let (ref_human_hp, ref_human_offense, ref_human_defense) = compute_reference_geared_human(data);
    crate::validate_pets::validate_pets(
        data,
        ref_human_hp,
        ref_human_offense,
        ref_human_defense,
        &mut errors,
    );

    // ------------------------------------------------------------------------
    // 9. Medicines: 4 categories, 10/battle cap, exact [0, 0, 25, 50, 75, 100] decay
    // ------------------------------------------------------------------------
    if data.medicines.max_per_battle != 10 {
        errors.push(DataValidationError::new(
            "medicines.toml",
            format!("max_per_battle must be 10, got {}", data.medicines.max_per_battle),
        ));
    }
    if data.medicines.same_turn_free_uses != 2 {
        errors.push(DataValidationError::new(
            "medicines.toml",
            format!("same_turn_free_uses must be 2, got {}", data.medicines.same_turn_free_uses),
        ));
    }
    if data.medicines.same_turn_reduction_pct != vec![0, 0, 25, 50, 75, 100] {
        errors.push(DataValidationError::new(
            "medicines.toml",
            format!(
                "same_turn_reduction_pct must be [0, 0, 25, 50, 75, 100], got {:?}",
                data.medicines.same_turn_reduction_pct
            ),
        ));
    }
    for cat in [
        MedicineCategory::HealHp,
        MedicineCategory::RestoreMp,
        MedicineCategory::CleanseSeal,
        MedicineCategory::CleanseDebuff,
    ] {
        if !data.medicines.medicines.iter().any(|m| m.category == cat) {
            errors.push(DataValidationError::new(
                "medicines.toml",
                format!("Missing medicine category {:?}", cat),
            ));
        }
    }

    // ------------------------------------------------------------------------
    // 10. Economy & guild-war consumption cycle mathematical sanity checks
    // ------------------------------------------------------------------------
    let econ = &data.economy;
    if econ.market_tax_pct == 0 || econ.market_tax_pct > 15 {
        errors.push(DataValidationError::new(
            "economy_model.toml",
            format!("market_tax_pct must be in 1..=15, got {}", econ.market_tax_pct),
        ));
    }
    let expected_safe_cost = (data.equipment.slots.len() as u32)
        * (data.gems.synth_ratio as u32).pow((data.gems.max_safe_level - 1) as u32);
    if econ.gem_economy.target_safe_set_lv1_cost != expected_safe_cost {
        errors.push(DataValidationError::new(
            "economy_model.toml",
            format!(
                "target_safe_set_lv1_cost {} != calculated 6-slot Lv6 cost {}",
                econ.gem_economy.target_safe_set_lv1_cost, expected_safe_cost
            ),
        ));
    }
    if econ.gem_economy.expected_active_weekly_lv1_gems_min < expected_safe_cost {
        errors.push(DataValidationError::new(
            "economy_model.toml",
            "Active player weekly gem production must cover full safe Lv6 set",
        ));
    }
    if econ.spirit_anchor_jade_budget.target_max_per_active_guild_per_epoch <= 0.0
        || econ.spirit_anchor_jade_budget.target_max_per_active_guild_per_epoch > 1.5
    {
        errors.push(DataValidationError::new(
            "economy_model.toml",
            "Taixu Spirit Anchor Jade supply must stay strictly scarce (<= 1.5/guild/epoch)",
        ));
    }
    let sc = &econ.salvage_and_craft;
    let weight_sum = sc.craft_grade_weight_wu
        + sc.craft_grade_weight_ding
        + sc.craft_grade_weight_bing
        + sc.craft_grade_weight_yi
        + sc.craft_grade_weight_jia;
    if weight_sum != 100 {
        errors.push(DataValidationError::new(
            "economy_model.toml",
            format!("Craft grade weights must sum to 100, got {weight_sum}"),
        ));
    }

    // 10. Party & Free Formation bidirectional trade-off redlines + Master ItemCatalog integrity
    crate::validate_party::validate_party_formation(&data.party_formation, &mut errors);
    crate::validate_pet_skills::validate_pet_skills(data, &mut errors);
    crate::validate_items::validate_item_catalog(data, &all_map_ids, &activity_ids, &mut errors);
    crate::validate_loot::validate_loot_tables(data, &all_map_ids, &mut errors);
    crate::validate_pet_realm::validate_pet_realm(data, &mut errors);
    crate::validate_guide::validate_newbie_guide(data, &all_map_ids, &activity_ids, &mut errors);
    crate::validate_challenge_tiers::validate_challenge_tiers(data, &activity_ids, &mut errors);
    crate::validate_realms::validate_realm_atlas(data, &all_map_ids, &mut errors);
    crate::validate_npcs::validate_npcs_and_daily_guides(data, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Computes reference fully-built human baseline (Jia 6-slot equipment + Lv10 potential gems +
/// Jia 6-piece enlightenment & resonance) for summon pet ceiling assertions.
fn compute_reference_geared_human(data: &GameData) -> (f32, f32, f32) {
    let bc = &data.classes.base_stat_constants;
    let apt = data.classes.character_base_aptitude as f32;
    let base_hp = data
        .classes
        .classes
        .iter()
        .map(|c| bc.hp_per_aptitude * apt * c.stat_weights.hp)
        .fold(0.0f32, f32::max);
    let base_off = data
        .classes
        .classes
        .iter()
        .map(|c| {
            (bc.patk_per_aptitude * apt * c.stat_weights.patk)
                .max(bc.matk_per_aptitude * apt * c.stat_weights.matk)
        })
        .fold(0.0f32, f32::max);
    let base_def = data
        .classes
        .classes
        .iter()
        .map(|c| {
            (bc.pdef_per_aptitude * apt * c.stat_weights.pdef)
                .max(bc.mdef_per_aptitude * apt * c.stat_weights.mdef)
        })
        .fold(0.0f32, f32::max);

    let max_gem_lvl = data.gems.max_potential_level;
    let pot_bonus_pct = data
        .gems
        .potential_bonus_pct_by_level
        .iter()
        .find(|p| p.gem_level == max_gem_lvl)
        .map(|p| p.extra_main_stat_pct)
        .unwrap_or(0.0);
    let eq_mult = 1.0 + pot_bonus_pct / 100.0;

    let mut eq_hp = 0.0f32;
    let mut eq_patk = 0.0f32;
    let mut eq_matk = 0.0f32;
    let mut eq_pdef = 0.0f32;
    let mut eq_mdef = 0.0f32;
    for s in &data.equipment.slots {
        let p_val = s.primary_ranges.jia.max as f32 * eq_mult;
        let s_val = s.secondary_ranges.jia.max as f32 * eq_mult;
        for (stat, val) in [(s.primary_stat, p_val), (s.secondary_stat, s_val)] {
            match stat {
                StatKind::Hp => eq_hp += val,
                StatKind::Patk => eq_patk += val,
                StatKind::Matk => eq_matk += val,
                StatKind::Pdef => eq_pdef += val,
                StatKind::Mdef => eq_mdef += val,
                _ => {}
            }
        }
    }
    let eq_off = eq_patk.max(eq_matk);
    let eq_def = eq_pdef.max(eq_mdef);

    let gem_lvl = max_gem_lvl as f32;
    let gem_hp = data
        .gems
        .gems
        .iter()
        .find(|g| g.stat == StatKind::Hp)
        .map(|g| g.value_per_level as f32 * gem_lvl * g.allowed_slots.len() as f32)
        .unwrap_or(0.0);
    let gem_off = data
        .gems
        .gems
        .iter()
        .filter(|g| matches!(g.stat, StatKind::Patk | StatKind::Matk))
        .map(|g| g.value_per_level as f32 * gem_lvl * g.allowed_slots.len() as f32)
        .fold(0.0f32, f32::max);
    let gem_def = data
        .gems
        .gems
        .iter()
        .filter(|g| matches!(g.stat, StatKind::Pdef | StatKind::Mdef))
        .map(|g| g.value_per_level as f32 * gem_lvl * g.allowed_slots.len().min(2) as f32)
        .fold(0.0f32, f32::max);

    let slot_count = data.equipment.slots.len() as f32;
    let enl_bonus_for = |target_stat: StatKind| -> f32 {
        data.enlightenment
            .schools
            .iter()
            .map(|sch| {
                let piece_total = if sch.primary_stat == target_stat {
                    sch.ranges.jia.max as f32 * slot_count
                } else {
                    0.0
                };
                let res_total: f32 = sch
                    .resonances
                    .iter()
                    .filter(|r| r.stat == target_stat)
                    .map(|r| r.bonus_value as f32)
                    .sum();
                piece_total + res_total
            })
            .fold(0.0f32, f32::max)
    };
    let enl_hp = enl_bonus_for(StatKind::Hp);
    let enl_off = enl_bonus_for(StatKind::Patk).max(enl_bonus_for(StatKind::Matk));
    let enl_def = enl_bonus_for(StatKind::Pdef).max(enl_bonus_for(StatKind::Mdef));

    (
        base_hp + eq_hp + gem_hp + enl_hp,
        base_off + eq_off + gem_off + enl_off,
        base_def + eq_def + gem_def + enl_def,
    )
}
