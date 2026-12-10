//! Grade A+ Only (`Grade::A | Grade::S`) Market / Auction House, 天京仙城 (`M01`) Stalls,
//! and Two-Phase Dual-Lock P2P Direct Trading — all sharing a single authoritative `assert_tradeable`
//! gate and ACID SQLite WAL transactions with 5% silver tax sink.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_data::{EnlightenmentSchool, GameData, GemKind, Grade};
use rusqlite::{params, OptionalExtension};
use shared_proto::{
    ArtifactSlotSnapshot, EquipSnapshot, GameErrorCode, MarketItemPayload, MarketListingView,
    PetSnapshot,
};

use crate::auth::{gem_kind_to_str, parse_equip_slot, parse_gem_kind};
use crate::db::{grade_str, now_unix_ms, parse_grade, Database, DbError};

/// Every tradable asset domain category checked by the single server-wide A+ trade gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeAssetKind {
    Equipment { grade: Grade },
    Artifact { grade: Grade },
    Pet { grade: Grade },
    Gem { level: u8 },
    EnlightenmentStone { grade: Grade },
    Medicine { grade: Grade },
    SpiritAnchorJade,
}

/// Authoritative server-wide A+ Trade Gate shared by Market, M01 Stalls, and P2P Trade.
/// Returns the normalized market grade (`Grade::A` or `Grade::S`) or strictly rejects with
/// `GameErrorCode::GradeBelowATradeForbidden`!
pub fn assert_tradeable(data: &GameData, asset: TradeAssetKind) -> Result<Grade, DbError> {
    match asset {
        TradeAssetKind::Equipment { grade }
        | TradeAssetKind::Artifact { grade }
        | TradeAssetKind::Pet { grade }
        | TradeAssetKind::EnlightenmentStone { grade }
        | TradeAssetKind::Medicine { grade } => {
            if grade.is_tradable() {
                Ok(grade)
            } else {
                Err(DbError::rejected(
                    GameErrorCode::GradeBelowATradeForbidden,
                    format!("评级 {:?} 低于 A 级，系统绑定不可交易", grade),
                ))
            }
        }
        TradeAssetKind::Gem { level } => {
            if level < data.gems.tradable_min_level {
                Err(DbError::rejected(
                    GameErrorCode::GradeBelowATradeForbidden,
                    format!(
                        "{level} 级宝石未达可交易门槛（需 >= {} 级）",
                        data.gems.tradable_min_level
                    ),
                ))
            } else if level >= 7 {
                Ok(Grade::S)
            } else {
                Ok(Grade::A)
            }
        }
        TradeAssetKind::SpiritAnchorJade => Ok(Grade::S),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketCategory {
    Equipment,
    Artifact,
    Pet,
    Gem,
    EnlightenmentStone,
    Medicine,
    Jade,
}

fn school_to_key(s: EnlightenmentSchool) -> &'static str {
    match s {
        EnlightenmentSchool::Yanyang => "yanyang",
        EnlightenmentSchool::Youming => "youming",
        EnlightenmentSchool::Jifeng => "jifeng",
        EnlightenmentSchool::Qinglian => "qinglian",
    }
}

fn parse_school(s: &str) -> Result<EnlightenmentSchool, DbError> {
    match s {
        "yanyang" => Ok(EnlightenmentSchool::Yanyang),
        "youming" => Ok(EnlightenmentSchool::Youming),
        "jifeng" => Ok(EnlightenmentSchool::Jifeng),
        "qinglian" => Ok(EnlightenmentSchool::Qinglian),
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown enlightenment school '{other}'"),
        )),
    }
}

/// Authoritative A+ Market / Auction House service backed by ACID SQLite transactions.
pub struct MarketService;

impl MarketService {
    /// Auto-detect owned `item_id` across Equipment / Artifact / Pet tables and list on A+ Market.
    pub fn list_item_by_id(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if price_silver == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "listing price must be > 0",
            ));
        }
        let kind: Option<&'static str> = db.with_conn(|conn| {
            let eq: i64 = conn.query_row(
                "SELECT COUNT(1) FROM items_equipment WHERE item_id = ?1 AND owner_char_id = ?2",
                params![item_id as i64, seller_char_id as i64],
                |r| r.get(0),
            )?;
            if eq > 0 {
                return Ok(Some("equipment"));
            }
            let art: i64 = conn.query_row(
                "SELECT COUNT(1) FROM character_artifacts WHERE item_id = ?1 AND owner_char_id = ?2",
                params![item_id as i64, seller_char_id as i64],
                |r| r.get(0),
            )?;
            if art > 0 {
                return Ok(Some("artifact"));
            }
            let pet: i64 = conn.query_row(
                "SELECT COUNT(1) FROM character_pets WHERE pet_id = ?1 AND owner_char_id = ?2",
                params![item_id as i64, seller_char_id as i64],
                |r| r.get(0),
            )?;
            if pet > 0 {
                return Ok(Some("pet"));
            }
            Ok(None)
        })?;

        match kind {
            Some("equipment") => Self::list_equipment(db, data, seller_char_id, item_id, price_silver),
            Some("artifact") => Self::list_artifact(db, data, seller_char_id, item_id, price_silver),
            Some("pet") => Self::list_pet(db, data, seller_char_id, item_id, price_silver),
            _ => Err(DbError::rejected(
                GameErrorCode::ItemNotFound,
                format!("owned item {item_id} not found"),
            )),
        }
    }

    pub fn list_equipment(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        let grade_str_opt: Option<String> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT grade FROM items_equipment WHERE item_id = ?1 AND owner_char_id = ?2",
                    params![item_id as i64, seller_char_id as i64],
                    |r| r.get(0),
                )
                .optional()?)
        })?;
        let Some(g_str) = grade_str_opt else {
            return Err(DbError::rejected(
                GameErrorCode::ItemNotFound,
                "equipment not found",
            ));
        };
        assert_tradeable(data, TradeAssetKind::Equipment { grade: parse_grade(&g_str)? })?;
        let lid = db.tx_list_equipment_on_market(
            seller_char_id as i64,
            item_id as i64,
            price_silver as i64,
        )?;
        Ok(lid as u64)
    }

    pub fn list_artifact(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        let grade_str_opt: Option<String> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT grade FROM character_artifacts WHERE item_id = ?1 AND owner_char_id = ?2",
                    params![item_id as i64, seller_char_id as i64],
                    |r| r.get(0),
                )
                .optional()?)
        })?;
        let Some(g_str) = grade_str_opt else {
            return Err(DbError::rejected(
                GameErrorCode::ItemNotFound,
                "artifact not found",
            ));
        };
        assert_tradeable(data, TradeAssetKind::Artifact { grade: parse_grade(&g_str)? })?;
        let lid = db.tx_list_artifact_on_market(
            seller_char_id as i64,
            item_id as i64,
            price_silver as i64,
        )?;
        Ok(lid as u64)
    }

    pub fn list_pet(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        pet_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if price_silver == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "price must be > 0",
            ));
        }
        db.with_immediate_tx(|tx| {
            let row: Option<(i64, String, String, String, i64, Option<i64>, i64, i64)> = tx
                .query_row(
                    "SELECT owner_char_id, archetype_id, name, grade, aptitude, loadout_slot, locked_for_listing, version
                     FROM character_pets WHERE pet_id = ?1",
                    [pet_id as i64],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                        ))
                    },
                )
                .optional()?;
            let Some((owner, arch_id, name, g_str, aptitude, loadout_slot, locked, ver)) = row else {
                return Err(DbError::rejected(GameErrorCode::PetNotFound, "pet not found"));
            };
            if owner != seller_char_id as i64 {
                return Err(DbError::rejected(
                    GameErrorCode::PetNotFound,
                    "pet not owned by seller",
                ));
            }
            if locked != 0 || loadout_slot.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "unequip pet from battle loadout before listing",
                ));
            }
            let grade = parse_grade(&g_str)?;
            assert_tradeable(data, TradeAssetKind::Pet { grade })?;

            let now = now_unix_ms();
            let upd = tx.execute(
                "UPDATE character_pets SET locked_for_listing = 1, version = version + 1, updated_at = ?1
                 WHERE pet_id = ?2 AND owner_char_id = ?3 AND locked_for_listing = 0 AND version = ?4",
                params![now, pet_id as i64, seller_char_id as i64, ver],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent lock on pet",
                ));
            }

            let payload = serde_json::json!({
                "pet_id": pet_id,
                "archetype_id": arch_id,
                "name": name,
                "grade": g_str,
                "aptitude": aptitude,
            })
            .to_string();
            tx.execute(
                "INSERT INTO market_listings (
                    seller_char_id, item_type, item_ref_id, item_payload_json, grade,
                    price_silver, status, version, created_at
                 ) VALUES (?1, 'pet', ?2, ?3, ?4, ?5, 'active', 1, ?6)",
                params![
                    seller_char_id as i64,
                    pet_id as i64,
                    payload,
                    grade_str(grade),
                    price_silver as i64,
                    now
                ],
            )?;
            Ok(tx.last_insert_rowid() as u64)
        })
    }

    /// List Lv5+ Gems on A+ Market (`< Lv5` strictly rejected with `GradeBelowATradeForbidden`).
    pub fn list_gems(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        gem_kind: GemKind,
        level: u8,
        count: u32,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if count == 0 || price_silver == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "count and price must be > 0",
            ));
        }
        let market_grade = assert_tradeable(data, TradeAssetKind::Gem { level })?;
        Self::list_stack_in_db(
            db,
            seller_char_id,
            "gem",
            gem_kind_to_str(gem_kind),
            &level.to_string(),
            count,
            market_grade,
            price_silver,
        )
    }

    /// List Grade A/S Enlightenment Stones on A+ Market (`C/B` rejected!).
    pub fn list_enlightenment_stones(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        school: EnlightenmentSchool,
        grade: Grade,
        count: u32,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if count == 0 || price_silver == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "count and price must be > 0",
            ));
        }
        let market_grade = assert_tradeable(data, TradeAssetKind::EnlightenmentStone { grade })?;
        Self::list_stack_in_db(
            db,
            seller_char_id,
            "enlightenment_stone",
            school_to_key(school),
            grade_str(grade),
            count,
            market_grade,
            price_silver,
        )
    }

    /// List Grade A/S Medicines on A+ Market (`C/B` rejected!).
    pub fn list_medicines(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        medicine_id: &str,
        count: u32,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if count == 0 || price_silver == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "count and price must be > 0",
            ));
        }
        let spec = data.medicine(medicine_id).ok_or_else(|| {
            DbError::rejected(
                GameErrorCode::BadRequest,
                format!("unknown medicine '{medicine_id}'"),
            )
        })?;
        let market_grade =
            assert_tradeable(data, TradeAssetKind::Medicine { grade: spec.grade })?;
        Self::list_stack_in_db(
            db,
            seller_char_id,
            "medicine",
            medicine_id,
            grade_str(spec.grade),
            count,
            market_grade,
            price_silver,
        )
    }

    /// List S-grade 「太虚定灵玉」 on A+ Market.
    pub fn list_spirit_anchor_jades(
        db: &Database,
        data: &GameData,
        seller_char_id: u64,
        count: u32,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if count == 0 || price_silver == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "count and price must be > 0",
            ));
        }
        let grade = assert_tradeable(data, TradeAssetKind::SpiritAnchorJade)?;
        db.with_immediate_tx(|tx| {
            let dec = tx.execute(
                "UPDATE characters
                 SET spirit_anchor_jades = spirit_anchor_jades - ?1, version = version + 1
                 WHERE char_id = ?2 AND spirit_anchor_jades >= ?1",
                params![count as i64, seller_char_id as i64],
            )?;
            if dec != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientSpiritAnchorJade,
                    "insufficient 太虚定灵玉 to list",
                ));
            }
            let payload = serde_json::json!({ "count": count }).to_string();
            tx.execute(
                "INSERT INTO market_listings (
                    seller_char_id, item_type, item_ref_id, item_payload_json, grade,
                    price_silver, status, version, created_at
                 ) VALUES (?1, 'jade', 0, ?2, ?3, ?4, 'active', 1, ?5)",
                params![
                    seller_char_id as i64,
                    payload,
                    grade_str(grade),
                    price_silver as i64,
                    now_unix_ms()
                ],
            )?;
            Ok(tx.last_insert_rowid() as u64)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn list_stack_in_db(
        db: &Database,
        seller_char_id: u64,
        item_kind: &str,
        item_key: &str,
        grade_or_level: &str,
        count: u32,
        market_grade: Grade,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        db.with_immediate_tx(|tx| {
            let dec = tx.execute(
                "UPDATE inventory_stacks
                 SET count = count - ?1
                 WHERE owner_char_id = ?2 AND item_kind = ?3 AND item_key = ?4 AND grade_or_level = ?5 AND count >= ?1",
                params![
                    count as i64,
                    seller_char_id as i64,
                    item_kind,
                    item_key,
                    grade_or_level
                ],
            )?;
            if dec != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "insufficient stack quantity to list",
                ));
            }
            let payload = serde_json::json!({
                "item_kind": item_kind,
                "item_key": item_key,
                "grade_or_level": grade_or_level,
                "count": count,
            })
            .to_string();
            tx.execute(
                "INSERT INTO market_listings (
                    seller_char_id, item_type, item_ref_id, item_payload_json, grade,
                    price_silver, status, version, created_at
                 ) VALUES (?1, 'stack', 0, ?2, ?3, ?4, 'active', 1, ?5)",
                params![
                    seller_char_id as i64,
                    payload,
                    grade_str(market_grade),
                    price_silver as i64,
                    now_unix_ms()
                ],
            )?;
            Ok(tx.last_insert_rowid() as u64)
        })
    }

    /// Cancel an active market listing owned by `seller_char_id` and atomically return the escrowed item.
    pub fn cancel_listing(
        db: &Database,
        seller_char_id: u64,
        listing_id: u64,
    ) -> Result<(), DbError> {
        db.with_immediate_tx(|tx| {
            let row: Option<(i64, String, i64, String, String, i64)> = tx
                .query_row(
                    "SELECT seller_char_id, item_type, item_ref_id, item_payload_json, status, version
                     FROM market_listings WHERE listing_id = ?1",
                    [listing_id as i64],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()?;
            let Some((owner, item_type, ref_id, payload_json, status, ver)) = row else {
                return Err(DbError::rejected(
                    GameErrorCode::ListingNotFound,
                    "listing not found",
                ));
            };
            if owner != seller_char_id as i64 {
                return Err(DbError::rejected(
                    GameErrorCode::ListingNotFound,
                    "listing not owned by seller",
                ));
            }
            if status != "active" {
                return Err(DbError::rejected(
                    GameErrorCode::ListingAlreadySold,
                    "listing is no longer active",
                ));
            }
            let now = now_unix_ms();
            let upd = tx.execute(
                "UPDATE market_listings SET status = 'cancelled', version = version + 1, settled_at = ?1
                 WHERE listing_id = ?2 AND status = 'active' AND version = ?3",
                params![now, listing_id as i64, ver],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ListingAlreadySold,
                    "listing state changed concurrently",
                ));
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
                "stack" => {
                    let v: serde_json::Value = serde_json::from_str(&payload_json)?;
                    let k = v["item_kind"].as_str().unwrap_or("");
                    let key = v["item_key"].as_str().unwrap_or("");
                    let gol = v["grade_or_level"].as_str().unwrap_or("");
                    let cnt = v["count"].as_i64().unwrap_or(0);
                    tx.execute(
                        "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                         VALUES (?1, ?2, ?3, ?4, ?5, 1)
                         ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                         DO UPDATE SET count = count + excluded.count",
                        params![owner, k, key, gol, cnt],
                    )?;
                }
                "jade" => {
                    let v: serde_json::Value = serde_json::from_str(&payload_json)?;
                    let cnt = v["count"].as_i64().unwrap_or(1);
                    tx.execute(
                        "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades + ?1, version = version + 1
                         WHERE char_id = ?2",
                        params![cnt, owner],
                    )?;
                }
                _ => {}
            }
            Ok(())
        })
    }

    /// Atomically purchase an active A/S listing with authoritative 5% market tax.
    /// Returns `(buyer_new_silver_balance, seller_net, tax_collected)`.
    pub fn buy_listing(
        db: &Database,
        data: &GameData,
        buyer_char_id: u64,
        listing_id: u64,
    ) -> Result<(u64, u64, u64), DbError> {
        let tax_pct = data.economy.market_tax_pct;
        let (seller_net, tax) =
            db.tx_buy_market_listing(buyer_char_id as i64, listing_id as i64, tax_pct)?;
        let new_bal = db
            .get_character(buyer_char_id as i64)?
            .map(|c| c.silver as u64)
            .unwrap_or(0);
        Ok((new_bal, seller_net as u64, tax as u64))
    }

    /// Query active A/S market listings filtered by grade, category, and optional keyword,
    /// sorted ascending by `price_silver`.
    pub fn query_listings(
        db: &Database,
        data: &GameData,
        grade_filter: Option<Grade>,
        category_filter: Option<MarketCategory>,
        keyword: Option<&str>,
    ) -> Result<Vec<MarketListingView>, DbError> {
        if let Some(g) = grade_filter {
            if !g.is_tradable() {
                return Ok(vec![]);
            }
        }
        let kw = keyword.map(|s| s.trim().to_ascii_lowercase());

        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT m.listing_id, m.seller_char_id, c.name, m.item_type, m.item_ref_id,
                        m.item_payload_json, m.grade, m.price_silver
                 FROM market_listings m
                 JOIN characters c ON c.char_id = m.seller_char_id
                 WHERE m.status = 'active'
                 ORDER BY m.price_silver ASC, m.listing_id ASC",
            )?;
            let raw = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, i64>(1)? as u64,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)? as u64,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, i64>(7)? as u64,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;

            let mut out = Vec::new();
            for (listing_id, seller_char_id, seller_name, item_type, ref_id, payload_json, g_str, price_silver) in raw {
                let grade = parse_grade(&g_str)?;
                if let Some(gf) = grade_filter {
                    if grade != gf {
                        continue;
                    }
                }
                let (cat, payload, search_haystack) =
                    hydrate_market_payload(conn, data, &item_type, ref_id, &payload_json, grade)?;
                if let Some(cf) = category_filter {
                    if cat != cf {
                        continue;
                    }
                }
                if let Some(ref k) = kw {
                    if !k.is_empty() && !search_haystack.to_ascii_lowercase().contains(k) {
                        continue;
                    }
                }
                out.push(MarketListingView {
                    listing_id,
                    seller_char_id,
                    seller_name,
                    grade,
                    price_silver,
                    item: payload,
                });
            }
            Ok(out)
        })
    }
}

fn hydrate_market_payload(
    conn: &rusqlite::Connection,
    data: &GameData,
    item_type: &str,
    ref_id: u64,
    payload_json: &str,
    grade: Grade,
) -> Result<(MarketCategory, MarketItemPayload, String), DbError> {
    match item_type {
        "equipment" => {
            let row = conn.query_row(
                "SELECT slot, name, primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                        potential_active, activated_war_epoch, extension_charges, enlightenment_json
                 FROM items_equipment WHERE item_id = ?1",
                [ref_id as i64],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)? as u32,
                        r.get::<_, i64>(3)? as u32,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, i64>(6)? as u8,
                        r.get::<_, i64>(7)? != 0,
                        r.get::<_, Option<i64>>(8)?.map(|v| v as u32),
                        r.get::<_, i64>(9)? as u32,
                        r.get::<_, Option<String>>(10)?,
                    ))
                },
            )?;
            let slot = parse_equip_slot(&row.0)?;
            let affixes = serde_json::from_str(&row.4).unwrap_or_default();
            let gem_kind = row.5.as_deref().and_then(|s| parse_gem_kind(s).ok());
            let enlightenment = row
                .10
                .as_deref()
                .and_then(|j| serde_json::from_str(j).ok());
            let hay = format!("{} {:?}", row.1, slot);
            Ok((
                MarketCategory::Equipment,
                MarketItemPayload::Equipment(EquipSnapshot {
                    item_id: ref_id,
                    slot,
                    name: row.1,
                    grade,
                    primary_value: row.2,
                    secondary_value: row.3,
                    affixes,
                    gem_kind,
                    gem_level: row.6,
                    potential_active: row.7,
                    activated_war_epoch: row.8,
                    extension_charges: row.9,
                    enlightenment,
                    tradable: true,
                    equipped: false,
                }),
                hay,
            ))
        }
        "artifact" => {
            let row = conn.query_row(
                "SELECT artifact_id, charges, max_charges FROM character_artifacts WHERE item_id = ?1",
                [ref_id as i64],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)? as u16,
                        r.get::<_, i64>(2)? as u16,
                    ))
                },
            )?;
            let name = data
                .artifact(&row.0)
                .map(|a| a.name.as_str())
                .unwrap_or(&row.0);
            let hay = format!("{} {}", row.0, name);
            Ok((
                MarketCategory::Artifact,
                MarketItemPayload::Artifact(ArtifactSlotSnapshot {
                    item_id: ref_id,
                    artifact_id: row.0,
                    grade,
                    charges: row.1,
                    max_charges: row.2,
                    equipped_slot: None,
                    tradable: true,
                }),
                hay,
            ))
        }
        "pet" => {
            let row = conn.query_row(
                "SELECT archetype_id, name, aptitude, traits_json FROM character_pets WHERE pet_id = ?1",
                [ref_id as i64],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)? as u16,
                        r.get::<_, String>(3)?,
                    ))
                },
            )?;
            let arch = data
                .pet(&row.0)
                .ok_or_else(|| DbError::rejected(GameErrorCode::InternalError, "unknown pet"))?;
            let stats = game_core::compute_pet_stats(data, &row.0, row.2).unwrap_or_default();
            let traits = serde_json::from_str(&row.3).unwrap_or_default();
            let hay = format!("{} {}", row.0, row.1);
            Ok((
                MarketCategory::Pet,
                MarketItemPayload::Pet(PetSnapshot {
                    pet_id: ref_id,
                    archetype_id: row.0,
                    name: row.1,
                    role: arch.role,
                    grade,
                    aptitude: row.2,
                    traits,
                    stats,
                    loadout_slot: None,
                    tradable: true,
                }),
                hay,
            ))
        }
        "stack" => {
            let v: serde_json::Value = serde_json::from_str(payload_json)?;
            let kind = v["item_kind"].as_str().unwrap_or("");
            let key = v["item_key"].as_str().unwrap_or("");
            let gol = v["grade_or_level"].as_str().unwrap_or("");
            let count = v["count"].as_u64().unwrap_or(0) as u32;
            match kind {
                "gem" => {
                    let gk = parse_gem_kind(key)?;
                    let level = gol.parse::<u8>().unwrap_or(5);
                    Ok((
                        MarketCategory::Gem,
                        MarketItemPayload::Gem {
                            gem_kind: gk,
                            level,
                            count,
                        },
                        format!("gem {key} lv{level}"),
                    ))
                }
                "enlightenment_stone" => {
                    let school = parse_school(key)?;
                    let g = parse_grade(gol)?;
                    Ok((
                        MarketCategory::EnlightenmentStone,
                        MarketItemPayload::EnlightenmentStone {
                            school,
                            grade: g,
                            count,
                        },
                        format!("enlightenment {key} {gol}"),
                    ))
                }
                _ => {
                    let g = parse_grade(gol).unwrap_or(grade);
                    Ok((
                        MarketCategory::Medicine,
                        MarketItemPayload::Medicine {
                            medicine_id: key.to_string(),
                            grade: g,
                            count,
                        },
                        format!("medicine {key}"),
                    ))
                }
            }
        }
        _ => {
            let v: serde_json::Value = serde_json::from_str(payload_json).unwrap_or_default();
            let count = v["count"].as_u64().unwrap_or(1) as u32;
            Ok((
                MarketCategory::Jade,
                MarketItemPayload::SpiritAnchorJade { count },
                "太虚定灵玉 taixu_spirit_anchor_jade".into(),
            ))
        }
    }
}

// ============================================================================
// 天京仙城 (`M01`) Stall Manager — Shares A+ Trade Gate & ACID Market Escrow
// ============================================================================

#[derive(Debug, Clone)]
pub struct StallView {
    pub owner_char_id: u64,
    pub title: String,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub listing_ids: Vec<u64>,
}

/// Safe-city (`M01` 天京仙城) player stall registry backed by A+ ACID market listings.
#[derive(Default)]
pub struct StallManager {
    stalls: Mutex<HashMap<u64, StallView>>,
}

impl StallManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_stall(
        &self,
        owner_char_id: u64,
        current_map_id: &str,
        pos_x: u16,
        pos_y: u16,
        title: impl Into<String>,
    ) -> Result<StallView, DbError> {
        if current_map_id != "M01" {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "仅允许在天京仙城 (M01) 安全区摆摊",
            ));
        }
        let view = StallView {
            owner_char_id,
            title: title.into(),
            map_id: "M01".into(),
            pos_x,
            pos_y,
            listing_ids: Vec::new(),
        };
        self.stalls.lock().unwrap().insert(owner_char_id, view.clone());
        Ok(view)
    }

    pub fn add_stall_item(
        &self,
        db: &Database,
        data: &GameData,
        owner_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        {
            let guard = self.stalls.lock().unwrap();
            if !guard.contains_key(&owner_char_id) {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "请先在天京仙城开摊",
                ));
            }
        }
        let lid = MarketService::list_item_by_id(db, data, owner_char_id, item_id, price_silver)?;
        if let Some(st) = self.stalls.lock().unwrap().get_mut(&owner_char_id) {
            st.listing_ids.push(lid);
        }
        Ok(lid)
    }

    pub fn buy_from_stall(
        &self,
        db: &Database,
        data: &GameData,
        buyer_char_id: u64,
        stall_owner_char_id: u64,
        listing_id: u64,
    ) -> Result<(u64, u64, u64), DbError> {
        {
            let guard = self.stalls.lock().unwrap();
            let Some(st) = guard.get(&stall_owner_char_id) else {
                return Err(DbError::rejected(
                    GameErrorCode::ListingNotFound,
                    "目标摊位已收摊",
                ));
            };
            if !st.listing_ids.contains(&listing_id) {
                return Err(DbError::rejected(
                    GameErrorCode::ListingNotFound,
                    "该商品不在目标摊位中",
                ));
            }
        }
        let out = MarketService::buy_listing(db, data, buyer_char_id, listing_id)?;
        if let Some(st) = self.stalls.lock().unwrap().get_mut(&stall_owner_char_id) {
            st.listing_ids.retain(|&id| id != listing_id);
        }
        Ok(out)
    }

    pub fn close_stall(&self, db: &Database, owner_char_id: u64) -> Result<(), DbError> {
        let removed = self.stalls.lock().unwrap().remove(&owner_char_id);
        if let Some(st) = removed {
            for lid in st.listing_ids {
                let _ = MarketService::cancel_listing(db, owner_char_id, lid);
            }
        }
        Ok(())
    }

    pub fn list_stalls(&self) -> Vec<StallView> {
        self.stalls.lock().unwrap().values().cloned().collect()
    }
}

// ============================================================================
// Two-Phase Dual-Lock P2P Direct Trade Manager (A+ Redline + Anti-Bait-Switch)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum P2pOfferItem {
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

/// Authoritative two-phase dual-lock P2P direct trade manager (enforces A+ gate & single ACID swap).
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
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "cannot P2P trade with yourself",
            ));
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

    /// Add an A/S item to a participant's P2P trade window (strictly enforces `assert_tradeable`
    /// and resets BOTH sides' lock/confirm states to prevent bait-and-switch scams!).
    pub fn add_offer_item(
        &self,
        db: &Database,
        data: &GameData,
        trade_id: u64,
        char_id: u64,
        item: P2pOfferItem,
    ) -> Result<(), DbError> {
        // Validate A+ redline & ownership immediately BEFORE accepting into trade window
        match &item {
            P2pOfferItem::Equipment { item_id } => {
                let row: Option<(i64, String, String)> = db.with_conn(|conn| {
                    Ok(conn
                        .query_row(
                            "SELECT owner_char_id, grade, location FROM items_equipment WHERE item_id = ?1",
                            [*item_id as i64],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .optional()?)
                })?;
                let Some((owner, g_str, loc)) = row else {
                    return Err(DbError::rejected(GameErrorCode::ItemNotFound, "equipment not found"));
                };
                if owner != char_id as i64 || loc != "bag" {
                    return Err(DbError::rejected(
                        GameErrorCode::ItemLockedInTrade,
                        "equipment must be in bag and owned by trader",
                    ));
                }
                assert_tradeable(data, TradeAssetKind::Equipment { grade: parse_grade(&g_str)? })?;
            }
            P2pOfferItem::Artifact { item_id } => {
                let row: Option<(i64, String, Option<i64>, i64, i64)> = db.with_conn(|conn| {
                    Ok(conn
                        .query_row(
                            "SELECT owner_char_id, grade, equipped_slot, locked_for_listing, consumed
                             FROM character_artifacts WHERE item_id = ?1",
                            [*item_id as i64],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                        )
                        .optional()?)
                })?;
                let Some((owner, g_str, eq_slot, locked, consumed)) = row else {
                    return Err(DbError::rejected(GameErrorCode::ItemNotFound, "artifact not found"));
                };
                if owner != char_id as i64 || eq_slot.is_some() || locked != 0 || consumed != 0 {
                    return Err(DbError::rejected(
                        GameErrorCode::ItemLockedInTrade,
                        "artifact must be unequipped and unlocked",
                    ));
                }
                assert_tradeable(data, TradeAssetKind::Artifact { grade: parse_grade(&g_str)? })?;
            }
            P2pOfferItem::Gem { level, count, .. } => {
                if *count == 0 {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "count must be > 0"));
                }
                assert_tradeable(data, TradeAssetKind::Gem { level: *level })?;
            }
            P2pOfferItem::EnlightenmentStone { grade, count, .. } => {
                if *count == 0 {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "count must be > 0"));
                }
                assert_tradeable(data, TradeAssetKind::EnlightenmentStone { grade: *grade })?;
            }
            P2pOfferItem::SpiritAnchorJade { count } => {
                if *count == 0 {
                    return Err(DbError::rejected(GameErrorCode::BadRequest, "count must be > 0"));
                }
                assert_tradeable(data, TradeAssetKind::SpiritAnchorJade)?;
            }
        }

        let mut guard = self.sessions.lock().unwrap();
        let Some(sess) = guard.get_mut(&trade_id) else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "trade session not found"));
        };
        if char_id == sess.char_a {
            sess.offer_a.items.push(item);
        } else if char_id == sess.char_b {
            sess.offer_b.items.push(item);
        } else {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "not a trade participant"));
        }
        // Anti-bait-and-switch: ANY offer mutation resets locks & confirmations for both sides!
        sess.offer_a.locked = false;
        sess.offer_a.confirmed = false;
        sess.offer_b.locked = false;
        sess.offer_b.confirmed = false;
        Ok(())
    }

    pub fn set_offer_silver(
        &self,
        trade_id: u64,
        char_id: u64,
        silver: u64,
    ) -> Result<(), DbError> {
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

    /// Phase 1: Lock offer.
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

    /// Phase 2: Confirm trade (requires BOTH sides locked first!).
    /// When both sides confirm, atomically settles all assets & silver in ONE SQLite `BEGIN IMMEDIATE` tx!
    /// Returns `Ok(true)` when settlement executed, `Ok(false)` while waiting for counterparty confirmation.
    pub fn confirm_trade(
        &self,
        db: &Database,
        data: &GameData,
        trade_id: u64,
        char_id: u64,
    ) -> Result<bool, DbError> {
        let ready_session: Option<P2pSession> = {
            let mut guard = self.sessions.lock().unwrap();
            let Some(sess) = guard.get_mut(&trade_id) else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "trade session not found"));
            };
            if !(sess.offer_a.locked && sess.offer_b.locked) {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "双方必须先锁定交易内容后才能确认成交",
                ));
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

        let Some(sess) = ready_session else {
            return Ok(false);
        };

        // Single ACID BEGIN IMMEDIATE swap of all A+ items and silver (5% tax sink on silver)
        let tax_pct = data.economy.market_tax_pct as i64;
        db.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            let transfer_side = |from: u64, to: u64, offer: &P2pSideOffer| -> Result<(), DbError> {
                if offer.silver > 0 {
                    let dec = tx.execute(
                        "UPDATE characters SET silver = silver - ?1, version = version + 1
                         WHERE char_id = ?2 AND silver >= ?1",
                        params![offer.silver as i64, from as i64],
                    )?;
                    if dec != 1 {
                        return Err(DbError::rejected(
                            GameErrorCode::InsufficientCurrency,
                            "trader silver insufficient during P2P settlement",
                        ));
                    }
                    let tax = (offer.silver as i64 * tax_pct) / 100;
                    let net = offer.silver as i64 - tax;
                    tx.execute(
                        "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
                        params![net, to as i64],
                    )?;
                }

                for item in &offer.items {
                    match item {
                        P2pOfferItem::Equipment { item_id } => {
                            let moved = tx.execute(
                                "UPDATE items_equipment
                                 SET owner_char_id = ?1, version = version + 1, updated_at = ?2
                                 WHERE item_id = ?3 AND owner_char_id = ?4 AND location = 'bag' AND grade IN ('A', 'S')",
                                params![to as i64, now, *item_id as i64, from as i64],
                            )?;
                            if moved != 1 {
                                return Err(DbError::rejected(
                                    GameErrorCode::ItemLockedInTrade,
                                    "equipment ownership/grade invariant failed during P2P swap",
                                ));
                            }
                        }
                        P2pOfferItem::Artifact { item_id } => {
                            let moved = tx.execute(
                                "UPDATE character_artifacts
                                 SET owner_char_id = ?1, version = version + 1, updated_at = ?2
                                 WHERE item_id = ?3 AND owner_char_id = ?4 AND equipped_slot IS NULL
                                       AND locked_for_listing = 0 AND consumed = 0 AND grade IN ('A', 'S')",
                                params![to as i64, now, *item_id as i64, from as i64],
                            )?;
                            if moved != 1 {
                                return Err(DbError::rejected(
                                    GameErrorCode::ItemLockedInTrade,
                                    "artifact ownership/grade invariant failed during P2P swap",
                                ));
                            }
                        }
                        P2pOfferItem::Gem {
                            gem_kind,
                            level,
                            count,
                        } => {
                            assert_tradeable(data, TradeAssetKind::Gem { level: *level })?;
                            let dec = tx.execute(
                                "UPDATE inventory_stacks SET count = count - ?1
                                 WHERE owner_char_id = ?2 AND item_kind = 'gem' AND item_key = ?3
                                       AND grade_or_level = ?4 AND count >= ?1",
                                params![
                                    *count as i64,
                                    from as i64,
                                    gem_kind_to_str(*gem_kind),
                                    level.to_string()
                                ],
                            )?;
                            if dec != 1 {
                                return Err(DbError::rejected(
                                    GameErrorCode::InsufficientGems,
                                    "insufficient gems during P2P swap",
                                ));
                            }
                            tx.execute(
                                "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                                 VALUES (?1, 'gem', ?2, ?3, ?4, 1)
                                 ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                                 DO UPDATE SET count = count + excluded.count",
                                params![
                                    to as i64,
                                    gem_kind_to_str(*gem_kind),
                                    level.to_string(),
                                    *count as i64
                                ],
                            )?;
                        }
                        P2pOfferItem::EnlightenmentStone {
                            school,
                            grade,
                            count,
                        } => {
                            assert_tradeable(
                                data,
                                TradeAssetKind::EnlightenmentStone { grade: *grade },
                            )?;
                            let dec = tx.execute(
                                "UPDATE inventory_stacks SET count = count - ?1
                                 WHERE owner_char_id = ?2 AND item_kind = 'enlightenment_stone' AND item_key = ?3
                                       AND grade_or_level = ?4 AND count >= ?1",
                                params![
                                    *count as i64,
                                    from as i64,
                                    school_to_key(*school),
                                    grade_str(*grade)
                                ],
                            )?;
                            if dec != 1 {
                                return Err(DbError::rejected(
                                    GameErrorCode::InsufficientEnlightenmentStone,
                                    "insufficient enlightenment stones during P2P swap",
                                ));
                            }
                            tx.execute(
                                "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
                                 VALUES (?1, 'enlightenment_stone', ?2, ?3, ?4, 1)
                                 ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
                                 DO UPDATE SET count = count + excluded.count",
                                params![
                                    to as i64,
                                    school_to_key(*school),
                                    grade_str(*grade),
                                    *count as i64
                                ],
                            )?;
                        }
                        P2pOfferItem::SpiritAnchorJade { count } => {
                            let dec = tx.execute(
                                "UPDATE characters
                                 SET spirit_anchor_jades = spirit_anchor_jades - ?1, version = version + 1
                                 WHERE char_id = ?2 AND spirit_anchor_jades >= ?1",
                                params![*count as i64, from as i64],
                            )?;
                            if dec != 1 {
                                return Err(DbError::rejected(
                                    GameErrorCode::InsufficientSpiritAnchorJade,
                                    "insufficient 太虚定灵玉 during P2P swap",
                                ));
                            }
                            tx.execute(
                                "UPDATE characters
                                 SET spirit_anchor_jades = spirit_anchor_jades + ?1, version = version + 1
                                 WHERE char_id = ?2",
                                params![*count as i64, to as i64],
                            )?;
                        }
                    }
                }
                Ok(())
            };

            transfer_side(sess.char_a, sess.char_b, &sess.offer_a)?;
            transfer_side(sess.char_b, sess.char_a, &sess.offer_b)?;

            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
                 VALUES ('p2p_trade_settled', ?1, ?2, ?3, ?4, ?5)",
                params![
                    sess.char_a as i64,
                    sess.char_b as i64,
                    trade_id as i64,
                    format!(
                        r#"{{"a_silver":{},"b_silver":{},"a_items":{},"b_items":{}}}"#,
                        sess.offer_a.silver,
                        sess.offer_b.silver,
                        sess.offer_a.items.len(),
                        sess.offer_b.items.len()
                    ),
                    now
                ],
            )?;
            Ok(())
        })?;

        Ok(true)
    }
}
