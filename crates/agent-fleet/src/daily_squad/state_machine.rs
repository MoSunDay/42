//! Top-level pure FSM entrypoint `step()` + quota audit, role election,
//! World recruit discovery, and anti-livelock small-squad merge transitions.

use game_data::GameData;
use shared_proto::PartyRecruitCard;

use super::execution::{
    enter_solo_fallback, maybe_drive_next_activity, maybe_drive_solo_activity,
    on_activity_completed, on_server_rejected, on_tick,
};
use super::matcher::{
    deterministic_leader_jitter_ms, parse_human_world_shout, score_recruit_card,
    should_merge_into_other_squad,
};
use super::party_lifecycle::on_party_updated;
use super::{
    build_daily_queue, goal_tag_for_queue, DailySquadPhase, DailySquadState, SquadAction,
    SquadEvent, SquadFsmConfig, SquadMetricEvent, SquadRole,
};

/// Core pure-functional FSM transition: `(state, event, cfg, data) -> (new_state, actions)`.
pub fn step(
    mut state: DailySquadState,
    event: SquadEvent,
    cfg: &SquadFsmConfig,
    data: &GameData,
) -> (DailySquadState, Vec<SquadAction>) {
    let mut actions = Vec::new();
    match event {
        SquadEvent::Start { now_ms } => {
            if state.phase == DailySquadPhase::Idle {
                state.phase = DailySquadPhase::AuditingQuotas;
                state.phase_entered_ms = now_ms;
            }
        }
        SquadEvent::QuotaSnapshot { quotas, current_map, now_ms } => {
            state.current_map = current_map;
            let mut q = build_daily_queue(&quotas, data, cfg);
            q.retain(|t| !state.skipped_activities.contains(&t.activity_id));
            state.planned_queue = q;
            on_quotas_refreshed(&mut state, cfg, now_ms, &mut actions);
        }
        SquadEvent::GlobalRecruitsReceived { recruits, known_agent_char_ids, now_ms } => {
            on_recruits_observed(&mut state, &recruits, &known_agent_char_ids, cfg, now_ms, &mut actions);
        }
        SquadEvent::WorldChatReceived {
            sender_char_id, message, recruit_card, is_known_agent, now_ms, ..
        } => {
            on_world_chat(
                &mut state,
                sender_char_id,
                &message,
                recruit_card.as_ref(),
                is_known_agent,
                cfg,
                now_ms,
                &mut actions,
            );
        }
        SquadEvent::PartyUpdated { snapshot, known_agent_char_ids, now_ms } => {
            on_party_updated(&mut state, snapshot, &known_agent_char_ids, cfg, now_ms, &mut actions);
        }
        SquadEvent::PartyInviteReceived { party_id, is_known_agent, now_ms, .. } => {
            let can_accept = state.active_party.is_none()
                && matches!(state.phase, DailySquadPhase::DecidingRole | DailySquadPhase::SeekerListening)
                && !state.rejected_party_ids.contains(&party_id);
            if can_accept {
                state.phase = DailySquadPhase::Gathering;
                state.role = SquadRole::Member;
                state.phase_entered_ms = now_ms;
                state.known_human_in_party = !is_known_agent;
                actions.push(SquadAction::RespondInvite { party_id, accept: true });
            } else {
                actions.push(SquadAction::RespondInvite { party_id, accept: false });
            }
        }
        SquadEvent::ActivityCompleted { activity_id, now_ms } => {
            on_activity_completed(&mut state, &activity_id, cfg, now_ms, &mut actions);
        }
        SquadEvent::ServerRejected { code, message, now_ms } => {
            on_server_rejected(&mut state, code, &message, cfg, now_ms, &mut actions);
        }
        SquadEvent::Tick { now_ms } => {
            on_tick(&mut state, cfg, now_ms, &mut actions);
        }
    }
    (state, actions)
}

fn on_quotas_refreshed(
    state: &mut DailySquadState,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    if state.planned_queue.is_empty() {
        state.phase = DailySquadPhase::Completed;
        state.phase_entered_ms = now_ms;
        return;
    }
    if matches!(state.phase, DailySquadPhase::Idle | DailySquadPhase::AuditingQuotas) {
        let has_team_task = state.planned_queue.iter().any(|t| t.min_party_size > 1);
        if !has_team_task && cfg.min_depart_size <= 1 {
            enter_solo_fallback(state, now_ms, false, actions);
        } else {
            enter_deciding_role(state, cfg, now_ms, actions);
        }
    } else if state.phase == DailySquadPhase::ExecutingQueue && state.role == SquadRole::Leader {
        maybe_drive_next_activity(state, cfg, now_ms, actions);
    } else if state.phase == DailySquadPhase::SoloFallback {
        maybe_drive_solo_activity(state, now_ms, actions);
    }
}

pub(crate) fn enter_deciding_role(
    state: &mut DailySquadState,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    state.phase = DailySquadPhase::DecidingRole;
    state.role = SquadRole::Undecided;
    state.phase_entered_ms = now_ms;
    state.applied_party_ids.clear();
    let jitter = deterministic_leader_jitter_ms(
        state.char_id,
        state.recruit_epoch,
        cfg.leader_jitter_max_ms,
        cfg.max_leader_ratio,
    );
    state.decide_promote_at_ms = now_ms.saturating_add(jitter);
    let primary = state.planned_queue.first().map(|t| t.activity_id.clone());
    actions.push(SquadAction::QueryGlobalRecruits { activity_id: primary });
    actions.push(SquadAction::ScheduleTimer { wake_at_ms: state.decide_promote_at_ms });
}

pub(crate) fn promote_to_leader(
    state: &mut DailySquadState,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    state.phase = DailySquadPhase::LeaderRecruiting;
    state.role = SquadRole::Leader;
    state.phase_entered_ms = now_ms;
    actions.push(SquadAction::CreateParty {
        goal_tag: goal_tag_for_queue(&state.planned_queue),
        auto_approve: true,
    });
    actions.push(SquadAction::ScheduleTimer {
        wake_at_ms: now_ms.saturating_add(cfg.fill_timeout_ms),
    });
}

fn on_recruits_observed(
    state: &mut DailySquadState,
    recruits: &[PartyRecruitCard],
    known_agent_char_ids: &[u64],
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    if matches!(state.phase, DailySquadPhase::DecidingRole | DailySquadPhase::SeekerListening)
        && state.active_party.is_none()
    {
        try_apply_best_card(state, recruits, known_agent_char_ids, cfg, now_ms, actions);
        return;
    }

    if matches!(state.phase, DailySquadPhase::LeaderRecruiting | DailySquadPhase::ReRecruiting)
        && state.role == SquadRole::Leader
    {
        if let Some(my_party) = state.active_party.clone() {
            if let Some(best) = recruits
                .iter()
                .filter(|c| should_merge_into_other_squad(&my_party, c, &state.planned_queue, now_ms))
                .max_by_key(|c| (c.current_size, std::cmp::Reverse(c.party_id)))
            {
                merge_into_other_party(state, best.party_id, my_party.members.len(), now_ms, actions);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn on_world_chat(
    state: &mut DailySquadState,
    sender_char_id: u64,
    message: &str,
    recruit_card: Option<&PartyRecruitCard>,
    is_known_agent: bool,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    if sender_char_id == state.char_id {
        return;
    }
    if let Some(card) = recruit_card {
        let known = if is_known_agent { vec![card.leader_char_id] } else { Vec::new() };
        on_recruits_observed(state, std::slice::from_ref(card), &known, cfg, now_ms, actions);
        return;
    }
    if !is_known_agent
        && matches!(state.phase, DailySquadPhase::DecidingRole | DailySquadPhase::SeekerListening)
        && state.active_party.is_none()
    {
        let parsed = parse_human_world_shout(message);
        if parsed.is_recruiting {
            if let Some(aid) = parsed.activity_ids.into_iter().find(|aid| {
                state.planned_queue.iter().any(|t| t.activity_id == *aid && t.remaining > 0)
            }) {
                actions.push(SquadAction::QueryGlobalRecruits { activity_id: Some(aid) });
            }
        }
    }
}

fn try_apply_best_card(
    state: &mut DailySquadState,
    recruits: &[PartyRecruitCard],
    known_agent_char_ids: &[u64],
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    let best = recruits
        .iter()
        .filter(|c| !state.applied_party_ids.contains(&c.party_id))
        .filter_map(|c| {
            let is_human = !known_agent_char_ids.contains(&c.leader_char_id);
            score_recruit_card(
                c,
                state.char_id,
                state.class_id,
                &state.planned_queue,
                &state.rejected_party_ids,
                is_human,
                cfg,
                now_ms,
            )
            .map(|sc| (sc, c))
        })
        .max_by_key(|(sc, c)| (*sc, c.current_size, std::cmp::Reverse(c.party_id)));

    if let Some((_, card)) = best {
        state.phase = DailySquadPhase::SeekerListening;
        state.role = SquadRole::Seeker;
        state.applied_party_ids.push(card.party_id);
        actions.push(SquadAction::ApplyToParty { party_id: card.party_id });
        actions.push(SquadAction::ScheduleTimer { wake_at_ms: now_ms.saturating_add(3_000) });
    }
}

fn merge_into_other_party(
    state: &mut DailySquadState,
    target_party_id: u64,
    my_size: usize,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    actions.push(if my_size <= 1 {
        SquadAction::DisbandParty
    } else {
        SquadAction::LeaveParty
    });
    state.active_party = None;
    state.formation_applied = false;
    state.phase = DailySquadPhase::SeekerListening;
    state.role = SquadRole::Seeker;
    state.phase_entered_ms = now_ms;
    state.applied_party_ids.push(target_party_id);
    actions.push(SquadAction::ApplyToParty { party_id: target_party_id });
    actions.push(SquadAction::EmitMetric(SquadMetricEvent::SmallSquadMerged));
}
