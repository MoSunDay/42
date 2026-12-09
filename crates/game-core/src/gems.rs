//! Gem synthesis (2->1 up to Lv 10), safe 1..=6 socketing, and irreversible >6 potential activation FSM.

use std::collections::BTreeMap;

use game_data::{GameData, GemKind};
use serde::{Deserialize, Serialize};
use shared_proto::{GameErrorCode, GemStack};

use crate::equipment::{EquipmentInstance, PotentialState};
use crate::error::CoreError;

/// Character gem inventory indexed by `(GemKind, level)`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GemInventory {
    stacks: BTreeMap<(GemKind, u8), u32>,
}

impl GemInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, kind: GemKind, level: u8, count: u32) {
        if count == 0 || level == 0 {
            return;
        }
        *self.stacks.entry((kind, level)).or_insert(0) += count;
    }

    pub fn count(&self, kind: GemKind, level: u8) -> u32 {
        self.stacks.get(&(kind, level)).copied().unwrap_or(0)
    }

    pub fn consume(&mut self, kind: GemKind, level: u8, count: u32) -> Result<(), CoreError> {
        let have = self.count(kind, level);
        if have < count {
            return Err(CoreError::rejected(
                GameErrorCode::InsufficientGems,
                format!("宝石不足：需要 {count} 颗 {level} 级 {:?}，当前仅 {have} 颗", kind),
            ));
        }
        let next = have - count;
        if next == 0 {
            self.stacks.remove(&(kind, level));
        } else {
            self.stacks.insert((kind, level), next);
        }
        Ok(())
    }

    /// Synthesize `synth_ratio` (2) gems of `source_level` into 1 gem of `source_level + 1`.
    pub fn synth_gem(
        &mut self,
        data: &GameData,
        kind: GemKind,
        source_level: u8,
    ) -> Result<u8, CoreError> {
        if source_level == 0 {
            return Err(CoreError::rejected(GameErrorCode::BadRequest, "非法宝石等级 0"));
        }
        if source_level >= data.gems.max_potential_level {
            return Err(CoreError::rejected(
                GameErrorCode::MaxGemLevelReached,
                format!("宝石已达最高 {} 级，无法继续合成", data.gems.max_potential_level),
            ));
        }
        self.consume(kind, source_level, data.gems.synth_ratio as u32)?;
        let next_level = source_level + 1;
        self.add(kind, next_level, 1);
        Ok(next_level)
    }

    pub fn to_stacks(&self, data: &GameData) -> Vec<GemStack> {
        self.stacks
            .iter()
            .filter(|(_, &cnt)| cnt > 0)
            .map(|(&(gem_kind, level), &count)| GemStack {
                gem_kind,
                level,
                count,
                tradable: is_gem_tradable(data, level),
            })
            .collect()
    }
}

/// High-tier gems (`level >= tradable_min_level`, default Lv 5+) reach Grade A+ tradability.
pub fn is_gem_tradable(data: &GameData, level: u8) -> bool {
    level >= data.gems.tradable_min_level
}

pub fn assert_gem_tradable(data: &GameData, level: u8) -> Result<(), CoreError> {
    if !is_gem_tradable(data, level) {
        return Err(CoreError::rejected(
            GameErrorCode::GradeBelowATradeForbidden,
            format!(
                "{level} 级宝石低于可交易门槛（需 >= {} 级），绑定不可交易",
                data.gems.tradable_min_level
            ),
        ));
    }
    Ok(())
}

/// Explicitly activate irreversible potential on a Lv-6 socketed equipment piece,
/// unlocking Lv 7..=10 gem socketing & escalating potential bonus stats (destroys after guild war unless extended).
pub fn activate_potential(
    data: &GameData,
    equip: &mut EquipmentInstance,
    current_war_epoch: u32,
    confirmed: bool,
) -> Result<(), CoreError> {
    if equip.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(GameErrorCode::ItemNotFound, "装备已销毁"));
    }
    if !confirmed {
        return Err(CoreError::rejected(
            GameErrorCode::PotentialConfirmationRequired,
            "激活潜能需二次确认（本次帮战结束后将自动销毁，仅太虚定灵玉可顺延）",
        ));
    }
    if equip.potential_state.is_active() {
        return Err(CoreError::rejected(
            GameErrorCode::PotentialAlreadyActive,
            "该装备已处于潜能激活状态",
        ));
    }
    if equip.gem_level < data.gems.max_safe_level {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "需先镶嵌满 {} 级常规宝石后方可激活潜能（当前 {} 级）",
                data.gems.max_safe_level, equip.gem_level
            ),
        ));
    }
    equip.potential_state = PotentialState::Active {
        activated_war_epoch: current_war_epoch,
        extension_charges: 0,
    };
    Ok(())
}

/// Socket a gem of `(kind, target_level)` into `equip`, enforcing:
/// 1) slot compatibility;
/// 2) HARD 6-level safe gate: `target_level > 6` requires `PotentialState::Active`;
/// 3) progressive upgrade (`gem_level + 1`) consuming 1 gem of `target_level` from `inv`.
pub fn socket_gem(
    data: &GameData,
    equip: &mut EquipmentInstance,
    inv: &mut GemInventory,
    kind: GemKind,
    target_level: u8,
) -> Result<(), CoreError> {
    if equip.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(GameErrorCode::ItemNotFound, "装备已销毁"));
    }
    if target_level == 0 || target_level > data.gems.max_potential_level {
        return Err(CoreError::rejected(
            GameErrorCode::MaxGemLevelReached,
            format!("目标宝石等级 {target_level} 超出合法区间 1..={}", data.gems.max_potential_level),
        ));
    }

    let gem_spec = data
        .gems
        .gems
        .iter()
        .find(|g| g.kind == kind)
        .ok_or(CoreError::UnknownGem(kind))?;
    if !gem_spec.allowed_slots.contains(&equip.slot) {
        return Err(CoreError::rejected(
            GameErrorCode::InvalidSlotForGem,
            format!("{} 无法镶嵌在 {:?} 部位", gem_spec.name, equip.slot),
        ));
    }

    // HARD REDLINE: Cannot exceed Lv 6 without activating potential!
    if target_level > data.gems.max_safe_level && !equip.potential_state.is_active() {
        return Err(CoreError::rejected(
            GameErrorCode::PotentialActivationRequired,
            format!(
                "未激活潜能严禁镶嵌超过 {} 级宝石（目标 {} 级），请先确认激活潜能",
                data.gems.max_safe_level, target_level
            ),
        ));
    }

    // Check progressive socketing rule
    match equip.gem_kind {
        None => {
            if target_level != 1 {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!("空槽位需从 1 级宝石开始逐级镶嵌（请求 {} 级）", target_level),
                ));
            }
        }
        Some(existing) if existing == kind => {
            if target_level != equip.gem_level + 1 {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!(
                        "需逐级镶嵌至 {} 级（当前 {} 级，请求 {} 级）",
                        equip.gem_level + 1,
                        equip.gem_level,
                        target_level
                    ),
                ));
            }
        }
        Some(_) => {
            if target_level != 1 {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    "更换宝石类型需先拆除原宝石或从 1 级开始镶嵌",
                ));
            }
        }
    }

    inv.consume(kind, target_level, 1)?;
    equip.gem_kind = Some(kind);
    equip.gem_level = target_level;
    Ok(())
}

/// Strip socketed gem from equipment.
/// CRITICAL ANTI-EXPLOIT: stripping/replacing gems NEVER clears `PotentialState::Active`!
pub fn strip_gem(equip: &mut EquipmentInstance) -> Result<(), CoreError> {
    if equip.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(GameErrorCode::ItemNotFound, "装备已销毁"));
    }
    equip.gem_kind = None;
    equip.gem_level = 0;
    // Intentionally leave `equip.potential_state` untouched — potential activation is irreversible!
    Ok(())
}
