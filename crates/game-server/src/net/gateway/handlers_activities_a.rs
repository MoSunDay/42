//! StarMansion, HexagramTrial, TaixuLabyrinth & FivePeaks activity handlers.

use std::sync::Arc;

use shared_proto::{ActivityCommand, AgentEventKind, ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::net::session::OutboundCommand;

use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::Activity(
            cmd @ (ActivityCommand::StartStarMansion { .. }
            | ActivityCommand::StartHexagramTrial { .. }),
        ) => {
            let (activity_id, map_id, spawn_id) = match cmd {
                ActivityCommand::StartStarMansion { map_id, spawn_id } => {
                    ("star_mansions", map_id, spawn_id)
                }
                ActivityCommand::StartHexagramTrial { map_id, spawn_id } => {
                    ("hexagram_trials", map_id, spawn_id)
                }
                _ => unreachable!(),
            };
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::CharacterNotFound,
                        message: "请先创建角色".into(),
                    }))
                    .await;
                return;
            };
            if state.parties.is_active_follower(cid) {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::NotPartyLeader,
                        message: "仅队长可代表队伍发起星宿/卦象挑战".into(),
                    }))
                    .await;
                return;
            }
            let party_member_ids: Vec<u64> = state
                .parties
                .following_combatants_for(cid)
                .map(|list| list.into_iter().map(|s| s.char_id).collect())
                .unwrap_or_else(|| vec![cid]);
            let party_size = party_member_ids.len().max(5) as u8;
            let seed = (cid.wrapping_mul(0x9E37_79B9)) ^ spawn_id ^ 20_26_29;
            match state.challenges.execute_challenge(
                &state.db,
                &state.data,
                &state.daily,
                &state.world,
                cid,
                activity_id,
                &map_id,
                spawn_id,
                party_size,
                None,
                seed,
            ) {
                Ok(res) => {
                    let fb = ServerMsg::ActivityFeedback {
                        activity_id: res.activity_id.clone(),
                        summary: res.summary.clone(),
                        rewards_summary: res.rewards_summary.clone(),
                    };
                    let _ = out_tx.send(OutboundCommand::Send(fb.clone())).await;
                    if let Some(alert) = res.s_grade_alert {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                kind: AgentEventKind::SGradeDrop,
                                summary: alert,
                                detail_json: format!(
                                    r#"{{"spawn_id":{},"map_id":"{}"}}"#,
                                    res.spawn_id, res.map_id
                                ),
                            }))
                            .await;
                    }
                    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                        &state.db,
                        &state.data,
                        cid,
                        state.daily.current_day(),
                    ) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                Box::new(snap),
                            )))
                            .await;
                    }
                    // Settle daily quota + loot + fresh CharSnapshot for every Following teammate on victory;
                    // on defeat, forward defeat feedback without deducting quota or granting victory loot.
                    if party_member_ids.len() > 1 {
                        if res.victory {
                            crate::party_coop_daily::settle_and_notify_following_teammates(
                                state,
                                cid,
                                &party_member_ids,
                                &res.activity_id,
                                &res.summary,
                                seed,
                            )
                            .await;
                        } else {
                            for &member_cid in &party_member_ids {
                                if member_cid != cid {
                                    state.world.send_to_char(member_cid, fb.clone());
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::Activity(ActivityCommand::EnterTaixuLabyrinth) => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::CharacterNotFound,
                        message: "请先创建角色".into(),
                    }))
                    .await;
                return;
            };
            let current_map = state
                .world
                .get_entity(cid)
                .map(|(m, _)| m)
                .or_else(|| {
                    state
                        .db
                        .get_character(cid as i64)
                        .ok()
                        .flatten()
                        .map(|c| c.map_id)
                })
                .unwrap_or_else(|| "M01".to_string());
            let seed = cid.wrapping_mul(0x9E37_79B9)
                ^ (state.daily.current_day() as u64)
                ^ 20_26_31;
            match state.taixu.enter_labyrinth(
                &state.db,
                &state.data,
                &state.daily,
                cid,
                &current_map,
                seed,
            ) {
                Ok((view, _quota)) => {
                    let json_view = serde_json::to_string(&view).unwrap_or_default();
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "taixu_labyrinth".into(),
                            summary: format!(
                                "已踏入太虚秘境（12x12 迷雾碎层，剩余 {} 步，层主方位 {:?}）",
                                view.steps_remaining, view.boss_pos_hint
                            ),
                            rewards_summary: vec![json_view],
                        }))
                        .await;
                    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                        &state.db,
                        &state.data,
                        cid,
                        state.daily.current_day(),
                    ) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                Box::new(snap),
                            )))
                            .await;
                    }
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::Activity(ActivityCommand::TaixuLabyrinthStep { x, y }) => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::CharacterNotFound,
                        message: "请先创建角色".into(),
                    }))
                    .await;
                return;
            };
            match state.taixu.step_to(&state.db, &state.data, cid, x, y) {
                Ok(out) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::ActivityProgressed { activity_id: "taixu_labyrinth".into(), progress_steps: 25u32.saturating_sub(out.run_view.steps_remaining as u32), won: true });
                    let mut rewards = out.rewards_summary;
                    if let Ok(vjson) = serde_json::to_string(&out.run_view) {
                        rewards.push(format!("taixu_view:{vjson}"));
                    }
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "taixu_labyrinth".into(),
                            summary: out.event_summary,
                            rewards_summary: rewards,
                        }))
                        .await;
                    if out.settled_and_exited {
                        if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                            &state.db,
                            &state.data,
                            cid,
                            state.daily.current_day(),
                        ) {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                    Box::new(snap),
                                )))
                                .await;
                        }
                    }
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::Activity(ActivityCommand::EnterFivePeaks) => {
            let Some(cid) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
                .and_then(|(_, cid)| cid)
            else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::CharacterNotFound,
                        message: "请先创建角色".into(),
                    }))
                    .await;
                return;
            };
            if state.parties.is_active_follower(cid) {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::NotPartyLeader,
                        message: "仅队长可代表队伍进入五岳诛邪副本".into(),
                    }))
                    .await;
                return;
            }
            let current_map = state
                .world
                .get_entity(cid)
                .map(|(m, _)| m)
                .or_else(|| {
                    state
                        .db
                        .get_character(cid as i64)
                        .ok()
                        .flatten()
                        .map(|c| c.map_id)
                })
                .unwrap_or_else(|| "M01".to_string());
            let seed = cid.wrapping_mul(0x9E37_79B9) ^ 20_26_30;
            let party_specs = state
                .parties
                .following_combatants_for(cid)
                .unwrap_or_else(|| {
                    vec![crate::party::PartyCombatantSpec {
                        char_id: cid,
                        formation_pos: game_data::FormationPos::default_for_slot(0),
                        effect: game_data::PartyEffectKind::Balanced,
                    }]
                });
            let real_member_ids: Vec<u64> = party_specs.iter().map(|s| s.char_id).collect();
            match state.five_peaks.run_full_dungeon_with_party(
                &state.db,
                &state.data,
                &state.daily,
                cid,
                &current_map,
                party_specs,
                seed,
            ) {
                Ok(run) => {
                    let fb = ServerMsg::ActivityFeedback {
                        activity_id: "five_peaks_purge".into(),
                        summary: run.summary,
                        rewards_summary: run.all_rewards,
                    };
                    let _ = out_tx.send(OutboundCommand::Send(fb.clone())).await;
                    let alert_msg = run.s_grade_alert.map(|alert| ServerMsg::AgentAlert {
                        kind: AgentEventKind::SGradeDrop,
                        summary: alert,
                        detail_json: format!(
                            r#"{{"instance_id":{},"activity":"five_peaks_purge"}}"#,
                            run.instance_id
                        ),
                    });
                    if let Some(ref am) = alert_msg {
                        let _ = out_tx.send(OutboundCommand::Send(am.clone())).await;
                    }
                    for &member_cid in &real_member_ids {
                        if member_cid != cid {
                            state.world.send_to_char(member_cid, fb.clone());
                            if let Some(ref am) = alert_msg {
                                state.world.send_to_char(member_cid, am.clone());
                            }
                        }
                        if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                            &state.db,
                            &state.data,
                            member_cid,
                            state.daily.current_day(),
                        ) {
                            let msg = ServerMsg::CharSnapshot(Box::new(snap));
                            if member_cid == cid {
                                let _ = out_tx.send(OutboundCommand::Send(msg)).await;
                            } else {
                                state.world.send_to_char(member_cid, msg);
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.to_string(),
                        }))
                        .await;
                }
            }
        }
        _ => {}
    }
}
