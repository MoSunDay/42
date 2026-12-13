//! Pure-functional Pet Burn (燃魂 / 燃烧: +10% all 7 base stats, anti-evasion locks,
//! and atomic disappearance after World Guild War epoch settlement).
//!
//! Guarantees:
//! - Requires explicit double confirmation (`confirmed == true`)
//! - Boosts all 7 base stats by +10% without inflating intrinsic 3-factor rating (`grade`/`rating_score`)
//! - Locks out trading, fusion, and pill-release (zero evasion)
//! - Regular PVE / wild PVP / Dao Sparring NEVER destroys burned pets
//! - World Guild War settlement atomically destroys ALL burned pets across Loadout, Bag, Warehouse,
//!   and MarketListing, strictly idempotent per `war_epoch`

use std::collections::BTreeMap;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{CombatStats, GameErrorCode, PetBurnSettlementItem};

use crate::error::CoreError;
use crate::pets::PetInstance;

/// Storage location of a pet at World Guild War settlement time (all scanned; zero evasion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PetStorageLocation {
    Loadout { slot: u8 },
    Bag,
    Warehouse,
    MarketListing { listing_id: u64 },
}

/// Owned pet record scanned during World Guild War settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedPetBurnRecord {
    pub owner_char_id: u64,
    pub location: PetStorageLocation,
    pub pet: PetInstance,
    pub destroyed_epoch: Option<u32>,
}

/// Immutable audit record emitted for every burned pet destroyed on World Guild War settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetBurnAuditEntry {
    pub war_epoch: u32,
    pub owner_char_id: u64,
    pub pet_id: u64,
    pub pet_name: String,
    pub location_before: PetStorageLocation,
    pub delisted_market_id: Option<u64>,
}

/// Outcome returned when a player explicitly ignites Burn on a pet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetBurnIgniteOutcome {
    pub pet_id: u64,
    pub war_epoch: u32,
    pub before_stats: CombatStats,
    pub after_stats: CombatStats,
}

/// Outcome of scanning and settling all burned pets for one World Guild War epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetBurnSettlementOutcome {
    pub war_epoch: u32,
    pub destroyed_pets_count: u32,
    pub delisted_market_ids: Vec<u64>,
    pub audit_entries: Vec<PetBurnAuditEntry>,
    pub per_char_pets: BTreeMap<u64, Vec<PetBurnSettlementItem>>,
}

/// Explicitly ignite Burn (燃魂) on a pet for the current World Guild War epoch.
/// Boosts all 7 base stats by +10% (preserving intrinsic rating grade) and locks trade/fusion/release.
pub fn ignite_pet_burn(
    data: &GameData,
    pet: &mut PetInstance,
    current_war_epoch: u32,
    confirmed: bool,
) -> Result<PetBurnIgniteOutcome, CoreError> {
    if !confirmed {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "开启灵兽燃魂须经二次确认：全属性 +10%，下期世界级帮战后永久消失且禁止交易/合宠/放生",
        ));
    }
    if pet.burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "该灵兽已处于燃魂燃烧状态，无需重复开启",
        ));
    }
    let before_stats = pet.compute_stats(data)?;
    pet.burn_active = true;
    pet.burn_war_epoch = Some(current_war_epoch);
    pet.tradable = false;
    let after_stats = pet.compute_stats(data)?;

    Ok(PetBurnIgniteOutcome {
        pet_id: pet.pet_id,
        war_epoch: current_war_epoch,
        before_stats,
        after_stats,
    })
}

/// Pure deterministic World Guild War settlement pass for burned pets across ALL storage locations.
/// Non-burned pets and pets ignited for a future epoch (`burn_war_epoch > war_epoch`) stay untouched.
pub fn settle_world_guild_war_burned_pets(
    war_epoch: u32,
    records: &mut [OwnedPetBurnRecord],
) -> PetBurnSettlementOutcome {
    let mut destroyed_pets_count = 0u32;
    let mut delisted_market_ids = Vec::new();
    let mut audit_entries = Vec::new();
    let mut per_char_pets: BTreeMap<u64, Vec<PetBurnSettlementItem>> = BTreeMap::new();

    for rec in records.iter_mut() {
        if rec.destroyed_epoch.is_some() || !rec.pet.burn_active {
            continue;
        }
        if rec.pet.burn_war_epoch.unwrap_or(0) > war_epoch {
            continue;
        }

        let loc_before = rec.location;
        let market_id = match loc_before {
            PetStorageLocation::MarketListing { listing_id } => Some(listing_id),
            _ => None,
        };
        if let Some(lid) = market_id {
            delisted_market_ids.push(lid);
        }

        rec.destroyed_epoch = Some(war_epoch);
        rec.location = PetStorageLocation::Bag;
        rec.pet.tradable = false;
        destroyed_pets_count += 1;

        audit_entries.push(PetBurnAuditEntry {
            war_epoch,
            owner_char_id: rec.owner_char_id,
            pet_id: rec.pet.pet_id,
            pet_name: rec.pet.name.clone(),
            location_before: loc_before,
            delisted_market_id: market_id,
        });
        per_char_pets
            .entry(rec.owner_char_id)
            .or_default()
            .push(PetBurnSettlementItem {
                pet_id: rec.pet.pet_id,
                owner_char_id: rec.owner_char_id,
                pet_name: rec.pet.name.clone(),
                grade: rec.pet.grade,
                destroyed: true,
            });
    }

    PetBurnSettlementOutcome {
        war_epoch,
        destroyed_pets_count,
        delisted_market_ids,
        audit_entries,
        per_char_pets,
    }
}
