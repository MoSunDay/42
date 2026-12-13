//! Core constants, shader IDs, choreography data types, and persistent status aura metadata.

use xianforge_core::{eval_ease, EaseCurve};

pub const SHADER_VFX_CORE: u32 = 5;
pub const SHADER_SLASH_RIBBON: u32 = 9;
pub const SHADER_FRESNEL_BARRIER: u32 = 12;
pub const SHADER_MAGIC_CIRCLE: u32 = 13;
pub const SHADER_VFX_BURST: u32 = 14;
pub(super) const FLAG_UNLIT: u32 = 1u32 << 4;

/// Hard upper bound on concurrently live choreography stage instances (guards WebGL2 & 10v10 AOE spam).
pub const MAX_ACTIVE_STAGES: usize = 128;

/// Discrete phase in a 4-stage modern skill VFX timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VfxPhaseKind {
    /// Phase 1: Ground magic circle & gathering aura at the caster before launch.
    Anticipation,
    /// Phase 2: Parabolic energy orb, sweeping sword slash ribbon, sky thunder/blade drop, chain, or ground wave.
    Travel,
    /// Phase 3: Core 3D VFX model + single draw-call GPU burst particles + optional Fresnel barrier at target.
    Impact,
    /// Phase 4: Ground scorch/frost/blossom/rune afterglow decal smoothly dissolving after hit.
    Afterglow,
}

/// School & tactical elemental palette themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchoolVfxTheme {
    Lingxu,
    Tianjian,
    Xuanlei,
    Jishi,
    Artifact,
    Neutral,
}

impl SchoolVfxTheme {
    pub fn colors(self) -> ([f32; 3], [f32; 3]) {
        match self {
            // Purple-gold starlight & talisman ink
            SchoolVfxTheme::Lingxu => ([0.62, 0.34, 0.98], [1.0, 0.85, 0.42]),
            // Frost-cyan & gilded sword intent
            SchoolVfxTheme::Tianjian => ([0.32, 0.86, 1.0], [1.0, 0.90, 0.56]),
            // Violet-indigo thunder & crimson solar flame
            SchoolVfxTheme::Xuanlei => ([0.56, 0.42, 1.0], [1.0, 0.48, 0.18]),
            // Jade-emerald healing & golden lotus
            SchoolVfxTheme::Jishi => ([0.20, 0.92, 0.62], [1.0, 0.88, 0.44]),
            // Imperial gold & violet aura
            SchoolVfxTheme::Artifact => ([1.0, 0.78, 0.24], [0.78, 0.48, 1.0]),
            // Clean warm white-gold
            SchoolVfxTheme::Neutral => ([0.95, 0.78, 0.36], [1.0, 0.96, 0.82]),
        }
    }
}

/// Phase 2 motion/geometry archetype between caster and target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TravelStyle {
    None,
    Projectile {
        orb_style: &'static str,
        arc_height: f32,
        duration: f32,
    },
    SlashRibbon {
        slash_style: &'static str,
        duration: f32,
    },
    SkyDrop {
        beam_style: &'static str,
        duration: f32,
    },
    ChainLink {
        beam_style: &'static str,
        duration: f32,
    },
    WaveSweep {
        slash_style: &'static str,
        duration: f32,
    },
}

/// Declarative 4-stage choreography recipe for any skill or tactical artifact.
#[derive(Debug, Clone)]
pub struct SkillVfxRecipe {
    pub theme: SchoolVfxTheme,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    /// Phase 1: `(circle_mode, duration_sec, scale)`
    pub cast_circle: Option<(&'static str, f32, f32)>,
    /// Phase 2: travel / trajectory style
    pub travel: TravelStyle,
    /// Phase 3: impact 3D asset override (empty => use skill's vfx_asset_id)
    pub impact_vfx_asset: Option<&'static str>,
    pub impact_burst_mode: &'static str,
    pub impact_barrier_style: Option<&'static str>,
    pub impact_scale: f32,
    pub impact_duration: f32,
    /// Phase 4: `(afterglow_circle_mode, duration_sec, scale)`
    pub afterglow: Option<(&'static str, f32, f32)>,
    /// Multi-target AOE cascade stagger (seconds between targets).
    pub aoe_stagger_sec: f32,
    /// Multi-hit combo count (e.g., 3 for 剑气三叠, 2 for 破军双锋剑).
    pub hit_count: u8,
    /// Delay between consecutive combo strikes.
    pub hit_stagger_sec: f32,
}

/// Live scheduled stage instance managed by [`super::SkillVfxChoreographer`].
#[derive(Debug, Clone)]
pub struct VfxStageInstance {
    pub phase: VfxPhaseKind,
    pub asset_id: String,
    pub start_pos: [f32; 3],
    pub end_pos: [f32; 3],
    pub arc_height: f32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    pub scale_start: f32,
    pub scale_end: f32,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub intensity: f32,
    pub vfx_param: f32,
    pub delay_sec: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    pub is_synthetic: bool,
}

impl VfxStageInstance {
    pub fn is_started(&self) -> bool {
        self.delay_sec <= 0.0
    }

    pub fn is_finished(&self) -> bool {
        self.delay_sec <= 0.0 && self.elapsed_sec >= self.duration_sec
    }

    pub fn normalized_progress(&self) -> f32 {
        (self.elapsed_sec / self.duration_sec.max(0.01)).clamp(0.0, 1.0)
    }

    /// Default phase-tuned non-linear `(move_ease, scale_ease)` curves eliminating robotic linear motion.
    pub fn phase_ease_curves(&self) -> (EaseCurve, EaseCurve) {
        match self.phase {
            VfxPhaseKind::Anticipation => (EaseCurve::EaseOutQuad, EaseCurve::EaseOutQuad),
            VfxPhaseKind::Travel => {
                if self.asset_id.contains(":beam:") || self.asset_id.contains(":orb:") {
                    (EaseCurve::EaseInQuint, EaseCurve::EaseOutCubic)
                } else {
                    (EaseCurve::EaseOutExpo, EaseCurve::EaseOutExpo)
                }
            }
            VfxPhaseKind::Impact => (EaseCurve::EaseOutExpo, EaseCurve::SnappyPunch),
            VfxPhaseKind::Afterglow => (EaseCurve::EaseOutExpo, EaseCurve::EaseOutExpo),
        }
    }

    pub fn current_world_pos(&self) -> [f32; 3] {
        let u_raw = self.normalized_progress();
        let (move_curve, _) = self.phase_ease_curves();
        let u = eval_ease(move_curve, u_raw);
        let x = self.start_pos[0] + (self.end_pos[0] - self.start_pos[0]) * u;
        let z = self.start_pos[2] + (self.end_pos[2] - self.start_pos[2]) * u;
        let base_y = self.start_pos[1] + (self.end_pos[1] - self.start_pos[1]) * u;
        let arc_y = 4.0 * u * (1.0 - u) * self.arc_height;
        [x, base_y + arc_y, z]
    }

    /// Non-linear eased scale evaluation (punchy overshoot on Impact, explosive expand on Afterglow).
    pub fn current_scale(&self) -> f32 {
        let u_raw = self.normalized_progress();
        let (_, scale_curve) = self.phase_ease_curves();
        let u = eval_ease(scale_curve, u_raw);
        (self.scale_start + (self.scale_end - self.scale_start) * u).max(0.02)
    }
}

/// Per-phase active count snapshot for telemetry and testing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhaseActivityCounts {
    pub anticipation: usize,
    pub travel: usize,
    pub impact: usize,
    pub afterglow: usize,
}

/// Spatial tier for non-overlapping persistent 3D battle status auras on units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusAuraTier {
    /// Overhead floating control / seal sigil (`y ~ 1.50` or crystalline freeze cage).
    OverheadControl,
    /// Torso protective dome / stance ring (`y ~ 0.56`).
    BodyProtection,
    /// Ground foot debuff / elemental / stat aura decal (`y = 0.026`).
    GroundFoot,
}

/// Visual rendering metadata for any persistent combat status key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusAuraSpec {
    pub tier: StatusAuraTier,
    /// Lower number = higher display priority within its tier.
    pub priority: u8,
    pub synthetic_mesh: &'static str,
    pub y_offset: f32,
    pub base_scale: f32,
    pub spin_deg_per_sec: f32,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub intensity: f32,
    pub vfx_param: f32,
}
