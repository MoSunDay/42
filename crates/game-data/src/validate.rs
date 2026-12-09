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
    fn new(table: &'static str, msg: impl Into<String>) -> Self {
        Self {
            table,
            message: msg.into(),
        }
    }
}

fn check_non_overlapping_grades(
    table: &'static str,
    label: &str,
    ranges: &GradeStatRanges,
    errors: &mut Vec<DataValidationError>,
) {
    let pairs = [
        ("C", ranges.c),
        ("B", ranges.b),
        ("A", ranges.a),
        ("S", ranges.s),
    ];
    for (g, r) in pairs {
        if r.min > r.max {
            errors.push(DataValidationError::new(
                table,
                format!("{label} grade {g} has min {} > max {}", r.min, r.max),
            ));
        }
    }
    if !(ranges.c.max < ranges.b.min && ranges.b.max < ranges.a.min && ranges.a.max < ranges.s.min) {
        errors.push(DataValidationError::new(
            table,
            format!(
                "{label} grade inversion detected: C={:?}, B={:?}, A={:?}, S={:?}",
                ranges.c, ranges.b, ranges.a, ranges.s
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
    if total_maps == 0 || total_maps % 2 != 0 || pvp_maps * 2 != total_maps {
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
        }
    }
    if total_core_skills != 24 {
        errors.push(DataValidationError::new(
            "classes.toml",
            format!("Expected 24 total base-1 core active skills, got {total_core_skills}"),
        ));
    }

    // ------------------------------------------------------------------------
    // 4. Equipment: 6 slots, strictly separated C < B < A < S ranges
    // ------------------------------------------------------------------------
    if data.equipment.slots.len() != 6 {
        errors.push(DataValidationError::new(
            "equipment.toml",
            format!("Expected 6 equipment slots, got {}", data.equipment.slots.len()),
        ));
    }
    let ac = data.equipment.grade_affix_counts;
    if !(ac.c < ac.b && ac.b < ac.a && ac.a < ac.s) {
        errors.push(DataValidationError::new(
            "equipment.toml",
            "grade_affix_counts must strictly increase C < B < A < S",
        ));
    }
    for slot in &data.equipment.slots {
        check_non_overlapping_grades(
            "equipment.toml",
            &format!("{:?}.primary", slot.slot),
            &slot.primary_ranges,
            &mut errors,
        );
        check_non_overlapping_grades(
            "equipment.toml",
            &format!("{:?}.secondary", slot.slot),
            &slot.secondary_ranges,
            &mut errors,
        );
    }
    for afx in &data.equipment.affix_pool {
        check_non_overlapping_grades(
            "equipment.toml",
            &format!("affix.{}", afx.id),
            &afx.ranges,
            &mut errors,
        );
    }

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
    if data.gems.spirit_anchor_jade.grade != Grade::S {
        errors.push(DataValidationError::new(
            "gems.toml",
            "Taixu Spirit Anchor Jade must be Grade::S",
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
    if data.pets.max_loadout_slots != 5 || data.pets.max_battle_summons != 5 {
        errors.push(DataValidationError::new(
            "pets.toml",
            "Pets must allow 5 loadout slots and 5 battle summons",
        ));
    }
    if data.pets.archetypes.len() != 5 {
        errors.push(DataValidationError::new(
            "pets.toml",
            format!("Expected 5 pet archetypes, got {}", data.pets.archetypes.len()),
        ));
    }

    // Compute reference 6-gem A-grade geared character benchmark (average across the 4 classes)
    let (ref_human_hp, ref_human_offense, ref_human_defense) = compute_reference_geared_human(data);
    let cap_ratio = data.pets.max_ratio_vs_geared_human;

    for pet in &data.pets.archetypes {
        check_non_overlapping_grades("pets.toml", &pet.id, &pet.aptitude_ranges, &mut errors);
        let s_apt = pet.aptitude_ranges.s.max as f32 / 100.0;
        let sc = &data.pets.stat_constants;
        let rm = &pet.role_multipliers;
        let max_hp = sc.hp_per_aptitude * 100.0 * s_apt * rm.hp;
        let max_off = (sc.patk_per_aptitude * 100.0 * s_apt * rm.patk)
            .max(sc.matk_per_aptitude * 100.0 * s_apt * rm.matk);
        let max_def = (sc.pdef_per_aptitude * 100.0 * s_apt * rm.pdef)
            .max(sc.mdef_per_aptitude * 100.0 * s_apt * rm.mdef);

        if max_hp > ref_human_hp * cap_ratio {
            errors.push(DataValidationError::new(
                "pets.toml",
                format!(
                    "Pet {} S-max HP ({max_hp:.0}) exceeds {:.0}% of geared human HP ({ref_human_hp:.0})",
                    pet.id,
                    cap_ratio * 100.0
                ),
            ));
        }
        if max_off > ref_human_offense * cap_ratio {
            errors.push(DataValidationError::new(
                "pets.toml",
                format!(
                    "Pet {} S-max offense ({max_off:.0}) exceeds {:.0}% of geared human offense ({ref_human_offense:.0})",
                    pet.id,
                    cap_ratio * 100.0
                ),
            ));
        }
        if max_def > ref_human_defense * cap_ratio {
            errors.push(DataValidationError::new(
                "pets.toml",
                format!(
                    "Pet {} S-max defense ({max_def:.0}) exceeds {:.0}% of geared human defense ({ref_human_defense:.0})",
                    pet.id,
                    cap_ratio * 100.0
                ),
            ));
        }
    }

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
    let weight_sum = sc.craft_grade_weight_c + sc.craft_grade_weight_b + sc.craft_grade_weight_a + sc.craft_grade_weight_s;
    if weight_sum != 100 {
        errors.push(DataValidationError::new(
            "economy_model.toml",
            format!("Craft grade weights must sum to 100, got {weight_sum}"),
        ));
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Computes reference A-grade + 6-level safe gem geared human baseline for pet ceiling assertions.
fn compute_reference_geared_human(data: &GameData) -> (f32, f32, f32) {
    let bc = &data.classes.base_stat_constants;
    let apt = data.classes.character_base_aptitude as f32;
    // Reference baseline from highest-HP class (Jishi), highest-offense class (Tianjian/Xuanlei), highest-def class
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

    // Add A-grade midpoints across relevant 6 slots + 6-level safe gem contribution
    let mut eq_hp = 0.0f32;
    let mut eq_off = 0.0f32;
    let mut eq_def = 0.0f32;
    for s in &data.equipment.slots {
        let p_mid = (s.primary_ranges.a.min + s.primary_ranges.a.max) as f32 * 0.5;
        let s_mid = (s.secondary_ranges.a.min + s.secondary_ranges.a.max) as f32 * 0.5;
        for (stat, val) in [(s.primary_stat, p_mid), (s.secondary_stat, s_mid)] {
            match stat {
                StatKind::Hp => eq_hp += val,
                StatKind::Patk | StatKind::Matk => eq_off = eq_off.max(val) + val * 0.25,
                StatKind::Pdef | StatKind::Mdef => eq_def += val * 0.5,
                _ => {}
            }
        }
    }
    let safe_lvl = data.gems.max_safe_level as f32;
    let gem_hp = data
        .gems
        .gems
        .iter()
        .find(|g| g.stat == StatKind::Hp)
        .map(|g| g.value_per_level as f32 * safe_lvl * 2.0)
        .unwrap_or(0.0);
    let gem_off = data
        .gems
        .gems
        .iter()
        .find(|g| g.stat == StatKind::Patk)
        .map(|g| g.value_per_level as f32 * safe_lvl * 2.0)
        .unwrap_or(0.0);
    let gem_def = data
        .gems
        .gems
        .iter()
        .find(|g| g.stat == StatKind::Pdef)
        .map(|g| g.value_per_level as f32 * safe_lvl * 2.0)
        .unwrap_or(0.0);

    (base_hp + eq_hp + gem_hp, base_off + eq_off + gem_off, base_def + eq_def + gem_def)
}
