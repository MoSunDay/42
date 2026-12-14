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
    pub appearance_id: String,
    pub identified: bool,
    pub primary_value: u32,
    pub secondary_value: u32,
    pub affixes: Vec<AffixRoll>,
    pub gem_kind: Option<GemKind>,
    pub gem_level: u8,
    pub potential_state: PotentialState,
    pub burn_active: bool,
    pub burn_war_epoch: Option<u32>,
    pub burn_renewal_charges: u32,
    pub burn_withered_epoch: Option<u32>,
    pub enlightenment: Option<EnlightenmentView>,
    pub tradable: bool,
    pub equipped: bool,
    pub destroyed_epoch: Option<u32>,
    pub guaranteed_min_grade: Option<Grade>,
}

impl EquipmentInstance {
    /// Enforce core economic redline: only identified, non-burning Bing (丙), Yi (乙), and Jia (甲) items may be traded.
    pub fn assert_tradable(&self) -> Result<(), CoreError> {
        if self.destroyed_epoch.is_some() {
            return Err(CoreError::rejected(
                GameErrorCode::ItemNotFound,
                "装备已销毁，无法交易",
            ));
        }
        if !self.identified {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                "未鉴定装备不可交易，请先鉴定揭晓品阶",
            ));
        }
        if self.burn_active {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                "燃烧状态装备已绑定，无法交易",
            ));
        }
        if !self.grade.is_tradable() || !self.tradable {
            return Err(CoreError::rejected(
                GameErrorCode::GradeBelowATradeForbidden,
                format!("品阶 {} 低于丙品，绑定不可交易", self.grade.zh_title()),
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
        let item_def_id = self
            .appearance_id
            .strip_prefix("app_")
            .map(|rest| format!("eq_{rest}"))
            .unwrap_or_default();
        EquipSnapshot {
            item_id: self.item_id,
            item_def_id,
            slot: self.slot,
            name: self.name.clone(),
            grade: self.grade,
            appearance_id: self.appearance_id.clone(),
            identified: self.identified,
            primary_value: self.primary_value,
            secondary_value: self.secondary_value,
            affixes: self.affixes.clone(),
            gem_kind: self.gem_kind,
            gem_level: self.gem_level,
            potential_active,
            activated_war_epoch,
            extension_charges,
            burn_active: self.burn_active,
            burn_war_epoch: self.burn_war_epoch,
            burn_renewal_charges: self.burn_renewal_charges,
            burn_withered_epoch: self.burn_withered_epoch,
            enlightenment: self.enlightenment.clone(),
            tradable: self.tradable,
            equipped: self.equipped,
            container: if self.equipped {
                shared_proto::ItemContainer::Equipped
            } else {
                shared_proto::ItemContainer::Bag
            },
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: self.guaranteed_min_grade,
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
            appearance_id: s.appearance_id.clone(),
            identified: s.identified,
            primary_value: s.primary_value,
            secondary_value: s.secondary_value,
            affixes: s.affixes.clone(),
            gem_kind: s.gem_kind,
            gem_level: s.gem_level,
            potential_state,
            burn_active: s.burn_active,
            burn_war_epoch: s.burn_war_epoch,
            burn_renewal_charges: s.burn_renewal_charges,
            burn_withered_epoch: s.burn_withered_epoch,
            enlightenment: s.enlightenment.clone(),
            tradable: s.identified && !s.burn_active && s.grade.is_tradable() && s.tradable,
            equipped: s.equipped,
            destroyed_epoch: None,
            guaranteed_min_grade: s.guaranteed_min_grade,
        }
    }
}

/// Drop / crafting probability weights across `戊(Wu) / 丁(Ding) / 丙(Bing) / 乙(Yi) / 甲(Jia)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradeWeights {
    pub wu: u16,
    pub ding: u16,
    pub bing: u16,
    pub yi: u16,
    pub jia: u16,
}

impl GradeWeights {
    pub const fn from_craft_config(cfg: &SalvageCraftConfig) -> Self {
        Self {
            wu: cfg.craft_grade_weight_wu,
            ding: cfg.craft_grade_weight_ding,
            bing: cfg.craft_grade_weight_bing,
            yi: cfg.craft_grade_weight_yi,
            jia: cfg.craft_grade_weight_jia,
        }
    }

    pub fn roll(self, rng: &mut DeterministicRng) -> Grade {
        let total = (self.wu as u32)
            + (self.ding as u32)
            + (self.bing as u32)
            + (self.yi as u32)
            + (self.jia as u32);
        if total == 0 {
            return Grade::Wu;
        }
        let mut r = rng.gen_range_u32(0, total - 1);
        if r < self.wu as u32 {
            return Grade::Wu;
        }
        r -= self.wu as u32;
        if r < self.ding as u32 {
            return Grade::Ding;
        }
        r -= self.ding as u32;
        if r < self.bing as u32 {
            return Grade::Bing;
        }
        r -= self.bing as u32;
        if r < self.yi as u32 {
            return Grade::Yi;
        }
        Grade::Jia
    }
}

fn grade_title_prefix(grade: Grade) -> &'static str {
    match grade {
        Grade::Wu => "戊品·",
        Grade::Ding => "丁品·",
        Grade::Bing => "丙品·",
        Grade::Yi => "乙品·",
        Grade::Jia => "甲品·",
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

/// Generate a single identified equipment piece with a specific 3D `appearance_id` and exact
/// five-tier `Grade`. Base primary/secondary stats are 100% locked by `(slot, grade)` with zero RNG!
pub fn generate_equipment_with_appearance(
    data: &GameData,
    item_id: u64,
    slot: EquipSlot,
    grade: Grade,
    appearance_id: Option<&str>,
) -> Result<EquipmentInstance, CoreError> {
    let slot_spec = data
        .equipment
        .slots
        .iter()
        .find(|s| s.slot == slot)
        .ok_or(CoreError::UnknownEquipSlot(slot))?;

    let app_spec = match appearance_id {
        Some(aid) => {
            let found = data.equipment_appearance(aid).ok_or_else(|| {
                CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!("未知装备外观 '{aid}'"),
                )
            })?;
            if found.slot != slot {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!("外观 '{aid}' 属于 {:?}，不可用于 {:?}", found.slot, slot),
                ));
            }
            Some(found)
        }
        None => data.default_appearance_for_slot(slot),
    };

    let (resolved_app_id, style_name) = match app_spec {
        Some(a) => (a.id.clone(), a.name.as_str()),
        None => (String::new(), slot_flavor_name(slot)),
    };

    Ok(EquipmentInstance {
        item_id,
        slot,
        name: format!("{}{}", grade_title_prefix(grade), style_name),
        grade,
        appearance_id: resolved_app_id,
        identified: true,
        primary_value: slot_spec.fixed_primary(grade),
        secondary_value: slot_spec.fixed_secondary(grade),
        affixes: Vec::new(),
        gem_kind: None,
        gem_level: 0,
        potential_state: PotentialState::Inactive,
        burn_active: false,
        burn_war_epoch: None,
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment: None,
        tradable: grade.is_tradable(),
        equipped: false,
        destroyed_epoch: None,
        guaranteed_min_grade: None,
    })
}

/// Generate a single identified equipment piece for the given slot and exact five-tier `Grade`.
/// Base stats are strictly locked by `(slot, grade)` (zero stat variance); `rng` selects among
/// the slot's distinct 3D appearances when multiple styles exist.
pub fn generate_equipment(
    data: &GameData,
    item_id: u64,
    slot: EquipSlot,
    grade: Grade,
    rng: &mut DeterministicRng,
) -> Result<EquipmentInstance, CoreError> {
    let styles = data.appearances_for_slot(slot);
    let picked = if styles.is_empty() {
        None
    } else {
        Some(styles[rng.gen_index(styles.len())].id.as_str())
    };
    generate_equipment_with_appearance(data, item_id, slot, grade, picked)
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
/// Strictly blocks equipping unidentified blanks!
pub fn equip_item(inventory: &mut [EquipmentInstance], target_item_id: u64) -> Result<EquipSlot, CoreError> {
    let target = inventory
        .iter()
        .find(|e| e.item_id == target_item_id && e.destroyed_epoch.is_none())
        .ok_or_else(|| CoreError::rejected(GameErrorCode::ItemNotFound, "未找到可穿戴的装备"))?;
    if !target.identified {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "装备尚未鉴定，请先鉴定后再穿戴",
        ));
    }
    let target_slot = target.slot;

    for item in inventory.iter_mut() {
        if item.slot == target_slot {
            item.equipped = item.item_id == target_item_id;
        }
    }
    Ok(target_slot)
}
