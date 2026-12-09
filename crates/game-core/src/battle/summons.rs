//! 10v10 in-battle summon pet roster, auto-deployed starter, active replacement,
//! hard 5-summon battle limit, and defeated-pet non-resummon enforcement.

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, GameErrorCode, TurnCommand, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::unit::{BattleUnit, BattleUnitInit};
use crate::pets::{PetInstance, MAX_PET_LOADOUT_SLOTS};
use crate::CoreError;

/// Canonical pet unit slot (`5..10`) paired with a character slot (`0..5`).
#[inline]
pub const fn pet_slot_for_owner(owner: UnitRef) -> Option<UnitRef> {
    if owner.slot < 5 {
        Some(UnitRef {
            side: owner.side,
            slot: owner.slot + 5,
        })
    } else {
        None
    }
}

/// Canonical owner character slot (`0..5`) paired with a pet unit slot (`5..10`).
#[inline]
pub const fn owner_for_pet(pet: UnitRef) -> Option<UnitRef> {
    if pet.slot >= 5 && pet.slot < 10 {
        Some(UnitRef {
            side: pet.side,
            slot: pet.slot - 5,
        })
    } else {
        None
    }
}

/// One pre-battle pet entry carried into battle by a character (`loadout_slot` in `0..5`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattlePetEntry {
    pub loadout_slot: u8,
    pub pet: PetInstance,
    pub deployed_once: bool,
    pub defeated: bool,
}

impl BattlePetEntry {
    pub fn new(loadout_slot: u8, pet: PetInstance) -> Self {
        Self {
            loadout_slot,
            pet,
            deployed_once: false,
            defeated: false,
        }
    }
}

/// Build a live front-row `BattleUnit` for a summoned pet using pure-aptitude stats and traits.
pub fn build_pet_battle_unit(
    data: &GameData,
    pet_ref: UnitRef,
    pet: &PetInstance,
    summoned_on_turn: u16,
) -> Result<BattleUnit, CoreError> {
    let stats = pet.compute_stats(data)?;
    let arch = data
        .pet(&pet.archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(pet.archetype_id.clone()))?;
    let mut init = BattleUnitInit::pet(pet_ref, pet.name.clone(), arch.asset_id.clone(), stats);
    if pet.traits.iter().any(|t| t == "guardian_shield") {
        init.initial_shield = (stats.hp as f32 * 0.18).round().max(150.0) as u32;
    }
    let mut unit = BattleUnit::from_init(init, data);
    unit.pet_traits = pet.traits.clone();
    unit.summoned_on_turn = summoned_on_turn;
    Ok(unit)
}

impl BattleEngine {
    /// Auto-deploy each alive hero's starter pet (slot 0 or lowest populated loadout slot) at battle start,
    /// counting as summon `1 / 5` (`remaining_summons = 4`).
    pub(super) fn auto_deploy_starter_pets(&mut self, data: &GameData) -> Result<(), CoreError> {
        let hero_keys: Vec<(u8, u8)> = self
            .units
            .values()
            .filter(|u| !u.is_pet && u.alive && u.unit_ref.slot < 5 && !u.pet_roster.is_empty())
            .map(|u| unit_key(u.unit_ref))
            .collect();

        for key in hero_keys {
            let Some(owner_ref) = self.units.get(&key).map(|u| u.unit_ref) else {
                continue;
            };
            let Some(pet_ref) = pet_slot_for_owner(owner_ref) else {
                continue;
            };
            // Skip if caller explicitly pre-placed a pet unit in that slot
            if self.units.contains_key(&unit_key(pet_ref)) {
                continue;
            }
            let starter = self.units.get(&key).and_then(|u| {
                u.pet_roster
                    .iter()
                    .find(|e| e.loadout_slot == 0 && !e.defeated)
                    .or_else(|| u.pet_roster.iter().find(|e| !e.defeated))
                    .map(|e| (e.loadout_slot, e.pet.clone()))
            });
            let Some((loadout_slot, pet_inst)) = starter else {
                continue;
            };

            let pet_unit = build_pet_battle_unit(data, pet_ref, &pet_inst, 0)?;
            if let Some(owner) = self.units.get_mut(&key) {
                owner.summons_used = owner.summons_used.saturating_add(1);
                owner.active_pet_loadout_slot = Some(loadout_slot);
                if let Some(entry) = owner
                    .pet_roster
                    .iter_mut()
                    .find(|e| e.loadout_slot == loadout_slot)
                {
                    entry.deployed_once = true;
                }
            }
            self.units.insert(unit_key(pet_ref), pet_unit);
        }
        Ok(())
    }

    /// Submit both character command and optional front-row pet command in a single call
    /// (1-to-1 mirror of `ClientMsg::SubmitTurnCommand`).
    pub fn submit_pair_commands(
        &mut self,
        owner: UnitRef,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    ) -> Result<(), CoreError> {
        self.submit_command(owner, char_cmd)?;
        if let Some(pcmd) = pet_cmd {
            if let Some(pet_ref) = pet_slot_for_owner(owner) {
                if self.units.get(&unit_key(pet_ref)).is_some_and(|u| u.alive) {
                    self.submit_command(pet_ref, pcmd)?;
                }
            }
        }
        Ok(())
    }

    /// Validate whether `owner` is legally permitted to summon/swap to `loadout_slot` right now.
    pub fn validate_summon_pet(
        &self,
        data: &GameData,
        owner: UnitRef,
        loadout_slot: u8,
    ) -> Result<(), CoreError> {
        let unit = self.units.get(&unit_key(owner)).ok_or_else(|| {
            CoreError::rejected(
                GameErrorCode::InvalidTarget,
                format!("owner unit {:?} not found", owner),
            )
        })?;
        if unit.is_pet || owner.slot >= 5 {
            return Err(CoreError::rejected(
                GameErrorCode::InvalidTarget,
                "only characters in slots 0..5 can summon pets",
            ));
        }
        if !unit.alive {
            return Err(CoreError::rejected(
                GameErrorCode::InvalidTarget,
                "defeated character cannot summon a pet",
            ));
        }
        if (loadout_slot as usize) >= MAX_PET_LOADOUT_SLOTS {
            return Err(CoreError::rejected(
                GameErrorCode::PetLoadoutLimitReached,
                format!("loadout_slot {} exceeds max {}", loadout_slot, MAX_PET_LOADOUT_SLOTS),
            ));
        }
        if unit.summons_used >= data.pets.max_battle_summons {
            return Err(CoreError::rejected(
                GameErrorCode::BattleSummonLimitReached,
                format!(
                    "battle summon limit {}/{} reached",
                    unit.summons_used, data.pets.max_battle_summons
                ),
            ));
        }
        let entry = unit
            .pet_roster
            .iter()
            .find(|e| e.loadout_slot == loadout_slot)
            .ok_or_else(|| {
                CoreError::rejected(
                    GameErrorCode::PetNotFound,
                    format!("no pet assigned to loadout_slot {}", loadout_slot),
                )
            })?;
        if entry.defeated {
            return Err(CoreError::rejected(
                GameErrorCode::PetAlreadyDefeated,
                format!("pet '{}' (slot {}) was already defeated this battle", entry.pet.name, loadout_slot),
            ));
        }
        if unit.active_pet_loadout_slot == Some(loadout_slot) {
            if let Some(pet_ref) = pet_slot_for_owner(owner) {
                if self.units.get(&unit_key(pet_ref)).is_some_and(|p| p.alive) {
                    return Err(CoreError::rejected(
                        GameErrorCode::InvalidTarget,
                        format!("pet in loadout_slot {} is already active on field", loadout_slot),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Execute `TurnCommand::SummonPet { loadout_slot }` during `ActionExecution`.
    /// Supports both replacing a defeated pet AND actively swapping out a healthy front-row pet.
    pub(super) fn resolve_summon_pet(
        &mut self,
        data: &GameData,
        owner: UnitRef,
        loadout_slot: u8,
        events: &mut Vec<BattleEvent>,
    ) {
        if let Err(err) = self.validate_summon_pet(data, owner, loadout_slot) {
            events.push(BattleEvent::ActionSkipped {
                actor: owner,
                reason: format!("summon_rejected:{:?}", err.error_code()),
            });
            return;
        }
        let Some(pet_ref) = pet_slot_for_owner(owner) else {
            return;
        };
        let pet_inst = match self.units.get(&unit_key(owner)).and_then(|u| {
            u.pet_roster
                .iter()
                .find(|e| e.loadout_slot == loadout_slot)
                .map(|e| e.pet.clone())
        }) {
            Some(p) => p,
            None => return,
        };

        let new_pet_unit = match build_pet_battle_unit(data, pet_ref, &pet_inst, self.turn) {
            Ok(u) => u,
            Err(_) => {
                events.push(BattleEvent::ActionSkipped {
                    actor: owner,
                    reason: "summon_stat_build_failed".into(),
                });
                return;
            }
        };

        let pet_name = new_pet_unit.name.clone();
        let summons_used = if let Some(u) = self.units.get_mut(&unit_key(owner)) {
            u.summons_used = u.summons_used.saturating_add(1);
            u.active_pet_loadout_slot = Some(loadout_slot);
            if let Some(entry) = u
                .pet_roster
                .iter_mut()
                .find(|e| e.loadout_slot == loadout_slot)
            {
                entry.deployed_once = true;
            }
            u.summons_used
        } else {
            return;
        };

        // Replace front-row pet slot (recalled healthy pet leaves cleanly; new pet enters at full HP)
        self.units.insert(unit_key(pet_ref), new_pet_unit);

        events.push(BattleEvent::PetSummoned {
            owner,
            pet_unit: pet_ref,
            pet_name,
            summons_used,
        });
    }

    /// Record a front-row pet's defeat on its owner's roster so it can never be re-summoned this battle.
    pub(super) fn on_unit_defeated(&mut self, unit_ref: UnitRef) {
        let is_pet = self
            .units
            .get(&unit_key(unit_ref))
            .is_some_and(|u| u.is_pet);
        if !is_pet {
            return;
        }
        if let Some(owner_ref) = owner_for_pet(unit_ref) {
            if let Some(owner) = self.units.get_mut(&unit_key(owner_ref)) {
                if let Some(active_slot) = owner.active_pet_loadout_slot.take() {
                    if let Some(entry) = owner
                        .pet_roster
                        .iter_mut()
                        .find(|e| e.loadout_slot == active_slot)
                    {
                        entry.defeated = true;
                    }
                }
            }
        }
    }

    /// Remaining battle summons (`0..=5`) available for `owner`.
    pub fn remaining_summons(&self, data: &GameData, owner: UnitRef) -> u8 {
        self.units
            .get(&unit_key(owner))
            .map(|u| data.pets.max_battle_summons.saturating_sub(u.summons_used))
            .unwrap_or(0)
    }
}
