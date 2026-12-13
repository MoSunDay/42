//! Summon pet pure-aptitude roster, fast washing, Bing+ tradability, and 20-slot carried loadout (max 5 summoned per battle).

use game_data::{GameData, Grade, PetRole};
use serde::{Deserialize, Serialize};
use shared_proto::{CombatStats, GameErrorCode, PetRatingBreakdown, PetSnapshot};

use crate::equipment::GradeWeights;
use crate::error::CoreError;
use crate::pet_rating::{
    evaluate_pet_rating, migrate_legacy_traits_to_skills, validate_pet_skill_slots,
};
use crate::rng::DeterministicRng;
use crate::stats::compute_pet_stats_full;

pub const MAX_PET_LOADOUT_SLOTS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetInstance {
    pub pet_id: u64,
    pub archetype_id: String,
    pub name: String,
    pub role: PetRole,
    pub grade: Grade,
    pub aptitude: u16,
    pub traits: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub rating_score: u16,
    #[serde(default)]
    pub rating_breakdown: PetRatingBreakdown,
    #[serde(default = "default_generation")]
    pub generation: u16,
    #[serde(default)]
    pub burn_active: bool,
    #[serde(default)]
    pub burn_war_epoch: Option<u32>,
    pub tradable: bool,
}

const fn default_generation() -> u16 {
    1
}

impl PetInstance {
    pub fn compute_stats(&self, data: &GameData) -> Result<CombatStats, CoreError> {
        compute_pet_stats_full(data, &self.archetype_id, self.aptitude, &self.skills, self.burn_active)
    }

    /// Recompute 3-factor composite rating (`天资 + 技能个数 + 技能等级`) and update `grade` & `tradable`.
    /// Burned pets stay strictly non-tradable regardless of composite grade.
    pub fn recalculate_rating(&mut self, data: &GameData) -> (PetRatingBreakdown, Grade) {
        let (breakdown, grade) = evaluate_pet_rating(data, self.aptitude, &self.skills);
        self.rating_breakdown = breakdown;
        self.rating_score = breakdown.total_score;
        self.grade = grade;
        self.tradable = grade.is_tradable() && !self.burn_active;
        (breakdown, grade)
    }

    /// Construct a `PetInstance` directly from a wire `PetSnapshot`.
    pub fn from_snapshot(snap: &PetSnapshot) -> Self {
        Self {
            pet_id: snap.pet_id,
            archetype_id: snap.archetype_id.clone(),
            name: snap.name.clone(),
            role: snap.role,
            grade: snap.grade,
            aptitude: snap.aptitude,
            traits: snap.traits.clone(),
            skills: snap.skills.clone(),
            rating_score: snap.rating_score,
            rating_breakdown: snap.rating_breakdown,
            generation: snap.generation.max(1),
            burn_active: snap.burn_active,
            burn_war_epoch: snap.burn_war_epoch,
            tradable: snap.tradable,
        }
    }

    /// Enforce tradability redline & burn lock for pets.
    pub fn assert_tradable(&self) -> Result<(), CoreError> {
        if self.burn_active {
            return Err(CoreError::rejected(
                GameErrorCode::GradeBelowATradeForbidden,
                "已开启燃魂燃烧的灵兽绑定锁定，严禁交易",
            ));
        }
        if !self.grade.is_tradable() || !self.tradable {
            return Err(CoreError::rejected(
                GameErrorCode::GradeBelowATradeForbidden,
                format!("灵兽评级 {} 不可交易", self.grade.zh_title()),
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
            skills: self.skills.clone(),
            rating_score: self.rating_score,
            rating_breakdown: self.rating_breakdown,
            generation: self.generation,
            burn_active: self.burn_active,
            burn_war_epoch: self.burn_war_epoch,
            stats: self.compute_stats(data)?,
            loadout_slot,
            tradable: self.tradable,
        })
    }
}

/// Construct a fully validated v2 pet whose `grade` is strictly determined by 3-factor composite rating
/// (`天资 + 技能个数 + 技能等级`).
pub fn build_rated_pet(
    data: &GameData,
    pet_id: u64,
    archetype_id: &str,
    aptitude: u16,
    skills: Vec<String>,
    generation: u16,
) -> Result<PetInstance, CoreError> {
    let arch = data
        .pet(archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(archetype_id.to_string()))?;
    validate_pet_skill_slots(data, &skills)?;
    let (breakdown, grade) = evaluate_pet_rating(data, aptitude, &skills);
    Ok(PetInstance {
        pet_id,
        archetype_id: arch.id.clone(),
        name: arch.name.clone(),
        role: arch.role,
        grade,
        aptitude,
        traits: arch.traits.clone(),
        skills,
        rating_score: breakdown.total_score,
        rating_breakdown: breakdown,
        generation: generation.max(1),
        burn_active: false,
        burn_war_epoch: None,
        tradable: grade.is_tradable(),
    })
}

/// Generate a summon pet of a specific archetype and deterministic aptitude band.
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
    let skills = migrate_legacy_traits_to_skills(
        data,
        &arch.traits,
        arch.innate_special_skill.as_deref(),
    );
    let (breakdown, _) = evaluate_pet_rating(data, aptitude, &skills);
    Ok(PetInstance {
        pet_id,
        archetype_id: arch.id.clone(),
        name: arch.name.clone(),
        role: arch.role,
        grade,
        aptitude,
        traits: arch.traits.clone(),
        skills,
        rating_score: breakdown.total_score,
        rating_breakdown: breakdown,
        generation: 1,
        burn_active: false,
        burn_war_epoch: None,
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
    if pet.burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "已开启燃魂燃烧的灵兽已锁定，不可洗炼资质",
        ));
    }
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

/// 20-slot carried pre-battle pet loadout (slot 0 = starter, slots 1..20 = carried reserves; max 5 summoned per battle).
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

    /// Assign an owned pet to carried slot `0..20`. Moves it cleanly if already placed in another slot.
    pub fn assign_slot(
        &mut self,
        owned_pets: &[PetInstance],
        pet_id: u64,
        slot_idx: u8,
    ) -> Result<(), CoreError> {
        if (slot_idx as usize) >= MAX_PET_LOADOUT_SLOTS {
            return Err(CoreError::rejected(
                GameErrorCode::PetLoadoutLimitReached,
                format!("随身携带最多 {} 只灵兽（非法槽位 {}）", MAX_PET_LOADOUT_SLOTS, slot_idx),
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
    if owned_pets[pos].burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "已开启燃魂燃烧的灵兽已锁定，不可放生返丹",
        ));
    }
    let removed = owned_pets.remove(pos);
    loadout.remove_pet(pet_id);
    let gained = match removed.grade {
        Grade::Wu => 1,
        Grade::Ding => 1,
        Grade::Bing => 3,
        Grade::Yi => 6,
        Grade::Jia => 12,
    };
    *wash_pills = wash_pills.saturating_add(gained);
    Ok(gained)
}
