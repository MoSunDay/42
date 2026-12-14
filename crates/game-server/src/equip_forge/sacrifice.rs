//! Authoritative Turso ACID Equipment Forge Sacrifice (`打造祭炼`) persistence & service.
//!
//! Shares a single persistent per-character sacrifice pool (`character_forge_sacrifice`)
//! across both equipment forging pipelines:
//! - Growth Workshop (`CraftEquipment` -> `IdentifyEquipment`)
//! - XianLife Master Forge (`LifeCommand::ExecuteForgeEquip`)

use game_core::{
    apply_sacrifice_to_pool, compute_guaranteed_min_grade, compute_sacrifice_value,
    empty_forge_sacrifice_pool, forge_sacrifice_to_snapshot, has_active_sacrifice,
    validate_equipment_for_sacrifice, ForgeSacrificePool,
};
use game_data::{GameData, Grade};
use shared_proto::{CharSnapshot, ForgeSacrificeSnapshot, GameErrorCode};

use crate::auth::{row_to_equip_instance, AuthCharService};
use crate::db::{
    grade_str, now_unix_ms, params, Database, DbError, OptionalExtension, TursoConn,
    TursoTx as Transaction,
};

use super::load_owned_equipment_in_tx;

/// Outcome of sacrificing one identified bag equipment into the character's forge furnace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeSacrificeOutcome {
    pub sacrificed_item_id: u64,
    pub sacrificed_name: String,
    pub sacrificed_grade: Grade,
    pub added_value: u32,
    pub pool: ForgeSacrificeSnapshot,
}

/// Pure query loading a character's forge sacrifice pool on a read connection.
pub fn load_forge_sacrifice_pool_conn(
    conn: &TursoConn,
    char_id: u64,
) -> Result<ForgeSacrificePool, DbError> {
    let row = conn
        .query_row(
            "SELECT bing_count, yi_count, jia_count FROM character_forge_sacrifice WHERE char_id = ?1",
            [char_id as i64],
            |r| {
                Ok(ForgeSacrificePool {
                    bing_count: r.get::<_, i64>(0)?.max(0) as u32,
                    yi_count: r.get::<_, i64>(1)?.max(0) as u32,
                    jia_count: r.get::<_, i64>(2)?.max(0) as u32,
                })
            },
        )
        .optional()?;
    Ok(row.unwrap_or_else(empty_forge_sacrifice_pool))
}

/// Pure query loading a character's forge sacrifice pool inside an active ACID transaction.
pub fn load_forge_sacrifice_pool_in_tx(
    tx: &Transaction<'_>,
    char_id: u64,
) -> Result<ForgeSacrificePool, DbError> {
    let row = tx
        .query_row(
            "SELECT bing_count, yi_count, jia_count FROM character_forge_sacrifice WHERE char_id = ?1",
            [char_id as i64],
            |r| {
                Ok(ForgeSacrificePool {
                    bing_count: r.get::<_, i64>(0)?.max(0) as u32,
                    yi_count: r.get::<_, i64>(1)?.max(0) as u32,
                    jia_count: r.get::<_, i64>(2)?.max(0) as u32,
                })
            },
        )
        .optional()?;
    Ok(row.unwrap_or_else(empty_forge_sacrifice_pool))
}

/// Atomically read and reset a character's forge sacrifice pool inside an active craft/forge TX.
/// Returns `(consumed_pool, guaranteed_min_grade)`. When the pool is empty, performs zero writes.
pub fn consume_forge_sacrifice_pool_in_tx(
    tx: &Transaction<'_>,
    char_id: u64,
) -> Result<(ForgeSacrificePool, Option<Grade>), DbError> {
    let pool = load_forge_sacrifice_pool_in_tx(tx, char_id)?;
    if !has_active_sacrifice(pool) {
        return Ok((pool, None));
    }
    let min_grade = compute_guaranteed_min_grade(pool);
    let now = now_unix_ms();
    tx.execute(
        "UPDATE character_forge_sacrifice
         SET bing_count = 0, yi_count = 0, jia_count = 0, updated_at = ?1
         WHERE char_id = ?2",
        params![now, char_id as i64],
    )?;
    Ok((pool, min_grade))
}

/// Atomically sacrifice one identified `丙 / 乙 / 甲` bag equipment into `character_forge_sacrifice`
/// and return the updated pool snapshot plus refreshed authoritative `CharSnapshot`.
pub fn sacrifice_equipment_for_forge_and_sync(
    db: &Database,
    data: &GameData,
    char_id: u64,
    item_id: u64,
) -> Result<(ForgeSacrificeOutcome, CharSnapshot), DbError> {
    let outcome = db.with_immediate_tx(|tx| {
        let row = load_owned_equipment_in_tx(tx, char_id, item_id)?;
        if row.location != "bag" {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "仅背包中未穿戴且未上架的已鉴定丙/乙/甲品装备可投入祭炼",
            ));
        }
        let inst = row_to_equip_instance(&row)?;
        let cur_pool = load_forge_sacrifice_pool_in_tx(tx, char_id)?;
        let added_value = validate_equipment_for_sacrifice(&inst, cur_pool)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        let next_pool = apply_sacrifice_to_pool(cur_pool, inst.grade)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        let now = now_unix_ms();
        let destroyed = tx.execute(
            "UPDATE items_equipment
             SET location = 'destroyed', version = version + 1, updated_at = ?1
             WHERE item_id = ?2 AND owner_char_id = ?3 AND location = 'bag' AND version = ?4",
            params![now, item_id as i64, char_id as i64, row.version],
        )?;
        if destroyed != 1 {
            return Err(DbError::rejected(
                GameErrorCode::ItemLockedInTrade,
                "祭炼装备时发生并发状态变更，请重试",
            ));
        }

        tx.execute(
            "INSERT INTO character_forge_sacrifice (char_id, bing_count, yi_count, jia_count, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(char_id) DO UPDATE SET
                 bing_count = excluded.bing_count,
                 yi_count = excluded.yi_count,
                 jia_count = excluded.jia_count,
                 updated_at = excluded.updated_at",
            params![
                char_id as i64,
                next_pool.bing_count as i64,
                next_pool.yi_count as i64,
                next_pool.jia_count as i64,
                now
            ],
        )?;

        let snap = forge_sacrifice_to_snapshot(next_pool);
        let min_grade_json = snap
            .guaranteed_min_grade
            .map(|g| format!(r#""{}""#, grade_str(g)))
            .unwrap_or_else(|| "null".to_string());
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('forge_sacrifice_equipment', ?1, ?2, ?3, ?4)",
            params![
                char_id as i64,
                item_id as i64,
                format!(
                    r#"{{"grade":"{}","added_value":{},"bing_count":{},"yi_count":{},"jia_count":{},"sacrifice_value":{},"guaranteed_min_grade":{}}}"#,
                    grade_str(inst.grade),
                    added_value,
                    snap.bing_count,
                    snap.yi_count,
                    snap.jia_count,
                    compute_sacrifice_value(next_pool),
                    min_grade_json
                ),
                now
            ],
        )?;

        Ok(ForgeSacrificeOutcome {
            sacrificed_item_id: item_id,
            sacrificed_name: inst.name,
            sacrificed_grade: inst.grade,
            added_value,
            pool: snap,
        })
    })?;

    let char_snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    Ok((outcome, char_snap))
}
