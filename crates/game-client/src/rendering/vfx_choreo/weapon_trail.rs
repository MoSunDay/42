//! Dynamic 3D Weapon-Tip Ribbon Trail Generator (Catmull-Rom subdivided skeletal blade history).
//!
//! Samples live world-space `(guard, tip)` anchor points directly from each unit's animated
//! skeleton (`weapon_r`, or pet limb fallback) up to `MAX_TRAIL_SAMPLES = 16` nodes, subdividing
//! smooth calligraphic curves rendered by Shader 9's dry-brush Guofeng ink-wash (`飞白`) pass.

use std::collections::HashMap;
use std::sync::Arc;

use xianforge_core::core::ir::AssetModel;
use xianforge_core::core::math3d::{Mat4, Vec3};

use crate::anim_blend::{evaluate_blended_bone_palette, AnimBlendRequest};
use crate::catalog::AssetCatalog;
use crate::render_core::{CompiledMeshData, GpuVertex, SceneDrawRequest};

use super::types::{FLAG_UNLIT, SHADER_SLASH_RIBBON};

/// Maximum trailing history snapshots retained per active weapon ribbon.
pub const MAX_TRAIL_SAMPLES: usize = 16;

/// Prefix for per-frame dynamic ribbon meshes attached to `SceneDrawRequest.dynamic_mesh`.
pub const DYNAMIC_TRAIL_PREFIX: &str = "__dyn_trail__:";

/// Single world-space blade cross-section captured from a unit's animated skeleton.
#[derive(Debug, Clone, Copy)]
pub struct WeaponTrailSample {
    pub guard_w: Vec3,
    pub tip_w: Vec3,
    pub age_sec: f32,
}

/// Rolling ribbon history for one hero or pet weapon.
#[derive(Debug, Clone)]
pub struct WeaponRibbonTrail {
    pub samples: Vec<WeaponTrailSample>,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub max_age_sec: f32,
}

impl WeaponRibbonTrail {
    pub fn new(primary_color: [f32; 3], secondary_color: [f32; 3], max_age_sec: f32) -> Self {
        Self {
            samples: Vec::with_capacity(MAX_TRAIL_SAMPLES),
            primary_color,
            secondary_color,
            max_age_sec: max_age_sec.clamp(0.10, 0.55),
        }
    }

    pub fn push_sample(&mut self, guard_w: Vec3, tip_w: Vec3) {
        // Avoid degenerate zero-distance duplicates when standing completely still
        if let Some(last) = self.samples.last() {
            let tip_delta = (tip_w - last.tip_w).len();
            let guard_delta = (guard_w - last.guard_w).len();
            if tip_delta < 0.015 && guard_delta < 0.015 {
                return;
            }
        }
        if self.samples.len() >= MAX_TRAIL_SAMPLES {
            self.samples.remove(0);
        }
        self.samples.push(WeaponTrailSample {
            guard_w,
            tip_w,
            age_sec: 0.0,
        });
    }

    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        for s in &mut self.samples {
            s.age_sec += dt;
        }
        let max_age = self.max_age_sec;
        self.samples.retain(|s| s.age_sec < max_age);
    }

    pub fn is_drawable(&self) -> bool {
        self.samples.len() >= 2
    }

    /// Catmull-Rom subdivide the active `(guard, tip)` history into a smooth 3D dual-layer
    /// Guofeng blade ribbon: Pass 5 luminous razor arc + Pass 4 dry-brush dark-ink backing wake.
    pub fn build_ribbon_mesh(&self, asset_id: &str) -> Option<CompiledMeshData> {
        let n = self.samples.len();
        if n < 2 {
            return None;
        }
        let subdivs = 5usize;
        let total_pts = (n - 1) * subdivs + 1;

        let mut guards = Vec::with_capacity(total_pts);
        let mut tips = Vec::with_capacity(total_pts);
        let mut ages = Vec::with_capacity(total_pts);

        for seg in 0..(n - 1) {
            let i0 = seg.saturating_sub(1);
            let i1 = seg;
            let i2 = (seg + 1).min(n - 1);
            let i3 = (seg + 2).min(n - 1);
            let steps = if seg + 1 == n - 1 { subdivs + 1 } else { subdivs };
            for st in 0..steps {
                let t = st as f32 / subdivs as f32;
                let g = catmull_rom(
                    self.samples[i0].guard_w,
                    self.samples[i1].guard_w,
                    self.samples[i2].guard_w,
                    self.samples[i3].guard_w,
                    t,
                );
                let tp = catmull_rom(
                    self.samples[i0].tip_w,
                    self.samples[i1].tip_w,
                    self.samples[i2].tip_w,
                    self.samples[i3].tip_w,
                    t,
                );
                let age = self.samples[i1].age_sec
                    + (self.samples[i2].age_sec - self.samples[i1].age_sec) * t;
                guards.push(g);
                tips.push(tp);
                ages.push(age);
            }
        }

        let flags = SHADER_SLASH_RIBBON | FLAG_UNLIT;
        let mut additive_vertices = Vec::with_capacity(total_pts * 2);
        let mut additive_indices = Vec::with_capacity((total_pts - 1) * 6);
        let mut translucent_vertices = Vec::with_capacity(total_pts * 2);
        let mut translucent_indices = Vec::with_capacity((total_pts - 1) * 6);

        let mut bmin = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut bmax = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        let denom = (total_pts - 1).max(1) as f32;

        for i in 0..total_pts {
            let u = i as f32 / denom; // 0 = oldest tail, 1 = live weapon tip
            let age_fade = (1.0 - ages[i] / self.max_age_sec.max(0.05)).clamp(0.0, 1.0);
            let alpha = (u.powf(0.55) * age_fade).clamp(0.02, 0.98);
            let g = guards[i];
            let tp = tips[i];
            let span = tp - g;
            // Slightly narrow the tail so calligraphy ends in a sharp brush taper
            let taper = 0.25 + 0.75 * u.powf(0.45);
            let g_tapered = tp - span * taper;
            // Ink backing extends slightly past guard for bold dry-brush sumi-e wake
            let g_ink = tp - span * (taper * 1.18).min(1.25);

            for p in [g_ink, tp] {
                bmin = Vec3::new(bmin.x.min(p.x), bmin.y.min(p.y), bmin.z.min(p.z));
                bmax = Vec3::new(bmax.x.max(p.x), bmax.y.max(p.y), bmax.z.max(p.z));
            }

            // mat_params.z = 2.0 activates live ribbon-trail mode in Shader 9 (no sweep clipping)
            additive_vertices.push(GpuVertex {
                pos: [g_tapered.x, g_tapered.y, g_tapered.z],
                normal: [0.0, 1.0, 0.0],
                color: [1.0, 0.98, 0.92],
                mat_params: [u, -1.0, 2.0, alpha],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
            additive_vertices.push(GpuVertex {
                pos: [tp.x, tp.y, tp.z],
                normal: [0.0, 1.0, 0.0],
                color: [1.0, 0.99, 0.94],
                mat_params: [u, 1.0, 2.0, alpha],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });

            translucent_vertices.push(GpuVertex {
                pos: [g_ink.x, g_ink.y, g_ink.z],
                normal: [0.0, 1.0, 0.0],
                color: [0.08, 0.09, 0.14],
                mat_params: [u, -1.0, 2.0, alpha * 0.56],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
            translucent_vertices.push(GpuVertex {
                pos: [tp.x, tp.y, tp.z],
                normal: [0.0, 1.0, 0.0],
                color: [0.12, 0.14, 0.22],
                mat_params: [u, 1.0, 2.0, alpha * 0.42],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }

        for i in 0..(total_pts - 1) as u32 {
            let k = i * 2;
            let quad = [k, k + 1, k + 3, k, k + 3, k + 2];
            additive_indices.extend_from_slice(&quad);
            translucent_indices.extend_from_slice(&quad);
        }

        // Gilded Starlight outer-edge shimmer ribbon tracing the blade tip (Feibai ink + starlight dual layer!)
        let star_base = additive_vertices.len() as u32;
        for i in 0..total_pts {
            let u = i as f32 / denom;
            let age_fade = (1.0 - ages[i] / self.max_age_sec.max(0.05)).clamp(0.0, 1.0);
            let glint = (0.55 + 0.45 * (u * 18.0).sin().abs()) * u.powf(0.4) * age_fade;
            let span = tips[i] - guards[i];
            let tip_inner = tips[i] - span * 0.16;
            additive_vertices.push(GpuVertex {
                pos: [tip_inner.x, tip_inner.y, tip_inner.z],
                normal: [0.0, 1.0, 0.0],
                color: [1.0, 0.92, 0.62],
                mat_params: [u, -0.6, 2.0, (glint * 0.78).clamp(0.02, 0.92)],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
            additive_vertices.push(GpuVertex {
                pos: [tips[i].x, tips[i].y, tips[i].z],
                normal: [0.0, 1.0, 0.0],
                color: [1.0, 0.98, 0.86],
                mat_params: [u, 1.0, 2.0, (glint * 0.92).clamp(0.02, 0.96)],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
        for i in 0..(total_pts - 1) as u32 {
            let k = star_base + i * 2;
            additive_indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }

        Some(CompiledMeshData {
            asset_id: asset_id.to_string(),
            category: "vfx".to_string(),
            opaque_vertices: Vec::new(),
            opaque_indices: Vec::new(),
            translucent_vertices,
            translucent_indices,
            additive_vertices,
            additive_indices,
            bone_names: vec!["root".to_string()],
            ground_y: 0.0,
            shadow_radius: 0.0,
            bounds_min: bmin,
            bounds_max: bmax,
        })
    }
}

/// Pure Catmull-Rom spline interpolation for silky smooth 3D blade arcs.
pub fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    let eval = |a: f32, b: f32, c: f32, d: f32| -> f32 {
        0.5 * ((2.0 * b)
            + (-a + c) * t
            + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
            + (-a + 3.0 * b - 3.0 * c + d) * t3)
    };
    Vec3::new(
        eval(p0.x, p1.x, p2.x, p3.x),
        eval(p0.y, p1.y, p2.y, p3.y),
        eval(p0.z, p1.z, p2.z, p3.z),
    )
}

/// Inspect a compiled `AssetModel` to find its primary weapon/strike bone and local `(guard, tip)` span.
pub fn infer_weapon_bone_and_span(model: &AssetModel) -> (Vec<String>, usize, Vec3, Vec3) {
    let bone_names: Vec<String> = model.bones.keys().cloned().collect();
    let preferred = [
        "weapon_r", "hand_r", "forearm_r", "claw_r", "paw_fr", "wing_r", "head", "body",
    ];
    let bone_idx = preferred
        .iter()
        .find_map(|name| bone_names.iter().position(|b| b == name))
        .unwrap_or(0);
    let bone_name = bone_names
        .get(bone_idx)
        .map(String::as_str)
        .unwrap_or("root");

    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for part in &model.parts {
        if part.bone == bone_name {
            for v in &part.vertices {
                min_y = min_y.min(v.y);
                max_y = max_y.max(v.y);
            }
        }
    }
    if min_y.is_finite() && max_y.is_finite() && (max_y - min_y) >= 0.22 {
        let guard_y = (min_y + (max_y - min_y) * 0.16).clamp(-0.15, 0.55);
        let tip_y = max_y.clamp(guard_y + 0.35, 1.30);
        (bone_names, bone_idx, Vec3::new(0.0, guard_y, 0.0), Vec3::new(0.0, tip_y, 0.0))
    } else {
        (bone_names, bone_idx, Vec3::new(0.0, 0.08, 0.0), Vec3::new(0.0, 0.78, 0.0))
    }
}

/// Evaluate exact world-space `(guard_w, tip_w)` weapon anchor points from the live skeletal animation.
#[allow(clippy::too_many_arguments)]
pub fn sample_weapon_guard_tip_world(
    model: &AssetModel,
    anim_name: Option<&str>,
    time_sec: f32,
    anim_blend: Option<&AnimBlendRequest>,
    world_pos: [f32; 3],
    yaw_deg: f32,
    scale: f32,
) -> (Vec3, Vec3) {
    let (bone_names, bone_idx, guard_local, tip_local) = infer_weapon_bone_and_span(model);
    let palette = evaluate_blended_bone_palette(model, &bone_names, anim_name, time_sec, anim_blend);
    let col = palette.bones[bone_idx.min(31)];
    // Convert column-major GPU bone matrix back to row-major `Mat4`
    let bone_mat = Mat4 {
        m: [
            [col[0][0], col[1][0], col[2][0], col[3][0]],
            [col[0][1], col[1][1], col[2][1], col[3][1]],
            [col[0][2], col[1][2], col[2][2], col[3][2]],
            [col[0][3], col[1][3], col[2][3], col[3][3]],
        ],
    };
    let entity_model = Mat4::trs(world_pos, [0.0, yaw_deg, 0.0], [scale, scale, scale]);
    let world_bone = entity_model.mul(&bone_mat);
    (
        world_bone.transform_point(guard_local),
        world_bone.transform_point(tip_local),
    )
}

/// Per-battle manager tracking active weapon ribbon trails and lazily cached skeletal models.
#[derive(Debug, Default)]
pub struct WeaponTrailManager {
    trails: HashMap<String, WeaponRibbonTrail>,
    skeleton_cache: HashMap<String, AssetModel>,
}

impl WeaponTrailManager {
    pub fn clear(&mut self) {
        self.trails.clear();
    }

    pub fn active_trail_count(&self) -> usize {
        self.trails.values().filter(|t| t.is_drawable()).count()
    }

    pub fn record_sample(
        &mut self,
        unit_key: &str,
        guard_w: Vec3,
        tip_w: Vec3,
        primary_color: [f32; 3],
        secondary_color: [f32; 3],
    ) {
        let entry = self
            .trails
            .entry(unit_key.to_string())
            .or_insert_with(|| WeaponRibbonTrail::new(primary_color, secondary_color, 0.28));
        entry.primary_color = primary_color;
        entry.secondary_color = secondary_color;
        entry.push_sample(guard_w, tip_w);
    }

    /// Sample weapon anchor directly from `catalog` visual asset (cached in memory after first swing).
    #[allow(clippy::too_many_arguments)]
    pub fn sample_from_catalog(
        &mut self,
        catalog: &AssetCatalog,
        unit_key: &str,
        asset_id: &str,
        anim_name: Option<&str>,
        time_sec: f32,
        anim_blend: Option<&AnimBlendRequest>,
        world_pos: [f32; 3],
        yaw_deg: f32,
        scale: f32,
        primary_color: [f32; 3],
        secondary_color: [f32; 3],
    ) {
        if !self.skeleton_cache.contains_key(asset_id) {
            if let Ok(model) = catalog.compile_visual(asset_id) {
                self.skeleton_cache.insert(asset_id.to_string(), model);
            } else {
                return;
            }
        }
        if let Some(model) = self.skeleton_cache.get(asset_id) {
            let (guard_w, tip_w) = sample_weapon_guard_tip_world(
                model, anim_name, time_sec, anim_blend, world_pos, yaw_deg, scale,
            );
            self.record_sample(unit_key, guard_w, tip_w, primary_color, secondary_color);
        }
    }

    pub fn tick(&mut self, dt_sec: f32) {
        for trail in self.trails.values_mut() {
            trail.tick(dt_sec);
        }
        self.trails.retain(|_, t| !t.samples.is_empty());
    }

    /// Emit `SceneDrawRequest` entries with attached dynamic Catmull-Rom meshes for every live ribbon.
    pub fn append_draws(&self, out: &mut Vec<SceneDrawRequest>) {
        for (unit_key, trail) in &self.trails {
            let asset_id = format!("{DYNAMIC_TRAIL_PREFIX}{unit_key}");
            if let Some(mesh) = trail.build_ribbon_mesh(&asset_id) {
                let mut req = SceneDrawRequest::new(asset_id, [0.0, 0.0, 0.0]);
                req.anim_name = None;
                req.cast_shadow = false;
                req.scale = 1.0;
                req.vfx_progress = 0.0;
                req.vfx_intensity = 1.50;
                let p = trail.primary_color;
                let s = trail.secondary_color;
                req.dye_tint = [p[0], p[1], p[2], 0.92];
                req.vfx_secondary_color = [s[0], s[1], s[2], 1.0];
                req.dynamic_mesh = Some(Arc::new(mesh));
                out.push(req);
            }
        }
    }
}
