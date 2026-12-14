//! Authoritative ACID Pet System v2 persistence & World Guild War burned-pet settlement module.

pub mod ops;

pub use ops::{
    fuse_pets_tx, ignite_pet_burn_tx, learn_pet_book_tx, release_pet_tx, use_upgrade_pill_tx,
};

use game_core::{evaluate_pet_rating, migrate_legacy_traits_to_skills, PetInstance};
use game_data::{GameData, Grade};
use crate::db::{params, OptionalExtension, TursoTx as Transaction};
use shared_proto::{GameErrorCode, PetBurnSettlementItem, PetSnapshot};

use crate::db::{grade_str, now_unix_ms, parse_grade, Database, DbError};

pub struct LoadedPetRow {
    pub owner_char_id: u64,
    pub pet: PetInstance,
    pub loadout_slot: Option<u8>,
    pub locked_for_listing: bool,
    pub locked_for_commission: bool,
    pub version: i64,
}

pub struct ServerPetFusionResult {
    pub new_pet: PetSnapshot,
    pub consumed_ids: [u64; 2],
    pub silver_balance: u64,
}

pub struct ServerPetUpgradePillResult {
    pub pet_id: u64,
    pub from_skill_id: String,
    pub to_skill_id: String,
    pub old_grade: Grade,
    pub new_grade: Grade,
    pub new_rating_score: u16,
    pub remaining_pills: u32,
}

/// Parse persisted `skills_json` or migrate legacy `traits_json` deterministically.
pub fn resolve_pet_skills_from_row(
    data: &GameData,
    archetype_id: &str,
    traits_json: &str,
    skills_json: &str,
) -> (Vec<String>, Vec<String>) {
    let traits: Vec<String> = serde_json::from_str(traits_json).unwrap_or_default();
    let parsed_skills: Vec<String> = serde_json::from_str(skills_json).unwrap_or_default();
    if !parsed_skills.is_empty() {
        return (traits, parsed_skills);
    }
    let innate = data
        .pet(archetype_id)
        .and_then(|a| a.innate_special_skill.as_deref());
    let migrated = migrate_legacy_traits_to_skills(data, &traits, innate);
    (traits, migrated)
}

/// Load a non-destroyed pet row inside an active SQLite transaction with full v2 columns.
pub fn load_live_pet_in_tx(
    tx: &Transaction<'_>,
    data: &GameData,
    pet_id: u64,
) -> Result<LoadedPetRow, DbError> {
    let row = tx
        .query_row(
            "SELECT owner_char_id, archetype_id, name, grade, aptitude, traits_json,
                    skills_json, rating_score, generation, burn_active, burn_war_epoch,
                    loadout_slot, locked_for_listing, locked_for_commission, tradable, version, destroyed_epoch
             FROM character_pets WHERE pet_id = ?1",
            [pet_id as i64],
            |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? as u16,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)? as u16,
                    r.get::<_, i64>(8)? as u16,
                    r.get::<_, i64>(9)? != 0,
                    r.get::<_, Option<i64>>(10)?.map(|v| v as u32),
                    r.get::<_, Option<i64>>(11)?.map(|v| v as u8),
                    r.get::<_, i64>(12)? != 0,
                    r.get::<_, i64>(13)? != 0,
                    r.get::<_, i64>(14)? != 0,
                    r.get::<_, i64>(15)?,
                    r.get::<_, Option<i64>>(16)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| DbError::rejected(GameErrorCode::PetNotFound, "未找到该灵兽"))?;

    let (
        owner_char_id,
        archetype_id,
        name,
        g_str,
        aptitude,
        traits_json,
        skills_json,
        stored_score,
        generation,
        burn_active,
        burn_war_epoch,
        loadout_slot,
        locked_for_listing,
        locked_for_commission,
        tradable,
        version,
        destroyed_epoch,
    ) = row;

    if destroyed_epoch.is_some() {
        return Err(DbError::rejected(
            GameErrorCode::PetNotFound,
            "该灵兽已在世界级帮战中燃魂消失",
        ));
    }
    let arch = data
        .pet(&archetype_id)
        .ok_or_else(|| DbError::rejected(GameErrorCode::PetNotFound, "未知灵兽图鉴"))?;
    let grade = parse_grade(&g_str)?;
    let (traits, skills) = resolve_pet_skills_from_row(data, &archetype_id, &traits_json, &skills_json);
    let (breakdown, _) = evaluate_pet_rating(data, aptitude, &skills);
    let rating_score = if stored_score > 0 { stored_score } else { breakdown.total_score };

    Ok(LoadedPetRow {
        owner_char_id,
        pet: PetInstance {
            pet_id,
            archetype_id,
            name,
            role: arch.role,
            grade,
            aptitude,
            traits,
            skills,
            rating_score,
            rating_breakdown: breakdown,
            generation: generation.max(1),
            burn_active,
            burn_war_epoch,
            tradable: tradable && !burn_active,
        },
        loadout_slot,
        locked_for_listing,
        locked_for_commission,
        version,
    })
}

/// Persist a brand-new v2 `PetInstance` inside a transaction.
pub fn insert_pet_in_tx(
    tx: &Transaction<'_>,
    owner_char_id: u64,
    pet: &PetInstance,
    loadout_slot: Option<u8>,
    lineage_json: Option<&str>,
) -> Result<(), DbError> {
    let traits_json = serde_json::to_string(&pet.traits)?;
    let skills_json = serde_json::to_string(&pet.skills)?;
    let role_str = serde_json::to_value(pet.role)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "physical_burst".to_string());
    tx.execute(
        "INSERT INTO character_pets (
            pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
            traits_json, skills_json, rating_score, generation, lineage_json,
            burn_active, burn_war_epoch, loadout_slot, locked_for_listing, tradable, version, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, ?16, 1, ?17)",
        params![
            pet.pet_id as i64,
            owner_char_id as i64,
            pet.archetype_id,
            pet.name,
            role_str,
            grade_str(pet.grade),
            pet.aptitude as i64,
            traits_json,
            skills_json,
            pet.rating_score as i64,
            pet.generation as i64,
            lineage_json,
            if pet.burn_active { 1i64 } else { 0i64 },
            pet.burn_war_epoch.map(|e| e as i64),
            loadout_slot.map(|s| s as i64),
            if pet.tradable && !pet.burn_active { 1i64 } else { 0i64 },
            now_unix_ms()
        ],
    )?;
    Ok(())
}

/// Grant `count` Pet Upgrade Pills (`化灵丹`) to `char_id` atomically.
pub fn grant_pet_upgrade_pills(db: &Database, char_id: u64, count: u32) -> Result<u32, DbError> {
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE characters SET pet_upgrade_pills = pet_upgrade_pills + ?1, version = version + 1
             WHERE char_id = ?2",
            params![count as i64, char_id as i64],
        )?;
        let total: i64 = tx.query_row(
            "SELECT pet_upgrade_pills FROM characters WHERE char_id = ?1",
            [char_id as i64],
            |r| r.get(0),
        )?;
        Ok(total as u32)
    })
}

/// Grant `count` low pet skill books (`低级灵诀`) of `skill_id` to `char_id` atomically.
pub fn grant_pet_skill_book(
    db: &Database,
    char_id: u64,
    skill_id: &str,
    count: u32,
) -> Result<u32, DbError> {
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO character_pet_books (char_id, skill_id, count) VALUES (?1, ?2, ?3)
             ON CONFLICT(char_id, skill_id) DO UPDATE SET count = count + excluded.count",
            params![char_id as i64, skill_id, count as i64],
        )?;
        let total: i64 = tx.query_row(
            "SELECT count FROM character_pet_books WHERE char_id = ?1 AND skill_id = ?2",
            params![char_id as i64, skill_id],
            |r| r.get(0),
        )?;
        Ok(total as u32)
    })
}

/// Grant a pre-built v2 `PetInstance` directly into DB (for activity drops & tests).
pub fn grant_pet(db: &Database, owner_char_id: u64, pet: &PetInstance) -> Result<(), DbError> {
    db.with_immediate_tx(|tx| insert_pet_in_tx(tx, owner_char_id, pet, None, None))
}

/// Atomic World Guild War burned-pet destruction pass (executed inside `war_settlement` TX).
/// Scans ALL non-destroyed burned pets (`burn_war_epoch <= war_epoch`) across loadout/bag/market!
pub fn settle_war_epoch_burned_pets_in_tx(
    tx: &Transaction<'_>,
    war_epoch: u32,
    now: i64,
) -> Result<(u32, Vec<PetBurnSettlementItem>), DbError> {
    let mut stmt = tx.prepare(
        "SELECT pet_id, owner_char_id, name, grade, locked_for_listing, version
         FROM character_pets
         WHERE burn_active = 1 AND destroyed_epoch IS NULL AND COALESCE(burn_war_epoch, 0) <= ?1",
    )?;
    let rows = stmt
        .query_map([war_epoch as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)? != 0,
                r.get::<_, i64>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut destroyed_count = 0u32;
    let mut settled = Vec::with_capacity(rows.len());
    for (pet_id, owner_cid, pet_name, g_str, was_listed, ver) in rows {
        tx.execute(
            "UPDATE character_pets
             SET destroyed_epoch = ?1, loadout_slot = NULL, locked_for_listing = 0,
                 tradable = 0, version = version + 1, updated_at = ?2
             WHERE pet_id = ?3 AND version = ?4",
            params![war_epoch as i64, now, pet_id, ver],
        )?;
        if was_listed {
            tx.execute(
                "UPDATE market_listings
                 SET status = 'destroyed', version = version + 1, settled_at = ?1
                 WHERE item_type = 'pet' AND item_ref_id = ?2 AND status = 'active'",
                params![now, pet_id],
            )?;
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('war_pet_burn_destroyed', ?1, ?2, ?3, ?4)",
            params![owner_cid, pet_id, format!(r#"{{"war_epoch":{war_epoch}}}"#), now],
        )?;
        destroyed_count += 1;
        settled.push(PetBurnSettlementItem {
            pet_id: pet_id as u64,
            owner_char_id: owner_cid as u64,
            pet_name,
            grade: parse_grade(&g_str).unwrap_or(Grade::Ding),
            destroyed: true,
        });
    }
    Ok((destroyed_count, settled))
}
