//! Pure cue-emission & end-of-sequence flush helpers for `BattleActionDirector`.

use super::super::choreo_compiler::{ReactionKind, ReactionSubBeat};
use super::{phase_bounds, resolve_phase_at, ActionPhase, DirectorCue, DirectorState, ScheduledSequence};

pub(super) fn is_inline_reaction(kind: ReactionKind) -> bool {
    matches!(
        kind,
        ReactionKind::ProtectorShare | ReactionKind::ShieldOrResource | ReactionKind::StatusChange
    )
}

pub(super) fn emit_due_cues_for_active(
    state: &mut DirectorState,
    cur: &ScheduledSequence,
    cues: &mut Vec<DirectorCue>,
) {
    let phase = resolve_phase_at(&cur.profile, state.seq_elapsed_sec);
    if state.last_phase != Some(phase) {
        let (p_start, p_end) = phase_bounds(&cur.profile, phase);
        state.last_phase = Some(phase);
        cues.push(DirectorCue::PhaseEntered {
            seq_index: cur.sequence.seq_index,
            phase,
            phase_duration_sec: (p_end - p_start).max(0.0),
        });
    }

    let (impact_start, _) = phase_bounds(&cur.profile, ActionPhase::ImpactBeats);
    if state.seq_elapsed_sec + 1e-6 >= impact_start {
        let impact_elapsed = (state.seq_elapsed_sec - impact_start).max(0.0);
        if let Some(combo_t) = cur.profile.magic_combo_callout_offset_sec {
            if !state.combo_callout_fired && impact_elapsed + 1e-6 >= combo_t {
                state.combo_callout_fired = true;
                cues.push(DirectorCue::MagicComboCallout {
                    seq_index: cur.sequence.seq_index,
                    actor: cur.sequence.actor,
                });
            }
        }
        for (si, &swing_off) in cur.profile.swing_offsets_sec.iter().enumerate() {
            if !state.fired_swings.get(si).copied().unwrap_or(true)
                && impact_elapsed + 1e-6 >= swing_off
            {
                state.fired_swings[si] = true;
                if let Some(beat) = cur.sequence.impact_beats.get(si) {
                    let next_swing = cur
                        .profile
                        .swing_offsets_sec
                        .get(si + 1)
                        .copied()
                        .unwrap_or(cur.profile.impact_window_sec);
                    let swing_duration_sec = (next_swing - swing_off).clamp(0.36, 0.62);
                    cues.push(DirectorCue::MeleeSwingStarted {
                        seq_index: cur.sequence.seq_index,
                        beat_index: si,
                        actor: cur.sequence.actor,
                        target: beat.target,
                        strike_index: beat.strike_index,
                        swing_duration_sec,
                    });
                }
            }
        }
        for (bi, &offset) in cur.profile.beat_offsets_sec.iter().enumerate() {
            if !state.fired_beats.get(bi).copied().unwrap_or(true)
                && impact_elapsed + 1e-6 >= offset
            {
                state.fired_beats[bi] = true;
                let beat = cur.sequence.impact_beats[bi].clone();
                let inline_reactions: Vec<ReactionSubBeat> = beat
                    .reactions
                    .iter()
                    .filter(|r| is_inline_reaction(r.kind))
                    .cloned()
                    .collect();
                cues.push(DirectorCue::ImpactBeatTriggered {
                    seq_index: cur.sequence.seq_index,
                    beat_index: bi,
                    beat,
                    inline_reactions,
                });
            }
        }
    }

    let (react_start, _) = phase_bounds(&cur.profile, ActionPhase::ReactionSubBeats);
    if state.seq_elapsed_sec + 1e-6 >= react_start {
        let react_elapsed = (state.seq_elapsed_sec - react_start).max(0.0);
        for (idx, sched) in cur.profile.reaction_offsets.iter().enumerate() {
            if !state.fired_reactions.get(idx).copied().unwrap_or(true)
                && react_elapsed + 1e-6 >= sched.offset_sec
            {
                state.fired_reactions[idx] = true;
                let reaction =
                    cur.sequence.impact_beats[sched.beat_index].reactions[sched.reaction_index].clone();
                cues.push(DirectorCue::ReactionSubBeatTriggered {
                    seq_index: cur.sequence.seq_index,
                    beat_index: sched.beat_index,
                    reaction_index: sched.reaction_index,
                    reaction,
                });
            }
        }
    }

    let (rec_start, _) = phase_bounds(&cur.profile, ActionPhase::Recovery);
    if !state.trailing_fired && state.seq_elapsed_sec + 1e-6 >= rec_start {
        state.trailing_fired = true;
        if !cur.sequence.trailing_events.is_empty() {
            cues.push(DirectorCue::SequenceTrailing {
                seq_index: cur.sequence.seq_index,
                trailing_events: cur.sequence.trailing_events.clone(),
            });
        }
    }
}

pub(super) fn flush_unfired_for_active(
    state: &mut DirectorState,
    cur: &ScheduledSequence,
    cues: &mut Vec<DirectorCue>,
) {
    if !state.combo_callout_fired && cur.profile.magic_combo_callout_offset_sec.is_some() {
        state.combo_callout_fired = true;
        cues.push(DirectorCue::MagicComboCallout {
            seq_index: cur.sequence.seq_index,
            actor: cur.sequence.actor,
        });
    }
    for (bi, beat) in cur.sequence.impact_beats.iter().enumerate() {
        if !state.fired_beats.get(bi).copied().unwrap_or(true) {
            state.fired_beats[bi] = true;
            let inline_reactions: Vec<ReactionSubBeat> = beat
                .reactions
                .iter()
                .filter(|r| is_inline_reaction(r.kind))
                .cloned()
                .collect();
            cues.push(DirectorCue::ImpactBeatTriggered {
                seq_index: cur.sequence.seq_index,
                beat_index: bi,
                beat: beat.clone(),
                inline_reactions,
            });
        }
    }
    for (idx, sched) in cur.profile.reaction_offsets.iter().enumerate() {
        if !state.fired_reactions.get(idx).copied().unwrap_or(true) {
            state.fired_reactions[idx] = true;
            let reaction =
                cur.sequence.impact_beats[sched.beat_index].reactions[sched.reaction_index].clone();
            cues.push(DirectorCue::ReactionSubBeatTriggered {
                seq_index: cur.sequence.seq_index,
                beat_index: sched.beat_index,
                reaction_index: sched.reaction_index,
                reaction,
            });
        }
    }
    if !state.trailing_fired {
        state.trailing_fired = true;
        if !cur.sequence.trailing_events.is_empty() {
            cues.push(DirectorCue::SequenceTrailing {
                seq_index: cur.sequence.seq_index,
                trailing_events: cur.sequence.trailing_events.clone(),
            });
        }
    }
}
