//! WebSocket gateway handlers for Pet Progression Realm (`L01` 万灵栖境):
//! `QueryPetRealmStatus`, `UsePetLureIncense`, `EngagePetRealmSpawn`, and post-MoveTo hidden step dispatch.

use std::sync::Arc;

use game_data::ChallengeStar;
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::net::session::OutboundCommand;
use crate::pet_realm::hourly_broadcast::broadcast_spawn_state_update;

use xian_shield_wire::ShieldClientKind;

use super::anticheat_hooks::PreDispatchVerdict;
use super::shield::now_unix_ms;
use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    client_kind: ShieldClientKind,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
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

    match msg {
        ClientMsg::QueryPetRealmStatus { map_id } => {
            let now = now_unix_ms();
            match state
                .pet_realm
                .query_status(&state.db, &state.data, cid, &map_id, now)
            {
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
        ClientMsg::UsePetLureIncense => {
            let now = now_unix_ms();
            match state
                .pet_realm
                .use_lure_incense(&state.db, &state.data, cid, now)
            {
                Ok(_expires_ms) => {
                    let today = state.daily.current_day();
                    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                        &state.db,
                        &state.data,
                        cid,
                        today,
                    ) {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
                            .await;
                    }
                    if let Ok(status_msg) = state.pet_realm.query_status(
                        &state.db,
                        &state.data,
                        cid,
                        &state.data.pet_realm.map_id,
                        now,
                    ) {
                        let _ = out_tx.send(OutboundCommand::Send(status_msg)).await;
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
        ClientMsg::EngagePetRealmSpawn { spawn_id } => {
            handle_engage_spawn_inner(state, acc_id, cid, spawn_id, None, client_kind, out_tx).await;
        }
        _ => {}
    }
}

pub(super) async fn handle_engage_spawn_with_star(
    state: &Arc<GatewayState>,
    cid: u64,
    spawn_id: u64,
    requested_star: Option<ChallengeStar>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    handle_engage_spawn_inner(state, cid, cid, spawn_id, requested_star, ShieldClientKind::WebWasm, out_tx).await;
}

#[allow(clippy::too_many_arguments)]
async fn handle_engage_spawn_inner(
    state: &Arc<GatewayState>,
    acc_id: u64,
    cid: u64,
    spawn_id: u64,
    requested_star: Option<ChallengeStar>,
    client_kind: ShieldClientKind,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    if state.parties.is_active_follower(cid) {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::Error {
                code: GameErrorCode::NotPartyLeader,
                message: "组队跟随状态下仅队长可发起整点明雷挑战".into(),
            }))
            .await;
        return;
    }
    let Some((player_map, ent)) = state.world.get_entity(cid) else {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::Error {
                code: GameErrorCode::PetRealmSpawnUnavailable,
                message: "请先进入万灵栖境（L01）再挑战整点明雷".into(),
            }))
            .await;
        return;
    };
    if ent.in_battle {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::Error {
                code: GameErrorCode::TargetBusyInBattle,
                message: "当前已在战斗中，无法重复挑战明雷".into(),
            }))
            .await;
        return;
    }
    let now = now_unix_ms();
    match state.anticheat.check_pet_realm_spawn_engage(
        acc_id,
        cid,
        spawn_id,
        &player_map,
        &state.data.pet_realm.map_id,
        now,
        state.shield.current_mode(),
        client_kind,
    ) {
        PreDispatchVerdict::Allow => {}
        PreDispatchVerdict::Reject(code) => {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Error {
                    code,
                    message: "当前无法发起整点明雷挑战，请稍后重试".into(),
                }))
                .await;
            return;
        }
        PreDispatchVerdict::Kick(code) => {
            let _ = out_tx
                .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                    code,
                    message: "session expired".into(),
                }))
                .await;
            return;
        }
    }
    let (record, engaged_view) = match state.pet_realm.hourly().try_engage_spawn(
        &state.db,
        &state.data,
        spawn_id,
        cid,
        &ent.name,
        &player_map,
        (ent.pos_x, ent.pos_y),
        now,
    ) {
        Ok(res) => res,
        Err(code) => {
            let msg = match code {
                GameErrorCode::InvalidTarget => "距离整点明雷过远，请先走近灵兽所在灵坛",
                _ => "该整点明雷已被其他道友抢先交战或已消散",
            };
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Error {
                    code,
                    message: msg.into(),
                }))
                .await;
            return;
        }
    };

    let battle_seed = now
        ^ spawn_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ cid.wrapping_mul(0xBF58_476D);
    match state.pvp.start_pet_realm_hourly_battle_with_star(
        &state.db,
        &state.data,
        &state.world,
        &state.parties,
        &state.sessions,
        cid,
        spawn_id,
        record.pet.clone(),
        requested_star,
        battle_seed,
        state.daily.current_day(),
    ) {
        Ok((snap, tier_ev)) => {
            let notice = format!(
                "【万灵栖境】「{}」已抢先向整点「{}」发起挑战！",
                ent.name, record.pet.name
            );
            broadcast_spawn_state_update(&state.world, &record.map_id, engaged_view, notice);
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::BattleStart(snap)))
                .await;
            if let Some(ev) = tier_ev {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::ChallengeTier(ev)))
                    .await;
            }
        }
        Err(code) => {
            state.pet_realm.hourly().rollback_engage_lock(&state.db, spawn_id, now);
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Error {
                    code,
                    message: "进入整点明雷战斗失败（队伍成员可能正在战斗中）".into(),
                }))
                .await;
        }
    }
}

/// Invoked immediately after a validated `MoveTo` succeeds on `map_id`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn on_post_move_step(
    state: &Arc<GatewayState>,
    acc_id: u64,
    cid: u64,
    map_id: &str,
    old_pos: (u16, u16),
    new_pos: (u16, u16),
    client_kind: ShieldClientKind,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    if map_id != state.data.pet_realm.map_id {
        return;
    }
    let now = now_unix_ms();
    match state.anticheat.check_pet_realm_step(
        acc_id,
        cid,
        new_pos.0,
        new_pos.1,
        now,
        state.shield.current_mode(),
        client_kind,
    ) {
        PreDispatchVerdict::Allow => {}
        PreDispatchVerdict::Reject(code) => {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::Error {
                    code,
                    message: "移动节奏异常，请稍作停顿后再继续探索".into(),
                }))
                .await;
            return;
        }
        PreDispatchVerdict::Kick(code) => {
            let _ = out_tx
                .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                    code,
                    message: "session expired".into(),
                }))
                .await;
            return;
        }
    }
    let Some(step_res) = state.pet_realm.on_valid_step(
        &state.db,
        &state.data,
        &state.world,
        cid,
        map_id,
        old_pos,
        new_pos,
        now,
    ) else {
        return;
    };

    if step_res.triggered {
        let today = state.daily.current_day();
        if let Ok(snap) = state.pvp.start_pet_realm_hidden_battle(
            &state.db,
            &state.data,
            &state.world,
            &state.parties,
            &state.sessions,
            cid,
            step_res.lure_active,
            step_res.encounter_seed,
            today,
        ) {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::BattleStart(snap)))
                .await;
            if let Ok(status_msg) = state
                .pet_realm
                .query_status(&state.db, &state.data, cid, map_id, now)
            {
                let _ = out_tx.send(OutboundCommand::Send(status_msg)).await;
            }
        }
    } else if step_res.aura_changed {
        if let Ok(status_msg) = state
            .pet_realm
            .query_status(&state.db, &state.data, cid, map_id, now)
        {
            let _ = out_tx.send(OutboundCommand::Send(status_msg)).await;
        }
    }
}
