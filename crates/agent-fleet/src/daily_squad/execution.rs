//! Pure activity queue driving, completion advancement, server-rejection circuit breaker,
//! timeout ticks, and zero-starvation solo fallback transitions.

use shared_proto::GameErrorCode;

use super::party_lifecycle::{
    count_ready_members, depart_to_execute, ensure_formation_configured,
    kick_stale_offline_members, maybe_post_world_recruit, required_members_for_head,
};
use super::state_machine::{enter_deciding_role, promote_to_leader};
use super::templates::render_party_notice;
use super::{
    DailySquadPhase, DailySquadState, SquadAction, SquadFsmConfig, SquadMetricEvent, SquadRole,
};

pub(crate) fn maybe_drive_next_activity(
    state: &mut DailySquadState,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    if state.active_activity.is_some() {
        return;
    }
    let Some(snap) = state.active_party.clone() else {
        return;
    };
    if snap.in_battle {
        return;
    }
    ensure_formation_configured(state, &snap, cfg, actions);

    let Some(next) = state.planned_queue.first().cloned() else {
        state.phase = DailySquadPhase::Completed;
        state.phase_entered_ms = now_ms;
        actions.push(SquadAction::SendPartyChat {
            message: render_party_notice("done", ""),
        });
        return;
    };

    if count_ready_members(&snap) < usize::from(next.min_party_size) {
        state.phase = DailySquadPhase::ReRecruiting;
        state.phase_entered_ms = now_ms;
        actions.push(SquadAction::EmitMetric(SquadMetricEvent::ReRecruitTriggered));
        maybe_post_world_recruit(state, &snap, cfg, now_ms, actions);
        return;
    }

    if state.current_map != next.preferred_map {
        actions.push(SquadAction::MoveToMap {
            map_id: next.preferred_map.clone(),
        });
        state.current_map = next.preferred_map.clone();
    }
    state.active_activity = Some(next.activity_id.clone());
    actions.push(SquadAction::LaunchActivity {
        activity_id: next.activity_id,
        map_id: next.preferred_map,
    });
}

pub(crate) fn maybe_drive_solo_activity(
    state: &mut DailySquadState,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    if state.active_activity.is_some() {
        return;
    }
    let Some(next) = state
        .planned_queue
        .iter()
        .find(|t| t.min_party_size <= 1 && t.remaining > 0)
        .cloned()
    else {
        state.phase = DailySquadPhase::Completed;
        state.phase_entered_ms = now_ms;
        return;
    };
    if state.current_map != next.preferred_map {
        actions.push(SquadAction::MoveToMap {
            map_id: next.preferred_map.clone(),
        });
        state.current_map = next.preferred_map.clone();
    }
    state.active_activity = Some(next.activity_id.clone());
    actions.push(SquadAction::LaunchActivity {
        activity_id: next.activity_id,
        map_id: next.preferred_map,
    });
}

pub(crate) fn on_activity_completed(
    state: &mut DailySquadState,
    activity_id: &str,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    if state.active_activity.as_deref() == Some(activity_id) {
        state.active_activity = None;
    }
    state.activity_retries.remove(activity_id);
    if let Some(item) = state.planned_queue.iter_mut().find(|t| t.activity_id == activity_id) {
        item.remaining = item.remaining.saturating_sub(1);
    }
    state.planned_queue.retain(|t| t.remaining > 0);
    state.completed_activities.push(activity_id.to_string());
    actions.push(SquadAction::EmitMetric(SquadMetricEvent::ActivityDone(
        activity_id.to_string(),
    )));

    if state.planned_queue.is_empty() {
        state.phase = DailySquadPhase::Completed;
        state.phase_entered_ms = now_ms;
        if state.role == SquadRole::Leader {
            actions.push(SquadAction::SendPartyChat {
                message: render_party_notice("done", ""),
            });
        }
        return;
    }
    if state.phase == DailySquadPhase::ExecutingQueue && state.role == SquadRole::Leader {
        maybe_drive_next_activity(state, cfg, now_ms, actions);
    } else if state.phase == DailySquadPhase::SoloFallback {
        maybe_drive_solo_activity(state, now_ms, actions);
    }
}

pub(crate) fn on_server_rejected(
    state: &mut DailySquadState,
    code: GameErrorCode,
    message: &str,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    actions.push(SquadAction::EmitMetric(SquadMetricEvent::ErrorObserved(code)));
    match code {
        GameErrorCode::DailyQuotaExhausted => {
            if let Some(aid) = state.active_activity.take() {
                if !state.skipped_activities.contains(&aid) {
                    state.skipped_activities.push(aid.clone());
                }
                state.planned_queue.retain(|t| t.activity_id != aid);
                if state.phase == DailySquadPhase::ExecutingQueue && state.role == SquadRole::Leader {
                    maybe_drive_next_activity(state, cfg, now_ms, actions);
                } else if state.phase == DailySquadPhase::SoloFallback {
                    maybe_drive_solo_activity(state, now_ms, actions);
                }
            }
        }
        GameErrorCode::PartyFull | GameErrorCode::PartyNotFound => {
            if let Some(last_pid) = state.applied_party_ids.last().copied() {
                if !state.rejected_party_ids.contains(&last_pid) {
                    state.rejected_party_ids.push(last_pid);
                }
            }
            if state.active_party.is_none() {
                state.recruit_epoch = state.recruit_epoch.saturating_add(1);
                enter_deciding_role(state, cfg, now_ms, actions);
            }
        }
        GameErrorCode::RateLimited => {
            state.last_shout_ms = now_ms;
            state.shout_seq = state.shout_seq.saturating_add(1);
            actions.push(SquadAction::EmitMetric(SquadMetricEvent::WorldShoutThrottled));
        }
        GameErrorCode::ActivityRequiresPvpMap => {
            state.active_activity = None;
            actions.push(SquadAction::MoveToMap { map_id: "M06".into() });
            state.current_map = "M06".into();
        }
        _ => {
            let target_aid = state.active_activity.take().or_else(|| {
                let prefix = message.split(": ").next()?.trim();
                state.planned_queue.iter().find(|t| t.activity_id == prefix).map(|t| t.activity_id.clone())
            });
            if let Some(aid) = target_aid {
                let tries = state.activity_retries.entry(aid.clone()).or_insert(0);
                *tries = tries.saturating_add(1);
                if *tries >= cfg.max_retries_per_activity {
                    if !state.skipped_activities.contains(&aid) {
                        state.skipped_activities.push(aid.clone());
                    }
                    state.planned_queue.retain(|t| t.activity_id != aid);
                }
                if state.phase == DailySquadPhase::ExecutingQueue && state.role == SquadRole::Leader {
                    maybe_drive_next_activity(state, cfg, now_ms, actions);
                } else if state.phase == DailySquadPhase::SoloFallback {
                    maybe_drive_solo_activity(state, now_ms, actions);
                }
            }
        }
    }
}

pub(crate) fn on_tick(
    state: &mut DailySquadState,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    match state.phase {
        DailySquadPhase::DecidingRole => {
            if now_ms >= state.decide_promote_at_ms && state.active_party.is_none() {
                promote_to_leader(state, cfg, now_ms, actions);
            }
        }
        DailySquadPhase::SeekerListening => {
            let waited = now_ms.saturating_sub(state.phase_entered_ms);
            if waited >= cfg.fill_timeout_ms {
                enter_solo_fallback(state, now_ms, true, actions);
            } else if waited >= cfg.leader_jitter_max_ms.saturating_mul(2)
                && state.active_party.is_none()
            {
                promote_to_leader(state, cfg, now_ms, actions);
            } else {
                actions.push(SquadAction::QueryGlobalRecruits {
                    activity_id: state.planned_queue.first().map(|t| t.activity_id.clone()),
                });
            }
        }
        DailySquadPhase::LeaderRecruiting | DailySquadPhase::ReRecruiting => {
            let Some(snap) = state.active_party.clone() else {
                enter_deciding_role(state, cfg, now_ms, actions);
                return;
            };
            kick_stale_offline_members(state, cfg, now_ms, actions);
            let waited = now_ms.saturating_sub(state.phase_entered_ms);
            let min_req = required_members_for_head(&state.planned_queue, cfg);
            if waited >= cfg.fill_timeout_ms {
                if count_ready_members(&snap) >= min_req {
                    depart_to_execute(state, &snap, cfg, now_ms, actions);
                } else {
                    enter_solo_fallback(state, now_ms, true, actions);
                }
            } else {
                maybe_post_world_recruit(state, &snap, cfg, now_ms, actions);
                if snap.members.len() <= 2 && now_ms.saturating_sub(state.last_directory_poll_ms) >= 3_000 {
                    state.last_directory_poll_ms = now_ms;
                    actions.push(SquadAction::QueryGlobalRecruits {
                        activity_id: state.planned_queue.first().map(|t| t.activity_id.clone()),
                    });
                }
            }
        }
        DailySquadPhase::ExecutingQueue if state.role == SquadRole::Leader => {
            kick_stale_offline_members(state, cfg, now_ms, actions);
            maybe_drive_next_activity(state, cfg, now_ms, actions);
        }
        DailySquadPhase::SoloFallback => {
            maybe_drive_solo_activity(state, now_ms, actions);
        }
        _ => {}
    }
}

pub(crate) fn enter_solo_fallback(
    state: &mut DailySquadState,
    now_ms: i64,
    emit_metric: bool,
    actions: &mut Vec<SquadAction>,
) {
    if let Some(snap) = state.active_party.take() {
        actions.push(if snap.leader_char_id == state.char_id && snap.members.len() <= 1 {
            SquadAction::DisbandParty
        } else {
            SquadAction::LeaveParty
        });
    }
    state.phase = DailySquadPhase::SoloFallback;
    state.role = SquadRole::Solo;
    state.phase_entered_ms = now_ms;
    state.active_activity = None;
    if emit_metric {
        actions.push(SquadAction::EmitMetric(SquadMetricEvent::SoloFallbackTriggered));
    }
    maybe_drive_solo_activity(state, now_ms, actions);
}
