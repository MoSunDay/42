//! Synthetic GPU instant burst particles, parabolic energy orbs, and sky/chain lightning beams.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;

use crate::render_core::{CompiledMeshData, GpuVertex};

use super::super::types::{FLAG_UNLIT, SHADER_SLASH_RIBBON, SHADER_VFX_BURST, SHADER_VFX_CORE};
use super::shapes::append_uv_sphere;

pub(super) fn build_burst_particles_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let mode = match variant {
        "sparks" => 0.0f32,
        "petals" => 1.0,
        "thunder" => 2.0,
        "shards" => 3.0,
        "feathers" => 4.0,
        _ => 5.0, // heal
    };
    let count = 48usize;
    let mut verts = Vec::with_capacity(count * 4);
    let mut inds = Vec::with_capacity(count * 6);
    let flags = SHADER_VFX_BURST | FLAG_UNLIT;
    let corners = [[-1.0f32, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

    for i in 0..count {
        let f = i as f32;
        let dir_angle = (f * 2.399963) % TAU; // golden-angle distribution for natural radial spread
        let speed_n = ((f * 17.31 + 0.13).sin() * 0.5 + 0.5).clamp(0.15, 1.0);
        let seed = ((f * 43.73 + 0.71).sin() * 0.5 + 0.5).clamp(0.05, 0.98);
        let base = verts.len() as u32;
        for uv in corners {
            verts.push(GpuVertex {
                pos: [0.0, 0.0, 0.0],
                normal: [dir_angle, speed_n, seed],
                color: [1.0, 0.96, 0.88],
                mat_params: [uv[0], uv[1], mode, 0.92],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
        inds.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    CompiledMeshData {
        asset_id: format!("__vfx_fx__:{spec}"),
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
        bounds_min: Vec3::new(-1.5, -0.2, -1.5),
        bounds_max: Vec3::new(1.5, 2.0, 1.5),
    }
}

pub(super) fn build_energy_orb_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();
    let core_r = if variant == "fire" { 0.24 } else { 0.20 };
    // White-hot inner core + colored outer halo + trailing energy ribbon
    append_uv_sphere(
        &mut additive_vertices,
        &mut additive_indices,
        core_r * 0.62,
        core_r * 0.62,
        core_r * 0.72,
        6,
        10,
        SHADER_VFX_CORE | FLAG_UNLIT,
        [1.0, 0.99, 0.94],
        1.0,
        0.96,
    );
    append_uv_sphere(
        &mut additive_vertices,
        &mut additive_indices,
        core_r * 1.25,
        core_r * 1.15,
        core_r * 1.45,
        8,
        12,
        SHADER_VFX_CORE | FLAG_UNLIT,
        [1.0, 0.92, 0.84],
        0.95,
        0.62,
    );

    // Trailing tail ribbon behind the orb along -Z (local forward = +Z)
    let segs = 8usize;
    let flags = SHADER_SLASH_RIBBON | FLAG_UNLIT;
    for plane in 0..2 {
        let base = additive_vertices.len() as u32;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let z = -0.95 * (1.0 - u);
            let w = core_r * 1.05 * u;
            let (dx, dy) = if plane == 0 { (w, 0.0) } else { (0.0, w) };
            additive_vertices.push(GpuVertex {
                pos: [-dx, -dy, z],
                normal: [0.0, 1.0, 0.0],
                color: [1.0, 0.95, 0.88],
                mat_params: [u, -1.0, 0.95, 0.86],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
            additive_vertices.push(GpuVertex {
                pos: [dx, dy, z],
                normal: [0.0, 1.0, 0.0],
                color: [1.0, 0.95, 0.88],
                mat_params: [u, 1.0, 0.95, 0.86],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
        for i in 0..segs as u32 {
            let k = base + i * 2;
            additive_indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }

    CompiledMeshData {
        asset_id: format!("__vfx_fx__:{spec}"),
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
        bounds_min: Vec3::new(-0.4, -0.4, -1.0),
        bounds_max: Vec3::new(0.4, 0.4, 0.4),
    }
}

pub(super) fn build_sky_beam_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();
    let flags = SHADER_VFX_CORE | FLAG_UNLIT;
    let is_jagged = matches!(variant, "lightning" | "chain");
    let segs = 10usize;
    let height = if variant == "chain" { 1.8 } else { 2.4 };
    let r_core = match variant {
        "holy" => 0.24f32,
        "blade_drop" => 0.12,
        _ => 0.14,
    };

    // Build two crossed luminous ribbons (+ jagged offset for lightning/chain!)
    for plane in 0..2 {
        let base = additive_vertices.len() as u32;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let y = -height * 0.5 + u * height;
            let jag_x = if is_jagged && i > 0 && i < segs {
                ((i as f32 * 2.71).sin()) * 0.18
            } else {
                0.0
            };
            let jag_z = if is_jagged && i > 0 && i < segs {
                ((i as f32 * 3.83).cos()) * 0.14
            } else {
                0.0
            };
            let taper = if variant == "blade_drop" {
                (1.0 - u * 0.65).max(0.25)
            } else {
                1.0
            };
            let w = r_core * taper;
            let (dx, dz) = if plane == 0 { (w, 0.0) } else { (0.0, w) };
            additive_vertices.push(GpuVertex {
                pos: [jag_x - dx, y, jag_z - dz],
                normal: [0.0, 0.0, 1.0],
                color: [1.0, 0.98, 0.94],
                mat_params: [u, -1.0, 1.0, 0.92],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
            additive_vertices.push(GpuVertex {
                pos: [jag_x + dx, y, jag_z + dz],
                normal: [0.0, 0.0, 1.0],
                color: [1.0, 0.98, 0.94],
                mat_params: [u, 1.0, 1.0, 0.92],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
        for i in 0..segs as u32 {
            let k = base + i * 2;
            additive_indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }

    CompiledMeshData {
        asset_id: format!("__vfx_fx__:{spec}"),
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
        bounds_min: Vec3::new(-0.4, -height * 0.5, -0.4),
        bounds_max: Vec3::new(0.4, height * 0.5, 0.4),
    }
}

/// High-contrast 4-point diagonal Hit Spark Cross star (`__vfx_fx__:spark:cross`).
pub(super) fn build_hit_spark_cross_mesh(spec: &str) -> CompiledMeshData {
    let flags = SHADER_VFX_CORE | FLAG_UNLIT;
    let mut verts = Vec::with_capacity(24);
    let mut inds = Vec::with_capacity(36);

    // Two elongated crossed razor diamonds (45° & 135°) + bright core diamond, mirrored on XZ & XY planes
    let arms = [
        (0.88f32, 0.11f32, std::f32::consts::FRAC_PI_4, 1.55f32),
        (0.68, 0.095, -std::f32::consts::FRAC_PI_4, 1.45),
        (0.26, 0.26, 0.0, 1.72),
    ];
    for (len, wid, ang, emissive) in arms {
        let (sa, ca) = ang.sin_cos();
        let rot = |x: f32, y: f32| [x * ca - y * sa, x * sa + y * ca, 0.0];
        let base = verts.len() as u32;
        let pts = [
            rot(-len, 0.0),
            rot(0.0, -wid),
            rot(len, 0.0),
            rot(0.0, wid),
        ];
        for p in pts {
            verts.push(GpuVertex {
                pos: p,
                normal: [0.0, 0.0, 1.0],
                color: [1.0, 0.99, 0.94],
                mat_params: [0.5, 0.5, emissive, 0.96],
                flags_and_bone: flags,
                ..GpuVertex::default()
            });
        }
        inds.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    CompiledMeshData {
        asset_id: format!("__vfx_fx__:{spec}"),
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
        bounds_min: Vec3::new(-0.9, -0.9, -0.2),
        bounds_max: Vec3::new(0.9, 0.9, 0.2),
    }
}
