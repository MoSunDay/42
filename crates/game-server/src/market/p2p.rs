//! Two-Phase Dual-Lock P2P Direct Trade Manager (`ItemDefId` + `ItemUid` domain gate +
//! `game_core::evaluate_tradable` + anti-bait-switch + single ACID swap with 5% tax).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::TradeCheckInput;
use game_data::{EnlightenmentSchool, GameData, GemKind, Grade, ItemDomainRef};
use shared_proto::GameErrorCode;

use crate::auth::gem_kind_to_str;
use crate::db::{
    default_appearance_id_for_slot, grade_str, now_unix_ms, params, parse_grade, Database, DbError,
    EntityDomainTag, OptionalExtension, TursoTx,
};
use crate::inventory::legacy_sync::sync_legacy_shadow_in_tx;
use crate::inventory::{tx_grant_items, ItemGrant};

use super::gate::{
    assert_item_tradeable, canonical_gem_def_id, canonical_stone_def_id, resolve_uid_domain_o1,
    school_to_key, verify_uid_domain,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum P2pOfferItem {
    /// Unified unique instance routed by `ItemUid::domain(uid)` (`Equipment` / `Artifact`).
    UniqueInstance { uid: u64 },
    /// Unified canonical stackable item (`bound = 0` in `character_inventory_stacks`).
    Stack { item_def_id: String, count: u32 },
    Equipment { item_id: u64 },
    Artifact { item_id: u64 },
    Gem { gem_kind: GemKind, level: u8, count: u32 },
    EnlightenmentStone { school: EnlightenmentSchool, grade: Grade, count: u32 },
    SpiritAnchorJade { count: u32 },
}

#[derive(Debug, Clone, Default)]
struct P2pSideOffer {
    items: Vec<P2pOfferItem>,
    silver: u64,
    locked: bool,
    confirmed: bool,
}

#[derive(Debug, Clone)]
struct P2pSession {
    char_a: u64,
    char_b: u64,
    offer_a: P2pSideOffer,
    offer_b: P2pSideOffer,
}

/// Authoritative two-phase dual-lock P2P direct trade manager.
pub struct P2pTradeManager {
    next_trade_id: AtomicU64,
    sessions: Mutex<HashMap<u64, P2pSession>>,
}

impl Default for P2pTradeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl P2pTradeManager {
    pub fn new() -> Self {
        Self {
            next_trade_id: AtomicU64::new(1),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn open_trade(&self, char_a: u64, char_b: u64) -> Result<u64, DbError> {
        if char_a == char_b {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "cannot P2P trade with yourself"));
        }
        let id = self.next_trade_id.fetch_add(1, Ordering::Relaxed);
        self.sessions.lock().unwrap().insert(
            id,
            P2pSession {
                char_a,
                char_b,
                offer_a: P2pSideOffer::default(),
                offer_b: P2pSideOffer::default(),
            },
        );
        Ok(id)
    }

    /// Add a tradable item to a P2P trade window (strictly validates via `assert_item_tradeable`
    /// + `verify_uid_domain` and resets BOTH sides' lock/confirm flags to defeat bait-and-switch).
    pub fn add_offer_item(
        &self,
        db: &Database,
        data: &GameData,
        trade_id: u64,
        char_id: u64,
        item: P2pOfferItem,
    ) -> Result<(), DbError> {
        let normalized = normalize_and_validate_offer(db, data, char_id, item)?;
        let mut guard = self.sessions.lock().unwrap();
        let Some(sess) = guard.get_mut(&trade_id) else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "trade session not found"));
        };
        if char_id == sess.char_a {
            sess.offer_a.items.push(normalized);
        } else if char_id == sess.char_b {
            sess.offer_b.items.push(normalized);
        } else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "not a trade participant"));
        }
        sess.offer_a.locked = false;
        sess.offer_a.confirmed = false;
        sess.offer_b.locked = false;
        sess.offer_b.confirmed = false;
        Ok(())
    }

    pub fn set_offer_silver(&self, trade_id: u64, char_id: u64, silver: u64) -> Result<(), DbError> {
        let mut guard = self.sessions.lock().unwrap();
        let Some(sess) = guard.get_mut(&trade_id) else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "trade session not found"));
        };
        if char_id == sess.char_a {
            sess.offer_a.silver = silver;
        } else if char_id == sess.char_b {
            sess.offer_b.silver = silver;
        } else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "not a trade participant"));
        }
        sess.offer_a.locked = false;
        sess.offer_a.confirmed = false;
        sess.offer_b.locked = false;
        sess.offer_b.confirmed = false;
        Ok(())
    }

    pub fn lock_trade(&self, trade_id: u64, char_id: u64) -> Result<(), DbError> {
        let mut guard = self.sessions.lock().unwrap();
        let Some(sess) = guard.get_mut(&trade_id) else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "trade session not found"));
        };
        if char_id == sess.char_a {
            sess.offer_a.locked = true;
        } else if char_id == sess.char_b {
            sess.offer_b.locked = true;
        } else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "not a trade participant"));
        }
        Ok(())
    }

    /// Phase 2: Confirm trade (requires BOTH sides locked first; executes single ACID swap with 5% tax).
    pub fn confirm_trade(&self, db: &Database, data: &GameData, trade_id: u64, char_id: u64) -> Result<bool, DbError> {
        let ready = {
            let mut guard = self.sessions.lock().unwrap();
            let Some(sess) = guard.get_mut(&trade_id) else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "trade session not found"));
            };
            if !(sess.offer_a.locked && sess.offer_b.locked) {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "双方必须先锁定交易内容后才能确认成交"));
            }
            if char_id == sess.char_a {
                sess.offer_a.confirmed = true;
            } else if char_id == sess.char_b {
                sess.offer_b.confirmed = true;
            } else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "not a trade participant"));
            }
            if sess.offer_a.confirmed && sess.offer_b.confirmed {
                guard.remove(&trade_id)
            } else {
                None
            }
        };
        let Some(sess) = ready else {
            return Ok(false);
        };

        let tax_pct = data.economy.market_tax_pct as i64;
        db.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            transfer_p2p_side_in_tx(tx, data, sess.char_a, sess.char_b, &sess.offer_a, tax_pct, now)?;
            transfer_p2p_side_in_tx(tx, data, sess.char_b, sess.char_a, &sess.offer_b, tax_pct, now)?;
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
                 VALUES ('p2p_trade_settled', ?1, ?2, ?3, ?4, ?5)",
                params![
                    sess.char_a as i64,
                    sess.char_b as i64,
                    trade_id as i64,
                    format!(
                        r#"{{"a_silver":{},"b_silver":{},"a_items":{},"b_items":{}}}"#,
                        sess.offer_a.silver, sess.offer_b.silver, sess.offer_a.items.len(), sess.offer_b.items.len()
                    ),
                    now
                ],
            )?;
            Ok(())
        })?;
        Ok(true)
    }
}

fn normalize_and_validate_offer(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item: P2pOfferItem,
) -> Result<P2pOfferItem, DbError> {
    let resolved = match item {
        P2pOfferItem::UniqueInstance { uid } => match resolve_uid_domain_o1(uid)? {
            Some(EntityDomainTag::Equipment) => P2pOfferItem::Equipment { item_id: uid },
            Some(EntityDomainTag::Artifact) => P2pOfferItem::Artifact { item_id: uid },
            _ => return Err(DbError::rejected(GameErrorCode::BadRequest, format!("P2P 暂不支持域实例 #{uid}"))),
        },
        P2pOfferItem::Gem { gem_kind, level, count } => P2pOfferItem::Stack {
            item_def_id: canonical_gem_def_id(gem_kind, level),
            count,
        },
        P2pOfferItem::EnlightenmentStone { school, grade, count } => P2pOfferItem::Stack {
            item_def_id: canonical_stone_def_id(school, grade),
            count,
        },
        P2pOfferItem::SpiritAnchorJade { count } => P2pOfferItem::Stack {
            item_def_id: "treasure_taixu_spirit_anchor_jade".into(),
            count,
        },
        other => other,
    };

    match &resolved {
        P2pOfferItem::Equipment { item_id } => {
            verify_uid_domain(*item_id, EntityDomainTag::Equipment)?;
            #[allow(clippy::type_complexity)]
            let row: Option<(i64, String, String, String, String, String, i64, i64, i64)> = db.with_conn(|conn| {
                Ok(conn.query_row(
                    "SELECT owner_char_id, grade, slot, appearance_id, item_def_id, location, identified, burn_active, tradable
                     FROM items_equipment WHERE item_id = ?1",
                    [*item_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
                ).optional()?)
            })?;
            let Some((owner, g_str, slot, app_id, raw_def, loc, identified, burn_active, tradable)) = row else {
                return Err(DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found"));
            };
            if owner != char_id as i64 || loc != "bag" {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "equipment must be in bag and owned by trader"));
            }
            let def_id = if !raw_def.is_empty() {
                raw_def
            } else {
                let app = if app_id.trim().is_empty() { default_appearance_id_for_slot(&slot) } else { app_id.as_str() };
                data.items.for_equipment_appearance(app).map(|d| d.id.as_str().to_string()).unwrap_or_default()
            };
            assert_item_tradeable(data, &def_id, TradeCheckInput::instance(parse_grade(&g_str)?, tradable == 0, burn_active != 0, identified != 0))?;
        }
        P2pOfferItem::Artifact { item_id } => {
            verify_uid_domain(*item_id, EntityDomainTag::Artifact)?;
            #[allow(clippy::type_complexity)]
            let row: Option<(i64, String, String, String, Option<i64>, i64, i64, i64)> = db.with_conn(|conn| {
                Ok(conn.query_row(
                    "SELECT owner_char_id, artifact_id, item_def_id, grade, equipped_slot, locked_for_listing, consumed, tradable
                     FROM character_artifacts WHERE item_id = ?1",
                    [*item_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
                ).optional()?)
            })?;
            let Some((owner, art_id, raw_def, g_str, eq_slot, locked, consumed, tradable)) = row else {
                return Err(DbError::rejected(GameErrorCode::ItemNotFound, "artifact not found"));
            };
            if owner != char_id as i64 || eq_slot.is_some() || locked != 0 || consumed != 0 {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "artifact must be unequipped and unlocked"));
            }
            let def_id = if raw_def.is_empty() { art_id } else { raw_def };
            assert_item_tradeable(data, &def_id, TradeCheckInput::instance(parse_grade(&g_str)?, tradable == 0, false, true))?;
        }
        P2pOfferItem::Stack { item_def_id, count } => {
            if *count == 0 {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "count must be > 0"));
            }
            assert_item_tradeable(data, item_def_id, TradeCheckInput::stack(false))?;
        }
        _ => unreachable!(),
    }
    Ok(resolved)
}

fn transfer_p2p_side_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    from: u64,
    to: u64,
    offer: &P2pSideOffer,
    tax_pct: i64,
    now: i64,
) -> Result<(), DbError> {
    if offer.silver > 0 {
        if tx.execute(
            "UPDATE characters SET silver = silver - ?1, version = version + 1 WHERE char_id = ?2 AND silver >= ?1",
            params![offer.silver as i64, from as i64],
        )? != 1 {
            return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, "trader silver insufficient during P2P settlement"));
        }
        let tax = (offer.silver as i64 * tax_pct) / 100;
        let net = offer.silver as i64 - tax;
        tx.execute("UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2", params![net, to as i64])?;
    }

    for item in &offer.items {
        match item {
            P2pOfferItem::Equipment { item_id } => {
                if tx.execute(
                    "UPDATE items_equipment SET owner_char_id = ?1, version = version + 1, updated_at = ?2
                     WHERE item_id = ?3 AND owner_char_id = ?4 AND location = 'bag' AND identified = 1 AND burn_active = 0 AND tradable = 1",
                    params![to as i64, now, *item_id as i64, from as i64],
                )? != 1 {
                    return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "equipment invariant failed during P2P swap"));
                }
            }
            P2pOfferItem::Artifact { item_id } => {
                if tx.execute(
                    "UPDATE character_artifacts SET owner_char_id = ?1, version = version + 1, updated_at = ?2
                     WHERE item_id = ?3 AND owner_char_id = ?4 AND equipped_slot IS NULL AND locked_for_listing = 0 AND consumed = 0 AND tradable = 1",
                    params![to as i64, now, *item_id as i64, from as i64],
                )? != 1 {
                    return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "artifact invariant failed during P2P swap"));
                }
            }
            P2pOfferItem::Stack { item_def_id, count } => {
                let (def, _) = assert_item_tradeable(data, item_def_id, TradeCheckInput::stack(false))?;
                let dec = tx.execute(
                    "UPDATE character_inventory_stacks SET count = count - ?1, updated_at = ?2
                     WHERE owner_char_id = ?3 AND container = 'bag' AND item_def_id = ?4 AND bound = 0 AND count >= ?1",
                    params![*count as i64, now, from as i64, def.id.as_str()],
                )?;
                if dec == 1 {
                    tx.execute(
                        "DELETE FROM character_inventory_stacks
                         WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2 AND bound = 0 AND count = 0",
                        params![from as i64, def.id.as_str()],
                    )?;
                    sync_legacy_shadow_in_tx(tx, data, from, def)?;
                } else {
                    debit_p2p_legacy_stack(tx, from, def, *count)?;
                }
                let mut grant = ItemGrant::new(def.id.as_str(), *count);
                grant.bound_override = Some(false);
                tx_grant_items(tx, data, to, &[grant], "p2p_trade_receive")?;
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

fn debit_p2p_legacy_stack(tx: &TursoTx<'_>, from: u64, def: &game_data::ItemDef, count: u32) -> Result<(), DbError> {
    let ok = match &def.domain_ref {
        ItemDomainRef::SpiritAnchorJade => tx.execute(
            "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades - ?1, version = version + 1 WHERE char_id = ?2 AND spirit_anchor_jades >= ?1",
            params![count as i64, from as i64],
        )? == 1,
        ItemDomainRef::Gem { gem_kind, level } => tx.execute(
            "UPDATE inventory_stacks SET count = count - ?1 WHERE owner_char_id = ?2 AND item_kind = 'gem' AND item_key = ?3 AND grade_or_level = ?4 AND tradable = 1 AND count >= ?1",
            params![count as i64, from as i64, gem_kind_to_str(*gem_kind), level.to_string()],
        )? == 1,
        ItemDomainRef::EnlightenmentStone { school, grade } => tx.execute(
            "UPDATE inventory_stacks SET count = count - ?1 WHERE owner_char_id = ?2 AND item_kind = 'enlightenment_stone' AND item_key = ?3 AND grade_or_level = ?4 AND tradable = 1 AND count >= ?1",
            params![count as i64, from as i64, school_to_key(*school), grade_str(*grade)],
        )? == 1,
        _ => false,
    };
    if !ok {
        return Err(DbError::rejected(GameErrorCode::InsufficientCurrency, format!("P2P 交易物品「{}」库存不足", def.name)));
    }
    Ok(())
}
