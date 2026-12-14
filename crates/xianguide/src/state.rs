//! Immutable newbie-guide progress state and pure DAG state transition functions.
//!
//! Guarantees 100% deterministic progression, out-of-order completion auto-backfill
//! (`pre_satisfied_steps` -> `completed_steps` once prerequisites unlock), idempotent
//! reward claiming, veteran skip, and chapter replay boundaries.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::GuideError;
use crate::matcher::{event_matches_predicate, predicate_key, step_predicates_satisfied};
use crate::ports::{
    GuideAuditEvent, GuideDomainEvent, GuideMode, GuideRewardOutcome, GuideTransitionOutcome,
    StepStatus,
};
use crate::spec::{find_chapter, find_step, ordered_step_ids, validate_guide_spec, GuideSpec};

/// Immutable persisted state of one character's newbie guide progression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideProgressState {
    pub guide_schema_version: u32,
    pub mode: GuideMode,
    pub current_step_id: Option<String>,
    pub replay_chapter_id: Option<String>,
    /// Satisfied individual predicate keys (`<step_id>#p<idx>`), even for locked steps.
    pub satisfied_predicates: BTreeSet<String>,
    /// Steps whose own predicates were already satisfied while prerequisites were still locked.
    pub pre_satisfied_steps: BTreeSet<String>,
    /// Steps that have met prerequisites AND completed all predicates (ready to claim or claimed).
    pub completed_steps: BTreeSet<String>,
    /// Steps whose rewards have already been claimed (strictly idempotent).
    pub claimed_steps: BTreeSet<String>,
    /// Steps whose primary starter kit has already been granted (strictly once per char).
    pub claimed_kits: BTreeSet<String>,
    /// Passed quiz IDs.
    pub passed_quizzes: BTreeSet<String>,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
    pub graduated_at_ms: Option<i64>,
}

/// Construct a deterministic initial [`GuideProgressState`] for a character.
pub fn init_guide_state(
    spec: &GuideSpec,
    mode: GuideMode,
    now_ms: i64,
) -> Result<GuideProgressState, GuideError> {
    validate_guide_spec(spec)?;
    let mut state = GuideProgressState {
        guide_schema_version: spec.schema_version,
        mode,
        current_step_id: None,
        replay_chapter_id: None,
        satisfied_predicates: BTreeSet::new(),
        pre_satisfied_steps: BTreeSet::new(),
        completed_steps: BTreeSet::new(),
        claimed_steps: BTreeSet::new(),
        claimed_kits: BTreeSet::new(),
        passed_quizzes: BTreeSet::new(),
        started_at_ms: now_ms,
        updated_at_ms: now_ms,
        graduated_at_ms: None,
    };
    state.current_step_id = next_actionable_step(spec, &state);
    Ok(state)
}

/// Check whether all prerequisite steps of `step_id` are already completed.
pub fn prereqs_completed(spec: &GuideSpec, state: &GuideProgressState, step_id: &str) -> bool {
    find_step(spec, step_id).is_some_and(|step| {
        step.prereq_step_ids
            .iter()
            .all(|pre| state.completed_steps.contains(pre))
    })
}

/// Compute the current [`StepStatus`] of a single step.
pub fn step_status(spec: &GuideSpec, state: &GuideProgressState, step_id: &str) -> StepStatus {
    if state.claimed_steps.contains(step_id) {
        StepStatus::Claimed
    } else if state.completed_steps.contains(step_id) {
        StepStatus::CompletedUnclaimed
    } else if prereqs_completed(spec, state, step_id) {
        StepStatus::Unlocked
    } else {
        StepStatus::Locked
    }
}

/// Return the next canonical step that is either `CompletedUnclaimed` or `Unlocked`.
pub fn next_actionable_step(spec: &GuideSpec, state: &GuideProgressState) -> Option<String> {
    if matches!(state.mode, GuideMode::Skipped | GuideMode::Graduated)
        && state.replay_chapter_id.is_none()
    {
        return None;
    }

    let ordered = ordered_step_ids(spec);
    let chapter_filter = state.replay_chapter_id.as_deref();

    let candidates: Vec<&String> = ordered
        .iter()
        .filter(|sid| {
            chapter_filter.is_none_or(|cid| {
                find_step(spec, sid).is_some_and(|step| step.chapter_id == cid)
            })
        })
        .collect();

    // Prioritize claiming a freshly completed step, then the earliest unlocked incomplete step.
    if let Some(sid) = candidates
        .iter()
        .find(|sid| step_status(spec, state, sid) == StepStatus::CompletedUnclaimed)
    {
        return Some((*sid).clone());
    }
    candidates
        .iter()
        .find(|sid| step_status(spec, state, sid) == StepStatus::Unlocked)
        .map(|sid| (*sid).clone())
}

/// Compute `(completed_count, total_count)` for a single chapter.
pub fn chapter_progress(
    spec: &GuideSpec,
    state: &GuideProgressState,
    chapter_id: &str,
) -> (usize, usize) {
    let chapter_steps: Vec<&str> = spec
        .steps
        .iter()
        .filter(|s| s.chapter_id == chapter_id)
        .map(|s| s.id.as_str())
        .collect();
    let done = chapter_steps
        .iter()
        .filter(|&&sid| state.completed_steps.contains(sid))
        .count();
    (done, chapter_steps.len())
}

/// Purely advance guide state given an authoritative [`GuideDomainEvent`].
///
/// Out-of-order completion auto-backfill:
/// - Even if a step's prerequisites are not yet completed, satisfying all of its predicates
///   records it in `pre_satisfied_steps`.
/// - Once its prerequisites complete, fixed-point reconciliation promotes any pre-satisfied
///   step immediately to `completed_steps` (ready to claim reward) in deterministic order.
pub fn evaluate_domain_event(
    spec: &GuideSpec,
    state: &GuideProgressState,
    event: &GuideDomainEvent,
    now_ms: i64,
) -> Result<GuideTransitionOutcome, GuideError> {
    let mut next = state.clone();
    next.updated_at_ms = now_ms;

    if let GuideDomainEvent::QuizPassed { quiz_id } = event {
        next.passed_quizzes.insert(quiz_id.clone());
    }

    // Skipped mode without an active chapter replay ignores live progression until resumed/replayed.
    if next.mode == GuideMode::Skipped && next.replay_chapter_id.is_none() {
        return Ok(GuideTransitionOutcome {
            active_step_id: None,
            next_state: next,
            pre_satisfied_steps: Vec::new(),
            newly_completed_steps: Vec::new(),
            unlocked_steps: Vec::new(),
            graduated_now: false,
            audit_events: Vec::new(),
        });
    }

    let ordered = ordered_step_ids(spec);
    let unlocked_before: BTreeSet<String> = ordered
        .iter()
        .filter(|sid| step_status(spec, state, sid) == StepStatus::Unlocked)
        .cloned()
        .collect();

    let mut pre_satisfied_now = Vec::new();
    let mut audit_events = Vec::new();

    for sid in &ordered {
        let Some(step) = find_step(spec, sid) else {
            continue;
        };
        if next.completed_steps.contains(sid) {
            continue;
        }
        for (idx, pred) in step.predicates.iter().enumerate() {
            if event_matches_predicate(pred, event) {
                next.satisfied_predicates.insert(predicate_key(sid, idx));
            }
        }
        if step_predicates_satisfied(step, &next.satisfied_predicates)
            && !prereqs_completed(spec, &next, sid)
            && next.pre_satisfied_steps.insert(sid.clone())
        {
            pre_satisfied_now.push(sid.clone());
            audit_events.push(GuideAuditEvent {
                step_id: sid.clone(),
                event_kind: "step_pre_satisfied".into(),
                timestamp_ms: now_ms,
            });
        }
    }

    // Fixed-point DAG promotion: newly satisfied steps and cascaded pre-satisfied steps.
    let mut newly_completed = Vec::new();
    loop {
        let mut progressed = false;
        for sid in &ordered {
            if next.completed_steps.contains(sid) {
                continue;
            }
            let Some(step) = find_step(spec, sid) else {
                continue;
            };
            let is_ready = prereqs_completed(spec, &next, sid)
                && (next.pre_satisfied_steps.contains(sid)
                    || step_predicates_satisfied(step, &next.satisfied_predicates));
            if is_ready {
                let was_pre = next.pre_satisfied_steps.remove(sid);
                next.completed_steps.insert(sid.clone());
                newly_completed.push(sid.clone());
                audit_events.push(GuideAuditEvent {
                    step_id: sid.clone(),
                    event_kind: if was_pre {
                        "step_backfilled_completed".into()
                    } else {
                        "step_completed".into()
                    },
                    timestamp_ms: now_ms,
                });
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }

    let unlocked_steps: Vec<String> = ordered
        .iter()
        .filter(|sid| {
            !unlocked_before.contains(*sid) && step_status(spec, &next, sid) == StepStatus::Unlocked
        })
        .cloned()
        .collect();

    let all_done = ordered.iter().all(|sid| next.completed_steps.contains(sid));
    let graduated_now = all_done && next.mode != GuideMode::Graduated;
    if graduated_now {
        next.mode = GuideMode::Graduated;
        next.graduated_at_ms = Some(now_ms);
        next.replay_chapter_id = None;
        audit_events.push(GuideAuditEvent {
            step_id: ordered.last().cloned().unwrap_or_default(),
            event_kind: "guide_graduated".into(),
            timestamp_ms: now_ms,
        });
    }

    next.current_step_id = next_actionable_step(spec, &next);

    Ok(GuideTransitionOutcome {
        active_step_id: next.current_step_id.clone(),
        next_state: next,
        pre_satisfied_steps: pre_satisfied_now,
        newly_completed_steps: newly_completed,
        unlocked_steps,
        graduated_now,
        audit_events,
    })
}

/// Idempotently claim rewards for a completed step.
pub fn claim_step_reward(
    spec: &GuideSpec,
    state: &GuideProgressState,
    step_id: &str,
    now_ms: i64,
) -> Result<GuideRewardOutcome, GuideError> {
    let step = find_step(spec, step_id).ok_or_else(|| GuideError::UnknownStep(step_id.into()))?;
    if state.claimed_steps.contains(step_id) {
        return Err(GuideError::RewardAlreadyClaimed(step_id.into()));
    }
    if !state.completed_steps.contains(step_id) {
        return Err(GuideError::StepNotCompleted(step_id.into()));
    }

    let mut next = state.clone();
    next.claimed_steps.insert(step_id.into());
    next.updated_at_ms = now_ms;
    next.current_step_id = next_actionable_step(spec, &next);

    Ok(GuideRewardOutcome {
        next_state: next,
        step_id: step.id.clone(),
        granted_items: step.reward_items.clone(),
        granted_silver: step.reward_silver,
        audit_event: GuideAuditEvent {
            step_id: step.id.clone(),
            event_kind: "reward_claimed".into(),
            timestamp_ms: now_ms,
        },
    })
}

/// Allow experienced players to skip active guidance with explicit confirmation.
pub fn skip_guide(
    state: &GuideProgressState,
    confirmed: bool,
    now_ms: i64,
) -> Result<GuideProgressState, GuideError> {
    if !confirmed {
        return Err(GuideError::SkipConfirmationRequired);
    }
    if state.mode == GuideMode::Skipped {
        return Err(GuideError::GuideAlreadySkipped);
    }
    if state.mode == GuideMode::Graduated {
        return Err(GuideError::GuideAlreadyGraduated);
    }
    let mut next = state.clone();
    next.mode = GuideMode::Skipped;
    next.current_step_id = None;
    next.replay_chapter_id = None;
    next.updated_at_ms = now_ms;
    Ok(next)
}

/// Enter review/replay mode for any chapter that is already unlocked, completed, or when skipped/graduated.
pub fn replay_chapter(
    spec: &GuideSpec,
    state: &GuideProgressState,
    chapter_id: &str,
    now_ms: i64,
) -> Result<GuideProgressState, GuideError> {
    if find_chapter(spec, chapter_id).is_none() {
        return Err(GuideError::UnknownChapter(chapter_id.into()));
    }
    let has_accessible_step = spec
        .steps
        .iter()
        .filter(|s| s.chapter_id == chapter_id)
        .any(|s| step_status(spec, state, &s.id) != StepStatus::Locked);

    let replay_allowed = matches!(
        state.mode,
        GuideMode::Skipped | GuideMode::Graduated | GuideMode::OptionalBanner
    ) || has_accessible_step;

    if !replay_allowed {
        return Err(GuideError::ChapterNotReplayable(chapter_id.into()));
    }

    let mut next = state.clone();
    next.replay_chapter_id = Some(chapter_id.into());
    next.updated_at_ms = now_ms;
    next.current_step_id = ordered_step_ids(spec)
        .into_iter()
        .find(|sid| find_step(spec, sid).is_some_and(|s| s.chapter_id == chapter_id));
    Ok(next)
}
