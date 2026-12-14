//! EnterMap, MoveTo, InitiatePvp & Turn/Team Battle command handlers.

use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::net::session::OutboundCommand;
use crate::world::WorldManager;

use super::anticheat_hooks::MoveHookVerdict;
use super::shield::now_unix_ms;
use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    client_kind: xian_shield_wire::ShieldClientKind,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::EnterMap { map_id } => {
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
                        code: GameErrorCode::PartyFollowerCannotMove,
                        message: "跟随队长中无法自行切图，请先暂离".into(),
                    }))
                    .await;
                return;
            }
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let load_res = tokio::task::spawn_blocking(move || {
                let summary =
                    WorldManager::load_entity_summary(&st.db, &st.data, cid)?;
                let persisted_map = st
                    .db
                    .get_character(cid as i64)
                    .ok()
                    .flatten()
                    .map(|c| c.map_id);
                Ok::<_, crate::db::DbError>((summary, persisted_map))
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match load_res {
                Ok((mut summary, persisted_map)) => {
                    let (pid, is_l, fidx) = state.parties.entity_party_fields(cid);
                    summary.party_id = pid;
                    summary.is_party_leader = is_l;
                    summary.party_follow_index = fidx;
                    let spawn_pos = if persisted_map.as_deref() == Some(map_id.as_str())
                    {
                        Some((summary.pos_x, summary.pos_y))
                    } else {
                        None
                    };
                    match state.world.enter_map(
                        summary,
                        &map_id,
                        spawn_pos,
                        out_tx.clone(),
                    ) {
                        Ok((entered_msg, px, py)) => {
                            state.anticheat.anchor_movement(cid, &map_id, px, py, now_unix_ms());
                            let _ = crate::guide_adapter::emit_and_notify(
                                &state.db, &state.data, &state.sessions, cid,
                                xianguide::GuideDomainEvent::EnteredMap { map_id: map_id.clone() },
                            );
                            let st = Arc::clone(state);
                            let mid = map_id.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                WorldManager::persist_location(
                                    &st.db, cid, &mid, px, py,
                                )
                            })
                            .await;
                            state.pet_realm.reset_steps(cid);
                            let _ = out_tx
                                .send(OutboundCommand::Send(entered_msg))
                                .await;
                            if map_id == state.data.pet_realm.map_id {
                                if let Ok(status_msg) = state.pet_realm.query_status(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    &map_id,
                                    now_unix_ms(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(status_msg))
                                        .await;
                                }
                            }

                            // Atomic cross-map transfer for all `Following` party members when leader changes map
                            if let Some((party_id, followers)) =
                                state.parties.active_followers_of_leader(cid)
                            {
                                state.parties.reset_leader_trail(cid, px, py);
                                for fid in followers {
                                    let Some(f_out) = state.world.get_outbound_sender(fid) else {
                                        continue;
                                    };
                                    if let Ok(mut f_sum) = WorldManager::load_entity_summary(
                                        &state.db, &state.data, fid,
                                    ) {
                                        let (fp, fl, fi) = state.parties.entity_party_fields(fid);
                                        f_sum.party_id = fp;
                                        f_sum.is_party_leader = fl;
                                        f_sum.party_follow_index = fi;
                                        if let Ok((f_entered, fx, fy)) = state.world.enter_map(
                                            f_sum,
                                            &map_id,
                                            Some((px, py)),
                                            f_out.clone(),
                                        ) {
                                            let _ = WorldManager::persist_location(
                                                &state.db, fid, &map_id, fx, fy,
                                            );
                                            state.pet_realm.reset_steps(fid);
                                            let _ = f_out
                                                .send(OutboundCommand::Send(f_entered))
                                                .await;
                                        }
                                    }
                                }
                                if let Some(snap) = state.parties.snapshot_for_party(
                                    party_id,
                                    &state.db,
                                    &state.data,
                                    &state.world,
                                ) {
                                    for mid_cid in state.parties.member_char_ids(party_id) {
                                        let _ = state.world.send_to_char(
                                            mid_cid,
                                            ServerMsg::PartySnapshot(Some(snap.clone())),
                                        );
                                    }
                                }
                            }
                        }
                        Err(code) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code,
                                    message: format!("无法进入地图 '{map_id}'"),
                                }))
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
        ClientMsg::MoveTo { x, y } => {
            let Some((acc_id, Some(cid))) = active_session_id
                .and_then(|sid| state.sessions.get_session_identity(sid))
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
                        code: GameErrorCode::PartyFollowerCannotMove,
                        message: "跟随队长中无法自由移动，请先暂离".into(),
                    }))
                    .await;
                return;
            }
            if let Some((cur_map, cur_ent)) = state.world.get_entity(cid) {
                let walkable = if matches!(state.shield.current_mode(), xian_shield_wire::ShieldPolicyMode::Off) {
                    true
                } else {
                    state.world.is_grid_walkable(&cur_map, x, y)
                };
                if let MoveHookVerdict::RejectAndCorrect {
                    safe_x,
                    safe_y,
                    code,
                    kick,
                } = state.anticheat.check_movement(
                    acc_id,
                    cid,
                    &cur_map,
                    cur_ent.pos_x,
                    cur_ent.pos_y,
                    x,
                    y,
                    walkable,
                    now_unix_ms(),
                    state.shield.current_mode(),
                    client_kind,
                ) {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::AoiSync {
                            map_id: cur_map,
                            entered: vec![],
                            moved: vec![(cid, safe_x, safe_y)],
                            left: vec![],
                        }))
                        .await;
                    let cmd = if kick {
                        OutboundCommand::KickAndClose(ServerMsg::Error {
                            code,
                            message: "session expired".into(),
                        })
                    } else {
                        OutboundCommand::Send(ServerMsg::Error {
                            code,
                            message: "移动坐标无效".into(),
                        })
                    };
                    let _ = out_tx.send(cmd).await;
                    return;
                }
            }
            let leader_old_pos = state
                .world
                .get_entity(cid)
                .map(|(_, e)| (e.pos_x, e.pos_y));
            let party_followers = leader_old_pos.and_then(|old_pos| {
                state
                    .parties
                    .peek_follower_trail_targets(&state.data, cid, old_pos)
                    .map(|targets| (old_pos, targets))
            });
            if let Some((old_pos, follower_targets)) = party_followers {
                match state.world.move_party_batch(cid, (x, y), &follower_targets) {
                    Ok((map_id, self_sync, moved_coords)) => {
                        state.parties.commit_leader_step(&state.data, cid, old_pos);
                        for (mcid, mx, my) in moved_coords {
                            let _ =
                                WorldManager::persist_location(&state.db, mcid, &map_id, mx, my);
                        }
                        let _ = out_tx.send(OutboundCommand::Send(self_sync)).await;
                        super::handlers_pet_realm::on_post_move_step(
                            state,
                            acc_id,
                            cid,
                            &map_id,
                            old_pos,
                            (x, y),
                            client_kind,
                            out_tx,
                        )
                        .await;
                    }
                    Err(code) => {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::Error {
                                code,
                                message: format!("非法移动坐标 ({x}, {y})"),
                            }))
                            .await;
                    }
                }
            } else {
                match state.world.move_entity(cid, x, y) {
                    Ok((map_id, self_sync)) => {
                        let _ =
                            WorldManager::persist_location(&state.db, cid, &map_id, x, y);
                        let _ = crate::guide_adapter::emit_and_notify(
                            &state.db, &state.data, &state.sessions, cid,
                            xianguide::GuideDomainEvent::WorldHudExplored,
                        );
                        let _ = out_tx.send(OutboundCommand::Send(self_sync)).await;
                        let old_pos = leader_old_pos.unwrap_or((x, y));
                        super::handlers_pet_realm::on_post_move_step(
                            state,
                            acc_id,
                            cid,
                            &map_id,
                            old_pos,
                            (x, y),
                            client_kind,
                            out_tx,
                        )
                        .await;
                    }
                    Err(code) => {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::Error {
                                code,
                                message: format!("非法移动坐标 ({x}, {y})"),
                            }))
                            .await;
                    }
                }
            }
        }
        ClientMsg::InitiatePvp { target_char_id } => {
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
            match state.pvp.initiate_wild_pvp_with_parties(
                &state.db,
                &state.data,
                &state.world,
                &state.sessions,
                &state.parties,
                cid,
                target_char_id,
                state.daily.current_day(),
            ) {
                Ok(battle_snap) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::BattleStart(
                            battle_snap,
                        )))
                        .await;
                }
                Err(code) => {
                    let msg = match code {
                        GameErrorCode::SafeZoneNoPvp => "安全区地图禁止发起 PVP",
                        GameErrorCode::SameGuildProtected => "不可向同帮派成员发起 PVP",
                        GameErrorCode::TargetIsMapOwnerProtected => {
                            "目标队伍包含本地图占领帮派成员，非占领帮派不可主动发起 PVP"
                        }
                        GameErrorCode::NotPartyLeader => "仅队长可代表队伍发起 PVP",
                        GameErrorCode::TargetNotInSameMap => "目标不在当前地图",
                        GameErrorCode::TargetBusyInBattle => "己方或目标队伍正处于战斗中",
                        _ => "无法发起 PVP 战斗",
                    };
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code,
                            message: msg.into(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::SubmitTurnCommand {
            battle_id,
            turn,
            char_cmd,
            pet_cmd,
        } => {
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
            let turn_res = state.pvp.submit_turn_command(
                &state.db,
                &state.data,
                &state.world,
                &state.sessions,
                &state.pet_realm,
                cid,
                battle_id,
                turn,
                char_cmd,
                pet_cmd,
            );
            flush_suspicious_vigor_signals(state, client_kind);
            if let Err(code) = turn_res {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code,
                        message: "回合指令提交失败".into(),
                    }))
                    .await;
            }
        }
        ClientMsg::SubmitTeamTurnCommands {
            battle_id,
            turn,
            commands,
        } => {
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
            let team_res = state.pvp.submit_team_turn_commands(
                &state.db,
                &state.data,
                &state.world,
                &state.sessions,
                &state.pet_realm,
                cid,
                battle_id,
                turn,
                commands,
            );
            flush_suspicious_vigor_signals(state, client_kind);
            if let Err(code) = team_res {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code,
                        message: "队伍回合指令提交失败".into(),
                    }))
                    .await;
            }
        }
        ClientMsg::SetBattleCommandMark {
            battle_id,
            target,
            mark_id,
            custom_label,
        } => {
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
            let mark_tag = mark_id.clone().unwrap_or_else(|| "clear".into());
            match state.pvp.set_battle_command_mark(
                &state.world,
                cid,
                battle_id,
                target,
                mark_id,
                custom_label,
            ) {
                Ok(()) => {
                    let _ = crate::guide_adapter::emit_and_notify(
                        &state.db, &state.data, &state.sessions, cid,
                        xianguide::GuideDomainEvent::BattleMarkSet { mark_id: mark_tag },
                    );
                }
                Err(code) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code,
                            message: "设置战术标记失败（仅队长或副指挥可操作）".into(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::SetBattleDeputyCommander {
            battle_id,
            deputy_char_id,
            authorized,
        } => {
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
            if let Err(code) = state.pvp.set_battle_deputy_commander(
                &state.world,
                cid,
                battle_id,
                deputy_char_id,
                authorized,
            ) {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code,
                        message: "授权副指挥失败（仅队长可授权同阵营队友）".into(),
                    }))
                    .await;
            }
        }
        _ => {}
    }
}

fn flush_suspicious_vigor_signals(state: &GatewayState, client_kind: xian_shield_wire::ShieldClientKind) {
    for sig in crate::life_adapter::battle_vigor::drain_suspicious_vigor_signals() {
        let acc_id = state
            .sessions
            .find_account_id_by_char(sig.char_id)
            .unwrap_or(sig.char_id);
        let opp_acc_id = sig
            .opponent_char_id
            .map(|ocid| state.sessions.find_account_id_by_char(ocid).unwrap_or(ocid));
        let now_u64 = crate::db::now_unix_ms().max(0) as u64;
        let _ = state.anticheat.record_life_vigor_win_trade_pair(
            acc_id,
            sig.char_id,
            opp_acc_id,
            sig.opponent_char_id,
            sig.battle_id,
            sig.same_opp_wins_24h,
            sig.quick_retreat,
            now_u64,
            state.shield.current_mode(),
            client_kind,
        );
    }
}
