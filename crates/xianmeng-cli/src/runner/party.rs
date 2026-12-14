//! 5-Member Party, Leader Trail Follow & Free `5×3` Formation CLI command handlers.

use std::time::Duration;

use game_data::FormationPos;
use serde_json::{json, Value};
use shared_proto::{ClientMsg, GameErrorCode, PartyCommand, PartySnapshot, ServerMsg};

use crate::cli::{parse_party_effect, parse_party_goal, CliArgs, PartyAction};
use crate::output::CliOutput;
use crate::transport::CliWsClient;

use super::{connect_and_authenticate, recv_matching};

/// Ultra-compact party summary injected into `state summary` (`< 25` tokens when in a party).
pub(super) async fn query_party_compact(ws: &mut CliWsClient, self_char_id: u64) -> Option<Value> {
    if ws.send_msg(&ClientMsg::Party(PartyCommand::Query)).await.is_err() {
        return None;
    }
    match ws.recv_msg_timeout(Duration::from_millis(800)).await {
        Ok(Some(ServerMsg::PartySnapshot(Some(p)))) => {
            let self_m = p.members.iter().find(|m| m.char_id == self_char_id);
            Some(json!({
                "id": p.party_id,
                "ldr": p.leader_char_id == self_char_id,
                "n": p.members.len(),
                "st": self_m.map(|m| m.status),
                "eff": self_m.map(|m| m.effect.as_str()),
                "pos": self_m.map(|m| [m.formation_pos.col, m.formation_pos.row]),
            }))
        }
        _ => None,
    }
}

fn format_party_snapshot(opt: Option<PartySnapshot>) -> Value {
    match opt {
        None => json!({ "in_party": false, "party": Value::Null }),
        Some(p) => json!({
            "in_party": true,
            "party_id": p.party_id,
            "leader_char_id": p.leader_char_id,
            "goal_tag": p.goal_tag,
            "auto_approve": p.auto_approve,
            "in_battle": p.in_battle,
            "member_count": p.members.len(),
            "members": p.members,
            "pending_applications": p.pending_applications,
        }),
    }
}

pub(super) async fn handle_party(args: &CliArgs, action: &PartyAction) -> CliOutput {
    if let PartyAction::Recruit {
        activities,
        need_classes,
        min_members,
        message,
    } = action
    {
        return super::daily_squad::handle_party_recruit(
            args,
            activities,
            need_classes,
            *min_members,
            message,
        )
        .await;
    }
    if let PartyAction::Search { activity, goal } = action {
        return super::daily_squad::handle_party_search(
            args,
            activity.as_deref(),
            goal.as_deref(),
        )
        .await;
    }

    let (cmd_name, wire_cmd, expect_list, expect_notice_only) = match action {
        PartyAction::Status => ("party.status", PartyCommand::Query, false, false),
        PartyAction::List => ("party.list", PartyCommand::ListNearby, true, false),
        PartyAction::Create { goal, auto_approve } => {
            let goal_tag = match parse_party_goal(goal) {
                Ok(g) => g,
                Err(e) => return CliOutput::business_err("party.create", Some(GameErrorCode::BadRequest), e),
            };
            (
                "party.create",
                PartyCommand::Create {
                    goal_tag,
                    auto_approve: *auto_approve,
                },
                false,
                false,
            )
        }
        PartyAction::Invite { char_id } => (
            "party.invite",
            PartyCommand::Invite {
                target_char_id: *char_id,
            },
            false,
            true,
        ),
        PartyAction::Accept { party_id } => (
            "party.accept",
            PartyCommand::RespondInvite {
                party_id: *party_id,
                accept: true,
            },
            false,
            false,
        ),
        PartyAction::Decline { party_id } => (
            "party.decline",
            PartyCommand::RespondInvite {
                party_id: *party_id,
                accept: false,
            },
            false,
            true,
        ),
        PartyAction::Apply { party_id } => (
            "party.apply",
            PartyCommand::Apply {
                party_id: *party_id,
            },
            false,
            true,
        ),
        PartyAction::Approve { char_id, reject } => (
            "party.approve",
            PartyCommand::ApproveApplication {
                char_id: *char_id,
                accept: !*reject,
            },
            false,
            false,
        ),
        PartyAction::Leave => ("party.leave", PartyCommand::Leave, false, false),
        PartyAction::Kick { char_id } => (
            "party.kick",
            PartyCommand::Kick { char_id: *char_id },
            false,
            false,
        ),
        PartyAction::Transfer { char_id } => (
            "party.transfer",
            PartyCommand::TransferLeader {
                target_char_id: *char_id,
            },
            false,
            false,
        ),
        PartyAction::Disband => ("party.disband", PartyCommand::Disband, false, false),
        PartyAction::Away => ("party.away", PartyCommand::SetAway, false, false),
        PartyAction::Return => ("party.return", PartyCommand::ReturnToParty, false, false),
        PartyAction::SetPos { char_id, col, row } => (
            "party.set-pos",
            PartyCommand::SetMemberPosition {
                member_char_id: *char_id,
                pos: FormationPos::new(*col, *row),
            },
            false,
            false,
        ),
        PartyAction::SetEffect { char_id, effect } => {
            let eff = match parse_party_effect(effect) {
                Ok(e) => e,
                Err(e) => return CliOutput::business_err("party.set-effect", Some(GameErrorCode::BadRequest), e),
            };
            (
                "party.set-effect",
                PartyCommand::SetMemberEffect {
                    member_char_id: *char_id,
                    effect: eff,
                },
                false,
                false,
            )
        }
        PartyAction::ApplyAllEffect { effect } => {
            let eff = match parse_party_effect(effect) {
                Ok(e) => e,
                Err(e) => {
                    return CliOutput::business_err(
                        "party.apply-all-effect",
                        Some(GameErrorCode::BadRequest),
                        e,
                    )
                }
            };
            (
                "party.apply-all-effect",
                PartyCommand::ApplyEffectToAll { effect: eff },
                false,
                false,
            )
        }
        PartyAction::ApplyPreset { preset } => (
            "party.apply-preset",
            PartyCommand::ApplyFormationPreset {
                preset_id: preset.clone(),
            },
            false,
            false,
        ),
        PartyAction::Recruit { .. } | PartyAction::Search { .. } => unreachable!(),
    };

    let mut conn = match connect_and_authenticate(args, cmd_name).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if matches!(
        action,
        PartyAction::Create { .. }
            | PartyAction::List
            | PartyAction::Apply { .. }
            | PartyAction::Accept { .. }
    ) {
        if let Some(map_id) = conn.char_snap.as_ref().map(|c| c.map_id.clone()) {
            let _ = conn.ws.send_msg(&ClientMsg::EnterMap { map_id }).await;
            let _ = recv_matching(&mut conn.ws, cmd_name, |m| {
                matches!(m, ServerMsg::MapEntered { .. })
            })
            .await;
        }
    }
    if let Err(e) = conn.ws.send_msg(&ClientMsg::Party(wire_cmd)).await {
        return CliOutput::network_err(cmd_name, e);
    }

    let resp = if expect_list {
        recv_matching(&mut conn.ws, cmd_name, |m| {
            matches!(m, ServerMsg::PartyList { .. })
        })
        .await
    } else if expect_notice_only {
        recv_matching(&mut conn.ws, cmd_name, |m| {
            matches!(
                m,
                ServerMsg::PartyEventNotice { .. } | ServerMsg::PartySnapshot(_)
            )
        })
        .await
    } else {
        recv_matching(&mut conn.ws, cmd_name, |m| {
            matches!(m, ServerMsg::PartySnapshot(_))
        })
        .await
    };

    conn.ws.close().await;

    match resp {
        Ok(ServerMsg::PartySnapshot(opt)) => CliOutput::ok(cmd_name, format_party_snapshot(opt)),
        Ok(ServerMsg::PartyList { parties }) => CliOutput::ok(
            cmd_name,
            json!({ "count": parties.len(), "parties": parties }),
        ),
        Ok(ServerMsg::PartyEventNotice { message }) => {
            CliOutput::ok(cmd_name, json!({ "notice": message }))
        }
        Ok(_) => CliOutput::network_err(cmd_name, "unexpected server response for party command"),
        Err(err_out) => err_out,
    }
}
