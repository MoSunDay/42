//! 7-day cycle settlement, publication & zero-reset persistence (`rollover_all_professions_in_tx`).
//!
//! At the end of every 7-day cycle (`war_epoch`):
//! 1. Archives final four-track rankings into `life_rank_history` (`rolled_score = 0`);
//! 2. Clears EVERY crafter's cycle ranking score (`season_score`) strictly to `0`;
//! 3. Publishes settled ranks onto `character_life_profiles` (`active_rank`, `active_rank_score`,
//!    `active_rank_epoch = war_epoch`) so the published results take effect throughout the NEW 7-day cycle;
//! 4. Preserves permanent total score (`lifetime_score`) and updates historical `best_rank`.

use std::collections::BTreeMap;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::WireLifeSkillKind;
use xianlife::ports::{life_skill_key, RankLedgerRow};
use xianlife::ranking::settle_and_publish_cycle;

use crate::db::{params, Database, DbError, TursoTx};
use crate::life_adapter::{domain_skill_to_wire, parse_domain_profession};

/// Summary returned when a 7-day life-skill cycle settles, publishes, and resets ranking scores to 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeEpochRolloverSummary {
    pub war_epoch: u32,
    pub already_rolled_over: bool,
    pub archived_entries: u32,
    pub updated_profiles: u32,
    pub sovereigns: Vec<(WireLifeSkillKind, u64, String, u64)>,
}

/// Atomically settle a closing 7-day cycle: publish results for the new cycle & reset `season_score` to 0.
///
/// Strictly idempotent per `war_epoch` (safe across retries and `settle_war_epoch_atomic`).
pub fn rollover_all_professions_in_tx(
    tx: &TursoTx<'_>,
    _data: &GameData,
    war_epoch: u32,
    now_ms: i64,
) -> Result<LifeEpochRolloverSummary, DbError> {
    let existing_hist: i64 = tx.query_row(
        "SELECT COUNT(1) FROM life_rank_history WHERE war_epoch = ?1",
        params![war_epoch as i64],
        |r| r.get(0),
    )?;
    let existing_audit: i64 = tx.query_row(
        "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'life_epoch_rollover' AND entity_id = ?1",
        params![war_epoch as i64],
        |r| r.get(0),
    )?;
    if existing_hist > 0 || existing_audit > 0 {
        return Ok(LifeEpochRolloverSummary {
            war_epoch,
            already_rolled_over: true,
            archived_entries: 0,
            updated_profiles: 0,
            sovereigns: Vec::new(),
        });
    }

    let mut rows: Vec<RankLedgerRow> = Vec::new();
    let mut names_by_cid: BTreeMap<u64, String> = BTreeMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT lp.char_id, c.name, lp.profession, lp.season_score,
                    lp.lifetime_score, lp.total_crafts, lp.best_rank
             FROM character_life_profiles lp
             JOIN characters c ON c.char_id = lp.char_id
             WHERE lp.profession IS NOT NULL",
        )?;
        let mut q = stmt.query(())?;
        while let Some(r) = q.next()? {
            let prof_raw: Option<String> = r.get(2)?;
            let Some(profession) = parse_domain_profession(prof_raw.as_deref()) else {
                continue;
            };
            let char_id = r.get::<_, i64>(0)? as u64;
            let char_name: String = r.get(1)?;
            names_by_cid.insert(char_id, char_name.clone());
            rows.push(RankLedgerRow {
                char_id,
                char_name,
                profession,
                season_score: r.get::<_, i64>(3)?.max(0) as u64,
                lifetime_score: r.get::<_, i64>(4)?.max(0) as u64,
                total_crafts: r.get::<_, i64>(5)?.max(0) as u64,
                best_rank: r.get::<_, Option<i64>>(6)?.map(|v| v.max(1) as u32),
            });
        }
    }

    let patches = settle_and_publish_cycle(&rows, war_epoch);
    let mut archived_entries = 0_u32;
    let mut updated_profiles = 0_u32;
    let mut sovereigns: Vec<(WireLifeSkillKind, u64, String, u64)> = Vec::new();

    for patch in &patches {
        if let Some(final_rank) = patch.archived_epoch_rank {
            tx.execute(
                "INSERT OR IGNORE INTO life_rank_history (
                    war_epoch, profession, char_id, final_rank, season_score, rolled_score, recorded_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![
                    war_epoch as i64,
                    life_skill_key(patch.profession),
                    patch.char_id as i64,
                    final_rank as i64,
                    patch.previous_season_score as i64,
                    now_ms
                ],
            )?;
            archived_entries += 1;
            if final_rank == 1 {
                let name = names_by_cid.get(&patch.char_id).cloned().unwrap_or_default();
                sovereigns.push((
                    domain_skill_to_wire(patch.profession),
                    patch.char_id,
                    name,
                    patch.previous_season_score,
                ));
            }
        }

        // Always update every active profession row: reset cycle `season_score = 0`,
        // publish new-cycle active rank/score (clearing expired previous champions to NULL/0),
        // and NEVER touch permanent `lifetime_score`.
        tx.execute(
            "UPDATE character_life_profiles
             SET season_score = 0,
                 best_rank = ?1,
                 active_rank = ?2,
                 active_rank_score = ?3,
                 active_rank_epoch = ?4,
                 version = version + 1,
                 updated_at = ?5
             WHERE char_id = ?6",
            params![
                patch.next_best_rank.map(|r| r as i64),
                patch.next_active_rank.map(|r| r as i64),
                patch.next_active_rank_score as i64,
                war_epoch as i64,
                now_ms,
                patch.char_id as i64
            ],
        )?;
        updated_profiles += 1;
    }

    let detail = serde_json::json!({
        "war_epoch": war_epoch,
        "cycle_days": 7,
        "reset_to_zero": true,
        "archived_entries": archived_entries,
        "updated_profiles": updated_profiles,
        "sovereigns": sovereigns,
    })
    .to_string();
    tx.execute(
        "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
         VALUES ('life_epoch_rollover', 0, ?1, ?2, ?3)",
        params![war_epoch as i64, detail, now_ms],
    )?;

    Ok(LifeEpochRolloverSummary {
        war_epoch,
        already_rolled_over: false,
        archived_entries,
        updated_profiles,
        sovereigns,
    })
}

/// Standalone atomic wrapper settling and publishing one 7-day life-skill cycle.
pub fn settle_and_publish_life_cycle(
    db: &Database,
    data: &GameData,
    closing_epoch: u32,
    now_ms: i64,
) -> Result<LifeEpochRolloverSummary, DbError> {
    db.with_immediate_tx(|tx| rollover_all_professions_in_tx(tx, data, closing_epoch, now_ms))
}
