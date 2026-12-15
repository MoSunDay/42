//! Declarative `vfx_graph` Curves, Color Ramps, Blend Modes & Multi-Type Emitter Specs.
//!
//! Pure functional data + YAML parsing + validation — shared identically by offline `xianforge-core`
//! 3D->2.5D baking/Studio preview and live GPU `game-client` (`vfx_choreo/graph_player.rs`).

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::palette::hex_to_rgb;

/// Blend & selective-bloom rendering discipline per emitter track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfxBlendMode { Alpha, Additive, PremulInk }

impl VfxBlendMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "alpha" => Ok(Self::Alpha),
            "additive" | "add" => Ok(Self::Additive),
            "premul_ink" | "ink" => Ok(Self::PremulInk),
            other => Err(format!("Unsupported vfx_graph blend mode '{other}'")),
        }
    }
}

/// 4-stage turn-based Guofeng skill choreography phase tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfxPhaseTag { Anticipation, Release, Impact, Afterglow }

impl VfxPhaseTag {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "anticipation" | "windup" => Ok(Self::Anticipation),
            "release" | "travel" => Ok(Self::Release),
            "impact" | "hit" => Ok(Self::Impact),
            "afterglow" | "tail" => Ok(Self::Afterglow),
            other => Err(format!("Unsupported vfx_graph phase '{other}'")),
        }
    }
}

/// World-space anchor frame where an emitter track spawns/interpolates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfxAnchorSpace { Caster, Target, CasterToTarget, WorldGround }

impl VfxAnchorSpace {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "caster" => Ok(Self::Caster),
            "target" => Ok(Self::Target),
            "caster_to_target" | "travel" => Ok(Self::CasterToTarget),
            "world_ground" | "ground" => Ok(Self::WorldGround),
            other => Err(format!("Unsupported vfx_graph anchor '{other}'")),
        }
    }
}

/// Single normalized-time scalar keyframe (`t in 0..=1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyframePoint { pub t: f32, pub value: f32 }

/// Piecewise smooth scalar timeline curve with zero-allocation evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyframeCurve { pub points: Vec<KeyframePoint>, pub smooth: bool }

impl KeyframeCurve {
    pub fn constant(v: f32) -> Self {
        Self { points: vec![KeyframePoint { t: 0.0, value: v }], smooth: false }
    }

    pub fn linear(a: f32, b: f32) -> Self {
        Self { points: vec![KeyframePoint { t: 0.0, value: a }, KeyframePoint { t: 1.0, value: b }], smooth: false }
    }

    /// Evaluate curve at normalized time `u in 0..=1` with zero heap allocations.
    pub fn eval(&self, u: f32) -> f32 {
        if self.points.is_empty() { return 0.0; }
        let u = u.clamp(0.0, 1.0);
        if u <= self.points[0].t || self.points.len() == 1 { return self.points[0].value; }
        for win in self.points.windows(2) {
            let (p0, p1) = (win[0], win[1]);
            if u <= p1.t {
                let mut f = ((u - p0.t) / (p1.t - p0.t).max(1e-5)).clamp(0.0, 1.0);
                if self.smooth { f = f * f * (3.0 - 2.0 * f); }
                return p0.value + (p1.value - p0.value) * f;
            }
        }
        self.points[self.points.len() - 1].value
    }
}

/// Single RGBA stop along a color ramp (`t in 0..=1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorRampStop { pub t: f32, pub rgb: [f32; 3], pub alpha: f32 }

/// Piecewise linear RGBA ramp with zero-allocation evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorRamp { pub stops: Vec<ColorRampStop> }

impl ColorRamp {
    pub fn solid(rgb: [f32; 3], alpha: f32) -> Self {
        Self { stops: vec![ColorRampStop { t: 0.0, rgb, alpha }] }
    }

    pub fn eval(&self, u: f32) -> [f32; 4] {
        if self.stops.is_empty() { return [1.0, 1.0, 1.0, 1.0]; }
        let u = u.clamp(0.0, 1.0);
        if u <= self.stops[0].t || self.stops.len() == 1 {
            let s = self.stops[0];
            return [s.rgb[0], s.rgb[1], s.rgb[2], s.alpha];
        }
        for win in self.stops.windows(2) {
            let (s0, s1) = (win[0], win[1]);
            if u <= s1.t {
                let f = ((u - s0.t) / (s1.t - s0.t).max(1e-5)).clamp(0.0, 1.0);
                return [
                    s0.rgb[0] + (s1.rgb[0] - s0.rgb[0]) * f,
                    s0.rgb[1] + (s1.rgb[1] - s0.rgb[1]) * f,
                    s0.rgb[2] + (s1.rgb[2] - s0.rgb[2]) * f,
                    s0.alpha + (s1.alpha - s0.alpha) * f,
                ];
            }
        }
        let last = self.stops[self.stops.len() - 1];
        [last.rgb[0], last.rgb[1], last.rgb[2], last.alpha]
    }
}

/// Declarative particle shape matching live `ParticleEmitterShape` archetypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfxParticleShape { Cone, Ring, Helix, Vortex, FallDrift }

impl VfxParticleShape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cone" | "cone_directed" => Ok(Self::Cone),
            "ring" | "ring_burst" => Ok(Self::Ring),
            "helix" | "helix_rise" => Ok(Self::Helix),
            "vortex" | "vortex_inward" => Ok(Self::Vortex),
            "fall" | "fall_drift" | "rain" => Ok(Self::FallDrift),
            other => Err(format!("Unsupported particle shape '{other}'")),
        }
    }
}

/// Complete declarative emitter payload for one `vfx_graph` track.
#[derive(Debug, Clone, PartialEq)]
pub enum VfxEmitterSpec {
    Particles {
        count: u16, shape: VfxParticleShape, speed: f32, spread_deg: f32,
        size_curve: KeyframeCurve, gravity: f32, swirl: f32, color_ramp: ColorRamp,
    },
    InkRibbon {
        width_curve: KeyframeCurve, arc_deg: f32, radius: f32, tilt_deg: f32, taper: f32, color_ramp: ColorRamp,
    },
    GroundDecal {
        motif: String, radius_curve: KeyframeCurve, rotation_speed_deg: f32, color_ramp: ColorRamp,
    },
    BranchLightning {
        branches: u8, segments: u8, jitter: f32, width: f32, height: f32, color_ramp: ColorRamp,
    },
    Shockwave {
        inner_radius: f32, outer_radius_curve: KeyframeCurve, thickness: f32, tilt_deg: f32, color_ramp: ColorRamp,
    },
    Afterimage {
        ghost_count: u8, trail_span: f32, tint: [f32; 3], alpha_curve: KeyframeCurve,
    },
    PointLight {
        color: [f32; 3], intensity_curve: KeyframeCurve, radius: f32, flicker: f32,
    },
    CameraFeel {
        shake_amp: f32, roll_deg: f32, hitstop_ms: u16, sfx_id: Option<String>,
    },
}

/// Resolve either `#RRGGBB` literal or semantic palette slot (`primary`/`secondary`/`core`/`accent`).
pub fn resolve_color_token(token: &str, palette: &BTreeMap<String, String>) -> [f32; 3] {
    let trimmed = token.trim();
    let hex = if trimmed.starts_with('#') { trimmed } else { palette.get(trimmed).map(String::as_str).unwrap_or("#F5C445") };
    let v = hex_to_rgb(hex);
    [v.x, v.y, v.z]
}

/// Parse a scalar or `[[t, v], ...]` keyframe curve from YAML `Value`.
pub fn parse_curve_value(val: Option<&Value>, default_val: f32) -> Result<KeyframeCurve, String> {
    let Some(v) = val else { return Ok(KeyframeCurve::constant(default_val)); };
    if let Some(num) = v.as_f64() { return Ok(KeyframeCurve::constant(num as f32)); }
    let Some(seq) = v.as_seq() else { return Err("vfx_graph curve must be a number or sequence".into()); };
    let mut pts = Vec::with_capacity(seq.len());
    for item in seq {
        let (t, val_f) = if let Some(pair) = item.as_seq() {
            if pair.len() < 2 { return Err("curve keyframe requires [t, value]".into()); }
            (pair[0].as_f64().ok_or("curve t must be numeric")? as f32,
             pair[1].as_f64().ok_or("curve value must be numeric")? as f32)
        } else if item.as_map().is_some() {
            (item.get_f32("t", -1.0), item.get_f32("v", item.get_f32("value", default_val)))
        } else {
            return Err("invalid curve keyframe entry".into());
        };
        if !(0.0..=1.0).contains(&t) { return Err(format!("curve keyframe t={t} outside 0..=1")); }
        pts.push(KeyframePoint { t, value: val_f });
    }
    if pts.is_empty() { return Ok(KeyframeCurve::constant(default_val)); }
    pts.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(KeyframeCurve { points: pts, smooth: true })
}

/// Parse a `color_ramp:` list (`[{ t, color, alpha }]`) or fallback to palette primary->secondary.
pub fn parse_color_ramp_value(val: Option<&Value>, palette: &BTreeMap<String, String>) -> Result<ColorRamp, String> {
    let Some(v) = val else {
        return Ok(ColorRamp { stops: vec![
            ColorRampStop { t: 0.0, rgb: resolve_color_token("primary", palette), alpha: 0.95 },
            ColorRampStop { t: 1.0, rgb: resolve_color_token("secondary", palette), alpha: 0.0 },
        ]});
    };
    if let Some(tok) = v.as_str() { return Ok(ColorRamp::solid(resolve_color_token(tok, palette), 1.0)); }
    let Some(seq) = v.as_seq() else { return Err("color_ramp must be string or list".into()); };
    let mut stops = Vec::with_capacity(seq.len());
    for item in seq {
        let t = item.get_f32("t", 0.0);
        if !(0.0..=1.0).contains(&t) { return Err(format!("color_ramp stop t={t} outside 0..=1")); }
        let tok = item.get_str("color", "primary");
        stops.push(ColorRampStop { t, rgb: resolve_color_token(&tok, palette), alpha: item.get_f32("alpha", 1.0).clamp(0.0, 1.0) });
    }
    if stops.is_empty() { return Err("color_ramp cannot be empty".into()); }
    stops.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(ColorRamp { stops })
}

/// Parse one declarative emitter spec from a track YAML `Value`.
pub fn parse_emitter_from_value(track: &Value, palette: &BTreeMap<String, String>) -> Result<VfxEmitterSpec, String> {
    let kind = track.get_str("emitter", "").trim().to_ascii_lowercase();
    let ramp = || parse_color_ramp_value(track.get("color_ramp"), palette);
    match kind.as_str() {
        "particles" => Ok(VfxEmitterSpec::Particles {
            count: track.get_i64("count", 18).clamp(0, 512) as u16,
            shape: VfxParticleShape::parse(&track.get_str("shape", "ring"))?,
            speed: track.get_f32("speed", 2.4).max(0.0),
            spread_deg: track.get_f32("spread_deg", 35.0).clamp(0.0, 180.0),
            size_curve: parse_curve_value(track.get("size_curve"), 0.14)?,
            gravity: track.get_f32("gravity", -2.2),
            swirl: track.get_f32("swirl", 0.0),
            color_ramp: ramp()?,
        }),
        "ink_ribbon" => Ok(VfxEmitterSpec::InkRibbon {
            width_curve: parse_curve_value(track.get("width_curve"), 0.32)?,
            arc_deg: track.get_f32("arc_deg", 150.0).clamp(15.0, 360.0),
            radius: track.get_f32("radius", 1.15).max(0.1),
            tilt_deg: track.get_f32("tilt_deg", 14.0),
            taper: track.get_f32("taper", 0.75).clamp(0.0, 1.0),
            color_ramp: ramp()?,
        }),
        "ground_decal" => Ok(VfxEmitterSpec::GroundDecal {
            motif: track.get_str("motif", "bagua"),
            radius_curve: parse_curve_value(track.get("radius_curve"), 1.25)?,
            rotation_speed_deg: track.get_f32("rotation_speed_deg", 48.0),
            color_ramp: ramp()?,
        }),
        "branch_lightning" => Ok(VfxEmitterSpec::BranchLightning {
            branches: track.get_i64("branches", 3).clamp(1, 12) as u8,
            segments: track.get_i64("segments", 7).clamp(2, 24) as u8,
            jitter: track.get_f32("jitter", 0.28).clamp(0.0, 1.5),
            width: track.get_f32("width", 0.08).clamp(0.01, 0.5),
            height: track.get_f32("height", 3.4).clamp(0.4, 8.0),
            color_ramp: ramp()?,
        }),
        "shockwave" => Ok(VfxEmitterSpec::Shockwave {
            inner_radius: track.get_f32("inner_radius", 0.35).max(0.02),
            outer_radius_curve: parse_curve_value(track.get("outer_radius_curve"), 1.35)?,
            thickness: track.get_f32("thickness", 0.22).clamp(0.02, 2.0),
            tilt_deg: track.get_f32("tilt_deg", 0.0),
            color_ramp: ramp()?,
        }),
        "afterimage" => Ok(VfxEmitterSpec::Afterimage {
            ghost_count: track.get_i64("ghost_count", 3).clamp(1, 8) as u8,
            trail_span: track.get_f32("trail_span", 1.1).clamp(0.1, 5.0),
            tint: resolve_color_token(&track.get_str("tint", "primary"), palette),
            alpha_curve: parse_curve_value(track.get("alpha_curve"), 0.55)?,
        }),
        "point_light" => Ok(VfxEmitterSpec::PointLight {
            color: resolve_color_token(&track.get_str("color", "primary"), palette),
            intensity_curve: parse_curve_value(track.get("intensity_curve"), 1.4)?,
            radius: track.get_f32("radius", 3.8).clamp(0.2, 14.0),
            flicker: track.get_f32("flicker", 0.12).clamp(0.0, 1.0),
        }),
        "camera_feel" => {
            let sfx_raw = track.get_str("sfx_id", "");
            Ok(VfxEmitterSpec::CameraFeel {
                shake_amp: track.get_f32("shake_amp", 0.08).clamp(0.0, 1.0),
                roll_deg: track.get_f32("roll_deg", 0.0).clamp(-15.0, 15.0),
                hitstop_ms: track.get_i64("hitstop_ms", 0).clamp(0, 250) as u16,
                sfx_id: (!sfx_raw.is_empty()).then_some(sfx_raw),
            })
        }
        other => Err(format!("Unsupported vfx_graph emitter kind '{other}'")),
    }
}
