//! Compliant `L01` patrol walking, hourly Bing+ spawn engagement & atomic `battle capture` RPCs.

use game_data::GameData;
use serde_json::{json, Value};
use shared_proto::{BattleEvent, ClientMsg, ServerMsg, TurnCommand};

use crate::cli::CliArgs;
use crate::cli_pet_realm::{parse_unit_ref, BattleAction};
use crate::output::CliOutput;

use super::pet_realm::{capturable_targets_json, step_towards_on_l01, L01_PATROL_LOOP};
use super::{connect_and_authenticate, recv_matching, AuthedConn};

#[allow(clippy::result_large_err)]
async fn ensure_in_l01(conn: &mut AuthedConn, cmd: &str, map_id: &str) -> Result<(u16, u16), CliOutput> {
    conn.ws
        .send_msg(&ClientMsg::EnterMap {
            map_id: map_id.to_string(),
        })
        .await
        .map_err(|e| CliOutput::network_err(cmd, e))?;
    let entered = recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::MapEntered { .. })).await?;
    if let ServerMsg::MapEntered { entities, .. } = entered {
        if let Some(cid) = conn.char_snap.as_ref().map(|c| c.char_id) {
            if let Some(me) = entities.iter().find(|e| e.char_id == cid) {
                return Ok((me.pos_x, me.pos_y));
            }
        }
    }
    Ok((28, 36))
}

pub(super) async fn handle_patrol(
    args: &CliArgs,
    data: &GameData,
    max_steps: u16,
    step_delay_ms: u64,
) -> CliOutput {
    let cmd = "pet-realm.patrol";
    let map_id = data.pet_realm.map_id.as_str();
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let mut cur = match ensure_in_l01(&mut conn, cmd, map_id).await {
        Ok(p) => p,
        Err(o) => return o,
    };

    let mut steps_walked = 0u16;
    let mut wp_idx = 0usize;
    while steps_walked < max_steps {
        let wp = L01_PATROL_LOOP[wp_idx % L01_PATROL_LOOP.len()];
        wp_idx += 1;
        match step_towards_on_l01(
            &mut conn,
            cmd,
            &mut cur,
            wp,
            step_delay_ms,
            max_steps - steps_walked,
            &mut steps_walked,
        )
        .await
        {
            Ok(Some(battle)) => {
                conn.ws.close().await;
                return CliOutput::ok(
                    cmd,
                    json!({
                        "triggered_battle": true,
                        "steps_walked": steps_walked,
                        "battle_id": battle.battle_id,
                        "turn": battle.turn,
                        "capturable_targets": capturable_targets_json(&battle),
                    }),
                );
            }
            Ok(None) => {}
            Err(o) => return o,
        }
    }
    conn.ws.close().await;
    CliOutput::ok(
        cmd,
        json!({
            "triggered_battle": false,
            "steps_walked": steps_walked,
            "pos_x": cur.0,
            "pos_y": cur.1,
        }),
    )
}

pub(super) async fn handle_engage(args: &CliArgs, data: &GameData, spawn_id: u64) -> CliOutput {
    let cmd = "pet-realm.engage";
    let map_id = data.pet_realm.map_id.as_str();
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let mut cur = match ensure_in_l01(&mut conn, cmd, map_id).await {
        Ok(p) => p,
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
    if let Ok(ServerMsg::PetRealmStatus { active_spawns, .. }) =
        recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await
    {
        if let Some(sp) = active_spawns.iter().find(|s| s.spawn_id == spawn_id) {
            let mut walked = 0u16;
            if let Ok(Some(hidden_b)) = step_towards_on_l01(
                &mut conn,
                cmd,
                &mut cur,
                (sp.pos_x, sp.pos_y),
                50,
                32,
                &mut walked,
            )
            .await
            {
                conn.ws.close().await;
                return CliOutput::ok(
                    cmd,
                    json!({
                        "interrupted_by_hidden_battle": true,
                        "battle_id": hidden_b.battle_id,
                        "turn": hidden_b.turn,
                        "capturable_targets": capturable_targets_json(&hidden_b),
                    }),
                );
            }
        }
    }

    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::EngagePetRealmSpawn { spawn_id })
        .await
    {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::BattleStart(_))).await
    {
        Ok(m) => m,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::BattleStart(snap) => CliOutput::ok(
            cmd,
            json!({
                "spawn_id": spawn_id,
                "battle_id": snap.battle_id,
                "turn": snap.turn,
                "capturable_targets": capturable_targets_json(&snap),
            }),
        ),
        _ => unreachable!(),
    }
}

pub(super) async fn handle_battle(args: &CliArgs, action: &BattleAction) -> CliOutput {
    match action {
        BattleAction::Capture {
            battle_id,
            turn,
            target,
            tool,
        } => {
            let cmd = "battle.capture";
            let target_ref = match parse_unit_ref(target) {
                Ok(u) => u,
                Err(e) => return CliOutput::network_err(cmd, e),
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let msg = ClientMsg::SubmitTurnCommand {
                battle_id: *battle_id,
                turn: *turn,
                char_cmd: TurnCommand::CapturePet {
                    target: target_ref,
                    tool_item_def_id: tool.clone(),
                },
                pet_cmd: Some(TurnCommand::Defend),
            };
            if let Err(e) = conn.ws.send_msg(&msg).await {
                return CliOutput::network_err(cmd, e);
            }
            let resp = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(
                    m,
                    ServerMsg::TurnResolution { .. } | ServerMsg::BattleEnd { .. }
                )
            })
            .await
            {
                Ok(m) => m,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match resp {
                ServerMsg::TurnResolution {
                    battle_id,
                    turn,
                    events,
                    ..
                } => {
                    let cap_evs: Vec<Value> = events
                        .iter()
                        .filter_map(|ev| match ev {
                            BattleEvent::CaptureAttempted {
                                rate_bps,
                                success,
                                escrowed_until_victory,
                                pet_name,
                                grade,
                                ..
                            } => Some(json!({
                                "rate_bps": rate_bps,
                                "success": success,
                                "escrowed_until_victory": escrowed_until_victory,
                                "pet_name": pet_name,
                                "grade": grade.map(|g| format!("{g:?}")),
                            })),
                            _ => None,
                        })
                        .collect();
                    CliOutput::ok(
                        cmd,
                        json!({
                            "battle_id": battle_id,
                            "turn": turn,
                            "capture_events": cap_evs,
                        }),
                    )
                }
                ServerMsg::BattleEnd {
                    battle_id,
                    winner,
                    rewards_summary,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "battle_id": battle_id,
                        "battle_ended": true,
                        "winner": winner.map(|w| format!("{w:?}")),
                        "rewards_summary": rewards_summary,
                    }),
                ),
                _ => unreachable!(),
            }
        }
    }
}
