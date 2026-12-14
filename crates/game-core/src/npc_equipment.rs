//! Pure-functional randomized 6-slot equipment & paper-doll appearance generator for battle NPCs.

use game_data::{EquipSlot, GameData, Grade};
use shared_proto::{CombatStats, EquippedAppearanceEntry};

use crate::rng::DeterministicRng;
use crate::stats::add_stat;

/// Canonical 6-slot paper-doll ordering matching `extract_equipped_appearances`.
pub const NPC_EQUIP_SLOTS: [EquipSlot; 6] = [
    EquipSlot::Armor,
    EquipSlot::Helmet,
    EquipSlot::Weapon,
    EquipSlot::Belt,
    EquipSlot::Boots,
    EquipSlot::Necklace,
];

/// Generated randomized 6-slot outfit & scaled combat stat bonus for a humanoid battle NPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcRandomLoadout {
    pub appearances: Vec<EquippedAppearanceEntry>,
    pub stat_bonus: CombatStats,
}

/// Generate a deterministic-per-seed randomized 6-slot equipment set (appearance + grade + burn)
/// and its scaled combat stat contribution for any battle NPC.
pub fn generate_npc_random_equipment(
    data: &GameData,
    seed: u64,
    tier_pool: &[Grade],
    burn_chance_pct: u8,
    stat_scale: f32,
) -> NpcRandomLoadout {
    let mut rng = DeterministicRng::new(seed ^ 0xA511_E9B3_5C72_4D1F);
    let fallback_tiers = [Grade::Ding, Grade::Bing];
    let pool = if tier_pool.is_empty() {
        &fallback_tiers[..]
    } else {
        tier_pool
    };
    let burn_pct = burn_chance_pct.min(100);
    let burn_mult = 1.0 + data.equipment.burn_rules.burn_stat_bonus_pct / 100.0;
    let clamped_scale = stat_scale.max(0.0);

    let mut appearances = Vec::with_capacity(NPC_EQUIP_SLOTS.len());
    let mut stat_bonus = CombatStats::default();

    for slot in NPC_EQUIP_SLOTS {
        let candidates: Vec<&str> = data
            .equipment_appearances
            .appearances
            .iter()
            .filter(|a| a.slot == slot)
            .map(|a| a.id.as_str())
            .collect();
        if candidates.is_empty() {
            continue;
        }
        let app_idx = (rng.next_u64() as usize) % candidates.len();
        let grade = pool[(rng.next_u64() as usize) % pool.len()];
        let burn_active = burn_pct > 0 && ((rng.next_u64() % 100) as u8) < burn_pct;

        appearances.push(EquippedAppearanceEntry {
            slot,
            appearance_id: candidates[app_idx].to_string(),
            grade,
            burn_active,
        });

        if clamped_scale > 0.0 {
            if let Some(spec) = data.equipment.slots.iter().find(|s| s.slot == slot) {
                let p_range = spec.primary_ranges.for_grade(grade);
                let s_range = spec.secondary_ranges.for_grade(grade);
                let mult = clamped_scale * if burn_active { burn_mult } else { 1.0 };
                let p_val = ((p_range.min as f32) * mult).round() as u32;
                let s_val = ((s_range.min as f32) * mult).round() as u32;
                add_stat(&mut stat_bonus, spec.primary_stat, p_val);
                add_stat(&mut stat_bonus, spec.secondary_stat, s_val);
            }
        }
    }

    NpcRandomLoadout {
        appearances,
        stat_bonus,
    }
}

/// Pure immutable addition of NPC equipment bonuses onto a base `CombatStats` struct.
pub fn apply_npc_equipment_bonus(mut base: CombatStats, bonus: &CombatStats) -> CombatStats {
    base.hp = base.hp.saturating_add(bonus.hp);
    base.mp = base.mp.saturating_add(bonus.mp);
    base.patk = base.patk.saturating_add(bonus.patk);
    base.pdef = base.pdef.saturating_add(bonus.pdef);
    base.matk = base.matk.saturating_add(bonus.matk);
    base.mdef = base.mdef.saturating_add(bonus.mdef);
    base.spd = base.spd.saturating_add(bonus.spd);
    base.crit_pct = base.crit_pct.saturating_add(bonus.crit_pct);
    base.seal_hit_pct = base.seal_hit_pct.saturating_add(bonus.seal_hit_pct);
    base.seal_resist_pct = base.seal_resist_pct.saturating_add(bonus.seal_resist_pct);
    base.heal_pct = base.heal_pct.saturating_add(bonus.heal_pct);
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_full_six_slot_random_loadouts_across_seeds() {
        let data = GameData::load_embedded().expect("embedded game data");
        let a = generate_npc_random_equipment(
            &data,
            101,
            &[Grade::Wu, Grade::Ding, Grade::Bing],
            20,
            0.25,
        );
        let b = generate_npc_random_equipment(
            &data,
            909,
            &[Grade::Wu, Grade::Ding, Grade::Bing],
            20,
            0.25,
        );
        assert_eq!(a.appearances.len(), 6);
        assert_eq!(b.appearances.len(), 6);
        assert_ne!(
            a.appearances, b.appearances,
            "distinct seeds should roll varied NPC outfits"
        );
        assert!(a.stat_bonus.hp > 0);
        assert!(a.stat_bonus.patk > 0);
        assert!(a.stat_bonus.pdef > 0);
        for entry in &a.appearances {
            assert!(
                data.equipment_appearances
                    .appearances
                    .iter()
                    .any(|s| s.id == entry.appearance_id && s.slot == entry.slot),
                "unknown appearance {}",
                entry.appearance_id
            );
        }
    }
}
