//! ACID executor for Beast Taming Pet Book Learning (`御灵铭书·打书`).

use game_data::GameData;
use shared_proto::{GameErrorCode, WireLifeActionKind};
use xianlife::craft::beast_taming::execute_tame_learn_book;
use xianlife::ports::CraftContext;

use crate::db::{grade_str, now_unix_ms, params, Database, DbError, TursoTx};
use crate::inventory::{tx_consume_items, ItemCost};
use crate::life_adapter::craft_tx::{debit_silver_in_tx, read_silver_in_tx, LifeActionExecResult};
use crate::life_adapter::profile::build_life_profile_view_in_tx;
use crate::life_adapter::taming_tx::{available_pet_book_in_tx, load_taming_pet_in_tx};
use crate::life_adapter::{
    cached_life_spec, compute_live_bonus_in_tx, load_full_life_profile_in_tx, map_life_err,
    save_life_profile_in_tx,
};

/// Execute Pet Book Learning (`御灵铭书`) inside an open ACID transaction.
#[allow(clippy::too_many_arguments)]
pub fn execute_tame_learn_book_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    crafter_char_id: u64,
    pet_owner_char_id: u64,
    payer_char_id: u64,
    pet_id: u64,
    low_skill_id: &str,
    protected_skill_id: Option<&str>,
    is_commission: bool,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let (profile, crafter_name, version) =
        load_full_life_profile_in_tx(tx, spec, crafter_char_id, now_ms)?;
    let bonus = compute_live_bonus_in_tx(tx, spec, &profile)?;

    let loaded_pet = load_taming_pet_in_tx(tx, data, pet_id)?;
    if loaded_pet.owner_char_id != pet_owner_char_id {
        return Err(DbError::rejected(GameErrorCode::PetNotFound, "灵兽归属不匹配"));
    }
    if loaded_pet.locked_for_listing {
        return Err(DbError::rejected(
            GameErrorCode::ItemLockedInTrade,
            "交易挂单锁定中的灵兽禁止打书",
        ));
    }

    let silver = read_silver_in_tx(tx, payer_char_id)?;
    let (book_count, stack_def_id) =
        available_pet_book_in_tx(tx, data, payer_char_id, low_skill_id)?;

    let ctx = CraftContext {
        crafter_profile: profile,
        crafter_name,
        bonus,
        is_commission,
        seed,
    };
    let outcome = execute_tame_learn_book(
        spec,
        data,
        &ctx,
        &loaded_pet.snapshot,
        low_skill_id,
        protected_skill_id,
        silver,
        book_count,
    )
    .map_err(map_life_err)?;

    debit_silver_in_tx(tx, payer_char_id, outcome.silver_spent)?;
    if let Some(def_id) = stack_def_id {
        tx_consume_items(
            tx,
            data,
            payer_char_id,
            &[ItemCost::bag(def_id, 1)],
            "life_tame_learn_book",
        )?;
    } else {
        let book_upd = tx.execute(
            "UPDATE character_pet_books SET count = count - 1
             WHERE char_id = ?1 AND skill_id = ?2 AND count >= 1",
            params![payer_char_id as i64, low_skill_id],
        )?;
        if book_upd != 1 {
            return Err(DbError::rejected(
                GameErrorCode::InsufficientCurrency,
                "灵诀扣除冲突",
            ));
        }
    }

    let skills_json = serde_json::to_string(&outcome.next_pet.skills)?;
    let tradable_i64 = if outcome.next_pet.grade.is_tradable() {
        1i64
    } else {
        0i64
    };
    let pet_upd = tx.execute(
        "UPDATE character_pets
         SET skills_json = ?1, grade = ?2, rating_score = ?3, tradable = ?4,
             version = version + 1, updated_at = ?5
         WHERE pet_id = ?6 AND owner_char_id = ?7 AND version = ?8
           AND burn_active = 0 AND locked_for_listing = 0",
        params![
            skills_json,
            grade_str(outcome.next_pet.grade),
            outcome.next_pet.rating_score as i64,
            tradable_i64,
            now_ms,
            pet_id as i64,
            pet_owner_char_id as i64,
            loaded_pet.version
        ],
    )?;
    if pet_upd != 1 {
        return Err(DbError::rejected(
            GameErrorCode::ItemLockedInTrade,
            "打书并发版本冲突，已原子回滚",
        ));
    }

    save_life_profile_in_tx(tx, &outcome.next_profile, version, now_ms)?;
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
         VALUES ('life_tame_learn_book', ?1, ?2, ?3, ?4, ?5)",
        params![
            crafter_char_id as i64,
            pet_owner_char_id as i64,
            pet_id as i64,
            format!(
                r#"{{"learned":"{}","replaced":{},"opened":{},"preserved_guard":{},"vigor":{},"score":{},"commission":{}}}"#,
                outcome.learned_skill_id,
                serde_json::to_string(&outcome.replaced_skill_id)?,
                outcome.opened_new_slot,
                outcome.preserved_protected_skill,
                outcome.vigor_spent,
                outcome.score_gained,
                is_commission
            ),
            now_ms
        ],
    )?;

    let next_view = build_life_profile_view_in_tx(tx, data, crafter_char_id, now_ms)?;
    Ok(LifeActionExecResult {
        action: WireLifeActionKind::TameLearnBook,
        vigor_spent: outcome.vigor_spent,
        score_gained: outcome.score_gained,
        bonus_bps_applied: outcome.bonus_bps_applied,
        result_grade: Some(outcome.next_pet.grade),
        created_uid: Some(pet_id),
        output_item_def_id: Some(outcome.learned_skill_id),
        output_quantity: 1,
        double_yield_triggered: outcome.opened_new_slot,
        summary: format!(
            "御灵铭书完成：{}（{}技 {}品），获得御灵积分 +{}",
            if outcome.opened_new_slot {
                "成功开格"
            } else {
                "完成铭刻"
            },
            outcome.next_pet.skills.len(),
            outcome.next_pet.grade.zh_name(),
            outcome.score_gained
        ),
        profile: next_view,
    })
}

/// Standalone self-taming transaction for Pet Book Learning.
pub fn execute_tame_learn_book_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    pet_id: u64,
    low_skill_id: &str,
    protected_skill_id: Option<&str>,
    seed: u64,
) -> Result<LifeActionExecResult, DbError> {
    db.with_immediate_tx(|tx| {
        execute_tame_learn_book_in_tx(
            tx,
            data,
            char_id,
            char_id,
            char_id,
            pet_id,
            low_skill_id,
            protected_skill_id,
            false,
            seed,
        )
    })
}

