//! Authoritative Market listing ACID transactions (`MarketService::list_*`).
//!
//! Routes unique instances in O(1) by `ItemUid::domain(uid)` and stackable items by canonical
//! `ItemDefId`, validating every listing via `assert_item_tradeable` (`game_core::evaluate_tradable`)
//! and recording `item_def_id` / `category` / `sub_category` + `item_ledger_logs`.

use game_core::TradeCheckInput;
use game_data::{EnlightenmentSchool, GameData, GemKind, Grade, ItemDef, ItemDomainRef};
use shared_proto::GameErrorCode;

use crate::db::{
    default_appearance_id_for_slot, grade_str, now_unix_ms, params, parse_grade, Database, DbError,
    EntityDomainTag, OptionalExtension,
};
use crate::inventory::ledger::{record_item_ledger_in_tx, LedgerRecord};
use crate::inventory::legacy_sync::sync_legacy_shadow_in_tx;

use super::gate::{
    assert_item_tradeable, assert_pet_tradeable, build_stack_listing_payload, canonical_gem_def_id,
    canonical_stone_def_id, debit_legacy_unbound_fallback, resolve_uid_domain_o1,
    verify_uid_domain, MarketListTarget,
};

/// Authoritative Bing+ Market / Auction House service backed by ACID Turso transactions.
pub struct MarketService;

impl MarketService {
    /// Unified listing entry point accepting either `UniqueInstance { uid }` (O(1) domain routing)
    /// or `Stack { item_def_id, count }` (canonical stackable items).
    pub fn list_target(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        target: MarketListTarget,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if price_silver == 0 {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "listing price must be > 0"));
        }
        match target {
            MarketListTarget::UniqueInstance { uid } => {
                Self::list_item_by_id(db, data, seller_char_id, uid, price_silver)
            }
            MarketListTarget::Stack { item_def_id, count } => {
                Self::list_stack_item(db, data, seller_char_id, &item_def_id, count, price_silver)
            }
        }
    }

    /// Route an owned unique instance UID directly to its single domain table via `ItemUid::domain(uid)` (O(1)).
    pub fn list_item_by_id(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if price_silver == 0 {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "listing price must be > 0"));
        }
        match resolve_uid_domain_o1(item_id)? {
            Some(EntityDomainTag::Equipment) => {
                Self::list_equipment(db, data, seller_char_id, item_id, price_silver)
            }
            Some(EntityDomainTag::Artifact) => {
                Self::list_artifact(db, data, seller_char_id, item_id, price_silver)
            }
            Some(EntityDomainTag::Pet) => {
                Self::list_pet(db, data, seller_char_id, item_id, price_silver)
            }
            Some(other) => Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!("域标签 {:?} 不支持作为独立实例上架坊市", other),
            )),
            None => Self::list_legacy_untagged_uid(db, data, seller_char_id, item_id, price_silver),
        }
    }

    /// Legacy compatibility fallback strictly for pre-v7 untagged raw IDs (`uid >> 44 == 0`).
    fn list_legacy_untagged_uid(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        let found: Option<EntityDomainTag> = db.with_conn(|conn| {
            let checks = [
                ("SELECT 1 FROM items_equipment WHERE item_id = ?1 AND owner_char_id = ?2", EntityDomainTag::Equipment),
                ("SELECT 1 FROM character_artifacts WHERE item_id = ?1 AND owner_char_id = ?2", EntityDomainTag::Artifact),
                ("SELECT 1 FROM character_pets WHERE pet_id = ?1 AND owner_char_id = ?2", EntityDomainTag::Pet),
            ];
            for (sql, tag) in checks {
                if conn.query_row(sql, params![item_id as i64, seller_char_id as i64], |r| r.get::<_, i64>(0)).optional()?.is_some() {
                    return Ok(Some(tag));
                }
            }
            Ok(None)
        })?;
        match found {
            Some(EntityDomainTag::Equipment) => Self::list_equipment(db, data, seller_char_id, item_id, price_silver),
            Some(EntityDomainTag::Artifact) => Self::list_artifact(db, data, seller_char_id, item_id, price_silver),
            Some(EntityDomainTag::Pet) => Self::list_pet(db, data, seller_char_id, item_id, price_silver),
            _ => Err(DbError::rejected(GameErrorCode::ItemNotFound, format!("owned item {item_id} not found"))),
        }
    }

    pub fn list_equipment(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        verify_uid_domain(item_id, EntityDomainTag::Equipment)?;
        let row: Option<(String, String, String, String, i64, i64, i64)> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT grade, slot, appearance_id, item_def_id, identified, burn_active, tradable
                     FROM items_equipment WHERE item_id = ?1 AND owner_char_id = ?2",
                    params![item_id as i64, seller_char_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
                )
                .optional()?)
        })?;
        let Some((g_str, slot, app_id, raw_def, identified, burn_active, tradable)) = row else {
            return Err(DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found"));
        };
        let resolved_def = if !raw_def.is_empty() {
            raw_def
        } else {
            let app = if app_id.trim().is_empty() { default_appearance_id_for_slot(&slot) } else { app_id.as_str() };
            data.items
                .for_equipment_appearance(app)
                .map(|d| d.id.as_str().to_string())
                .ok_or_else(|| DbError::rejected(GameErrorCode::BadRequest, format!("unknown equip appearance '{app}'")))?
        };
        let (def, _) = assert_item_tradeable(
            data,
            &resolved_def,
            TradeCheckInput::instance(parse_grade(&g_str)?, tradable == 0, burn_active != 0, identified != 0),
        )?;
        let lid = db.tx_list_equipment_on_market(seller_char_id as i64, item_id as i64, price_silver as i64)?;
        enrich_listing_metadata(db, seller_char_id, lid, item_id, def, price_silver)?;
        Ok(lid as u64)
    }

    pub fn list_artifact(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        verify_uid_domain(item_id, EntityDomainTag::Artifact)?;
        let row: Option<(String, String, String, i64)> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT artifact_id, item_def_id, grade, tradable
                     FROM character_artifacts WHERE item_id = ?1 AND owner_char_id = ?2",
                    params![item_id as i64, seller_char_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?)
        })?;
        let Some((art_id, raw_def, g_str, tradable)) = row else {
            return Err(DbError::rejected(GameErrorCode::ItemNotFound, "artifact not found"));
        };
        let resolved_def = if raw_def.is_empty() { art_id } else { raw_def };
        let (def, _) = assert_item_tradeable(
            data,
            &resolved_def,
            TradeCheckInput::instance(parse_grade(&g_str)?, tradable == 0, false, true),
        )?;
        let lid = db.tx_list_artifact_on_market(seller_char_id as i64, item_id as i64, price_silver as i64)?;
        enrich_listing_metadata(db, seller_char_id, lid, item_id, def, price_silver)?;
        Ok(lid as u64)
    }

    pub fn list_pet(
        db: &Database,
        _data: &GameData,
        seller_char_id: u64,
        pet_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if price_silver == 0 {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "price must be > 0"));
        }
        verify_uid_domain(pet_id, EntityDomainTag::Pet)?;
        db.with_immediate_tx(|tx| {
            #[allow(clippy::type_complexity)]
            let row: Option<(i64, String, String, String, i64, Option<i64>, i64, i64, i64, Option<i64>)> = tx
                .query_row(
                    "SELECT owner_char_id, archetype_id, name, grade, aptitude, loadout_slot, locked_for_listing, version, burn_active, destroyed_epoch
                     FROM character_pets WHERE pet_id = ?1",
                    [pet_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)),
                )
                .optional()?;
            let Some((owner, arch_id, name, g_str, aptitude, loadout_slot, locked, ver, burn_active, destroyed_epoch)) = row else {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "pet not found"));
            };
            if owner != seller_char_id as i64 || destroyed_epoch.is_some() {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "pet not owned by seller"));
            }
            let grade = assert_pet_tradeable(parse_grade(&g_str)?, burn_active != 0)?;
            if locked != 0 || loadout_slot.is_some() {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "unequip pet from battle loadout before listing"));
            }
            let now = now_unix_ms();
            if tx.execute(
                "UPDATE character_pets SET locked_for_listing = 1, version = version + 1, updated_at = ?1
                 WHERE pet_id = ?2 AND owner_char_id = ?3 AND locked_for_listing = 0 AND locked_for_commission = 0 AND version = ?4",
                params![now, pet_id as i64, seller_char_id as i64, ver],
            )? != 1 {
                return Err(DbError::rejected(GameErrorCode::ItemLockedInTrade, "concurrent lock on pet"));
            }
            let payload = serde_json::json!({
                "pet_id": pet_id, "archetype_id": arch_id, "name": name, "grade": g_str, "aptitude": aptitude
            }).to_string();
            tx.execute(
                "INSERT INTO market_listings (
                    seller_char_id, item_type, item_ref_id, item_payload_json, grade,
                    price_silver, status, version, created_at, item_def_id, category, sub_category
                 ) VALUES (?1, 'pet', ?2, ?3, ?4, ?5, 'active', 1, ?6, ?7, 'pet', 'summon_pet')",
                params![seller_char_id as i64, pet_id as i64, payload, grade_str(grade), price_silver as i64, now, arch_id],
            )?;
            Ok(tx.last_insert_rowid() as u64)
        })
    }

    /// Unified canonical stack listing: validates via `assert_item_tradeable`, debits unbound `bag`
    /// stack (`bound = 0`), syncs legacy shadow tables, and inserts indexed `market_listings` row.
    pub fn list_stack_item(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_def_id: &str,
        count: u32,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if count == 0 || price_silver == 0 {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "count and price must be > 0"));
        }
        let (def, market_grade) = assert_item_tradeable(data, item_def_id, TradeCheckInput::stack(false))?;
        let now = now_unix_ms();

        db.with_immediate_tx(|tx| {
            let dec_unified = tx.execute(
                "UPDATE character_inventory_stacks SET count = count - ?1, updated_at = ?2
                 WHERE owner_char_id = ?3 AND container = 'bag' AND item_def_id = ?4 AND bound = 0 AND count >= ?1",
                params![count as i64, now, seller_char_id as i64, def.id.as_str()],
            )?;
            if dec_unified == 1 {
                tx.execute(
                    "DELETE FROM character_inventory_stacks
                     WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2 AND bound = 0 AND count = 0",
                    params![seller_char_id as i64, def.id.as_str()],
                )?;
                sync_legacy_shadow_in_tx(tx, data, seller_char_id, def)?;
            } else if !debit_legacy_unbound_fallback(tx, seller_char_id, def, count)? {
                let code = match def.domain_ref {
                    ItemDomainRef::SpiritAnchorJade => GameErrorCode::InsufficientSpiritAnchorJade,
                    _ => GameErrorCode::ItemNotFound,
                };
                return Err(DbError::rejected(code, format!("非绑定「{}」数量不足，无法上架（绑定品禁止交易）", def.name)));
            }

            let (item_type, payload) = build_stack_listing_payload(def, count, price_silver);
            tx.execute(
                "INSERT INTO market_listings (
                    seller_char_id, item_type, item_ref_id, item_payload_json, grade,
                    price_silver, status, version, created_at, item_def_id, category, sub_category
                 ) VALUES (?1, ?2, 0, ?3, ?4, ?5, 'active', 1, ?6, ?7, ?8, ?9)",
                params![
                    seller_char_id as i64, item_type, payload, grade_str(market_grade),
                    price_silver as i64, now, def.id.as_str(), def.category.code(), def.sub_category.code()
                ],
            )?;
            let lid = tx.last_insert_rowid() as u64;
            let bal_after: i64 = tx.query_row(
                "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks
                 WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2",
                params![seller_char_id as i64, def.id.as_str()],
                |r| r.get(0),
            ).unwrap_or(0);
            record_item_ledger_in_tx(
                tx,
                LedgerRecord {
                    char_id: seller_char_id,
                    item_def_id: def.id.as_str(),
                    item_uid: None,
                    container: "bag",
                    delta: -(count as i64),
                    balance_after: bal_after.max(0),
                    bound: false,
                    reason: "market_list_escrow",
                    counterparty_char_id: None,
                    detail_json: &format!(r#"{{"listing_id":{lid},"price":{price_silver}}}"#),
                },
            )?;
            Ok(lid)
        })
    }

    /// List a compliant unbound stack by per-unit price (`total = unit_price_silver * count`),
    /// enabling both partial-quantity and full-lot purchases by buyers.
    pub fn list_stack_by_unit_price(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_def_id: &str,
        count: u32,
        unit_price_silver: u64,
    ) -> Result<u64, DbError> {
        let total = unit_price_silver
            .checked_mul(u64::from(count))
            .filter(|&v| v > 0)
            .ok_or_else(|| DbError::rejected(GameErrorCode::BadRequest, "单价或数量非法"))?;
        Self::list_stack_item(db, data, seller_char_id, item_def_id, count, total)
    }

    pub fn list_gems(db: &Database, data: &GameData, seller_char_id: u64, gem_kind: GemKind, level: u8, count: u32, price_silver: u64) -> Result<u64, DbError> {
        Self::list_stack_item(db, data, seller_char_id, &canonical_gem_def_id(gem_kind, level), count, price_silver)
    }

    pub fn list_enlightenment_stones(db: &Database, data: &GameData, seller_char_id: u64, school: EnlightenmentSchool, grade: Grade, count: u32, price_silver: u64) -> Result<u64, DbError> {
        Self::list_stack_item(db, data, seller_char_id, &canonical_stone_def_id(school, grade), count, price_silver)
    }

    pub fn list_medicines(db: &Database, data: &GameData, seller_char_id: u64, medicine_id: &str, count: u32, price_silver: u64) -> Result<u64, DbError> {
        Self::list_stack_item(db, data, seller_char_id, medicine_id, count, price_silver)
    }

    pub fn list_spirit_anchor_jades(db: &Database, data: &GameData, seller_char_id: u64, count: u32, price_silver: u64) -> Result<u64, DbError> {
        Self::list_stack_item(db, data, seller_char_id, "treasure_taixu_spirit_anchor_jade", count, price_silver)
    }
}

fn enrich_listing_metadata(
    db: &Database,
    seller_char_id: u64,
    listing_id: i64,
    item_uid: u64,
    def: &ItemDef,
    price_silver: u64,
) -> Result<(), DbError> {
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE market_listings SET item_def_id = ?1, category = ?2, sub_category = ?3 WHERE listing_id = ?4",
            params![def.id.as_str(), def.category.code(), def.sub_category.code(), listing_id],
        )?;
        record_item_ledger_in_tx(
            tx,
            LedgerRecord {
                char_id: seller_char_id,
                item_def_id: def.id.as_str(),
                item_uid: Some(item_uid),
                container: "market_listing",
                delta: 0,
                balance_after: 1,
                bound: false,
                reason: "market_list",
                counterparty_char_id: None,
                detail_json: &format!(r#"{{"listing_id":{listing_id},"price":{price_silver}}}"#),
            },
        )?;
        Ok(())
    })
}
