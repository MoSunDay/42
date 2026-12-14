//! Guild lifecycle, chat, war signup & GuildWarStatus query handlers.

use std::sync::Arc;

use shared_proto::{ClientMsg, GameErrorCode, GuildCommand, ServerMsg};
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
        ClientMsg::Guild(gcmd) => {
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
            match gcmd {
                GuildCommand::Create { name } => {
                    match state.guilds.create_guild(
                        &state.db,
                        &state.world,
                        &state.sessions,
                        cid,
                        &name,
                    ) {
                        Ok(view) => {
                            let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::GuildJoinedOrCreated { guild_id: view.guild_id });
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                    view,
                                )))
                                .await;
                            if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                &state.db,
                                &state.data,
                                cid,
                                state.daily.current_day(),
                            ) {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(
                                        ServerMsg::CharSnapshot(Box::new(snap)),
                                    ))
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
                GuildCommand::Apply { guild_id } => {
                    match state.guilds.apply_to_guild(&state.db, cid, guild_id) {
                        Ok(()) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(
                                    ServerMsg::ActivityFeedback {
                                        activity_id: "guild".into(),
                                        summary: format!("已向帮派 #{guild_id} 提交入帮申请"),
                                        rewards_summary: vec![],
                                    },
                                ))
                                .await;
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
                GuildCommand::Approve { char_id } => {
                    match state.guilds.approve_application(
                        &state.db,
                        &state.world,
                        &state.sessions,
                        cid,
                        char_id,
                    ) {
                        Ok(view) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                    view,
                                )))
                                .await;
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
                GuildCommand::Kick { char_id } => {
                    match state.guilds.kick_member(
                        &state.db,
                        &state.world,
                        &state.sessions,
                        cid,
                        char_id,
                    ) {
                        Ok(view) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                    view,
                                )))
                                .await;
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
                GuildCommand::SetRank { char_id, rank } => {
                    match state.guilds.set_member_rank(
                        &state.db,
                        &state.sessions,
                        cid,
                        char_id,
                        rank,
                    ) {
                        Ok(view) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                    view,
                                )))
                                .await;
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
                GuildCommand::SetNotice { notice } => {
                    match state
                        .guilds
                        .set_notice(&state.db, &state.sessions, cid, &notice)
                    {
                        Ok(view) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                    view,
                                )))
                                .await;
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
                GuildCommand::Leave => {
                    match state.guilds.leave_guild(&state.db, &state.world, cid) {
                        Ok(()) => {
                            if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                &state.db,
                                &state.data,
                                cid,
                                state.daily.current_day(),
                            ) {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(
                                        ServerMsg::CharSnapshot(Box::new(snap)),
                                    ))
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
                GuildCommand::Chat { message } => {
                    if let Err(e) = state.guilds.broadcast_chat(
                        &state.db,
                        &state.sessions,
                        cid,
                        &message,
                    ) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::Error {
                                code: e.error_code(),
                                message: e.to_string(),
                            }))
                            .await;
                    }
                }
                GuildCommand::SignupWar { target_map_id } => {
                    match state.guild_war.signup_for_map(
                        &state.db,
                        &state.data,
                        cid,
                        &target_map_id,
                    ) {
                        Ok(_) => {
                            if let Ok(status_msg) = state
                                .guild_war
                                .build_status_msg(&state.db, &state.world)
                            {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(status_msg))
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
                GuildCommand::Query => {
                    match crate::guild::GuildManager::get_member_guild_and_rank(
                        &state.db, cid,
                    ) {
                        Ok((gid, _)) => {
                            match crate::guild::GuildManager::build_guild_view(
                                &state.db,
                                &state.sessions,
                                gid,
                            ) {
                                Ok(view) => {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(
                                            ServerMsg::GuildSnapshot(view),
                                        ))
                                        .await;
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
            }
        }
        ClientMsg::QueryGuildWar => {
            match state.guild_war.build_status_msg(&state.db, &state.world) {
                Ok(status_msg) => {
                    let _ = out_tx.send(OutboundCommand::Send(status_msg)).await;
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
