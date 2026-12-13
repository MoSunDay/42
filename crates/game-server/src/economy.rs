//! C/B Bound Salvage Recycling (`salvage_dust` -> random C/B/A/S equipment forging)
//! and Real-Time Global Economy Observability Metrics (`/metrics`).

use game_core::{generate_equipment, DeterministicRng};
use game_data::{EnlightenmentSchool, EquipSlot, GameData, Grade};
use crate::db::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use shared_proto::{EquipSnapshot, GameErrorCode};

use crate::auth::equip_slot_to_str;
use crate::db::{grade_str, now_unix_ms, parse_grade, Database, DbError, EntityDomainTag};
pub use crate::economy_metrics::{
    collect_global_economy_metrics, CategoryEconomyMetrics, GlobalEconomyMetrics, GradeCounts,
};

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

pub struct EconomyService;

impl EconomyService {
    /// Atomically salvage a bound `Grade::Ding | Grade::Bing` equipment piece in `'bag'` into `salvage_dust`.
    /// Rejects `Grade::Yi | Grade::Jia` items (protects tradable gear) and rejects equipped/listed/destroyed gear.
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
                Grade::Wu => data.economy.salvage_and_craft.salvage_wu_dust as i64,
                Grade::Ding => data.economy.salvage_and_craft.salvage_ding_dust as i64,
                Grade::Bing | Grade::Yi | Grade::Jia => {
                    return Err(DbError::rejected(
                        GameErrorCode::BadRequest,
                        "丙/乙/甲品可交易装备不可分解，请通过交易行流通",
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

    /// Atomically salvage bound `Grade::Ding | Grade::Bing` enlightenment stones into `salvage_dust`.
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
            Grade::Wu => (data.economy.salvage_and_craft.salvage_wu_dust / 2).max(1) as i64,
            Grade::Ding => (data.economy.salvage_and_craft.salvage_ding_dust / 2).max(1) as i64,
            Grade::Bing | Grade::Yi | Grade::Jia => {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "仅戊/丁品绑定点化石可分解回收",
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
        let total_w = (cfg.craft_grade_weight_wu
            + cfg.craft_grade_weight_ding
            + cfg.craft_grade_weight_bing
            + cfg.craft_grade_weight_yi
            + cfg.craft_grade_weight_jia) as u64;

        let mut rng = DeterministicRng::new(seed ^ char_id.wrapping_mul(0x9E37_79B9));
        let mut roll = rng.next_u64() % total_w.max(1);
        let grade = if roll < cfg.craft_grade_weight_wu as u64 {
            Grade::Wu
        } else {
            roll -= cfg.craft_grade_weight_wu as u64;
            if roll < cfg.craft_grade_weight_ding as u64 {
                Grade::Ding
            } else {
                roll -= cfg.craft_grade_weight_ding as u64;
                if roll < cfg.craft_grade_weight_bing as u64 {
                    Grade::Bing
                } else {
                    roll -= cfg.craft_grade_weight_bing as u64;
                    if roll < cfg.craft_grade_weight_yi as u64 {
                        Grade::Yi
                    } else {
                        Grade::Jia
                    }
                }
            }
        };

        let item_id = db.next_item_uid(EntityDomainTag::Equipment)?.raw();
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

            let slot_str = equip_slot_to_str(slot);
            let app_id = if eq.appearance_id.trim().is_empty() {
                crate::db::default_appearance_id_for_slot(slot_str)
            } else {
                eq.appearance_id.as_str()
            };
            let now = now_unix_ms();
            tx.execute(
                "INSERT INTO items_equipment (
                    item_id, owner_char_id, slot, name, grade, appearance_id, identified,
                    primary_value, secondary_value, affixes_json, gem_kind, gem_level,
                    potential_active, activated_war_epoch, extension_charges,
                    enlightenment_json, tradable, location, version, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, NULL, 0, 0, NULL, 0, NULL, ?10, 'bag', 1, ?11)",
                params![
                    item_id as i64,
                    char_id as i64,
                    slot_str,
                    eq.name,
                    grade_str(grade),
                    app_id,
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
                equipment: snap.clone(),
                remaining_dust: remaining_dust as u64,
                remaining_silver: remaining_silver as u64,
            })
        })
    }

    /// Collect authoritative server-wide economic health & guild-war consumption metrics directly from Turso.
    pub fn collect_metrics(db: &Database) -> Result<GlobalEconomyMetrics, DbError> {
        collect_global_economy_metrics(db)
    }
}
