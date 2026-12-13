//! Declarative MengHuan XiYou / ShenWu millisecond-precision skill casting timing profiles.
//!
//! Pure data & pure functions computing exact phase budgets and per-beat impact/reaction offsets
//! from any compiled `ActionSequence`.

use super::super::choreo_compiler::{ActionSequence, ActionSequenceKind};
use super::schedule::{
    compute_multi_hit_schedule, compute_reaction_schedule, compute_wave_schedule,
    ScheduledReactionOffset, MELEE_HIT_FRAME_DELAY_SEC,
};

/// Player-selectable PVE choreography speed preset (PVP always locks to `Classic1x`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackSpeedPreset {
    #[default]
    Classic1x,
    Brisk135x,
    Swift175x,
}

/// Effective time-scale multiplier; PVP authority strictly locks playback to `1.0x`.
pub const fn effective_speed_multiplier(preset: PlaybackSpeedPreset, is_pvp: bool) -> f32 {
    if is_pvp {
        return 1.0;
    }
    match preset {
        PlaybackSpeedPreset::Classic1x => 1.0,
        PlaybackSpeedPreset::Brisk135x => 1.35,
        PlaybackSpeedPreset::Swift175x => 1.75,
    }
}

/// Ordered execution phases inside one unit's semantic `ActionSequence`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionPhase {
    Windup,
    Approach,
    ImpactBeats,
    ReactionSubBeats,
    Recovery,
    InterActionBeat,
}

/// Complete millisecond-level timing schedule for one `ActionSequence` at `1.0x` classic pace.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionTimingProfile {
    pub windup_sec: f32,
    pub approach_sec: f32,
    pub impact_window_sec: f32,
    pub reaction_window_sec: f32,
    pub recovery_sec: f32,
    pub inter_action_beat_sec: f32,
    /// Optional melee swing-start offsets relative to `ImpactBeats` start (leads `beat_offsets_sec` by `HitFrame`).
    pub swing_offsets_sec: Vec<f32>,
    /// Offsets relative to the start of `ImpactBeats`, 1:1 with `seq.impact_beats`.
    pub beat_offsets_sec: Vec<f32>,
    /// Optional offset relative to `ImpactBeats` start when 「法术连击」 callout appears.
    pub magic_combo_callout_offset_sec: Option<f32>,
    /// Offsets relative to `ReactionSubBeats` start for causal reactions (counter/revive/defeat).
    pub reaction_offsets: Vec<ScheduledReactionOffset>,
}

/// Compute total `1.0x` duration (seconds) across all 6 phases of a timing profile.
pub fn profile_total_sec(profile: &ActionTimingProfile) -> f32 {
    profile.windup_sec
        + profile.approach_sec
        + profile.impact_window_sec
        + profile.reaction_window_sec
        + profile.recovery_sec
        + profile.inter_action_beat_sec
}

/// Pure function mapping phase boundaries `[start_sec, end_sec)` within an `ActionTimingProfile`.
pub fn phase_bounds(profile: &ActionTimingProfile, phase: ActionPhase) -> (f32, f32) {
    let t0 = 0.0;
    let t1 = t0 + profile.windup_sec;
    let t2 = t1 + profile.approach_sec;
    let t3 = t2 + profile.impact_window_sec;
    let t4 = t3 + profile.reaction_window_sec;
    let t5 = t4 + profile.recovery_sec;
    let t6 = t5 + profile.inter_action_beat_sec;
    match phase {
        ActionPhase::Windup => (t0, t1),
        ActionPhase::Approach => (t1, t2),
        ActionPhase::ImpactBeats => (t2, t3),
        ActionPhase::ReactionSubBeats => (t3, t4),
        ActionPhase::Recovery => (t4, t5),
        ActionPhase::InterActionBeat => (t5, t6),
    }
}

/// Resolve which `ActionPhase` owns `elapsed_sec` within a sequence profile.
pub fn resolve_phase_at(profile: &ActionTimingProfile, elapsed_sec: f32) -> ActionPhase {
    let ordered = [
        ActionPhase::Windup,
        ActionPhase::Approach,
        ActionPhase::ImpactBeats,
        ActionPhase::ReactionSubBeats,
        ActionPhase::Recovery,
        ActionPhase::InterActionBeat,
    ];
    for phase in ordered {
        let (start, end) = phase_bounds(profile, phase);
        if end > start && elapsed_sec < end {
            return phase;
        }
    }
    ActionPhase::InterActionBeat
}

/// Compute the MengHuan XiYou / ShenWu `1.0x` timing profile for any compiled `ActionSequence`.
pub fn compute_timing_profile(seq: &ActionSequence) -> ActionTimingProfile {
    let (reaction_window_sec, reaction_offsets) = compute_reaction_schedule(&seq.impact_beats);

    match &seq.kind {
        ActionSequenceKind::TurnBanner { .. } => ActionTimingProfile {
            windup_sec: 0.18,
            approach_sec: 0.0,
            impact_window_sec: 0.30,
            reaction_window_sec: 0.0,
            recovery_sec: 0.17,
            inter_action_beat_sec: 0.0,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: Vec::new(),
            magic_combo_callout_offset_sec: None,
            reaction_offsets: Vec::new(),
        },
        ActionSequenceKind::MeleeSingle {
            is_basic_attack: true,
            ..
        } => ActionTimingProfile {
            windup_sec: 0.18,
            approach_sec: 0.30,
            impact_window_sec: 0.42,
            reaction_window_sec,
            recovery_sec: 0.30,
            inter_action_beat_sec: 0.30,
            swing_offsets_sec: vec![0.0; seq.impact_beats.len()],
            beat_offsets_sec: vec![MELEE_HIT_FRAME_DELAY_SEC; seq.impact_beats.len()],
            magic_combo_callout_offset_sec: None,
            reaction_offsets,
        },
        ActionSequenceKind::MeleeSingle {
            is_basic_attack: false,
            ..
        } => ActionTimingProfile {
            windup_sec: 0.45,
            approach_sec: 0.30,
            impact_window_sec: 0.52,
            reaction_window_sec,
            recovery_sec: 0.30,
            inter_action_beat_sec: 0.32,
            swing_offsets_sec: vec![0.0; seq.impact_beats.len()],
            beat_offsets_sec: vec![MELEE_HIT_FRAME_DELAY_SEC; seq.impact_beats.len()],
            magic_combo_callout_offset_sec: None,
            reaction_offsets,
        },
        ActionSequenceKind::MeleeMultiHit { skill_id, .. } => {
            let is_skill = skill_id.is_some();
            let (swing_offsets_sec, beat_offsets_sec, impact_window_sec) =
                compute_multi_hit_schedule(seq.impact_beats.len(), is_skill);
            ActionTimingProfile {
                windup_sec: if is_skill { 0.50 } else { 0.18 },
                approach_sec: 0.30,
                impact_window_sec,
                reaction_window_sec,
                recovery_sec: if is_skill { 0.34 } else { 0.30 },
                inter_action_beat_sec: if is_skill { 0.35 } else { 0.30 },
                swing_offsets_sec,
                beat_offsets_sec,
                magic_combo_callout_offset_sec: None,
                reaction_offsets,
            }
        }
        ActionSequenceKind::SingleSpellOrSeal { .. } => ActionTimingProfile {
            windup_sec: 0.52,
            approach_sec: 0.34,
            impact_window_sec: 0.52,
            reaction_window_sec,
            recovery_sec: 0.12,
            inter_action_beat_sec: 0.35,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: vec![0.0; seq.impact_beats.len()],
            magic_combo_callout_offset_sec: None,
            reaction_offsets,
        },
        ActionSequenceKind::AoeWaveSpell { is_support, .. } => {
            let stagger = if *is_support { 0.09 } else { 0.11 };
            let tail_hold = if *is_support { 0.44 } else { 0.48 };
            let (beat_offsets_sec, impact_window_sec, combo_offset) =
                compute_wave_schedule(&seq.impact_beats, stagger, tail_hold);
            ActionTimingProfile {
                windup_sec: if *is_support { 0.50 } else { 0.58 },
                approach_sec: if *is_support { 0.30 } else { 0.32 },
                impact_window_sec,
                reaction_window_sec,
                recovery_sec: if *is_support { 0.12 } else { 0.14 },
                inter_action_beat_sec: if *is_support { 0.35 } else { 0.38 },
                swing_offsets_sec: Vec::new(),
                beat_offsets_sec,
                magic_combo_callout_offset_sec: combo_offset,
                reaction_offsets,
            }
        }
        ActionSequenceKind::TacticalArtifact {
            pvp_charge_consumed,
            ..
        } => {
            let (beat_offsets_sec, raw_wave, combo_offset) =
                compute_wave_schedule(&seq.impact_beats, 0.08, 0.56);
            let impact_window_sec = raw_wave.clamp(0.74, 0.98);
            ActionTimingProfile {
                windup_sec: 0.72,
                approach_sec: 0.18,
                impact_window_sec,
                reaction_window_sec,
                recovery_sec: if *pvp_charge_consumed { 0.35 } else { 0.18 },
                inter_action_beat_sec: 0.40,
                swing_offsets_sec: Vec::new(),
                beat_offsets_sec,
                magic_combo_callout_offset_sec: combo_offset,
                reaction_offsets,
            }
        }
        ActionSequenceKind::SummonOrMedicine {
            is_summon: true, ..
        } => ActionTimingProfile {
            windup_sec: 0.42,
            approach_sec: 0.22,
            impact_window_sec: 0.50,
            reaction_window_sec,
            recovery_sec: 0.18,
            inter_action_beat_sec: 0.32,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: vec![0.0; seq.impact_beats.len()],
            magic_combo_callout_offset_sec: None,
            reaction_offsets,
        },
        ActionSequenceKind::SummonOrMedicine {
            is_summon: false, ..
        } => ActionTimingProfile {
            windup_sec: 0.32,
            approach_sec: 0.26,
            impact_window_sec: 0.48,
            reaction_window_sec,
            recovery_sec: 0.06,
            inter_action_beat_sec: 0.28,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: vec![0.0; seq.impact_beats.len()],
            magic_combo_callout_offset_sec: None,
            reaction_offsets,
        },
        ActionSequenceKind::StanceOrRetreat {
            is_retreat: false, ..
        } => ActionTimingProfile {
            windup_sec: 0.24,
            approach_sec: 0.0,
            impact_window_sec: 0.0,
            reaction_window_sec: 0.0,
            recovery_sec: 0.10,
            inter_action_beat_sec: 0.08,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: Vec::new(),
            magic_combo_callout_offset_sec: None,
            reaction_offsets: Vec::new(),
        },
        ActionSequenceKind::StanceOrRetreat {
            is_retreat: true, ..
        } => ActionTimingProfile {
            windup_sec: 0.20,
            approach_sec: 0.45,
            impact_window_sec: 0.0,
            reaction_window_sec: 0.0,
            recovery_sec: 0.20,
            inter_action_beat_sec: 0.10,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: Vec::new(),
            magic_combo_callout_offset_sec: None,
            reaction_offsets: Vec::new(),
        },
        ActionSequenceKind::ActionBlocked { .. } => ActionTimingProfile {
            windup_sec: 0.20,
            approach_sec: 0.0,
            impact_window_sec: 0.42,
            reaction_window_sec: 0.0,
            recovery_sec: 0.0,
            inter_action_beat_sec: 0.30,
            swing_offsets_sec: Vec::new(),
            beat_offsets_sec: Vec::new(),
            magic_combo_callout_offset_sec: None,
            reaction_offsets: Vec::new(),
        },
        ActionSequenceKind::EndOfTurnGroup { .. } => {
            if seq.impact_beats.is_empty() {
                ActionTimingProfile {
                    windup_sec: 0.0,
                    approach_sec: 0.0,
                    impact_window_sec: 0.0,
                    reaction_window_sec: 0.0,
                    recovery_sec: 0.15,
                    inter_action_beat_sec: 0.20,
                    swing_offsets_sec: Vec::new(),
                    beat_offsets_sec: Vec::new(),
                    magic_combo_callout_offset_sec: None,
                    reaction_offsets: Vec::new(),
                }
            } else {
                let offsets: Vec<f32> = (0..seq.impact_beats.len())
                    .map(|i| (i as f32 * 0.04).min(0.20))
                    .collect();
                ActionTimingProfile {
                    windup_sec: 0.08,
                    approach_sec: 0.0,
                    impact_window_sec: 0.56,
                    reaction_window_sec,
                    recovery_sec: 0.16,
                    inter_action_beat_sec: 0.20,
                    swing_offsets_sec: Vec::new(),
                    beat_offsets_sec: offsets,
                    magic_combo_callout_offset_sec: None,
                    reaction_offsets,
                }
            }
        }
    }
}
