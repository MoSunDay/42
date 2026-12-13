//! Unified declarative combat motion & 4-stage VFX choreography IR (`CombatMotionSpec`).
//!
//! Serves as the single source of truth shared across `xianforge-core`, `xianforge-studio`,
//! and `game-client`.

mod codec;

pub use codec::{combat_motion_spec_to_value, parse_combat_motion_spec};

use std::f32::consts::PI;

/// Non-linear easing curves for VFX travel, shockwave expansion, scale punch, and camera timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EaseCurve {
    Linear,
    EaseOutQuad,
    EaseOutCubic,
    EaseOutExpo,
    EaseInQuint,
    OvershootSpring,
    SnappyPunch,
}

impl EaseCurve {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseOutQuad => "ease_out_quad",
            Self::EaseOutCubic => "ease_out_cubic",
            Self::EaseOutExpo => "ease_out_expo",
            Self::EaseInQuint => "ease_in_quint",
            Self::OvershootSpring => "overshoot_spring",
            Self::SnappyPunch => "snappy_punch",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "linear" => Self::Linear,
            "ease_out_quad" => Self::EaseOutQuad,
            "ease_out_cubic" => Self::EaseOutCubic,
            "ease_out_expo" => Self::EaseOutExpo,
            "ease_in_quint" => Self::EaseInQuint,
            "overshoot_spring" => Self::OvershootSpring,
            "snappy_punch" => Self::SnappyPunch,
            _ => Self::EaseOutCubic,
        }
    }
}

/// Evaluate a normalized easing curve for `u in 0.0..=1.0`.
///
/// Note: `OvershootSpring` and `SnappyPunch` intentionally overshoot `1.0` mid-curve before settling at `1.0`.
#[inline]
pub fn eval_ease(curve: EaseCurve, u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    match curve {
        EaseCurve::Linear => t,
        EaseCurve::EaseOutQuad => 1.0 - (1.0 - t) * (1.0 - t),
        EaseCurve::EaseOutCubic => {
            let inv = 1.0 - t;
            1.0 - inv * inv * inv
        }
        EaseCurve::EaseOutExpo => {
            if t >= 1.0 {
                1.0
            } else {
                1.0 - 2.0f32.powf(-10.0 * t)
            }
        }
        EaseCurve::EaseInQuint => t * t * t * t * t,
        EaseCurve::OvershootSpring => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                let c1 = 1.70158f32;
                let c3 = c1 + 1.0;
                let tm = t - 1.0;
                1.0 + c3 * tm * tm * tm + c1 * tm * tm
            }
        }
        EaseCurve::SnappyPunch => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                let rise = 1.0 - (-16.0 * t).exp();
                let ring = 0.36 * (-4.5 * t).exp() * (PI * 2.5 * t).sin();
                rise + ring
            }
        }
    }
}

/// Target hit reaction intensity tier driven by the skill/impact spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitReactionTier {
    None,
    Light,
    Medium,
    Heavy,
    Crit,
    Guard,
}

impl HitReactionTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
            Self::Crit => "crit",
            Self::Guard => "guard",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Self::None,
            "light" => Self::Light,
            "medium" => Self::Medium,
            "heavy" => Self::Heavy,
            "crit" => Self::Crit,
            "guard" => Self::Guard,
            _ => Self::Medium,
        }
    }
}

/// Declarative parameters for one phase of a 4-stage combat motion timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionStageSpec {
    pub duration_sec: f32,
    pub scale_start: f32,
    pub scale_end: f32,
    pub ease: EaseCurve,
    pub glow_intensity: f32,
    pub particle_density: f32,
    pub pattern_tag: String,
}

/// Hit-feel / camera / screen-impulse parameters triggered at impact frames.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpactFeelSpec {
    pub hitstop_ms: u16,
    pub shake_amp: f32,
    pub camera_roll_deg: f32,
    pub zoom_punch_pct: f32,
    pub chromatic_pulse: f32,
    pub impact_flash_frames: u8,
    pub reaction_tier: HitReactionTier,
}

/// Three-beat layered audio cue specification aligned to Windup / Impact / Afterglow.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioCueTrack {
    pub windup_sfx: Option<String>,
    pub impact_sfx: Option<String>,
    pub tail_sfx: Option<String>,
}

/// Complete declarative combat motion & VFX choreography specification.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatMotionSpec {
    pub spec_id: String,
    pub duration_sec: f32,
    pub explicit_duration: bool,
    pub scale: f32,
    pub glow_intensity: f32,
    pub particle_density: f32,
    pub hit_count: u8,
    pub hit_stagger_sec: f32,
    pub aoe_stagger_sec: f32,
    pub anticipation: MotionStageSpec,
    pub travel: MotionStageSpec,
    pub impact: MotionStageSpec,
    pub afterglow: MotionStageSpec,
    pub feel: ImpactFeelSpec,
    pub audio: AudioCueTrack,
}

/// Build sensible category defaults for any VFX blueprint before applying YAML overrides.
pub fn default_motion_spec_for_vfx(asset_id: &str, vfx_type: &str) -> CombatMotionSpec {
    let vt = vfx_type.to_ascii_lowercase();
    let is_multi_hit = vt.contains("triple") || vt.contains("combo");
    let is_support = vt.contains("heal")
        || vt.contains("revive")
        || vt.contains("lotus_cleanse")
        || vt.contains("taiji_cleanse")
        || vt.contains("shield")
        || vt.contains("ward")
        || vt.contains("panshi")
        || vt.contains("qiming");
    let is_seal = vt.contains("seal") || vt.contains("maze") || vt.contains("freeze");
    let is_heavy = vt.contains("lightning")
        || vt.contains("thunder")
        || vt.contains("karma_flame")
        || vt.contains("pierce")
        || vt.contains("cleave")
        || vt.contains("cangfeng");

    let (hitstop_ms, shake_amp, roll_deg, zoom_pct, tier) = if is_support {
        (0u16, 0.0f32, 0.0f32, 0.03f32, HitReactionTier::None)
    } else if is_seal {
        (28, 0.04, 0.0, 0.05, HitReactionTier::Light)
    } else if is_multi_hit {
        (46, 0.11, 2.0, 0.10, HitReactionTier::Heavy)
    } else if is_heavy {
        (52, 0.13, 2.2, 0.11, HitReactionTier::Heavy)
    } else {
        (32, 0.07, 1.0, 0.06, HitReactionTier::Medium)
    };

    CombatMotionSpec {
        spec_id: asset_id.to_string(),
        duration_sec: 1.0,
        explicit_duration: false,
        scale: 1.0,
        glow_intensity: 1.0,
        particle_density: 1.0,
        hit_count: if is_multi_hit { 3 } else { 1 },
        hit_stagger_sec: if is_multi_hit { 0.14 } else { 0.0 },
        aoe_stagger_sec: 0.085,
        anticipation: MotionStageSpec {
            duration_sec: 0.24,
            scale_start: 0.65,
            scale_end: 1.10,
            ease: EaseCurve::EaseOutQuad,
            glow_intensity: 1.0,
            particle_density: 0.75,
            pattern_tag: if is_seal {
                "bagua".into()
            } else if is_support {
                "lotus".into()
            } else if is_heavy && vt.contains("thunder") {
                "thunder".into()
            } else {
                "sword".into()
            },
        },
        travel: MotionStageSpec {
            duration_sec: 0.26,
            scale_start: 0.88,
            scale_end: 1.18,
            ease: if is_heavy { EaseCurve::EaseInQuint } else { EaseCurve::EaseOutCubic },
            glow_intensity: 1.15,
            particle_density: 1.0,
            pattern_tag: "travel".into(),
        },
        impact: MotionStageSpec {
            duration_sec: 0.42,
            scale_start: 0.85,
            scale_end: 1.15,
            ease: if is_support { EaseCurve::EaseOutCubic } else { EaseCurve::SnappyPunch },
            glow_intensity: 1.30,
            particle_density: 1.0,
            pattern_tag: "impact".into(),
        },
        afterglow: MotionStageSpec {
            duration_sec: 0.48,
            scale_start: 0.78,
            scale_end: 1.18,
            ease: EaseCurve::EaseOutExpo,
            glow_intensity: 0.90,
            particle_density: 0.65,
            pattern_tag: "afterglow".into(),
        },
        feel: ImpactFeelSpec {
            hitstop_ms,
            shake_amp,
            camera_roll_deg: roll_deg,
            zoom_punch_pct: zoom_pct,
            chromatic_pulse: if is_heavy || is_multi_hit { 0.35 } else { 0.0 },
            impact_flash_frames: if is_support { 0 } else { 1 },
            reaction_tier: tier,
        },
        audio: {
            let plan = crate::audio::resolve_three_beat_audio(asset_id, None, false, None, is_multi_hit);
            AudioCueTrack {
                windup_sfx: Some(plan.windup_sfx.to_string()),
                impact_sfx: Some(plan.impact_sfx.to_string()),
                tail_sfx: plan.tail_sfx.map(str::to_string),
            }
        },
    }
}
