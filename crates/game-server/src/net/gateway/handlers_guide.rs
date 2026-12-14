//! Thin WebSocket gateway handler for `ClientMsg::Guide(GuideClientMsg)`.

use shared_proto::{ClientMsg, GameErrorCode, GuideClientMsg, GuideServerMsg, ServerMsg};
use tokio::sync::mpsc;
use xianguide::to_wire_snapshot;

use crate::auth::AuthCharService;
use crate::db::now_unix_ms;
use crate::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, format_step_reward_summary, grant_starter_kit_tx,
    query_guide_snapshot, replay_chapter_tx, run_guide_drill, skip_guide_tx,
    submit_quiz_answer_tx,
};
use crate::net::session::OutboundCommand;

use super::GatewayState;

pub(super) async fn handle(
    msg: ClientMsg,
    state: &GatewayState,
    active_session_id: Option<u64>,
    out_tx: &mpsc::Sender<OutboundCommand>,
) {
    let ClientMsg::Guide(cmd) = msg else {
        return;
    };
    let Some(cid) = active_session_id
        .and_then(|sid| state.sessions.get_session_identity(sid))
        .and_then(|(_, cid)| cid)
    else {
        send_err(out_tx, GameErrorCode::CharacterNotFound, "请先登录并创建角色").await;
        return;
    };

    // Any XianGuide protocol message opts this session into live `GuideStepCompleted`/`GuideStateSync` pushes.
    state.sessions.enable_guide_events_for_char(cid);
    let now_ms = now_unix_ms();

    match cmd {
        GuideClientMsg::QueryGuideState => {
            match query_guide_snapshot(&state.db, &state.data, cid, now_ms) {
                Ok(snap) => send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await,
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        GuideClientMsg::AckTutorialTip {
            step_id,
            dwell_ms,
            hint_opened,
        } => match ack_tutorial_tip(&state.db, &state.data, cid, &step_id, dwell_ms, hint_opened, now_ms) {
            Ok(out) => {
                for sid in &out.newly_completed_steps {
                    send_guide(
                        out_tx,
                        GuideServerMsg::GuideStepCompleted {
                            step_id: sid.clone(),
                            next_step_id: out.active_step_id.clone(),
                            reward_summary: format_step_reward_summary(&state.data, sid),
                            graduated_now: out.graduated_now,
                        },
                    )
                    .await;
                }
                let snap = to_wire_snapshot(&state.data.newbie_guide, &out.next_state);
                send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
            }
            Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
        },
        GuideClientMsg::SubmitGuideQuiz {
            step_id,
            quiz_id,
            option_idx,
            latency_ms,
        } => match submit_quiz_answer_tx(
            &state.db,
            &state.data,
            cid,
            &step_id,
            &quiz_id,
            option_idx,
            latency_ms,
            now_ms,
        ) {
            Ok(out) => {
                send_guide(
                    out_tx,
                    GuideServerMsg::GuideQuizResult {
                        step_id: out.step_id,
                        quiz_id: out.quiz_id,
                        correct: out.correct,
                        explanation_zh: out.explanation_zh,
                    },
                )
                .await;
                if let Some(tr) = &out.transition {
                    for sid in &tr.newly_completed_steps {
                        send_guide(
                            out_tx,
                            GuideServerMsg::GuideStepCompleted {
                                step_id: sid.clone(),
                                next_step_id: tr.active_step_id.clone(),
                                reward_summary: format_step_reward_summary(&state.data, sid),
                                graduated_now: tr.graduated_now,
                            },
                        )
                        .await;
                    }
                }
                let snap = to_wire_snapshot(&state.data.newbie_guide, &out.next_state);
                send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
            }
            Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
        },
        GuideClientMsg::ClaimGuideStepReward { step_id } => {
            match claim_step_reward_tx(&state.db, &state.data, cid, &step_id, now_ms) {
                Ok(out) => {
                    let reward_summary = format_step_reward_summary(&state.data, &out.step_id);
                    send_guide(
                        out_tx,
                        GuideServerMsg::GuideRewardClaimed {
                            step_id: out.step_id,
                            granted_silver: out.granted_silver,
                            reward_summary,
                        },
                    )
                    .await;
                    let snap = to_wire_snapshot(&state.data.newbie_guide, &out.next_state);
                    send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        GuideClientMsg::SkipNewbieGuide { confirmed } => {
            match skip_guide_tx(&state.db, &state.data, cid, confirmed, now_ms) {
                Ok(out) => {
                    let snap = to_wire_snapshot(&state.data.newbie_guide, &out.next_state);
                    send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        GuideClientMsg::ReplayGuideChapter { chapter_id } => {
            match replay_chapter_tx(&state.db, &state.data, cid, &chapter_id, now_ms) {
                Ok(next) => {
                    let snap = to_wire_snapshot(&state.data.newbie_guide, &next);
                    send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
                }
                Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
            }
        }
        GuideClientMsg::RequestStarterKit {
            step_id,
            recovery_if_claimed,
        } => match grant_starter_kit_tx(
            &state.db,
            &state.data,
            cid,
            &step_id,
            recovery_if_claimed,
            now_ms,
        ) {
            Ok(receipt) => {
                send_guide(
                    out_tx,
                    GuideServerMsg::GuideStarterKitGranted {
                        step_id: receipt.step_id,
                        kit_id: receipt.kit_id,
                        silver: receipt.silver,
                        is_recovery: receipt.is_recovery,
                        summary: receipt.summary,
                    },
                )
                .await;
                let snap = to_wire_snapshot(&state.data.newbie_guide, &receipt.next_state);
                send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
                if let Ok(char_snap) =
                    AuthCharService::build_char_snapshot(&state.db, &state.data, cid)
                {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                            char_snap,
                        ))))
                        .await;
                }
            }
            Err(e) => send_err(out_tx, e.error_code(), e.to_string()).await,
        },
        GuideClientMsg::StartGuideDrill { drill_id } => {
            let db = state.db.clone();
            let data = state.data.clone();
            let did = drill_id.clone();
            let res = tokio::task::spawn_blocking(move || {
                run_guide_drill(&db, &data, cid, &did, now_ms)
            })
            .await;
            match res {
                Ok(Ok(receipt)) => {
                    send_guide(out_tx, GuideServerMsg::GuideCoachReport(receipt.coach_summary))
                        .await;
                    let mut latest_state = None;
                    for out in receipt.outcomes {
                        for sid in &out.newly_completed_steps {
                            send_guide(
                                out_tx,
                                GuideServerMsg::GuideStepCompleted {
                                    step_id: sid.clone(),
                                    next_step_id: out.active_step_id.clone(),
                                    reward_summary: format_step_reward_summary(&state.data, sid),
                                    graduated_now: out.graduated_now,
                                },
                            )
                            .await;
                        }
                        latest_state = Some(out.next_state);
                    }
                    if let Some(st) = latest_state {
                        let snap = to_wire_snapshot(&state.data.newbie_guide, &st);
                        send_guide(out_tx, GuideServerMsg::GuideStateSync(snap)).await;
                    }
                }
                Ok(Err(e)) => send_err(out_tx, e.error_code(), e.to_string()).await,
                Err(_) => send_err(out_tx, GameErrorCode::InternalError, "演武调度异常").await,
            }
        }
    }
}

async fn send_guide(out_tx: &mpsc::Sender<OutboundCommand>, ev: GuideServerMsg) {
    let _ = out_tx
        .send(OutboundCommand::Send(ServerMsg::Guide(ev)))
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
