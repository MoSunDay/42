//! Single-tx atomic accept-and-execute, client cancel, and overdue expiry sweeper
//! for 仙坊代工委造 commissions.

use std::sync::Arc;
use std::time::Duration;

use game_data::GameData;
use shared_proto::{GameErrorCode, LifeCommissionPayload, LifeCommissionView};
use xianlife::commission::{
    validate_accept_and_settle_commission, validate_cancel_commission, CommissionFeeSplit,
};
use xianlife::ports::CommissionStatus;

use crate::db::{now_unix_ms, params, Database, DbError};
use crate::life_adapter::commission_tx::{
    load_commission_in_tx, restore_escrow_items_in_tx, to_commission_view, unlock_pets_in_tx,
};
use crate::life_adapter::craft_tx::{
    execute_brew_medicine_in_tx, execute_craft_artifact_in_tx, execute_forge_equip_in_tx,
    execute_refine_essence_in_tx, LifeActionExecResult,
};
use crate::life_adapter::taming_tx::{
    execute_tame_fuse_pets_in_tx, execute_tame_learn_book_in_tx,
};
use crate::life_adapter::{cached_life_spec, load_full_life_profile_in_tx, map_life_err};

/// Atomic output returned when a master accepts and settles a 仙坊代工委造 order in one tx.
#[derive(Debug, Clone)]
pub struct CommissionSettleOutcome {
    pub order: LifeCommissionView,
    pub action_result: LifeActionExecResult,
    pub fee_split: CommissionFeeSplit,
}

/// Single-transaction atomic accept + execute + 5% tax fee split + pet unlock.
pub fn accept_and_execute_commission_tx(
    db: &Database,
    data: &GameData,
    crafter_char_id: u64,
    commission_id: u64,
    seed: u64,
) -> Result<CommissionSettleOutcome, DbError> {
    accept_and_execute_commission_tx_at(db, data, crafter_char_id, commission_id, seed, now_unix_ms())
}

/// Time-injectable variant for deterministic expiry & race testing.
pub fn accept_and_execute_commission_tx_at(
    db: &Database,
    data: &GameData,
    crafter_char_id: u64,
    commission_id: u64,
    seed: u64,
    now_ms: i64,
) -> Result<CommissionSettleOutcome, DbError> {
    let spec = cached_life_spec(data);

    db.with_immediate_tx(|tx| {
        let loaded = load_commission_in_tx(tx, commission_id)?;
        let (crafter_profile, _, _) =
            load_full_life_profile_in_tx(tx, spec, crafter_char_id, now_ms)?;
        let fee_split = validate_accept_and_settle_commission(
            spec,
            &loaded.order,
            &crafter_profile,
            loaded.vigor_cost,
            now_ms,
        )
        .map_err(map_life_err)?;

        // Optimistically lock & transition Open -> Completed first to prevent concurrent double-accept.
        let claimed = tx.execute(
            "UPDATE life_commissions
             SET status = 'completed', accepted_crafter_char_id = ?1,
                 version = version + 1, updated_at = ?2
             WHERE commission_id = ?3 AND status = 'open' AND expires_at > ?2 AND version = ?4",
            params![
                crafter_char_id as i64,
                now_ms,
                commission_id as i64,
                loaded.version
            ],
        )?;
        if claimed != 1 {
            return Err(DbError::rejected(
                GameErrorCode::CommissionLockedOrExpired,
                "该委造单已被其他工匠承接或已失效",
            ));
        }

        let client_cid = loaded.order.client_char_id;

        // Inside the same ACID tx, temporarily stage escrowed recipe silver & items back to client
        // so the unified craft/taming executor debits exact materials and credits client on refunds.
        if loaded.escrow.recipe_silver > 0 {
            tx.execute(
                "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                params![loaded.escrow.recipe_silver as i64, client_cid as i64],
            )?;
        }
        restore_escrow_items_in_tx(
            tx,
            data,
            client_cid,
            &loaded.escrow.items,
            "life_commission_stage_exec",
        )?;

        let action_result = match &loaded.payload {
            LifeCommissionPayload::ForgeEquip {
                recipe_id,
                appearance_id,
            } => execute_forge_equip_in_tx(
                tx,
                data,
                crafter_char_id,
                client_cid,
                client_cid,
                recipe_id,
                appearance_id,
                true,
                seed,
            )?,
            LifeCommissionPayload::BrewMedicine { recipe_id } => execute_brew_medicine_in_tx(
                tx,
                data,
                crafter_char_id,
                client_cid,
                client_cid,
                recipe_id,
                true,
                seed,
            )?,
            LifeCommissionPayload::CraftArtifact {
                recipe_id,
                artifact_id,
            } => execute_craft_artifact_in_tx(
                tx,
                data,
                crafter_char_id,
                client_cid,
                client_cid,
                recipe_id,
                artifact_id,
                true,
                seed,
            )?,
            LifeCommissionPayload::RefineArtifactEssence { recipe_id } => {
                execute_refine_essence_in_tx(
                    tx,
                    data,
                    crafter_char_id,
                    client_cid,
                    client_cid,
                    recipe_id,
                    true,
                    seed,
                )?
            }
            LifeCommissionPayload::TameLearnBook {
                pet_id,
                low_skill_id,
                protected_skill_id,
            } => execute_tame_learn_book_in_tx(
                tx,
                data,
                crafter_char_id,
                client_cid,
                client_cid,
                *pet_id,
                low_skill_id,
                protected_skill_id.as_deref(),
                true,
                seed,
            )?,
            LifeCommissionPayload::TameFusePets {
                main_pet_id,
                sub_pet_id,
            } => execute_tame_fuse_pets_in_tx(
                tx,
                data,
                crafter_char_id,
                client_cid,
                client_cid,
                *main_pet_id,
                *sub_pet_id,
                true,
                seed,
            )?,
        };

        // Unlock any surviving commission-locked pets (e.g. pet after book learning).
        unlock_pets_in_tx(tx, client_cid, &loaded.locked_pet_ids, now_ms)?;

        // Pay crafter 95% net fee; 5% tax stays burned from escrowed silver.
        if fee_split.crafter_net_silver > 0 {
            tx.execute(
                "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                params![fee_split.crafter_net_silver as i64, crafter_char_id as i64],
            )?;
        }

        let result_json = serde_json::json!({
            "summary": action_result.summary,
            "created_uid": action_result.created_uid,
            "output_item_def_id": action_result.output_item_def_id,
            "output_quantity": action_result.output_quantity,
            "vigor_spent": action_result.vigor_spent,
            "score_gained": action_result.score_gained,
            "fee_gross": fee_split.gross_fee_silver,
            "tax_burned": fee_split.tax_burned_silver,
            "crafter_net": fee_split.crafter_net_silver,
        })
        .to_string();
        tx.execute(
            "UPDATE life_commissions SET result_json = ?1, updated_at = ?2 WHERE commission_id = ?3",
            params![result_json, now_ms, commission_id as i64],
        )?;
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
             VALUES ('life_commission_settled', ?1, ?2, ?3, ?4, ?5)",
            params![
                crafter_char_id as i64,
                client_cid as i64,
                commission_id as i64,
                result_json,
                now_ms
            ],
        )?;

        Ok(CommissionSettleOutcome {
            order: to_commission_view(&loaded, Some(CommissionStatus::Completed)),
            action_result,
            fee_split,
        })
    })
}

/// Atomically cancel an open commission and refund 100% of escrowed silver, items, and pet locks.
pub fn cancel_commission_tx(
    db: &Database,
    data: &GameData,
    actor_char_id: u64,
    commission_id: u64,
) -> Result<LifeCommissionView, DbError> {
    let now_ms = now_unix_ms();
    db.with_immediate_tx(|tx| {
        let loaded = load_commission_in_tx(tx, commission_id)?;
        let _ = validate_cancel_commission(&loaded.order, actor_char_id).map_err(map_life_err)?;

        let upd = tx.execute(
            "UPDATE life_commissions SET status = 'cancelled', version = version + 1, updated_at = ?1
             WHERE commission_id = ?2 AND status = 'open' AND version = ?3",
            params![now_ms, commission_id as i64, loaded.version],
        )?;
        if upd != 1 {
            return Err(DbError::rejected(
                GameErrorCode::CommissionLockedOrExpired,
                "委造单状态已变更，无法撤销",
            ));
        }

        if loaded.escrow_silver > 0 {
            tx.execute(
                "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                params![loaded.escrow_silver as i64, loaded.order.client_char_id as i64],
            )?;
        }
        restore_escrow_items_in_tx(
            tx,
            data,
            loaded.order.client_char_id,
            &loaded.escrow.items,
            "life_commission_cancel_refund",
        )?;
        unlock_pets_in_tx(tx, loaded.order.client_char_id, &loaded.locked_pet_ids, now_ms)?;

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('life_commission_cancelled', ?1, ?2, ?3, ?4)",
            params![
                actor_char_id as i64,
                commission_id as i64,
                format!(r#"{{"refunded_silver":{}}}"#, loaded.escrow_silver),
                now_ms
            ],
        )?;
        Ok(to_commission_view(&loaded, Some(CommissionStatus::Cancelled)))
    })
}

/// Sweep all overdue open commissions (`expires_at <= now_ms`), transitioning each to `expired`
/// with 100% atomic refund of silver, materials, and pet locks. Returns count expired.
pub fn expire_overdue_commissions_tx(
    db: &Database,
    data: &GameData,
    now_ms: i64,
) -> Result<u32, DbError> {
    let due_ids: Vec<u64> = db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT commission_id FROM life_commissions
             WHERE status = 'open' AND expires_at <= ?1
             ORDER BY commission_id ASC LIMIT 200",
        )?;
        let mut rows = stmt.query(params![now_ms])?;
        let mut ids = Vec::new();
        while let Some(r) = rows.next()? {
            ids.push(r.get::<_, i64>(0)? as u64);
        }
        Ok(ids)
    })?;

    let mut expired_count = 0u32;
    for commission_id in due_ids {
        let did_expire = db.with_immediate_tx(|tx| {
            let loaded = load_commission_in_tx(tx, commission_id)?;
            if loaded.order.status != CommissionStatus::Open || now_ms < loaded.order.expires_at_ms {
                return Ok(false);
            }
            let upd = tx.execute(
                "UPDATE life_commissions SET status = 'expired', version = version + 1, updated_at = ?1
                 WHERE commission_id = ?2 AND status = 'open' AND version = ?3",
                params![now_ms, commission_id as i64, loaded.version],
            )?;
            if upd != 1 {
                return Ok(false);
            }
            if loaded.escrow_silver > 0 {
                tx.execute(
                    "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                    params![loaded.escrow_silver as i64, loaded.order.client_char_id as i64],
                )?;
            }
            restore_escrow_items_in_tx(
                tx,
                data,
                loaded.order.client_char_id,
                &loaded.escrow.items,
                "life_commission_expire_refund",
            )?;
            unlock_pets_in_tx(tx, loaded.order.client_char_id, &loaded.locked_pet_ids, now_ms)?;
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('life_commission_expired', ?1, ?2, ?3, ?4)",
                params![
                    loaded.order.client_char_id as i64,
                    commission_id as i64,
                    format!(r#"{{"refunded_silver":{}}}"#, loaded.escrow_silver),
                    now_ms
                ],
            )?;
            Ok(true)
        })?;
        if did_expire {
            expired_count += 1;
        }
    }
    Ok(expired_count)
}

/// Spawn background periodic sweeper refunding overdue 仙坊代工委造 orders every 60s.
pub fn spawn_commission_expiry_sweeper(db: Arc<Database>, data: Arc<GameData>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            let _ = expire_overdue_commissions_tx(&db, &data, now_unix_ms());
        }
    });
}
