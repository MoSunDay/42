//! Hourly guaranteed Bing+ visible spawn (明雷) coordinator: Turso crash recovery,
//! single-wave-per-hour persistence, and atomic `Available -> Engaged` contention lock.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::{roll_guaranteed_bing_plus_pet, DeterministicRng, PetInstance};
use game_data::{GameData, Grade};
use shared_proto::{GameErrorCode, PetRealmSpawnState, PetRealmSpawnView};

use crate::db::{params, parse_grade, Database, DbError, OptionalExtension};

use super::parse_spawn_state;

/// Maximum Chebyshev tile distance from an hourly spawn anchor to initiate battle.
pub const MAX_ENGAGE_DISTANCE_TILES: u16 = 6;

/// Pure calculation of the hourly bucket index (`unix_secs / interval_secs`).
pub const fn hour_bucket_for_ms(now_ms: u64, interval_secs: u64) -> u64 {
    let step = if interval_secs == 0 { 3600 } else { interval_secs };
    (now_ms / 1000) / step
}

/// Pure Chebyshev engage proximity check on `L01`.
pub const fn is_within_engage_distance(player_pos: (u16, u16), spawn_pos: (u16, u16)) -> bool {
    let dx = player_pos.0.abs_diff(spawn_pos.0);
    let dy = player_pos.1.abs_diff(spawn_pos.1);
    let cheb = if dx > dy { dx } else { dy };
    cheb <= MAX_ENGAGE_DISTANCE_TILES
}

use super::hourly_broadcast::{pet_realm_grade_lower, pick_spawn_anchor};

/// Authoritative in-memory record mirroring an active `pet_realm_spawns` row.
#[derive(Debug, Clone)]
pub struct HourlySpawnRecord {
    pub spawn_id: u64,
    pub map_id: String,
    pub hour_bucket: u64,
    pub pet: PetInstance,
    pub pos_x: u16,
    pub pos_y: u16,
    pub anchor_label: String,
    pub state: PetRealmSpawnState,
    pub engaged_by_char_id: Option<u64>,
    pub engaged_by_name: Option<String>,
    pub winner_char_id: Option<u64>,
    pub spawned_at_ms: u64,
    pub expires_at_ms: u64,
}

impl HourlySpawnRecord {
    pub fn to_view(&self, data: &GameData) -> PetRealmSpawnView {
        let asset_id = data
            .pet(&self.pet.archetype_id)
            .map(|a| a.asset_id.clone())
            .unwrap_or_else(|| "pet_paopao".to_string());
        PetRealmSpawnView {
            spawn_id: self.spawn_id,
            wave_hour_epoch: self.hour_bucket,
            archetype_id: self.pet.archetype_id.clone(),
            pet_name: self.pet.name.clone(),
            asset_id,
            grade: self.pet.grade,
            rating_score: self.pet.rating_score,
            pos_x: self.pos_x,
            pos_y: self.pos_y,
            state: self.state,
            engaged_by_name: self.engaged_by_name.clone(),
            expires_at_ms: self.expires_at_ms,
        }
    }
}

/// Outcome of an hourly wave recovery/spawn tick.
#[derive(Debug, Clone)]
pub enum WaveTickOutcome {
    Spawned {
        view: PetRealmSpawnView,
        anchor_label: String,
    },
    Existing(Option<PetRealmSpawnView>),
}

type PersistedSpawnRow = (i64, String, String, i64, i64, String, Option<i64>, i64, i64);

/// Thread-safe coordinator guarding hourly wave persistence & atomic engage contention locks.
pub struct HourlySpawnCoordinator {
    pub(super) inner: Mutex<HashMap<u64, HourlySpawnRecord>>,
    wave_nonce: AtomicU64,
}

impl Default for HourlySpawnCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl HourlySpawnCoordinator {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            wave_nonce: AtomicU64::new(1),
        }
    }

    /// Return all currently active (`Available` / `Engaged` and unexpired) spawn views from cache.
    pub fn active_views(&self, data: &GameData, now_ms: u64) -> Vec<PetRealmSpawnView> {
        let guard = self.inner.lock().unwrap();
        let mut out: Vec<PetRealmSpawnView> = guard
            .values()
            .filter(|r| {
                matches!(
                    r.state,
                    PetRealmSpawnState::Available | PetRealmSpawnState::Engaged
                ) && r.expires_at_ms > now_ms
            })
            .map(|r| r.to_view(data))
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.spawn_id));
        out
    }

    /// Expire stale waves, recover crash-orphaned `engaged` rows, and ensure strictly ONE
    /// Bing+ wave exists for `(map_id, hour_bucket)` with zero double-spawn across restarts.
    pub fn recover_or_spawn_current_wave(
        &self,
        db: &Database,
        data: &GameData,
        now_ms: u64,
        recover_orphaned_engaged: bool,
    ) -> Result<WaveTickOutcome, DbError> {
        let map_id = data.pet_realm.map_id.as_str();
        let bucket = hour_bucket_for_ms(now_ms, data.pet_realm.hourly_spawn.interval_secs);

        let mut guard = self.inner.lock().unwrap();
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE pet_realm_spawns
                 SET state = 'expired', engaged_by_char_id = NULL, updated_at = ?1
                 WHERE map_id = ?2 AND state IN ('available', 'engaged') AND expires_at <= ?1",
                params![now_ms as i64, map_id],
            )?;
            if recover_orphaned_engaged {
                tx.execute(
                    "UPDATE pet_realm_spawns
                     SET state = 'available', engaged_by_char_id = NULL, updated_at = ?1
                     WHERE map_id = ?2 AND state = 'engaged' AND expires_at > ?1",
                    params![now_ms as i64, map_id],
                )?;
            }
            Ok(())
        })?;
        guard.retain(|_, r| {
            matches!(
                r.state,
                PetRealmSpawnState::Available | PetRealmSpawnState::Engaged
            ) && r.expires_at_ms > now_ms
        });

        let existing_row: Option<PersistedSpawnRow> = db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT spawn_id, pet_snapshot_json, grade, pos_x, pos_y, state,
                        engaged_by_char_id, spawned_at, expires_at
                 FROM pet_realm_spawns WHERE map_id = ?1 AND hour_bucket = ?2",
                params![map_id, bucket as i64],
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
                        r.get(8)?,
                    ))
                },
            )
            .optional()?)
        })?;

        if let Some((sid, snap_json, grade_raw, px, py, state_raw, eng_cid, spawned_at, expires_at)) =
            existing_row
        {
            let state = parse_spawn_state(&state_raw);
            let spawn_id = sid.max(0) as u64;
            let expires_ms = expires_at.max(0) as u64;
            if matches!(
                state,
                PetRealmSpawnState::Available | PetRealmSpawnState::Engaged
            ) && expires_ms > now_ms
            {
                if let Ok(mut pet) = serde_json::from_str::<PetInstance>(&snap_json) {
                    if let Ok(g) = parse_grade(&grade_raw) {
                        pet.grade = g;
                    }
                    let rec = HourlySpawnRecord {
                        spawn_id,
                        map_id: map_id.to_string(),
                        hour_bucket: bucket,
                        pet,
                        pos_x: px.max(0) as u16,
                        pos_y: py.max(0) as u16,
                        anchor_label: "万灵古坛".to_string(),
                        state,
                        engaged_by_char_id: eng_cid.and_then(|v| u64::try_from(v).ok()),
                        engaged_by_name: None,
                        winner_char_id: None,
                        spawned_at_ms: spawned_at.max(0) as u64,
                        expires_at_ms: expires_ms,
                    };
                    let view = rec.to_view(data);
                    guard.insert(spawn_id, rec);
                    return Ok(WaveTickOutcome::Existing(Some(view)));
                }
            }
            return Ok(WaveTickOutcome::Existing(None));
        }

        let rec = self.insert_fresh_wave_locked(db, data, bucket, now_ms, &mut guard)?;
        Ok(WaveTickOutcome::Spawned {
            view: rec.to_view(data),
            anchor_label: rec.anchor_label,
        })
    }

    /// Admin/ops manual trigger: expires active available waves and spawns a guaranteed Bing+ wave.
    pub fn force_spawn_admin_wave(
        &self,
        db: &Database,
        data: &GameData,
        now_ms: u64,
    ) -> Result<(PetRealmSpawnView, String), DbError> {
        let map_id = data.pet_realm.map_id.as_str();
        let cur_bucket = hour_bucket_for_ms(now_ms, data.pet_realm.hourly_spawn.interval_secs);
        let mut guard = self.inner.lock().unwrap();
        let next_bucket: u64 = db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE pet_realm_spawns SET state = 'expired', updated_at = ?1
                 WHERE map_id = ?2 AND state = 'available'",
                params![now_ms as i64, map_id],
            )?;
            let max_b: Option<i64> = tx.query_row(
                "SELECT MAX(hour_bucket) FROM pet_realm_spawns WHERE map_id = ?1",
                params![map_id],
                |r| r.get(0),
            )?;
            let candidate = max_b.map(|v| (v.max(0) as u64).saturating_add(1)).unwrap_or(cur_bucket);
            Ok(candidate.max(cur_bucket))
        })?;
        guard.retain(|_, r| r.state == PetRealmSpawnState::Engaged && r.expires_at_ms > now_ms);
        let rec = self.insert_fresh_wave_locked(db, data, next_bucket, now_ms, &mut guard)?;
        Ok((rec.to_view(data), rec.anchor_label))
    }

    fn insert_fresh_wave_locked(
        &self,
        db: &Database,
        data: &GameData,
        hour_bucket: u64,
        now_ms: u64,
        guard: &mut HashMap<u64, HourlySpawnRecord>,
    ) -> Result<HourlySpawnRecord, DbError> {
        let map_id = data.pet_realm.map_id.as_str();
        let nonce = self.wave_nonce.fetch_add(1, Ordering::Relaxed);
        let seed = hour_bucket.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ now_ms.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ nonce.wrapping_mul(0x94D0_49BB_1331_11EB);
        let mut rng = DeterministicRng::new(seed);
        let ephemeral_pet_id = 800_000_000u64 + (seed & 0x0FFF_FFFF);
        let pet = roll_guaranteed_bing_plus_pet(data, ephemeral_pet_id, &mut rng)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        if pet.grade < Grade::Bing {
            return Err(DbError::rejected(
                GameErrorCode::InternalError,
                "整点明雷召唤兽品阶违反丙+红线",
            ));
        }
        let (pos_x, pos_y, anchor_label) = pick_spawn_anchor(data, rng.next_u64());
        let expires_at_ms =
            now_ms.saturating_add(data.pet_realm.hourly_spawn.lifetime_secs.saturating_mul(1_000));
        let snapshot_json = serde_json::to_string(&pet)?;
        let g_str = pet_realm_grade_lower(pet.grade);

        let spawn_id: u64 = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO pet_realm_spawns
                 (map_id, hour_bucket, archetype_id, pet_snapshot_json, grade, rating_score,
                  pos_x, pos_y, state, spawned_at, expires_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'available', ?9, ?10, ?9)",
                params![
                    map_id,
                    hour_bucket as i64,
                    pet.archetype_id.as_str(),
                    snapshot_json.as_str(),
                    g_str,
                    i64::from(pet.rating_score),
                    i64::from(pos_x),
                    i64::from(pos_y),
                    now_ms as i64,
                    expires_at_ms as i64
                ],
            )?;
            let sid: i64 = tx.query_row(
                "SELECT spawn_id FROM pet_realm_spawns WHERE map_id = ?1 AND hour_bucket = ?2",
                params![map_id, hour_bucket as i64],
                |r| r.get(0),
            )?;
            Ok(sid.max(0) as u64)
        })?;

        let rec = HourlySpawnRecord {
            spawn_id,
            map_id: map_id.to_string(),
            hour_bucket,
            pet,
            pos_x,
            pos_y,
            anchor_label,
            state: PetRealmSpawnState::Available,
            engaged_by_char_id: None,
            engaged_by_name: None,
            winner_char_id: None,
            spawned_at_ms: now_ms,
            expires_at_ms,
        };
        guard.insert(spawn_id, rec.clone());
        Ok(rec)
    }

    /// Atomic `Available -> Engaged` contention lock (memory mutex + Turso conditional UPDATE).
    #[allow(clippy::too_many_arguments)]
    pub fn try_engage_spawn(
        &self,
        db: &Database,
        data: &GameData,
        spawn_id: u64,
        leader_char_id: u64,
        leader_name: &str,
        player_map: &str,
        player_pos: (u16, u16),
        now_ms: u64,
    ) -> Result<(HourlySpawnRecord, PetRealmSpawnView), GameErrorCode> {
        if player_map != data.pet_realm.map_id {
            return Err(GameErrorCode::PetRealmSpawnUnavailable);
        }
        let mut guard = self.inner.lock().unwrap();
        let Some(rec) = guard.get_mut(&spawn_id) else {
            return Err(GameErrorCode::PetRealmSpawnUnavailable);
        };
        if rec.state != PetRealmSpawnState::Available || now_ms >= rec.expires_at_ms {
            return Err(GameErrorCode::PetRealmSpawnUnavailable);
        }
        if !is_within_engage_distance(player_pos, (rec.pos_x, rec.pos_y)) {
            return Err(GameErrorCode::InvalidTarget);
        }
        let updated = db
            .with_immediate_tx(|tx| {
                Ok(tx.execute(
                    "UPDATE pet_realm_spawns
                     SET state = 'engaged', engaged_by_char_id = ?1, updated_at = ?2
                     WHERE spawn_id = ?3 AND state = 'available' AND expires_at > ?2",
                    params![leader_char_id as i64, now_ms as i64, spawn_id as i64],
                )?)
            })
            .map_err(|_| GameErrorCode::InternalError)?;
        if updated == 0 {
            return Err(GameErrorCode::PetRealmSpawnUnavailable);
        }
        rec.state = PetRealmSpawnState::Engaged;
        rec.engaged_by_char_id = Some(leader_char_id);
        rec.engaged_by_name = Some(leader_name.to_string());
        let view = rec.to_view(data);
        Ok((rec.clone(), view))
    }
}
