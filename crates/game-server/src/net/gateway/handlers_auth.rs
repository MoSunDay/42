//! Ping, Register, Login, ResumeSession, CreateChar & AllocateTalents handlers.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::auth_remember::{
    authenticate_with_remember_token, issue_remember_token, revoke_remember_token,
};
use crate::db::now_unix_ms;
use crate::net::session::OutboundCommand;

use super::GatewayState;

async fn release_previous_account_session(
    state: &Arc<GatewayState>,
    active_session_id: &mut Option<u64>,
    next_account_id: u64,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let Some(prev_sid) = *active_session_id else {
        return;
    };
    if state
        .sessions
        .get_session_identity(prev_sid)
        .is_some_and(|(prev_acc_id, _)| prev_acc_id == next_account_id)
    {
        return;
    }
    if let Some((_, Some(prev_cid))) = state
        .sessions
        .sign_out_session_if_current(prev_sid, out_tx)
    {
        state.world.leave_world(prev_cid);
        if let Some(mut_res) = state.parties.on_player_disconnect(&state.world, prev_cid) {
            super::handlers_party::broadcast_mutation(state, mut_res, None).await;
        }
    }
    *active_session_id = None;
}

async fn complete_authenticated_login(
    state: &Arc<GatewayState>,
    active_session_id: &mut Option<u64>,
    acc_id: u64,
    username: String,
    char_id: Option<u64>,
    rotated_remember: Option<(String, i64)>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    release_previous_account_session(state, active_session_id, acc_id, out_tx).await;
    let (sid, token, battle) =
        state
            .sessions
            .bind_login(acc_id, username.clone(), char_id, out_tx.clone());
    *active_session_id = Some(sid);
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::LoginOk {
            session_token: token,
            has_char: char_id.is_some(),
        }))
        .await;
    if let Some((remember_token, expires_at_ms)) = rotated_remember {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::RememberTokenIssued {
                username,
                remember_token,
                expires_at_ms,
            }))
            .await;
    }
    if let Some(cid) = char_id {
        state.parties.on_player_reconnect(cid);
        let st = Arc::clone(state);
        let day = state.daily.current_day();
        if let Ok(Ok(snap)) = tokio::task::spawn_blocking(move || {
            AuthCharService::build_char_snapshot_at_day(&st.db, &st.data, cid, day)
        })
        .await
        {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                    snap,
                ))))
                .await;
        }
    }
    if let Some(b) = battle {
        let bid = b.battle_id;
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::BattleReconnect(b)))
            .await;
        if let Some(cid) = char_id {
            if let Some(mark_msg) = state.pvp.reconnect_marks_for_char(bid, cid) {
                let _ = out_tx.send(OutboundCommand::Send(mark_msg)).await;
            }
        }
    }
}

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: &mut Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::Ping { .. } => {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Pong {
                    server_time_ms: now_ms,
                }))
                .await;
        }
        ClientMsg::Register { username, password } => {
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let uname = username.clone();
            let res = tokio::task::spawn_blocking(move || {
                AuthCharService::register(&st.db, &uname, &password)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok(acc_id) => {
                    release_previous_account_session(state, active_session_id, acc_id, out_tx).await;
                    let (sid, token, battle) = state.sessions.bind_login(
                        acc_id,
                        username,
                        None,
                        out_tx.clone(),
                    );
                    *active_session_id = Some(sid);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::LoginOk {
                            session_token: token,
                            has_char: false,
                        }))
                        .await;
                    if let Some(b) = battle {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::BattleReconnect(b)))
                            .await;
                    }
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::Login { username, password } => {
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let uname = username.clone();
            let allow_auto = state.allow_auto_register_on_login;
            let res = tokio::task::spawn_blocking(move || {
                AuthCharService::login(&st.db, &uname, &password, allow_auto)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok((acc_id, char_id)) => {
                    complete_authenticated_login(
                        state,
                        active_session_id,
                        acc_id,
                        username,
                        char_id,
                        None,
                        out_tx,
                    )
                    .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::IssueRememberToken { device_label } => {
            let Some((acc_id, _)) = (*active_session_id)
                .and_then(|sid| state.sessions.get_session_identity(sid))
            else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::AuthFailed,
                        message: "请先登录账号".into(),
                    }))
                    .await;
                return;
            };
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let now_ms = now_unix_ms();
            let res = tokio::task::spawn_blocking(move || {
                issue_remember_token(&st.db, acc_id, &device_label, now_ms)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok(issued) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::RememberTokenIssued {
                            username: issued.username,
                            remember_token: issued.remember_token,
                            expires_at_ms: issued.expires_at_ms,
                        }))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::LoginWithRememberToken {
            username,
            remember_token,
            rotate,
        } => {
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let now_ms = now_unix_ms();
            let res = tokio::task::spawn_blocking(move || {
                authenticate_with_remember_token(&st.db, &username, &remember_token, rotate, now_ms)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok(outcome) => {
                    complete_authenticated_login(
                        state,
                        active_session_id,
                        outcome.account_id,
                        outcome.username,
                        outcome.char_id,
                        outcome.rotated_token,
                        out_tx,
                    )
                    .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::RevokeRememberToken { remember_token } => {
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let now_ms = now_unix_ms();
            let res = tokio::task::spawn_blocking(move || {
                revoke_remember_token(&st.db, &remember_token, now_ms)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok(revoked) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::RememberTokenRevoked {
                            revoked,
                        }))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::ResumeSession { token } => {
            match state.sessions.resume_session(&token, out_tx.clone()) {
                Ok((sid, acc_id, char_id, battle, active_token)) => {
                    if *active_session_id != Some(sid) {
                        release_previous_account_session(state, active_session_id, acc_id, out_tx)
                            .await;
                    }
                    *active_session_id = Some(sid);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::LoginOk {
                            session_token: active_token,
                            has_char: char_id.is_some(),
                        }))
                        .await;
                    if let Some(cid) = char_id {
                        state.parties.on_player_reconnect(cid);
                        let st = Arc::clone(state);
                        let day = state.daily.current_day();
                        if let Ok(Ok(snap)) = tokio::task::spawn_blocking(move || {
                            AuthCharService::build_char_snapshot_at_day(
                                &st.db, &st.data, cid, day,
                            )
                        })
                        .await
                        {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                    Box::new(snap),
                                )))
                                .await;
                        }
                    }
                    if let Some(b) = battle {
                        let bid = b.battle_id;
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::BattleReconnect(b)))
                            .await;
                        if let Some(cid) = char_id {
                            if let Some(mark_msg) = state.pvp.reconnect_marks_for_char(bid, cid) {
                                let _ = out_tx.send(OutboundCommand::Send(mark_msg)).await;
                            }
                        }
                    }
                }
                Err(code) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code,
                            message: "无效或已过期的重连会话令牌".into(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::CreateChar { name, class_id } => {
            let Some(sid) = *active_session_id else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::AuthFailed,
                        message: "请先登录账号".into(),
                    }))
                    .await;
                return;
            };
            let Some((acc_id, _)) = state.sessions.get_session_identity(sid) else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::InvalidToken,
                        message: "会话无效".into(),
                    }))
                    .await;
                return;
            };
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                AuthCharService::create_character(
                    &st.db, &st.data, acc_id, &name, class_id,
                )
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok((char_id, snap)) => {
                    state.sessions.set_char_id(sid, char_id);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::CreateWanderer { name, appearance } => {
            let Some(sid) = *active_session_id else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::AuthFailed,
                        message: "请先登录账号".into(),
                    }))
                    .await;
                return;
            };
            let Some((acc_id, _)) = state.sessions.get_session_identity(sid) else {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::InvalidToken,
                        message: "会话无效".into(),
                    }))
                    .await;
                return;
            };
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                crate::char_sect::create_wanderer(&st.db, &st.data, acc_id, &name, &appearance)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok((char_id, snap)) => {
                    state.sessions.set_char_id(sid, char_id);
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::SelectSect { class_id } => {
            let Some(cid) = (*active_session_id)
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
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                crate::char_sect::select_sect_and_sync(&st.db, &st.data, cid, class_id)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok(snap) => {
                    let _ = crate::guide_adapter::emit_and_notify(
                        &state.db, &state.data, &state.sessions, cid,
                        xianguide::GuideDomainEvent::SectSelected { class_id: format!("{:?}", snap.class_id).to_ascii_lowercase() },
                    );
                    state.world.update_entity_identity(
                        cid,
                        snap.class_id,
                        snap.sect_chosen,
                        snap.hero_asset_id.clone(),
                        snap.appearance.clone(),
                    );
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::UpdateAppearance { appearance } => {
            let Some(cid) = (*active_session_id)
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
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                crate::char_sect::update_appearance_and_sync(&st.db, &st.data, cid, &appearance)
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match res {
                Ok(snap) => {
                    state.world.update_entity_identity(
                        cid,
                        snap.class_id,
                        snap.sect_chosen,
                        snap.hero_asset_id.clone(),
                        snap.appearance.clone(),
                    );
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        ClientMsg::AllocateTalents { allocations } => {
            let Some(cid) = (*active_session_id)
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
            match AuthCharService::allocate_talents(
                &state.db,
                &state.data,
                cid,
                &allocations,
            ) {
                Ok(snap) => {
                    let pts: u8 = snap.talents.iter().fold(0u8, |a, t| a.saturating_add(t.rank));
                    let _ = crate::guide_adapter::emit_and_notify(
                        &state.db, &state.data, &state.sessions, cid,
                        xianguide::GuideDomainEvent::TalentsAllocated { points_spent: pts },
                    );
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            snap,
                        ))))
                        .await;
                }
                Err(e) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: e.error_code(),
                            message: e.user_message(),
                        }))
                        .await;
                }
            }
        }
        _ => {}
    }
}
