//! Summon pet C->S pure-aptitude roster, fast washing, A+ tradability, and 5-slot battle loadout.

use game_data::{GameData, Grade, PetRole};
use serde::{Deserialize, Serialize};
use shared_proto::{CombatStats, GameErrorCode, PetSnapshot};

use crate::equipment::GradeWeights;
use crate::error::CoreError;
use crate::rng::DeterministicRng;
use crate::stats::compute_pet_stats;

pub const MAX_PET_LOADOUT_SLOTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetInstance {
    pub pet_id: u64,
    pub archetype_id: String,
    pub name: String,
    pub role: PetRole,
    pub grade: Grade,
    pub aptitude: u16,
    pub traits: Vec<String>,
    pub tradable: bool,
}

impl PetInstance {
    pub fn compute_stats(&self, data: &GameData) -> Result<CombatStats, CoreError> {
        compute_pet_stats(data, &self.archetype_id, self.aptitude)
    }

    /// Enforce A+ tradability redline for pets (only A/S pets may be traded).
    pub fn assert_tradable(&self) -> Result<(), CoreError> {
        if !self.grade.is_tradable() || !self.tradable {
            return Err(CoreError::rejected(
                GameErrorCode::GradeBelowATradeForbidden,
                format!("灵兽评级 {:?} 低于 A 级，绑定不可交易", self.grade),
            ));
        }
        Ok(())
    }

    pub fn to_snapshot(
        &self,
        data: &GameData,
        loadout_slot: Option<u8>,
    ) -> Result<PetSnapshot, CoreError> {
        Ok(PetSnapshot {
            pet_id: self.pet_id,
            archetype_id: self.archetype_id.clone(),
            name: self.name.clone(),
            role: self.role,
            grade: self.grade,
            aptitude: self.aptitude,
            traits: self.traits.clone(),
            stats: self.compute_stats(data)?,
            loadout_slot,
            tradable: self.tradable,
        })
    }
}

/// Generate a summon pet of a specific archetype and deterministic `C/B/A/S` aptitude grade.
pub fn generate_pet(
    data: &GameData,
    pet_id: u64,
    archetype_id: &str,
    grade: Grade,
    rng: &mut DeterministicRng,
) -> Result<PetInstance, CoreError> {
    let arch = data
        .pet(archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(archetype_id.to_string()))?;
    let r = arch.aptitude_ranges.for_grade(grade);
    let aptitude = rng.gen_range_u32(r.min, r.max) as u16;
    Ok(PetInstance {
        pet_id,
        archetype_id: arch.id.clone(),
        name: arch.name.clone(),
        role: arch.role,
        grade,
        aptitude,
        traits: arch.traits.clone(),
        tradable: grade.is_tradable(),
    })
}

pub fn generate_pet_weighted(
    data: &GameData,
    pet_id: u64,
    archetype_id: &str,
    weights: GradeWeights,
    rng: &mut DeterministicRng,
) -> Result<PetInstance, CoreError> {
    let grade = weights.roll(rng);
    generate_pet(data, pet_id, archetype_id, grade, rng)
}

/// Re-roll a pet's grade and pure aptitude using 1 wash pill (fast progression, no complex growth rate).
pub fn wash_pet_aptitude(
    data: &GameData,
    pet: &mut PetInstance,
    wash_pills: &mut u32,
    weights: GradeWeights,
    rng: &mut DeterministicRng,
) -> Result<(Grade, u16), CoreError> {
    if *wash_pills == 0 {
        return Err(CoreError::rejected(
            GameErrorCode::InsufficientCurrency,
            "灵兽洗炼丹不足",
        ));
    }
    let arch = data
        .pet(&pet.archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(pet.archetype_id.clone()))?;
    *wash_pills -= 1;
    let new_grade = weights.roll(rng);
    let r = arch.aptitude_ranges.for_grade(new_grade);
    let new_apt = rng.gen_range_u32(r.min, r.max) as u16;
    pet.grade = new_grade;
    pet.aptitude = new_apt;
    pet.tradable = new_grade.is_tradable();
    Ok((new_grade, new_apt))
}

/// 5-slot pre-battle pet loadout (slot 0 = starter, slots 1..5 = battle reserves).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetLoadout {
    pub slots: [Option<u64>; MAX_PET_LOADOUT_SLOTS],
}

impl PetLoadout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn slot_of(&self, pet_id: u64) -> Option<u8> {
        self.slots
            .iter()
            .position(|&s| s == Some(pet_id))
            .map(|i| i as u8)
    }

    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// Starter pet is slot 0, or the first populated slot if slot 0 is empty.
    pub fn starter_pet_id(&self) -> Option<u64> {
        self.slots[0].or_else(|| self.slots.iter().copied().flatten().next())
    }

    /// Assign an owned pet to slot `0..5`. Moves it cleanly if already placed in another slot.
    pub fn assign_slot(
        &mut self,
        owned_pets: &[PetInstance],
        pet_id: u64,
        slot_idx: u8,
    ) -> Result<(), CoreError> {
        if (slot_idx as usize) >= MAX_PET_LOADOUT_SLOTS {
            return Err(CoreError::rejected(
                GameErrorCode::PetLoadoutLimitReached,
                format!("战前编队最多 {} 只灵兽（非法槽位 {}）", MAX_PET_LOADOUT_SLOTS, slot_idx),
            ));
        }
        if !owned_pets.iter().any(|p| p.pet_id == pet_id) {
            return Err(CoreError::rejected(GameErrorCode::PetNotFound, "未拥有该灵兽"));
        }
        // Prevent duplicate pet_id across slots
        for s in &mut self.slots {
            if *s == Some(pet_id) {
                *s = None;
            }
        }
        self.slots[slot_idx as usize] = Some(pet_id);
        Ok(())
    }

    pub fn clear_slot(&mut self, slot_idx: u8) -> Result<(), CoreError> {
        if (slot_idx as usize) >= MAX_PET_LOADOUT_SLOTS {
            return Err(CoreError::rejected(
                GameErrorCode::PetLoadoutLimitReached,
                "非法编队槽位",
            ));
        }
        self.slots[slot_idx as usize] = None;
        Ok(())
    }

    pub fn remove_pet(&mut self, pet_id: u64) {
        for s in &mut self.slots {
            if *s == Some(pet_id) {
                *s = None;
            }
        }
    }
}

/// Release a pet to reclaim wash pills (C=1, B=3, A=6, S=12), auto-clearing its loadout slot.
pub fn release_pet_for_pills(
    owned_pets: &mut Vec<PetInstance>,
    loadout: &mut PetLoadout,
    pet_id: u64,
    wash_pills: &mut u32,
) -> Result<u32, CoreError> {
    let pos = owned_pets
        .iter()
        .position(|p| p.pet_id == pet_id)
        .ok_or_else(|| CoreError::rejected(GameErrorCode::PetNotFound, "未找到该灵兽"))?;
    let removed = owned_pets.remove(pos);
    loadout.remove_pet(pet_id);
    let gained = match removed.grade {
        Grade::C => 1,
        Grade::B => 3,
        Grade::A => 6,
        Grade::S => 12,
    };
    *wash_pills = wash_pills.saturating_add(gained);
    Ok(gained)
}
