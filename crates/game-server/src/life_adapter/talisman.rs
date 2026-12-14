//! Authoritative Turso ACID adapter for 凝精灵符 (`item_vigor_talisman`) crafting and consumption.
//!
//! - Any character (no profession required) may convert surplus battle vigor into unbound
//!   Bing-grade `item_vigor_talisman` stacks and list them directly on Market / Stall / P2P.
//! - Consuming `item_vigor_talisman` enforces full-vigor guard and strict daily limit (5/day).

use game_data::GameData;
use shared_proto::GameErrorCode;
use xianlife::error_code;
use xianlife::ports::{VigorTalismanCraftOutcome, VigorTalismanUseOutcome};
use xianlife::vigor::{craft_vigor_talisman, use_vigor_talisman};

use crate::db::{now_unix_ms, params, Database, DbError, TursoTx};
use crate::inventory::{tx_consume_items, tx_grant_items, ContainerKind, ItemCost, ItemGrant};
use crate::life_adapter::{
    cached_life_spec, ensure_life_profile_in_tx, load_vigor_state_in_tx, unix_ms_to_day_key,
};

/// Atomically deduct vigor + silver and grant unbound tradable `item_vigor_talisman` × `count`.
/// Grants strictly zero life-skill score so silver cannot farm leaderboards.
pub fn craft_vigor_talisman_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    count: u32,
) -> Result<VigorTalismanCraftOutcome, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let day_key = unix_ms_to_day_key(now_ms);

    db.with_immediate_tx(|tx| {
        if !ensure_life_profile_in_tx(tx, spec, char_id, day_key, now_ms)? {
            return Err(DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在"));
        }
        let state = load_vigor_state_in_tx(tx, char_id)?
            .ok_or_else(|| DbError::rejected(GameErrorCode::CharacterNotFound, "生活档案缺失"))?;
        let silver: i64 = tx.query_row(
            "SELECT silver FROM characters WHERE char_id = ?1",
            params![char_id as i64],
            |r| r.get(0),
        )?;
        let outcome = craft_vigor_talisman(spec, &state, count, silver.max(0) as u64)
            .map_err(|e| DbError::rejected(error_code(&e), e.to_string()))?;

        if outcome.silver_spent > 0 {
            let debited = tx.execute(
                "UPDATE characters SET silver = silver - ?1, version = version + 1
                 WHERE char_id = ?2 AND silver >= ?1",
                params![outcome.silver_spent as i64, char_id as i64],
            )?;
            if debited != 1 {
                return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "银两不足"));
            }
        }

        let upd = tx.execute(
            "UPDATE character_life_profiles
             SET vigor = ?1, version = version + 1, updated_at = ?2
             WHERE char_id = ?3 AND vigor >= ?4",
            params![
                outcome.next_state.current_vigor as i64,
                now_ms,
                char_id as i64,
                outcome.vigor_spent as i64
            ],
        )?;
        if upd != 1 {
            return Err(DbError::rejected(GameErrorCode::InsufficientVigor, "精力并发扣减冲突"));
        }

        let grant = [ItemGrant::new(&spec.vigor.talisman.item_def_id, outcome.talismans_crafted)];
        tx_grant_items(tx, data, char_id, &grant, "life_craft_vigor_talisman")?;

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('life_craft_vigor_talisman', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                outcome.talismans_crafted as i64,
                format!(
                    r#"{{"count":{},"vigor_spent":{},"silver_spent":{}}}"#,
                    outcome.talismans_crafted, outcome.vigor_spent, outcome.silver_spent
                ),
                now_ms
            ],
        )?;

        Ok(outcome)
    })
}

/// Apply `item_vigor_talisman` consumption inside an active transaction (shared by both
/// `LifeCommand::UseVigorTalisman` and general backpack `InventoryAction::UseItem`).
pub fn use_vigor_talisman_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    count: u32,
) -> Result<VigorTalismanUseOutcome, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let day_key = unix_ms_to_day_key(now_ms);

    if !ensure_life_profile_in_tx(tx, spec, char_id, day_key, now_ms)? {
        return Err(DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在"));
    }
    let state = load_vigor_state_in_tx(tx, char_id)?
        .ok_or_else(|| DbError::rejected(GameErrorCode::CharacterNotFound, "生活档案缺失"))?;

    // Validate full-vigor & daily cap BEFORE consuming bag items so failures never burn talismans.
    let outcome = use_vigor_talisman(spec, &state, count, day_key)
        .map_err(|e| DbError::rejected(error_code(&e), e.to_string()))?;

    let cost = [ItemCost {
        item_def_id: spec.vigor.talisman.item_def_id.clone(),
        qty: count,
        container: ContainerKind::Bag,
    }];
    tx_consume_items(tx, data, char_id, &cost, "life_use_vigor_talisman")?;

    tx.execute(
        "UPDATE character_life_profiles
         SET vigor = ?1, daily_talisman_used = ?2, daily_talisman_day_key = ?3,
             version = version + 1, updated_at = ?4
         WHERE char_id = ?5",
        params![
            outcome.next_state.current_vigor as i64,
            outcome.next_state.daily_talisman_used as i64,
            outcome.next_state.daily_talisman_day_key as i64,
            now_ms,
            char_id as i64
        ],
    )?;

    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
         VALUES ('life_use_vigor_talisman', ?1, ?2, ?3, ?4)",
        params![
            char_id as i64,
            count as i64,
            format!(
                r#"{{"count":{},"vigor_restored":{},"daily_remaining":{}}}"#,
                count, outcome.vigor_restored, outcome.daily_remaining_uses
            ),
            now_ms
        ],
    )?;

    Ok(outcome)
}

/// Standalone transactional entry point for `LifeCommand::UseVigorTalisman`.
pub fn use_vigor_talisman_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    count: u32,
) -> Result<VigorTalismanUseOutcome, DbError> {
    db.with_immediate_tx(|tx| use_vigor_talisman_in_tx(tx, data, char_id, count))
}
