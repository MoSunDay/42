//! Startup redline validators for level-free fixed-tier equipment stats, crafting materials,
//! `+10%` burn/wither renewal rules, and the 36+ 3D equipment appearance catalog.

use std::collections::{HashMap, HashSet};

use crate::schema::{EquipSlot, Grade, GradeStatRanges};
use crate::validate::{check_non_overlapping_grades, DataValidationError};
use crate::GameData;

fn check_strictly_fixed_five_tiers(
    label: &str,
    ranges: &GradeStatRanges,
    errors: &mut Vec<DataValidationError>,
) {
    check_non_overlapping_grades("equipment.toml", label, ranges, errors);
    for grade in Grade::all() {
        let r = ranges.for_grade(grade);
        if r.min != r.max {
            errors.push(DataValidationError::new(
                "equipment.toml",
                format!(
                    "{label} grade {} must have strictly fixed base stat (min == max), got {}..={}",
                    grade.zh_title(),
                    r.min,
                    r.max
                ),
            ));
        }
    }
}

pub(crate) fn validate_equipment_and_appearances(
    data: &GameData,
    map_ids: &HashSet<&str>,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let eq = &data.equipment;

    if !eq.no_equip_level {
        errors.push(DataValidationError::new(
            "equipment.toml",
            "Equipment must be strictly level-free (no_equip_level = true)",
        ));
    }

    if eq.slots.len() != 6 {
        errors.push(DataValidationError::new(
            "equipment.toml",
            format!("Expected 6 equipment slots, got {}", eq.slots.len()),
        ));
    }

    // Identical (slot, grade) must have 100% identical base stats -> zero random sub-affix drift!
    let ac = eq.grade_affix_counts;
    if ac.wu != 0 || ac.ding != 0 || ac.bing != 0 || ac.yi != 0 || ac.jia != 0 {
        errors.push(DataValidationError::new(
            "equipment.toml",
            "grade_affix_counts must all be 0 so identical (slot, grade) equipment has 100% fixed stats",
        ));
    }

    for slot in &eq.slots {
        check_strictly_fixed_five_tiers(
            &format!("{:?}.primary", slot.slot),
            &slot.primary_ranges,
            errors,
        );
        check_strictly_fixed_five_tiers(
            &format!("{:?}.secondary", slot.slot),
            &slot.secondary_ranges,
            errors,
        );
    }

    for afx in &eq.affix_pool {
        check_non_overlapping_grades(
            "equipment.toml",
            &format!("affix.{}", afx.id),
            &afx.ranges,
            errors,
        );
    }

    // Burn (+10% stat boost, withers after World Guild War, renewed only by elixir)
    let burn = &eq.burn_rules;
    if (burn.burn_stat_bonus_pct - 10.0).abs() > 0.001 {
        errors.push(DataValidationError::new(
            "equipment.toml",
            format!(
                "burn_stat_bonus_pct must be exactly 10.0%, got {}",
                burn.burn_stat_bonus_pct
            ),
        ));
    }
    if !burn.withers_after_world_guild_war {
        errors.push(DataValidationError::new(
            "equipment.toml",
            "withers_after_world_guild_war must be true",
        ));
    }
    if burn.renewal_elixir_source_maps.is_empty() && burn.renewal_elixir_source_activities.is_empty()
    {
        errors.push(DataValidationError::new(
            "equipment.toml",
            "renewal elixir must specify at least one map or challenge activity source",
        ));
    }
    for mid in &burn.renewal_elixir_source_maps {
        if !map_ids.contains(mid.as_str()) {
            errors.push(DataValidationError::new(
                "equipment.toml",
                format!("burn renewal elixir references unknown map '{mid}'"),
            ));
        }
    }
    for aid in &burn.renewal_elixir_source_activities {
        if !activity_ids.contains(aid.as_str()) {
            errors.push(DataValidationError::new(
                "equipment.toml",
                format!("burn renewal elixir references unknown activity '{aid}'"),
            ));
        }
    }

    // Craft-and-identify-only rule & crafting materials sourced from specific maps / challenges
    if !eq.craft_rules.craft_and_identify_only {
        errors.push(DataValidationError::new(
            "equipment.toml",
            "craft_and_identify_only must be true (all equipment comes strictly from craft -> identify)",
        ));
    }
    let mut mat_ids = HashSet::new();
    if eq.crafting_materials.len() < 8 {
        errors.push(DataValidationError::new(
            "equipment.toml",
            format!(
                "Expected >= 8 regional/challenge crafting materials, got {}",
                eq.crafting_materials.len()
            ),
        ));
    }
    for mat in &eq.crafting_materials {
        if !mat_ids.insert(mat.id.as_str()) {
            errors.push(DataValidationError::new(
                "equipment.toml",
                format!("Duplicate crafting material id '{}'", mat.id),
            ));
        }
        if mat.source_maps.is_empty() && mat.source_activities.is_empty() {
            errors.push(DataValidationError::new(
                "equipment.toml",
                format!(
                    "Crafting material '{}' must come from specific maps or challenges",
                    mat.id
                ),
            ));
        }
        for mid in &mat.source_maps {
            if !map_ids.contains(mid.as_str()) {
                errors.push(DataValidationError::new(
                    "equipment.toml",
                    format!("Crafting material '{}' references unknown map '{mid}'", mat.id),
                ));
            }
        }
        for aid in &mat.source_activities {
            if !activity_ids.contains(aid.as_str()) {
                errors.push(DataValidationError::new(
                    "equipment.toml",
                    format!(
                        "Crafting material '{}' references unknown activity '{aid}'",
                        mat.id
                    ),
                ));
            }
        }
    }

    // 3D equipment appearances: canonical 4-weapon-type lock (剑/枪/珠/折扇) + complete 6-slot sets
    let mut app_ids = HashSet::new();
    let mut app_names = HashSet::new();
    let mut per_slot: HashMap<EquipSlot, usize> = HashMap::new();
    let mut per_set_slots: HashMap<&str, HashSet<EquipSlot>> = HashMap::new();
    let mut weapon_type_counts: HashMap<crate::WeaponType, usize> = HashMap::new();

    for app in &data.equipment_appearances.appearances {
        if !app_ids.insert(app.id.as_str()) {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!("Duplicate appearance id '{}'", app.id),
            ));
        }
        if app.name.trim().is_empty() || !app_names.insert(app.name.as_str()) {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!("Blank or duplicate appearance name '{}' on '{}'", app.name, app.id),
            ));
        }
        if app.style_tag.trim().is_empty() {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!("Appearance '{}' must declare non-empty style_tag", app.id),
            ));
        }
        if app.slot == EquipSlot::Weapon {
            match app.weapon_type {
                Some(wt) => {
                    if !wt.matches_preset(&app.visual_preset) {
                        errors.push(DataValidationError::new(
                            "equipment_appearances.toml",
                            format!(
                                "Weapon '{}' has weapon_type {:?} ('{}') incompatible with visual_preset '{}'",
                                app.id, wt, wt.as_str(), app.visual_preset
                            ),
                        ));
                    }
                    *weapon_type_counts.entry(wt).or_insert(0) += 1;
                }
                None => {
                    errors.push(DataValidationError::new(
                        "equipment_appearances.toml",
                        format!(
                            "Weapon '{}' must specify canonical weapon_type (sword/spear/orb/fan)",
                            app.id
                        ),
                    ));
                }
            }
        } else if app.weapon_type.is_some() {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!(
                    "Non-weapon appearance '{}' (slot {:?}) must not specify weapon_type",
                    app.id, app.slot
                ),
            ));
        }
        if app.required_materials.is_empty() {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!("Appearance '{}' must require crafting materials", app.id),
            ));
        }
        for req in &app.required_materials {
            if req.count == 0 || !mat_ids.contains(req.material_id.as_str()) {
                errors.push(DataValidationError::new(
                    "equipment_appearances.toml",
                    format!(
                        "Appearance '{}' references invalid material '{}' x{}",
                        app.id, req.material_id, req.count
                    ),
                ));
            }
        }
        *per_slot.entry(app.slot).or_insert(0) += 1;
        per_set_slots.entry(app.style_tag.as_str()).or_default().insert(app.slot);
    }

    for slot in EquipSlot::all() {
        let count = per_slot.get(&slot).copied().unwrap_or(0);
        if count < 50 {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!(
                    "Slot {:?} must have >= 50 distinct equipment appearances, got {count}",
                    slot
                ),
            ));
        }
    }
    for (style_tag, slots) in &per_set_slots {
        if slots.len() != 6 {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!(
                    "Equipment set '{}' must cover all 6 slots, got {} slots",
                    style_tag,
                    slots.len()
                ),
            ));
        }
    }
    for wt in crate::WeaponType::all() {
        let cnt = weapon_type_counts.get(&wt).copied().unwrap_or(0);
        if cnt == 0 {
            errors.push(DataValidationError::new(
                "equipment_appearances.toml",
                format!(
                    "Canonical WeaponType {:?} ({}) must have at least 1 weapon appearance",
                    wt,
                    wt.zh_name()
                ),
            ));
        }
    }
}
