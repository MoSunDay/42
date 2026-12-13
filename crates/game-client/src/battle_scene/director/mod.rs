//! Pure-functional unified-clock `BattleActionDirector` driving `ActionSequence` playback.
//!
//! Advances one compiled `ActionSequence` at a time through 6 deterministic phases
//! (`Windup -> Approach -> ImpactBeats -> ReactionSubBeats -> Recovery -> InterActionBeat`),
//! guaranteeing zero action overlap, exact MengHuan/ShenWu casting cadence, and 100% event emission.

mod schedule;
mod step_cues;
mod timing;

pub use schedule::{ScheduledReactionOffset, MELEE_HIT_FRAME_DELAY_SEC};
pub use timing::*;

use shared_proto::{BattleEvent, UnitRef};

use super::choreo_compiler::{
    ActionSequence, ActionSequenceKind, ImpactBeat, ReactionSubBeat,
};
use step_cues::{emit_due_cues_for_active, flush_unfired_for_active};

/// One scheduled sequence paired with its precomputed `1.0x` MengHuan/ShenWu timing profile.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledSequence {
    pub sequence: ActionSequence,
    pub profile: ActionTimingProfile,
    pub total_duration_sec: f32,
}

/// Deterministic cues emitted by `step_director` at exact phase & beat timestamps.
#[derive(Debug, Clone, PartialEq)]
pub enum DirectorCue {
    SequenceStarted {
        seq_index: usize,
        kind: ActionSequenceKind,
        actor: Option<UnitRef>,
        total_duration_sec: f32,
        preamble_events: Vec<BattleEvent>,
    },
    PhaseEntered {
        seq_index: usize,
        phase: ActionPhase,
        phase_duration_sec: f32,
    },
    MagicComboCallout {
        seq_index: usize,
        actor: Option<UnitRef>,
    },
    /// Fired `MELEE_HIT_FRAME_DELAY_SEC` before a melee `ImpactBeatTriggered` so the `attack` clip
    /// begins at Frame 0 and reaches its peak HitFrame (Frame 3) on the exact damage frame!
    MeleeSwingStarted {
        seq_index: usize,
        beat_index: usize,
        actor: Option<UnitRef>,
        target: UnitRef,
        strike_index: u8,
        swing_duration_sec: f32,
    },
    ImpactBeatTriggered {
        seq_index: usize,
        beat_index: usize,
        beat: ImpactBeat,
        inline_reactions: Vec<ReactionSubBeat>,
    },
    ReactionSubBeatTriggered {
        seq_index: usize,
        beat_index: usize,
        reaction_index: usize,
        reaction: ReactionSubBeat,
    },
    SequenceTrailing {
        seq_index: usize,
        trailing_events: Vec<BattleEvent>,
    },
    SequenceCompleted {
        seq_index: usize,
    },
    TurnPlaybackFinished,
}

/// Immutable cursor tracking active sequence playback progress without hidden OOP mutation.
#[derive(Debug, Clone, PartialEq)]
pub struct DirectorState {
    pub sequences: Vec<ScheduledSequence>,
    pub speed_preset: PlaybackSpeedPreset,
    pub active_idx: usize,
    pub seq_elapsed_sec: f32,
    pub started_active: bool,
    pub last_phase: Option<ActionPhase>,
    pub combo_callout_fired: bool,
    pub trailing_fired: bool,
    pub fired_swings: Vec<bool>,
    pub fired_beats: Vec<bool>,
    pub fired_reactions: Vec<bool>,
    pub finished: bool,
}

/// Construct a fresh immutable `DirectorState` from compiled `ActionSequence` packets.
pub fn create_director_state(
    sequences: Vec<ActionSequence>,
    speed_preset: PlaybackSpeedPreset,
) -> DirectorState {
    let scheduled: Vec<ScheduledSequence> = sequences
        .into_iter()
        .map(|sequence| {
            let profile = compute_timing_profile(&sequence);
            let total_duration_sec = profile_total_sec(&profile);
            ScheduledSequence {
                sequence,
                profile,
                total_duration_sec,
            }
        })
        .collect();
    let empty = scheduled.is_empty();
    let (fired_swings, fired_beats, fired_reactions) = init_flags_for(scheduled.first());
    DirectorState {
        sequences: scheduled,
        speed_preset,
        active_idx: 0,
        seq_elapsed_sec: 0.0,
        started_active: false,
        last_phase: None,
        combo_callout_fired: false,
        trailing_fired: false,
        fired_swings,
        fired_beats,
        fired_reactions,
        finished: empty,
    }
}

/// Update the player's playback speed preset functionally (returns new `DirectorState`).
pub fn with_speed_preset(mut state: DirectorState, speed_preset: PlaybackSpeedPreset) -> DirectorState {
    state.speed_preset = speed_preset;
    state
}

/// Pure total `1.0x` duration across all scheduled sequences in the turn.
pub fn director_total_base_duration_sec(state: &DirectorState) -> f32 {
    state.sequences.iter().map(|s| s.total_duration_sec).sum()
}

/// Pure effective total turn duration accounting for `speed_preset` and PVP `1.0x` lock.
pub fn director_effective_duration_sec(state: &DirectorState, is_pvp: bool) -> f32 {
    let mult = effective_speed_multiplier(state.speed_preset, is_pvp).max(0.1);
    director_total_base_duration_sec(state) / mult
}

/// Inspect the currently animating `ScheduledSequence`, if any.
pub fn director_active_sequence(state: &DirectorState) -> Option<&ScheduledSequence> {
    if state.finished {
        None
    } else {
        state.sequences.get(state.active_idx)
    }
}

/// Inspect the currently active `ActionPhase`, if playback is running.
pub fn director_active_phase(state: &DirectorState) -> Option<ActionPhase> {
    let cur = director_active_sequence(state)?;
    Some(resolve_phase_at(&cur.profile, state.seq_elapsed_sec))
}

/// Return `(1-based current action ordinal, total action sequences)` excluding turn banners.
pub fn director_action_progress(state: &DirectorState) -> (usize, usize) {
    let is_unit_action = |s: &ScheduledSequence| {
        !matches!(
            s.sequence.kind,
            ActionSequenceKind::TurnBanner { .. }
                | ActionSequenceKind::EndOfTurnGroup { .. }
                | ActionSequenceKind::StanceOrRetreat { is_retreat: false, .. }
        )
    };
    let total = state.sequences.iter().filter(|s| is_unit_action(s)).count();
    if total == 0 {
        return (0, 0);
    }
    let done_or_cur = state
        .sequences
        .iter()
        .take((state.active_idx + 1).min(state.sequences.len()))
        .filter(|s| is_unit_action(s))
        .count();
    (done_or_cur.min(total), total)
}

/// Pure clock step: advances `DirectorState` by `dt_sec` and returns `(next_state, cues)`.
/// Guarantees strict sequential non-overlapping playback and 100% event emission regardless of `dt_sec`.
pub fn step_director(
    mut state: DirectorState,
    dt_sec: f32,
    is_pvp: bool,
) -> (DirectorState, Vec<DirectorCue>) {
    let mut cues = Vec::new();
    if state.finished {
        return (state, cues);
    }

    let mult = effective_speed_multiplier(state.speed_preset, is_pvp);
    let mut rem_scaled_dt = dt_sec.max(0.0) * mult;

    loop {
        let Some(cur) = state.sequences.get(state.active_idx).cloned() else {
            state.finished = true;
            cues.push(DirectorCue::TurnPlaybackFinished);
            break;
        };

        if !state.started_active {
            state.started_active = true;
            cues.push(DirectorCue::SequenceStarted {
                seq_index: cur.sequence.seq_index,
                kind: cur.sequence.kind.clone(),
                actor: cur.sequence.actor,
                total_duration_sec: cur.total_duration_sec,
                preamble_events: cur.sequence.preamble_events.clone(),
            });
        }

        let seq_rem = (cur.total_duration_sec - state.seq_elapsed_sec).max(0.0);
        let step_here = rem_scaled_dt.min(seq_rem);
        state.seq_elapsed_sec += step_here;
        rem_scaled_dt = (rem_scaled_dt - step_here).max(0.0);

        emit_due_cues_for_active(&mut state, &cur, &mut cues);

        if state.seq_elapsed_sec + 1e-6 >= cur.total_duration_sec {
            flush_unfired_for_active(&mut state, &cur, &mut cues);
            cues.push(DirectorCue::SequenceCompleted {
                seq_index: cur.sequence.seq_index,
            });
            state.active_idx += 1;
            state.seq_elapsed_sec = 0.0;
            state.started_active = false;
            state.last_phase = None;
            state.combo_callout_fired = false;
            state.trailing_fired = false;
            if state.active_idx >= state.sequences.len() {
                state.finished = true;
                state.fired_swings.clear();
                state.fired_beats.clear();
                state.fired_reactions.clear();
                cues.push(DirectorCue::TurnPlaybackFinished);
                break;
            }
            let (fs, fb, fr) = init_flags_for(state.sequences.get(state.active_idx));
            state.fired_swings = fs;
            state.fired_beats = fb;
            state.fired_reactions = fr;
            if rem_scaled_dt <= 1e-6 {
                break;
            }
        } else {
            break;
        }
    }

    (state, cues)
}

fn init_flags_for(seq_opt: Option<&ScheduledSequence>) -> (Vec<bool>, Vec<bool>, Vec<bool>) {
    match seq_opt {
        Some(s) => (
            vec![false; s.profile.swing_offsets_sec.len()],
            vec![false; s.sequence.impact_beats.len()],
            vec![false; s.profile.reaction_offsets.len()],
        ),
        None => (Vec::new(), Vec::new(), Vec::new()),
    }
}
