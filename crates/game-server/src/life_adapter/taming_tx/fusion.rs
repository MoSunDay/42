//! ACID executor for Beast Taming Pet Fusion (`百兽炼妖·合宠`).

use game_core::pets::build_rated_pet;
use game_data::GameData;
use shared_proto::{GameErrorCode, WireLifeActionKind};
use xianlife::craft::beast_taming::execute_tame_fuse_pets;
use xianlife::ports::CraftContext;

use crate::db::{grade_str, now_unix_ms, params, Database, DbError, EntityDomainTag, TursoTx};
use crate::life_adapter::craft_tx::{debit_silver_in_tx, read_silver_in_tx, LifeActionExecResult};
use crate::life_adapter::profile::build_life_profile_view_in_tx;
use crate::life_adapter::taming_tx::load_taming_pet_in_tx;
use crate::life_adapter::{
    cached_life_spec, compute_live_bonus_in_tx, load_full_life_profile_in_tx, map_life_err,
    save_life_profile_in_tx,
};
use crate::pet_service::insert_pet_in_tx;

/// Execute Pet Fusion (`百兽炼妖`) inside an open ACID transaction.
#[allow(clippy::too_many_arguments)]
pub fn execute_tame_fuse_pets_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    crafter_char_id: u64,
    pet_owner_char_id: u64,
    payer_char_id: u64,
    main_pet_id: u64,
    sub_pet_id: u64,
    is_commission: bool,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let (profile, crafter_name, version) =
        load_full_life_profile_in_tx(tx, spec, crafter_char_id, now_ms)?;
    let bonus = compute_live_bonus_in_tx(tx, spec, &profile)?;

    let main_loaded = load_taming_pet_in_tx(tx, data, main_pet_id)?;
    let sub_loaded = load_taming_pet_in_tx(tx, data, sub_pet_id)?;
    if main_loaded.owner_char_id != pet_owner_char_id || sub_loaded.owner_char_id != pet_owner_char_id
    {
        return Err(DbError::rejected(
            GameErrorCode::PetNotFound,
            "主副灵兽必须均归属目标角色",
        ));
    }
    if main_loaded.locked_for_listing || sub_loaded.locked_for_listing {
        return Err(DbError::rejected(
            GameErrorCode::ItemLockedInTrade,
            "交易挂单锁定中的灵兽禁止炼妖",
        ));
    }

    let silver = read_silver_in_tx(tx, payer_char_id)?;
    let new_pet_id = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
    let ctx = CraftContext {
        crafter_profile: profile,
        crafter_name,
        bonus,
        is_commission,
        seed,
    };
    let outcome = execute_tame_fuse_pets(
        spec,
        data,
        &ctx,
        new_pet_id,
        &main_loaded.snapshot,
        &sub_loaded.snapshot,
        silver,
    )
    .map_err(map_life_err)?;

    debit_silver_in_tx(tx, payer_char_id, outcome.silver_spent)?;
    for (pid, ver) in [
        (main_pet_id, main_loaded.version),
        (sub_pet_id, sub_loaded.version),
    ] {
        let del = tx.execute(
            "DELETE FROM character_pets
             WHERE pet_id = ?1 AND owner_char_id = ?2 AND locked_for_listing = 0
               AND burn_active = 0 AND destroyed_epoch IS NULL AND version = ?3",
            params![pid as i64, pet_owner_char_id as i64, ver],
        )?;
        if del != 1 {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "炼妖双亲并发版本冲突，已原子回滚",
            ));
        }
    }

    let offspring_inst = build_rated_pet(
        data,
        outcome.offspring.pet_id,
        &outcome.offspring.archetype_id,
        outcome.offspring.aptitude,
        outcome.offspring.skills.clone(),
        outcome.offspring.generation,
    )
    .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
    let lineage_json = serde_json::to_string(&outcome.lineage)?;
    insert_pet_in_tx(
        tx,
        pet_owner_char_id,
        &offspring_inst,
        None,
        Some(&lineage_json),
    )?;

    save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES ('life_tame_fuse_pets', ?1, ?2, ?3, ?4, ?5)",
        params![
            crafter_char_id as i64,
            pet_owner_char_id as i64,
            outcome.offspring.pet_id as i64,
            format!(
                r#"{{"lineage":{},"skills":{},"aptitude":{},"grade":"{}","vigor":{},"score":{},"commission":{}}}"#,
                lineage_json,
                outcome.offspring.skills.len(),
                outcome.offspring.aptitude,
                grade_str(outcome.offspring.grade),
                outcome.vigor_spent,
                outcome.score_gained,
                is_commission
            ),
            now_ms
        ],
    )?;

    let next_view = build_life_profile_view_in_tx(tx, data, crafter_char_id, now_ms)?;
    Ok(LifeActionExecResult {
        action: WireLifeActionKind::TameFusePets,
        vigor_spent: outcome.vigor_spent,
        score_gained: outcome.score_gained,
        bonus_bps_applied: outcome.bonus_bps_applied,
        result_grade: Some(outcome.offspring.grade),
        created_uid: Some(outcome.offspring.pet_id),
        output_item_def_id: Some(outcome.offspring.archetype_id),
        output_quantity: 1,
        double_yield_triggered: outcome.offspring.skills.len() >= 6,
        summary: format!(
            "百兽炼妖成灵：{}（{}技 天资 {} {}品），获得御灵积分 +{}",
            offspring_inst.name,
            outcome.offspring.skills.len(),
            outcome.offspring.aptitude,
            outcome.offspring.grade.zh_name(),
            outcome.score_gained
        ),
        profile: next_view,
    })
}

/// Standalone self-taming transaction for Pet Fusion.
pub fn execute_tame_fuse_pets_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    main_pet_id: u64,
    sub_pet_id: u64,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    db.with_immediate_tx(|tx| {
        execute_tame_fuse_pets_in_tx(
            tx,
            data,
            char_id,
            char_id,
            char_id,
            main_pet_id,
            sub_pet_id,
            false,
            seed,
        )
    })
}
