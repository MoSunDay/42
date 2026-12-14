//! WebSocket gateway handlers for `ClientMsg::Party(PartyCommand)` & party broadcast helpers.

use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, PartyCommand, ServerMsg};
use tokio::sync::mpsc;

use crate::net::session::OutboundCommand;
use crate::party::ReturnToPartyOutcome;
use crate::world::WorldManager;

use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let ClientMsg::Party(cmd) = msg else {
        return;
    };
    let Some(cid) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(_, cid)| cid)
    else {
        send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色").await;
        return;
    };

    match cmd {
        PartyCommand::Create {
            goal_tag,
            auto_approve,
        } => {
            match state
                .parties
                .create_party(&state.db, &state.data, &state.world, cid, goal_tag, auto_approve)
            {
                Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::UpdateSettings {
            goal_tag,
            auto_approve,
        } => match state.parties.update_settings(cid, goal_tag, auto_approve) {
            Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
            Err(code) => send_err(out_tx, code, party_error_text(code)).await,
        },
        PartyCommand::Query => {
            let snap = state
                .parties
                .get_party_id(cid)
                .and_then(|pid| state.parties.snapshot_for_party(pid, &state.db, &state.data, &state.world));
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::PartySnapshot(snap)))
                .await;
        }
        PartyCommand::ListNearby => {
            let caller_map = state.world.get_entity(cid).map(|(m, _)| m);
            let parties = state.parties.list_nearby_parties(
                caller_map.as_deref(),
                &state.db,
                &state.data,
                &state.world,
            );
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::PartyList { parties }))
                .await;
        }
        PartyCommand::Invite { target_char_id } => {
            match state
                .parties
                .invite_member(&state.data, &state.world, cid, target_char_id)
            {
                Ok(invite_view) => {
                    let _ = state
                        .world
                        .send_to_char(target_char_id, ServerMsg::PartyInviteReceived(invite_view));
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::PartyEventNotice {
                            message: "已发出组队邀请".into(),
                        }))
                        .await;
                }
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::RespondInvite { party_id, accept } => {
            match state
                .parties
                .respond_invite(&state.db, &state.data, &state.world, cid, party_id, accept)
            {
                Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::Apply { party_id } => {
            match state
                .parties
                .apply_to_party(&state.db, &state.data, &state.world, cid, party_id)
            {
                Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::ApproveApplication { char_id, accept } => {
            match state
                .parties
                .approve_application(&state.db, &state.data, &state.world, cid, char_id, accept)
            {
                Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::Leave => match state.parties.leave_party(&state.world, cid) {
            Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
            Err(code) => send_err(out_tx, code, party_error_text(code)).await,
        },
        PartyCommand::Kick { char_id } => match state.parties.kick_member(&state.world, cid, char_id) {
            Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
            Err(code) => send_err(out_tx, code, party_error_text(code)).await,
        },
        PartyCommand::TransferLeader { target_char_id } => {
            match state.parties.transfer_leader(&state.world, cid, target_char_id) {
                Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::Disband => match state.parties.disband_party(&state.world, cid) {
            Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
            Err(code) => send_err(out_tx, code, party_error_text(code)).await,
        },
        PartyCommand::SetAway => match state.parties.set_away(&state.world, cid) {
            Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
            Err(code) => send_err(out_tx, code, party_error_text(code)).await,
        },
        PartyCommand::ReturnToParty => match state.parties.return_to_party(&state.world, cid) {
            Ok((outcome, mut_res)) => {
                match outcome {
                    ReturnToPartyOutcome::SameMap {
                        map_id,
                        target_pos: (tx, ty),
                        ..
                    } => {
                        if let Ok((mid, sync_msg)) = state.world.move_entity(cid, tx, ty) {
                            let _ = WorldManager::persist_location(&state.db, cid, &mid, tx, ty);
                            let _ = out_tx.send(OutboundCommand::Send(sync_msg)).await;
                        } else {
                            let _ = map_id;
                        }
                    }
                    ReturnToPartyOutcome::CrossMap {
                        target_map_id,
                        target_pos: (tx, ty),
                        ..
                    } => {
                        if let Ok(mut summary) =
                            WorldManager::load_entity_summary(&state.db, &state.data, cid)
                        {
                            let (pid, is_l, fidx) = state.parties.entity_party_fields(cid);
                            summary.party_id = pid;
                            summary.is_party_leader = is_l;
                            summary.party_follow_index = fidx;
                            if let Ok((entered_msg, px, py)) = state.world.enter_map(
                                summary,
                                &target_map_id,
                                Some((tx, ty)),
                                out_tx.clone(),
                            ) {
                                let _ = WorldManager::persist_location(
                                    &state.db,
                                    cid,
                                    &target_map_id,
                                    px,
                                    py,
                                );
                                let _ = out_tx.send(OutboundCommand::Send(entered_msg)).await;
                            }
                        }
                    }
                }
                broadcast_mutation(state, mut_res, Some((cid, out_tx))).await;
            }
            Err(code) => send_err(out_tx, code, party_error_text(code)).await,
        },
        PartyCommand::SetMemberPosition {
            member_char_id,
            pos,
        } => {
            match state.parties.set_member_position(
                &state.db,
                &state.data,
                &state.world,
                cid,
                member_char_id,
                pos,
            ) {
                Ok(mut_res) => broadcast_mutation(state, mut_res, Some((cid, out_tx))).await,
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::SetMemberEffect {
            member_char_id,
            effect,
        } => {
            match state.parties.set_member_effect(
                &state.db,
                &state.data,
                &state.world,
                cid,
                member_char_id,
                effect,
            ) {
                Ok(mut_res) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PartyFormationAdjusted { effect_id: format!("{effect:?}").to_ascii_lowercase() }); // GuideDomainEvent::PartyFormationAdjusted
                    broadcast_mutation(state, mut_res, Some((cid, out_tx))).await;
                }
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::ApplyEffectToAll { effect } => {
            match state
                .parties
                .apply_effect_to_all(&state.db, &state.data, &state.world, cid, effect)
            {
                Ok(mut_res) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PartyFormationAdjusted { effect_id: format!("{effect:?}").to_ascii_lowercase() }); // ApplyEffectToAll_guide_hook
                    broadcast_mutation(state, mut_res, Some((cid, out_tx))).await;
                }
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
        PartyCommand::PostWorldRecruit {
            activity_ids,
            needed_classes,
            min_members,
            message,
        } => {
            super::handlers_chat::handle_post_world_recruit(
                state,
                cid,
                activity_ids,
                needed_classes,
                min_members,
                message,
                out_tx,
            )
            .await;
        }
        PartyCommand::ListGlobalRecruits {
            activity_id,
            goal_tag,
        } => {
            super::handlers_chat::handle_list_global_recruits(state, activity_id, goal_tag, out_tx)
                .await;
        }
        PartyCommand::ApplyFormationPreset { preset_id } => {
            match state.parties.apply_formation_preset(
                &state.db,
                &state.data,
                &state.world,
                cid,
                &preset_id,
            ) {
                Ok(mut_res) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::PartyFormationAdjusted { effect_id: preset_id.clone() }); // ApplyFormationPreset_guide_hook
                    broadcast_mutation(state, mut_res, Some((cid, out_tx))).await;
                }
                Err(code) => send_err(out_tx, code, party_error_text(code)).await,
            }
        }
    }
}

/// Broadcast updated `PartySnapshot`, cleared snapshots for removed players, and world AOI badges.
pub(super) async fn broadcast_mutation(
    state: &Arc<GatewayState>,
    mut_res: crate::party::PartyMutationResult,
    caller_override: Option<(u64, &mpsc::Sender<OutboundCommand>)>,
) {
    if !mut_res.flag_updates.is_empty() {
        state.world.update_party_flags(&mut_res.flag_updates);
    }

    let snap = mut_res.party_id.and_then(|pid| {
        state
            .parties
            .snapshot_for_party(pid, &state.db, &state.data, &state.world)
    });
    if let Some(pid) = mut_res.party_id {
        state.world_chat.sync_party_snapshot(pid, snap.as_ref());
    }

    for &cid in &mut_res.affected_char_ids {
        let msg = ServerMsg::PartySnapshot(snap.clone());
        deliver(state, cid, msg, caller_override).await;
    }
    if let Some(ref s) = snap {
        let alert = ServerMsg::AgentAlert {
            kind: shared_proto::AgentEventKind::PartyUpdated,
            summary: format!("队伍 #{} 成员更新（{} 人）", s.party_id, s.members.len()),
            detail_json: format!(
                r#"{{"party_id":{},"leader_char_id":{},"member_count":{}}}"#,
                s.party_id,
                s.leader_char_id,
                s.members.len()
            ),
        };
        state
            .sessions
            .broadcast_agent_alert_to_subscribers(shared_proto::AgentEventKind::PartyUpdated, alert);
    }
    for cid in mut_res.cleared_char_ids {
        deliver(state, cid, ServerMsg::PartySnapshot(None), caller_override).await;
    }
}

async fn deliver(
    state: &Arc<GatewayState>,
    target_char_id: u64,
    msg: ServerMsg,
    caller_override: Option<(u64, &mpsc::Sender<OutboundCommand>)>,
) {
    if let Some((caller_id, tx)) = caller_override {
        if caller_id == target_char_id {
            let _ = tx.send(OutboundCommand::Send(msg)).await;
            return;
        }
    }
    let _ = state.world.send_to_char(target_char_id, msg);
}

async fn send_err(out_tx: &mpsc::Sender<OutboundCommand>, code: GameErrorCode, msg: &str) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error {
            code,
            message: msg.into(),
        }))
        .await;
}

pub(super) fn party_error_text(code: GameErrorCode) -> &'static str {
    match code {
        GameErrorCode::AlreadyInParty => "您或对方已在队伍中",
        GameErrorCode::NotInParty => "当前未加入任何队伍",
        GameErrorCode::PartyNotFound => "目标队伍不存在或已解散",
        GameErrorCode::PartyFull => "队伍已满（最多 5 名成员）",
        GameErrorCode::NotPartyLeader => "仅队长可执行此操作",
        GameErrorCode::PartyLockedInBattle => "战斗中禁止调整阵法或解散/移出成员",
        GameErrorCode::PartyFollowerCannotMove => "跟随队长中无法自由移动或切图，请先暂离",
        GameErrorCode::PartyInviteNotFound => "邀请或入队申请已失效",
        GameErrorCode::FormationPositionOverlap => "阵法站位重叠",
        GameErrorCode::FormationPositionOutOfBounds => "阵法坐标超出 5×3 棋盘范围",
        GameErrorCode::PartyCrossMapBlocked => "当前无法跨图归队",
        _ => "组队操作失败",
    }
}
