//! Procedural Branched Dynamic Lightning Generator (45ms seed jitter, main trunk + secondary forks)
//! and Volumetric Fresnel Spirit Pillar Builder (soft grazing fade + counter-rotating spirit helices).

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;

use crate::render_core::{CompiledMeshData, GpuVertex};

use super::super::types::{FLAG_UNLIT, SHADER_VFX_CORE};

/// Jitter re-seed interval for branched dynamic lightning arcs (45ms = ~22Hz electric crackle).
pub const LIGHTNING_JITTER_INTERVAL_SEC: f32 = 0.045;

/// Number of pre-compiled deterministic jitter seeds cycled seamlessly with zero per-frame allocs.
pub const LIGHTNING_JITTER_SEEDS: u32 = 8;

fn hash_f32(seed: u32, idx: u32) -> f32 {
    let mut x = seed
        .wrapping_mul(747_796_405)
        .wrapping_add(idx.wrapping_mul(2_891_336_453))
        .wrapping_add(277_803_737);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    x ^= x >> 22;
    (x as f32) / (u32::MAX as f32) * 2.0 - 1.0
}

#[allow(clippy::too_many_arguments)]
fn append_polyline_ribbon(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    pts: &[Vec3],
    base_width: f32,
    taper_end: f32,
    color: [f32; 3],
    emissive_mode: f32,
    opacity: f32,
) {
    if pts.len() < 2 {
        return;
    }
    let flags = SHADER_VFX_CORE | FLAG_UNLIT;
    let last_idx = (pts.len() - 1) as f32;

    // Two orthogonal crossed ribbon planes so lightning reads crisply from every 2.5D camera angle
    for plane in 0..2 {
        let base = verts.len() as u32;
        for (i, &p) in pts.iter().enumerate() {
            let u = i as f32 / last_idx;
            let tangent = if i == 0 {
                pts[1] - pts[0]
            } else if i + 1 == pts.len() {
                pts[i] - pts[i - 1]
            } else {
                pts[i + 1] - pts[i - 1]
            }
            .normalized();
            let ref_axis = if tangent.y.abs() < 0.85 {
                Vec3::new(0.0, 1.0, 0.0)
            } else {
                Vec3::new(1.0, 0.0, 0.0)
            };
            let side_a = tangent.cross(ref_axis).normalized();
            let side_b = tangent.cross(side_a).normalized();
            let side = if plane == 0 { side_a } else { side_b };
            let w = base_width * (1.0 - u * (1.0 - taper_end));

            let p_l = p - side * w;
            let p_r = p + side * w;
            verts.push(GpuVertex {
                pos: [p_l.x, p_l.y, p_l.z],
                normal: [side_b.x, side_b.y, side_b.z],
                color,
                mat_params: [u, -1.0, emissive_mode, opacity],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
            verts.push(GpuVertex {
                pos: [p_r.x, p_r.y, p_r.z],
                normal: [side_b.x, side_b.y, side_b.z],
                color,
                mat_params: [u, 1.0, emissive_mode, opacity],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
        for i in 0..(pts.len() - 1) as u32 {
            let k = base + i * 2;
            inds.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
}

/// Build a branched jagged lightning bolt between arbitrary 3D world/local points `start -> end`.
/// Generates a blazing main trunk + 3..4 forked secondary arcs from `seed`.
pub fn build_world_branched_lightning_mesh(
    asset_id: &str,
    start: Vec3,
    end: Vec3,
    seed: u32,
    trunk_width: f32,
    branch_count: usize,
) -> CompiledMeshData {
    let segs = 12usize;
    let delta = end - start;
    let len = delta.len().max(0.2);
    let dir = delta.normalized();
    let ref_up = if dir.y.abs() < 0.85 {
        Vec3::new(0.0, 1.0, 0.0)
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let basis_x = dir.cross(ref_up).normalized();
    let basis_z = dir.cross(basis_x).normalized();

    let mut trunk = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let base_p = start + delta * u;
        let env = (u * std::f32::consts::PI).sin();
        let amp = len * 0.11 * env;
        let jx = hash_f32(seed, i as u32 * 3 + 1) * amp;
        let jz = hash_f32(seed, i as u32 * 3 + 2) * amp;
        trunk.push(base_p + basis_x * jx + basis_z * jz);
    }

    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();

    // Hot white-electric inner core (emissive >= 2.5 triggers electric crackle mode in Shader 5)
    append_polyline_ribbon(
        &mut additive_vertices,
        &mut additive_indices,
        &trunk,
        trunk_width,
        0.72,
        [1.0, 0.99, 1.0],
        2.95,
        0.96,
    );
    // Wider colored plasma halo wrapping the main trunk
    append_polyline_ribbon(
        &mut additive_vertices,
        &mut additive_indices,
        &trunk,
        trunk_width * 2.1,
        0.65,
        [0.86, 0.88, 1.0],
        2.65,
        0.52,
    );

    // Forked secondary electric branches shooting outward from mid-trunk joints
    for b in 0..branch_count.min(5) {
        let joint = (2 + (b * 2) % (segs - 3)).min(segs - 2);
        let origin = trunk[joint];
        let side_sign = if (b as u32 + seed).is_multiple_of(2) { 1.0 } else { -1.0 };
        let b_dir = (dir * 0.65
            + basis_x * (side_sign * (0.45 + 0.30 * hash_f32(seed, 50 + b as u32).abs()))
            + basis_z * (hash_f32(seed, 80 + b as u32) * 0.55))
            .normalized();
        let b_len = len * (0.26 + 0.14 * hash_f32(seed, 110 + b as u32).abs());
        let b_segs = 5usize;
        let mut branch_pts = Vec::with_capacity(b_segs + 1);
        for j in 0..=b_segs {
            let bu = j as f32 / b_segs as f32;
            let bp = origin + b_dir * (b_len * bu);
            let jitter = b_len * 0.14 * (bu * std::f32::consts::PI).sin();
            let bx = hash_f32(seed + 17 * (b as u32 + 1), j as u32 * 5 + 3) * jitter;
            let bz = hash_f32(seed + 31 * (b as u32 + 1), j as u32 * 5 + 7) * jitter;
            branch_pts.push(bp + basis_x * bx + basis_z * bz);
        }
        append_polyline_ribbon(
            &mut additive_vertices,
            &mut additive_indices,
            &branch_pts,
            trunk_width * 0.58,
            0.18,
            [0.94, 0.96, 1.0],
            2.80,
            0.88,
        );
    }

    let mut bmin = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut bmax = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for v in &additive_vertices {
        bmin = Vec3::new(bmin.x.min(v.pos[0]), bmin.y.min(v.pos[1]), bmin.z.min(v.pos[2]));
        bmax = Vec3::new(bmax.x.max(v.pos[0]), bmax.y.max(v.pos[1]), bmax.z.max(v.pos[2]));
    }

    CompiledMeshData {
        asset_id: asset_id.to_string(),
        category: "vfx".to_string(),
        opaque_vertices: Vec::new(),
        opaque_indices: Vec::new(),
        translucent_vertices: Vec::new(),
        translucent_indices: Vec::new(),
        additive_vertices,
        additive_indices,
        bone_names: vec!["root".to_string()],
        ground_y: 0.0,
        shadow_radius: 0.0,
        bounds_min: bmin,
        bounds_max: bmax,
    }
}

/// Compile sky-drop (`lightning`) or horizontal arc (`chain`) branched lightning for `compile_synthetic_vfx_mesh`.
pub(super) fn build_branched_lightning_mesh(
    spec: &str,
    is_chain: bool,
    seed: u32,
) -> CompiledMeshData {
    let (start, end, width, forks) = if is_chain {
        (Vec3::new(0.0, 0.0, -0.92), Vec3::new(0.0, 0.0, 0.92), 0.072, 3)
    } else {
        (Vec3::new(0.0, 1.35, 0.0), Vec3::new(0.0, -1.25, 0.0), 0.088, 4)
    };
    build_world_branched_lightning_mesh(
        &format!("__vfx_fx__:{spec}"),
        start,
        end,
        seed % LIGHTNING_JITTER_SEEDS,
        width,
        forks,
    )
}

#[allow(clippy::too_many_arguments)]
fn append_pillar_cylinder(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    r_bottom: f32,
    r_top: f32,
    height: f32,
    radial_segs: usize,
    y_segs: usize,
    color: [f32; 3],
    emissive_mode: f32,
    opacity: f32,
) {
    let flags = SHADER_VFX_CORE | FLAG_UNLIT;
    let base = verts.len() as u32;
    let half_h = height * 0.5;
    for iy in 0..=y_segs {
        let v = iy as f32 / y_segs as f32;
        let y = -half_h + v * height;
        let r = r_bottom + (r_top - r_bottom) * v;
        for ix in 0..=radial_segs {
            let u = ix as f32 / radial_segs as f32;
            let a = u * TAU;
            let (sa, ca) = a.sin_cos();
            verts.push(GpuVertex {
                pos: [ca * r, y, sa * r],
                normal: [ca, 0.0, sa],
                color,
                mat_params: [u, v, emissive_mode, opacity],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
    }
    let stride = (radial_segs + 1) as u32;
    for iy in 0..y_segs as u32 {
        for ix in 0..radial_segs as u32 {
            let a = base + iy * stride + ix;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            inds.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

/// Build a layered Fresnel-softened Volumetric Spirit Light Pillar (heal / revive / summon / major artifact).
/// Encodes `emissive_mode = 2.15` to engage Shader 5's volumetric Fresnel & helical ascending aura branch.
pub(super) fn build_volumetric_pillar_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let mut translucent_vertices = Vec::new();
    let mut translucent_indices = Vec::new();
    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();

    let (height, outer_r, inner_r) = match variant {
        "revive" | "pillar" => (2.90f32, 0.52f32, 0.28f32),
        "summon" => (2.55, 0.46, 0.24),
        _ => (2.45, 0.44, 0.24), // holy
    };

    // Outer translucent atmospheric aura cylinder (soft volumetric silhouette)
    append_pillar_cylinder(
        &mut translucent_vertices,
        &mut translucent_indices,
        outer_r * 1.12,
        outer_r * 0.90,
        height,
        18,
        4,
        [0.90, 0.96, 1.0],
        2.10,
        0.42,
    );
    // Mid additive helical spirit stream cylinder
    append_pillar_cylinder(
        &mut additive_vertices,
        &mut additive_indices,
        inner_r * 1.15,
        inner_r * 0.88,
        height,
        18,
        4,
        [1.0, 0.98, 0.92],
        2.18,
        0.78,
    );
    // Bright narrow inner core spindle
    append_pillar_cylinder(
        &mut additive_vertices,
        &mut additive_indices,
        inner_r * 0.45,
        inner_r * 0.32,
        height * 0.94,
        12,
        3,
        [1.0, 0.99, 0.95],
        2.25,
        0.92,
    );

    CompiledMeshData {
        asset_id: format!("__vfx_fx__:{spec}"),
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
        bounds_min: Vec3::new(-outer_r * 1.2, -height * 0.5, -outer_r * 1.2),
        bounds_max: Vec3::new(outer_r * 1.2, height * 0.5, outer_r * 1.2),
    }
}
