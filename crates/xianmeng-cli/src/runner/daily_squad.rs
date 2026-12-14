//! Async RPC handlers for multi-channel chat (`chat send`), daily quota readiness
//! (`daily status`), structured World recruitment (`party recruit`), and global squad
//! directory lookup (`party search`).

use game_data::GameData;
use serde_json::{json, Value};
use shared_proto::{
    CharSnapshot, ClientMsg, GameErrorCode, PartyCommand, ServerMsg,
};

use crate::cli_daily_squad::{
    parse_chat_channel, parse_class_csv, parse_csv_strings, parse_party_goal, ChatAction,
    DailyAction,
};
use crate::cli::CliArgs;
use crate::output::CliOutput;

use super::{connect_and_authenticate, party, recv_matching};

/// Pure projection joining `CharSnapshot.daily_quotas` with authoritative `activities.toml`
/// rules to produce a compact, deterministic daily readiness report.
pub(crate) fn build_daily_status_payload(
    snap: &CharSnapshot,
    data: &GameData,
    party_compact: Option<Value>,
) -> Value {
    let mut activities = Vec::with_capacity(data.activities.activities.len());
    let mut remaining_total_charges: u32 = 0;
    let mut party_required_pending: Vec<String> = Vec::new();
    let mut solo_ready_pending: Vec<String> = Vec::new();

    for spec in &data.activities.activities {
        let quota = snap
            .daily_quotas
            .iter()
            .find(|q| q.activity_id == spec.id);
        let used_today = quota.map_or(0, |q| q.used_today);
        let daily_limit = quota.map_or(spec.daily_limit, |q| q.daily_limit);
        let banked_charges = quota.map_or(daily_limit, |q| q.banked_charges);
        let remaining = banked_charges;
        let requires_party = spec.min_party_size > 1;
        let completed = remaining == 0;

        remaining_total_charges = remaining_total_charges.saturating_add(u32::from(remaining));
        if !completed {
            if requires_party {
                party_required_pending.push(spec.id.clone());
            } else {
                solo_ready_pending.push(spec.id.clone());
            }
        }

        activities.push(json!({
            "id": spec.id,
            "name": spec.name,
            "used_today": used_today,
            "daily_limit": daily_limit,
            "banked_charges": banked_charges,
            "remaining": remaining,
            "min_party_size": spec.min_party_size,
            "max_party_size": spec.max_party_size,
            "requires_party": requires_party,
            "pvp_maps_only": spec.pvp_maps_only,
            "allowed_maps": spec.allowed_maps,
            "completed": completed,
        }));
    }

    json!({
        "char_id": snap.char_id,
        "name": snap.name,
        "class_id": snap.class_id,
        "map_id": snap.map_id,
        "remaining_total_charges": remaining_total_charges,
        "all_completed": remaining_total_charges == 0,
        "party_required_pending": party_required_pending,
        "solo_ready_pending": solo_ready_pending,
        "party": party_compact,
        "activities": activities,
    })
}

pub(super) async fn handle_chat(args: &CliArgs, action: &ChatAction) -> CliOutput {
    let ChatAction::Send { channel, message } = action;
    let cmd = "chat.send";
    let parsed_channel = match parse_chat_channel(channel) {
        Ok(c) => c,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let Some(snap) = conn.char_snap.as_ref() else {
        conn.ws.close().await;
        return CliOutput::business_err(
            cmd,
            Some(GameErrorCode::CharacterNotFound),
            "no character created yet for this account",
        );
    };
    let my_cid = snap.char_id;
    let map_id = snap.map_id.clone();

    let _ = conn.ws.send_msg(&ClientMsg::EnterMap { map_id }).await;
    let _ = recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::MapEntered { .. })).await;

    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::SendChat {
            channel: parsed_channel,
            message: message.clone(),
        })
        .await
    {
        conn.ws.close().await;
        return CliOutput::network_err(cmd, e);
    }

    let resp = recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::ChatBroadcast {
                channel: ch,
                sender_char_id,
                ..
            } if *ch == parsed_channel && *sender_char_id == my_cid
        )
    })
    .await;
    conn.ws.close().await;

    match resp {
        Ok(ServerMsg::ChatBroadcast {
            channel,
            sender_char_id,
            sender_name,
            sender_class,
            message,
            sent_at_ms,
            recruit_card,
        }) => CliOutput::ok(
            cmd,
            json!({
                "channel": channel,
                "sender_char_id": sender_char_id,
                "sender_name": sender_name,
                "sender_class": sender_class,
                "message": message,
                "sent_at_ms": sent_at_ms,
                "recruit_card": recruit_card,
            }),
        ),
        Ok(_) => CliOutput::network_err(cmd, "unexpected server response for chat.send"),
        Err(err_out) => err_out,
    }
}

pub(super) async fn handle_daily(
    args: &CliArgs,
    data: &GameData,
    action: &DailyAction,
) -> CliOutput {
    let DailyAction::Status = action;
    let cmd = "daily.status";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let Some(snap) = conn.char_snap.take() else {
        conn.ws.close().await;
        return CliOutput::business_err(
            cmd,
            Some(GameErrorCode::CharacterNotFound),
            "no character created yet for this account",
        );
    };
    let party_compact = party::query_party_compact(&mut conn.ws, snap.char_id).await;
    conn.ws.close().await;

    CliOutput::ok(cmd, build_daily_status_payload(&snap, data, party_compact))
}

pub(super) async fn handle_party_recruit(
    args: &CliArgs,
    activities: &str,
    need_classes: &str,
    min_members: u8,
    message: &str,
) -> CliOutput {
    let cmd = "party.recruit";
    let activity_ids = parse_csv_strings(activities);
    if activity_ids.is_empty() {
        return CliOutput::business_err(
            cmd,
            Some(GameErrorCode::BadRequest),
            "at least one activity ID must be provided via --activities",
        );
    }
    let needed_classes = match parse_class_csv(need_classes) {
        Ok(c) => c,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let Some(snap) = conn.char_snap.as_ref() else {
        conn.ws.close().await;
        return CliOutput::business_err(
            cmd,
            Some(GameErrorCode::CharacterNotFound),
            "no character created yet for this account",
        );
    };
    let my_cid = snap.char_id;
    let map_id = snap.map_id.clone();

    let _ = conn.ws.send_msg(&ClientMsg::EnterMap { map_id }).await;
    let _ = recv_matching(&mut conn.ws, cmd, |m| matches!(m, ServerMsg::MapEntered { .. })).await;

    let wire = ClientMsg::Party(PartyCommand::PostWorldRecruit {
        activity_ids,
        needed_classes,
        min_members,
        message: message.to_string(),
    });
    if let Err(e) = conn.ws.send_msg(&wire).await {
        conn.ws.close().await;
        return CliOutput::network_err(cmd, e);
    }

    let resp = recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::ChatBroadcast {
                sender_char_id,
                recruit_card: Some(_),
                ..
            } if *sender_char_id == my_cid
        )
    })
    .await;
    conn.ws.close().await;

    match resp {
        Ok(ServerMsg::ChatBroadcast {
            channel,
            sender_char_id,
            sender_name,
            message,
            sent_at_ms,
            recruit_card,
            ..
        }) => CliOutput::ok(
            cmd,
            json!({
                "channel": channel,
                "sender_char_id": sender_char_id,
                "sender_name": sender_name,
                "message": message,
                "sent_at_ms": sent_at_ms,
                "recruit_card": recruit_card,
            }),
        ),
        Ok(_) => CliOutput::network_err(cmd, "unexpected server response for party.recruit"),
        Err(err_out) => err_out,
    }
}

pub(super) async fn handle_party_search(
    args: &CliArgs,
    activity: Option<&str>,
    goal: Option<&str>,
) -> CliOutput {
    let cmd = "party.search";
    let goal_tag = match goal {
        Some(g) => match parse_party_goal(g) {
            Ok(parsed) => Some(parsed),
            Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
        },
        None => None,
    };

    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let wire = ClientMsg::Party(PartyCommand::ListGlobalRecruits {
        activity_id: activity.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        goal_tag,
    });
    if let Err(e) = conn.ws.send_msg(&wire).await {
        conn.ws.close().await;
        return CliOutput::network_err(cmd, e);
    }

    let resp = recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::GlobalRecruitList { .. })
    })
    .await;
    conn.ws.close().await;

    match resp {
        Ok(ServerMsg::GlobalRecruitList { recruits }) => CliOutput::ok(
            cmd,
            json!({
                "count": recruits.len(),
                "recruits": recruits,
            }),
        ),
        Ok(_) => CliOutput::network_err(cmd, "unexpected server response for party.search"),
        Err(err_out) => err_out,
    }
}
