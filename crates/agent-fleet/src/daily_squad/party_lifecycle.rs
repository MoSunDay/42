//! Pure party-snapshot synchronization, auto-formation compilation, World recruit
//! broadcasting, leader handover, and offline-slot grace tracking.

use game_data::{ClassId, GameData};
use shared_proto::{ClientMsg, PartyGoalTag, PartyMemberStatus, PartySnapshot};

use crate::party_coord::{
    build_party_squad_plan, compile_leader_formation_commands, FleetPartyArchetype,
};

use super::execution::maybe_drive_next_activity;
use super::matcher::compute_needed_classes;
use super::state_machine::enter_deciding_role;
use super::templates::{activity_zh_name, render_party_notice, render_world_recruit_shout};
use super::{
    goal_tag_for_queue, DailySquadPhase, DailySquadState, DailyTaskItem, SquadAction,
    SquadFsmConfig, SquadMetricEvent, SquadRole,
};

/// Pure helper compiling leader 5×3 formation & balanced `ClassicMixed` 5-effect messages.
pub fn compile_formation_for_members(
    data: &GameData,
    preset_id: &str,
    goal_tag: PartyGoalTag,
    members: &[(u64, ClassId)],
) -> Vec<ClientMsg> {
    let plan = build_party_squad_plan(
        data,
        "仙盟日常队",
        goal_tag,
        preset_id,
        members,
        FleetPartyArchetype::ClassicMixed,
    );
    compile_leader_formation_commands(&plan)
}

pub(crate) fn on_party_updated(
    state: &mut DailySquadState,
    snapshot: Option<PartySnapshot>,
    known_agent_char_ids: &[u64],
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    let Some(snap) = snapshot else {
        state.active_party = None;
        state.formation_applied = false;
        state.member_offline_since_ms.clear();
        state.known_human_in_party = false;
        if !matches!(
            state.phase,
            DailySquadPhase::Completed | DailySquadPhase::SoloFallback | DailySquadPhase::SeekerListening
        ) {
            state.recruit_epoch = state.recruit_epoch.saturating_add(1);
            enter_deciding_role(state, cfg, now_ms, actions);
        }
        return;
    };

    let prev_role = state.role;
    let is_leader = snap.leader_char_id == state.char_id;
    state.known_human_in_party = snap
        .members
        .iter()
        .any(|m| m.char_id != state.char_id && !known_agent_char_ids.contains(&m.char_id));
    state.active_party = Some(snap.clone());

    if is_leader {
        if prev_role == SquadRole::Member {
            state.role = SquadRole::Leader;
            state.formation_applied = false;
            actions.push(SquadAction::EmitMetric(SquadMetricEvent::LeaderHandover));
            let next_name = state
                .planned_queue
                .first()
                .map(|t| activity_zh_name(&t.activity_id))
                .unwrap_or("日常");
            actions.push(SquadAction::SendPartyChat {
                message: render_party_notice("handover", next_name),
            });
        } else {
            state.role = SquadRole::Leader;
        }

        sync_offline_tracker(state, &snap, now_ms);

        let mut free_slots = usize::from(cfg.target_party_size).saturating_sub(snap.members.len());
        for applicant in &snap.pending_applications {
            if free_slots == 0 {
                break;
            }
            actions.push(SquadAction::ApproveApplication {
                char_id: applicant.char_id,
                accept: true,
            });
            free_slots -= 1;
        }

        let target = usize::from(cfg.target_party_size.min(5));
        let min_req = required_members_for_head(&state.planned_queue, cfg);
        let ready_count = count_ready_members(&snap);

        if matches!(
            state.phase,
            DailySquadPhase::LeaderRecruiting
                | DailySquadPhase::ReRecruiting
                | DailySquadPhase::Gathering
                | DailySquadPhase::DecidingRole
        ) {
            if ready_count >= target {
                depart_to_execute(state, &snap, cfg, now_ms, actions);
            } else {
                if !matches!(
                    state.phase,
                    DailySquadPhase::LeaderRecruiting | DailySquadPhase::ReRecruiting
                ) {
                    state.phase = DailySquadPhase::LeaderRecruiting;
                    state.phase_entered_ms = now_ms;
                }
                maybe_post_world_recruit(state, &snap, cfg, now_ms, actions);
            }
        } else if state.phase == DailySquadPhase::ExecutingQueue {
            if ready_count < min_req && !snap.in_battle {
                state.phase = DailySquadPhase::ReRecruiting;
                state.phase_entered_ms = now_ms;
                actions.push(SquadAction::EmitMetric(SquadMetricEvent::ReRecruitTriggered));
                maybe_post_world_recruit(state, &snap, cfg, now_ms, actions);
            } else {
                maybe_drive_next_activity(state, cfg, now_ms, actions);
            }
        }
    } else {
        state.role = SquadRole::Member;
        if matches!(
            state.phase,
            DailySquadPhase::DecidingRole
                | DailySquadPhase::SeekerListening
                | DailySquadPhase::LeaderRecruiting
        ) {
            state.phase = DailySquadPhase::Gathering;
            state.phase_entered_ms = now_ms;
        }
        if let Some(me) = snap.members.iter().find(|m| m.char_id == state.char_id) {
            if me.status == PartyMemberStatus::Away && !snap.in_battle {
                actions.push(SquadAction::ReturnToParty);
            }
        }
    }
}

pub(crate) fn count_ready_members(snap: &PartySnapshot) -> usize {
    snap.members
        .iter()
        .filter(|m| matches!(m.status, PartyMemberStatus::Leader | PartyMemberStatus::Following))
        .count()
}

pub(crate) fn sync_offline_tracker(state: &mut DailySquadState, snap: &PartySnapshot, now_ms: i64) {
    let active_ids: Vec<u64> = snap.members.iter().map(|m| m.char_id).collect();
    state.member_offline_since_ms.retain(|cid, _| active_ids.contains(cid));
    for m in &snap.members {
        if m.char_id == state.char_id {
            continue;
        }
        if matches!(m.status, PartyMemberStatus::Offline | PartyMemberStatus::Away) {
            state.member_offline_since_ms.entry(m.char_id).or_insert(now_ms);
        } else {
            state.member_offline_since_ms.remove(&m.char_id);
        }
    }
}

pub(crate) fn depart_to_execute(
    state: &mut DailySquadState,
    snap: &PartySnapshot,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    let fill_ms = now_ms.saturating_sub(state.phase_entered_ms).max(0) as u64;
    state.phase = DailySquadPhase::ExecutingQueue;
    state.phase_entered_ms = now_ms;
    actions.push(SquadAction::EmitMetric(SquadMetricEvent::PartyFormed {
        fill_ms,
        human_mixed: state.known_human_in_party,
    }));
    ensure_formation_configured(state, snap, cfg, actions);
    let next_name = state
        .planned_queue
        .first()
        .map(|t| activity_zh_name(&t.activity_id))
        .unwrap_or("仙盟日常");
    actions.push(SquadAction::SendPartyChat {
        message: render_party_notice("depart", next_name),
    });
    maybe_drive_next_activity(state, cfg, now_ms, actions);
}

pub(crate) fn ensure_formation_configured(
    state: &mut DailySquadState,
    snap: &PartySnapshot,
    cfg: &SquadFsmConfig,
    actions: &mut Vec<SquadAction>,
) {
    if state.formation_applied {
        return;
    }
    let members: Vec<(u64, ClassId)> = snap.members.iter().map(|m| (m.char_id, m.class_id)).collect();
    actions.push(SquadAction::ConfigureFormation {
        preset_id: cfg.formation_preset_id.clone(),
        goal_tag: goal_tag_for_queue(&state.planned_queue),
        members,
    });
    state.formation_applied = true;
}

pub(crate) fn maybe_post_world_recruit(
    state: &mut DailySquadState,
    snap: &PartySnapshot,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    let cooldown = cfg.shout_cooldown_ms.max(15_000);
    if now_ms.saturating_sub(state.last_shout_ms) < cooldown {
        actions.push(SquadAction::ScheduleTimer {
            wake_at_ms: state.last_shout_ms.saturating_add(cooldown),
        });
        return;
    }
    let activity_ids: Vec<String> = state
        .planned_queue
        .iter()
        .take(4)
        .map(|t| t.activity_id.clone())
        .collect();
    if activity_ids.is_empty() {
        return;
    }
    let members: Vec<(u64, ClassId)> = snap.members.iter().map(|m| (m.char_id, m.class_id)).collect();
    let needed = compute_needed_classes(&members);
    let msg = render_world_recruit_shout(
        &state.name,
        state.class_id,
        &activity_ids,
        &needed,
        snap.members.len() as u8,
        cfg.target_party_size.min(5),
        state.shout_seq,
    );
    state.last_shout_ms = now_ms;
    state.shout_seq = state.shout_seq.saturating_add(1);
    actions.push(SquadAction::PostWorldRecruit {
        activity_ids,
        needed_classes: needed,
        min_members: required_members_for_head(&state.planned_queue, cfg) as u8,
        message: msg,
    });
    actions.push(SquadAction::EmitMetric(SquadMetricEvent::WorldShoutSent));
    actions.push(SquadAction::ScheduleTimer {
        wake_at_ms: now_ms.saturating_add(cooldown),
    });
}

pub(crate) fn kick_stale_offline_members(
    state: &mut DailySquadState,
    cfg: &SquadFsmConfig,
    now_ms: i64,
    actions: &mut Vec<SquadAction>,
) {
    let to_kick: Vec<u64> = state
        .member_offline_since_ms
        .iter()
        .filter(|(_, &since)| now_ms.saturating_sub(since) >= cfg.offline_kick_grace_ms)
        .map(|(&cid, _)| cid)
        .collect();
    for cid in to_kick {
        state.member_offline_since_ms.remove(&cid);
        actions.push(SquadAction::KickMember { char_id: cid });
    }
}

pub(crate) fn required_members_for_head(queue: &[DailyTaskItem], cfg: &SquadFsmConfig) -> usize {
    let head_min = queue.first().map_or(1, |t| t.min_party_size);
    usize::from(head_min.max(cfg.min_depart_size.min(5)))
}
