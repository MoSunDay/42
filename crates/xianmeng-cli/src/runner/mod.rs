//! Async execution engine for `xianmeng-cli`, mapping every command cleanly to
//! live binary WebSocket RPCs against `game-server` and stable exit codes (`0 / 1 / 2 / 3`).

mod auth_market;
mod challenge;
mod daily_squad;
mod growth;
mod guide;
mod items;
mod life;
mod npc_bond;
mod party;
pub(crate) mod pet_realm;
mod pet_realm_ops;
mod pet_v2;
mod social_combat;
mod world_nav;

pub(crate) use items::collect_bound_salvage_targets;

use std::time::{Duration, Instant};

use game_data::GameData;

use shared_proto::{
    CharSnapshot, ClientMsg, GameErrorCode, ServerMsg,
};

use crate::cli::*;
use crate::output::{build_compact_state_summary, cli_json_schema, CliOutput};
use crate::transport::{CliWsClient, SavedSession};

const RPC_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct AuthedConn {
    pub(crate) ws: CliWsClient,
    pub(crate) token: String,
    pub(crate) char_snap: Option<CharSnapshot>,
}

pub(super) fn resolve_server_and_session(args: &CliArgs) -> Result<(String, Option<SavedSession>), String> {
    let saved = match &args.session_file {
        Some(p) if p.exists() => Some(SavedSession::load(p)?),
        _ => None,
    };
    let server = args
        .server
        .clone()
        .or_else(|| std::env::var("XIANMENG_SERVER").ok())
        .or_else(|| saved.as_ref().map(|s| s.server.clone()))
        .unwrap_or_else(|| "127.0.0.1:8080".into());
    Ok((server, saved))
}

#[allow(clippy::result_large_err)]
pub(crate) async fn connect_and_authenticate(args: &CliArgs, cmd_name: &str) -> Result<AuthedConn, CliOutput> {
    let (server, saved) =
        resolve_server_and_session(args).map_err(|e| CliOutput::network_err(cmd_name, e))?;
    let mut ws = CliWsClient::connect(&server)
        .await
        .map_err(|e| CliOutput::network_err(cmd_name, e))?;

    let token_opt = args
        .token
        .clone()
        .or_else(|| std::env::var("XIANMENG_TOKEN").ok())
        .or_else(|| saved.as_ref().map(|s| s.token.clone()));

    let username_opt = args
        .username
        .clone()
        .or_else(|| std::env::var("XIANMENG_USER").ok());
    let password_opt = args
        .password
        .clone()
        .or_else(|| std::env::var("XIANMENG_PASS").ok());

    let login_msg = if let (Some(u), Some(p)) = (username_opt, password_opt) {
        ClientMsg::Login {
            username: u,
            password: p,
        }
    } else if let Some(tok) = token_opt {
        ClientMsg::ResumeSession { token: tok }
    } else {
        return Err(CliOutput::network_err(
            cmd_name,
            "missing auth credentials: provide --token, --session-file, or --username + --password",
        ));
    };

    ws.send_msg(&login_msg)
        .await
        .map_err(|e| CliOutput::network_err(cmd_name, e))?;

    let (session_token, has_char) = loop {
        match ws.recv_msg_timeout(RPC_TIMEOUT).await {
            Ok(Some(ServerMsg::LoginOk {
                session_token: tok,
                has_char: hc,
            })) => break (tok, hc),
            Ok(Some(ServerMsg::Error { code, message })) => {
                return Err(CliOutput::business_err(cmd_name, Some(code), message));
            }
            Ok(Some(_)) => continue,
            Ok(None) => return Err(CliOutput::network_err(cmd_name, "timeout waiting for LoginOk")),
            Err(e) => return Err(CliOutput::network_err(cmd_name, e)),
        }
    };

    let mut char_snap = None;
    if has_char {
        loop {
            match ws.recv_msg_timeout(RPC_TIMEOUT).await {
                Ok(Some(ServerMsg::CharSnapshot(snap))) => {
                    char_snap = Some(*snap);
                    break;
                }
                Ok(Some(ServerMsg::Error { code, message })) => {
                    return Err(CliOutput::business_err(cmd_name, Some(code), message));
                }
                Ok(Some(_)) => continue,
                Ok(None) => {
                    return Err(CliOutput::network_err(
                        cmd_name,
                        "timeout waiting for CharSnapshot after login",
                    ))
                }
                Err(e) => return Err(CliOutput::network_err(cmd_name, e)),
            }
        }
    }

    if let Some(sf) = &args.session_file {
        let _ = SavedSession {
            server,
            token: session_token.clone(),
            username: args
                .username
                .clone()
                .or_else(|| saved.as_ref().and_then(|s| s.username.clone())),
            char_id: char_snap.as_ref().map(|c| c.char_id),
        }
        .save(sf);
    }

    Ok(AuthedConn {
        ws,
        token: session_token,
        char_snap,
    })
}

#[allow(clippy::result_large_err)]
pub(super) async fn recv_matching<F>(
    ws: &mut CliWsClient,
    cmd_name: &str,
    mut matcher: F,
) -> Result<ServerMsg, CliOutput>
where
    F: FnMut(&ServerMsg) -> bool,
{
    let deadline = Instant::now() + RPC_TIMEOUT;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(CliOutput::network_err(
                cmd_name,
                "timed out waiting for server response",
            ));
        }
        match ws.recv_msg_timeout(rem).await {
            Ok(Some(ServerMsg::Error { code, message })) => {
                return Err(CliOutput::business_err(cmd_name, Some(code), message));
            }
            Ok(Some(msg)) => {
                if matcher(&msg) {
                    return Ok(msg);
                }
            }
            Ok(None) => {
                return Err(CliOutput::network_err(
                    cmd_name,
                    "timed out waiting for server response",
                ));
            }
            Err(e) => return Err(CliOutput::network_err(cmd_name, e)),
        }
    }
}

/// Primary programmatic entrypoint for `xianmeng-cli`.
/// Primary programmatic entrypoint for `xianmeng-cli`.
pub async fn execute_cli(args: CliArgs) -> CliOutput {
    let data = match GameData::load_embedded() {
        Ok(d) => d,
        Err(e) => return CliOutput::network_err("init", format!("failed to load game data: {e}")),
    };

    match &args.command {
        CliCommand::Schema => CliOutput::ok("schema", cli_json_schema()),
        CliCommand::Auth { action } => auth_market::handle_auth(&args, action).await,
        CliCommand::State {
            action: StateAction::Summary,
        } => {
            let cmd = "state.summary";
            let mut conn = match connect_and_authenticate(&args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            let Some(snap) = conn.char_snap.take() else {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::CharacterNotFound),
                    "no character created yet for this account",
                );
            };
            let party_compact = party::query_party_compact(&mut conn.ws, snap.char_id).await;
            conn.ws.close().await;
            let mut summary = build_compact_state_summary(&snap, &data);
            if let Some(p) = party_compact {
                summary["party"] = p;
            }
            CliOutput::ok(cmd, summary)
        }
        CliCommand::Status { .. } => items::handle_status(&args, &data).await,
        CliCommand::Item { action } => items::handle_item(&args, &data, action).await,
        CliCommand::Life { action } => life::handle_life(&args, action).await,
        CliCommand::Challenge { action } => challenge::handle_challenge(&args, &data, action).await,
        CliCommand::PetRealm { action } => pet_realm::handle_pet_realm(&args, &data, action).await,
        CliCommand::Battle { action } => pet_realm_ops::handle_battle(&args, action).await,
        CliCommand::Inventory { .. } | CliCommand::Map { .. } | CliCommand::Move { .. } => {
            world_nav::handle_world_nav(&args, &data).await
        }
        CliCommand::Market { action } => auth_market::handle_market(&args, action).await,
        CliCommand::Equip { .. }
        | CliCommand::Gem { .. }
        | CliCommand::Jade { .. }
        | CliCommand::Enlighten { .. }
        | CliCommand::Salvage { .. }
        | CliCommand::ForgeSacrifice { .. }
        | CliCommand::Artifact { .. }
        | CliCommand::Pet { .. }
        | CliCommand::Medicine { .. } => growth::handle_growth(&args, &data).await,
        CliCommand::Guild { action } => social_combat::handle_guild(&args, action).await,
        CliCommand::Chat { action } => daily_squad::handle_chat(&args, action).await,
        CliCommand::Daily { action } => daily_squad::handle_daily(&args, &data, action).await,
        CliCommand::Party { action } => party::handle_party(&args, action).await,
        CliCommand::Guide { action } => guide::handle_guide(&args, &data, action).await,
        CliCommand::Npc { action } => npc_bond::handle_npc_bond(&args, action).await,
        CliCommand::War { .. }
        | CliCommand::Pvp { .. }
        | CliCommand::AutoCombat { .. }
        | CliCommand::Events { .. } => social_combat::handle_combat_and_events(&args).await,
        CliCommand::Auto { action } => crate::playbook::execute_auto_playbook(&args, &data, action).await,
        CliCommand::Agent { action } => social_combat::handle_agent(&args, action).await,
    }
}

pub(super) async fn run_char_mutation(
    args: &CliArgs,
    data: &GameData,
    cmd: &str,
    msg: ClientMsg,
) -> CliOutput {
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&msg).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::CharSnapshot(_))).await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::CharSnapshot(snap) => {
            CliOutput::ok(cmd, build_compact_state_summary(&snap, data))
        }
        _ => unreachable!(),
    }
}

