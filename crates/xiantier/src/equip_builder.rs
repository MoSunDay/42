//! Pure-functional 6-slot real equipment, gem, potential, burn, enlightenment, and paper-doll
//! appearance synthesizer for tiered dialogue-challenge NPC combatants (`1★ 戊-` .. `7★ 甲+`).
//!
//! Produces canonical `EquipSnapshot` records 100% isomorphic to player gear so downstream
//! `game-core::compute_character_stats` computes exact combat stats with zero black-box fudging.

use game_data::{ChallengeStar, ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use shared_proto::{EnlightenmentView, EquipSnapshot, EquippedAppearanceEntry, ItemContainer};

use crate::error::TierError;
use crate::ports::NpcGearBlueprint;
use crate::rng::{derive_seed, roll_index};
use crate::tier_profile::resolve_tier_spec;
use crate::BPS_SCALE;

/// Canonical 6-slot paper-doll ordering matching `shared_proto::extract_equipped_appearances`.
pub const CANONICAL_EQUIP_SLOTS: [EquipSlot; 6] = [
    EquipSlot::Armor,
    EquipSlot::Helmet,
    EquipSlot::Weapon,
    EquipSlot::Belt,
    EquipSlot::Boots,
    EquipSlot::Necklace,
];

/// Canonical enlightenment slot activation priority (offensive/speed slots first for 2/4-piece sets).
const ENLIGHTEN_SLOT_PRIORITY: [EquipSlot; 6] = [
    EquipSlot::Weapon,
    EquipSlot::Boots,
    EquipSlot::Belt,
    EquipSlot::Necklace,
    EquipSlot::Armor,
    EquipSlot::Helmet,
];

/// Pure class-to-school mapping choosing each sect's signature enlightenment school.
pub const fn class_enlightenment_school(class_id: ClassId) -> EnlightenmentSchool {
    match class_id {
        ClassId::Tianjian => EnlightenmentSchool::Yanyang,
        ClassId::Xuanlei => EnlightenmentSchool::Youming,
        ClassId::Lingxu => EnlightenmentSchool::Jifeng,
        ClassId::Jishi => EnlightenmentSchool::Qinglian,
    }
}

/// Pure class-and-slot gem selection guaranteed to satisfy `gems.toml` `allowed_slots`.
pub const fn class_slot_gem(class_id: ClassId, slot: EquipSlot) -> GemKind {
    match (class_id, slot) {
        (ClassId::Tianjian, EquipSlot::Weapon) => GemKind::Chiyang,
        (ClassId::Tianjian, EquipSlot::Helmet) => GemKind::Chiyang,
        (ClassId::Tianjian, EquipSlot::Armor) => GemKind::Xuantie,
        (ClassId::Tianjian, EquipSlot::Necklace) => GemKind::Biyu,
        (ClassId::Tianjian, EquipSlot::Belt) => GemKind::Changsheng,
        (ClassId::Tianjian, EquipSlot::Boots) => GemKind::Liufeng,

        (ClassId::Xuanlei, EquipSlot::Weapon) => GemKind::Xuanling,
        (ClassId::Xuanlei, EquipSlot::Helmet) => GemKind::Xuantie,
        (ClassId::Xuanlei, EquipSlot::Armor) => GemKind::Xuantie,
        (ClassId::Xuanlei, EquipSlot::Necklace) => GemKind::Xuanling,
        (ClassId::Xuanlei, EquipSlot::Belt) => GemKind::Changsheng,
        (ClassId::Xuanlei, EquipSlot::Boots) => GemKind::Liufeng,

        (ClassId::Lingxu, EquipSlot::Weapon) => GemKind::Xuanling,
        (ClassId::Lingxu, EquipSlot::Helmet) => GemKind::Changsheng,
        (ClassId::Lingxu, EquipSlot::Armor) => GemKind::Xuantie,
        (ClassId::Lingxu, EquipSlot::Necklace) => GemKind::Biyu,
        (ClassId::Lingxu, EquipSlot::Belt) => GemKind::Liufeng,
        (ClassId::Lingxu, EquipSlot::Boots) => GemKind::Liufeng,

        (ClassId::Jishi, EquipSlot::Weapon) => GemKind::Xuanling,
        (ClassId::Jishi, EquipSlot::Helmet) => GemKind::Changsheng,
        (ClassId::Jishi, EquipSlot::Armor) => GemKind::Xuantie,
        (ClassId::Jishi, EquipSlot::Necklace) => GemKind::Biyu,
        (ClassId::Jishi, EquipSlot::Belt) => GemKind::Changsheng,
        (ClassId::Jishi, EquipSlot::Boots) => GemKind::Liufeng,
    }
}

/// Synthesize a complete 6-slot `NpcGearBlueprint` strictly aligned with `star`.
pub fn build_tiered_equipment(
    data: &GameData,
    class_id: ClassId,
    star: ChallengeStar,
    seed: u64,
) -> Result<NpcGearBlueprint, TierError> {
    build_tiered_equipment_with_stage_offset(data, class_id, star, BPS_SCALE, seed)
}

/// Synthesize a complete 6-slot `NpcGearBlueprint` with an optional multi-stage stat offset
/// (`stage_offset_bps`, `10_000 = 1.00x`) for multi-stage dungeons like Five Peaks.
pub fn build_tiered_equipment_with_stage_offset(
    data: &GameData,
    class_id: ClassId,
    star: ChallengeStar,
    stage_offset_bps: u32,
    seed: u64,
) -> Result<NpcGearBlueprint, TierError> {
    let spec = resolve_tier_spec(data, star)?;
    let grade = spec.equip_grade;
    let clamped_offset = stage_offset_bps.clamp(7_500, 12_500);
    let combined_equip_scale_bps = scale_bps_pair(spec.equip_scale_bps, clamped_offset);
    let combined_base_scale_bps = scale_bps_pair(spec.base_stat_scale_bps, clamped_offset);

    let school = class_enlightenment_school(class_id);
    let enlighten_value = resolve_enlightenment_value(data, school, grade, spec.enlightenment_max_roll);
    let active_enlighten_slots = spec.enlightenment_pieces.min(6) as usize;

    let mut rng_state = derive_seed(seed, 0xE01B_71E2 ^ (star.as_u8() as u64));
    let mut equipped_items = Vec::with_capacity(6);
    let mut appearances = Vec::with_capacity(6);

    for (idx, &slot) in CANONICAL_EQUIP_SLOTS.iter().enumerate() {
        let Some(slot_spec) = data.equip_slot_spec(slot) else {
            continue;
        };

        let p_base = slot_spec.primary_ranges.for_grade(grade).min;
        let s_base = slot_spec.secondary_ranges.for_grade(grade).min;
        let primary_value = apply_bps_round(p_base, combined_equip_scale_bps);
        let secondary_value = apply_bps_round(s_base, combined_equip_scale_bps);

        let (next_state, appearance_id) = pick_slot_appearance(data, slot, rng_state);
        rng_state = next_state;

        let (gem_kind, gem_level) = if spec.gem_level == 0 {
            (None, 0)
        } else {
            (Some(class_slot_gem(class_id, slot)), spec.gem_level)
        };

        let slot_gets_enlighten = ENLIGHTEN_SLOT_PRIORITY
            .iter()
            .take(active_enlighten_slots)
            .any(|&prio| prio == slot);
        let enlightenment = if slot_gets_enlighten && enlighten_value > 0 {
            Some(EnlightenmentView {
                school,
                grade,
                value: enlighten_value,
            })
        } else {
            None
        };

        let synthetic_id = 900_000_000u64
            .saturating_add((star.as_u8() as u64) * 100_000)
            .saturating_add((idx as u64) + 1);

        appearances.push(EquippedAppearanceEntry {
            slot,
            appearance_id: appearance_id.clone(),
            grade,
            burn_active: spec.equip_burn_active,
        });

        equipped_items.push(EquipSnapshot {
            item_id: synthetic_id,
            item_def_id: slot_item_def_id(slot),
            slot,
            name: format!("{}{}", grade.zh_title(), slot_spec.name),
            grade,
            appearance_id,
            identified: true,
            primary_value,
            secondary_value,
            affixes: Vec::new(),
            gem_kind,
            gem_level,
            potential_active: spec.potential_active,
            activated_war_epoch: if spec.potential_active { Some(1) } else { None },
            extension_charges: 0,
            burn_active: spec.equip_burn_active,
            burn_war_epoch: if spec.equip_burn_active { Some(1) } else { None },
            burn_renewal_charges: 0,
            burn_withered_epoch: None,
            enlightenment,
            tradable: false,
            equipped: true,
            container: ItemContainer::Equipped,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        });
    }

    Ok(NpcGearBlueprint {
        class_id,
        star,
        equip_grade: grade,
        base_stat_scale_bps: combined_base_scale_bps,
        gem_level: spec.gem_level,
        potential_active: spec.potential_active,
        burn_active: spec.equip_burn_active,
        enlightenment_school: if active_enlighten_slots > 0 { Some(school) } else { None },
        enlightenment_pieces: spec.enlightenment_pieces.min(6),
        equipped_items,
        appearances,
    })
}

fn pick_slot_appearance(data: &GameData, slot: EquipSlot, rng_state: u64) -> (u64, String) {
    let candidates: Vec<&str> = data
        .equipment_appearances
        .appearances
        .iter()
        .filter(|a| a.slot == slot)
        .map(|a| a.id.as_str())
        .collect();
    if candidates.is_empty() {
        return (rng_state, String::new());
    }
    let (next, idx) = roll_index(rng_state, candidates.len());
    (next, candidates[idx].to_string())
}

fn resolve_enlightenment_value(
    data: &GameData,
    school: EnlightenmentSchool,
    grade: Grade,
    use_max: bool,
) -> u32 {
    let Some(spec) = data.enlightenment.schools.iter().find(|s| s.school == school) else {
        return 0;
    };
    let range = spec.ranges.for_grade(grade);
    if use_max {
        range.max
    } else {
        (range.min.saturating_add(range.max)) / 2
    }
}

const fn slot_item_def_id(slot: EquipSlot) -> String {
    let _ = slot;
    String::new()
}

const fn apply_bps_round(value: u32, bps: u32) -> u32 {
    (((value as u64) * (bps as u64) + (BPS_SCALE as u64 / 2)) / (BPS_SCALE as u64)) as u32
}

const fn scale_bps_pair(a: u32, b: u32) -> u32 {
    (((a as u64) * (b as u64) + (BPS_SCALE as u64 / 2)) / (BPS_SCALE as u64)) as u32
}
