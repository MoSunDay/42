//! Authoritative Market purchase (`buy_listing` & partial `buy_listing_qty`) and cancellation
//! (`cancel_listing`) ACID settlement with 5% silver tax burn, per-category `audit_logs`
//! (`market_trade_settled`), and strict `bound = 0` unbound stack restoration/transfer.

use std::sync::OnceLock;

use game_data::GameData;
use shared_proto::GameErrorCode;

use crate::db::{now_unix_ms, params, Database, DbError, OptionalExtension, TursoTx};
use crate::inventory::ledger::{record_item_ledger_in_tx, LedgerRecord};
use crate::inventory::legacy_sync::sync_legacy_shadow_in_tx;
use crate::inventory::{tx_grant_items, ItemGrant};

use super::listing::MarketService;

fn cached_game_data() -> Option<&'static GameData> {
    static DATA: OnceLock<Option<GameData>> = OnceLock::new();
    DATA.get_or_init(|| GameData::load_embedded().ok()).as_ref()
}

impl MarketService {
    /// Cancel an active market listing owned by `seller_char_id` and atomically return the remaining
    /// escrowed asset to `bag` (strictly preserving `bound = 0` unbound state & syncing shadow tables).
    pub fn cancel_listing(db: &Database, seller_char_id: u64, listing_id: u64) -> Result<(), DbError> {
        db.with_immediate_tx(|tx| {
            let row: Option<(i64, String, i64, String, String, i64, String)> = tx
                .query_row(
                    "SELECT seller_char_id, item_type, item_ref_id, item_payload_json, status, version, item_def_id
                     FROM market_listings WHERE listing_id = ?1",
                    [listing_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
                )
                .optional()?;
            let Some((owner, item_type, ref_id, payload_json, status, ver, item_def_id)) = row else {
                return Err(DbError::rejected(GameErrorCode::ListingNotFound, "listing not found"));
            };
            if owner != seller_char_id as i64 {
                return Err(DbError::rejected(GameErrorCode::ListingNotFound, "listing not owned by seller"));
            }
            if status != "active" {
                return Err(DbError::rejected(GameErrorCode::ListingAlreadySold, "listing is no longer active"));
            }
            let now = now_unix_ms();
            if tx.execute(
                "UPDATE market_listings SET status = 'cancelled', version = version + 1, settled_at = ?1
                 WHERE listing_id = ?2 AND status = 'active' AND version = ?3",
                params![now, listing_id as i64, ver],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::ListingAlreadySold, "listing state changed concurrently"));
            }
            match item_type.as_str() {
                "equipment" => {
                    tx.execute(
                        "UPDATE items_equipment SET location = 'bag', version = version + 1, updated_at = ?1
                         WHERE item_id = ?2 AND owner_char_id = ?3 AND location = 'market_listing'",
                        params![now, ref_id, owner],
                    )?;
                }
                "artifact" => {
                    tx.execute(
                        "UPDATE character_artifacts SET locked_for_listing = 0, version = version + 1, updated_at = ?1
                         WHERE item_id = ?2 AND owner_char_id = ?3 AND locked_for_listing = 1",
                        params![now, ref_id, owner],
                    )?;
                }
                "pet" => {
                    tx.execute(
                        "UPDATE character_pets SET locked_for_listing = 0, version = version + 1, updated_at = ?1
                         WHERE pet_id = ?2 AND owner_char_id = ?3 AND locked_for_listing = 1",
                        params![now, ref_id, owner],
                    )?;
                }
                "stack" | "jade" => {
                    restore_escrowed_stack_in_tx(tx, owner, &item_type, &item_def_id, &payload_json, now)?;
                }
                _ => {}
            }
            Ok(())
        })
    }

    /// Atomically purchase an entire active Bing+ listing with 5% market tax.
    pub fn buy_listing(db: &Database, data: &GameData, buyer_char_id: u64, listing_id: u64) -> Result<(u64, u64, u64), DbError> {
        Self::buy_listing_qty(db, data, buyer_char_id, listing_id, None)
    }

    /// Atomically purchase either a partial stack quantity (`Some(q) < remaining`) or the entire
    /// listing (`None` or `Some(remaining)`), deducting 5% silver tax and preserving `bound = 0`.
    pub fn buy_listing_qty(
        db: &Database,
        data: &GameData,
        buyer_char_id: u64,
        listing_id: u64,
        buy_qty: Option<u32>,
    ) -> Result<(u64, u64, u64), DbError> {
        if buy_qty == Some(0) {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "购买数量必须大于 0"));
        }
        let tax_pct = data.economy.market_tax_pct as i64;
        let (seller_net, tax) = db.with_immediate_tx(|tx| {
            #[allow(clippy::type_complexity)]
            let row: Option<(i64, String, i64, String, i64, String, i64, String, String)> = tx
                .query_row(
                    "SELECT seller_char_id, item_type, item_ref_id, item_payload_json, price_silver, status, version, item_def_id, category
                     FROM market_listings WHERE listing_id = ?1",
                    [listing_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
                )
                .optional()?;
            let Some((seller, item_type, ref_id, payload_json, total_price, status, ver, item_def_id, category)) = row else {
                return Err(DbError::rejected(GameErrorCode::ListingNotFound, format!("listing {listing_id} not found")));
            };
            if status != "active" {
                return Err(DbError::rejected(GameErrorCode::ListingAlreadySold, "listing is no longer active"));
            }
            if seller == buyer_char_id as i64 {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "cannot purchase your own listing"));
            }

            let now = now_unix_ms();
            let is_stack = matches!(item_type.as_str(), "stack" | "jade");
            let mut parsed_payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap_or_default();
            let available_qty = if is_stack { parsed_payload["count"].as_u64().unwrap_or(1) as u32 } else { 1 };
            let req_qty = buy_qty.unwrap_or(available_qty);
            if req_qty > available_qty {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    format!("请求购买数量 {req_qty} 超过挂单剩余数量 {available_qty}"),
                ));
            }
            let is_partial = is_stack && req_qty < available_qty;
            let pay_price: i64 = if !is_partial {
                total_price
            } else {
                let unit_p = parsed_payload["unit_price"]
                    .as_i64()
                    .filter(|&u| u > 0)
                    .or_else(|| {
                        if total_price % i64::from(available_qty) == 0 {
                            Some(total_price / i64::from(available_qty))
                        } else {
                            None
                        }
                    })
                    .ok_or_else(|| DbError::rejected(GameErrorCode::BadRequest, "该整单挂单不可拆分部分购买"))?;
                unit_p.checked_mul(i64::from(req_qty)).filter(|&p| p > 0 && p < total_price).ok_or_else(|| {
                    DbError::rejected(GameErrorCode::BadRequest, "部分购买价格计算溢出")
                })?
            };

            if is_partial {
                let rem_qty = available_qty - req_qty;
                let rem_price = total_price - pay_price;
                if let Some(map) = parsed_payload.as_object_mut() {
                    map.insert("count".into(), serde_json::json!(rem_qty));
                }
                let updated_json = parsed_payload.to_string();
                if tx.execute(
                    "UPDATE market_listings SET item_payload_json = ?1, price_silver = ?2, version = version + 1
                     WHERE listing_id = ?3 AND status = 'active' AND version = ?4",
                    params![updated_json, rem_price, listing_id as i64, ver],
                )? != 1 {
                    return Err(DbError::rejected(GameErrorCode::ListingAlreadySold, "listing modified concurrently"));
                }
            } else if tx.execute(
                "UPDATE market_listings SET status = 'sold', buyer_char_id = ?1, version = version + 1, settled_at = ?2
                 WHERE listing_id = ?3 AND status = 'active' AND version = ?4",
                params![buyer_char_id as i64, now, listing_id as i64, ver],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::ListingAlreadySold, "listing bought concurrently"));
            }

            if tx.execute(
                "UPDATE characters SET silver = silver - ?1, version = version + 1 WHERE char_id = ?2 AND silver >= ?1",
                params![pay_price, buyer_char_id as i64],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "insufficient silver to purchase listing"));
            }
            let tax = (pay_price * tax_pct) / 100;
            let seller_net = pay_price - tax;
            tx.execute(
                "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                params![seller_net, seller],
            )?;
            transfer_bought_asset_in_tx(
                tx,
                data,
                buyer_char_id,
                seller as u64,
                &item_type,
                ref_id,
                &item_def_id,
                &payload_json,
                req_qty,
                now,
            )?;
            let resolved_cat = if !category.is_empty() {
                category.as_str()
            } else {
                match item_type.as_str() {
                    "equipment" => "equipment",
                    "artifact" => "artifact",
                    "pet" => "pet",
                    "jade" => "treasure",
                    _ => "material",
                }
            };
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
                 VALUES ('market_trade_settled', ?1, ?2, ?3, ?4, ?5)",
                params![
                    buyer_char_id as i64,
                    seller,
                    ref_id,
                    format!(
                        r#"{{"listing_id":{listing_id},"category":"{resolved_cat}","item_def_id":"{item_def_id}","qty":{req_qty},"partial":{is_partial},"price":{pay_price},"tax":{tax},"net":{seller_net}}}"#
                    ),
                    now
                ],
            )?;
            Ok((seller_net as u64, tax as u64))
        })?;
        let new_bal = db.get_character(buyer_char_id as i64)?.map(|c| c.silver as u64).unwrap_or(0);
        Ok((new_bal, seller_net, tax))
    }
}

fn restore_escrowed_stack_in_tx(
    tx: &TursoTx<'_>,
    owner: i64,
    item_type: &str,
    col_def_id: &str,
    payload_json: &str,
    now: i64,
) -> Result<(), DbError> {
    let v: serde_json::Value = serde_json::from_str(payload_json)?;
    let cnt = v["count"].as_i64().unwrap_or(1).max(1);
    let def_id = if !col_def_id.is_empty() { col_def_id } else { v["item_def_id"].as_str().unwrap_or("") };
    if !def_id.is_empty() {
        tx.execute(
            "INSERT INTO character_inventory_stacks (owner_char_id, container, item_def_id, bound, count, updated_at)
             VALUES (?1, 'bag', ?2, 0, ?3, ?4)
             ON CONFLICT(owner_char_id, container, item_def_id, bound)
             DO UPDATE SET count = count + excluded.count, updated_at = excluded.updated_at",
            params![owner, def_id, cnt, now],
        )?;
        if let Some(data) = cached_game_data() {
            if let Some(def) = data.items.resolve(def_id) {
                sync_legacy_shadow_in_tx(tx, data, owner as u64, def)?;
            }
        }
        let bal_after: i64 = tx.query_row(
            "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks
             WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2",
            params![owner, def_id],
            |r| r.get(0),
        ).unwrap_or(cnt);
        record_item_ledger_in_tx(
            tx,
            LedgerRecord {
                char_id: owner as u64,
                item_def_id: def_id,
                item_uid: None,
                container: "bag",
                delta: cnt,
                balance_after: bal_after.max(0),
                bound: false,
                reason: "market_cancel_return",
                counterparty_char_id: None,
                detail_json: "{}",
            },
        )?;
        return Ok(());
    }
    if item_type == "jade" {
        tx.execute(
            "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades + ?1, version = version + 1 WHERE char_id = ?2",
            params![cnt, owner],
        )?;
    } else if let (Some(k), Some(key), Some(gol)) = (v["item_kind"].as_str(), v["item_key"].as_str(), v["grade_or_level"].as_str()) {
        tx.execute(
            "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
             VALUES (?1, ?2, ?3, ?4, ?5, 1)
             ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
             DO UPDATE SET count = count + excluded.count",
            params![owner, k, key, gol, cnt],
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn transfer_bought_asset_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    buyer: u64,
    seller: u64,
    item_type: &str,
    ref_id: i64,
    col_def_id: &str,
    payload_json: &str,
    buy_qty: u32,
    now: i64,
) -> Result<(), DbError> {
    match item_type {
        "equipment" => {
            if tx.execute(
                "UPDATE items_equipment SET owner_char_id = ?1, location = 'bag', version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND location = 'market_listing'",
                params![buyer as i64, now, ref_id, seller as i64],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::InternalError, "equipment ownership transfer failed"));
            }
            if !col_def_id.is_empty() {
                record_item_ledger_in_tx(
                    tx,
                    LedgerRecord {
                        char_id: buyer,
                        item_def_id: col_def_id,
                        item_uid: Some(ref_id as u64),
                        container: "bag",
                        delta: 1,
                        balance_after: 1,
                        bound: false,
                        reason: "market_buy",
                        counterparty_char_id: Some(seller),
                        detail_json: "{}",
                    },
                )?;
            }
        }
        "artifact" => {
            if tx.execute(
                "UPDATE character_artifacts SET owner_char_id = ?1, locked_for_listing = 0, version = version + 1, updated_at = ?2
                 WHERE item_id = ?3 AND owner_char_id = ?4 AND locked_for_listing = 1 AND consumed = 0",
                params![buyer as i64, now, ref_id, seller as i64],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::InternalError, "artifact ownership transfer failed"));
            }
            if !col_def_id.is_empty() {
                record_item_ledger_in_tx(
                    tx,
                    LedgerRecord {
                        char_id: buyer,
                        item_def_id: col_def_id,
                        item_uid: Some(ref_id as u64),
                        container: "bag",
                        delta: 1,
                        balance_after: 1,
                        bound: false,
                        reason: "market_buy",
                        counterparty_char_id: Some(seller),
                        detail_json: "{}",
                    },
                )?;
            }
        }
        "pet" => {
            if tx.execute(
                "UPDATE character_pets SET owner_char_id = ?1, loadout_slot = NULL, locked_for_listing = 0, version = version + 1, updated_at = ?2
                 WHERE pet_id = ?3 AND owner_char_id = ?4 AND locked_for_listing = 1",
                params![buyer as i64, now, ref_id, seller as i64],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::InternalError, "pet ownership transfer failed"));
            }
        }
        "stack" | "jade" => {
            let v: serde_json::Value = serde_json::from_str(payload_json)?;
            let def_id = if !col_def_id.is_empty() {
                col_def_id
            } else if item_type == "jade" {
                "treasure_taixu_spirit_anchor_jade"
            } else {
                v["item_def_id"].as_str().unwrap_or("")
            };
            if !def_id.is_empty() && data.items.resolve(def_id).is_some() {
                let mut grant = ItemGrant::new(def_id, buy_qty);
                grant.bound_override = Some(false);
                tx_grant_items(tx, data, buyer, &[grant], "market_buy")?;
            } else {
                restore_escrowed_stack_in_tx(tx, buyer as i64, item_type, def_id, payload_json, now)?;
            }
        }
        other => return Err(DbError::rejected(GameErrorCode::BadRequest, format!("unsupported listing item_type '{other}'"))),
    }
    Ok(())
}
