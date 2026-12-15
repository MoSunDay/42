//! Pure-Functional Real-Time `vfx_graph` Solver & GPU Instanced Submitter.
//!
//! Evaluates the exact same [`VfxGraphBlueprint`] YAML tracks compiled offline by `xianforge-core`,
//! submitting GPU-instanced `__vfx_fx__:*` draws, dynamic local [`ScenePointLight`]s,
//! directed [`ParticleEmitParams`], and one-shot camera shake / hitstop / SFX cues with zero
//! steady-state per-frame heap allocations.

use std::collections::HashMap;
use std::sync::Arc;

use xianforge_core::{
    parse_vfx_graph_blueprint, parse_vfx_graph_yaml, VfxAnchorSpace, VfxBlendMode, VfxEmitterSpec,
    VfxGraphBlueprint, VfxParticleShape, VfxTrack,
};

use crate::catalog::AssetCatalog;
use crate::lighting::{PointLightKind, ScenePointLight};
use crate::render_core::SceneDrawRequest;

use super::vfx_particles::{ParticleEmitParams, ParticleEmitterShape};

pub const MAX_ACTIVE_GRAPH_INSTANCES: usize = 64;

#[derive(Debug, Clone)]
pub struct VfxGraphPlayInstance {
    pub graph: Arc<VfxGraphBlueprint>,
    pub caster_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub elapsed_sec: f32,
    pub scale: f32,
    pub triggered_mask: u64,
}

/// Reusable per-frame output buffers (`clear()` each frame for zero steady-state allocations).
#[derive(Debug, Default)]
pub struct VfxGraphFrameOutput {
    pub draws: Vec<SceneDrawRequest>,
    pub point_lights: Vec<ScenePointLight>,
    pub particle_bursts: Vec<ParticleEmitParams>,
    pub camera_shakes: Vec<(f32, f32)>,
    pub hitstops_ms: Vec<u16>,
    pub sfx_cues: Vec<String>,
}

impl VfxGraphFrameOutput {
    pub fn with_capacity(draws: usize, lights: usize) -> Self {
        Self {
            draws: Vec::with_capacity(draws),
            point_lights: Vec::with_capacity(lights),
            particle_bursts: Vec::with_capacity(16),
            camera_shakes: Vec::with_capacity(8),
            hitstops_ms: Vec::with_capacity(8),
            sfx_cues: Vec::with_capacity(8),
        }
    }

    pub fn clear(&mut self) {
        self.draws.clear();
        self.point_lights.clear();
        self.particle_bursts.clear();
        self.camera_shakes.clear();
        self.hitstops_ms.clear();
        self.sfx_cues.clear();
    }
}

/// Pure function: resolve world-space position & yaw for a track at normalized local time `u`.
pub fn resolve_track_anchor(anchor: VfxAnchorSpace, caster: [f32; 3], target: [f32; 3], u: f32) -> ([f32; 3], f32) {
    let (dx, dz) = (target[0] - caster[0], target[2] - caster[2]);
    let yaw = dx.atan2(dz).to_degrees();
    let pos = match anchor {
        VfxAnchorSpace::Caster => caster,
        VfxAnchorSpace::Target => target,
        VfxAnchorSpace::WorldGround => [target[0], 0.025, target[2]],
        VfxAnchorSpace::CasterToTarget => {
            let t = u.clamp(0.0, 1.0);
            [caster[0] + dx * t, caster[1] + (target[1] - caster[1]) * t + (t * std::f32::consts::PI).sin() * 0.45, caster[2] + dz * t]
        }
    };
    (pos, yaw)
}

fn encode_blend_and_bloom(blend: VfxBlendMode, bloom_weight: f32, rgba: [f32; 4]) -> ([f32; 4], f32) {
    let bw = bloom_weight.clamp(0.0, 1.5);
    match blend {
        VfxBlendMode::PremulInk => ([rgba[0] * 0.22, rgba[1] * 0.22, rgba[2] * 0.26, rgba[3].clamp(0.0, 1.0)], (0.20 + bw * 0.18).clamp(0.15, 0.55)),
        VfxBlendMode::Alpha => ([rgba[0], rgba[1], rgba[2], rgba[3].clamp(0.0, 1.0)], (0.45 + bw * 0.35).clamp(0.25, 0.95)),
        VfxBlendMode::Additive => ([rgba[0], rgba[1], rgba[2], rgba[3].clamp(0.0, 1.0)], (0.55 + bw * 0.95).clamp(0.45, 2.0)),
    }
}

fn synthetic_circle_asset(motif: &str) -> &'static str {
    match motif.trim().to_ascii_lowercase().as_str() {
        "lotus" | "heal" => "__vfx_fx__:circle:lotus",
        "scorch" | "fire" => "__vfx_fx__:circle:scorch",
        "frost" | "ice" => "__vfx_fx__:circle:frost",
        "thunder" | "lightning" => "__vfx_fx__:circle:thunder",
        "talisman" | "seal" => "__vfx_fx__:circle:talisman",
        _ => "__vfx_fx__:circle:bagua",
    }
}

#[allow(clippy::too_many_arguments)]
fn make_instanced_draw(
    asset_id: &'static str, world_pos: [f32; 3], yaw_deg: f32, pitch_deg: f32, scale: f32,
    rgba: [f32; 4], sec_rgb: [f32; 3], progress: f32, intensity: f32, param: f32,
) -> SceneDrawRequest {
    let mut req = SceneDrawRequest::new(asset_id, world_pos);
    req.anim_name = None;
    req.cast_shadow = false;
    req.yaw_deg = yaw_deg;
    req.pitch_deg = pitch_deg;
    req.scale = scale.max(0.02);
    req.dye_tint = rgba;
    req.vfx_progress = progress.clamp(0.001, 1.0);
    req.vfx_intensity = intensity;
    req.vfx_param = param;
    req.vfx_secondary_color = [sec_rgb[0], sec_rgb[1], sec_rgb[2], 1.0];
    req
}

fn evaluate_track(tr: &VfxTrack, track_idx: usize, inst: &mut VfxGraphPlayInstance, u: f32, out: &mut VfxGraphFrameOutput) {
    let (pos, yaw) = resolve_track_anchor(tr.anchor, inst.caster_pos, inst.target_pos, u);
    let bit = if track_idx < 64 { 1u64 << track_idx } else { 0 };
    let first_trigger = bit != 0 && (inst.triggered_mask & bit) == 0;

    match &tr.emitter {
        VfxEmitterSpec::GroundDecal { motif, radius_curve, rotation_speed_deg, color_ramp } => {
            let (tint, intensity) = encode_blend_and_bloom(tr.blend, tr.bloom_weight, color_ramp.eval(u));
            let sec = color_ramp.eval(1.0);
            out.draws.push(make_instanced_draw(
                synthetic_circle_asset(motif), [pos[0], 0.028, pos[2]],
                yaw + rotation_speed_deg * (u * tr.duration_sec), 0.0, radius_curve.eval(u) * inst.scale,
                tint, [sec[0], sec[1], sec[2]], u, intensity, tr.bloom_weight,
            ));
        }
        VfxEmitterSpec::InkRibbon { width_curve, arc_deg, radius, tilt_deg, taper, color_ramp } => {
            let (tint, intensity) = encode_blend_and_bloom(tr.blend, tr.bloom_weight, color_ramp.eval(u));
            let sec = color_ramp.eval(0.95);
            let asset = if tr.blend == VfxBlendMode::PremulInk { "__vfx_fx__:slash:ink" } else { "__vfx_fx__:slash:sword" };
            out.draws.push(make_instanced_draw(
                asset, [pos[0], pos[1] + 0.72, pos[2]], yaw + arc_deg * (u - 0.5), *tilt_deg,
                (*radius * (0.75 + width_curve.eval(u) * 0.6)) * inst.scale,
                tint, [sec[0], sec[1], sec[2]], u, intensity, *taper,
            ));
        }
        VfxEmitterSpec::BranchLightning { branches, width, height, color_ramp, .. } => {
            let (tint, intensity) = encode_blend_and_bloom(tr.blend, tr.bloom_weight, color_ramp.eval(u));
            let sec = color_ramp.eval(0.0);
            out.draws.push(make_instanced_draw(
                "__vfx_fx__:beam:lightning", [pos[0], pos[1] + 0.15, pos[2]], yaw, 0.0,
                ((*height * 0.36) + (*width * 2.0)) * inst.scale,
                tint, [sec[0], sec[1], sec[2]], u, intensity, *branches as f32,
            ));
        }
        VfxEmitterSpec::Shockwave { inner_radius, outer_radius_curve, thickness, tilt_deg, color_ramp } => {
            let (tint, intensity) = encode_blend_and_bloom(tr.blend, tr.bloom_weight, color_ramp.eval(u));
            let sec = color_ramp.eval(0.85);
            let asset = if *thickness > 0.35 { "__vfx_fx__:barrier:gold" } else { "__vfx_fx__:burst:ring" };
            out.draws.push(make_instanced_draw(
                asset, [pos[0], pos[1] + 0.55, pos[2]], yaw, *tilt_deg,
                outer_radius_curve.eval(u).max(*inner_radius) * inst.scale,
                tint, [sec[0], sec[1], sec[2]], u, intensity, *thickness,
            ));
        }
        VfxEmitterSpec::Afterimage { ghost_count, trail_span, tint, alpha_curve } => {
            let (col4, intensity) = encode_blend_and_bloom(tr.blend, tr.bloom_weight, [tint[0], tint[1], tint[2], alpha_curve.eval(u).clamp(0.0, 1.0)]);
            let count = (*ghost_count).clamp(1, 4);
            let (dx, dz) = (inst.target_pos[0] - inst.caster_pos[0], inst.target_pos[2] - inst.caster_pos[2]);
            let len = (dx * dx + dz * dz).sqrt().max(0.01);
            for g in 0..count {
                let frac = (g as f32 + 1.0) / (count as f32 + 1.0);
                out.draws.push(make_instanced_draw(
                    "__vfx_fx__:orb:spirit",
                    [pos[0] - (dx / len) * (*trail_span * frac), pos[1] + 0.60, pos[2] - (dz / len) * (*trail_span * frac)],
                    yaw, 0.0, 0.65 * inst.scale * (1.0 - frac * 0.25),
                    [col4[0], col4[1], col4[2], col4[3] * (1.0 - frac * 0.45)], *tint, u, intensity, frac,
                ));
            }
        }
        VfxEmitterSpec::Particles { count, shape, speed, spread_deg, size_curve, gravity, swirl, color_ramp } => {
            if first_trigger {
                inst.triggered_mask |= bit;
                let (c0, c1) = (color_ramp.eval(0.0), color_ramp.eval(1.0));
                let rad = (spread_deg / 90.0).clamp(0.25, 1.8) * inst.scale;
                let dir = [(inst.target_pos[0] - inst.caster_pos[0]).clamp(-1.0, 1.0), 0.35, (inst.target_pos[2] - inst.caster_pos[2]).clamp(-1.0, 1.0)];
                let p_shape = match shape {
                    VfxParticleShape::Cone => ParticleEmitterShape::ConeDirected { dir, half_angle_rad: spread_deg.to_radians(), speed_min: speed * 0.65, speed_max: speed * 1.25 },
                    VfxParticleShape::Ring => ParticleEmitterShape::RingBurst { radius: rad * 0.55, speed_min: speed * 0.7, speed_max: speed * 1.3 },
                    VfxParticleShape::Helix => ParticleEmitterShape::HelixRise { radius: rad * 0.65, angular_vel: swirl.max(2.2), rise_speed: speed.max(0.8) },
                    VfxParticleShape::Vortex => ParticleEmitterShape::VortexInward { start_radius: rad * 1.2, pull_speed: speed.max(1.0), swirl_vel: swirl.max(2.6) },
                    VfxParticleShape::FallDrift => ParticleEmitterShape::FallDrift { spread_radius: rad, fall_speed: speed.max(0.9), drift_amp: 0.28 },
                };
                out.particle_bursts.push(ParticleEmitParams {
                    origin: [pos[0], pos[1] + 0.55, pos[2]], shape: p_shape, count: *count as usize, density: 1.0,
                    color_start: [c0[0], c0[1], c0[2]], color_end: [c1[0], c1[1], c1[2]],
                    size: size_curve.eval(0.25).clamp(0.04, 0.45), lifetime_sec: tr.duration_sec.clamp(0.15, 2.5),
                    gravity: *gravity, bounce_restitution: 0.25, velocity_stretch: 1.4,
                });
            }
        }
        VfxEmitterSpec::PointLight { color, intensity_curve, radius, flicker } => {
            let mod_i = intensity_curve.eval(u).max(0.0) * (1.0 + (u * 26.0).sin() * (*flicker * 0.35));
            if mod_i > 0.02 {
                out.point_lights.push(ScenePointLight::new([pos[0], pos[1] + 0.85, pos[2]], *color, mod_i, *radius * inst.scale, PointLightKind::SkillFlash));
            }
        }
        VfxEmitterSpec::CameraFeel { shake_amp, roll_deg, hitstop_ms, sfx_id } => {
            if first_trigger {
                inst.triggered_mask |= bit;
                if *shake_amp > 0.001 || roll_deg.abs() > 0.01 { out.camera_shakes.push((*shake_amp, *roll_deg)); }
                if *hitstop_ms > 0 { out.hitstops_ms.push(*hitstop_ms); }
                if let Some(sfx) = sfx_id { out.sfx_cues.push(sfx.clone()); }
            }
        }
    }
}

/// Bounded runtime player & parsed-blueprint cache for declarative `vfx_graph` timelines.
#[derive(Debug, Default)]
pub struct VfxGraphPlayer {
    cache: HashMap<String, Option<Arc<VfxGraphBlueprint>>>,
    active: Vec<VfxGraphPlayInstance>,
}

impl VfxGraphPlayer {
    pub fn new() -> Self { Self::default() }
    pub fn active_count(&self) -> usize { self.active.len() }
    pub fn clear_active(&mut self) { self.active.clear(); }

    pub fn invalidate_cache(&mut self, vfx_id: Option<&str>) {
        if let Some(id) = vfx_id { self.cache.remove(id); } else { self.cache.clear(); }
    }

    pub fn spawn_graph(&mut self, graph: Arc<VfxGraphBlueprint>, caster_pos: [f32; 3], target_pos: [f32; 3], scale: f32) {
        if self.active.len() >= MAX_ACTIVE_GRAPH_INSTANCES { self.active.remove(0); }
        self.active.push(VfxGraphPlayInstance { graph, caster_pos, target_pos, elapsed_sec: 0.0, scale: scale.clamp(0.25, 3.0), triggered_mask: 0 });
    }

    pub fn spawn_from_yaml(&mut self, yaml: &str, caster_pos: [f32; 3], target_pos: [f32; 3], scale: f32) -> Result<(), String> {
        self.spawn_graph(Arc::new(parse_vfx_graph_yaml(yaml)?), caster_pos, target_pos, scale);
        Ok(())
    }

    pub fn try_spawn_from_catalog(&mut self, catalog: &AssetCatalog, vfx_id: &str, caster_pos: [f32; 3], target_pos: [f32; 3], scale: f32) -> bool {
        let entry = self.cache.entry(vfx_id.to_string()).or_insert_with(|| {
            let val = catalog.resolve_visual(vfx_id).ok()?;
            parse_vfx_graph_blueprint(&val).ok().flatten().map(Arc::new)
        });
        if let Some(graph) = entry.clone() {
            self.spawn_graph(graph, caster_pos, target_pos, scale);
            true
        } else {
            false
        }
    }

    pub fn step_and_collect(&mut self, dt_sec: f32, out: &mut VfxGraphFrameOutput) {
        out.clear();
        let dt = dt_sec.clamp(0.0, 0.25);
        for inst in &mut self.active {
            inst.elapsed_sec += dt;
            let graph = Arc::clone(&inst.graph);
            for (idx, tr) in graph.tracks.iter().enumerate() {
                if inst.elapsed_sec >= tr.start_sec && inst.elapsed_sec <= tr.start_sec + tr.duration_sec {
                    let u = ((inst.elapsed_sec - tr.start_sec) / tr.duration_sec.max(1e-4)).clamp(0.0, 1.0);
                    evaluate_track(tr, idx, inst, u, out);
                }
            }
        }
        self.active.retain(|inst| inst.elapsed_sec <= inst.graph.duration_sec + 0.02);
    }
}
