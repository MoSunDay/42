//! Guild, Guild War, Wild PVP, Auto-Combat, Blocking Event Waiter & Strategic Agent CLI handlers.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use shared_proto::{ClientMsg, GameErrorCode, GuildCommand, ServerMsg};

use crate::cli::*;
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching};

pub(super) async fn handle_combat_and_events(args: &CliArgs) -> CliOutput {
    match &args.command {
        CliCommand::War {
            action: WarAction::Status,
        } => {
            let cmd = "war.status";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn.ws.send_msg(&ClientMsg::QueryGuildWar).await {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::GuildWarStatus { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::GuildWarStatus {
                    war_epoch,
                    stage,
                    maps,
                } => CliOutput::ok(
                    cmd,
                    json!({
                        "war_epoch": war_epoch,
                        "stage": format!("{stage:?}"),
                        "maps": maps
                    }),
                ),
                _ => unreachable!(),
            }
        }

        CliCommand::Pvp {
            action: PvpAction::Challenge { target_char_id },
        } => {
            let cmd = "pvp.challenge";
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            // Ensure caller is entered in its current map before initiating PVP
            if let Some(cur_map) = conn.char_snap.as_ref().map(|c| c.map_id.clone()) {
                let _ = conn.ws.send_msg(&ClientMsg::EnterMap { map_id: cur_map }).await;
                let _ = recv_matching(&mut conn.ws, cmd, |m| {
                    matches!(m, ServerMsg::MapEntered { .. })
                })
                .await;
            }
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::InitiatePvp {
                    target_char_id: *target_char_id,
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::BattleStart(_))
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::BattleStart(b) => CliOutput::ok(
                    cmd,
                    json!({
                        "battle_id": b.battle_id,
                        "turn": b.turn,
                        "context": b.context,
                        "unit_count": b.units.len()
                    }),
                ),
                _ => unreachable!(),
            }
        }

        CliCommand::AutoCombat {
            action: AutoCombatAction::Set { preset },
        } => {
            let cmd = "auto-combat.set";
            let p = match parse_auto_combat_preset(preset) {
                Ok(v) => v,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::SetAutoCombat { preset: p })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }
            let msg = match recv_matching(&mut conn.ws, cmd, |m| {
                matches!(m, ServerMsg::ActivityFeedback { .. })
            })
            .await
            {
                Ok(v) => v,
                Err(o) => return o,
            };
            conn.ws.close().await;
            match msg {
                ServerMsg::ActivityFeedback { summary, .. } => {
                    CliOutput::ok(cmd, json!({ "preset": format!("{p:?}"), "summary": summary }))
                }
                _ => unreachable!(),
            }
        }

        CliCommand::Events {
            action: EventsAction::Wait { on, timeout, map },
        } => {
            let cmd = "events.wait";
            let kinds = match parse_event_kinds_csv(on) {
                Ok(k) => k,
                Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
            };
            let mut conn = match connect_and_authenticate(args, cmd).await {
                Ok(c) => c,
                Err(o) => return o,
            };
            if let Some(m) = map {
                if let Err(e) = conn.ws.send_msg(&ClientMsg::EnterMap { map_id: m.clone() }).await {
                    return CliOutput::network_err(cmd, e);
                }
                let _ = recv_matching(&mut conn.ws, cmd, |msg| {
                    matches!(msg, ServerMsg::MapEntered { .. })
                })
                .await;
            }
            if let Err(e) = conn
                .ws
                .send_msg(&ClientMsg::SubscribeAgentEvents {
                    kinds: kinds.clone(),
                })
                .await
            {
                return CliOutput::network_err(cmd, e);
            }

            let deadline = Instant::now() + Duration::from_secs(*timeout);
            loop {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    conn.ws.close().await;
                    return CliOutput::ok(
                        cmd,
                        json!({
                            "timed_out": true,
                            "event": Value::Null
                        }),
                    );
                }
                match conn.ws.recv_msg_timeout(rem).await {
                    Ok(Some(ServerMsg::AgentAlert {
                        kind,
                        summary,
                        detail_json,
                    })) => {
                        if kinds.contains(&kind) {
                            let detail: Value = serde_json::from_str(&detail_json)
                                .unwrap_or(Value::String(detail_json));
                            conn.ws.close().await;
                            return CliOutput::interrupt(
                                cmd,
                                json!({
                                    "timed_out": false,
                                    "event": {
                                        "kind": format!("{kind:?}"),
                                        "summary": summary,
                                        "detail": detail
                                    }
                                }),
                            );
                        }
                    }
                    Ok(Some(ServerMsg::Error { code, message })) => {
                        conn.ws.close().await;
                        return CliOutput::business_err(cmd, Some(code), message);
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => {
                        conn.ws.close().await;
                        return CliOutput::ok(
                            cmd,
                            json!({
                                "timed_out": true,
                                "event": Value::Null
                            }),
                        );
                    }
                    Err(e) => {
                        return CliOutput::network_err(cmd, e);
                    }
                }
            }
        }

        _ => unreachable!(),
    }
}

pub(super) async fn handle_guild(args: &CliArgs, action: &GuildAction) -> CliOutput {
    let (cmd, gcmd) = match action {
        GuildAction::Status => ("guild.status", GuildCommand::Query),
        GuildAction::Create { name } => ("guild.create", GuildCommand::Create { name: name.clone() }),
        GuildAction::Join { guild_id } => ("guild.join", GuildCommand::Apply { guild_id: *guild_id }),
        GuildAction::Approve { char_id } => {
            ("guild.approve", GuildCommand::Approve { char_id: *char_id })
        }
        GuildAction::Kick { char_id } => ("guild.kick", GuildCommand::Kick { char_id: *char_id }),
        GuildAction::SetRank { char_id, rank } => match parse_guild_rank(rank) {
            Ok(r) => (
                "guild.set-rank",
                GuildCommand::SetRank {
                    char_id: *char_id,
                    rank: r,
                },
            ),
            Err(e) => return CliOutput::business_err("guild.set-rank", Some(GameErrorCode::BadRequest), e),
        },
        GuildAction::SetNotice { notice } => (
            "guild.set-notice",
            GuildCommand::SetNotice {
                notice: notice.clone(),
            },
        ),
        GuildAction::Leave => ("guild.leave", GuildCommand::Leave),
        GuildAction::Chat { message } => (
            "guild.chat",
            GuildCommand::Chat {
                message: message.clone(),
            },
        ),
        GuildAction::WarSignup { map } => (
            "guild.war-signup",
            GuildCommand::SignupWar {
                target_map_id: map.clone(),
            },
        ),
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::Guild(gcmd)).await {
        return CliOutput::network_err(cmd, e);
    }

    let msg = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::GuildSnapshot(_)
                | ServerMsg::ActivityFeedback { .. }
                | ServerMsg::GuildChatBroadcast { .. }
                | ServerMsg::GuildWarStatus { .. }
                | ServerMsg::CharSnapshot(_)
        )
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;

    match msg {
        ServerMsg::GuildSnapshot(view) => CliOutput::ok(cmd, json!(view)),
        ServerMsg::ActivityFeedback { summary, .. } => CliOutput::ok(cmd, json!({ "summary": summary })),
        ServerMsg::GuildChatBroadcast {
            sender_char_id,
            sender_name,
            message,
        } => CliOutput::ok(
            cmd,
            json!({
                "sender_char_id": sender_char_id,
                "sender_name": sender_name,
                "message": message
            }),
        ),
        ServerMsg::GuildWarStatus {
            war_epoch,
            stage,
            maps,
        } => CliOutput::ok(
            cmd,
            json!({
                "war_epoch": war_epoch,
                "stage": format!("{stage:?}"),
                "maps": maps
            }),
        ),
        ServerMsg::CharSnapshot(snap) => CliOutput::ok(cmd, json!({ "char_id": snap.char_id, "guild_id": snap.guild_id })),
        _ => unreachable!(),
    }
}


pub(super) async fn handle_agent(args: &CliArgs, action: &AgentAction) -> CliOutput {
    match action {
        AgentAction::Personas => {
            let personas = crate::agent_loop::load_personas();
            CliOutput::ok("agent.personas", json!({ "count": personas.len(), "personas": personas }))
        }
        AgentAction::Skill => CliOutput::ok(
            "agent.skill",
            json!({
                "path": "skills/xianmeng-player/SKILL.md",
                "bytes": crate::agent_loop::XIANMENG_SKILL_MD.len(),
                "personas_count": crate::agent_loop::load_personas().len()
            }),
        ),
        AgentAction::Run {
            persona,
            sim_hours,
            max_llm_per_hour,
            cycles,
            opencoder_server,
            enable_events_wait,
        } => {
            let cmd = "agent.run";
            let Some(p) = crate::agent_loop::find_persona(persona) else {
                return CliOutput::business_err(
                    cmd,
                    Some(GameErrorCode::BadRequest),
                    format!("unknown persona '{persona}'"),
                );
            };
            let Some(session_file) = args.session_file.clone() else {
                return CliOutput::network_err(
                    cmd,
                    "agent run requires --session-file pointing to an authenticated session",
                );
            };
            let cfg = crate::agent_loop::AgentLoopConfig {
                session_file,
                persona: p,
                sim_hours: *sim_hours,
                max_llm_calls_per_hour: *max_llm_per_hour,
                cycles: *cycles,
                enable_events_wait: *enable_events_wait,
            };
            let res = if let Some(url) = opencoder_server {
                let backend = crate::agent_loop::OpenCoderCliBackend {
                    command_bin: "opencoder-cli".into(),
                    server_url: url.clone(),
                    skill_path: std::path::PathBuf::from("skills/xianmeng-player/SKILL.md"),
                };
                Box::pin(crate::agent_loop::run_strategic_agent_loop(&cfg, &backend)).await
            } else {
                let backend = crate::agent_loop::PersonaStrategicReasoner::default();
                Box::pin(crate::agent_loop::run_strategic_agent_loop(&cfg, &backend)).await
            };
            match res {
                Ok(summary) => CliOutput::ok(cmd, json!(summary)),
                Err(e) => CliOutput::network_err(cmd, e),
            }
        }
    }
}
