//! Directed Velocity-Stretched GPU Particle Pool (`MAX_PARTICLES = 1024`).
//!
//! Supports 5 physical emitter shapes (`ConeDirected`, `RingBurst`, `HelixRise`, `VortexInward`,
//! `FallDrift`), gravity + ground bounce, live velocity-vector quad stretching, and `particle_density`
//! scaling — compiled each frame into a single batched zero-bone GPU mesh (`1 draw call`).

use std::f32::consts::TAU;
use std::sync::Arc;

use xianforge_core::core::math3d::Vec3;

use crate::render_core::{CompiledMeshData, GpuVertex, SceneDrawRequest};

use super::types::{FLAG_UNLIT, SHADER_VFX_CORE};

/// Hard cap on live particles inside the ring pool (strict O(1) bounded memory).
pub const MAX_PARTICLES: usize = 1024;

/// Dynamic asset key for the single-draw-call batched particle mesh.
pub const DYNAMIC_PARTICLES_ASSET_ID: &str = "__dyn_particles__:battle";

/// Five commercial-grade directed & volumetric emitter geometries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParticleEmitterShape {
    /// Directional cone spraying along impact normal / blade slash tangent.
    ConeDirected { dir: [f32; 3], half_angle_rad: f32, speed_min: f32, speed_max: f32 },
    /// Ground-hugging expanding radial shockwave dust / ember ring.
    RingBurst { radius: f32, speed_min: f32, speed_max: f32 },
    /// Helical ascending spirit / healing motes swirling upward around `origin`.
    HelixRise { radius: f32, angular_vel: f32, rise_speed: f32 },
    /// Inward suction vortex pulling spirit motes toward `origin` during cast anticipation.
    VortexInward { start_radius: f32, pull_speed: f32, swirl_vel: f32 },
    /// Gentle drifting cherry petals / healing dew / Kunlun snow falling from aloft.
    FallDrift { spread_radius: f32, fall_speed: f32, drift_amp: f32 },
}

/// Complete emission specification (respects `CombatMotionSpec.particle_density`).
#[derive(Debug, Clone, Copy)]
pub struct ParticleEmitParams {
    pub origin: [f32; 3],
    pub shape: ParticleEmitterShape,
    pub count: usize,
    pub density: f32,
    pub color_start: [f32; 3],
    pub color_end: [f32; 3],
    pub size: f32,
    pub lifetime_sec: f32,
    pub gravity: f32,
    pub bounce_restitution: f32,
    pub velocity_stretch: f32,
}

#[derive(Debug, Clone, Copy)]
enum ParticleMotionKind {
    Ballistic,
    Helix { center: Vec3, angular_vel: f32 },
    Vortex { center: Vec3, pull_speed: f32, swirl_vel: f32 },
    Drift { drift_amp: f32, phase: f32 },
}

#[derive(Debug, Clone, Copy)]
struct Particle {
    pos: Vec3,
    vel: Vec3,
    color_start: [f32; 3],
    color_end: [f32; 3],
    size: f32,
    age_sec: f32,
    lifetime_sec: f32,
    gravity: f32,
    bounce_restitution: f32,
    velocity_stretch: f32,
    motion: ParticleMotionKind,
    bounced_count: u8,
}

/// Bounded ring-pool particle engine rendering up to `1024` velocity-stretched particles in 1 draw call.
#[derive(Debug, Clone)]
pub struct DirectedParticlePool {
    particles: Vec<Particle>,
    rng_state: u32,
    overwrite_cursor: usize,
    total_bounces: u64,
}

impl Default for DirectedParticlePool {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectedParticlePool {
    pub fn new() -> Self {
        Self {
            particles: Vec::with_capacity(256),
            rng_state: 0x5EED_2026,
            overwrite_cursor: 0,
            total_bounces: 0,
        }
    }

    pub fn clear(&mut self) {
        self.particles.clear();
        self.overwrite_cursor = 0;
    }

    pub fn active_count(&self) -> usize {
        self.particles.len()
    }

    pub fn total_ground_bounces(&self) -> u64 {
        self.total_bounces
    }

    /// Mean velocity vector of all currently active particles (useful for directional diagnostics).
    pub fn mean_velocity(&self) -> Vec3 {
        if self.particles.is_empty() {
            return Vec3::ZERO;
        }
        let mut sum = Vec3::ZERO;
        for p in &self.particles {
            sum = sum + p.vel;
        }
        sum * (1.0 / self.particles.len() as f32)
    }

    fn next_u01(&mut self) -> f32 {
        // Fast deterministic xorshift32
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x.max(1);
        (x as f32) / (u32::MAX as f32)
    }

    fn push_particle(&mut self, p: Particle) {
        if self.particles.len() < MAX_PARTICLES {
            self.particles.push(p);
        } else {
            let idx = self.overwrite_cursor % MAX_PARTICLES;
            self.particles[idx] = p;
            self.overwrite_cursor = (idx + 1) % MAX_PARTICLES;
        }
    }

    /// Emit particles shaped by `params.shape`, scaled cleanly by `params.density`.
    pub fn emit(&mut self, params: ParticleEmitParams) {
        let density = params.density.clamp(0.15, 3.0);
        let target_count = ((params.count as f32) * density).round().max(1.0) as usize;
        let emit_count = target_count.min(MAX_PARTICLES);
        let origin = Vec3::new(params.origin[0], params.origin[1], params.origin[2]);
        let base_life = params.lifetime_sec.clamp(0.08, 2.5);
        let base_size = params.size.clamp(0.02, 0.40);

        for _ in 0..emit_count {
            let r1 = self.next_u01();
            let r2 = self.next_u01();
            let r3 = self.next_u01();
            let life = base_life * (0.76 + 0.42 * r3);
            let size = base_size * (0.72 + 0.56 * r2);

            let (pos, vel, motion) = match params.shape {
                ParticleEmitterShape::ConeDirected { dir, half_angle_rad, speed_min, speed_max } => {
                    let axis = Vec3::new(dir[0], dir[1], dir[2]).normalized();
                    let ref_up = if axis.y.abs() < 0.85 { Vec3::UP } else { Vec3::new(1.0, 0.0, 0.0) };
                    let u_ax = axis.cross(ref_up).normalized();
                    let v_ax = axis.cross(u_ax).normalized();
                    let phi = r1 * TAU;
                    let theta = r2.sqrt() * half_angle_rad.clamp(0.02, 1.45);
                    let (st, ct) = theta.sin_cos();
                    let (sp, cp) = phi.sin_cos();
                    let vdir = (axis * ct + (u_ax * cp + v_ax * sp) * st).normalized();
                    (origin, vdir * (speed_min + (speed_max - speed_min) * r3), ParticleMotionKind::Ballistic)
                }
                ParticleEmitterShape::RingBurst { radius, speed_min, speed_max } => {
                    let (sa, ca) = (r1 * TAU).sin_cos();
                    let rad = radius.max(0.05) * (0.65 + 0.45 * r2);
                    let spd = speed_min + (speed_max - speed_min) * r3;
                    (
                        Vec3::new(origin.x + ca * rad, origin.y.max(0.04), origin.z + sa * rad),
                        Vec3::new(ca * spd, 0.25 + 0.55 * r2, sa * spd),
                        ParticleMotionKind::Ballistic,
                    )
                }
                ParticleEmitterShape::HelixRise { radius, angular_vel, rise_speed } => {
                    let (sa, ca) = (r1 * TAU).sin_cos();
                    let rad = radius.max(0.10) * (0.65 + 0.55 * r2);
                    (
                        Vec3::new(origin.x + ca * rad, origin.y + r3 * 0.25, origin.z + sa * rad),
                        Vec3::new(-sa * angular_vel * rad, rise_speed * (0.75 + 0.45 * r2), ca * angular_vel * rad),
                        ParticleMotionKind::Helix { center: origin, angular_vel },
                    )
                }
                ParticleEmitterShape::VortexInward { start_radius, pull_speed, swirl_vel } => {
                    let (sa, ca) = (r1 * TAU).sin_cos();
                    let rad = start_radius.max(0.25) * (0.65 + 0.50 * r2);
                    let pos = Vec3::new(origin.x + ca * rad, origin.y + (r3 - 0.35) * 0.65, origin.z + sa * rad);
                    let vel = (origin - pos).normalized() * pull_speed + Vec3::new(-sa, 0.0, ca) * swirl_vel;
                    (pos, vel, ParticleMotionKind::Vortex { center: origin, pull_speed, swirl_vel })
                }
                ParticleEmitterShape::FallDrift { spread_radius, fall_speed, drift_amp } => {
                    let (sa, ca) = (r1 * TAU).sin_cos();
                    let rad = spread_radius.max(0.15) * r2.sqrt();
                    (
                        Vec3::new(origin.x + ca * rad, origin.y + 0.85 + r3 * 1.15, origin.z + sa * rad),
                        Vec3::new((r2 - 0.5) * drift_amp, -fall_speed * (0.75 + 0.45 * r3), (r1 - 0.5) * drift_amp),
                        ParticleMotionKind::Drift { drift_amp, phase: r1 * TAU },
                    )
                }
            };

            self.push_particle(Particle {
                pos,
                vel,
                color_start: params.color_start,
                color_end: params.color_end,
                size,
                age_sec: 0.0,
                lifetime_sec: life,
                gravity: params.gravity,
                bounce_restitution: params.bounce_restitution.clamp(0.0, 0.75),
                velocity_stretch: params.velocity_stretch.clamp(0.0, 0.16),
                motion,
                bounced_count: 0,
            });
        }
    }

    /// Integrate velocities, gravity, ground bounce, vortex/helix swirl, and expire dead particles.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        if dt <= 0.0 {
            return;
        }
        let mut bounces = 0u64;
        for p in &mut self.particles {
            p.age_sec += dt;
            match p.motion {
                ParticleMotionKind::Ballistic => {
                    p.vel.y -= p.gravity * dt;
                    p.pos = p.pos + p.vel * dt;
                    if p.bounce_restitution > 0.01 && p.pos.y < 0.03 && p.vel.y < 0.0 {
                        p.pos.y = 0.03;
                        p.vel.y = -p.vel.y * p.bounce_restitution;
                        p.vel.x *= 0.76;
                        p.vel.z *= 0.76;
                        p.bounced_count = p.bounced_count.saturating_add(1);
                        bounces += 1;
                    }
                }
                ParticleMotionKind::Helix { center, angular_vel } => {
                    let rel_x = p.pos.x - center.x;
                    let rel_z = p.pos.z - center.z;
                    let (sa, ca) = (angular_vel * dt).sin_cos();
                    let nx = rel_x * ca - rel_z * sa;
                    let nz = rel_x * sa + rel_z * ca;
                    let prev = p.pos;
                    p.pos = Vec3::new(center.x + nx, p.pos.y + p.vel.y * dt, center.z + nz);
                    p.vel = (p.pos - prev) * (1.0 / dt.max(1e-4));
                }
                ParticleMotionKind::Vortex { center, pull_speed, swirl_vel } => {
                    let to_c = center - p.pos;
                    let dist = to_c.len().max(0.05);
                    let inward = to_c * (1.0 / dist);
                    let tangent = Vec3::new(-inward.z, 0.0, inward.x);
                    p.vel = inward * pull_speed + tangent * swirl_vel;
                    p.pos = p.pos + p.vel * dt;
                }
                ParticleMotionKind::Drift { drift_amp, phase } => {
                    let sway = (p.age_sec * 4.2 + phase).sin() * drift_amp;
                    p.vel.x = sway;
                    p.vel.y -= p.gravity * 0.15 * dt;
                    p.pos = p.pos + p.vel * dt;
                    if p.pos.y < 0.02 {
                        p.pos.y = 0.02;
                        p.vel.y = 0.0;
                    }
                }
            }
        }
        self.total_bounces += bounces;
        self.particles.retain(|p| p.age_sec < p.lifetime_sec);
    }

    /// Build a single zero-bone batched additive GPU mesh for ALL active velocity-stretched particles.
    pub fn build_batched_mesh(&self, cam_right: Vec3, cam_up: Vec3) -> Option<CompiledMeshData> {
        if self.particles.is_empty() {
            return None;
        }
        let cam_fwd = cam_right.cross(cam_up).normalized();
        let flags = SHADER_VFX_CORE | FLAG_UNLIT;
        let mut verts = Vec::with_capacity(self.particles.len() * 4);
        let mut inds = Vec::with_capacity(self.particles.len() * 6);
        let mut bmin = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut bmax = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);

        for p in &self.particles {
            let u = (p.age_sec / p.lifetime_sec.max(0.01)).clamp(0.0, 1.0);
            let alpha = ((1.0 - u) * (u * 8.0).min(1.0)).clamp(0.02, 0.96);
            let sz = p.size * (1.0 - u * 0.55);
            let col = [
                p.color_start[0] + (p.color_end[0] - p.color_start[0]) * u,
                p.color_start[1] + (p.color_end[1] - p.color_start[1]) * u,
                p.color_start[2] + (p.color_end[2] - p.color_start[2]) * u,
            ];

            let speed = p.vel.len();
            let (axis_a, axis_b) = if p.velocity_stretch > 0.001 && speed > 0.35 {
                let vdir = p.vel * (1.0 / speed);
                let perp = cam_fwd.cross(vdir);
                let side = if perp.len() > 1e-3 { perp.normalized() } else { cam_right };
                let stretch_len = (sz + speed * p.velocity_stretch).min(sz * 6.5);
                (vdir * stretch_len, side * (sz * 0.62))
            } else {
                (cam_right * sz, cam_up * sz)
            };

            let corners = [
                p.pos - axis_a - axis_b,
                p.pos + axis_a - axis_b,
                p.pos + axis_a + axis_b,
                p.pos - axis_a + axis_b,
            ];
            let base = verts.len() as u32;
            for c in corners {
                bmin = Vec3::new(bmin.x.min(c.x), bmin.y.min(c.y), bmin.z.min(c.z));
                bmax = Vec3::new(bmax.x.max(c.x), bmax.y.max(c.y), bmax.z.max(c.z));
                verts.push(GpuVertex {
                    pos: [c.x, c.y, c.z],
                    normal: [cam_fwd.x, cam_fwd.y, cam_fwd.z],
                    color: col,
                    mat_params: [0.5, 0.5, 1.35, alpha],
                    flags_and_bone: flags,
                    ..GpuVertex::default()
                });
            }
            inds.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }

        Some(CompiledMeshData {
            asset_id: DYNAMIC_PARTICLES_ASSET_ID.to_string(),
            category: "vfx".to_string(),
            opaque_vertices: Vec::new(),
            opaque_indices: Vec::new(),
            translucent_vertices: Vec::new(),
            translucent_indices: Vec::new(),
            additive_vertices: verts,
            additive_indices: inds,
            bone_names: vec!["root".to_string()],
            ground_y: 0.0,
            shadow_radius: 0.0,
            bounds_min: bmin,
            bounds_max: bmax,
        })
    }

    /// Append a single batched zero-bone `SceneDrawRequest` when any particles are active.
    pub fn append_draw(&self, cam_right: Vec3, cam_up: Vec3, out: &mut Vec<SceneDrawRequest>) {
        if let Some(mesh) = self.build_batched_mesh(cam_right, cam_up) {
            let mut req = SceneDrawRequest::new(DYNAMIC_PARTICLES_ASSET_ID, [0.0, 0.0, 0.0]);
            req.anim_name = None;
            req.cast_shadow = false;
            req.vfx_progress = 0.0;
            req.vfx_intensity = 1.55;
            req.dynamic_mesh = Some(Arc::new(mesh));
            out.push(req);
        }
    }
}
