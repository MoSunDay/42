//! C/B Bound Salvage Recycling (`salvage_dust` -> random C/B/A/S equipment forging)
//! and Real-Time Global Economy Observability Metrics (`/metrics`).

use std::sync::atomic::{AtomicU64, Ordering};

use game_core::{generate_equipment, DeterministicRng};
use game_data::{EnlightenmentSchool, EquipSlot, GameData, Grade};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use shared_proto::{EquipSnapshot, GameErrorCode};

use crate::auth::equip_slot_to_str;
use crate::db::{grade_str, now_unix_ms, parse_grade, Database, DbError};

static NEXT_CRAFTED_EQUIP_ID: AtomicU64 = AtomicU64::new(800_000);

fn next_crafted_equip_id() -> u64 {
    NEXT_CRAFTED_EQUIP_ID.fetch_add(1, Ordering::Relaxed)
}

fn school_key(s: EnlightenmentSchool) -> &'static str {
    match s {
        EnlightenmentSchool::Yanyang => "yanyang",
        EnlightenmentSchool::Youming => "youming",
        EnlightenmentSchool::Jifeng => "jifeng",
        EnlightenmentSchool::Qinglian => "qinglian",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SalvageOutcome {
    pub dust_gained: u64,
    pub total_dust: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftOutcome {
    pub equipment: EquipSnapshot,
    pub remaining_dust: u64,
    pub remaining_silver: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradeCounts {
    pub c: u64,
    pub b: u64,
    pub a: u64,
    pub s: u64,
}

/// Real-time authoritative server economy & war-consumption observability snapshot (`GET /metrics`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalEconomyMetrics {
    pub total_characters: u64,
    pub total_silver_supply: u64,
    pub total_salvage_dust_supply: u64,
    pub equipment_stock_by_grade: GradeCounts,
    pub artifact_stock_by_grade: GradeCounts,
    pub pet_stock_by_grade: GradeCounts,
    pub active_potential_equipment_count: u64,
    pub potential_destroyed_total: u64,
    pub last_war_epoch_settled: Option<u32>,
    pub last_war_destroyed_count: u64,
    pub spirit_anchor_jade_stock: u64,
    pub spirit_anchor_jade_consumed_total: u64,
    pub market_active_listings_a: u64,
    pub market_active_listings_s: u64,
    pub market_sold_count: u64,
    pub market_sold_volume_silver: u64,
    pub market_tax_burned_silver: u64,
    pub bound_items_salvaged_total: u64,
    pub crafted_equipment_total: u64,
}

pub struct EconomyService;

impl EconomyService {
    /// Atomically salvage a bound `Grade::C | Grade::B` equipment piece in `'bag'` into `salvage_dust`.
    /// Rejects `Grade::A | Grade::S` items (protects tradable gear) and rejects equipped/listed/destroyed gear.
    pub fn salvage_bound_equipment(
        db: &Database,
        data: &GameData,
        char_id: u64,
        item_id: u64,
    ) -> Result<SalvageOutcome, DbError> {
        db.with_immediate_tx(|tx| {
            let row: Option<(i64, String, String, i64)> = tx
                .query_row(
                    "SELECT owner_char_id, grade, location, version
                     FROM items_equipment WHERE item_id = ?1",
                    [item_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((owner, g_str, location, ver)) = row else {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "equipment not found",
                ));
            };
            if owner != char_id as i64 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemNotFound,
                    "equipment not owned by actor",
                ));
            }
            if location != "bag" {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    format!("equipment in '{location}' cannot be salvaged (must be in bag)"),
                ));
            }
            let grade = parse_grade(&g_str)?;
            let dust_gained: i64 = match grade {
                Grade::C => data.economy.salvage_and_craft.salvage_c_dust as i64,
                Grade::B => data.economy.salvage_and_craft.salvage_b_dust as i64,
                Grade::A | Grade::S => {
                    return Err(DbError::rejected(
                        GameErrorCode::BadRequest,
                        "A/S 级可交易装备不可分解，请通过 A+ 交易行流通",
                    ));
                }
            };

            let now = now_unix_ms();
            let upd = tx.execute(
                "UPDATE items_equipment
                 SET location = 'destroyed', version = version + 1, updated_at = ?1
                 WHERE item_id = ?2 AND owner_char_id = ?3 AND location = 'bag' AND version = ?4",
                params![now, item_id as i64, char_id as i64, ver],
            )?;
            if upd != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::ItemLockedInTrade,
                    "concurrent equipment mutation during salvage",
                ));
            }

            tx.execute(
                "UPDATE characters SET salvage_dust = salvage_dust + ?1, version = version + 1 WHERE char_id = ?2",
                params![dust_gained, char_id as i64],
            )?;
            let total_dust: i64 = tx.query_row(
                "SELECT salvage_dust FROM characters WHERE char_id = ?1",
                [char_id as i64],
                |r| r.get(0),
            )?;

            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('salvage_bound_item', ?1, ?2, ?3, ?4)",
                params![
                    char_id as i64,
                    item_id as i64,
                    format!(r#"{{"kind":"equipment","grade":"{}","dust":{}}}"#, g_str, dust_gained),
                    now
                ],
            )?;
            Ok(SalvageOutcome {
                dust_gained: dust_gained as u64,
                total_dust: total_dust as u64,
            })
        })
    }

    /// Atomically salvage bound `Grade::C | Grade::B` enlightenment stones into `salvage_dust`.
    pub fn salvage_bound_enlightenment_stones(
        db: &Database,
        data: &GameData,
        char_id: u64,
        school: EnlightenmentSchool,
        grade: Grade,
        count: u32,
    ) -> Result<SalvageOutcome, DbError> {
        if count == 0 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "salvage count must be > 0",
            ));
        }
        let dust_per_stone: i64 = match grade {
            Grade::C => (data.economy.salvage_and_craft.salvage_c_dust / 2).max(1) as i64,
            Grade::B => (data.economy.salvage_and_craft.salvage_b_dust / 2).max(1) as i64,
            Grade::A | Grade::S => {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "仅 C/B 级绑定点化石可分解回收",
                ));
            }
        };
        let dust_gained = dust_per_stone * count as i64;
        let key = school_key(school);
        let g_str = grade_str(grade);

        db.with_immediate_tx(|tx| {
            let dec = tx.execute(
                "UPDATE inventory_stacks SET count = count - ?1
                 WHERE owner_char_id = ?2 AND item_kind = 'enlightenment_stone' AND item_key = ?3
                       AND grade_or_level = ?4 AND count >= ?1",
                params![count as i64, char_id as i64, key, g_str],
            )?;
            if dec != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientEnlightenmentStone,
                    "insufficient bound enlightenment stones to salvage",
                ));
            }
            tx.execute(
                "UPDATE characters SET salvage_dust = salvage_dust + ?1, version = version + 1 WHERE char_id = ?2",
                params![dust_gained, char_id as i64],
            )?;
            let total_dust: i64 = tx.query_row(
                "SELECT salvage_dust FROM characters WHERE char_id = ?1",
                [char_id as i64],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('salvage_bound_item', ?1, NULL, ?2, ?3)",
                params![
                    char_id as i64,
                    format!(
                        r#"{{"kind":"enlightenment_stone","school":"{}","grade":"{}","count":{},"dust":{}}}"#,
                        key, g_str, count, dust_gained
                    ),
                    now_unix_ms()
                ],
            )?;
            Ok(SalvageOutcome {
                dust_gained: dust_gained as u64,
                total_dust: total_dust as u64,
            })
        })
    }

    /// Forge a random equipment blank using recycled `salvage_dust` (`100`) + `silver` (`15,000`),
    /// rolling `C:55 / B:30 / A:13 / S:2` weights (with `A/S` blanks immediately tradable on A+ Market!).
    pub fn craft_random_equipment(
        db: &Database,
        data: &GameData,
        char_id: u64,
        slot: EquipSlot,
        seed: u64,
    ) -> Result<CraftOutcome, DbError> {
        let cfg = &data.economy.salvage_and_craft;
        let cost_dust = cfg.craft_cost_dust as i64;
        let cost_silver = cfg.craft_cost_silver as i64;
        let total_w = (cfg.craft_grade_weight_c
            + cfg.craft_grade_weight_b
            + cfg.craft_grade_weight_a
            + cfg.craft_grade_weight_s) as u64;

        let mut rng = DeterministicRng::new(seed ^ char_id.wrapping_mul(0x9E37_79B9));
        let roll = rng.next_u64() % total_w.max(1);
        let grade = if roll < cfg.craft_grade_weight_c as u64 {
            Grade::C
        } else if roll < (cfg.craft_grade_weight_c + cfg.craft_grade_weight_b) as u64 {
            Grade::B
        } else if roll
            < (cfg.craft_grade_weight_c + cfg.craft_grade_weight_b + cfg.craft_grade_weight_a) as u64
        {
            Grade::A
        } else {
            Grade::S
        };

        let item_id = next_crafted_equip_id();
        let eq = generate_equipment(data, item_id, slot, grade, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        let affixes_json = serde_json::to_string(&eq.affixes)?;
        let tradable_int = if eq.tradable { 1 } else { 0 };
        let snap = eq.to_snapshot();

        db.with_immediate_tx(|tx| {
            let debited = tx.execute(
                "UPDATE characters
                 SET salvage_dust = salvage_dust - ?1, silver = silver - ?2, version = version + 1
                 WHERE char_id = ?3 AND salvage_dust >= ?1 AND silver >= ?2",
                params![cost_dust, cost_silver, char_id as i64],
            )?;
            if debited != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientCurrency,
                    format!("打造装备需要 {cost_dust} 灵尘与 {cost_silver} 银两"),
                ));
            }
            let (remaining_dust, remaining_silver): (i64, i64) = tx.query_row(
                "SELECT salvage_dust, silver FROM characters WHERE char_id = ?1",
                [char_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;

            let now = now_unix_ms();
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                    affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                    extension_charges, enlightenment_json, tradable, location, version, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 0, 0, NULL, 0, NULL, ?9, 'bag', 1, ?10)",
                params![
                    item_id as i64,
                    char_id as i64,
                    equip_slot_to_str(slot),
                    eq.name,
                    grade_str(grade),
                    eq.primary_value as i64,
                    eq.secondary_value as i64,
                    affixes_json,
                    tradable_int,
                    now
                ],
            )?;
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('craft_equipment', ?1, ?2, ?3, ?4)",
                params![
                    char_id as i64,
                    item_id as i64,
                    format!(
                        r#"{{"slot":"{}","grade":"{}","tradable":{}}}"#,
                        equip_slot_to_str(slot),
                        grade_str(grade),
                        eq.tradable
                    ),
                    now
                ],
            )?;
            Ok(CraftOutcome {
                equipment: snap,
                remaining_dust: remaining_dust as u64,
                remaining_silver: remaining_silver as u64,
            })
        })
    }

    /// Collect authoritative server-wide economic health & guild-war consumption metrics directly from SQLite.
    pub fn collect_metrics(db: &Database) -> Result<GlobalEconomyMetrics, DbError> {
        db.with_conn(|conn| {
            let (total_characters, total_silver, total_dust, char_jades): (i64, i64, i64, i64) =
                conn.query_row(
                    "SELECT COUNT(1),
                            COALESCE(SUM(silver), 0),
                            COALESCE(SUM(salvage_dust), 0),
                            COALESCE(SUM(spirit_anchor_jades), 0)
                     FROM characters",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;

            let equipment_stock = query_grade_counts(
                conn,
                "SELECT grade, COUNT(1) FROM items_equipment WHERE location != 'destroyed' GROUP BY grade",
            )?;
            let artifact_stock = query_grade_counts(
                conn,
                "SELECT grade, COUNT(1) FROM character_artifacts WHERE consumed = 0 GROUP BY grade",
            )?;
            let pet_stock = query_grade_counts(
                conn,
                "SELECT grade, COUNT(1) FROM character_pets GROUP BY grade",
            )?;

            let active_potential: i64 = conn.query_row(
                "SELECT COUNT(1) FROM items_equipment WHERE potential_active = 1 AND location != 'destroyed'",
                [],
                |r| r.get(0),
            )?;
            let potential_destroyed_total: i64 = conn.query_row(
                "SELECT COUNT(1) FROM items_equipment WHERE potential_active = 1 AND location = 'destroyed'",
                [],
                |r| r.get(0),
            )?;

            let last_war_epoch_settled: Option<i64> = conn
                .query_row(
                    "SELECT MAX(war_epoch) FROM war_epochs WHERE stage = 'settled'",
                    [],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let last_war_destroyed_count: i64 = match last_war_epoch_settled {
                Some(ep) => conn.query_row(
                    "SELECT COUNT(1) FROM items_equipment WHERE destroyed_epoch = ?1",
                    [ep],
                    |r| r.get(0),
                )?,
                None => 0,
            };

            // Count jades currently escrowed on active market listings too
            let mut escrowed_jades = 0i64;
            {
                let mut stmt = conn.prepare(
                    "SELECT item_payload_json FROM market_listings WHERE status = 'active' AND item_type = 'jade'",
                )?;
                let rows = stmt
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                for payload in rows {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload) {
                        escrowed_jades += v["count"].as_i64().unwrap_or(1);
                    }
                }
            }

            let jade_consumed_total: i64 = conn.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'spirit_anchor_jade_applied'",
                [],
                |r| r.get(0),
            )?;

            let market_active_a: i64 = conn.query_row(
                "SELECT COUNT(1) FROM market_listings WHERE status = 'active' AND grade = 'A'",
                [],
                |r| r.get(0),
            )?;
            let market_active_s: i64 = conn.query_row(
                "SELECT COUNT(1) FROM market_listings WHERE status = 'active' AND grade = 'S'",
                [],
                |r| r.get(0),
            )?;
            let (market_sold_count, market_sold_volume): (i64, i64) = conn.query_row(
                "SELECT COUNT(1), COALESCE(SUM(price_silver), 0) FROM market_listings WHERE status = 'sold'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;

            let mut market_tax_burned = 0u64;
            {
                let mut stmt = conn.prepare(
                    "SELECT detail_json FROM audit_logs WHERE action_type = 'market_trade_settled'",
                )?;
                let rows = stmt
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                for d in rows {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&d) {
                        market_tax_burned += v["tax"].as_u64().unwrap_or(0);
                    }
                }
            }

            let bound_salvaged: i64 = conn.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'salvage_bound_item'",
                [],
                |r| r.get(0),
            )?;
            let crafted_total: i64 = conn.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'craft_equipment'",
                [],
                |r| r.get(0),
            )?;

            Ok(GlobalEconomyMetrics {
                total_characters: total_characters as u64,
                total_silver_supply: total_silver as u64,
                total_salvage_dust_supply: total_dust as u64,
                equipment_stock_by_grade: equipment_stock,
                artifact_stock_by_grade: artifact_stock,
                pet_stock_by_grade: pet_stock,
                active_potential_equipment_count: active_potential as u64,
                potential_destroyed_total: potential_destroyed_total as u64,
                last_war_epoch_settled: last_war_epoch_settled.map(|e| e as u32),
                last_war_destroyed_count: last_war_destroyed_count as u64,
                spirit_anchor_jade_stock: (char_jades + escrowed_jades) as u64,
                spirit_anchor_jade_consumed_total: jade_consumed_total as u64,
                market_active_listings_a: market_active_a as u64,
                market_active_listings_s: market_active_s as u64,
                market_sold_count: market_sold_count as u64,
                market_sold_volume_silver: market_sold_volume as u64,
                market_tax_burned_silver: market_tax_burned,
                bound_items_salvaged_total: bound_salvaged as u64,
                crafted_equipment_total: crafted_total as u64,
            })
        })
    }
}

fn query_grade_counts(conn: &rusqlite::Connection, sql: &str) -> Result<GradeCounts, DbError> {
    let mut counts = GradeCounts::default();
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (g, c) in rows {
        match g.as_str() {
            "C" => counts.c = c,
            "B" => counts.b = c,
            "A" => counts.a = c,
            "S" => counts.s = c,
            _ => {}
        }
    }
    Ok(counts)
}
