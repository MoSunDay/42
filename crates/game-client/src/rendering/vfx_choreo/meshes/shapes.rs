//! Synthetic magic circle decals, curved sword slash ribbons, UV spheres, and Fresnel barriers.

use std::f32::consts::{PI, TAU};

use xianforge_core::core::math3d::Vec3;

use crate::render_core::{CompiledMeshData, GpuVertex};

use super::super::types::{
    FLAG_UNLIT, SHADER_FRESNEL_BARRIER, SHADER_MAGIC_CIRCLE, SHADER_SLASH_RIBBON,
};

pub(super) fn build_magic_circle_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let pat = match variant {
        "bagua" => 0.0f32,
        "lotus" => 1.0,
        "thunder" => 2.0,
        "sword" => 3.0,
        "crack_phys" => 5.0,
        "crack_thunder" => 6.0,
        "crack_frost" => 7.0,
        _ => 4.0, // afterglow
    };
    let r = 1.08f32;
    let flags = SHADER_MAGIC_CIRCLE | FLAG_UNLIT;
    let col = [1.0, 0.96, 0.88];
    let verts = vec![
        GpuVertex { pos: [-r, 0.0, -r], normal: [0.0, 1.0, 0.0], color: col, mat_params: [-1.0, -1.0, pat, 0.92], flags_and_bone: flags, ..GpuVertex::default() },
        GpuVertex { pos: [ r, 0.0, -r], normal: [0.0, 1.0, 0.0], color: col, mat_params: [ 1.0, -1.0, pat, 0.92], flags_and_bone: flags, ..GpuVertex::default() },
        GpuVertex { pos: [ r, 0.0,  r], normal: [0.0, 1.0, 0.0], color: col, mat_params: [ 1.0,  1.0, pat, 0.92], flags_and_bone: flags, ..GpuVertex::default() },
        GpuVertex { pos: [-r, 0.0,  r], normal: [0.0, 1.0, 0.0], color: col, mat_params: [-1.0,  1.0, pat, 0.92], flags_and_bone: flags, ..GpuVertex::default() },
    ];
    let inds = vec![0, 1, 2, 0, 2, 3];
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
        bounds_min: Vec3::new(-r, 0.0, -r),
        bounds_max: Vec3::new(r, 0.05, r),
    }
}

#[allow(clippy::too_many_arguments)]
fn append_curved_ribbon(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    radius: f32,
    half_width: f32,
    arc_start: f32,
    arc_end: f32,
    y_tilt: f32,
    segs: usize,
    color: [f32; 3],
    opacity: f32,
) {
    let flags = SHADER_SLASH_RIBBON | FLAG_UNLIT;
    let base = verts.len() as u32;
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let a = arc_start + (arc_end - arc_start) * u;
        let (sa, ca) = a.sin_cos();
        // Taper thickness cleanly at both ends for sharp calligraphy sword tip
        let taper = (u * PI).sin().powf(0.55).max(0.08);
        let r_in = (radius - half_width * taper).max(0.08);
        let r_out = radius + half_width * taper;
        let y_mid = (u - 0.5) * y_tilt;

        verts.push(GpuVertex {
            pos: [ca * r_in, y_mid - 0.04 * taper, sa * r_in],
            normal: [0.0, 1.0, 0.0],
            color,
            mat_params: [u, -1.0, 0.95, opacity],
            flags_and_bone: flags,
            ..GpuVertex::default()
        });
        verts.push(GpuVertex {
            pos: [ca * r_out, y_mid + 0.04 * taper, sa * r_out],
            normal: [0.0, 1.0, 0.0],
            color,
            mat_params: [u, 1.0, 0.95, opacity],
            flags_and_bone: flags,
            ..GpuVertex::default()
        });
    }
    for i in 0..segs as u32 {
        let k = base + i * 2;
        inds.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
    }
}

pub(super) fn build_slash_ribbon_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();
    let mut translucent_vertices = Vec::new();
    let mut translucent_indices = Vec::new();

    match variant {
        "cross" => {
            append_curved_ribbon(&mut additive_vertices, &mut additive_indices, 0.82, 0.24, -1.25, 1.25, 0.55, 18, [1.0, 0.96, 0.88], 0.96);
            append_curved_ribbon(&mut additive_vertices, &mut additive_indices, 0.78, 0.22, -1.25, 1.25, -0.55, 18, [0.85, 0.95, 1.0], 0.92);
            append_curved_ribbon(&mut translucent_vertices, &mut translucent_indices, 0.88, 0.34, -1.3, 1.3, 0.55, 14, [0.16, 0.18, 0.28], 0.42);
        }
        "thrust" => {
            // Piercing helical lance ribbon
            let segs = 16usize;
            let flags = SHADER_SLASH_RIBBON | FLAG_UNLIT;
            for arm in 0..2 {
                let phase = (arm as f32) * PI;
                let base = additive_vertices.len() as u32;
                for i in 0..=segs {
                    let u = i as f32 / segs as f32;
                    let z = -0.85 + u * 1.75;
                    let ang = phase + u * TAU * 1.6;
                    let rad = 0.08 + (1.0 - u) * 0.26;
                    let (sa, ca) = ang.sin_cos();
                    let w = 0.11 * (u * PI).sin().max(0.15);
                    additive_vertices.push(GpuVertex {
                        pos: [ca * rad - sa * w, sa * rad + ca * w, z],
                        normal: [0.0, 1.0, 0.0],
                        color: [1.0, 0.96, 0.86],
                        mat_params: [u, -1.0, 0.96, 0.95],
                        flags_and_bone: flags,
                        ..GpuVertex::default()
                    });
                    additive_vertices.push(GpuVertex {
                        pos: [ca * rad + sa * w, sa * rad - ca * w, z],
                        normal: [0.0, 1.0, 0.0],
                        color: [1.0, 0.96, 0.86],
                        mat_params: [u, 1.0, 0.96, 0.95],
                        flags_and_bone: flags,
                        ..GpuVertex::default()
                    });
                }
                for i in 0..segs as u32 {
                    let k = base + i * 2;
                    additive_indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
                }
            }
        }
        "wave" => {
            // Wide ground-sweeping crescent flame/lotus wave
            append_curved_ribbon(&mut additive_vertices, &mut additive_indices, 0.72, 0.32, -1.10, 1.10, 0.10, 20, [1.0, 0.95, 0.86], 0.94);
            append_curved_ribbon(&mut additive_vertices, &mut additive_indices, 0.50, 0.22, -0.95, 0.95, 0.16, 16, [1.0, 0.85, 0.65], 0.82);
            append_curved_ribbon(&mut translucent_vertices, &mut translucent_indices, 0.80, 0.40, -1.15, 1.15, 0.05, 14, [0.24, 0.12, 0.18], 0.36);
        }
        _ => {
            // Classic sweeping crescent sword arc + subtle Guofeng ink backing trail
            append_curved_ribbon(&mut additive_vertices, &mut additive_indices, 0.84, 0.28, -1.35, 1.35, 0.22, 22, [1.0, 0.97, 0.90], 0.96);
            append_curved_ribbon(&mut translucent_vertices, &mut translucent_indices, 0.90, 0.38, -1.38, 1.38, 0.22, 16, [0.14, 0.18, 0.26], 0.44);
        }
    }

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
        bounds_min: Vec3::new(-1.1, -0.5, -1.1),
        bounds_max: Vec3::new(1.1, 0.8, 1.1),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_uv_sphere(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    rx: f32,
    ry: f32,
    rz: f32,
    lat: usize,
    lon: usize,
    shader_flags: u32,
    color: [f32; 3],
    emissive: f32,
    opacity: f32,
) {
    let base = verts.len() as u32;
    for iy in 0..=lat {
        let v = iy as f32 / lat as f32;
        let theta = v * PI;
        let (st, ct) = theta.sin_cos();
        for ix in 0..=lon {
            let u = ix as f32 / lon as f32;
            let phi = u * TAU;
            let (sp, cp) = phi.sin_cos();
            let nx = st * cp;
            let ny = ct;
            let nz = st * sp;
            verts.push(GpuVertex {
                pos: [nx * rx, ny * ry, nz * rz],
                normal: [nx, ny, nz],
                color,
                mat_params: [u, v, emissive, opacity],
                flags_and_bone: shader_flags,
                ..GpuVertex::default()
            });
        }
    }
    let stride = (lon + 1) as u32;
    for iy in 0..lat as u32 {
        for ix in 0..lon as u32 {
            let a = base + iy * stride + ix;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            inds.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

pub(super) fn build_fresnel_barrier_mesh(spec: &str, variant: &str) -> CompiledMeshData {
    let mut translucent_vertices = Vec::new();
    let mut translucent_indices = Vec::new();
    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();
    let flags = SHADER_FRESNEL_BARRIER;

    match variant {
        "prism" => {
            // 6-sided crystalline seal cage (translucent body + bright additive edge prism)
            let sides = 6usize;
            for (v_out, i_out, rad, h, op) in [
                (&mut translucent_vertices, &mut translucent_indices, 0.62f32, 0.66f32, 0.34f32),
                (&mut additive_vertices, &mut additive_indices, 0.66f32, 0.70f32, 0.62f32),
            ] {
                let base = v_out.len() as u32;
                for i in 0..=sides {
                    let a = TAU * (i as f32 / sides as f32);
                    let (sa, ca) = a.sin_cos();
                    v_out.push(GpuVertex {
                        pos: [ca * rad, -h * 0.75, sa * rad],
                        normal: [ca, 0.0, sa],
                        color: [0.85, 0.92, 1.0],
                        mat_params: [0.0, 0.2, 0.9, op],
                        flags_and_bone: flags,
                        ..GpuVertex::default()
                    });
                    v_out.push(GpuVertex {
                        pos: [ca * rad * 0.92, h * 0.85, sa * rad * 0.92],
                        normal: [ca, 0.12, sa],
                        color: [0.95, 0.96, 1.0],
                        mat_params: [0.0, 0.2, 0.95, op],
                        flags_and_bone: flags,
                        ..GpuVertex::default()
                    });
                }
                for i in 0..sides as u32 {
                    let k = base + i * 2;
                    i_out.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
                }
            }
        }
        "ring" => {
            // Vertical open spirit ring barrier
            let sides = 20usize;
            let base = additive_vertices.len() as u32;
            for i in 0..=sides {
                let a = TAU * (i as f32 / sides as f32);
                let (sa, ca) = a.sin_cos();
                additive_vertices.push(GpuVertex {
                    pos: [ca * 0.64, -0.42, sa * 0.64],
                    normal: [ca, 0.0, sa],
                    color: [0.95, 0.98, 1.0],
                    mat_params: [0.0, 0.2, 0.95, 0.65],
                    flags_and_bone: flags,
                    ..GpuVertex::default()
                });
                additive_vertices.push(GpuVertex {
                    pos: [ca * 0.68, 0.42, sa * 0.68],
                    normal: [ca, 0.0, sa],
                    color: [0.95, 0.98, 1.0],
                    mat_params: [0.0, 0.2, 0.95, 0.65],
                    flags_and_bone: flags,
                    ..GpuVertex::default()
                });
            }
            for i in 0..sides as u32 {
                let k = base + i * 2;
                additive_indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
            }
        }
        _ => {
            // Layered Fresnel dome: soft translucent shell + luminous additive rim shell
            append_uv_sphere(&mut translucent_vertices, &mut translucent_indices, 0.64, 0.70, 0.64, 10, 16, flags, [0.85, 0.95, 1.0], 0.85, 0.34);
            append_uv_sphere(&mut additive_vertices, &mut additive_indices, 0.68, 0.74, 0.68, 10, 16, flags, [0.96, 0.98, 1.0], 0.95, 0.58);
        }
    }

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
        bounds_min: Vec3::new(-0.75, -0.75, -0.75),
        bounds_max: Vec3::new(0.75, 0.85, 0.75),
    }
}
