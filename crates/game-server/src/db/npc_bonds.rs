//! ACID Turso persistence operations for XianBond (`npc_bonds` and `npc_daily_talks`).

use std::collections::HashMap;

use shared_proto::GameErrorCode;
use xianbond::apply_affinity_delta;

use crate::db::{now_unix_ms, params, Database, DbError, TursoTx};

/// Persistent relationship record between one character and one humanized NPC.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NpcBondRow {
    pub char_id: u64,
    pub npc_id: String,
    pub affinity: u16,
    pub talk_count_total: u32,
    pub pk_wins: u32,
    pub pk_losses: u32,
    pub party_battles: u32,
    pub last_talk_day: i64,
    pub last_gift_day: i64,
    pub updated_at_ms: i64,
}

impl Database {
    /// Load all persisted NPC bond records for `char_id`, indexed by `npc_id`.
    pub fn load_npc_bonds(&self, char_id: u64) -> Result<HashMap<String, NpcBondRow>, DbError> {
        self.with_immediate_tx(|conn| {
        let mut stmt = conn.prepare(
            "SELECT npc_id, affinity, talk_count_total, pk_wins, pk_losses, party_battles, \
             last_talk_day, last_gift_day, updated_at_ms \
             FROM npc_bonds WHERE char_id = ?1",
        )?;
        let mut rows = stmt.query(params![char_id as i64])?;
        let mut map = HashMap::new();
        while let Some(r) = rows.next()? {
            let npc_id: String = r.get(0)?;
            let row = NpcBondRow {
                char_id,
                npc_id: npc_id.clone(),
                affinity: r.get::<_, i64>(1)?.clamp(0, u16::MAX as i64) as u16,
                talk_count_total: r.get::<_, i64>(2)?.max(0) as u32,
                pk_wins: r.get::<_, i64>(3)?.max(0) as u32,
                pk_losses: r.get::<_, i64>(4)?.max(0) as u32,
                party_battles: r.get::<_, i64>(5)?.max(0) as u32,
                last_talk_day: r.get::<_, i64>(6)?.max(0),
                last_gift_day: r.get::<_, i64>(7)?.max(0),
                updated_at_ms: r.get(8)?,
            };
            map.insert(npc_id, row);
        }
        Ok(map)
        })
    }

    /// Load a single `(char_id, npc_id)` bond record (returns default zeroed row if unseen).
    pub fn get_npc_bond(&self, char_id: u64, npc_id: &str) -> Result<NpcBondRow, DbError> {
        let all = self.load_npc_bonds(char_id)?;
        Ok(all.get(npc_id).cloned().unwrap_or_else(|| NpcBondRow {
            char_id,
            npc_id: npc_id.to_string(),
            ..Default::default()
        }))
    }

    /// List all distinct `npc_id`s that `char_id` has socially conversed with on `reset_day`.
    pub fn list_daily_talked_npcs(&self, char_id: u64, reset_day: i64) -> Result<Vec<String>, DbError> {
        self.with_immediate_tx(|conn| {
        let mut stmt = conn.prepare(
            "SELECT npc_id FROM npc_daily_talks \
             WHERE char_id = ?1 AND reset_day = ?2 ORDER BY created_at_ms ASC",
        )?;
        let mut rows = stmt.query(params![char_id as i64, reset_day])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(r.get::<_, String>(0)?);
        }
        Ok(out)
        })
    }

    /// Atomically record a new daily social talk with `npc_id` and apply base affinity gain.
    pub fn record_daily_npc_talk(
        &self,
        char_id: u64,
        reset_day: i64,
        npc_id: &str,
        event_kind: &str,
        affinity_delta: i16,
    ) -> Result<NpcBondRow, DbError> {
        self.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            tx.execute(
                "INSERT OR IGNORE INTO npc_daily_talks \
                 (char_id, reset_day, npc_id, event_kind, event_resolved, created_at_ms) \
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![char_id as i64, reset_day, npc_id, event_kind, now],
            )?;
            let existing = read_bond_in_tx(tx, char_id, npc_id)?;
            let updated = NpcBondRow {
                char_id,
                npc_id: npc_id.to_string(),
                affinity: apply_affinity_delta(existing.affinity, affinity_delta),
                talk_count_total: existing.talk_count_total.saturating_add(1),
                pk_wins: existing.pk_wins,
                pk_losses: existing.pk_losses,
                party_battles: existing.party_battles,
                last_talk_day: reset_day,
                last_gift_day: existing.last_gift_day,
                updated_at_ms: now,
            };
            upsert_bond_in_tx(tx, &updated)?;
            Ok(updated)
        })
    }

    /// Adjust affinity and optionally grant silver reward + mark today's event resolved.
    pub fn apply_npc_event_settlement(
        &self,
        char_id: u64,
        reset_day: i64,
        npc_id: &str,
        affinity_delta: i16,
        silver_reward: u64,
        pk_outcome: Option<bool>,
    ) -> Result<NpcBondRow, DbError> {
        self.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            let mut row = read_bond_in_tx(tx, char_id, npc_id)?;
            row.affinity = apply_affinity_delta(row.affinity, affinity_delta);
            match pk_outcome {
                Some(true) => row.pk_wins = row.pk_wins.saturating_add(1),
                Some(false) => row.pk_losses = row.pk_losses.saturating_add(1),
                None => {}
            }
            row.updated_at_ms = now;
            upsert_bond_in_tx(tx, &row)?;
            tx.execute(
                "UPDATE npc_daily_talks SET event_resolved = 1 \
                 WHERE char_id = ?1 AND reset_day = ?2 AND npc_id = ?3",
                params![char_id as i64, reset_day, npc_id],
            )?;
            if silver_reward > 0 {
                tx.execute(
                    "UPDATE characters SET silver = silver + ?1 WHERE char_id = ?2",
                    params![silver_reward as i64, char_id as i64],
                )?;
            }
            Ok(row)
        })
    }

    /// Atomically spend `silver_cost` once per `(char_id, npc_id, reset_day)` to grant gift affinity.
    pub fn gift_npc_with_silver(
        &self,
        char_id: u64,
        reset_day: i64,
        npc_id: &str,
        silver_cost: u64,
        affinity_delta: i16,
    ) -> Result<NpcBondRow, GameErrorCode> {
        let res = self.with_immediate_tx(|tx| {
            let mut row = read_bond_in_tx(tx, char_id, npc_id)?;
            if row.last_gift_day == reset_day {
                return Err(DbError::Domain { code: GameErrorCode::DailyQuotaExhausted, message: "already gifted today".into() });
            }
            let silver: i64 = tx.query_row(
                "SELECT silver FROM characters WHERE char_id = ?1",
                params![char_id as i64],
                |r| r.get(0),
            )?;
            if (silver as u64) < silver_cost {
                return Err(DbError::Domain { code: GameErrorCode::InsufficientCurrency, message: "insufficient silver".into() });
            }
            tx.execute(
                "UPDATE characters SET silver = silver - ?1 WHERE char_id = ?2",
                params![silver_cost as i64, char_id as i64],
            )?;
            row.affinity = apply_affinity_delta(row.affinity, affinity_delta);
            row.last_gift_day = reset_day;
            row.updated_at_ms = now_unix_ms();
            upsert_bond_in_tx(tx, &row)?;
            Ok(row)
        });
        res.map_err(|e| e.error_code())
    }

    /// Credit `+party_battles` & affinity gain to every NPC companion that fought alongside `char_id`.
    pub fn record_npc_party_battle_wins(
        &self,
        char_id: u64,
        npc_ids: &[String],
        affinity_gain: i16,
    ) -> Result<(), DbError> {
        if npc_ids.is_empty() {
            return Ok(());
        }
        self.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            for npc_id in npc_ids {
                let mut row = read_bond_in_tx(tx, char_id, npc_id)?;
                row.party_battles = row.party_battles.saturating_add(1);
                row.affinity = apply_affinity_delta(row.affinity, affinity_gain);
                row.updated_at_ms = now;
                upsert_bond_in_tx(tx, &row)?;
            }
            Ok(())
        })
    }
}

fn read_bond_in_tx(tx: &TursoTx<'_>, char_id: u64, npc_id: &str) -> Result<NpcBondRow, DbError> {
    let mut stmt = tx.prepare(
        "SELECT affinity, talk_count_total, pk_wins, pk_losses, party_battles, \
         last_talk_day, last_gift_day, updated_at_ms \
         FROM npc_bonds WHERE char_id = ?1 AND npc_id = ?2",
    )?;
    let mut rows = stmt.query(params![char_id as i64, npc_id])?;
    if let Some(r) = rows.next()? {
        Ok(NpcBondRow {
            char_id,
            npc_id: npc_id.to_string(),
            affinity: r.get::<_, i64>(0)?.clamp(0, u16::MAX as i64) as u16,
            talk_count_total: r.get::<_, i64>(1)?.max(0) as u32,
            pk_wins: r.get::<_, i64>(2)?.max(0) as u32,
            pk_losses: r.get::<_, i64>(3)?.max(0) as u32,
            party_battles: r.get::<_, i64>(4)?.max(0) as u32,
            last_talk_day: r.get::<_, i64>(5)?.max(0),
            last_gift_day: r.get::<_, i64>(6)?.max(0),
            updated_at_ms: r.get(7)?,
        })
    } else {
        Ok(NpcBondRow {
            char_id,
            npc_id: npc_id.to_string(),
            ..Default::default()
        })
    }
}

fn upsert_bond_in_tx(tx: &TursoTx<'_>, row: &NpcBondRow) -> Result<(), DbError> {
    tx.execute(
        "INSERT INTO npc_bonds \
         (char_id, npc_id, affinity, talk_count_total, pk_wins, pk_losses, party_battles, \
          last_talk_day, last_gift_day, updated_at_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
         ON CONFLICT(char_id, npc_id) DO UPDATE SET \
           affinity = excluded.affinity, \
           talk_count_total = excluded.talk_count_total, \
           pk_wins = excluded.pk_wins, \
           pk_losses = excluded.pk_losses, \
           party_battles = excluded.party_battles, \
           last_talk_day = excluded.last_talk_day, \
           last_gift_day = excluded.last_gift_day, \
           updated_at_ms = excluded.updated_at_ms",
        params![
            row.char_id as i64,
            row.npc_id.as_str(),
            row.affinity as i64,
            row.talk_count_total as i64,
            row.pk_wins as i64,
            row.pk_losses as i64,
            row.party_battles as i64,
            row.last_talk_day,
            row.last_gift_day,
            row.updated_at_ms,
        ],
    )?;
    Ok(())
}
