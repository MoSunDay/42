//! 6-slot equipment domain model and C->S deterministic-grade random generator.

use game_data::{EquipSlot, GameData, GemKind, Grade, SalvageCraftConfig};
use serde::{Deserialize, Serialize};
use shared_proto::{AffixRoll, EnlightenmentView, EquipSnapshot, GameErrorCode};

use crate::error::CoreError;
use crate::rng::DeterministicRng;

/// Potential activation lifecycle for gems > level 6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PotentialState {
    Inactive,
    Active {
        activated_war_epoch: u32,
        extension_charges: u32,
    },
}

impl PotentialState {
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active { .. })
    }

    pub const fn extension_charges(self) -> u32 {
        match self {
            Self::Inactive => 0,
            Self::Active { extension_charges, .. } => extension_charges,
        }
    }
}

/// Authoritative equipment instance owned by a character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentInstance {
    pub item_id: u64,
    pub slot: EquipSlot,
    pub name: String,
    pub grade: Grade,
    pub primary_value: u32,
    pub secondary_value: u32,
    pub affixes: Vec<AffixRoll>,
    pub gem_kind: Option<GemKind>,
    pub gem_level: u8,
    pub potential_state: PotentialState,
    pub enlightenment: Option<EnlightenmentView>,
    pub tradable: bool,
    pub equipped: bool,
    pub destroyed_epoch: Option<u32>,
}

impl EquipmentInstance {
    /// Enforce core economic redline: only Grade A and Grade S items may be traded.
    pub fn assert_tradable(&self) -> Result<(), CoreError> {
        if self.destroyed_epoch.is_some() {
            return Err(CoreError::rejected(
                GameErrorCode::ItemNotFound,
                "装备已销毁，无法交易",
            ));
        }
        if !self.grade.is_tradable() || !self.tradable {
            return Err(CoreError::rejected(
                GameErrorCode::GradeBelowATradeForbidden,
                format!("评级 {:?} 低于 A 级，绑定不可交易", self.grade),
            ));
        }
        Ok(())
    }

    pub fn to_snapshot(&self) -> EquipSnapshot {
        let (potential_active, activated_war_epoch, extension_charges) = match self.potential_state
        {
            PotentialState::Inactive => (false, None, 0),
            PotentialState::Active {
                activated_war_epoch,
                extension_charges,
            } => (true, Some(activated_war_epoch), extension_charges),
        };
        EquipSnapshot {
            item_id: self.item_id,
            slot: self.slot,
            name: self.name.clone(),
            grade: self.grade,
            primary_value: self.primary_value,
            secondary_value: self.secondary_value,
            affixes: self.affixes.clone(),
            gem_kind: self.gem_kind,
            gem_level: self.gem_level,
            potential_active,
            activated_war_epoch,
            extension_charges,
            enlightenment: self.enlightenment.clone(),
            tradable: self.tradable,
            equipped: self.equipped,
        }
    }

    pub fn from_snapshot(s: &EquipSnapshot) -> Self {
        let potential_state = if s.potential_active {
            PotentialState::Active {
                activated_war_epoch: s.activated_war_epoch.unwrap_or(0),
                extension_charges: s.extension_charges,
            }
        } else {
            PotentialState::Inactive
        };
        Self {
            item_id: s.item_id,
            slot: s.slot,
            name: s.name.clone(),
            grade: s.grade,
            primary_value: s.primary_value,
            secondary_value: s.secondary_value,
            affixes: s.affixes.clone(),
            gem_kind: s.gem_kind,
            gem_level: s.gem_level,
            potential_state,
            enlightenment: s.enlightenment.clone(),
            tradable: s.grade.is_tradable() && s.tradable,
            equipped: s.equipped,
            destroyed_epoch: None,
        }
    }
}

/// Drop / crafting probability weights across `C / B / A / S`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradeWeights {
    pub c: u16,
    pub b: u16,
    pub a: u16,
    pub s: u16,
}

impl GradeWeights {
    pub const fn from_craft_config(cfg: &SalvageCraftConfig) -> Self {
        Self {
            c: cfg.craft_grade_weight_c,
            b: cfg.craft_grade_weight_b,
            a: cfg.craft_grade_weight_a,
            s: cfg.craft_grade_weight_s,
        }
    }

    pub fn roll(self, rng: &mut DeterministicRng) -> Grade {
        let total = (self.c as u32) + (self.b as u32) + (self.a as u32) + (self.s as u32);
        if total == 0 {
            return Grade::C;
        }
        let mut r = rng.gen_range_u32(0, total - 1);
        if r < self.c as u32 {
            return Grade::C;
        }
        r -= self.c as u32;
        if r < self.b as u32 {
            return Grade::B;
        }
        r -= self.b as u32;
        if r < self.a as u32 {
            return Grade::A;
        }
        Grade::S
    }
}

fn grade_title_prefix(grade: Grade) -> &'static str {
    match grade {
        Grade::C => "凡品·",
        Grade::B => "精品·",
        Grade::A => "灵品·",
        Grade::S => "仙品·",
    }
}

fn slot_flavor_name(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "青锋玄剑",
        EquipSlot::Helmet => "玄甲道冠",
        EquipSlot::Armor => "天璇法铠",
        EquipSlot::Necklace => "灵珠玄佩",
        EquipSlot::Belt => "流金云带",
        EquipSlot::Boots => "踏云灵靴",
    }
}

/// Generate a single equipment piece for the given slot and exact `C/B/A/S` grade.
/// Main/secondary values are guaranteed inside the grade's strict deterministic bounds;
/// sub-affixes are distinct and match the exact grade count (`C=1, B=2, A=3, S=4`).
pub fn generate_equipment(
    data: &GameData,
    item_id: u64,
    slot: EquipSlot,
    grade: Grade,
    rng: &mut DeterministicRng,
) -> Result<EquipmentInstance, CoreError> {
    let slot_spec = data
        .equipment
        .slots
        .iter()
        .find(|s| s.slot == slot)
        .ok_or(CoreError::UnknownEquipSlot(slot))?;

    let pr = slot_spec.primary_ranges.for_grade(grade);
    let sr = slot_spec.secondary_ranges.for_grade(grade);
    let primary_value = rng.gen_range_u32(pr.min, pr.max);
    let secondary_value = rng.gen_range_u32(sr.min, sr.max);

    let affix_count = data.equipment.grade_affix_counts.for_grade(grade) as usize;
    let pool = &data.equipment.affix_pool;
    let mut available_indices: Vec<usize> = (0..pool.len()).collect();
    let mut affixes = Vec::with_capacity(affix_count);

    for _ in 0..affix_count.min(available_indices.len()) {
        let pick_pos = rng.gen_index(available_indices.len());
        let pool_idx = available_indices.swap_remove(pick_pos);
        let afx = &pool[pool_idx];
        let ar = afx.ranges.for_grade(grade);
        affixes.push(AffixRoll {
            affix_id: afx.id.clone(),
            value: rng.gen_range_u32(ar.min, ar.max),
        });
    }

    Ok(EquipmentInstance {
        item_id,
        slot,
        name: format!("{}{}", grade_title_prefix(grade), slot_flavor_name(slot)),
        grade,
        primary_value,
        secondary_value,
        affixes,
        gem_kind: None,
        gem_level: 0,
        potential_state: PotentialState::Inactive,
        enlightenment: None,
        tradable: grade.is_tradable(),
        equipped: false,
        destroyed_epoch: None,
    })
}

/// Roll a grade using drop/crafting weights, then generate a matching equipment piece.
pub fn generate_equipment_weighted(
    data: &GameData,
    item_id: u64,
    slot: EquipSlot,
    weights: GradeWeights,
    rng: &mut DeterministicRng,
) -> Result<EquipmentInstance, CoreError> {
    let grade = weights.roll(rng);
    generate_equipment(data, item_id, slot, grade, rng)
}

/// Equip `target_item_id` within an inventory slice, unequipping any previous piece in the same slot.
pub fn equip_item(inventory: &mut [EquipmentInstance], target_item_id: u64) -> Result<EquipSlot, CoreError> {
    let target_slot = inventory
        .iter()
        .find(|e| e.item_id == target_item_id && e.destroyed_epoch.is_none())
        .map(|e| e.slot)
        .ok_or_else(|| CoreError::rejected(GameErrorCode::ItemNotFound, "未找到可穿戴的装备"))?;

    for item in inventory.iter_mut() {
        if item.slot == target_slot {
            item.equipped = item.item_id == target_item_id;
        }
    }
    Ok(target_slot)
}
