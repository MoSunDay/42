//! Equipment enlightenment rolling (preview keep/replace), A+ stone tradability, and 2/4/6 resonance.

use std::collections::BTreeMap;

use game_data::{EnlightenmentSchool, GameData, Grade, StatKind};
use serde::{Deserialize, Serialize};
use shared_proto::{EnlightenmentView, GameErrorCode};

use crate::equipment::EquipmentInstance;
use crate::error::CoreError;
use crate::rng::DeterministicRng;

/// Inventory of enlightenment stones indexed by `(EnlightenmentSchool, Grade)`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnlightenmentStoneInventory {
    stacks: BTreeMap<(EnlightenmentSchool, Grade), u32>,
}

impl EnlightenmentStoneInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, school: EnlightenmentSchool, grade: Grade, count: u32) {
        if count == 0 {
            return;
        }
        *self.stacks.entry((school, grade)).or_insert(0) += count;
    }

    pub fn count(&self, school: EnlightenmentSchool, grade: Grade) -> u32 {
        self.stacks.get(&(school, grade)).copied().unwrap_or(0)
    }

    pub fn consume(
        &mut self,
        school: EnlightenmentSchool,
        grade: Grade,
        count: u32,
    ) -> Result<(), CoreError> {
        let have = self.count(school, grade);
        if have < count {
            return Err(CoreError::rejected(
                GameErrorCode::InsufficientEnlightenmentStone,
                format!("点化灵石不足：需要 {count} 颗 {:?} {:?} 灵石，当前仅 {have} 颗", grade, school),
            ));
        }
        let next = have - count;
        if next == 0 {
            self.stacks.remove(&(school, grade));
        } else {
            self.stacks.insert((school, grade), next);
        }
        Ok(())
    }
}

/// Core A+ tradability redline for enlightenment stones.
pub fn assert_enlightenment_stone_tradable(grade: Grade) -> Result<(), CoreError> {
    if !grade.is_tradable() {
        return Err(CoreError::rejected(
            GameErrorCode::GradeBelowATradeForbidden,
            format!("{} 点化灵石绑定不可交易（仅丙/乙/甲品可交易）", grade.zh_title()),
        ));
    }
    Ok(())
}

/// Rolled candidate awaiting player keep/replace confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingEnlightenmentRoll {
    pub equip_item_id: u64,
    pub candidate: EnlightenmentView,
}

/// Consume 1 enlightenment stone and produce a deterministic preview candidate without overwriting yet.
pub fn roll_enlightenment_preview(
    data: &GameData,
    equip: &EquipmentInstance,
    inv: &mut EnlightenmentStoneInventory,
    school: EnlightenmentSchool,
    stone_grade: Grade,
    rng: &mut DeterministicRng,
) -> Result<PendingEnlightenmentRoll, CoreError> {
    if equip.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(GameErrorCode::ItemNotFound, "装备已销毁，无法点化"));
    }
    let school_spec = data
        .enlightenment
        .schools
        .iter()
        .find(|s| s.school == school)
        .ok_or(CoreError::UnknownEnlightenmentSchool(school))?;

    inv.consume(school, stone_grade, 1)?;
    let r = school_spec.ranges.for_grade(stone_grade);
    let value = rng.gen_range_u32(r.min, r.max);

    Ok(PendingEnlightenmentRoll {
        equip_item_id: equip.item_id,
        candidate: EnlightenmentView {
            school,
            grade: stone_grade,
            value,
        },
    })
}

/// Commit or discard a pending enlightenment roll preview. Returns `true` if replaced.
pub fn resolve_enlightenment_preview(
    equip: &mut EquipmentInstance,
    pending: PendingEnlightenmentRoll,
    accept_new: bool,
) -> Result<bool, CoreError> {
    if equip.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(GameErrorCode::ItemNotFound, "装备已销毁"));
    }
    if equip.item_id != pending.equip_item_id {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "点化预览与目标装备 ID 不匹配",
        ));
    }
    if accept_new {
        equip.enlightenment = Some(pending.candidate);
        Ok(true)
    } else {
        Ok(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveResonance {
    pub school: EnlightenmentSchool,
    pub equipped_pieces: u8,
    pub unlocked_tier: u8, // 2, 4, or 6
    pub stat: StatKind,
    pub bonus_value: u32,
}

/// Compute all currently active 2/4/6-piece enlightenment resonances across live equipped gear.
pub fn compute_active_resonances(
    data: &GameData,
    gear: &[EquipmentInstance],
) -> Vec<ActiveResonance> {
    let mut counts: BTreeMap<EnlightenmentSchool, u8> = BTreeMap::new();
    for item in gear
        .iter()
        .filter(|e| e.equipped && e.destroyed_epoch.is_none())
    {
        if let Some(enl) = &item.enlightenment {
            *counts.entry(enl.school).or_insert(0) += 1;
        }
    }

    let mut active = Vec::new();
    for (school, count) in counts {
        if let Some(spec) = data.enlightenment.schools.iter().find(|s| s.school == school) {
            for r in &spec.resonances {
                if count >= r.pieces {
                    active.push(ActiveResonance {
                        school,
                        equipped_pieces: count,
                        unlocked_tier: r.pieces,
                        stat: r.stat,
                        bonus_value: r.bonus_value,
                    });
                }
            }
        }
    }
    active
}
