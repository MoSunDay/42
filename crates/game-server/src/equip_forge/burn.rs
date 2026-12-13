//! Equipment +10% Burn (燃烧), `九转续燃灵药` renewal, and World Guild War burn withering settlement.

use game_core::{
    burn_equipment as core_burn_equipment, renew_equipment_burn_with_elixir,
    settle_world_guild_war_burn,
};
use game_data::GameData;
use crate::db::{params, TursoTx as Transaction};
use shared_proto::{CharSnapshot, EquipBurnSettlementItem, GameErrorCode};

use crate::auth::{row_to_equip_instance, AuthCharService};
use crate::db::{
    equipment_row_from_sql, now_unix_ms, tx_consume_burn_renewal_elixir_in_tx, Database, DbError,
    EquipmentRow, EQUIPMENT_SELECT_COLS,
};

use super::load_owned_equipment_in_tx;

/// Ignite Burn (+10% stats) on an identified equipment piece until the next World Guild War.
pub fn burn_equipment_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item_id: u64,
    confirmed: bool,
    current_war_epoch: u32,
) -> Result<CharSnapshot, DbError> {
    db.with_immediate_tx(|tx| {
        let row = load_owned_equipment_in_tx(tx, char_id, item_id)?;
        if row.location == "market_listing" {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "交易行寄售中的装备不可开启燃烧",
            ));
        }
        let mut inst = row_to_equip_instance(&row)?;
        core_burn_equipment(data, &mut inst, current_war_epoch, confirmed)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let now = now_unix_ms();
        let updated = tx.execute(
            "UPDATE items_equipment
             SET burn_active = 1, burn_war_epoch = ?1, burn_withered_epoch = NULL,
                 tradable = 0, version = version + 1, updated_at = ?2
             WHERE item_id = ?3 AND version = ?4",
            params![current_war_epoch as i64, now, item_id as i64, row.version],
        )?;
        if updated != 1 {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "装备燃烧状态发生并发冲突",
            ));
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('equipment_burn_ignited', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                item_id as i64,
                format!(r#"{{"war_epoch":{current_war_epoch},"bonus_pct":10.0}}"#),
                now
            ],
        )?;
        Ok(())
    })?;

    AuthCharService::build_char_snapshot(db, data, char_id)
}

/// Consume 1 `九转续燃灵药` (`burn_renewal_elixirs`) to preserve an active Burn across
/// the upcoming World Guild War settlement.
pub fn renew_equipment_burn_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item_id: u64,
) -> Result<CharSnapshot, DbError> {
    db.with_immediate_tx(|tx| {
        let row = load_owned_equipment_in_tx(tx, char_id, item_id)?;
        let mut inst = row_to_equip_instance(&row)?;
        let mut stock = 1u32;
        renew_equipment_burn_with_elixir(&mut inst, &mut stock)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        let remaining = tx_consume_burn_renewal_elixir_in_tx(tx, char_id as i64)?;

        let now = now_unix_ms();
        let updated = tx.execute(
            "UPDATE items_equipment
             SET burn_renewal_charges = burn_renewal_charges + 1, version = version + 1, updated_at = ?1
             WHERE item_id = ?2 AND version = ?3",
            params![now, item_id as i64, row.version],
        )?;
        if updated != 1 {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "装备续燃发生并发冲突",
            ));
        }
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('equipment_burn_renewed', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                item_id as i64,
                format!(
                    r#"{{"burn_renewal_charges":{},"remaining_elixirs":{remaining}}}"#,
                    inst.burn_renewal_charges
                ),
                now
            ],
        )?;
        Ok(())
    })?;

    AuthCharService::build_char_snapshot(db, data, char_id)
}

/// Atomically settle ALL active burning equipment at a World Guild War epoch boundary.
/// - Items with `burn_renewal_charges > 0` consume 1 charge and extend into `war_epoch + 1`.
/// - Items with `burn_renewal_charges == 0` WITHER (`burn_active = 0`, `burn_withered_epoch = war_epoch`),
///   reverting their `+10%` stat boost while preserving the equipment item itself.
pub fn settle_war_epoch_burned_equipment_in_tx(
    tx: &Transaction<'_>,
    war_epoch: u32,
    now: i64,
) -> Result<(u32, u32, Vec<EquipBurnSettlementItem>), DbError> {
    let sql = format!(
        "SELECT {EQUIPMENT_SELECT_COLS} FROM items_equipment
         WHERE burn_active = 1
           AND location != 'destroyed'
           AND COALESCE(burn_war_epoch, 0) <= ?1
         ORDER BY item_id ASC"
    );
    let mut stmt = tx.prepare(&sql)?;
    let rows: Vec<EquipmentRow> = stmt
        .query_map([war_epoch as i64], equipment_row_from_sql)?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut instances = Vec::with_capacity(rows.len());
    for r in &rows {
        instances.push(row_to_equip_instance(r)?);
    }
    let outcome = settle_world_guild_war_burn(&mut instances, war_epoch);

    let mut items = Vec::with_capacity(rows.len());
    for (row, inst) in rows.iter().zip(instances.iter()) {
        let withered = outcome.withered_item_ids.contains(&inst.item_id);
        let extended = outcome.extended_item_ids.contains(&inst.item_id);
        if !withered && !extended {
            continue;
        }
        tx.execute(
            "UPDATE items_equipment
             SET burn_active = ?1, burn_war_epoch = ?2, burn_renewal_charges = ?3,
                 burn_withered_epoch = ?4, tradable = ?5, version = version + 1, updated_at = ?6
             WHERE item_id = ?7 AND version = ?8",
            params![
                if inst.burn_active { 1 } else { 0 },
                inst.burn_war_epoch.map(|e| e as i64),
                inst.burn_renewal_charges as i64,
                inst.burn_withered_epoch.map(|e| e as i64),
                if inst.tradable { 1 } else { 0 },
                now,
                row.item_id,
                row.version
            ],
        )?;
        let action = if withered {
            "war_equip_burn_withered"
        } else {
            "war_equip_burn_renewed"
        };
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                action,
                row.owner_char_id,
                row.item_id,
                format!(
                    r#"{{"war_epoch":{war_epoch},"withered":{withered},"remaining_renewals":{}}}"#,
                    inst.burn_renewal_charges
                ),
                now
            ],
        )?;
        items.push(EquipBurnSettlementItem {
            item_id: inst.item_id,
            owner_char_id: row.owner_char_id as u64,
            equip_name: row.name.clone(),
            withered,
            remaining_renewals: inst.burn_renewal_charges,
        });
    }

    Ok((
        outcome.withered_item_ids.len() as u32,
        outcome.extended_item_ids.len() as u32,
        items,
    ))
}
