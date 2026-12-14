//! Hourly visible spawn battle-outcome finalization, map/agent broadcast helpers,
//! and the Tokio background hourly scheduler task.

use std::sync::Arc;
use std::time::Duration;

use game_data::{GameData, Grade};
use shared_proto::{AgentEventKind, PetRealmSpawnState, PetRealmSpawnView, ServerMsg};

use crate::db::{params, Database, DbError};
use crate::net::gateway::shield::now_unix_ms;
use crate::net::gateway::GatewayState;
use crate::net::session::SessionManager;
use crate::world::WorldManager;

use super::hourly_spawn::{HourlySpawnCoordinator, WaveTickOutcome};

/// Lowercase canonical SQL grade tag matching `0011_pet_realm.sql` CHECK constraints.
pub const fn pet_realm_grade_lower(grade: Grade) -> &'static str {
    match grade {
        Grade::Wu => "wu",
        Grade::Ding => "ding",
        Grade::Bing => "bing",
        Grade::Yi => "yi",
        Grade::Jia => "jia",
    }
}

/// Chinese display label for Tiangan grades.
pub const fn grade_cn_label(grade: Grade) -> &'static str {
    match grade {
        Grade::Wu => "戊",
        Grade::Ding => "丁",
        Grade::Bing => "丙",
        Grade::Yi => "乙",
        Grade::Jia => "甲",
    }
}

/// Deterministically pick a scenic spawn anchor on `map_wanling_sanctuary`.
pub fn pick_spawn_anchor(data: &GameData, seed: u64) -> (u16, u16, String) {
    let anchors = &data.pet_realm.hourly_spawn.spawn_anchors;
    if anchors.is_empty() {
        return (28, 21, "万灵古坛".to_string());
    }
    let idx = (seed as usize) % anchors.len();
    let a = &anchors[idx];
    (a.x, a.y, a.label.clone())
}


impl HourlySpawnCoordinator {
    /// Roll back an engage lock if battle creation failed prior to entering combat.
    pub fn rollback_engage_lock(&self, db: &Database, spawn_id: u64, now_ms: u64) {
        let mut guard = self.inner.lock().unwrap();
        if let Some(rec) = guard.get_mut(&spawn_id) {
            if rec.state == PetRealmSpawnState::Engaged {
                let next_state = if now_ms < rec.expires_at_ms {
                    PetRealmSpawnState::Available
                } else {
                    PetRealmSpawnState::Expired
                };
                let state_str = if next_state == PetRealmSpawnState::Available {
                    "available"
                } else {
                    "expired"
                };
                let _ = db.with_immediate_tx(|tx| {
                    tx.execute(
                        "UPDATE pet_realm_spawns
                         SET state = ?1, engaged_by_char_id = NULL, updated_at = ?2
                         WHERE spawn_id = ?3 AND state = 'engaged'",
                        params![state_str, now_ms as i64, spawn_id as i64],
                    )?;
                    Ok(())
                });
                rec.state = next_state;
                rec.engaged_by_char_id = None;
                rec.engaged_by_name = None;
            }
        }
    }

    /// Finalize an engaged hourly boss battle:
    /// - Victory -> `Captured` (if captured) or `Defeated` (permanent close)
    /// - Retreat / Wipe -> `Available` (if unexpired, reopening contention) or `Expired`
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
        let mut guard = self.inner.lock().unwrap();
        let Some(rec) = guard.get_mut(&spawn_id) else {
            return Ok(None);
        };
        let (next_state, db_state, notice) = if team_a_won {
            if was_captured {
                (
                    PetRealmSpawnState::Captured,
                    "captured",
                    format!(
                        "【万灵栖境】整点{}品「{}」已被道友成功收入灵囊！",
                        grade_cn_label(rec.pet.grade),
                        rec.pet.name
                    ),
                )
            } else {
                (
                    PetRealmSpawnState::Defeated,
                    "defeated",
                    format!(
                        "【万灵栖境】整点{}品「{}」护灵使团已被击破退散！",
                        grade_cn_label(rec.pet.grade),
                        rec.pet.name
                    ),
                )
            }
        } else if now_ms < rec.expires_at_ms {
            (
                PetRealmSpawnState::Available,
                "available",
                format!(
                    "【万灵栖境】挑战者退走，{}品「{}」重新现身于（{},{}），道友速往争锋！",
                    grade_cn_label(rec.pet.grade),
                    rec.pet.name,
                    rec.pos_x,
                    rec.pos_y
                ),
            )
        } else {
            (
                PetRealmSpawnState::Expired,
                "expired",
                format!("【万灵栖境】整点「{}」已遁入灵雾消散。", rec.pet.name),
            )
        };

        let win_i64 = if team_a_won {
            winner_char_id.map(|v| v as i64)
        } else {
            None
        };
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE pet_realm_spawns
                 SET state = ?1, engaged_by_char_id = NULL, winner_char_id = ?2, updated_at = ?3
                 WHERE spawn_id = ?4",
                params![db_state, win_i64, now_ms as i64, spawn_id as i64],
            )?;
            Ok(())
        })?;

        rec.state = next_state;
        rec.engaged_by_char_id = None;
        rec.engaged_by_name = None;
        rec.winner_char_id = if team_a_won { winner_char_id } else { None };
        let view = rec.to_view(data);
        if !matches!(next_state, PetRealmSpawnState::Available) {
            guard.remove(&spawn_id);
        }
        Ok(Some((view, notice)))
    }
}

/// Broadcast a freshly spawned hourly Bing+ wave to `L01` + `M01` and subscribed agents.
pub fn broadcast_hourly_spawn(
    world: &WorldManager,
    sessions: &SessionManager,
    data: &GameData,
    view: &PetRealmSpawnView,
    anchor_label: &str,
) -> (usize, usize) {
    let notice = format!(
        "【万灵栖境·整点灵兽】{}品「{}」（评分{}）现身{}（{},{}）！",
        grade_cn_label(view.grade),
        view.pet_name,
        view.rating_score,
        anchor_label,
        view.pos_x,
        view.pos_y
    );
    let update_msg = ServerMsg::PetRealmSpawnUpdate {
        map_id: data.pet_realm.map_id.clone(),
        spawn: Some(view.clone()),
        notice: notice.clone(),
    };
    let mut players = world.broadcast_to_map(&data.pet_realm.map_id, update_msg.clone());
    players += world.broadcast_to_map("M01", update_msg);

    let alert = ServerMsg::AgentAlert {
        kind: AgentEventKind::PetRealmHourlySpawn,
        summary: notice,
        detail_json: serde_json::json!({
            "map_id": data.pet_realm.map_id,
            "spawn_id": view.spawn_id,
            "wave_hour_epoch": view.wave_hour_epoch,
            "archetype_id": view.archetype_id,
            "pet_name": view.pet_name,
            "grade": pet_realm_grade_lower(view.grade),
            "rating_score": view.rating_score,
            "pos_x": view.pos_x,
            "pos_y": view.pos_y,
            "anchor_label": anchor_label,
            "expires_at_ms": view.expires_at_ms,
        })
        .to_string(),
    };
    let agents =
        sessions.broadcast_agent_alert_to_subscribers(AgentEventKind::PetRealmHourlySpawn, alert);
    (players, agents)
}

/// Broadcast a spawn state transition (`Engaged` / `Available` rollback / `Captured` / `Defeated`) on `L01`.
pub fn broadcast_spawn_state_update(
    world: &WorldManager,
    map_id: &str,
    view: PetRealmSpawnView,
    notice: String,
) -> usize {
    world.broadcast_to_map(
        map_id,
        ServerMsg::PetRealmSpawnUpdate {
            map_id: map_id.to_string(),
            spawn: Some(view),
            notice,
        },
    )
}

/// Spawn the background Tokio hourly ticker that checks for new hour buckets & expires old waves.
pub fn spawn_hourly_ticker_task(
    state: Arc<GatewayState>,
    mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(15));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                _ = ticker.tick() => {
                    let now = now_unix_ms();
                    if let Ok(WaveTickOutcome::Spawned { view, anchor_label }) =
                        state.pet_realm.recover_or_spawn_current_wave(&state.db, &state.data, now, false)
                    {
                        state.anticheat.record_pet_realm_spawn_broadcast(view.spawn_id, now);
                        broadcast_hourly_spawn(&state.world, &state.sessions, &state.data, &view, &anchor_label);
                    }
                }
            }
        }
    });
}
