//! WebSocket gateway handlers for unified `ClientMsg::SendChat` (`World`/`Party`/`Guild`/`Map`),
//! `PartyCommand::PostWorldRecruit`, and `PartyCommand::ListGlobalRecruits`.

use std::sync::Arc;

use game_data::ClassId;
use shared_proto::{
    AgentEventKind, ChatChannelKind, ClientMsg, GameErrorCode, PartyGoalTag, PartyRecruitCard,
    ServerMsg,
};
use tokio::sync::mpsc;

use crate::db::now_unix_ms;
use crate::net::session::OutboundCommand;
use crate::world_chat::sanitize_chat_message;

use super::GatewayState;

async fn send_err(out_tx: &mpsc::Sender<OutboundCommand>, code: GameErrorCode, msg: String) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error { code, message: msg }))
        .await;
}

fn resolve_sender_meta(state: &GatewayState, cid: u64) -> Option<(String, ClassId, String)> {
    if let Some((map_id, ent)) = state.world.get_entity(cid) {
        return Some((ent.name, ent.class_id, map_id));
    }
    let ch = state.db.get_character(cid as i64).ok().flatten()?;
    let cls = crate::auth::parse_class_id(&ch.class_id).unwrap_or(ClassId::Tianjian);
    Some((ch.name, cls, ch.map_id))
}

pub(super) async fn handle_send_chat(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let ClientMsg::SendChat { channel, message } = msg else {
        return;
    };
    let Some(cid) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(_, cid)| cid)
    else {
        send_err(out_tx, GameErrorCode::CharacterNotFound, "请先创建角色".into()).await;
        return;
    };

    let clean = match sanitize_chat_message(&message) {
        Ok(c) => c,
        Err((code, txt)) => {
            send_err(out_tx, code, txt).await;
            return;
        }
    };
    let Some((sender_name, sender_class, map_id)) = resolve_sender_meta(state, cid) else {
        send_err(out_tx, GameErrorCode::CharacterNotFound, "角色不存在".into()).await;
        return;
    };
    let sent_at_ms = now_unix_ms();

    match channel {
        ChatChannelKind::World => {
            if let Err((code, txt)) =
                state
                    .world_chat
                    .check_and_record_world_chat(cid, &clean, sent_at_ms)
            {
                send_err(out_tx, code, txt).await;
                return;
            }
            let broadcast = ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::World,
                sender_char_id: cid,
                sender_name,
                sender_class,
                message: clean,
                sent_at_ms,
                recruit_card: None,
            };
            let delivered = state.world.broadcast_all(broadcast.clone());
            // Guarantee sender receives echo even if not yet entered into a world scene.
            if delivered == 0 || state.world.get_entity(cid).is_none() {
                let _ = out_tx.send(OutboundCommand::Send(broadcast)).await;
            }
        }
        ChatChannelKind::Party => {
            let Some(pid) = state.parties.get_party_id(cid) else {
                send_err(out_tx, GameErrorCode::NotInParty, "当前未加入任何队伍".into()).await;
                return;
            };
            let members = state.parties.member_char_ids(pid);
            let broadcast = ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::Party,
                sender_char_id: cid,
                sender_name,
                sender_class,
                message: clean,
                sent_at_ms,
                recruit_card: None,
            };
            state.world.broadcast_to_chars(&members, broadcast.clone());
            if state.world.get_entity(cid).is_none() {
                let _ = out_tx.send(OutboundCommand::Send(broadcast)).await;
            }
        }
        ChatChannelKind::Guild => {
            if let Err(e) = state
                .guilds
                .broadcast_chat(&state.db, &state.sessions, cid, &clean)
            {
                send_err(out_tx, e.error_code(), e.to_string()).await;
                return;
            }
            let broadcast = ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::Guild,
                sender_char_id: cid,
                sender_name,
                sender_class,
                message: clean,
                sent_at_ms,
                recruit_card: None,
            };
            if let Ok(Some(ch)) = state.db.get_character(cid as i64) {
                if let Some(gid) = ch.guild_id {
                    let guild_cids: Vec<u64> = state
                        .db
                        .with_conn(|conn| {
                            let mut stmt = conn.prepare(
                                "SELECT char_id FROM characters WHERE guild_id = ?1",
                            )?;
                            let mut rows = stmt.query([gid])?;
                            let mut ids = Vec::new();
                            while let Some(r) = rows.next()? {
                                let id: i64 = r.get(0)?;
                                ids.push(id as u64);
                            }
                            Ok(ids)
                        })
                        .unwrap_or_default();
                    state.world.broadcast_to_chars(&guild_cids, broadcast);
                }
            }
        }
        ChatChannelKind::Map => {
            let broadcast = ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::Map,
                sender_char_id: cid,
                sender_name,
                sender_class,
                message: clean,
                sent_at_ms,
                recruit_card: None,
            };
            state.world.broadcast_to_map(&map_id, broadcast.clone());
            if state.world.get_entity(cid).is_none() {
                let _ = out_tx.send(OutboundCommand::Send(broadcast)).await;
            }
        }
    }
}

/// Handle `PartyCommand::PostWorldRecruit`: validate leader/activities/cooldown, index card,
/// broadcast structured World shout, and wake `AgentEventKind::WorldRecruitMatch` subscribers.
pub(super) async fn handle_post_world_recruit(
    state: &Arc<GatewayState>,
    cid: u64,
    activity_ids: Vec<String>,
    needed_classes: Vec<ClassId>,
    min_members: u8,
    message: String,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let Some(pid) = state.parties.get_party_id(cid) else {
        send_err(out_tx, GameErrorCode::NotInParty, "请先创建队伍再发布世界招募".into()).await;
        return;
    };
    let Some(snap) = state
        .parties
        .snapshot_for_party(pid, &state.db, &state.data, &state.world)
    else {
        send_err(out_tx, GameErrorCode::PartyNotFound, "队伍不存在".into()).await;
        return;
    };
    if snap.leader_char_id != cid {
        send_err(out_tx, GameErrorCode::NotPartyLeader, "仅队长可发布世界组队招募".into()).await;
        return;
    }
    if snap.in_battle {
        send_err(out_tx, GameErrorCode::PartyLockedInBattle, "战斗中无法发布世界招募".into()).await;
        return;
    }
    let max_size = state.data.party_formation.max_party_size;
    if (snap.members.len() as u8) >= max_size {
        send_err(out_tx, GameErrorCode::PartyFull, "队伍已满员，无需继续招募".into()).await;
        return;
    }
    if activity_ids.is_empty() || activity_ids.len() > 7 {
        send_err(
            out_tx,
            GameErrorCode::BadRequest,
            "请至少指定 1 项且不超过 7 项合法日常活动".into(),
        )
        .await;
        return;
    }
    let mut validated_ids = Vec::with_capacity(activity_ids.len());
    for aid in activity_ids {
        let trimmed = aid.trim().to_string();
        if state.data.activity(&trimmed).is_none() {
            send_err(
                out_tx,
                GameErrorCode::BadRequest,
                format!("未知日常活动编号：{trimmed}"),
            )
            .await;
            return;
        }
        if !validated_ids.contains(&trimmed) {
            validated_ids.push(trimmed);
        }
    }

    let clean_msg = if message.trim().is_empty() {
        let names: Vec<&str> = validated_ids
            .iter()
            .filter_map(|id| state.data.activity(id).map(|s| s.name.as_str()))
            .collect();
        format!(
            "{} 招募 {}/{}，来队友一起清日常！",
            names.join(" + "),
            snap.members.len(),
            max_size
        )
    } else {
        match sanitize_chat_message(&message) {
            Ok(c) => c,
            Err((code, txt)) => {
                send_err(out_tx, code, txt).await;
                return;
            }
        }
    };

    let now_ms = now_unix_ms();
    if let Err((code, txt)) = state.world_chat.check_and_record_world_recruit(cid, now_ms) {
        send_err(out_tx, code, txt).await;
        return;
    }

    let leader = snap
        .members
        .iter()
        .find(|m| m.char_id == cid)
        .cloned();
    let (leader_name, leader_class, map_id) = match leader {
        Some(l) => (l.name, l.class_id, l.map_id),
        None => resolve_sender_meta(state, cid)
            .unwrap_or_else(|| ("队长".into(), ClassId::Tianjian, "M01".into())),
    };
    let clamped_min = min_members.clamp(1, max_size);
    let card = PartyRecruitCard {
        party_id: pid,
        leader_char_id: cid,
        leader_name: leader_name.clone(),
        leader_class,
        map_id,
        goal_tag: snap.goal_tag,
        activity_ids: validated_ids,
        needed_classes,
        min_members: clamped_min,
        current_size: snap.members.len() as u8,
        max_size,
        auto_approve: snap.auto_approve,
        expires_at_ms: 0,
    };
    let stored = state.world_chat.upsert_recruit(card, now_ms);

    let broadcast = ServerMsg::ChatBroadcast {
        channel: ChatChannelKind::World,
        sender_char_id: cid,
        sender_name: leader_name,
        sender_class: leader_class,
        message: clean_msg.clone(),
        sent_at_ms: now_ms,
        recruit_card: Some(stored.clone()),
    };
    let delivered = state.world.broadcast_all(broadcast.clone());
    if delivered == 0 || state.world.get_entity(cid).is_none() {
        let _ = out_tx.send(OutboundCommand::Send(broadcast)).await;
    }

    let alert = ServerMsg::AgentAlert {
        kind: AgentEventKind::WorldRecruitMatch,
        summary: clean_msg,
        detail_json: serde_json::to_string(&stored).unwrap_or_else(|_| "{}".into()),
    };
    state
        .sessions
        .broadcast_agent_alert_to_subscribers(AgentEventKind::WorldRecruitMatch, alert);
}

/// Handle `PartyCommand::ListGlobalRecruits`: prune stale squads and return active directory.
pub(super) async fn handle_list_global_recruits(
    state: &Arc<GatewayState>,
    activity_id: Option<String>,
    goal_tag: Option<PartyGoalTag>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let now_ms = now_unix_ms();
    let candidates = state.world_chat.list_active_recruits(
        activity_id.as_deref(),
        goal_tag,
        now_ms,
    );
    let mut live = Vec::with_capacity(candidates.len());
    for mut card in candidates {
        match state
            .parties
            .snapshot_for_party(card.party_id, &state.db, &state.data, &state.world)
        {
            Some(snap) if !snap.in_battle && (snap.members.len() as u8) < card.max_size => {
                card.current_size = snap.members.len() as u8;
                card.auto_approve = snap.auto_approve;
                card.goal_tag = snap.goal_tag;
                live.push(card);
            }
            _ => {
                state.world_chat.remove_recruit(card.party_id);
            }
        }
    }
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::GlobalRecruitList {
            recruits: live,
        }))
        .await;
}
