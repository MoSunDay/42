//! Translucent ground decals, ascending portal spirit-beam columns, and animated waterfall ribbons.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::{MapData, MapDecal};

use crate::render_core::GpuVertex;
use crate::scene_layout::TILE_WORLD_SIZE;

use super::{push_quad, push_vert, FLAG_UNLIT, SHADER_PORTAL_BEAM};

/// Emit glowing 3D ascending portal spirit-beam columns above every portal marker and animated
/// cascading waterfall mist ribbons beneath any `scene_waterfall_cliff` prop.
pub(super) fn append_portal_beams_and_waterfalls(
    map: &MapData,
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
) {
    let flags = SHADER_PORTAL_BEAM | FLAG_UNLIT;

    // 1. Portal markers -> luminous ascending cylinder + inner core ribbon
    for mk in &map.markers {
        if mk.kind != "portal" {
            continue;
        }
        let cx = mk.x as f32 * TILE_WORLD_SIZE;
        let cz = mk.y as f32 * TILE_WORLD_SIZE;
        let base_y = map.surface_height_at_cell(mk.x, mk.y) + 0.04;
        let is_pvp_dst = mk.target_map.contains("_pvp") || mk.target_map.contains("guild_war");
        let col = if is_pvp_dst {
            hex_to_rgb("#FFB24D")
        } else {
            hex_to_rgb("#4EE8FF")
        };

        let segs = 14usize;
        for (radius, height, opacity) in [(0.74f32, 2.85f32, 0.44f32), (0.38f32, 3.45f32, 0.34f32)] {
            let base = verts.len() as u32;
            for i in 0..=segs {
                let u = i as f32 / segs as f32;
                let a = u * TAU;
                let (sa, ca) = a.sin_cos();
                verts.push(GpuVertex {
                    pos: [cx + ca * radius, base_y, cz + sa * radius],
                    normal: [ca, 0.0, sa],
                    color: [col.x, col.y, col.z],
                    mat_params: [u, 0.0, 0.0, opacity],
                    flags_and_bone: flags,
                    ..GpuVertex::default()
                });
                verts.push(GpuVertex {
                    pos: [cx + ca * (radius * 0.82), base_y + height, cz + sa * (radius * 0.82)],
                    normal: [ca, 0.0, sa],
                    color: [col.x, col.y, col.z],
                    mat_params: [u, 1.0, 0.0, opacity],
                    flags_and_bone: flags,
                    ..GpuVertex::default()
                });
            }
            for i in 0..segs {
                let a0 = base + (i * 2) as u32;
                let a1 = a0 + 1;
                let b0 = a0 + 2;
                let b1 = a0 + 3;
                // Double-sided translucent cylinder for clean silhouette from isometric camera
                inds.extend_from_slice(&[a0, b0, b1, a0, b1, a1]);
                inds.extend_from_slice(&[a0, b1, b0, a0, a1, b1]);
            }
        }
    }

    // 2. Waterfall cliffs -> animated cascading water ribbon & misty foam apron
    for prop in &map.props {
        if prop.asset_id != "scene_waterfall_cliff" {
            continue;
        }
        let cx = (prop.x as f32 + prop.offset_x) * TILE_WORLD_SIZE;
        let cz = (prop.y as f32 + prop.offset_y) * TILE_WORLD_SIZE + 0.35 * prop.scale;
        let base_y = map.sample_surface_height(prop.x as f32, prop.y as f32) - 0.05;
        let top_y = base_y + 1.85 * prop.scale;
        let w = 0.62 * prop.scale;
        let col = hex_to_rgb("#88F0FF");
        push_quad(
            verts,
            inds,
            GpuVertex { pos: [cx - w, base_y, cz + 0.12], normal: [0.0, 0.2, 0.98], color: [col.x, col.y, col.z], mat_params: [0.0, 0.0, 1.0, 0.72], flags_and_bone: flags, ..GpuVertex::default() },
            GpuVertex { pos: [cx + w, base_y, cz + 0.12], normal: [0.0, 0.2, 0.98], color: [col.x, col.y, col.z], mat_params: [1.0, 0.0, 1.0, 0.72], flags_and_bone: flags, ..GpuVertex::default() },
            GpuVertex { pos: [cx + w * 0.85, top_y, cz - 0.08], normal: [0.0, 0.2, 0.98], color: [col.x, col.y, col.z], mat_params: [1.0, 1.0, 1.0, 0.72], flags_and_bone: flags, ..GpuVertex::default() },
            GpuVertex { pos: [cx - w * 0.85, top_y, cz - 0.08], normal: [0.0, 0.2, 0.98], color: [col.x, col.y, col.z], mat_params: [0.0, 1.0, 1.0, 0.72], flags_and_bone: flags, ..GpuVertex::default() },
        );
    }
}

#[inline]
fn decal_vertex_height_and_alpha(
    map: &MapData,
    wx: f32,
    wz: f32,
    ref_elev: u8,
    base_y: f32,
    alpha: f32,
) -> (f32, f32) {
    let gx = (wx / TILE_WORLD_SIZE)
        .round()
        .clamp(0.0, (map.width.saturating_sub(1)) as f32) as usize;
    let gy = (wz / TILE_WORLD_SIZE)
        .round()
        .clamp(0.0, (map.height.saturating_sub(1)) as f32) as usize;
    let e = map.elevation_at(gx, gy);
    let tid = map.tile_at(gx, gy);
    if e != ref_elev || matches!(tid, 0 | 6 | 7 | 14) {
        (base_y, 0.0)
    } else {
        (map.surface_height_at_cell(gx, gy) + 0.024, alpha)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_ring(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    r_in: f32,
    r_out: f32,
    segs: usize,
    yaw_rad: f32,
    col: Vec3,
    alpha: f32,
    emissive: f32,
) {
    append_ring_inner(None, verts, inds, cx, y, cz, r_in, r_out, segs, yaw_rad, col, alpha, emissive);
}

#[allow(clippy::too_many_arguments)]
fn append_map_ring(
    map: &MapData,
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    ref_elev: u8,
    r_in: f32,
    r_out: f32,
    segs: usize,
    yaw_rad: f32,
    col: Vec3,
    alpha: f32,
    emissive: f32,
) {
    append_ring_inner(Some((map, ref_elev)), verts, inds, cx, y, cz, r_in, r_out, segs, yaw_rad, col, alpha, emissive);
}

#[allow(clippy::too_many_arguments)]
fn append_ring_inner(
    map_ref: Option<(&MapData, u8)>,
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    r_in: f32,
    r_out: f32,
    segs: usize,
    yaw_rad: f32,
    col: Vec3,
    alpha: f32,
    emissive: f32,
) {
    let base = verts.len() as u32;
    let flags = 5u32 | FLAG_UNLIT;
    for i in 0..segs {
        let a = yaw_rad + TAU * (i as f32 / segs as f32);
        let (sa, ca) = a.sin_cos();
        let (x_in, z_in) = (cx + ca * r_in, cz + sa * r_in);
        let (x_out, z_out) = (cx + ca * r_out, cz + sa * r_out);
        let (y_in, a_in) = match map_ref {
            Some((map, ref_elev)) => decal_vertex_height_and_alpha(map, x_in, z_in, ref_elev, y, alpha),
            None => (y, alpha),
        };
        let (y_out, a_out) = match map_ref {
            Some((map, ref_elev)) => decal_vertex_height_and_alpha(map, x_out, z_out, ref_elev, y, alpha),
            None => (y, alpha),
        };
        verts.push(GpuVertex {
            pos: [x_in, y_in, z_in],
            normal: [0.0, 1.0, 0.0],
            color: [col.x, col.y, col.z],
            mat_params: [0.2, 0.4, emissive, a_in],
            flags_and_bone: flags,
            ..GpuVertex::default()
        });
        verts.push(GpuVertex {
            pos: [x_out, y_out, z_out],
            normal: [0.0, 1.0, 0.0],
            color: [col.x, col.y, col.z],
            mat_params: [0.2, 0.4, emissive, a_out],
            flags_and_bone: flags,
            ..GpuVertex::default()
        });
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        let a0 = base + (i * 2) as u32;
        let a1 = base + (i * 2 + 1) as u32;
        let b0 = base + (n * 2) as u32;
        let b1 = base + (n * 2 + 1) as u32;
        inds.extend_from_slice(&[a0, a1, b1, a0, b1, b0]);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_disc(
    map: &MapData,
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    ref_elev: u8,
    r: f32,
    segs: usize,
    col: Vec3,
    alpha_center: f32,
    alpha_edge: f32,
    emissive: f32,
) {
    let flags = 5u32 | FLAG_UNLIT;
    let center = push_vert(
        verts,
        [cx, y, cz],
        [0.0, 1.0, 0.0],
        [col.x, col.y, col.z],
        [0.0, 0.6, emissive, alpha_center],
        flags,
    );
    let rim_base = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32 / segs as f32);
        let (sa, ca) = a.sin_cos();
        let (px, pz) = (cx + ca * r, cz + sa * r);
        let (py, pa) = decal_vertex_height_and_alpha(map, px, pz, ref_elev, y, alpha_edge);
        verts.push(GpuVertex {
            pos: [px, py, pz],
            normal: [0.0, 1.0, 0.0],
            color: [col.x, col.y, col.z],
            mat_params: [0.0, 0.6, emissive, pa],
            flags_and_bone: flags,
            ..GpuVertex::default()
        });
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        inds.extend_from_slice(&[center, rim_base + i as u32, rim_base + n as u32]);
    }
}

pub(super) fn append_decal_geometry(
    map: &MapData,
    d: &MapDecal,
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
) {
    let cx = d.x * TILE_WORLD_SIZE;
    let cz = d.y * TILE_WORLD_SIZE;
    let ref_gx = d.x.round().clamp(0.0, (map.width.saturating_sub(1)) as f32) as usize;
    let ref_gy = d.y.round().clamp(0.0, (map.height.saturating_sub(1)) as f32) as usize;
    let ref_elev = map.elevation_at(ref_gx, ref_gy);
    let y = map.surface_height_at_cell(ref_gx, ref_gy) + 0.024;
    let r = d.radius * TILE_WORLD_SIZE;
    let col = hex_to_rgb(&d.color);
    let yaw = d.yaw_deg.to_radians();

    match d.kind.as_str() {
        "bagua_plaza" | "guild_crest" => {
            // Ornate concentric octagonal gilded Bagua inlay + 8 radial trigram spokes!
            append_disc(map, verts, inds, cx, y - 0.004, cz, ref_elev, r * 0.96, 8, adjust_rgb(col, 0.35), d.alpha * 0.35, 0.02, 0.15);
            append_map_ring(map, verts, inds, cx, y, cz, ref_elev, r * 0.86, r * 0.98, 8, yaw, col, d.alpha, 0.48);
            append_map_ring(map, verts, inds, cx, y, cz, ref_elev, r * 0.58, r * 0.66, 8, yaw, col, d.alpha * 0.88, 0.36);
            append_map_ring(map, verts, inds, cx, y, cz, ref_elev, r * 0.20, r * 0.27, 16, yaw, mix_rgb(col, Vec3::ONE, 0.25), d.alpha, 0.65);
            let flags = 5u32 | FLAG_UNLIT;
            for i in 0..8 {
                let a = yaw + TAU * (i as f32 / 8.0);
                let (sa, ca) = a.sin_cos();
                let (px, pz) = (-sa * 0.055, ca * 0.055);
                let r0 = r * 0.30;
                let r1 = r * 0.84;
                let (x_end, z_end) = (cx + ca * r1, cz + sa * r1);
                let (_, a_end) = decal_vertex_height_and_alpha(map, x_end, z_end, ref_elev, y, d.alpha * 0.85);
                push_quad(
                    verts,
                    inds,
                    GpuVertex { pos: [cx + ca * r0 - px, y + 0.002, cz + sa * r0 - pz], normal: [0.0, 1.0, 0.0], color: [col.x, col.y, col.z], mat_params: [0.2, 0.4, 0.45, d.alpha * 0.85], flags_and_bone: flags, ..GpuVertex::default() },
                    GpuVertex { pos: [cx + ca * r0 + px, y + 0.002, cz + sa * r0 + pz], normal: [0.0, 1.0, 0.0], color: [col.x, col.y, col.z], mat_params: [0.2, 0.4, 0.45, d.alpha * 0.85], flags_and_bone: flags, ..GpuVertex::default() },
                    GpuVertex { pos: [cx + ca * r1 + px, y + 0.002, cz + sa * r1 + pz], normal: [0.0, 1.0, 0.0], color: [col.x, col.y, col.z], mat_params: [0.2, 0.4, 0.45, a_end], flags_and_bone: flags, ..GpuVertex::default() },
                    GpuVertex { pos: [cx + ca * r1 - px, y + 0.002, cz + sa * r1 - pz], normal: [0.0, 1.0, 0.0], color: [col.x, col.y, col.z], mat_params: [0.2, 0.4, 0.45, a_end], flags_and_bone: flags, ..GpuVertex::default() },
                );
            }
        }
        "rune_circle" | "lotus_ring" => {
            append_disc(map, verts, inds, cx, y - 0.002, cz, ref_elev, r * 0.90, 24, col, d.alpha * 0.36, 0.0, 0.72);
            append_map_ring(map, verts, inds, cx, y, cz, ref_elev, r * 0.80, r * 0.94, 24, yaw, mix_rgb(col, Vec3::ONE, 0.3), d.alpha, 0.85);
            append_map_ring(map, verts, inds, cx, y, cz, ref_elev, r * 0.44, r * 0.52, 12, yaw, col, d.alpha * 0.85, 0.65);
        }
        "petal_carpet" | "snow_drift" | "moss_patch" => {
            // Soft organic multi-lobe ground carpet
            append_disc(map, verts, inds, cx, y, cz, ref_elev, r, 18, col, d.alpha * 0.72, 0.0, 0.05);
            for i in 0..5 {
                let a = yaw + i as f32 * 1.256;
                let ox = a.cos() * r * 0.48;
                let oz = a.sin() * r * 0.48;
                let lx = (d.x + ox / TILE_WORLD_SIZE).round().clamp(0.0, (map.width.saturating_sub(1)) as f32) as usize;
                let ly = (d.y + oz / TILE_WORLD_SIZE).round().clamp(0.0, (map.height.saturating_sub(1)) as f32) as usize;
                let le = map.elevation_at(lx, ly);
                let sy = map.surface_height_at_cell(lx, ly) + 0.024;
                append_disc(map, verts, inds, cx + ox, sy, cz + oz, le, r * 0.44, 14, mix_rgb(col, Vec3::ONE, 0.16), d.alpha * 0.62, 0.0, 0.08);
            }
        }
        "lava_crack" => {
            // Soft glowing volcanic fissure pool + radiating molten magma veins
            append_disc(map, verts, inds, cx, y, cz, ref_elev, r * 0.72, 18, col, d.alpha * 0.78, 0.0, 1.0);
            append_disc(map, verts, inds, cx, y + 0.002, cz, ref_elev, r * 0.30, 14, mix_rgb(col, Vec3::ONE, 0.42), d.alpha * 0.90, 0.0, 1.0);
            let flags = 5u32 | FLAG_UNLIT;
            let vein_col = mix_rgb(col, Vec3::ONE, 0.28);
            for i in 0..5 {
                let a = yaw + TAU * (i as f32 / 5.0) + (i as f32 * 0.27).sin() * 0.22;
                let (sa, ca) = a.sin_cos();
                let (px, pz) = (-sa * 0.06, ca * 0.06);
                let len = r * (0.72 + 0.22 * ((i * 7) % 3) as f32 * 0.5);
                push_quad(
                    verts,
                    inds,
                    GpuVertex { pos: [cx - px, y + 0.003, cz - pz], normal: [0.0, 1.0, 0.0], color: [vein_col.x, vein_col.y, vein_col.z], mat_params: [0.1, 0.4, 1.0, d.alpha * 0.85], flags_and_bone: flags, ..GpuVertex::default() },
                    GpuVertex { pos: [cx + px, y + 0.003, cz + pz], normal: [0.0, 1.0, 0.0], color: [vein_col.x, vein_col.y, vein_col.z], mat_params: [0.1, 0.4, 1.0, d.alpha * 0.85], flags_and_bone: flags, ..GpuVertex::default() },
                    GpuVertex { pos: [cx + ca * len + px * 0.2, y + 0.003, cz + sa * len + pz * 0.2], normal: [0.0, 1.0, 0.0], color: [col.x, col.y, col.z], mat_params: [0.1, 0.4, 0.9, 0.0], flags_and_bone: flags, ..GpuVertex::default() },
                    GpuVertex { pos: [cx + ca * len - px * 0.2, y + 0.003, cz + sa * len - pz * 0.2], normal: [0.0, 1.0, 0.0], color: [col.x, col.y, col.z], mat_params: [0.1, 0.4, 0.9, 0.0], flags_and_bone: flags, ..GpuVertex::default() },
                );
            }
        }
        _ => {
            // Stepping stones / generic soft ground inlay
            append_disc(map, verts, inds, cx, y, cz, ref_elev, r * 0.82, 16, col, d.alpha * 0.72, 0.0, 0.15);
        }
    }
}
