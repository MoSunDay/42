//! Deterministic zero-LLM `pet_realm_hunt` Playbook Macro (`xianmeng auto pet_realm_hunt`):
//! Checks capture tools -> enters `L01` -> engages hourly Bing+ spawn or patrols hidden encounters ->
//! captures wild summons while holding anti-overkill pet defense -> releases Wu/Ding fodder for wash pills.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use game_data::{GameData, Grade};
use serde_json::json;
use shared_proto::{
    BattleEvent, BattleSide, BattleSnapshot, ClientMsg, PetRealmSpawnState, ServerMsg, TurnCommand,
};

use crate::cli::CliArgs;
use crate::output::CliOutput;
use crate::runner::pet_realm::{
    bag_item_count, step_towards_on_l01, CAPTURE_JADE_NET_ID, CAPTURE_ROPE_ID, L01_PATROL_LOOP,
};
use crate::runner::{connect_and_authenticate, recv_matching, AuthedConn};

/// Execute the zero-LLM `pet_realm_hunt` progression macro in a single CLI invocation.
pub async fn run_pet_realm_hunt_playbook(
    args: &CliArgs,
    data: &GameData,
    steps: u16,
    engage_hourly: bool,
    release_below_bing: bool,
    max_secs: u64,
) -> CliOutput {
    let cmd = "auto.pet_realm_hunt";
    let deadline = Instant::now() + Duration::from_secs(max_secs.max(10));
    let map_id = data.pet_realm.map_id.as_str();

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let initial_pet_ids: HashSet<u64> = conn
        .char_snap
        .as_ref()
        .map(|c| c.pets.iter().map(|p| p.pet_id).collect())
        .unwrap_or_default();
    let initial_rope = bag_item_count(conn.char_snap.as_ref(), CAPTURE_ROPE_ID);
    let initial_net = bag_item_count(conn.char_snap.as_ref(), CAPTURE_JADE_NET_ID);

    if let Err(e) = conn.ws.send_msg(&ClientMsg::EnterMap { map_id: map_id.to_string() }).await {
        return CliOutput::network_err(cmd, e);
    }
    let entered = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::MapEntered { .. })).await {
        Ok(m) => m,
        Err(o) => return o,
    };
    let mut cur = match entered {
        ServerMsg::MapEntered { entities, .. } => conn
            .char_snap
            .as_ref()
            .and_then(|c| entities.iter().find(|e| e.char_id == c.char_id))
            .map(|e| (e.pos_x, e.pos_y))
            .unwrap_or((28, 36)),
        _ => (28, 36),
    };

    if let Err(e) = conn.ws.send_msg(&ClientMsg::QueryPetRealmStatus { map_id: map_id.to_string() }).await {
        return CliOutput::network_err(cmd, e);
    }
    let active_spawns = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await {
        Ok(ServerMsg::PetRealmStatus { active_spawns, .. }) => active_spawns,
        Ok(_) => vec![],
        Err(o) => return o,
    };

    let mut steps_walked = 0u16;
    let mut engaged_hourly_spawn_id: Option<u64> = None;
    let mut active_battle: Option<BattleSnapshot> = None;

    if engage_hourly {
        if let Some(sp) = active_spawns.iter().find(|s| s.state == PetRealmSpawnState::Available) {
            match step_towards_on_l01(&mut conn, cmd, &mut cur, (sp.pos_x, sp.pos_y), 50, 32, &mut steps_walked).await {
                Ok(Some(b)) => active_battle = Some(b),
                Ok(None) => {
                    if conn.ws.send_msg(&ClientMsg::EngagePetRealmSpawn { spawn_id: sp.spawn_id }).await.is_ok() {
                        if let Ok(ServerMsg::BattleStart(b)) =
                            recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::BattleStart(_))).await
                        {
                            engaged_hourly_spawn_id = Some(sp.spawn_id);
                            active_battle = Some(b);
                        }
                    }
                }
                Err(o) => return o,
            }
        }
    }

    if active_battle.is_none() {
        let mut wp_idx = 0usize;
        while steps_walked < steps && Instant::now() < deadline {
            let wp = L01_PATROL_LOOP[wp_idx % L01_PATROL_LOOP.len()];
            wp_idx += 1;
            match step_towards_on_l01(&mut conn, cmd, &mut cur, wp, 50, steps - steps_walked, &mut steps_walked).await {
                Ok(Some(b)) => {
                    active_battle = Some(b);
                    break;
                }
                Ok(None) => {}
                Err(o) => return o,
            }
        }
    }

    let (mut battles_fought, mut capture_attempts, mut captures_succeeded, mut battle_won) = (0u32, 0u32, 0u32, false);
    if let Some(b_snap) = active_battle {
        battles_fought = 1;
        let out = play_pet_realm_battle(&mut conn, b_snap, initial_rope, initial_net, deadline).await;
        capture_attempts = out.0;
        captures_succeeded = out.1;
        battle_won = out.2;
    }

    let (mut low_grade_released, mut bing_plus_kept) = (0u32, 0u32);
    if let Some(snap) = conn.char_snap.clone() {
        for p in snap.pets.iter().filter(|p| !initial_pet_ids.contains(&p.pet_id)) {
            if matches!(p.grade, Grade::Bing | Grade::Yi | Grade::Jia) {
                bing_plus_kept += 1;
            } else if release_below_bing
                && !p.burn_active
                && conn.ws.send_msg(&ClientMsg::ReleasePet { pet_id: p.pet_id }).await.is_ok()
            {
                if let Ok(ServerMsg::CharSnapshot(updated)) =
                    recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_))).await
                {
                    conn.char_snap = Some(*updated);
                    low_grade_released += 1;
                }
            }
        }
    }

    let final_rope = bag_item_count(conn.char_snap.as_ref(), CAPTURE_ROPE_ID);
    let final_net = bag_item_count(conn.char_snap.as_ref(), CAPTURE_JADE_NET_ID);
    conn.ws.close().await;

    CliOutput::ok(
        cmd,
        json!({
            "map_id": map_id,
            "steps_walked": steps_walked,
            "engaged_hourly_spawn_id": engaged_hourly_spawn_id,
            "battles_fought": battles_fought,
            "battle_won": battle_won,
            "capture_attempts": capture_attempts,
            "captures_succeeded": captures_succeeded,
            "low_grade_released": low_grade_released,
            "bing_plus_kept": bing_plus_kept,
            "tools_initial": { "rope": initial_rope, "jade_net": initial_net },
            "tools_remaining": { "rope": final_rope, "jade_net": final_net },
        }),
    )
}

async fn play_pet_realm_battle(
    conn: &mut AuthedConn,
    mut snap: BattleSnapshot,
    mut rope_left: u32,
    mut net_left: u32,
    deadline: Instant,
) -> (u32, u32, bool) {
    let (mut attempts, mut succeeded, mut won) = (0u32, 0u32, false);
    for _ in 0..30 {
        if Instant::now() >= deadline {
            break;
        }
        let capturable = snap.units.iter().find(|u| {
            u.unit_ref.side == BattleSide::TeamB
                && u.alive
                && u.pet_meta.as_ref().and_then(|m| m.wild_capture.as_ref()).is_some_and(|w| w.capturable)
        });
        let guardian = snap.units.iter().find(|u| {
            u.unit_ref.side == BattleSide::TeamB
                && u.alive
                && !u.pet_meta.as_ref().and_then(|m| m.wild_capture.as_ref()).is_some_and(|w| w.capturable)
        });

        let (char_cmd, pet_cmd) = if let Some(wild) = capturable {
            let is_boss = wild.pet_meta.as_ref().and_then(|m| m.wild_capture.as_ref()).is_some_and(|w| w.is_hourly_boss);
            let tool = if is_boss && net_left > 0 {
                net_left -= 1;
                Some(CAPTURE_JADE_NET_ID.to_string())
            } else if rope_left > 0 {
                rope_left -= 1;
                Some(CAPTURE_ROPE_ID.to_string())
            } else {
                None
            };
            attempts += 1;
            let p_cmd = guardian.map(|g| TurnCommand::BasicAttack { target: g.unit_ref }).unwrap_or(TurnCommand::Defend);
            (TurnCommand::CapturePet { target: wild.unit_ref, tool_item_def_id: tool }, Some(p_cmd))
        } else if let Some(enemy) = guardian {
            (TurnCommand::BasicAttack { target: enemy.unit_ref }, Some(TurnCommand::BasicAttack { target: enemy.unit_ref }))
        } else {
            break;
        };

        if conn.ws.send_msg(&ClientMsg::SubmitTurnCommand { battle_id: snap.battle_id, turn: snap.turn, char_cmd, pet_cmd }).await.is_err() {
            break;
        }
        let (mut advanced, mut over) = (false, false);
        while !advanced && !over && Instant::now() < deadline {
            match conn.ws.recv_msg_timeout(Duration::from_secs(4)).await {
                Ok(Some(ServerMsg::TurnResolution { events, snapshot: next_snap, .. })) => {
                    for ev in &events {
                        if let BattleEvent::CaptureAttempted { success: true, .. } = ev {
                            succeeded += 1;
                        }
                    }
                    snap = next_snap;
                    advanced = true;
                }
                Ok(Some(ServerMsg::BattleEnd { winner, .. })) => {
                    won = winner == Some(BattleSide::TeamA);
                    over = true;
                }
                Ok(Some(ServerMsg::CharSnapshot(cs))) => conn.char_snap = Some(*cs),
                Ok(Some(ServerMsg::Error { .. })) => over = true,
                Ok(Some(_)) => {}
                _ => over = true,
            }
        }
        if over {
            while let Ok(Some(extra)) = conn.ws.recv_msg_timeout(Duration::from_millis(80)).await {
                if let ServerMsg::CharSnapshot(cs) = extra {
                    conn.char_snap = Some(*cs);
                }
            }
            break;
        }
    }
    (attempts, succeeded, won)
}
