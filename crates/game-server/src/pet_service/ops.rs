//! Authoritative ACID Pet System v2 mutation transactions:
//! Fusion (`<= 9` skills), Upgrade Pill (`化灵丹`), Low Skill Book (`低级灵诀`), Burn (`燃魂`), Release.

use game_core::{
    apply_skill_upgrade_pill, fuse_pets, ignite_pet_burn, learn_low_pet_book, DeterministicRng,
};
use game_data::{GameData, Grade};
use crate::db::{params, OptionalExtension};
use shared_proto::GameErrorCode;

use crate::db::{grade_str, now_unix_ms, Database, DbError, EntityDomainTag};

use super::{
    insert_pet_in_tx, load_live_pet_in_tx, ServerPetFusionResult, ServerPetUpgradePillResult,
};

/// ACID Pet Fusion: consumes both parents + silver under optimistic version locks and spawns 1 rated offspring.
pub fn fuse_pets_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    main_pet_id: u64,
    sub_pet_id: u64,
    seed: u64,
) -> Result<ServerPetFusionResult, DbError> {
    db.with_immediate_tx(|tx| {
        let main_row = load_live_pet_in_tx(tx, data, main_pet_id)?;
        let sub_row = load_live_pet_in_tx(tx, data, sub_pet_id)?;
        if main_row.owner_char_id != char_id || sub_row.owner_char_id != char_id {
            return Err(DbError::rejected(GameErrorCode::PetNotFound, "主副灵兽必须均归属当前角色"));
        }
        if main_row.locked_for_listing || sub_row.locked_for_listing || main_row.locked_for_commission || sub_row.locked_for_commission {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "交易挂单锁定中的灵兽不可合宠"));
        }
        let silver_i64: i64 = tx.query_row(
            "SELECT silver FROM characters WHERE char_id = ?1",
            [char_id as i64],
            |r| r.get(0),
        )?;
        let mut silver = silver_i64 as u64;
        let new_pet_id = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
        let mut rng = DeterministicRng::new(seed ^ new_pet_id.wrapping_mul(0x9E37_79B9));
        let outcome = fuse_pets(data, new_pet_id, &main_row.pet, &sub_row.pet, &mut silver, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let silver_upd = tx.execute(
            "UPDATE characters SET silver = ?1, version = version + 1 WHERE char_id = ?2 AND silver >= ?3",
            params![silver as i64, char_id as i64, outcome.silver_spent as i64],
        )?;
        if silver_upd != 1 {
            return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "合宠银两扣款冲突"));
        }
        for (pid, ver) in [(main_pet_id, main_row.version), (sub_pet_id, sub_row.version)] {
            let del = tx.execute(
                "DELETE FROM character_pets
                 WHERE pet_id = ?1 AND owner_char_id = ?2 AND locked_for_listing = 0
                   AND burn_active = 0 AND destroyed_epoch IS NULL AND version = ?3",
                params![pid as i64, char_id as i64, ver],
            )?;
            if del != 1 {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "合宠并发版本冲突，已原子回滚"));
            }
        }
        let lineage_json = serde_json::to_string(&outcome.lineage)?;
        insert_pet_in_tx(tx, char_id, &outcome.offspring, None, Some(&lineage_json))?;
        let now = now_unix_ms();
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('pet_fusion', ?1, ?2, ?3, ?4)",
            params![char_id as i64, outcome.offspring.pet_id as i64, lineage_json, now],
        )?;
        let snap = outcome
            .offspring
            .to_snapshot(data, None)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        Ok(ServerPetFusionResult {
            new_pet: snap,
            consumed_ids: [main_pet_id, sub_pet_id],
            silver_balance: silver,
        })
    })
}

/// ACID Pet Upgrade Pill (`化灵丹`): promotes 1 random Low skill -> High; rolls back cleanly if none left.
pub fn use_upgrade_pill_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    pet_id: u64,
    seed: u64,
) -> Result<ServerPetUpgradePillResult, DbError> {
    db.with_immediate_tx(|tx| {
        let mut loaded = load_live_pet_in_tx(tx, data, pet_id)?;
        if loaded.owner_char_id != char_id {
            return Err(DbError::rejected(GameErrorCode::PetNotFound, "未拥有该灵兽"));
        }
        if loaded.locked_for_listing || loaded.locked_for_commission {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "交易锁定中的灵兽不可服用化灵丹"));
        }
        let mut pills: u32 = tx.query_row(
            "SELECT pet_upgrade_pills FROM characters WHERE char_id = ?1",
            [char_id as i64],
            |r| Ok(r.get::<_, i64>(0)? as u32),
        )?;
        let mut rng = DeterministicRng::new(seed ^ pet_id.wrapping_mul(131));
        let out = apply_skill_upgrade_pill(data, &mut loaded.pet, &mut pills, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let c_upd = tx.execute(
            "UPDATE characters SET pet_upgrade_pills = ?1, version = version + 1
             WHERE char_id = ?2 AND pet_upgrade_pills >= 1",
            params![pills as i64, char_id as i64],
        )?;
        if c_upd != 1 {
            return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "化灵丹不足"));
        }
        let skills_json = serde_json::to_string(&loaded.pet.skills)?;
        let now = now_unix_ms();
        let p_upd = tx.execute(
            "UPDATE character_pets
             SET skills_json = ?1, grade = ?2, rating_score = ?3, tradable = ?4, version = version + 1, updated_at = ?5
             WHERE pet_id = ?6 AND version = ?7",
            params![
                skills_json,
                grade_str(loaded.pet.grade),
                loaded.pet.rating_score as i64,
                if loaded.pet.tradable && !loaded.pet.burn_active { 1i64 } else { 0i64 },
                now,
                pet_id as i64,
                loaded.version
            ],
        )?;
        if p_upd != 1 {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "化灵丹并发写入冲突"));
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('pet_upgrade_pill', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                pet_id as i64,
                format!(r#"{{"from":"{}","to":"{}","score":{}}}"#, out.from_skill_id, out.to_skill_id, out.new_rating_score),
                now
            ],
        )?;
        Ok(ServerPetUpgradePillResult {
            pet_id,
            from_skill_id: out.from_skill_id,
            to_skill_id: out.to_skill_id,
            old_grade: out.old_grade,
            new_grade: out.new_grade,
            new_rating_score: out.new_rating_score,
            remaining_pills: pills,
        })
    })
}

/// ACID Low Pet Skill Book (`低级灵诀`) learning / padding.
pub fn learn_pet_book_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    pet_id: u64,
    skill_id: &str,
    seed: u64,
) -> Result<(), DbError> {
    db.with_immediate_tx(|tx| {
        let mut loaded = load_live_pet_in_tx(tx, data, pet_id)?;
        if loaded.owner_char_id != char_id {
            return Err(DbError::rejected(GameErrorCode::PetNotFound, "未拥有该灵兽"));
        }
        if loaded.locked_for_listing || loaded.locked_for_commission || loaded.pet.burn_active {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "锁定或燃魂状态灵兽不可打书"));
        }
        let mut count: u32 = tx
            .query_row(
                "SELECT count FROM character_pet_books WHERE char_id = ?1 AND skill_id = ?2",
                params![char_id as i64, skill_id],
                |r| Ok(r.get::<_, i64>(0)? as u32),
            )
            .optional()?
            .unwrap_or(0);
        let mut rng = DeterministicRng::new(seed ^ pet_id.wrapping_mul(313));
        learn_low_pet_book(data, &mut loaded.pet, skill_id, &mut count, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        tx.execute(
            "UPDATE character_pet_books SET count = ?1 WHERE char_id = ?2 AND skill_id = ?3 AND count >= 1",
            params![count as i64, char_id as i64, skill_id],
        )?;
        let skills_json = serde_json::to_string(&loaded.pet.skills)?;
        let now = now_unix_ms();
        let upd = tx.execute(
            "UPDATE character_pets
             SET skills_json = ?1, grade = ?2, rating_score = ?3, tradable = ?4, version = version + 1, updated_at = ?5
             WHERE pet_id = ?6 AND version = ?7",
            params![
                skills_json,
                grade_str(loaded.pet.grade),
                loaded.pet.rating_score as i64,
                if loaded.pet.tradable { 1i64 } else { 0i64 },
                now,
                pet_id as i64,
                loaded.version
            ],
        )?;
        if upd != 1 {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "打书并发冲突"));
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('pet_learn_book', ?1, ?2, ?3, ?4)",
            params![char_id as i64, pet_id as i64, format!(r#"{{"skill_id":"{skill_id}"}}"#), now],
        )?;
        Ok(())
    })
}

/// ACID Pet Burn (`燃魂`): double-confirmed +10% all 7 base stats, locked against trade/fusion/wash/release.
pub fn ignite_pet_burn_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    pet_id: u64,
    current_war_epoch: u32,
    confirmed: bool,
) -> Result<(), DbError> {
    db.with_immediate_tx(|tx| {
        let mut loaded = load_live_pet_in_tx(tx, data, pet_id)?;
        if loaded.owner_char_id != char_id {
            return Err(DbError::rejected(GameErrorCode::PetNotFound, "未拥有该灵兽"));
        }
        if loaded.locked_for_listing || loaded.locked_for_commission {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "挂单中的灵兽不可开启燃魂"));
        }
        ignite_pet_burn(data, &mut loaded.pet, current_war_epoch, confirmed)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let now = now_unix_ms();
        let upd = tx.execute(
            "UPDATE character_pets
             SET burn_active = 1, burn_war_epoch = ?1, tradable = 0, version = version + 1, updated_at = ?2
             WHERE pet_id = ?3 AND burn_active = 0 AND locked_for_listing = 0 AND destroyed_epoch IS NULL AND version = ?4",
            params![current_war_epoch as i64, now, pet_id as i64, loaded.version],
        )?;
        if upd != 1 {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "燃魂状态并发冲突"));
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('pet_burn_ignited', ?1, ?2, ?3, ?4)",
            params![char_id as i64, pet_id as i64, format!(r#"{{"war_epoch":{current_war_epoch}}}"#), now],
        )?;
        Ok(())
    })
}

/// ACID Pet Release: rejects burned or market-locked pets; refunds wash pills by composite grade.
pub fn release_pet_tx(db: &Database, data: &GameData, char_id: u64, pet_id: u64) -> Result<u32, DbError> {
    db.with_immediate_tx(|tx| {
        let loaded = load_live_pet_in_tx(tx, data, pet_id)?;
        if loaded.owner_char_id != char_id {
            return Err(DbError::rejected(GameErrorCode::PetNotFound, "未拥有该灵兽"));
        }
        if loaded.locked_for_listing || loaded.locked_for_commission {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "交易挂单中的灵兽不可放生"));
        }
        if loaded.pet.burn_active {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "已开启燃魂燃烧的灵兽已锁定，不可放生返丹"));
        }
        let del = tx.execute(
            "DELETE FROM character_pets WHERE pet_id = ?1 AND owner_char_id = ?2 AND burn_active = 0 AND version = ?3",
            params![pet_id as i64, char_id as i64, loaded.version],
        )?;
        if del != 1 {
            return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "放生并发冲突"));
        }
        let gained: u32 = match loaded.pet.grade {
            Grade::Wu | Grade::Ding => 1,
            Grade::Bing => 3,
            Grade::Yi => 6,
            Grade::Jia => 12,
        };
        tx.execute(
            "UPDATE characters SET wash_pills = wash_pills + ?1, version = version + 1 WHERE char_id = ?2",
            params![gained as i64, char_id as i64],
        )?;
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('pet_released', ?1, ?2, ?3, ?4)",
            params![char_id as i64, pet_id as i64, format!(r#"{{"wash_pills_gained":{gained}}}"#), now_unix_ms()],
        )?;
        Ok(gained)
    })
}
