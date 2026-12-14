//! Live WebSocket RPC handlers for `xianmeng guide ...` perception & progression commands.

use game_data::GameData;
use serde_json::{json, Value};
use shared_proto::{ClientMsg, GuideClientMsg, GuideProgressSnapshot, GuideServerMsg, ServerMsg};
use xianguide::spec::{find_step, ordered_step_ids};

use crate::cli::CliArgs;
use crate::cli_guide::GuideAction;
use crate::output::CliOutput;

use super::{connect_and_authenticate, recv_matching};

pub(super) async fn handle_guide(args: &CliArgs, data: &GameData, action: &GuideAction) -> CliOutput {
    match action {
        GuideAction::State => handle_state(args, data).await,
        GuideAction::Handbook => handle_handbook(args, data).await,
        GuideAction::QuizCard { step } => handle_quiz_card(args, data, step.clone()).await,
        GuideAction::Ack {
            step,
            dwell_ms,
            hint_opened,
        } => {
            send_and_sync(
                args,
                "guide.ack",
                GuideClientMsg::AckTutorialTip {
                    step_id: step.clone(),
                    dwell_ms: *dwell_ms,
                    hint_opened: *hint_opened,
                },
            )
            .await
        }
        GuideAction::Answer {
            step,
            quiz_id,
            option,
            latency_ms,
        } => {
            handle_answer(args, step.clone(), quiz_id.clone(), *option, *latency_ms).await
        }
        GuideAction::Claim { step } => handle_claim(args, step.clone()).await,
        GuideAction::StarterKit { step, recovery } => {
            handle_starter_kit(args, step.clone(), *recovery).await
        }
        GuideAction::Drill { drill_id } => handle_drill(args, drill_id.clone()).await,
        GuideAction::Skip { confirmed } => {
            send_and_sync(
                args,
                "guide.skip",
                GuideClientMsg::SkipNewbieGuide {
                    confirmed: *confirmed,
                },
            )
            .await
        }
        GuideAction::Replay { chapter } => {
            send_and_sync(
                args,
                "guide.replay",
                GuideClientMsg::ReplayGuideChapter {
                    chapter_id: chapter.clone(),
                },
            )
            .await
        }
    }
}

#[allow(clippy::result_large_err)]
async fn query_snapshot(args: &CliArgs, cmd: &str) -> Result<GuideProgressSnapshot, CliOutput> {
    let mut conn = connect_and_authenticate(args, cmd).await?;
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::Guide(GuideClientMsg::QueryGuideState))
        .await
    {
        return Err(CliOutput::network_err(cmd, e));
    }
    let resp = recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::Guide(GuideServerMsg::GuideStateSync(_)))
    })
    .await?;
    conn.ws.close().await;
    match resp {
        ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)) => Ok(snap),
        _ => unreachable!(),
    }
}

async fn handle_state(args: &CliArgs, data: &GameData) -> CliOutput {
    let snap = match query_snapshot(args, "guide.state").await {
        Ok(s) => s,
        Err(o) => return o,
    };
    let active_step = snap
        .current_step_id
        .as_deref()
        .and_then(|id| find_step(&data.newbie_guide, id))
        .map(|s| {
            json!({
                "id": s.id,
                "chapter_id": s.chapter_id,
                "title": s.title,
                "objective_zh": s.objective_zh,
                "why_it_matters_zh": s.why_it_matters_zh,
                "ui_anchor_id": s.ui_anchor_id,
                "quick_jump_target": s.quick_jump_target,
                "starter_kit_id": s.starter_kit_id,
                "has_quiz": s.quiz_card.is_some(),
            })
        });
    CliOutput::ok(
        "guide.state",
        json!({
            "snapshot": snap,
            "active_step": active_step,
        }),
    )
}

async fn handle_handbook(args: &CliArgs, data: &GameData) -> CliOutput {
    let snap = match query_snapshot(args, "guide.handbook").await {
        Ok(s) => s,
        Err(o) => return o,
    };
    let spec = &data.newbie_guide;
    let ordered = ordered_step_ids(spec);
    let chapters: Vec<Value> = spec
        .chapters
        .iter()
        .map(|ch| {
            let steps: Vec<Value> = ordered
                .iter()
                .filter_map(|sid| find_step(spec, sid))
                .filter(|s| s.chapter_id == ch.id)
                .map(|s| {
                    let status = if snap.claimed_steps.contains(&s.id) {
                        "claimed"
                    } else if snap.completed_steps.contains(&s.id) {
                        "completed_unclaimed"
                    } else if snap.current_step_id.as_deref() == Some(s.id.as_str()) {
                        "unlocked"
                    } else {
                        "locked"
                    };
                    json!({
                        "step_id": s.id,
                        "title": s.title,
                        "objective_zh": s.objective_zh,
                        "status": status,
                        "ui_anchor_id": s.ui_anchor_id,
                        "quick_jump_target": s.quick_jump_target,
                    })
                })
                .collect();
            json!({
                "chapter_id": ch.id,
                "order": ch.order,
                "title": ch.title,
                "steps": steps,
            })
        })
        .collect();
    CliOutput::ok(
        "guide.handbook",
        json!({
            "mode": snap.mode,
            "completed_count": snap.completed_count,
            "total_count": snap.total_count,
            "chapters": chapters,
        }),
    )
}

async fn handle_quiz_card(args: &CliArgs, data: &GameData, step_override: Option<String>) -> CliOutput {
    let snap = match query_snapshot(args, "guide.quiz-card").await {
        Ok(s) => s,
        Err(o) => return o,
    };
    let target_step = step_override.or(snap.current_step_id);
    let Some(sid) = target_step else {
        return CliOutput::business_err("guide.quiz-card", None, "no active guide step to inspect");
    };
    let Some(step) = find_step(&data.newbie_guide, &sid) else {
        return CliOutput::business_err("guide.quiz-card", None, format!("unknown step_id: {sid}"));
    };
    let Some(quiz) = &step.quiz_card else {
        return CliOutput::business_err(
            "guide.quiz-card",
            None,
            format!("step '{sid}' has no quiz card"),
        );
    };
    CliOutput::ok(
        "guide.quiz-card",
        json!({
            "step_id": step.id,
            "quiz_id": quiz.quiz_id,
            "question_zh": quiz.question_zh,
            "counterfactual_prompt_zh": quiz.counterfactual_prompt_zh,
            "options_zh": quiz.options_zh,
            "why_it_matters_zh": step.why_it_matters_zh,
            "already_passed": snap.passed_quizzes.contains(&quiz.quiz_id),
        }),
    )
}

async fn send_and_sync(args: &CliArgs, cmd: &str, msg: GuideClientMsg) -> CliOutput {
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn.ws.send_msg(&ClientMsg::Guide(msg)).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::Guide(GuideServerMsg::GuideStateSync(_)))
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)) => {
            CliOutput::ok(cmd, json!({ "snapshot": snap }))
        }
        _ => unreachable!(),
    }
}

async fn handle_answer(
    args: &CliArgs,
    step_id: String,
    quiz_id: String,
    option_idx: u8,
    latency_ms: u64,
) -> CliOutput {
    let cmd = "guide.answer";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let req = ClientMsg::Guide(GuideClientMsg::SubmitGuideQuiz {
        step_id,
        quiz_id,
        option_idx,
        latency_ms,
    });
    if let Err(e) = conn.ws.send_msg(&req).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::Guide(GuideServerMsg::GuideQuizResult { .. }))
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::Guide(GuideServerMsg::GuideQuizResult {
            step_id,
            quiz_id,
            correct,
            explanation_zh,
        }) => CliOutput::ok(
            cmd,
            json!({
                "step_id": step_id,
                "quiz_id": quiz_id,
                "correct": correct,
                "explanation_zh": explanation_zh,
            }),
        ),
        _ => unreachable!(),
    }
}

async fn handle_claim(args: &CliArgs, step_id: String) -> CliOutput {
    let cmd = "guide.claim";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::Guide(GuideClientMsg::ClaimGuideStepReward {
            step_id,
        }))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::Guide(GuideServerMsg::GuideRewardClaimed { .. }))
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::Guide(GuideServerMsg::GuideRewardClaimed {
            step_id,
            granted_silver,
            reward_summary,
        }) => CliOutput::ok(
            cmd,
            json!({
                "step_id": step_id,
                "granted_silver": granted_silver,
                "reward_summary": reward_summary,
            }),
        ),
        _ => unreachable!(),
    }
}

async fn handle_starter_kit(args: &CliArgs, step_id: String, recovery: bool) -> CliOutput {
    let cmd = "guide.starter-kit";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    let req = ClientMsg::Guide(GuideClientMsg::RequestStarterKit {
        step_id,
        recovery_if_claimed: recovery,
    });
    if let Err(e) = conn.ws.send_msg(&req).await {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::Guide(GuideServerMsg::GuideStarterKitGranted { .. }))
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::Guide(GuideServerMsg::GuideStarterKitGranted {
            step_id,
            kit_id,
            silver,
            is_recovery,
            summary,
        }) => CliOutput::ok(
            cmd,
            json!({
                "step_id": step_id,
                "kit_id": kit_id,
                "silver": silver,
                "is_recovery": is_recovery,
                "summary": summary,
            }),
        ),
        _ => unreachable!(),
    }
}

async fn handle_drill(args: &CliArgs, drill_id: String) -> CliOutput {
    let cmd = "guide.drill";
    let mut conn = match connect_and_authenticate(args, cmd).await {
        Ok(c) => c,
        Err(o) => return o,
    };
    if let Err(e) = conn
        .ws
        .send_msg(&ClientMsg::Guide(GuideClientMsg::StartGuideDrill {
            drill_id,
        }))
        .await
    {
        return CliOutput::network_err(cmd, e);
    }
    let resp = match recv_matching(&mut conn.ws, cmd, |m| {
        matches!(m, ServerMsg::Guide(GuideServerMsg::GuideCoachReport(_)))
    })
    .await
    {
        Ok(v) => v,
        Err(o) => return o,
    };
    conn.ws.close().await;
    match resp {
        ServerMsg::Guide(GuideServerMsg::GuideCoachReport(report)) => {
            CliOutput::ok(cmd, json!({ "coach_report": report }))
        }
        _ => unreachable!(),
    }
}
