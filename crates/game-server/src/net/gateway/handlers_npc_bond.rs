//! WebSocket gateway handler for `ClientMsg::NpcBond(NpcBondClientMsg)`.

use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, NpcBondClientMsg, ServerMsg};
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
    let ClientMsg::NpcBond(cmd) = msg else {
        return;
    };
    let Some(cid) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(_, cid)| cid)
    else {
        send_err(out_tx, GameErrorCode::CharacterNotFound, "请先登录并创建角色").await;
        return;
    };
    let today = state.daily.current_day();

    match cmd {
        NpcBondClientMsg::QueryRoster => {
            match state
                .npc_bond
                .build_roster_sync(&state.db, &state.data, &state.parties, cid, today)
            {
                Ok(ev) => {
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::NpcBond(ev))).await;
                }
                Err(code) => send_err(out_tx, code, "读取 NPC 结交名录失败").await,
            }
        }
        NpcBondClientMsg::InspectNpc { npc_id } => {
            match state
                .npc_bond
                .inspect_npc(&state.db, &state.data, &state.parties, cid, &npc_id, today)
            {
                Ok(detail) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::NpcBond(
                            shared_proto::NpcBondServerMsg::NpcDetail(Box::new(detail)),
                        )))
                        .await;
                }
                Err(code) => send_err(out_tx, code, "未找到该拟人化 NPC").await,
            }
        }
        NpcBondClientMsg::TalkNpc { npc_id } => {
            match state
                .npc_bond
                .talk_npc(&state.db, &state.data, cid, &npc_id, today, None)
            {
                Ok(ev) => {
                    if let shared_proto::NpcBondServerMsg::TalkOutcome {
                        npc_id: ref talked_id,
                        talked_today_count,
                        limit_reached: false,
                        ..
                    } = ev
                    {
                        let _ = crate::guide_adapter::emit_and_notify(
                            &state.db,
                            &state.data,
                            &state.sessions,
                            cid,
                            xianguide::GuideDomainEvent::NpcTalked {
                                npc_id: talked_id.clone(),
                                talked_today_count,
                            },
                        );
                    }
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::NpcBond(ev))).await;
                    push_roster_sync(state, cid, today, out_tx).await;
                }
                Err(code) => send_err(out_tx, code, "与 NPC 对话失败").await,
            }
        }
        NpcBondClientMsg::RespondDialogueEvent {
            event_id,
            choice_idx,
        } => {
            match state.npc_bond.respond_dialogue_event(
                &state.db,
                &state.data,
                &state.world,
                &state.sessions,
                &state.pvp,
                cid,
                event_id,
                choice_idx,
            ) {
                Ok((ev, battle_snap)) => {
                    if let shared_proto::NpcBondServerMsg::EventResolved {
                        npc_id: ref resolved_npc_id,
                        battle_started: false,
                        ..
                    } = ev
                    {
                        let _ = crate::guide_adapter::emit_and_notify(
                            &state.db,
                            &state.data,
                            &state.sessions,
                            cid,
                            xianguide::GuideDomainEvent::NpcDialogueEventResolved {
                                npc_id: resolved_npc_id.clone(),
                                event_kind: "dialogue_event".into(),
                                pk_duel: false,
                            },
                        );
                    }
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::NpcBond(ev))).await;
                    if let Some(bsnap) = battle_snap {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::BattleStart(bsnap)))
                            .await;
                    } else if let Ok(cs) =
                        AuthCharService::build_char_snapshot_at_day(&state.db, &state.data, cid, today)
                    {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(cs))))
                            .await;
                    }
                    push_roster_sync(state, cid, today, out_tx).await;
                }
                Err(code) => send_err(out_tx, code, "处理对话随机事件失败或事件已结算").await,
            }
        }
        NpcBondClientMsg::InviteNpcToParty { npc_id } => {
            match state.npc_bond.invite_npc_to_party(
                &state.db,
                &state.data,
                &state.world,
                &state.parties,
                cid,
                &npc_id,
                None,
            ) {
                Ok((ev, party_snap)) => {
                    if let shared_proto::NpcBondServerMsg::InviteOutcome {
                        npc_id: ref inv_npc_id,
                        accepted,
                        ..
                    } = ev
                    {
                        let affinity = state
                            .db
                            .get_npc_bond(cid, inv_npc_id)
                            .map(|b| b.affinity)
                            .unwrap_or(0);
                        let _ = crate::guide_adapter::emit_and_notify(
                            &state.db,
                            &state.data,
                            &state.sessions,
                            cid,
                            xianguide::GuideDomainEvent::NpcPartyInvited {
                                npc_id: inv_npc_id.clone(),
                                accepted,
                                affinity,
                            },
                        );
                    }
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::NpcBond(ev))).await;
                    if let Some(ps) = party_snap {
                        for member in &ps.members {
                            if !member.is_npc {
                                state.world.send_to_char(
                                    member.char_id,
                                    ServerMsg::PartySnapshot(Some(ps.clone())),
                                );
                            }
                        }
                    }
                    push_roster_sync(state, cid, today, out_tx).await;
                }
                Err(code) => send_err(out_tx, code, "邀请 NPC 入队失败（可能队伍已满、非队长或战斗中）").await,
            }
        }
        NpcBondClientMsg::DismissNpcFromParty { npc_id } => {
            match state.parties.remove_npc_companion(&state.world, cid, &npc_id) {
                Ok(res) => {
                    let snap = res
                        .party_id
                        .and_then(|pid| state.parties.snapshot_for_party(pid, &state.db, &state.data, &state.world));
                    for member_cid in &res.affected_char_ids {
                        state
                            .world
                            .send_to_char(*member_cid, ServerMsg::PartySnapshot(snap.clone()));
                    }
                    push_roster_sync(state, cid, today, out_tx).await;
                }
                Err(code) => send_err(out_tx, code, "请离 NPC 队友失败").await,
            }
        }
        NpcBondClientMsg::GiftNpc { npc_id } => {
            match state
                .npc_bond
                .gift_npc(&state.db, &state.data, cid, &npc_id, today)
            {
                Ok(ev) => {
                    if let shared_proto::NpcBondServerMsg::EventResolved {
                        npc_id: ref gifted_npc_id,
                        new_affinity,
                        ..
                    } = ev
                    {
                        let _ = crate::guide_adapter::emit_and_notify(
                            &state.db,
                            &state.data,
                            &state.sessions,
                            cid,
                            xianguide::GuideDomainEvent::NpcGifted {
                                npc_id: gifted_npc_id.clone(),
                                new_affinity,
                            },
                        );
                    }
                    let _ = out_tx.send(OutboundCommand::Send(ServerMsg::NpcBond(ev))).await;
                    if let Ok(cs) =
                        AuthCharService::build_char_snapshot_at_day(&state.db, &state.data, cid, today)
                    {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(cs))))
                            .await;
                    }
                    push_roster_sync(state, cid, today, out_tx).await;
                }
                Err(GameErrorCode::DailyQuotaExhausted) => {
                    send_err(out_tx, GameErrorCode::DailyQuotaExhausted, "今日已向该道友奉茶赠礼，明日再来吧").await;
                }
                Err(GameErrorCode::InsufficientCurrency) => {
                    send_err(out_tx, GameErrorCode::InsufficientCurrency, "灵石不足（奉茶需 100 灵石）").await;
                }
                Err(code) => send_err(out_tx, code, "赠礼失败").await,
            }
        }
    }
}

async fn push_roster_sync(
    state: &Arc<GatewayState>,
    char_id: u64,
    today: i64,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    if let Ok(roster) = state
        .npc_bond
        .build_roster_sync(&state.db, &state.data, &state.parties, char_id, today)
    {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::NpcBond(roster)))
            .await;
    }
}

async fn send_err(out_tx: &mpsc::Sender<OutboundCommand>, code: GameErrorCode, msg: &str) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error {
            code,
            message: msg.to_string(),
        }))
        .await;
}
