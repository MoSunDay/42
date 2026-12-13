//! 10-slot Tactic Artifact loadout, A+ tradability redline, and same-artifact recharge engine.

use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{ArtifactSlotSnapshot, GameErrorCode};

use crate::CoreError;

pub const MAX_ARTIFACT_SLOTS: usize = 10;

/// Single owned tactic artifact instance (24 canonical templates in `artifacts.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactInstance {
    pub item_id: u64,
    pub artifact_id: String,
    pub grade: Grade,
    pub charges: u16,
    pub max_charges: u16,
    pub equipped_slot: Option<u8>,
}

impl ArtifactInstance {
    /// Construct a validated artifact instance from `artifacts.toml`.
    pub fn new(
        data: &GameData,
        item_id: u64,
        artifact_id: impl Into<String>,
        grade: Grade,
        initial_charges: u16,
    ) -> Result<Self, CoreError> {
        let artifact_id = artifact_id.into();
        let spec = data
            .artifact(&artifact_id)
            .ok_or_else(|| CoreError::UnknownArtifact(artifact_id.clone()))?;
        if grade < spec.min_grade || grade > spec.max_grade {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!(
                    "artifact '{}' ({}) grade {:?} outside allowed range [{:?}, {:?}]",
                    spec.id, spec.name, grade, spec.min_grade, spec.max_grade
                ),
            ));
        }
        let max_charges = data.artifacts.max_charges;
        Ok(Self {
            item_id,
            artifact_id,
            grade,
            charges: initial_charges.min(max_charges),
            max_charges,
            equipped_slot: None,
        })
    }

    /// Global redline: only Grade A and Grade S artifacts are tradable.
    pub const fn is_tradable(&self) -> bool {
        self.grade.is_tradable()
    }

    pub fn assert_tradable(&self) -> Result<(), CoreError> {
        if !self.is_tradable() {
            return Err(CoreError::rejected(
                GameErrorCode::GradeBelowATradeForbidden,
                format!(
                    "artifact '{}' (id={}) is {}; only 丙/乙/甲 artifacts are tradable",
                    self.artifact_id,
                    self.item_id,
                    self.grade.zh_title()
                ),
            ));
        }
        Ok(())
    }

    pub fn to_snapshot(&self) -> ArtifactSlotSnapshot {
        ArtifactSlotSnapshot {
            item_id: self.item_id,
            item_def_id: self.artifact_id.clone(),
            artifact_id: self.artifact_id.clone(),
            grade: self.grade,
            charges: self.charges,
            max_charges: self.max_charges,
            equipped_slot: self.equipped_slot,
            tradable: self.is_tradable(),
            container: if self.equipped_slot.is_some() {
                shared_proto::ItemContainer::Equipped
            } else {
                shared_proto::ItemContainer::Bag
            },
        }
    }
}

/// Strictly bounded 10-slot equipped artifact bar (`0..10`), enforcing zero duplicate templates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactLoadout {
    slots: [Option<ArtifactInstance>; MAX_ARTIFACT_SLOTS],
}

impl ArtifactLoadout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, slot_idx: usize) -> Option<&ArtifactInstance> {
        self.slots.get(slot_idx).and_then(|s| s.as_ref())
    }

    pub fn get_mut(&mut self, slot_idx: usize) -> Option<&mut ArtifactInstance> {
        self.slots.get_mut(slot_idx).and_then(|s| s.as_mut())
    }

    pub fn equipped_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    pub fn contains_template(&self, artifact_id: &str) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|a| a.artifact_id == artifact_id)
    }

    /// Equip an artifact into `slot_idx` (`0..10`), returning any displaced artifact.
    /// Rejects `slot_idx >= 10` (`ArtifactSlotLimitReached`) and duplicate templates (`DuplicateArtifactEquipped`).
    pub fn equip(
        &mut self,
        data: &GameData,
        mut item: ArtifactInstance,
        slot_idx: usize,
    ) -> Result<Option<ArtifactInstance>, CoreError> {
        if slot_idx >= data.artifacts.max_equipped.min(MAX_ARTIFACT_SLOTS) {
            return Err(CoreError::rejected(
                GameErrorCode::ArtifactSlotLimitReached,
                format!(
                    "artifact slot {} exceeds maximum {} equipped slots",
                    slot_idx, data.artifacts.max_equipped
                ),
            ));
        }
        if data.artifact(&item.artifact_id).is_none() {
            return Err(CoreError::UnknownArtifact(item.artifact_id.clone()));
        }

        // Reject duplicates in ANY other slot
        for (idx, existing) in self.slots.iter().enumerate() {
            if idx == slot_idx {
                continue;
            }
            if let Some(ex) = existing {
                if ex.artifact_id == item.artifact_id {
                    return Err(CoreError::rejected(
                        GameErrorCode::DuplicateArtifactEquipped,
                        format!(
                            "artifact template '{}' is already equipped in slot {}",
                            item.artifact_id, idx
                        ),
                    ));
                }
            }
        }

        item.equipped_slot = Some(slot_idx as u8);
        let mut displaced = self.slots[slot_idx].replace(item);
        if let Some(prev) = displaced.as_mut() {
            prev.equipped_slot = None;
        }
        Ok(displaced)
    }

    /// Equip into the first open slot (`0..10`), rejecting if full (10/10) or duplicate template.
    pub fn equip_next_free(
        &mut self,
        data: &GameData,
        item: ArtifactInstance,
    ) -> Result<usize, CoreError> {
        if self.contains_template(&item.artifact_id) {
            return Err(CoreError::rejected(
                GameErrorCode::DuplicateArtifactEquipped,
                format!("artifact template '{}' is already equipped", item.artifact_id),
            ));
        }
        let max_slots = data.artifacts.max_equipped.min(MAX_ARTIFACT_SLOTS);
        let free_slot = (0..max_slots)
            .find(|&idx| self.slots[idx].is_none())
            .ok_or_else(|| {
                CoreError::rejected(
                    GameErrorCode::ArtifactSlotLimitReached,
                    format!("all {max_slots} artifact slots are occupied"),
                )
            })?;
        self.equip(data, item, free_slot)?;
        Ok(free_slot)
    }

    /// Unequip the artifact in `slot_idx`, clearing its `equipped_slot`.
    pub fn unequip(&mut self, slot_idx: usize) -> Result<ArtifactInstance, CoreError> {
        if slot_idx >= MAX_ARTIFACT_SLOTS {
            return Err(CoreError::rejected(
                GameErrorCode::ItemNotFound,
                format!("invalid artifact slot {slot_idx}"),
            ));
        }
        let mut removed = self.slots[slot_idx].take().ok_or_else(|| {
            CoreError::rejected(
                GameErrorCode::ItemNotFound,
                format!("artifact slot {slot_idx} is empty"),
            )
        })?;
        removed.equipped_slot = None;
        Ok(removed)
    }

    /// Recharge an equipped artifact by sacrificing a matching same-template artifact.
    /// Rejects template mismatch (`ArtifactMismatchForRecharge`) and already-full target (`ArtifactChargeFull`).
    pub fn recharge_slot(
        &mut self,
        data: &GameData,
        slot_idx: usize,
        sacrifice: ArtifactInstance,
    ) -> Result<u16, CoreError> {
        let target = self.get_mut(slot_idx).ok_or_else(|| {
            CoreError::rejected(
                GameErrorCode::ItemNotFound,
                format!("artifact slot {slot_idx} is empty"),
            )
        })?;
        if target.artifact_id != sacrifice.artifact_id {
            return Err(CoreError::rejected(
                GameErrorCode::ArtifactMismatchForRecharge,
                format!(
                    "cannot recharge '{}' using mismatched artifact '{}'",
                    target.artifact_id, sacrifice.artifact_id
                ),
            ));
        }
        if target.charges >= target.max_charges {
            return Err(CoreError::rejected(
                GameErrorCode::ArtifactChargeFull,
                format!(
                    "artifact '{}' is already at maximum charges ({}/{})",
                    target.artifact_id, target.charges, target.max_charges
                ),
            ));
        }
        let gain = data.artifacts.recharge_by_grade.for_grade(sacrifice.grade);
        target.charges = target.charges.saturating_add(gain).min(target.max_charges);
        Ok(target.charges)
    }

    pub fn to_snapshots(&self) -> Vec<ArtifactSlotSnapshot> {
        self.slots
            .iter()
            .flatten()
            .map(ArtifactInstance::to_snapshot)
            .collect()
    }
}
