//! Live WebSocket RPC handlers & shared stepping helpers for `xianmeng pet-realm ...`.

use std::time::Duration;

use game_data::GameData;
use serde_json::{json, Value};
use shared_proto::{
    BattleSide, BattleSnapshot, CharSnapshot, ClientMsg, ItemContainer, PetRealmSpawnView,
    ServerMsg,
};

use crate::cli::CliArgs;
use crate::cli_pet_realm::PetRealmAction;
use crate::output::CliOutput;

use super::pet_realm_ops::{handle_engage, handle_patrol};
use super::{connect_and_authenticate, recv_matching, AuthedConn};

pub(crate) const CAPTURE_ROPE_ID: &str = "item_pet_capture_rope";
pub(crate) const CAPTURE_JADE_NET_ID: &str = "item_pet_capture_jade_net";

/// Wide clockwise obstacle-free loop inside `L01` `shrine` (`x=25..28, y=21..24`, zero A<->B reversals).
pub(crate) const L01_PATROL_LOOP: &[(u16, u16)] = &[
    (26, 24),
    (25, 24),
    (25, 23),
    (25, 22),
    (25, 21),
    (26, 21),
    (27, 21),
    (28, 21),
    (28, 22),
    (28, 23),
    (28, 24),
    (27, 24),
];

pub(crate) fn bag_item_count(snap: Option<&CharSnapshot>, item_def_id: &str) -> u32 {
    snap.map(|c| {
        c.inventory
            .stacks
            .iter()
            .filter(|s| s.container == ItemContainer::Bag && s.item_def_id == item_def_id)
            .map(|s| s.count)
            .sum()
    })
    .unwrap_or(0)
}

pub(crate) fn capturable_targets_json(snap: &BattleSnapshot) -> Vec<Value> {
    snap.units
        .iter()
        .filter(|u| {
            u.alive
                && u.pet_meta
                    .as_ref()
                    .and_then(|m| m.wild_capture.as_ref())
                    .is_some_and(|w| w.capturable)
        })
        .map(|u| {
            let wild = u.pet_meta.as_ref().and_then(|m| m.wild_capture.as_ref());
            let side_tok = if u.unit_ref.side == BattleSide::TeamA {
                "team_a"
            } else {
                "team_b"
            };
            json!({
                "side": format!("{:?}", u.unit_ref.side),
                "slot": u.unit_ref.slot,
                "target": format!("{side_tok}:{}", u.unit_ref.slot),
                "name": u.name,
                "hp": u.hp,
                "max_hp": u.max_hp,
                "is_hourly_boss": wild.is_some_and(|w| w.is_hourly_boss),
                "revealed_grade": wild.and_then(|w| w.revealed_grade).map(|g| format!("{g:?}")),
                "revealed_rating_score": wild.and_then(|w| w.revealed_rating_score),
            })
        })
        .collect()
}

pub(crate) fn spawns_json(spawns: &[PetRealmSpawnView]) -> Vec<Value> {
    spawns
        .iter()
        .map(|s| {
            json!({
                "spawn_id": s.spawn_id,
                "pet_name": s.pet_name,
                "archetype_id": s.archetype_id,
                "grade": format!("{:?}", s.grade),
                "rating_score": s.rating_score,
                "pos_x": s.pos_x,
                "pos_y": s.pos_y,
                "state": format!("{:?}", s.state),
                "engaged_by_name": s.engaged_by_name,
                "expires_at_ms": s.expires_at_ms,
            })
        })
        .collect()
}

/// Step smoothly (Chebyshev distance 1 per step, skirting around the furnace at `(28, 33)`)
/// toward `(dst_x, dst_y)` on `L01`. Returns `Ok(Some(BattleSnapshot))` if a hidden encounter starts.
#[allow(clippy::result_large_err)]
pub(crate) async fn step_towards_on_l01(
    conn: &mut AuthedConn,
    cmd: &str,
    cur: &mut (u16, u16),
    dst: (u16, u16),
    base_delay_ms: u64,
    max_steps: u16,
    step_counter: &mut u16,
) -> Result<Option<BattleSnapshot>, CliOutput> {
    let mut taken = 0u16;
    while *cur != dst && taken < max_steps {
        let (dx, dy) = (dst.0 as i32 - cur.0 as i32, dst.1 as i32 - cur.1 as i32);
        let (mut nx, mut ny) = if dx.abs() >= dy.abs() {
            (cur.0 as i32 + dx.signum(), cur.1 as i32)
        } else {
            (cur.0 as i32, cur.1 as i32 + dy.signum())
        };
        if (nx, ny) == (28, 33) {
            nx = 27;
            ny = cur.1 as i32;
        }
        let next = (nx.clamp(2, 53) as u16, ny.clamp(2, 39) as u16);
        conn.ws
            .send_msg(&ClientMsg::MoveTo {
                x: next.0,
                y: next.1,
            })
            .await
            .map_err(|e| CliOutput::network_err(cmd, e))?;
        let mut saw_aoi = false;
        while !saw_aoi {
            match conn.ws.recv_msg_timeout(Duration::from_secs(4)).await {
                Ok(Some(ServerMsg::AoiSync { .. })) => saw_aoi = true,
                Ok(Some(ServerMsg::BattleStart(snap))) => {
                    *cur = next;
                    *step_counter += 1;
                    return Ok(Some(snap));
                }
                Ok(Some(ServerMsg::Error { code, message })) => {
                    return Err(CliOutput::business_err(cmd, Some(code), message));
                }
                Ok(Some(_)) => {}
                Ok(None) => return Err(CliOutput::network_err(cmd, "timeout during L01 step")),
                Err(e) => return Err(CliOutput::network_err(cmd, e)),
            }
        }
        *cur = next;
        taken += 1;
        *step_counter += 1;

        let jitter = ((*step_counter as u64) % 3) * 29;
        let wait_ms = base_delay_ms.max(40) + jitter;
        if let Ok(Some(ServerMsg::BattleStart(snap))) =
            conn.ws.recv_msg_timeout(Duration::from_millis(wait_ms)).await
        {
            return Ok(Some(snap));
        }
    }
    Ok(None)
}

pub(super) async fn handle_pet_realm(
    args: &CliArgs,
    data: &GameData,
    action: &PetRealmAction,
) -> CliOutput {
    let map_id = data.pet_realm.map_id.as_str();
    let lure_id = data.pet_realm.lure_incense_item_id.as_str();

    match action {
        PetRealmAction::Status => {
            let cmd = "pet-realm.status";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::QueryPetRealmStatus {
                    map_id: map_id.to_string(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let resp = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::PetRealmStatus { .. })
            })
            .await
            {
                Ok(m) => m,
                Err(o) => return o,
            };
            conn.ws.close().await;
            let snap = conn.char_snap.as_ref();
            match resp {
                ServerMsg::PetRealmStatus {
                    map_id,
                    active_spawns,
                    next_hourly_spawn_ms,
                    lure_expires_at_ms,
                    hidden_step_aura_pct,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "map_id": map_id,
                        "active_spawns": spawns_json(&active_spawns),
                        "next_hourly_spawn_ms": next_hourly_spawn_ms,
                        "lure_expires_at_ms": lure_expires_at_ms,
                        "hidden_step_aura_pct": hidden_step_aura_pct,
                        "tools": {
                            "rope_count": bag_item_count(snap, CAPTURE_ROPE_ID),
                            "jade_net_count": bag_item_count(snap, CAPTURE_JADE_NET_ID),
                            "lure_incense_count": bag_item_count(snap, lure_id),
                        }
                    }),
                ),
                _ => unreachable!(),
            }
        }
        PetRealmAction::Enter => {
            let cmd = "pet-realm.enter";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::EnterMap {
                    map_id: map_id.to_string(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            if let Err(o) =
                recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::MapEntered { .. })).await
            {
                return o;
            }
            let _ = conn
                .ws
                .send_msg(&ClientMsg::QueryPetRealmStatus {
                    map_id: map_id.to_string(),
                })
                .await;
            let status = recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::PetRealmStatus { .. })
            })
            .await;
            conn.ws.close().await;
            match status {
                Ok(ServerMsg::PetRealmStatus {
                    map_id,
                    active_spawns,
                    next_hourly_spawn_ms,
                    hidden_step_aura_pct,
                    ..
                }) => CliOutput::ok(
                    cmd,
                    json!({
                        "entered": true,
                        "map_id": map_id,
                        "active_spawns": spawns_json(&active_spawns),
                        "next_hourly_spawn_ms": next_hourly_spawn_ms,
                        "hidden_step_aura_pct": hidden_step_aura_pct,
                    }),
                ),
                Ok(_) => unreachable!(),
                Err(o) => o,
            }
        }
        PetRealmAction::UseLure => {
            let cmd = "pet-realm.use-lure";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn.ws.send_msg(&ClientMsg::UsePetLureIncense).await {
                return CliOutput::network_err(cmd, e);
            }
            let resp = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::PetRealmStatus { .. })
            })
            .await
            {
                Ok(m) => m,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match resp {
                ServerMsg::PetRealmStatus {
                    map_id,
                    lure_expires_at_ms,
                    hidden_step_aura_pct,
                    ..
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "map_id": map_id,
                        "lure_active": lure_expires_at_ms.is_some(),
                        "lure_expires_at_ms": lure_expires_at_ms,
                        "hidden_step_aura_pct": hidden_step_aura_pct,
                    }),
                ),
                _ => unreachable!(),
            }
        }
        PetRealmAction::Patrol {
            steps,
            step_delay_ms,
        } => handle_patrol(args, data, *steps, *step_delay_ms).await,
        PetRealmAction::Engage { spawn_id } => handle_engage(args, data, *spawn_id).await,
    }
}
