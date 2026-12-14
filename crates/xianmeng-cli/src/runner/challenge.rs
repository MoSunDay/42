//! Handlers for `xianmeng challenge offer | start | records`.

use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use serde_json::json;
use shared_proto::{
    ChallengeDialogueOfferView, ChallengeTierCommand, ChallengeTierServerEvent, ClientMsg,
    GameErrorCode, ServerMsg,
};

use crate::cli::CliArgs;
use crate::cli_challenge::{
    default_map_for_kind, parse_challenge_kind, resolve_star_arg, ChallengeAction,
};
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching};

pub(super) async fn handle_challenge(
    args: &CliArgs,
    _data: &GameData,
    action: &ChallengeAction,
) -> CliOutput {
    match action {
        ChallengeAction::Offer {
            kind,
            map,
            spawn_id,
            floor,
        } => handle_offer(args, kind, map.as_deref(), *spawn_id, *floor).await,
        ChallengeAction::Start {
            kind,
            star,
            map,
            spawn_id,
            floor,
            interactive,
        } => {
            handle_start(
                args,
                kind,
                star.as_deref(),
                map.as_deref(),
                *spawn_id,
                *floor,
                *interactive,
            )
            .await
        }
        ChallengeAction::Records => handle_records(args).await,
    }
}

async fn handle_offer(
    args: &CliArgs,
    kind_raw: &str,
    map_override: Option<&str>,
    spawn_id: Option<u64>,
    floor: Option<u8>,
) -> CliOutput {
    let cmd = "challenge.offer";
    let kind = match parse_challenge_kind(kind_raw) {
        Ok(k) => k,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    let map_id = map_override
        .unwrap_or_else(|| default_map_for_kind(kind))
        .to_string();
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let msg = ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind,
        map_id,
        spawn_id,
        floor,
    });
    if let Err(e) = conn.ws.send_msg(&msg).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(_))
        )
    })
    .await
    {
        Ok(r) => r,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(offer)) => {
            CliOutput::ok(cmd, serialize_offer_view(&offer))
        }
        _ => unreachable!(),
    }
}

async fn handle_records(args: &CliArgs) -> CliOutput {
    let cmd = "challenge.records";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::ChallengeTier(
            ChallengeTierCommand::QueryStarRecords,
        ))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::ChallengeTier(ChallengeTierServerEvent::StarRecords { .. })
        )
    })
    .await
    {
        Ok(r) => r,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::StarRecords { records }) => {
            let rows: Vec<_> = records
                .iter()
                .map(|r| {
                    json!({
                        "kind": r.kind.activity_id(),
                        "zh_title": r.kind.zh_title(),
                        "highest_cleared_star": r.highest_cleared_star.map(ChallengeStar::as_u8),
                        "highest_cleared_tiangan": r.highest_cleared_star.map(ChallengeStar::zh_badge),
                        "first_clear_stars_mask": r.first_clear_stars_mask,
                        "total_clears": r.total_clears,
                        "fastest_turns_highest": r.fastest_turns_highest,
                    })
                })
                .collect();
            CliOutput::ok(cmd, json!({ "records": rows }))
        }
        _ => unreachable!(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_start(
    args: &CliArgs,
    kind_raw: &str,
    star_raw: Option<&str>,
    map_override: Option<&str>,
    spawn_id: Option<u64>,
    floor: Option<u8>,
    interactive: bool,
) -> CliOutput {
    let cmd = "challenge.start";
    let kind = match parse_challenge_kind(kind_raw) {
        Ok(k) => k,
        Err(e) => return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e),
    };
    let map_id = map_override
        .unwrap_or_else(|| default_map_for_kind(kind))
        .to_string();
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let selected_star = match resolve_star_arg(star_raw, conn.char_snap.as_ref()) {
        Ok(s) => s,
        Err(e) => {
            conn.ws.close().await;
            return CliOutput::business_err(cmd, Some(GameErrorCode::BadRequest), e);
        }
    };
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::EnterMap {
            map_id: map_id.clone(),
        })
        .await
    {
        return CliOutput::network_err(cmd, e);
    }
    let _ = recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::MapEntered { .. } | ServerMsg::AoiSync { .. })
    })
    .await;

    let eff_floor = floor.or_else(|| {
        (kind == DialogueChallengeKind::NineHeavensTower).then_some(1)
    });
    let eff_spawn = spawn_id.or_else(|| {
        matches!(
            kind,
            DialogueChallengeKind::StarMansion | DialogueChallengeKind::HexagramTrial
        )
        .then_some(0)
    });
    let msg = ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind,
        star: selected_star,
        map_id: map_id.clone(),
        spawn_id: eff_spawn,
        floor: eff_floor,
        interactive,
    });
    if let Err(e) = conn.ws.send_msg(&msg).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(
            m,
            ServerMsg::ActivityFeedback { .. }
                | ServerMsg::BattleStart(_)
                | ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned { .. })
        )
    })
    .await
    {
        Ok(r) => r,
        Err(o) => return o,
    };
    conn.ws.close().await;

    let star_num = selected_star.map(ChallengeStar::as_u8);
    let star_badge = selected_star.map(ChallengeStar::zh_badge);
    match resp {
        ServerMsg::ActivityFeedback {
            activity_id,
            summary,
            rewards_summary,
        } => CliOutput::ok(
            cmd,
            json!({
                "kind": kind.activity_id(),
                "activity_id": activity_id,
                "map_id": map_id,
                "star": star_num,
                "tiangan": star_badge,
                "interactive": false,
                "summary": summary,
                "rewards_summary": rewards_summary,
            }),
        ),
        ServerMsg::BattleStart(snap) => CliOutput::ok(
            cmd,
            json!({
                "kind": kind.activity_id(),
                "map_id": map_id,
                "star": star_num,
                "tiangan": star_badge,
                "interactive": true,
                "battle_id": snap.battle_id,
                "turn": snap.turn,
                "enemy_units": snap.units.iter().filter(|u| matches!(u.unit_ref.side, shared_proto::BattleSide::TeamB)).count(),
            }),
        ),
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
            battle_id,
            star,
            tiangan_label,
            equip_summary,
            gem_level,
            burn_active,
            silver_mult_bps,
            material_qty_mult_bps,
            ..
        }) => CliOutput::ok(
            cmd,
            json!({
                "kind": kind.activity_id(),
                "map_id": map_id,
                "battle_id": battle_id,
                "star": star.as_u8(),
                "tiangan": tiangan_label,
                "equip_summary": equip_summary,
                "gem_level": gem_level,
                "burn_active": burn_active,
                "silver_mult_bps": silver_mult_bps,
                "material_qty_mult_bps": material_qty_mult_bps,
            }),
        ),
        _ => unreachable!(),
    }
}

fn serialize_offer_view(offer: &ChallengeDialogueOfferView) -> serde_json::Value {
    let options: Vec<_> = offer
        .options
        .iter()
        .map(|o| {
            json!({
                "star": o.star.as_u8(),
                "tiangan": o.tiangan_label,
                "label": o.label,
                "equip_summary": o.equip_summary,
                "gem_level": o.gem_level,
                "gem_summary": o.gem_summary,
                "burn_active": o.burn_active,
                "potential_active": o.potential_active,
                "pet_summary": o.pet_summary,
                "artifact_slots": o.artifact_slots,
                "silver_mult_bps": o.silver_mult_bps,
                "material_qty_mult_bps": o.material_qty_mult_bps,
                "extra_roll_summary": o.extra_roll_summary,
                "rare_treasure_mult_bps": o.rare_treasure_mult_bps,
                "vigor_mult_bps": o.vigor_mult_bps,
                "recommended_power_hint": o.recommended_power_hint,
                "unlocked": o.unlocked,
                "cleared_before": o.cleared_before,
            })
        })
        .collect();
    json!({
        "kind": offer.kind.activity_id(),
        "zh_title": offer.kind.zh_title(),
        "npc_name": offer.npc_name,
        "dialogue_greeting": offer.dialogue_greeting,
        "map_id": offer.map_id,
        "spawn_id": offer.spawn_id,
        "floor": offer.floor,
        "default_star": offer.default_star.as_u8(),
        "recommended_star": offer.recommended_star.as_u8(),
        "recommended_tiangan": offer.recommended_star.zh_badge(),
        "highest_cleared_star": offer.highest_cleared_star.map(ChallengeStar::as_u8),
        "first_clear_stars_mask": offer.first_clear_stars_mask,
        "remaining_daily_quota": offer.remaining_daily_quota,
        "daily_limit": offer.daily_limit,
        "multi_stage_lock": offer.multi_stage_lock,
        "options": options,
    })
}
