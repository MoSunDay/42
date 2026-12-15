//! Per-connection RFC 6455 binary WebSocket loop: dual v1/v2 Shield framing, strict `seq`
//! anti-replay, non-blocking keepalive scheduler, token-bucket rate limiter & top-level router.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, encode_frame,
    unwrap_idempotent_payload, ActivityCommand, ClientMsg, GameErrorCode, ServerMsg,
};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use xian_shield_server::RiskAction;
use xian_shield_wire::{
    accept_rekey_notice, decode_control_msg, seal_frame, FrameDirection, RekeyNotice,
    SessionKeyChain, DEFAULT_REKEY_GRACE_MS, FLAG_BUSINESS, FLAG_CONTROL_KEEPALIVE,
    FLAG_CONTROL_REKEY, FLAG_HAS_IDEMPOTENCY,
};

use crate::net::rfc6455::{read_ws_frame, write_ws_frame, WsError, WsOpcode};
use crate::net::session::{OutboundCommand, TokenBucket};

use super::anticheat_hooks::PreDispatchVerdict;
use super::shield::{now_unix_ms, run_server_v2_handshake, ShieldV2State};
use super::handlers_npc_bond;
use super::{
    handlers_activities_a, handlers_activities_b, handlers_artifacts_pets, handlers_auth, handlers_challenge_tier, handlers_chat,
    handlers_pet_realm,
    handlers_equipment, handlers_guide, handlers_guild, handlers_inventory, handlers_life, handlers_market, handlers_party,
    handlers_world_battle, GatewayState,
};

struct ControlOutbound {
    flags: u16,
    payload: Vec<u8>,
}

pub(super) async fn run_ws_session(
    stream: TcpStream,
    source_ip_hash: [u8; 16],
    use_v2_shield: bool,
    state: Arc<GatewayState>,
) -> Result<(), WsError> {
    let (mut rd, mut wr) = stream.into_split();

    // Perform Wire Frame v2 Challenge-Response handshake before spawning writer loop if enabled
    let mut v2_state: Option<ShieldV2State> = if use_v2_shield {
        Some(
            run_server_v2_handshake(
                &mut rd,
                &mut wr,
                &state.shield,
                state.unauth_first_frame_timeout,
            )
            .await?,
        )
    } else {
        state.shield.v1_connections.fetch_add(1, Ordering::Relaxed);
        None
    };

    let shared_writer_chain: Arc<Mutex<Option<SessionKeyChain>>> =
        Arc::new(Mutex::new(v2_state.as_ref().map(|s| s.chain.clone())));

    let (out_tx, mut out_rx) = mpsc::channel::<OutboundCommand>(256);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<ControlOutbound>(32);

    // Writer task: encodes outbound business ServerMsg & v2 control frames cleanly
    let writer_chain = Arc::clone(&shared_writer_chain);
    let writer_handle = tokio::spawn(async move {
        let mut seq_v1 = 1u32;
        let mut seq_v2 = 1u64;
        loop {
            tokio::select! {
                biased;
                Some(ctrl) = ctrl_rx.recv() => {
                    let sealed = {
                        let guard = writer_chain.lock().unwrap();
                        guard.as_ref().and_then(|c| {
                            seal_frame(c, FrameDirection::ServerToClient, ctrl.flags, seq_v2, &ctrl.payload).ok()
                        })
                    };
                    if let Some(frame_bytes) = sealed {
                        seq_v2 = seq_v2.saturating_add(1);
                        if write_ws_frame(&mut wr, WsOpcode::Binary, &frame_bytes, None).await.is_err() {
                            break;
                        }
                    }
                }
                maybe_cmd = out_rx.recv() => {
                    let Some(cmd) = maybe_cmd else { break; };
                    match cmd {
                        OutboundCommand::Send(msg) => {
                            let frame_bytes = encode_outbound_msg(&writer_chain, &mut seq_v1, &mut seq_v2, &msg);
                            if let Some(bytes) = frame_bytes {
                                if write_ws_frame(&mut wr, WsOpcode::Binary, &bytes, None).await.is_err() {
                                    break;
                                }
                            }
                        }
                        OutboundCommand::KickAndClose(msg) => {
                            if let Some(bytes) = encode_outbound_msg(&writer_chain, &mut seq_v1, &mut seq_v2, &msg) {
                                let _ = write_ws_frame(&mut wr, WsOpcode::Binary, &bytes, None).await;
                            }
                            let _ = write_ws_frame(&mut wr, WsOpcode::Close, &[], None).await;
                            break;
                        }
                    }
                }
            }
        }
    });

    let mut bucket = TokenBucket::new(state.rate_limit_burst, state.rate_limit_per_sec);
    let mut active_session_id: Option<u64> = None;
    let mut last_v1_seq: u32 = 0;
    let mut unauth_deadline = tokio::time::Instant::now() + state.unauth_first_frame_timeout;
    let keepalive_sleep = tokio::time::sleep(state.shield.next_jitter_duration());
    tokio::pin!(keepalive_sleep);

    loop {
        let frame = if v2_state.is_some() {
            tokio::select! {
                () = &mut keepalive_sleep => {
                    if let Some(ref mut v2) = v2_state {
                        let now = now_unix_ms();
                        if let Some(action) = v2.check_keepalive_deadline(now, &state.shield) {
                            if matches!(action, RiskAction::KickSession | RiskAction::SuspendAccount) {
                                let _ = out_tx.send(OutboundCommand::KickAndClose(ServerMsg::Error {
                                    code: GameErrorCode::SessionInvalidated,
                                    message: "session expired".into(),
                                })).await;
                                break;
                            }
                        }
                        if v2.keepalive.pending.is_none() {
                            if let Ok(ch_payload) = v2.issue_next_keepalive(now, &state.shield) {
                                let _ = ctrl_tx.try_send(ControlOutbound {
                                    flags: FLAG_CONTROL_KEEPALIVE,
                                    payload: ch_payload,
                                });
                            }
                            keepalive_sleep.as_mut().reset(
                                tokio::time::Instant::now()
                                    + std::time::Duration::from_millis(state.shield.keepalive_cfg.challenge_timeout_ms + 25),
                            );
                        } else {
                            keepalive_sleep.as_mut().reset(tokio::time::Instant::now() + state.shield.next_jitter_duration());
                        }
                    }
                    continue;
                }
                res = async {
                    if active_session_id.is_none() {
                        match tokio::time::timeout_at(unauth_deadline, read_ws_frame(&mut rd, true)).await {
                            Ok(r) => r,
                            Err(_) => Err(WsError::Closed),
                        }
                    } else {
                        read_ws_frame(&mut rd, true).await
                    }
                } => match res {
                    Ok(f) => f,
                    Err(_) => break,
                }
            }
        } else if active_session_id.is_none() {
            match tokio::time::timeout_at(unauth_deadline, read_ws_frame(&mut rd, true)).await {
                Ok(Ok(f)) => f,
                Ok(Err(_)) | Err(_) => break,
            }
        } else {
            match read_ws_frame(&mut rd, true).await {
                Ok(f) => f,
                Err(_) => break,
            }
        };

        match frame.opcode {
            WsOpcode::Close => break,
            WsOpcode::Ping | WsOpcode::Pong => continue,
            WsOpcode::Binary => {
                if !bucket.try_consume() {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: GameErrorCode::RateLimited,
                            message: "请求过于频繁，请稍后再试".into(),
                        }))
                        .await;
                    continue;
                }

                let mut idem_key: Option<shared_proto::IdempotencyKey> = None;
                let msg: ClientMsg = if let Some(ref mut v2) = v2_state {
                    let now = now_unix_ms();
                    let (flags, inner_payload) = match v2.open_inbound(&frame.payload, now, &state.shield) {
                        Ok(v) => v,
                        Err(_) => {
                            let _ = out_tx
                                .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                                    code: GameErrorCode::SessionInvalidated,
                                    message: "session expired".into(),
                                }))
                                .await;
                            break;
                        }
                    };

                    if (flags & FLAG_CONTROL_KEEPALIVE) != 0 {
                        let action = v2.handle_keepalive_proof(inner_payload, now, &state.shield);
                        keepalive_sleep
                            .as_mut()
                            .reset(tokio::time::Instant::now() + state.shield.next_jitter_duration());
                        if matches!(action, RiskAction::KickSession | RiskAction::SuspendAccount) {
                            let _ = out_tx
                                .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                                    code: GameErrorCode::SessionInvalidated,
                                    message: "session expired".into(),
                                }))
                                .await;
                            break;
                        }
                        continue;
                    }

                    if (flags & FLAG_CONTROL_REKEY) != 0 {
                        let Ok(notice) = decode_control_msg::<RekeyNotice>(inner_payload) else {
                            break;
                        };
                        match accept_rekey_notice(&v2.chain, &notice, now, DEFAULT_REKEY_GRACE_MS) {
                            Ok(next_chain) => {
                                v2.chain = next_chain.clone();
                                *shared_writer_chain.lock().unwrap() = Some(next_chain);
                                continue;
                            }
                            Err(_) => {
                                let _ = out_tx
                                    .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                                        code: GameErrorCode::SessionInvalidated,
                                        message: "session expired".into(),
                                    }))
                                    .await;
                                break;
                            }
                        }
                    }

                    if (flags & FLAG_BUSINESS) == 0 {
                        continue;
                    }

                    let bincode_bytes = if (flags & FLAG_HAS_IDEMPOTENCY) != 0 {
                        match unwrap_idempotent_payload(inner_payload) {
                            Ok((k, raw)) => {
                                idem_key = Some(k);
                                raw
                            }
                            Err(_) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: GameErrorCode::BadRequest,
                                        message: "invalid business frame".into(),
                                    }))
                                    .await;
                                continue;
                            }
                        }
                    } else {
                        inner_payload
                    };

                    match decode_bincode_payload::<ClientMsg>(bincode_bytes) {
                        Ok(m) => m,
                        Err(_) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::ClientUpgradeRequired,
                                    message: "client upgrade required".into(),
                                }))
                                .await;
                            continue;
                        }
                    }
                } else {
                    let (hdr, decoded_msg) = match decode_frame::<ClientMsg>(&frame.payload) {
                        Ok(decoded) => decoded,
                        Err(e) => {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::BadRequest,
                                    message: format!("invalid binary frame: {e}"),
                                }))
                                .await;
                            continue;
                        }
                    };
                    if hdr.seq == 0 || hdr.seq <= last_v1_seq {
                        state.shield.v2_replay_rejects.fetch_add(1, Ordering::Relaxed);
                        let _ = out_tx
                            .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                                code: GameErrorCode::SessionInvalidated,
                                message: "session expired".into(),
                            }))
                            .await;
                        break;
                    }
                    last_v1_seq = hdr.seq;
                    decoded_msg
                };

                // Once a client sends any valid binary frame (e.g. Ping keepalive on the login
                // or face-sculptor screen), extend the unauthenticated idle deadline to 120s so
                // slow-typing players are never evicted mid-registration while silent slowloris
                // sockets still time out after `unauth_first_frame_timeout`.
                if active_session_id.is_none() {
                    let idle_grace = state
                        .unauth_first_frame_timeout
                        .max(std::time::Duration::from_secs(120));
                    unauth_deadline = tokio::time::Instant::now() + idle_grace;
                }

                let client_kind = v2_state
                    .as_ref()
                    .map(|v| v.client_kind)
                    .unwrap_or(xian_shield_wire::ShieldClientKind::WebWasm);
                let mut acquired_idem: Option<(u64, shared_proto::IdempotencyKey)> = None;

                let is_reauth_msg = matches!(
                    msg,
                    ClientMsg::Register { .. }
                        | ClientMsg::Login { .. }
                        | ClientMsg::ResumeSession { .. }
                        | ClientMsg::LoginWithRememberToken { .. }
                );
                if let Some(sid) = active_session_id.filter(|_| !is_reauth_msg) {
                    state.sessions.touch_heartbeat(sid);
                    if let Some((acc_id, cid_opt)) = state.sessions.get_session_identity(sid) {
                        let now = now_unix_ms();
                        if let Some(k) = idem_key {
                            if let Err(code) = state.idempotency.begin(acc_id, k, now) {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code,
                                        message: "duplicate operation rejected".into(),
                                    }))
                                    .await;
                                continue;
                            }
                            acquired_idem = Some((acc_id, k));
                        }
                        let (in_battle, map_is_pvp) = cid_opt
                            .and_then(|cid| state.world.get_entity(cid))
                            .map(|(mid, ent)| {
                                let is_pvp = state.data.map(&mid).is_some_and(|m| m.is_pvp);
                                (ent.in_battle, is_pvp)
                            })
                            .unwrap_or((false, false));
                        match state.anticheat.check_pre_dispatch(
                            acc_id,
                            cid_opt,
                            source_ip_hash,
                            &msg,
                            in_battle,
                            map_is_pvp,
                            now,
                            state.shield.current_mode(),
                            client_kind,
                        ) {
                            PreDispatchVerdict::Allow => {}
                            PreDispatchVerdict::Reject(code) => {
                                if let (Some(cid), Some(super::anticheat_classify::ChallengeTierAnticheatTag::StartChallenge { kind, star, .. })) =
                                    (cid_opt, super::anticheat_classify::classify_challenge_tier_action(&msg))
                                {
                                    state.anticheat.record_blind_launch_anomaly_audit(&state.db, acc_id, cid, kind, star, now);
                                }
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code,
                                        message: "request rejected".into(),
                                    }))
                                    .await;
                                continue;
                            }
                            PreDispatchVerdict::Kick(code) => {
                                let _ = out_tx
                                    .send(OutboundCommand::KickAndClose(ServerMsg::Error {
                                        code,
                                        message: "session expired".into(),
                                    }))
                                    .await;
                                break;
                            }
                        }
                    }
                }

                dispatch_business_msg(msg, &state, &mut active_session_id, client_kind, &out_tx).await;
                if let Some((acc_id, k)) = acquired_idem {
                    state.idempotency.finish(acc_id, k, now_unix_ms());
                }
            }
            WsOpcode::Text | WsOpcode::Continuation => {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::BadRequest,
                        message: "binary websocket frames only".into(),
                    }))
                    .await;
            }
        }
    }

    if let Some(sid) = active_session_id {
        if state.sessions.detach_session_if_current(sid, &out_tx) {
            if let Some((_, Some(cid))) = state.sessions.get_session_identity(sid) {
                state.world.leave_world(cid);
                if let Some(mut_res) = state.parties.on_player_disconnect(&state.world, cid) {
                    handlers_party::broadcast_mutation(&state, mut_res, None).await;
                }
            }
        }
    }
    drop(ctrl_tx);
    drop(out_tx);
    let _ = writer_handle.await;
    Ok(())
}

fn encode_outbound_msg(
    writer_chain: &Arc<Mutex<Option<SessionKeyChain>>>,
    seq_v1: &mut u32,
    seq_v2: &mut u64,
    msg: &ServerMsg,
) -> Option<Vec<u8>> {
    let guard = writer_chain.lock().unwrap();
    if let Some(ref chain) = *guard {
        let payload = encode_bincode_payload(msg).ok()?;
        let bytes =
            seal_frame(chain, FrameDirection::ServerToClient, FLAG_BUSINESS, *seq_v2, &payload)
                .ok()?;
        *seq_v2 = seq_v2.saturating_add(1);
        Some(bytes)
    } else {
        let bytes = encode_frame(*seq_v1, msg).ok()?;
        *seq_v1 = seq_v1.wrapping_add(1);
        Some(bytes)
    }
}

async fn dispatch_business_msg(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: &mut Option<u64>,
    client_kind: xian_shield_wire::ShieldClientKind,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    match msg {
        ClientMsg::Ping { .. }
        | ClientMsg::Register { .. }
        | ClientMsg::Login { .. }
        | ClientMsg::ResumeSession { .. }
        | ClientMsg::IssueRememberToken { .. }
        | ClientMsg::LoginWithRememberToken { .. }
        | ClientMsg::RevokeRememberToken { .. }
        | ClientMsg::CreateChar { .. }
        | ClientMsg::CreateWanderer { .. }
        | ClientMsg::SelectSect { .. }
        | ClientMsg::UpdateAppearance { .. }
        | ClientMsg::AllocateTalents { .. } => {
            handlers_auth::handle(msg, state, active_session_id, out_tx).await;
        }
        ClientMsg::EnterMap { .. }
        | ClientMsg::MoveTo { .. }
        | ClientMsg::InitiatePvp { .. }
        | ClientMsg::SubmitTurnCommand { .. }
        | ClientMsg::SubmitTeamTurnCommands { .. }
        | ClientMsg::SetBattleCommandMark { .. }
        | ClientMsg::SetBattleDeputyCommander { .. } => {
            handlers_world_battle::handle(msg, state, *active_session_id, client_kind, out_tx).await;
        }
        ClientMsg::Guild(_) | ClientMsg::QueryGuildWar => {
            handlers_guild::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::SendChat { .. } => {
            handlers_chat::handle_send_chat(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::Party(_) => {
            handlers_party::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::Inventory(_) => {
            handlers_inventory::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::ChallengeTier(_) => {
            handlers_challenge_tier::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::Life(_) => {
            handlers_life::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::Guide(_) => {
            handlers_guide::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::NpcBond(_) => {
            handlers_npc_bond::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::MarketQuery { .. }
        | ClientMsg::MarketQueryFiltered { .. }
        | ClientMsg::MarketListItem { .. }
        | ClientMsg::MarketListStack { .. }
        | ClientMsg::MarketBuy { .. }
        | ClientMsg::MarketBuyQty { .. }
        | ClientMsg::MarketCancel { .. } => {
            handlers_market::handle(msg, state, *active_session_id, client_kind, out_tx).await;
        }
        ClientMsg::Activity(
            ActivityCommand::StartStarMansion { .. }
            | ActivityCommand::StartHexagramTrial { .. }
            | ActivityCommand::EnterTaixuLabyrinth
            | ActivityCommand::TaixuLabyrinthStep { .. }
            | ActivityCommand::EnterFivePeaks,
        ) => {
            handlers_activities_a::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::Activity(_) => {
            handlers_activities_b::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::SalvageBoundItem { .. }
        | ClientMsg::EquipItem { .. }
        | ClientMsg::UnequipItem { .. }
        | ClientMsg::CraftEquipment { .. }
        | ClientMsg::IdentifyEquipment { .. }
        | ClientMsg::SacrificeEquipmentForForge { .. }
        | ClientMsg::BurnEquipment { .. }
        | ClientMsg::RenewEquipmentBurn { .. }
        | ClientMsg::SocketGem { .. }
        | ClientMsg::ActivatePotential { .. }
        | ClientMsg::ApplySpiritAnchorJade { .. }
        | ClientMsg::EnlightenEquip { .. } => {
            handlers_equipment::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::EquipArtifact { .. }
        | ClientMsg::UnequipArtifact { .. }
        | ClientMsg::RechargeArtifact { .. }
        | ClientMsg::SynthGem { .. }
        | ClientMsg::SetPetLoadout { .. }
        | ClientMsg::WashPetAptitude { .. }
        | ClientMsg::FusePets { .. }
        | ClientMsg::UsePetUpgradePill { .. }
        | ClientMsg::LearnPetBook { .. }
        | ClientMsg::IgnitePetBurn { .. }
        | ClientMsg::ReleasePet { .. }
        | ClientMsg::SetAutoCombat { .. }
        | ClientMsg::SubscribeAgentEvents { .. } => {
            handlers_artifacts_pets::handle(msg, state, *active_session_id, out_tx).await;
        }
        ClientMsg::QueryPetRealmStatus { .. }
        | ClientMsg::EngagePetRealmSpawn { .. }
        | ClientMsg::UsePetLureIncense => {
            handlers_pet_realm::handle(msg, state, *active_session_id, client_kind, out_tx).await;
        }
    }
}
