//! Thin host adapter bridging `game-server` Turso persistence, domain services,
//! and WebSocket gateway to the standalone pure-functional `crates/xianguide` crate.

pub mod drill_runner;
pub mod drill_scenarios;
pub mod event_bus;
pub mod starter_kit_tx;
pub mod store;
pub mod telemetry_sink;

use game_data::GameData;
use shared_proto::{GuideServerMsg, ServerMsg};
use xianguide::{find_step, to_wire_snapshot, GuideDomainEvent, GuideTransitionOutcome};

use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;

pub use drill_runner::{run_guide_drill, DrillExecutionReceipt};
pub use event_bus::{
    ack_tutorial_tip, claim_step_reward_tx, query_guide_snapshot, record_domain_event,
    replay_chapter_tx, skip_guide_tx, submit_quiz_answer_tx,
};
pub use starter_kit_tx::{grant_starter_kit_tx, StarterKitReceipt};
pub use telemetry_sink::{encode_turn_obs_tensors_v1, GuideTelemetryHandle, GuideTelemetrySink, TelemetrySinkConfig};

/// Single-line domain hook called right after an authoritative gameplay commit succeeds.
///
/// Persists guide progression unconditionally (so progress is never lost even before the UI
/// opens) and pushes live `GuideStepCompleted` + `GuideStateSync` frames whenever the
/// character's connected session has opted into XianGuide events.
pub fn emit_and_notify(
    db: &Database,
    data: &GameData,
    sessions: &SessionManager,
    char_id: u64,
    event: GuideDomainEvent,
) -> Option<GuideTransitionOutcome> {
    let now_ms = now_unix_ms();
    let outcome = match record_domain_event(db, data, char_id, &event, now_ms) {
        Ok(Some(out)) => out,
        _ => return None,
    };

    if (!outcome.newly_completed_steps.is_empty() || outcome.graduated_now)
        && sessions.is_guide_events_enabled(char_id)
    {
        for sid in &outcome.newly_completed_steps {
            let reward_summary = format_step_reward_summary(data, sid);
            let _ = sessions.send_to_char(
                char_id,
                ServerMsg::Guide(GuideServerMsg::GuideStepCompleted {
                    step_id: sid.clone(),
                    next_step_id: outcome.active_step_id.clone(),
                    reward_summary,
                    graduated_now: outcome.graduated_now,
                }),
            );
        }
        let snap = to_wire_snapshot(&data.newbie_guide, &outcome.next_state);
        let _ = sessions.send_to_char(char_id, ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)));
    }
    Some(outcome)
}

/// Format a human-readable Chinese reward summary for a step from `GameData`.
pub fn format_step_reward_summary(data: &GameData, step_id: &str) -> String {
    let Some(step) = find_step(&data.newbie_guide, step_id) else {
        return "完成步骤".into();
    };
    let mut parts = Vec::new();
    if step.reward_silver > 0 {
        parts.push(format!("银两 +{}", step.reward_silver));
    }
    for grant in &step.reward_items {
        let name = data
            .items
            .resolve(&grant.item_def_id)
            .map(|d| d.name.as_str())
            .unwrap_or(grant.item_def_id.as_str());
        parts.push(format!("{name} ×{}", grant.count));
    }
    if parts.is_empty() {
        "完成步骤".into()
    } else {
        parts.join("，")
    }
}
