//! Authoritative Pet Progression Realm (`L01` 万灵栖境) server coordinator:
//! - Walking hidden-encounter step accumulation & safe-zone exclusion
//! - Lure incense (`item_pet_lure_incense`) ACID consumption & duration tracking
//! - Live `PetRealmStatus` query hydration from Turso (`pet_realm_spawns` + `character_pet_realm_state`)

pub mod battle_bridge;
pub mod hidden_encounter;
pub mod hourly_broadcast;
pub mod hourly_spawn;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::PetInstance;
use game_data::{GameData, Grade};
use shared_proto::{
    GameErrorCode, PetRealmSpawnState, PetRealmSpawnView, ServerMsg,
};

use crate::db::{params, parse_grade, Database, DbError, OptionalExtension, TursoConn};
use crate::inventory::{tx_consume_items, ItemCost};
use crate::world::WorldManager;

use hidden_encounter::{
    compute_hidden_step_aura_pct, compute_verified_steps, evaluate_step_trigger, is_encounter_tile,
};

/// Result of processing one validated `MoveTo` packet inside `L01`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidStepResult {
    pub triggered: bool,
    pub aura_pct: u8,
    pub aura_changed: bool,
    pub lure_active: bool,
    pub lure_expires_at_ms: Option<u64>,
    pub encounter_seed: u64,
}

/// Pure calculation of the next hourly spawn wall-clock boundary (unix ms).
pub const fn next_hourly_spawn_boundary_ms(now_ms: u64, interval_secs: u64) -> u64 {
    let interval_ms = if interval_secs == 0 {
        3_600_000
    } else {
        interval_secs.saturating_mul(1_000)
    };
    ((now_ms / interval_ms).saturating_add(1)).saturating_mul(interval_ms)
}

/// Parse persisted `pet_realm_spawns.state` column to wire enum.
pub fn parse_spawn_state(raw: &str) -> PetRealmSpawnState {
    match raw {
        "available" => PetRealmSpawnState::Available,
        "engaged" => PetRealmSpawnState::Engaged,
        "captured" => PetRealmSpawnState::Captured,
        "defeated" => PetRealmSpawnState::Defeated,
        _ => PetRealmSpawnState::Expired,
    }
}

/// Query a character's active lure incense expiration timestamp (`Some(ms)` only if `> now_ms`).
pub fn load_lure_expires_at_ms(
    conn: &TursoConn,
    char_id: u64,
    now_ms: u64,
) -> Result<Option<u64>, DbError> {
    let exp_opt: Option<i64> = conn
        .query_row(
            "SELECT lure_expires_at FROM character_pet_realm_state WHERE char_id = ?1",
            params![char_id as i64],
            |r| r.get(0),
        )
        .optional()?;
    let active = exp_opt
        .and_then(|v| u64::try_from(v).ok())
        .filter(|&exp| exp > now_ms);
    Ok(active)
}

/// Load currently active (`available` / `engaged` and unexpired) hourly spawns for `map_id`.
pub fn load_active_spawns_from_db(
    conn: &TursoConn,
    data: &GameData,
    map_id: &str,
    now_ms: u64,
) -> Result<Vec<PetRealmSpawnView>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT s.spawn_id, s.hour_bucket, s.archetype_id, s.pet_snapshot_json,
                s.grade, s.rating_score, s.pos_x, s.pos_y, s.state,
                c.name, s.expires_at
         FROM pet_realm_spawns s
         LEFT JOIN characters c ON c.char_id = s.engaged_by_char_id
         WHERE s.map_id = ?1
           AND s.state IN ('available', 'engaged')
           AND s.expires_at > ?2
         ORDER BY s.spawned_at DESC",
    )?;
    let mut rows = stmt.query(params![map_id, now_ms as i64])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let spawn_id: i64 = row.get(0)?;
        let hour_bucket: i64 = row.get(1)?;
        let archetype_id: String = row.get(2)?;
        let snapshot_json: String = row.get(3)?;
        let grade_raw: String = row.get(4)?;
        let rating_score: i64 = row.get(5)?;
        let pos_x: i64 = row.get(6)?;
        let pos_y: i64 = row.get(7)?;
        let state_raw: String = row.get(8)?;
        let engaged_by_name: Option<String> = row.get(9)?;
        let expires_at: i64 = row.get(10)?;

        let arch = data.pet(&archetype_id);
        let parsed_pet: Option<PetInstance> = serde_json::from_str(&snapshot_json).ok();
        let pet_name = parsed_pet
            .as_ref()
            .map(|p| p.name.clone())
            .or_else(|| arch.map(|a| a.name.clone()))
            .unwrap_or_else(|| archetype_id.clone());
        let asset_id = arch
            .map(|a| a.asset_id.clone())
            .unwrap_or_else(|| "pet_paopao".to_string());
        let grade = parse_grade(&grade_raw).unwrap_or(Grade::Bing);

        out.push(PetRealmSpawnView {
            spawn_id: spawn_id.max(0) as u64,
            wave_hour_epoch: hour_bucket.max(0) as u64,
            archetype_id,
            pet_name,
            asset_id,
            grade,
            rating_score: rating_score.clamp(0, u16::MAX as i64) as u16,
            pos_x: pos_x.clamp(0, u16::MAX as i64) as u16,
            pos_y: pos_y.clamp(0, u16::MAX as i64) as u16,
            state: parse_spawn_state(&state_raw),
            engaged_by_name,
            expires_at_ms: expires_at.max(0) as u64,
        });
    }
    Ok(out)
}

/// Thread-safe server coordinator for `L01` hidden encounters, hourly Bing+ waves & lure incense.
pub struct PetRealmManager {
    step_counters: Mutex<HashMap<u64, u16>>,
    step_nonce: AtomicU64,
    hourly: hourly_spawn::HourlySpawnCoordinator,
}

impl Default for PetRealmManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PetRealmManager {
    pub fn new() -> Self {
        Self {
            step_counters: Mutex::new(HashMap::new()),
            step_nonce: AtomicU64::new(1),
            hourly: hourly_spawn::HourlySpawnCoordinator::new(),
        }
    }

    pub fn hourly(&self) -> &hourly_spawn::HourlySpawnCoordinator {
        &self.hourly
    }

    pub fn recover_or_spawn_current_wave(
        &self,
        db: &Database,
        data: &GameData,
        now_ms: u64,
        recover_orphaned_engaged: bool,
    ) -> Result<hourly_spawn::WaveTickOutcome, DbError> {
        self.hourly
            .recover_or_spawn_current_wave(db, data, now_ms, recover_orphaned_engaged)
    }

    pub fn force_spawn_admin_wave(
        &self,
        db: &Database,
        data: &GameData,
        now_ms: u64,
    ) -> Result<(PetRealmSpawnView, String), DbError> {
        self.hourly.force_spawn_admin_wave(db, data, now_ms)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_engaged_spawn(
        &self,
        db: &Database,
        data: &GameData,
        spawn_id: u64,
        team_a_won: bool,
        winner_char_id: Option<u64>,
        was_captured: bool,
        now_ms: u64,
    ) -> Result<Option<(PetRealmSpawnView, String)>, DbError> {
        self.hourly.finish_engaged_spawn(
            db,
            data,
            spawn_id,
            team_a_won,
            winner_char_id,
            was_captured,
            now_ms,
        )
    }

    /// Clear accumulated hidden-encounter steps for `char_id` (e.g. map change or battle exit).
    pub fn reset_steps(&self, char_id: u64) {
        self.step_counters.lock().unwrap().remove(&char_id);
    }

    /// Read current accumulated step count for `char_id` (testing & telemetry).
    pub fn current_steps(&self, char_id: u64) -> u16 {
        self.step_counters
            .lock()
            .unwrap()
            .get(&char_id)
            .copied()
            .unwrap_or(0)
    }

    /// Compute current spiritual aura progress percentage (`0..=100`) for `char_id`.
    pub fn current_aura_pct(&self, data: &GameData, char_id: u64) -> u8 {
        let steps = self.current_steps(char_id);
        let cfg = &data.pet_realm.hidden_encounter;
        compute_hidden_step_aura_pct(steps, cfg.grace_steps, cfg.pity_steps)
    }

    /// Process a post-validated `MoveTo` step for `char_id` on `map_id`.
    /// Returns `None` if not on `L01`, currently in battle, inside a safe region (`plaza`),
    /// or if the move had zero real displacement.
    #[allow(clippy::too_many_arguments)]
    pub fn on_valid_step(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        char_id: u64,
        map_id: &str,
        old_pos: (u16, u16),
        new_pos: (u16, u16),
        now_ms: u64,
    ) -> Option<ValidStepResult> {
        if map_id != data.pet_realm.map_id {
            return None;
        }
        if let Some((_, ent)) = world.get_entity(char_id) {
            if ent.in_battle {
                return None;
            }
        }
        let region_kinds = world.region_kinds_at(map_id, new_pos.0, new_pos.1);
        if !is_encounter_tile(&data.pet_realm, &region_kinds) {
            return None;
        }
        let delta_steps = compute_verified_steps(old_pos, new_pos);
        if delta_steps == 0 {
            return None;
        }

        let nonce = self.step_nonce.fetch_add(1, Ordering::Relaxed);
        let step_seed = char_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ now_ms.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ nonce.wrapping_mul(0x94D0_49BB_1331_11EB)
            ^ ((u64::from(new_pos.0) << 16) | u64::from(new_pos.1));

        let (prev_aura, outcome) = {
            let mut guard = self.step_counters.lock().unwrap();
            let prev = guard.get(&char_id).copied().unwrap_or(0);
            let cfg = &data.pet_realm.hidden_encounter;
            let prev_aura = compute_hidden_step_aura_pct(prev, cfg.grace_steps, cfg.pity_steps);
            let outcome = evaluate_step_trigger(data, prev, delta_steps, step_seed);
            if outcome.steps_after == 0 {
                guard.remove(&char_id);
            } else {
                guard.insert(char_id, outcome.steps_after);
            }
            (prev_aura, outcome)
        };

        let lure_expires_at_ms = db
            .with_conn(|c| load_lure_expires_at_ms(c, char_id, now_ms))
            .ok()
            .flatten();

        Some(ValidStepResult {
            triggered: outcome.triggered,
            aura_pct: outcome.aura_pct,
            aura_changed: outcome.triggered || outcome.aura_pct != prev_aura,
            lure_active: lure_expires_at_ms.is_some(),
            lure_expires_at_ms,
            encounter_seed: outcome.trigger_seed,
        })
    }

    /// Atomically consume 1 `item_pet_lure_incense` from bag and extend `lure_expires_at` in Turso.
    pub fn use_lure_incense(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        now_ms: u64,
    ) -> Result<u64, DbError> {
        let item_id = data.pet_realm.lure_incense_item_id.clone();
        let duration_ms = data.pet_realm.lure_incense_duration_secs.saturating_mul(1_000);
        if duration_ms == 0 {
            return Err(DbError::rejected(
                GameErrorCode::InternalError,
                "引灵香持续时间配置无效",
            ));
        }
        db.with_immediate_tx(|tx| {
            tx_consume_items(
                tx,
                data,
                char_id,
                &[ItemCost::bag(&item_id, 1)],
                "pet_realm_use_lure_incense",
            )?;
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT lure_expires_at FROM character_pet_realm_state WHERE char_id = ?1",
                    params![char_id as i64],
                    |r| r.get(0),
                )
                .optional()?;
            let base_ms = existing
                .and_then(|v| u64::try_from(v).ok())
                .unwrap_or(0)
                .max(now_ms);
            let new_expires_ms = base_ms.saturating_add(duration_ms);
            tx.execute(
                "INSERT INTO character_pet_realm_state (char_id, lure_expires_at, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(char_id) DO UPDATE SET
                   lure_expires_at = excluded.lure_expires_at,
                   updated_at = excluded.updated_at",
                params![char_id as i64, new_expires_ms as i64, now_ms as i64],
            )?;
            let detail = serde_json::json!({
                "item_def_id": item_id,
                "lure_expires_at_ms": new_expires_ms,
            })
            .to_string();
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, detail_json, created_at)
                 VALUES ('pet_realm_use_lure_incense', ?1, ?2, ?3)",
                params![char_id as i64, detail, now_ms as i64],
            )?;
            Ok(new_expires_ms)
        })
    }

    /// Build an authoritative `ServerMsg::PetRealmStatus` snapshot for `char_id` on `map_id`.
    pub fn query_status(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        map_id: &str,
        now_ms: u64,
    ) -> Result<ServerMsg, DbError> {
        let target_map = if map_id.is_empty() {
            data.pet_realm.map_id.as_str()
        } else {
            map_id
        };
        let (active_spawns, lure_expires_at_ms) = db.with_conn(|c| {
            let spawns = load_active_spawns_from_db(c, data, target_map, now_ms)?;
            let lure = load_lure_expires_at_ms(c, char_id, now_ms)?;
            Ok((spawns, lure))
        })?;
        let next_hourly_spawn_ms =
            next_hourly_spawn_boundary_ms(now_ms, data.pet_realm.hourly_spawn.interval_secs);
        let hidden_step_aura_pct = if target_map == data.pet_realm.map_id {
            self.current_aura_pct(data, char_id)
        } else {
            0
        };
        Ok(ServerMsg::PetRealmStatus {
            map_id: target_map.to_string(),
            active_spawns,
            next_hourly_spawn_ms,
            lure_expires_at_ms,
            hidden_step_aura_pct,
        })
    }
}
