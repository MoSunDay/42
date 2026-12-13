//! Post-guild-war potential equipment destruction engine and S-grade Taixu Spirit Anchor Jade infinite renewal.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use shared_proto::{GameErrorCode, PotentialSettlementItem, WarSettlementReport};

use crate::equipment::{EquipmentInstance, PotentialState};
use crate::error::CoreError;
use crate::pet_burn::{
    settle_world_guild_war_burned_pets, OwnedPetBurnRecord, PetBurnAuditEntry,
};

/// Storage location of an equipment record at guild-war settlement time.
/// ALL locations are scanned so players cannot hide potential gear in warehouse or market listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemLocation {
    Equipped,
    Bag,
    Warehouse,
    MarketListing { listing_id: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedEquipmentRecord {
    pub owner_char_id: u64,
    pub location: ItemLocation,
    pub equip: EquipmentInstance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettlementAction {
    Destroyed,
    ExtendedByJade,
}

/// Immutable audit record emitted for every potential equipment processed during war settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementAuditEntry {
    pub war_epoch: u32,
    pub owner_char_id: u64,
    pub item_id: u64,
    pub equip_name: String,
    pub location_before: ItemLocation,
    pub action: SettlementAction,
    pub gem_level_lost: u8,
    pub had_enlightenment: bool,
    pub remaining_extensions: u32,
    pub delisted_market_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarSettlementOutcome {
    pub war_epoch: u32,
    pub already_settled: bool,
    pub destroyed_count: u32,
    pub extended_count: u32,
    pub destroyed_pets_count: u32,
    pub delisted_market_ids: Vec<u64>,
    pub audit_entries: Vec<SettlementAuditEntry>,
    pub pet_audit_entries: Vec<PetBurnAuditEntry>,
    pub per_char_reports: BTreeMap<u64, WarSettlementReport>,
}

/// Apply 1 S-grade 「太虚定灵玉」 to an active-potential equipment piece, deferring destruction
/// by 1 guild-war epoch. Unlimited renewals are supported as long as the player holds jades.
pub fn apply_spirit_anchor_jade(
    equip: &mut EquipmentInstance,
    jade_count: &mut u32,
) -> Result<u32, CoreError> {
    if equip.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(
            GameErrorCode::ItemNotFound,
            "装备已销毁，无法使用太虚定灵玉",
        ));
    }
    if *jade_count == 0 {
        return Err(CoreError::rejected(
            GameErrorCode::InsufficientSpiritAnchorJade,
            "背包中太虚定灵玉不足",
        ));
    }
    match &mut equip.potential_state {
        PotentialState::Inactive => Err(CoreError::rejected(
            GameErrorCode::NotPotentialEquipment,
            "未激活潜能的常规装备不会在帮战后销毁，无需使用太虚定灵玉",
        )),
        PotentialState::Active {
            extension_charges, ..
        } => {
            *jade_count -= 1;
            *extension_charges = extension_charges.saturating_add(1);
            Ok(*extension_charges)
        }
    }
}

/// Idempotent guild-war epoch settlement engine.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WarSettlementEngine {
    settled_epochs: BTreeSet<u32>,
}

impl WarSettlementEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_epoch_settled(&self, war_epoch: u32) -> bool {
        self.settled_epochs.contains(&war_epoch)
    }

    /// Atomically settle potential equipment for `war_epoch`.
    /// Re-executing the same `war_epoch` is strictly idempotent (returns `already_settled = true`).
    pub fn settle_war_epoch(
        &mut self,
        war_epoch: u32,
        records: &mut [OwnedEquipmentRecord],
        map_winners: &[(String, u64, String)],
    ) -> WarSettlementOutcome {
        let mut no_pets: [OwnedPetBurnRecord; 0] = [];
        self.settle_war_epoch_with_pets(war_epoch, records, &mut no_pets, map_winners)
    }

    /// Atomically settle both potential equipment AND burned pets in a single idempotent
    /// World Guild War epoch settlement transaction.
    pub fn settle_war_epoch_with_pets(
        &mut self,
        war_epoch: u32,
        records: &mut [OwnedEquipmentRecord],
        pet_records: &mut [OwnedPetBurnRecord],
        map_winners: &[(String, u64, String)],
    ) -> WarSettlementOutcome {
        if !self.settled_epochs.insert(war_epoch) {
            return WarSettlementOutcome {
                war_epoch,
                already_settled: true,
                destroyed_count: 0,
                extended_count: 0,
                destroyed_pets_count: 0,
                delisted_market_ids: Vec::new(),
                audit_entries: Vec::new(),
                pet_audit_entries: Vec::new(),
                per_char_reports: BTreeMap::new(),
            };
        }

        let mut destroyed_count = 0u32;
        let mut extended_count = 0u32;
        let mut delisted_market_ids = Vec::new();
        let mut audit_entries = Vec::new();
        let mut per_char_items: BTreeMap<u64, Vec<PotentialSettlementItem>> = BTreeMap::new();

        for rec in records.iter_mut() {
            if rec.equip.destroyed_epoch.is_some() {
                continue;
            }
            let PotentialState::Active {
                extension_charges, ..
            } = &mut rec.equip.potential_state
            else {
                // Safe (<= 6 gem, inactive potential) equipment is NEVER destroyed!
                continue;
            };

            let loc_before = rec.location;
            let market_id = match loc_before {
                ItemLocation::MarketListing { listing_id } => Some(listing_id),
                _ => None,
            };

            if *extension_charges > 0 {
                *extension_charges -= 1;
                let rem = *extension_charges;
                extended_count += 1;

                audit_entries.push(SettlementAuditEntry {
                    war_epoch,
                    owner_char_id: rec.owner_char_id,
                    item_id: rec.equip.item_id,
                    equip_name: rec.equip.name.clone(),
                    location_before: loc_before,
                    action: SettlementAction::ExtendedByJade,
                    gem_level_lost: 0,
                    had_enlightenment: rec.equip.enlightenment.is_some(),
                    remaining_extensions: rem,
                    delisted_market_id: None,
                });
                per_char_items
                    .entry(rec.owner_char_id)
                    .or_default()
                    .push(PotentialSettlementItem {
                        item_id: rec.equip.item_id,
                        owner_char_id: rec.owner_char_id,
                        equip_name: rec.equip.name.clone(),
                        destroyed: false,
                        remaining_extensions: rem,
                    });
            } else {
                // Permanently destroy equipment + its socketed gem + enlightenment!
                let gem_lost = rec.equip.gem_level;
                let had_enl = rec.equip.enlightenment.is_some();

                rec.equip.destroyed_epoch = Some(war_epoch);
                rec.equip.equipped = false;
                rec.equip.gem_kind = None;
                rec.equip.gem_level = 0;
                rec.equip.enlightenment = None;
                if let Some(lid) = market_id {
                    delisted_market_ids.push(lid);
                    rec.location = ItemLocation::Bag;
                }
                destroyed_count += 1;

                audit_entries.push(SettlementAuditEntry {
                    war_epoch,
                    owner_char_id: rec.owner_char_id,
                    item_id: rec.equip.item_id,
                    equip_name: rec.equip.name.clone(),
                    location_before: loc_before,
                    action: SettlementAction::Destroyed,
                    gem_level_lost: gem_lost,
                    had_enlightenment: had_enl,
                    remaining_extensions: 0,
                    delisted_market_id: market_id,
                });
                per_char_items
                    .entry(rec.owner_char_id)
                    .or_default()
                    .push(PotentialSettlementItem {
                        item_id: rec.equip.item_id,
                        owner_char_id: rec.owner_char_id,
                        equip_name: rec.equip.name.clone(),
                        destroyed: true,
                        remaining_extensions: 0,
                    });
            }
        }

        let mut pet_outcome = settle_world_guild_war_burned_pets(war_epoch, pet_records);
        delisted_market_ids.extend(pet_outcome.delisted_market_ids);

        let mut all_char_ids: BTreeSet<u64> = per_char_items.keys().copied().collect();
        all_char_ids.extend(pet_outcome.per_char_pets.keys().copied());

        let per_char_reports = all_char_ids
            .into_iter()
            .map(|char_id| {
                let personal_items = per_char_items.remove(&char_id).unwrap_or_default();
                let personal_pets = pet_outcome.per_char_pets.remove(&char_id).unwrap_or_default();
                (
                    char_id,
                    WarSettlementReport {
                        war_epoch,
                        map_winners: map_winners.to_vec(),
                        destroyed_count,
                        extended_count,
                        personal_items,
                        destroyed_pets_count: pet_outcome.destroyed_pets_count,
                        personal_pets,
                        withered_burn_count: 0,
                        renewed_burn_count: 0,
                        personal_burn_items: Vec::new(),
                    },
                )
            })
            .collect();

        WarSettlementOutcome {
            war_epoch,
            already_settled: false,
            destroyed_count,
            extended_count,
            destroyed_pets_count: pet_outcome.destroyed_pets_count,
            delisted_market_ids,
            audit_entries,
            pet_audit_entries: pet_outcome.audit_entries,
            per_char_reports,
        }
    }
}
