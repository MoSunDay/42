//! Team coordination blackboard (`TeamBlackboard`) preventing duplicate seals, duplicate
//! heals/revives, redundant major wards, and wasted same-turn medicine stacking.

use std::collections::BTreeMap;

use game_core::battle::unit_key;
use shared_proto::UnitRef;

/// Intent tag written to `TeamBlackboard` as soon as a faster ally locks in its command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionIntent {
    Seal(UnitRef),
    FocusDamage { target: UnitRef, expected_dmg: u32 },
    AoEDamage,
    Revive(UnitRef),
    SingleHeal { target: UnitRef, expected_heal: u32 },
    GroupHeal,
    Cleanse(UnitRef),
    CleanseAll,
    MagicWard,
    PhysWard(Option<UnitRef>),
    RageDrain(UnitRef),
    MedicineFeed { target: UnitRef },
    MedicineCleanse { target: UnitRef },
    MedicineRevive { target: UnitRef },
    SummonPet,
    SpeedMod(UnitRef),
    TeamSpeedBuff,
    StatMod(UnitRef),
    TeamStatBuff,
    Support,
    Defend,
}

/// Mutable per-turn coordination state shared across all AI units on the same side.
#[derive(Debug, Clone, Default)]
pub struct TeamBlackboard {
    pub planned_seal_targets: Vec<UnitRef>,
    pub focus_kill_target: Option<UnitRef>,
    pub planned_incoming_damage: BTreeMap<(u8, u8), u32>,
    pub planned_revive_targets: Vec<UnitRef>,
    pub planned_single_heals: BTreeMap<(u8, u8), u32>,
    pub planned_group_heal: bool,
    pub planned_cleanse_targets: Vec<UnitRef>,
    pub planned_cleanse_all: bool,
    pub planned_magic_ward: bool,
    pub planned_phys_ward: bool,
    pub planned_phys_immune_targets: Vec<UnitRef>,
    pub planned_rage_drain_targets: Vec<UnitRef>,
    pub planned_medicine_feeds: BTreeMap<(u8, u8), u8>,
    pub planned_pet_summons: u8,
    pub planned_speed_mod_targets: Vec<UnitRef>,
    pub planned_team_speed_buff: bool,
    pub planned_stat_mod_targets: Vec<UnitRef>,
    pub planned_team_stat_buff: bool,
}

impl TeamBlackboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_seal_planned(&self, target: UnitRef) -> bool {
        self.planned_seal_targets.contains(&target)
    }

    pub fn is_revive_planned(&self, target: UnitRef) -> bool {
        self.planned_revive_targets.contains(&target)
    }

    pub fn is_cleanse_planned(&self, target: UnitRef) -> bool {
        self.planned_cleanse_all || self.planned_cleanse_targets.contains(&target)
    }

    pub fn is_rage_drain_planned(&self, target: UnitRef) -> bool {
        self.planned_rage_drain_targets.contains(&target)
    }

    pub fn planned_damage_on(&self, target: UnitRef) -> u32 {
        self.planned_incoming_damage
            .get(&unit_key(target))
            .copied()
            .unwrap_or(0)
    }

    pub fn planned_heal_on(&self, target: UnitRef) -> u32 {
        self.planned_single_heals
            .get(&unit_key(target))
            .copied()
            .unwrap_or(0)
    }

    pub fn planned_medicines_on(&self, target: UnitRef) -> u8 {
        self.planned_medicine_feeds
            .get(&unit_key(target))
            .copied()
            .unwrap_or(0)
    }

    pub fn is_speed_mod_planned(&self, target: UnitRef) -> bool {
        self.planned_speed_mod_targets.contains(&target)
    }

    pub fn is_stat_mod_planned(&self, target: UnitRef) -> bool {
        self.planned_stat_mod_targets.contains(&target)
    }

    /// Commit an ally's chosen tactical intent so slower teammates coordinate cleanly around it.
    pub fn commit(&mut self, intent: &ActionIntent) {
        match intent {
            ActionIntent::Seal(t) => {
                if !self.planned_seal_targets.contains(t) {
                    self.planned_seal_targets.push(*t);
                }
            }
            ActionIntent::FocusDamage {
                target,
                expected_dmg,
            } => {
                if self.focus_kill_target.is_none() {
                    self.focus_kill_target = Some(*target);
                }
                let entry = self
                    .planned_incoming_damage
                    .entry(unit_key(*target))
                    .or_insert(0);
                *entry = entry.saturating_add(*expected_dmg);
            }
            ActionIntent::Revive(t) => {
                if !self.planned_revive_targets.contains(t) {
                    self.planned_revive_targets.push(*t);
                }
            }
            ActionIntent::SingleHeal {
                target,
                expected_heal,
            } => {
                let entry = self
                    .planned_single_heals
                    .entry(unit_key(*target))
                    .or_insert(0);
                *entry = entry.saturating_add(*expected_heal);
            }
            ActionIntent::GroupHeal => {
                self.planned_group_heal = true;
            }
            ActionIntent::Cleanse(t) => {
                if !self.planned_cleanse_targets.contains(t) {
                    self.planned_cleanse_targets.push(*t);
                }
            }
            ActionIntent::CleanseAll => {
                self.planned_cleanse_all = true;
            }
            ActionIntent::MagicWard => {
                self.planned_magic_ward = true;
            }
            ActionIntent::PhysWard(opt_t) => {
                self.planned_phys_ward = true;
                if let Some(t) = opt_t {
                    if !self.planned_phys_immune_targets.contains(t) {
                        self.planned_phys_immune_targets.push(*t);
                    }
                }
            }
            ActionIntent::RageDrain(t) => {
                if !self.planned_rage_drain_targets.contains(t) {
                    self.planned_rage_drain_targets.push(*t);
                }
            }
            ActionIntent::MedicineFeed { target } => {
                let entry = self
                    .planned_medicine_feeds
                    .entry(unit_key(*target))
                    .or_insert(0);
                *entry = entry.saturating_add(1);
            }
            ActionIntent::MedicineCleanse { target } => {
                if !self.planned_cleanse_targets.contains(target) {
                    self.planned_cleanse_targets.push(*target);
                }
                let entry = self
                    .planned_medicine_feeds
                    .entry(unit_key(*target))
                    .or_insert(0);
                *entry = entry.saturating_add(1);
            }
            ActionIntent::MedicineRevive { target } => {
                if !self.planned_revive_targets.contains(target) {
                    self.planned_revive_targets.push(*target);
                }
                let entry = self
                    .planned_medicine_feeds
                    .entry(unit_key(*target))
                    .or_insert(0);
                *entry = entry.saturating_add(1);
            }
            ActionIntent::SummonPet => {
                self.planned_pet_summons = self.planned_pet_summons.saturating_add(1);
            }
            ActionIntent::SpeedMod(t) => {
                if !self.planned_speed_mod_targets.contains(t) {
                    self.planned_speed_mod_targets.push(*t);
                }
            }
            ActionIntent::TeamSpeedBuff => {
                self.planned_team_speed_buff = true;
            }
            ActionIntent::StatMod(t) => {
                if !self.planned_stat_mod_targets.contains(t) {
                    self.planned_stat_mod_targets.push(*t);
                }
            }
            ActionIntent::TeamStatBuff => {
                self.planned_team_stat_buff = true;
            }
            ActionIntent::AoEDamage | ActionIntent::Support | ActionIntent::Defend => {}
        }
    }
}
