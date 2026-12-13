//! Pure schedule builders for multi-hit melee, AOE ripple waves, magic combos & causal reactions.

use super::super::choreo_compiler::{ImpactBeat, ReactionKind};

/// Exact scheduled trigger offset for one `ReactionSubBeat` inside `ReactionSubBeats`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScheduledReactionOffset {
    pub beat_index: usize,
    pub reaction_index: usize,
    pub offset_sec: f32,
}

/// Peak impact offset for melee `attack` clip (Frame 3 / 12fps = 0.250s, matching `AnimationEventTrack::HitFrame`).
pub const MELEE_HIT_FRAME_DELAY_SEC: f32 = 0.250;

pub(super) fn compute_multi_hit_schedule(hit_count: usize, is_skill: bool) -> (Vec<f32>, Vec<f32>, f32) {
    let n = hit_count.max(1);
    let mut swing_offsets = Vec::with_capacity(n);
    let mut beat_offsets = Vec::with_capacity(n);
    let mut cursor = 0.0f32;
    let gap = 0.11f32;
    for i in 0..n {
        swing_offsets.push(cursor);
        let strike_dur = if !is_skill {
            if i + 1 == n { 0.48 } else { 0.40 }
        } else if i == 0 {
            0.42
        } else if i + 1 == n {
            0.58
        } else {
            0.45
        };
        let hit_offset = (cursor + MELEE_HIT_FRAME_DELAY_SEC).min(cursor + strike_dur - 0.04);
        beat_offsets.push(hit_offset);
        cursor += strike_dur;
        if i + 1 < n {
            cursor += gap;
        }
    }
    (swing_offsets, beat_offsets, cursor)
}

pub(super) fn compute_wave_schedule(
    beats: &[ImpactBeat],
    stagger_sec: f32,
    tail_hold_sec: f32,
) -> (Vec<f32>, f32, Option<f32>) {
    if beats.is_empty() {
        return (Vec::new(), tail_hold_sec, None);
    }
    let mut offsets = vec![0.0; beats.len()];
    let mut wave0_idx = 0usize;
    let mut wave0_end = 0.0f32;
    for (i, b) in beats.iter().enumerate() {
        if b.wave_index == 0 {
            let t = wave0_idx as f32 * stagger_sec;
            offsets[i] = t;
            wave0_end = t + tail_hold_sec;
            wave0_idx += 1;
        }
    }

    let has_wave1 = beats.iter().any(|b| b.wave_index > 0);
    if !has_wave1 {
        return (offsets, wave0_end.max(tail_hold_sec), None);
    }

    let combo_pause_start = wave0_end;
    let wave1_start = combo_pause_start + 0.30;
    let mut wave1_idx = 0usize;
    let mut total_end = wave1_start + tail_hold_sec;
    for (i, b) in beats.iter().enumerate() {
        if b.wave_index > 0 {
            let t = wave1_start + wave1_idx as f32 * stagger_sec;
            offsets[i] = t;
            total_end = t + tail_hold_sec;
            wave1_idx += 1;
        }
    }
    (offsets, total_end, Some(combo_pause_start))
}

pub(super) fn compute_reaction_schedule(beats: &[ImpactBeat]) -> (f32, Vec<ScheduledReactionOffset>) {
    let mut offsets = Vec::new();
    let mut max_end = 0.0f32;

    for (bi, beat) in beats.iter().enumerate() {
        let mut cursor = 0.0f32;
        for (ri, react) in beat.reactions.iter().enumerate() {
            match react.kind {
                // Immediate reactions play inline with `ImpactBeatTriggered` at exact hit time.
                ReactionKind::ProtectorShare
                | ReactionKind::ShieldOrResource
                | ReactionKind::StatusChange => {}
                ReactionKind::LifestealHeal => {
                    offsets.push(ScheduledReactionOffset {
                        beat_index: bi,
                        reaction_index: ri,
                        offset_sec: cursor,
                    });
                    cursor += 0.16;
                    max_end = max_end.max(cursor);
                }
                ReactionKind::ThornsOrCounter => {
                    // 220ms anticipation pause before counter-slash + 500ms slash & recoil
                    let trigger = cursor + 0.22;
                    offsets.push(ScheduledReactionOffset {
                        beat_index: bi,
                        reaction_index: ri,
                        offset_sec: trigger,
                    });
                    cursor = trigger + 0.50;
                    max_end = max_end.max(cursor);
                }
                ReactionKind::SurvivedFatal | ReactionKind::BlessedRevive => {
                    // 200ms fatal-zero pause + 750ms golden lotus revive flourish
                    let trigger = cursor + 0.20;
                    offsets.push(ScheduledReactionOffset {
                        beat_index: bi,
                        reaction_index: ri,
                        offset_sec: trigger,
                    });
                    cursor = trigger + 0.75;
                    max_end = max_end.max(cursor);
                }
                ReactionKind::Defeated => {
                    // 200ms fatal-zero pause + 550ms knock-out collapse
                    let trigger = cursor + 0.20;
                    offsets.push(ScheduledReactionOffset {
                        beat_index: bi,
                        reaction_index: ri,
                        offset_sec: trigger,
                    });
                    cursor = trigger + 0.55;
                    max_end = max_end.max(cursor);
                }
            }
        }
    }

    (max_end, offsets)
}
