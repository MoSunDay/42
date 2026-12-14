//! Pure-functional Wanderer Creation (`素白中衣 · 散修`), Custom Appearance Persistence,
//! and In-Game Four-Sect Initiation (`SelectSect`) service logic.

use game_core::{generate_pet, ArtifactInstance, DeterministicRng};
use game_data::{ClassId, GameData, Grade};
use crate::db::params;
use shared_proto::{
    base_hero_asset_for_gender, default_appearance_for_class, sanitize_hero_appearance,
    CharSnapshot, GameErrorCode, HeroAppearance,
};

use crate::auth::{class_id_to_str, AuthCharService};
use crate::db::EntityDomainTag;
use crate::db::{now_unix_ms, Database, DbError};

/// Parse persisted `appearance_json`, falling back cleanly to legacy class default when empty.
pub fn parse_stored_appearance(raw_json: &str, class_id: ClassId) -> HeroAppearance {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return default_appearance_for_class(class_id);
    }
    serde_json::from_str::<HeroAppearance>(trimmed)
        .map(|a| sanitize_hero_appearance(&a))
        .unwrap_or_else(|_| default_appearance_for_class(class_id))
}

/// Resolve the base 3D blueprint ID for a character:
/// - Characters with custom appearance (`!appearance_json.is_empty()`) or un-sected wanderers
///   ALWAYS use their chosen gender's plain white under-robe base body (`hero_plain_male` / `hero_plain_female`),
///   so pledging a sect later preserves their gender, hairstyle, and face sculpting!
/// - Legacy characters created via `CreateChar` keep their original class hero blueprint.
pub fn resolve_hero_asset_id(
    sect_chosen: bool,
    appearance_json: &str,
    class_id: ClassId,
    appearance: &HeroAppearance,
    data: &GameData,
) -> String {
    if !sect_chosen || !appearance_json.trim().is_empty() {
        return base_hero_asset_for_gender(appearance.gender).to_string();
    }
    data.class(class_id)
        .map(|c| c.hero_asset_id.clone())
        .unwrap_or_else(|| base_hero_asset_for_gender(appearance.gender).to_string())
}

/// Create a new un-sected plain-robed wanderer (`sect_chosen = false`) with custom gender,
/// hairstyle, and 3D face sculpting. Sect (`ClassId`) is chosen later inside the game world.
pub fn create_wanderer(
    db: &Database,
    data: &GameData,
    account_id: u64,
    char_name: &str,
    appearance: &HeroAppearance,
) -> Result<(u64, CharSnapshot), DbError> {
    let char_name = char_name.trim();
    let char_len = char_name.chars().count();
    if char_len == 0 || char_len > 16 || char_name.len() > 48 {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            "道号需为 1~16 个字符",
        ));
    }
    let clean_appearance = sanitize_hero_appearance(appearance);
    let appearance_json = serde_json::to_string(&clean_appearance)?;

    let char_id = db.with_immediate_tx(|tx| {
        let existing: i64 = tx.query_row(
            "SELECT COUNT(1) FROM characters WHERE account_id = ?1",
            [account_id as i64],
            |r| r.get(0),
        )?;
        if existing > 0 {
            return Err(DbError::rejected(
                GameErrorCode::CharacterAlreadyExists,
                "该账号已创建过角色，请重新登录进入仙域",
            ));
        }
        let name_taken: i64 = tx.query_row(
            "SELECT COUNT(1) FROM characters WHERE name = ?1",
            [char_name],
            |r| r.get(0),
        )?;
        if name_taken > 0 {
            return Err(DbError::rejected(
                GameErrorCode::CharacterAlreadyExists,
                format!("道号「{char_name}」已被其他道友使用，请换一个道号"),
            ));
        }

        let now = now_unix_ms();
        tx.execute(
            "INSERT INTO characters (
                account_id, name, class_id, sect_chosen, appearance_json,
                talents_json, map_id, pos_x, pos_y, silver, created_at
             ) VALUES (?1, ?2, 'tianjian', 0, ?3, '[]', 'M01', 10, 10, 100000, ?4)",
            params![account_id as i64, char_name, appearance_json, now],
        )?;
        let cid = tx.last_insert_rowid();

        let mut rng = DeterministicRng::new((cid as u64).wrapping_mul(0x9E37_79B9) ^ 0x51A7);

        // 1. Plain white under-robe (ZERO pre-minted outer gear!) + starter crafting materials
        let starter_mats = crate::equip_forge::starter_material_bundle();
        crate::db::tx_grant_crafting_materials_in_tx(tx, cid, &starter_mats)?;

        // 2. Grant 2 starter Ding-grade tactical artifacts
        for (slot_idx, art_id) in ["art_chengfeng_seal", "art_hanyu_pendant"]
            .into_iter()
            .enumerate()
        {
            let item_id = tx.next_item_uid(EntityDomainTag::Artifact)?.raw();
            let inst = ArtifactInstance::new(data, item_id, art_id, Grade::Ding, 4)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            tx.execute(
                "INSERT INTO character_artifacts (
                    item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                    equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
                 ) VALUES (?1, ?2, ?3, 'Ding', ?4, ?5, ?6, 0, 0, 0, 1, ?7)",
                params![
                    item_id as i64,
                    cid,
                    inst.artifact_id,
                    inst.charges as i64,
                    inst.max_charges as i64,
                    slot_idx as i64,
                    now
                ],
            )?;
        }

        // 3. Grant 1 starter Ding-grade 云灵团 pet in loadout slot 0
        let pet_id = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
        let pet = generate_pet(data, pet_id, "pet_yunling", Grade::Ding, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        let traits_json = serde_json::to_string(&pet.traits)?;
        let skills_json = serde_json::to_string(&pet.skills)?;
        tx.execute(
            "INSERT INTO character_pets (
                pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                traits_json, skills_json, rating_score, generation,
                loadout_slot, locked_for_listing, tradable, version, updated_at
             ) VALUES (?1, ?2, ?3, ?4, 'speed_support', 'Ding', ?5, ?6, ?7, ?8, 1, 0, 0, 0, 1, ?9)",
            params![
                pet_id as i64,
                cid,
                pet.archetype_id,
                pet.name,
                pet.aptitude as i64,
                traits_json,
                skills_json,
                pet.rating_score as i64,
                now
            ],
        )?;

        // 4. Grant starter medicines
        for med_id in ["med_heal_c", "med_mp_c"] {
            tx.execute(
                "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                 VALUES (?1, 'medicine', ?2, 'Ding', 10, 0)",
                params![cid, med_id],
            )?;
        }

        // 5. Grant 1× bound newbie registration starter gift box (`初入仙途迎新礼包`):
        //    opening grants a full 6-slot bound Wu outfit + 2 full-charge (30/30) tactical artifacts.
        crate::inventory::tx_grant_items(
            tx,
            data,
            cid as u64,
            &[crate::inventory::ItemGrant::bound("box_newbie_starter_gift", 1)],
            "newbie_starter_gift",
        )?;

        Ok(cid as u64)
    })?;

    let snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    Ok((char_id, snap))
}

/// Pledge allegiance to one of the Four Sects in-game (one-time transition `sect_chosen: 0 -> 1`).
/// Preserves the character's custom gender, hairstyle, face sculpting, and all equipped items!
pub fn select_sect_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    class_id: ClassId,
) -> Result<CharSnapshot, DbError> {
    if data.class(class_id).is_none() {
        return Err(DbError::rejected(
            GameErrorCode::BadRequest,
            "未知仙门，无法拜师",
        ));
    }
    db.with_immediate_tx(|tx| {
        let row: Option<(i64, i64)> = tx
            .query_row(
                "SELECT sect_chosen, version FROM characters WHERE char_id = ?1",
                [char_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let Some((sect_chosen, version)) = row else {
            return Err(DbError::rejected(
                GameErrorCode::CharacterNotFound,
                "角色不存在",
            ));
        };
        if sect_chosen != 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "你已拜入仙门，不可重复择宗",
            ));
        }
        let updated = tx.execute(
            "UPDATE characters
             SET class_id = ?1, sect_chosen = 1, talents_json = '[]', version = version + 1
             WHERE char_id = ?2 AND version = ?3 AND sect_chosen = 0",
            params![class_id_to_str(class_id), char_id as i64, version],
        )?;
        if updated != 1 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "门派状态已变更，请重试",
            ));
        }
        Ok(())
    })?;

    AuthCharService::build_char_snapshot(db, data, char_id)
}

/// Sanitize and persist updated character gender/hair/face appearance in SQLite.
pub fn update_appearance_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    appearance: &HeroAppearance,
) -> Result<CharSnapshot, DbError> {
    let clean = sanitize_hero_appearance(appearance);
    let appearance_json = serde_json::to_string(&clean)?;
    db.with_immediate_tx(|tx| {
        let updated = tx.execute(
            "UPDATE characters SET appearance_json = ?1, version = version + 1 WHERE char_id = ?2",
            params![appearance_json, char_id as i64],
        )?;
        if updated != 1 {
            return Err(DbError::rejected(
                GameErrorCode::CharacterNotFound,
                "角色不存在",
            ));
        }
        Ok(())
    })?;

    AuthCharService::build_char_snapshot(db, data, char_id)
}
