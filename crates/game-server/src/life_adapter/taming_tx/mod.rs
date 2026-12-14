//! Single-transaction ACID executors for Beast Taming (`御灵铭书·打书` & `百兽炼妖·合宠`),
//! split by responsibility (`<= 400` lines/file).

pub mod book;
pub mod fusion;

pub use book::{execute_tame_learn_book_in_tx, execute_tame_learn_book_tx};
pub use fusion::{execute_tame_fuse_pets_in_tx, execute_tame_fuse_pets_tx};

use game_data::GameData;
use xianlife::craft::pet_rating_util::TamingPetSnapshot;

use crate::db::{params, DbError, OptionalExtension, TursoTx};
use crate::pet_service::load_live_pet_in_tx;

pub(crate) struct LoadedTamingPet {
    pub owner_char_id: u64,
    pub snapshot: TamingPetSnapshot,
    pub locked_for_listing: bool,
    pub version: i64,
}

pub(crate) fn load_taming_pet_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    pet_id: u64,
) -> Result<LoadedTamingPet, DbError> {
    let loaded = load_live_pet_in_tx(tx, data, pet_id)?;
    let locked_for_commission: bool = tx
        .query_row(
            "SELECT locked_for_commission FROM character_pets WHERE pet_id = ?1",
            params![pet_id as i64],
            |r| Ok(r.get::<_, i64>(0)? != 0),
        )
        .optional()?
        .unwrap_or(false);
    Ok(LoadedTamingPet {
        owner_char_id: loaded.owner_char_id,
        snapshot: TamingPetSnapshot {
            pet_id: loaded.pet.pet_id,
            archetype_id: loaded.pet.archetype_id,
            aptitude: loaded.pet.aptitude,
            skills: loaded.pet.skills,
            grade: loaded.pet.grade,
            rating_score: loaded.pet.rating_score,
            generation: loaded.pet.generation,
            burn_active: loaded.pet.burn_active,
            locked_for_commission,
        },
        locked_for_listing: loaded.locked_for_listing,
        version: loaded.version,
    })
}

/// Read available low-tier skill book count (unified bag stacks first, legacy table fallback).
pub(crate) fn available_pet_book_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    low_skill_id: &str,
) -> Result<(u32, Option<String>), DbError> {
    if let Some(def) = data.items.for_pet_book_skill(low_skill_id) {
        let bag_cnt: i64 = tx.query_row(
            "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks
             WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2",
            params![char_id as i64, def.id.as_str()],
            |r| r.get(0),
        )?;
        if bag_cnt > 0 {
            return Ok((bag_cnt as u32, Some(def.id.as_str().to_string())));
        }
    }
    let legacy_cnt: i64 = tx
        .query_row(
            "SELECT count FROM character_pet_books WHERE char_id = ?1 AND skill_id = ?2",
            params![char_id as i64, low_skill_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok((legacy_cnt.max(0) as u32, None))
}
