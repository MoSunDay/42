//! NineHeavensTower, SpiritConvoy, DaoSparring & StartInteractiveBattle handlers.

use std::sync::Arc;

use shared_proto::{ActivityCommand, AgentEventKind, ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::net::session::OutboundCommand;
use crate::tower_convoy::CONVOY_DEFAULT_TIMEOUT_MS;

use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::Activity(ActivityCommand::EnterNineHeavensTower { floor }) => {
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
            let seed = cid.wrapping_mul(0x9E37_79B9) ^ (floor as u64 * 1013) ^ 202632;
            match state.tower.challenge_floor(
                &state.db,
                &state.data,
                &state.daily,
                cid,
                &current_map,
                floor,
                None,
                seed,
            ) {
                Ok(res) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::ActivityProgressed { activity_id: "nine_heavens_tower".into(), progress_steps: res.floor as u32, won: res.victory });
                    let summary_copy = res.summary.clone();
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "nine_heavens_tower".into(),
                            summary: res.summary,
                            rewards_summary: res.rewards_summary,
                        }))
                        .await;
                    if let Some(team) = state.parties.following_combatants_for(cid) {
                        if team.len() > 1 && res.victory {
                            let mids: Vec<u64> = team.into_iter().map(|s| s.char_id).collect();
                            crate::party_coop_daily::settle_and_notify_following_teammates(
                                state,
                                cid,
                                &mids,
                                "nine_heavens_tower",
                                &summary_copy,
                                seed,
                            )
                            .await;
                        }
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
        ClientMsg::Activity(ActivityCommand::StartSpiritConvoy { map_id }) => {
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
            let now_ms = crate::db::now_unix_ms();
            match state.convoys.start_convoy(
                &state.db,
                &state.data,
                &state.daily,
                &state.world,
                cid,
                &map_id,
                now_ms,
                CONVOY_DEFAULT_TIMEOUT_MS,
            ) {
                Ok((convoy, quota)) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "spirit_convoy".into(),
                            summary: format!(
                                "已在 {} 开启 PVP 灵舟护航（编号 {}，今日 {}/{} 次）",
                                convoy.map_id,
                                convoy.convoy_id,
                                quota.used_today,
                                quota.daily_limit
                            ),
                            rewards_summary: vec![format!("convoy_id:{}", convoy.convoy_id)],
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
        ClientMsg::Activity(ActivityCommand::CompleteSpiritConvoy { convoy_id }) => {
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
            let now_ms = crate::db::now_unix_ms();
            let seed = cid.wrapping_mul(0x9E37_79B9) ^ convoy_id ^ 20_26_45;
            match state.convoys.complete_convoy(
                &state.db,
                &state.data,
                &state.world,
                convoy_id,
                now_ms,
                seed,
            ) {
                Ok(settled) => {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: "spirit_convoy".into(),
                            summary: format!(
                                "灵舟护航 #{} 已在 {} 安全抵达并结算奖励！",
                                settled.convoy_id, settled.map_id
                            ),
                            rewards_summary: settled.escort_rewards,
                        }))
                        .await;
                    if let Some(alert) = settled.s_grade_alert {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                kind: AgentEventKind::SGradeDrop,
                                summary: alert,
                                detail_json: format!(
                                    r#"{{"convoy_id":{},"map_id":"{}"}}"#,
                                    settled.convoy_id, settled.map_id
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
        ClientMsg::Activity(ActivityCommand::StartDaoSparring) => {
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
                .map(|(m, _)| m);
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let spar_res = tokio::task::spawn_blocking(move || {
                let map = current_map
                    .or_else(|| {
                        st.db
                            .get_character(cid as i64)
                            .ok()
                            .flatten()
                            .map(|c| c.map_id)
                    })
                    .unwrap_or_else(|| "M01".to_string());
                let outcome = st.daily.execute_dao_sparring(
                    &st.db,
                    &st.data,
                    cid,
                    &map,
                    true,
                )?;
                let snap = AuthCharService::build_char_snapshot_at_day(
                    &st.db,
                    &st.data,
                    cid,
                    st.daily.current_day(),
                )
                .ok();
                Ok::<_, crate::db::DbError>((outcome, snap))
            })
            .await
            .unwrap_or_else(|e| {
                Err(crate::db::DbError::rejected(
                    GameErrorCode::InternalError,
                    e.to_string(),
                ))
            });
            match spar_res {
                Ok((outcome, snap)) => {
                    let _ = crate::guide_adapter::emit_and_notify(&state.db, &state.data, &state.sessions, cid, xianguide::GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_first_spar".into()), won: true });
                    let summary_copy = outcome.summary.clone();
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                            activity_id: outcome.activity_id,
                            summary: outcome.summary,
                            rewards_summary: outcome.rewards_summary,
                        }))
                        .await;
                    if let Some(team) = state.parties.following_combatants_for(cid) {
                        if team.len() > 1 {
                            let mids: Vec<u64> = team.into_iter().map(|s| s.char_id).collect();
                            crate::party_coop_daily::settle_and_notify_following_teammates(
                                state,
                                cid,
                                &mids,
                                "dao_sparring",
                                &summary_copy,
                                cid ^ 202633,
                            )
                            .await;
                        }
                    }
                    if let Some(snap) = snap {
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
        ClientMsg::Activity(ActivityCommand::StartInteractiveBattle { encounter }) => {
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
            match state.pvp.start_interactive_pve_with_party(
                &state.db,
                &state.data,
                &state.world,
                &state.sessions,
                &state.parties,
                cid,
                &encounter,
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
                        GameErrorCode::TargetBusyInBattle => "当前已在战斗中",
                        GameErrorCode::NotPartyLeader => "仅队长可代表队伍开启回合制实战",
                        _ => "开启回合制实战失败",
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
        _ => {}
    }
}
