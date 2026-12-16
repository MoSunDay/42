//! Live WebSocket execution handlers for `xianmeng-cli npc ...` (`NpcBondClientMsg`).

use serde_json::json;
use shared_proto::{ClientMsg, NpcBondClientMsg, NpcBondServerMsg, ServerMsg};

use crate::cli::CliArgs;
use crate::cli_npc_bond::NpcAction;
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching};

pub(super) async fn handle_npc_bond(args: &CliArgs, action: &NpcAction) -> CliOutput {
    match action {
        NpcAction::Roster => {
            send_npc_rpc(
                args,
                "npc.roster",
                NpcBondClientMsg::QueryRoster,
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::RosterSync { .. })),
            )
            .await
        }
        NpcAction::Inspect { npc_id } => {
            send_npc_rpc(
                args,
                "npc.inspect",
                NpcBondClientMsg::InspectNpc {
                    npc_id: npc_id.clone(),
                },
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::NpcDetail(_))),
            )
            .await
        }
        NpcAction::Talk { npc_id } => {
            send_npc_rpc(
                args,
                "npc.talk",
                NpcBondClientMsg::TalkNpc {
                    npc_id: npc_id.clone(),
                },
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::TalkOutcome { .. })),
            )
            .await
        }
        NpcAction::Respond { event_id, choice } => {
            send_npc_rpc(
                args,
                "npc.respond",
                NpcBondClientMsg::RespondDialogueEvent {
                    event_id: *event_id,
                    choice_idx: *choice,
                },
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::EventResolved { .. })),
            )
            .await
        }
        NpcAction::Gift { npc_id } => {
            send_npc_rpc(
                args,
                "npc.gift",
                NpcBondClientMsg::GiftNpc {
                    npc_id: npc_id.clone(),
                },
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::EventResolved { .. })),
            )
            .await
        }
        NpcAction::Invite { npc_id } => {
            send_npc_rpc(
                args,
                "npc.invite",
                NpcBondClientMsg::InviteNpcToParty {
                    npc_id: npc_id.clone(),
                },
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::InviteOutcome { .. })),
            )
            .await
        }
        NpcAction::Dismiss { npc_id } => {
            send_npc_rpc(
                args,
                "npc.dismiss",
                NpcBondClientMsg::DismissNpcFromParty {
                    npc_id: npc_id.clone(),
                },
                |m| matches!(m, ServerMsg::NpcBond(NpcBondServerMsg::RosterSync { .. })),
            )
            .await
        }
    }
}

async fn send_npc_rpc<F>(
    args: &CliArgs,
    cmd_name: &str,
    msg: NpcBondClientMsg,
    matcher: F,
) -> CliOutput
where
    F: FnMut(&ServerMsg) -> bool,
{
    let mut conn = match connect_and_authenticate(args, cmd_name).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::NpcBond(msg)).await {
        return CliOutput::network_err(cmd_name, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd_name, matcher).await {
        Ok(m) => m,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::NpcBond(ev) => CliOutput::ok(cmd_name, json!(ev)),
        other => CliOutput::ok(cmd_name, json!(other)),
    }
}
