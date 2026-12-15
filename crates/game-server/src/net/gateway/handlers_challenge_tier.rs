//! Thin WebSocket gateway handler for `ClientMsg::ChallengeTier(ChallengeTierCommand)`.
//!
//! Dispatches NPC dialogue offers (`OpenDialogue`), persisted star records (`QueryStarRecords`),
//! and unified `StartChallenge` across ALL 7 dialogue challenge modes (both real-time interactive
//! turn-based battles and instant/instance progression flows).

use std::sync::Arc;

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{
    ChallengeTierCommand, ChallengeTierServerEvent, ClientMsg, GameErrorCode, ServerMsg,
};
use tokio::sync::mpsc;

use crate::auth::AuthCharService;
use crate::challenge_dialogue::{
    build_dialogue_offer, query_all_star_records, validate_challenge_launch, DialogueOfferInput,
};
use crate::db::now_unix_ms;
use crate::net::session::OutboundCommand;

use super::{handlers_pet_realm, GatewayState};

pub(super) async fn handle(
    msg: ClientMsg,
    state: &Arc<GatewayState>,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let ClientMsg::ChallengeTier(cmd) = msg else {
        return;
    };
    let Some((acc_id, cid)) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(aid, cid_opt)| cid_opt.map(|c| (aid, c)))
    else {
        send_err(out_tx, GameErrorCode::CharacterNotFound, "请先登录并创建角色").await;
        return;
    };

    let today = state.daily.current_day();

    match cmd {
        ChallengeTierCommand::OpenDialogue { kind, map_id, spawn_id, floor } => {
            let input = DialogueOfferInput { char_id: cid, kind, map_id: &map_id, spawn_id, floor, today };
            match build_dialogue_offer(&state.db, &state.data, &state.daily, &state.parties, input)
            {
                Ok(offer) => {
                    send_tier(out_tx, ChallengeTierServerEvent::DialogueOffer(Box::new(offer)))
                        .await;
                }
                Err((code, message)) => send_err(out_tx, code, message).await,
            }
        }
        ChallengeTierCommand::QueryStarRecords => match query_all_star_records(&state.db, cid) {
            Ok(records) => {
                send_tier(out_tx, ChallengeTierServerEvent::StarRecords { records }).await;
            }
            Err((code, message)) => send_err(out_tx, code, message).await,
        },
        ChallengeTierCommand::StartChallenge { kind, star, map_id, spawn_id, floor, interactive } => {
            let resolved_star = match validate_challenge_launch(
                &state.data, &state.parties, cid, kind, star, &map_id, floor,
            ) {
                Ok(s) => s,
                Err((code, message)) => {
                    send_err(out_tx, code, message).await;
                    return;
                }
            };

            if interactive {
                launch_interactive_challenge(state, cid, kind, resolved_star, floor, today, out_tx).await;
            } else {
                launch_activity_challenge(state, acc_id, cid, kind, resolved_star, &map_id, spawn_id, floor, today, out_tx).await;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn launch_interactive_challenge(
    state: &Arc<GatewayState>,
    cid: u64,
    kind: DialogueChallengeKind,
    resolved_star: ChallengeStar,
    floor: Option<u8>,
    today: i64,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let encounter_key = encounter_key_for_kind(kind);
    let stage_or_floor = match kind {
        DialogueChallengeKind::FivePeaksPurge => state
            .five_peaks
            .get_active_instance_for_leader(cid)
            .map(|inst| inst.current_stage)
            .or(floor)
            .or(Some(1)),
        DialogueChallengeKind::NineHeavensTower => Some(floor.unwrap_or_else(|| {
            state
                .tower
                .highest_floor(&state.db, cid)
                .saturating_add(1)
                .clamp(1, 50)
        })),
        _ => floor,
    };
    let taixu_blessings = if kind == DialogueChallengeKind::TaixuLabyrinth {
        state.taixu.active_blessing_keys(cid)
    } else {
        Vec::new()
    };
    match state.pvp.start_interactive_pve_with_opts(
        &state.db,
        &state.data,
        &state.world,
        &state.sessions,
        &state.parties,
        cid,
        encounter_key,
        Some(resolved_star),
        crate::pvp::InteractivePveOpts {
            stage_or_floor,
            taixu_blessings: &taixu_blessings,
            is_convoy_ambush: false,
        },
        today,
    ) {
        Ok((battle_snap, tier_ev)) => {
            let _ = out_tx
                .send(OutboundCommand::Send(ServerMsg::BattleStart(battle_snap)))
                .await;
            send_tier(out_tx, tier_ev).await;
        }
        Err(code) => {
            let msg = match code {
                GameErrorCode::TargetBusyInBattle => "当前已在战斗中",
                GameErrorCode::NotPartyLeader => "仅队长可代表队伍开启星级挑战",
                _ => "开启实时星级挑战失败",
            };
            send_err(out_tx, code, msg).await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn launch_activity_challenge(
    state: &Arc<GatewayState>,
    account_id: u64,
    cid: u64,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    map_id: &str,
    spawn_id: Option<u64>,
    floor: Option<u8>,
    today: i64,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {

    match kind {
        DialogueChallengeKind::StarMansion | DialogueChallengeKind::HexagramTrial => {
            let sid = spawn_id.unwrap_or(0);
            let party_size = state
                .parties
                .following_combatants_for(cid)
                .map_or(5, |m| m.len().max(5) as u8);
            let act_id = kind.activity_id();
            match state.challenges.execute_challenge_with_star(
                &state.db,
                &state.data,
                &state.daily,
                &state.world,
                cid,
                act_id,
                map_id,
                sid,
                party_size,
                Some(star),
                None,
                cid.wrapping_mul(0x9E37_79B9) ^ sid ^ 20_26_29,
            ) {
                Ok(res) => {
                    audit_post_clear_anomaly(state, account_id, cid, kind, star, res.turns_played, today);
                    send_feedback_and_snapshot(state, cid, act_id, res.summary, res.rewards_summary, today, out_tx).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        DialogueChallengeKind::FivePeaksPurge => {
            let mut members: Vec<u64> = state
                .parties
                .following_combatants_for(cid)
                .map(|m| m.into_iter().map(|s| s.char_id).collect())
                .unwrap_or_else(|| vec![cid]);
            while members.len() < 3 {
                members.push(0);
            }
            match state.five_peaks.enter_or_resume_with_star(
                &state.db,
                &state.data,
                &state.daily,
                cid,
                map_id,
                members,
                Some(star),
            ) {
                Ok(inst) => {
                    let summary = format!(
                        "五岳诛邪副本已开启/恢复（实例 #{} · 锁定 {}★ {} · 当前第 {}/5 关）",
                        inst.instance_id,
                        inst.challenge_star.as_u8(),
                        inst.challenge_star.zh_badge(),
                        inst.current_stage
                    );
                    send_feedback(out_tx, "five_peaks_purge", summary, Vec::new()).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        DialogueChallengeKind::TaixuLabyrinth => {
            let tx_seed = cid.wrapping_mul(0x9E37_79B9) ^ (today as u64) ^ 20_26_31;
            match state.taixu.enter_labyrinth_with_star(
                &state.db, &state.data, &state.daily, cid, map_id, Some(star), tx_seed,
            ) {
                Ok((view, _)) => {
                    let json_view = serde_json::to_string(&view).unwrap_or_default();
                    let summary = format!(
                        "太虚秘境已开启/恢复（秘境 #{} · 锁定 {}★ {} · 剩余 {} 步）",
                        view.run_id,
                        star.as_u8(),
                        star.zh_badge(),
                        view.steps_remaining
                    );
                    send_feedback_and_snapshot(
                        state,
                        cid,
                        "taixu_labyrinth",
                        summary,
                        vec![json_view],
                        today,
                        out_tx,
                    )
                    .await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        DialogueChallengeKind::NineHeavensTower => {
            let target_floor = floor.unwrap_or_else(|| {
                state
                    .tower
                    .highest_floor(&state.db, cid)
                    .saturating_add(1)
                    .min(50)
            });
            match state.tower.challenge_floor_with_star(
                &state.db,
                &state.data,
                &state.daily,
                cid,
                map_id,
                target_floor,
                Some(star),
                None,
                cid.wrapping_mul(0x9E37_79B9) ^ (u64::from(target_floor) * 1013) ^ 202_632,
            ) {
                Ok(res) => {
                    audit_post_clear_anomaly(state, account_id, cid, kind, star, res.turns_played, today);
                    send_feedback_and_snapshot(state, cid, "nine_heavens_tower", res.summary, res.rewards_summary, today, out_tx).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        DialogueChallengeKind::DaoSparring => {
            match state.daily.execute_dao_sparring_with_star(
                &state.db,
                &state.data,
                cid,
                map_id,
                Some(star),
                true,
            ) {
                Ok(res) => {
                    audit_post_clear_anomaly(state, account_id, cid, kind, star, 1, today);
                    send_feedback_and_snapshot(state, cid, "dao_sparring", res.summary, res.rewards_summary, today, out_tx).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        DialogueChallengeKind::PetRealmHourlyBoss => {
            let Some(sid) = spawn_id else {
                send_err(out_tx, GameErrorCode::BadRequest, "缺少整点明雷刷新编号 spawn_id").await;
                return;
            };
            handlers_pet_realm::handle_engage_spawn_with_star(state, cid, sid, Some(star), out_tx)
                .await;
        }
    }
}

async fn send_feedback_and_snapshot(
    state: &Arc<GatewayState>,
    cid: u64,
    activity_id: &str,
    summary: String,
    rewards_summary: Vec<String>,
    today: i64,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    send_feedback(out_tx, activity_id, summary, rewards_summary).await;
    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(&state.db, &state.data, cid, today) {
        let _ = out_tx
            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(snap))))
            .await;
    }
}

async fn send_feedback(
    out_tx: &mpsc::Sender<OutboundCommand>,
    activity_id: &str,
    summary: String,
    rewards_summary: Vec<String>,
) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
            activity_id: activity_id.to_string(),
            summary,
            rewards_summary,
        }))
        .await;
}

fn encounter_key_for_kind(kind: DialogueChallengeKind) -> &'static str {
    match kind {
        DialogueChallengeKind::StarMansion => "star_mansion",
        DialogueChallengeKind::HexagramTrial => "hexagram_boss",
        DialogueChallengeKind::FivePeaksPurge => "five_peaks_purge",
        DialogueChallengeKind::TaixuLabyrinth => "taixu_labyrinth",
        DialogueChallengeKind::NineHeavensTower => "tower_trial",
        DialogueChallengeKind::DaoSparring => "dao_sparring",
        DialogueChallengeKind::PetRealmHourlyBoss => "pet_realm_hourly_boss",
    }
}

async fn send_tier(out_tx: &mpsc::Sender<OutboundCommand>, ev: ChallengeTierServerEvent) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::ChallengeTier(ev)))
        .await;
}

async fn send_err(
    out_tx: &mpsc::Sender<OutboundCommand>,
    code: GameErrorCode,
    message: impl Into<String>,
) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Error {
            code,
            message: message.into(),
        }))
        .await;
}

fn audit_post_clear_anomaly(
    state: &Arc<GatewayState>,
    account_id: u64,
    cid: u64,
    kind: DialogueChallengeKind,
    selected_star: ChallengeStar,
    turns_played: u16,
    today: i64,
) {
    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(&state.db, &state.data, cid, today) {
        let recommended = xiantier::recommend_star_for_char(&snap);
        let _ = state.anticheat.check_challenge_star_clear_anomaly(
            Some(&state.db),
            account_id,
            cid,
            kind,
            selected_star,
            recommended,
            turns_played,
            now_unix_ms().max(0) as u64,
            state.shield.current_mode(),
            xian_shield_wire::ShieldClientKind::WebWasm,
        );
    }
}
