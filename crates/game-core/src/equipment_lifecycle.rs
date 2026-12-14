//! Pure-functional equipment craft -> identify lifecycle and +10% Burn (燃烧)
//! World Guild War withering & renewal-elixir extension engine.

use std::collections::BTreeMap;

use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::GameErrorCode;

use crate::equipment::{EquipmentInstance, GradeWeights, PotentialState};
use crate::forge_sacrifice::apply_grade_floor;
use crate::error::CoreError;
use crate::rng::DeterministicRng;

/// Pure-functional inventory of regional/challenge crafting materials (`material_id -> count`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialInventory {
    pub counts: BTreeMap<String, u32>,
}

impl MaterialInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, material_id: impl Into<String>, amount: u32) {
        if amount == 0 {
            return;
        }
        *self.counts.entry(material_id.into()).or_insert(0) += amount;
    }

    pub fn count(&self, material_id: &str) -> u32 {
        self.counts.get(material_id).copied().unwrap_or(0)
    }

    pub fn try_consume_all(&mut self, reqs: &[(String, u32)]) -> Result<(), CoreError> {
        for (mid, need) in reqs {
            if self.count(mid) < *need {
                return Err(CoreError::rejected(
                    GameErrorCode::InsufficientCurrency,
                    format!("打造材料不足：需要 {mid} ×{need}，当前仅 {}", self.count(mid)),
                ));
            }
        }
        for (mid, need) in reqs {
            if let Some(slot) = self.counts.get_mut(mid) {
                *slot = slot.saturating_sub(*need);
                if *slot == 0 {
                    self.counts.remove(mid);
                }
            }
        }
        Ok(())
    }
}

/// Outcome returned when igniting Burn (+10% stats) on an identified equipment piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EquipmentBurnOutcome {
    pub item_id: u64,
    pub war_epoch: u32,
    pub bonus_pct: f32,
}

/// Summary of settling equipment Burn across a World Guild War epoch boundary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EquipmentBurnSettlementOutcome {
    pub war_epoch: u32,
    pub withered_item_ids: Vec<u64>,
    pub extended_item_ids: Vec<u64>,
}

/// Forge an UNIDENTIFIED equipment blank for the chosen 3D `appearance_id` by consuming its
/// exact regional/challenge crafting materials.
///
/// The resulting blank has `identified = false`, cannot be equipped or traded, and has zero
/// revealed stats until appraised via [`identify_equipment`].
pub fn craft_unidentified_equipment(
    data: &GameData,
    item_id: u64,
    appearance_id: &str,
    materials: &mut MaterialInventory,
) -> Result<EquipmentInstance, CoreError> {
    craft_unidentified_equipment_with_floor(data, item_id, appearance_id, materials, None)
}

/// Forge an UNIDENTIFIED equipment blank with an optional guaranteed minimum five-tier grade
/// locked in from the character's forge sacrifice pool (`打造祭炼`).
pub fn craft_unidentified_equipment_with_floor(
    data: &GameData,
    item_id: u64,
    appearance_id: &str,
    materials: &mut MaterialInventory,
    guaranteed_min_grade: Option<Grade>,
) -> Result<EquipmentInstance, CoreError> {
    let app = data.equipment_appearance(appearance_id).ok_or_else(|| {
        CoreError::rejected(
            GameErrorCode::BadRequest,
            format!("未知装备外观造型 '{appearance_id}'"),
        )
    })?;

    let reqs: Vec<(String, u32)> = app
        .required_materials
        .iter()
        .map(|r| (r.material_id.clone(), r.count))
        .collect();
    materials.try_consume_all(&reqs)?;

    Ok(EquipmentInstance {
        item_id,
        slot: app.slot,
        name: format!("未鉴定·{}", app.name),
        grade: Grade::Wu,
        appearance_id: app.id.clone(),
        identified: false,
        primary_value: 0,
        secondary_value: 0,
        affixes: Vec::new(),
        gem_kind: None,
        gem_level: 0,
        potential_state: PotentialState::Inactive,
        burn_active: false,
        burn_war_epoch: None,
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment: None,
        tradable: false,
        equipped: false,
        destroyed_epoch: None,
        guaranteed_min_grade,
    })
}

/// Appraise/identify a crafted equipment blank using a specific deterministic grade.
/// Locks the 100% fixed base stats for `(item.slot, grade)` and sets `tradable = grade.is_tradable()`
/// (tradable starting from Bing / 丙品 upward).
pub fn identify_equipment_with_grade(
    data: &GameData,
    item: &mut EquipmentInstance,
    grade: Grade,
) -> Result<Grade, CoreError> {
    if item.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(
            GameErrorCode::ItemNotFound,
            "装备已销毁，无法鉴定",
        ));
    }
    if item.identified {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "该装备已完成鉴定，不可重复鉴定",
        ));
    }
    let slot_spec = data
        .equip_slot_spec(item.slot)
        .ok_or(CoreError::UnknownEquipSlot(item.slot))?;

    let style_name = data
        .equipment_appearance(&item.appearance_id)
        .map(|a| a.name.as_str())
        .unwrap_or(slot_spec.name.as_str());

    let final_grade = apply_grade_floor(grade, item.guaranteed_min_grade);
    item.grade = final_grade;
    item.identified = true;
    item.guaranteed_min_grade = None;
    item.primary_value = slot_spec.fixed_primary(final_grade);
    item.secondary_value = slot_spec.fixed_secondary(final_grade);
    item.affixes.clear();
    item.tradable = final_grade.is_tradable();
    item.name = format!("{}·{}", final_grade.zh_title(), style_name);
    Ok(final_grade)
}

/// Appraise/identify a crafted equipment blank by rolling its five-tier `Grade` (`戊..甲`),
/// enforcing any sacrifice `guaranteed_min_grade` floor, and locking exact fixed base stats.
pub fn identify_equipment(
    data: &GameData,
    item: &mut EquipmentInstance,
    weights: GradeWeights,
    rng: &mut DeterministicRng,
) -> Result<Grade, CoreError> {
    let rolled = weights.roll(rng);
    let final_grade = apply_grade_floor(rolled, item.guaranteed_min_grade);
    identify_equipment_with_grade(data, item, final_grade)
}

/// Ignite Burn (燃烧) on an identified equipment piece, granting a flat `+10%` stat boost
/// until the end of the current World Guild War epoch (unless extended by renewal elixir).
pub fn burn_equipment(
    data: &GameData,
    item: &mut EquipmentInstance,
    current_war_epoch: u32,
    confirmed: bool,
) -> Result<EquipmentBurnOutcome, CoreError> {
    if !confirmed {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "开启装备燃烧必须二次确认：世界帮战结束后将枯萎，需续燃灵药延续",
        ));
    }
    if item.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(
            GameErrorCode::ItemNotFound,
            "装备已销毁，无法燃烧",
        ));
    }
    if !item.identified {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "未鉴定装备无法开启燃烧",
        ));
    }
    if item.burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "该装备已处于燃烧状态",
        ));
    }
    item.burn_active = true;
    item.burn_war_epoch = Some(current_war_epoch);
    item.burn_withered_epoch = None;
    item.tradable = false; // Locked while burning
    Ok(EquipmentBurnOutcome {
        item_id: item.item_id,
        war_epoch: current_war_epoch,
        bonus_pct: data.equipment.burn_rules.burn_stat_bonus_pct,
    })
}

/// Consume 1 renewal elixir (`九转续燃灵药`) to extend an active equipment burn into the
/// next World Guild War epoch so it does not wither when the current war settles.
pub fn renew_equipment_burn_with_elixir(
    item: &mut EquipmentInstance,
    elixir_stock: &mut u32,
) -> Result<u32, CoreError> {
    if item.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(
            GameErrorCode::ItemNotFound,
            "装备已销毁，无法续燃",
        ));
    }
    if !item.burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "装备未处于燃烧状态，无需使用续燃灵药",
        ));
    }
    if *elixir_stock == 0 {
        return Err(CoreError::rejected(
            GameErrorCode::InsufficientCurrency,
            "九转续燃灵药不足，无法延续至下届世界帮战",
        ));
    }
    *elixir_stock -= 1;
    item.burn_renewal_charges = item.burn_renewal_charges.saturating_add(1);
    Ok(item.burn_renewal_charges)
}

/// Settle equipment Burn across all owned equipment at the end of a World Guild War epoch.
/// - Items with `burn_renewal_charges > 0` consume 1 charge and carry their `+10%` burn into `ended_war_epoch + 1`.
/// - Items with `burn_renewal_charges == 0` WITHER (`burn_active = false`, `burn_withered_epoch = Some(ended_war_epoch)`),
///   keeping the equipment itself intact while removing the `+10%` burn bonus and restoring tier tradability.
/// - Strictly idempotent when re-invoked for the same `ended_war_epoch`.
pub fn settle_world_guild_war_burn(
    items: &mut [EquipmentInstance],
    ended_war_epoch: u32,
) -> EquipmentBurnSettlementOutcome {
    let mut out = EquipmentBurnSettlementOutcome {
        war_epoch: ended_war_epoch,
        withered_item_ids: Vec::new(),
        extended_item_ids: Vec::new(),
    };
    for item in items.iter_mut() {
        if !item.burn_active || item.destroyed_epoch.is_some() {
            continue;
        }
        let active_epoch = item.burn_war_epoch.unwrap_or(0);
        if active_epoch > ended_war_epoch {
            continue;
        }
        if item.burn_renewal_charges > 0 {
            item.burn_renewal_charges -= 1;
            item.burn_war_epoch = Some(ended_war_epoch + 1);
            out.extended_item_ids.push(item.item_id);
        } else {
            item.burn_active = false;
            item.burn_withered_epoch = Some(ended_war_epoch);
            item.tradable = item.identified && item.grade.is_tradable();
            out.withered_item_ids.push(item.item_id);
        }
    }
    out
}
