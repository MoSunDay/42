//! Sculpted curved Qingstone embankments (`青石驳岸`), floating lotus pads & water lilies,
//! lakeside reed tufts, and courtyard/garden surface dressing decals built over `WaterField`.

use std::f32::consts::TAU;

use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::MapData;

use crate::render_core::GpuVertex;
use crate::scene_layout::TILE_WORLD_SIZE;

use super::water_field::{extract_smooth_shore_contours, WaterField};
use super::{push_quad, push_vert, FLAG_UNLIT, SHADER_CLIFF, SHADER_TERRAIN};

/// Telemetry summary produced by the organic shoreline & flora generator.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShoreBuildStats {
    pub contour_count: usize,
    pub smooth_segment_count: usize,
    pub embankment_stones: usize,
    pub lotus_pads: usize,
    pub reed_tufts: usize,
    pub district_decals: usize,
}

#[inline]
fn hash_f(x: f32, z: f32) -> f32 {
    ((x * 12.9898 + z * 78.233).sin() * 43758.5453).fract().abs()
}

fn push_lotus_pad(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    radius: f32,
    with_flower: bool,
) {
    let base_col = hex_to_rgb("#2F6E4A");
    let rim_col = hex_to_rgb("#4C925A");
    let c_idx = push_vert(
        verts,
        [cx, y, cz],
        [0.0, 1.0, 0.0],
        [base_col.x, base_col.y, base_col.z],
        [0.14, 0.0, 0.0, 1.0],
        SHADER_TERRAIN,
    );
    let segs = 7usize;
    let first_rim = verts.len() as u32;
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * (TAU * 0.90) + cx * 1.7;
        push_vert(
            verts,
            [cx + a.cos() * radius, y + 0.008, cz + a.sin() * radius],
            [0.0, 1.0, 0.0],
            [rim_col.x, rim_col.y, rim_col.z],
            [0.14, 0.0, 0.0, 1.0],
            SHADER_TERRAIN,
        );
    }
    for i in 0..segs {
        inds.extend_from_slice(&[c_idx, first_rim + i as u32, first_rim + i as u32 + 1]);
    }
    if with_flower {
        let petal = hex_to_rgb("#F6A4BE");
        let core = hex_to_rgb("#FFE07A");
        let r_f = radius * 0.42;
        let fy = y + 0.032;
        let fc = push_vert(verts, [cx, fy + 0.02, cz], [0.0, 1.0, 0.0], [core.x, core.y, core.z], [0.66, 0.0, 0.14, 1.0], SHADER_TERRAIN);
        let f_rim = verts.len() as u32;
        for i in 0..=6 {
            let a = (i as f32 / 6.0) * TAU;
            push_vert(verts, [cx + a.cos() * r_f, fy, cz + a.sin() * r_f], [0.0, 1.0, 0.0], [petal.x, petal.y, petal.z], [0.66, 0.0, 0.08, 1.0], SHADER_TERRAIN);
        }
        for i in 0..6 {
            inds.extend_from_slice(&[fc, f_rim + i, f_rim + i + 1]);
        }
    }
}

fn push_reed_tuft(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, bx: f32, by: f32, bz: f32, seed: f32) {
    let base_c = hex_to_rgb("#3A5B36");
    let tip_c = hex_to_rgb("#88A25C");
    for k in 0..4 {
        let a = seed * TAU + k as f32 * 1.52;
        let ox = bx + a.cos() * 0.12;
        let oz = bz + a.sin() * 0.12;
        let h = 0.44 + ((k as f32 * 0.37 + seed).sin().abs()) * 0.24;
        let lean_x = a.cos() * 0.11;
        let lean_z = a.sin() * 0.11;
        let px = -a.sin() * 0.032;
        let pz = a.cos() * 0.032;
        let i0 = push_vert(verts, [ox - px, by, oz - pz], [0.0, 0.6, 0.8], [base_c.x, base_c.y, base_c.z], [0.14, 0.0, 0.0, 0.95], SHADER_TERRAIN);
        let i1 = push_vert(verts, [ox + px, by, oz + pz], [0.0, 0.6, 0.8], [base_c.x, base_c.y, base_c.z], [0.14, 0.0, 0.0, 0.95], SHADER_TERRAIN);
        let i2 = push_vert(verts, [ox + lean_x, by + h, oz + lean_z], [0.0, 0.8, 0.6], [tip_c.x, tip_c.y, tip_c.z], [0.14, 0.0, 0.0, 1.0], SHADER_TERRAIN);
        inds.extend_from_slice(&[i0, i1, i2]);
    }
}

/// Pure procedural builder: emits sculpted curved Qingstone embankments (`青石驳岸`),
/// floating lotus pads & water lilies, lakeside reed tufts, and imperial blossom ground decals.
pub fn append_curved_stone_embankments_and_flora(
    map: &MapData,
    field: &WaterField,
    opaque_verts: &mut Vec<GpuVertex>,
    opaque_inds: &mut Vec<u32>,
    trans_verts: &mut Vec<GpuVertex>,
    trans_inds: &mut Vec<u32>,
) -> ShoreBuildStats {
    let contours = extract_smooth_shore_contours(map, field);
    let mut stats = ShoreBuildStats { contour_count: contours.len(), ..Default::default() };

    let is_cold = map.id.contains("kunlun") || map.id.contains("youming");
    let is_lava_map = map.id.contains("huoshan");
    let stone_top_base = if is_cold {
        hex_to_rgb("#7A98B5")
    } else if is_lava_map {
        hex_to_rgb("#463E42")
    } else {
        hex_to_rgb("#78868E")
    };
    let moss_tint = hex_to_rgb("#4A6E4E");
    let stone_wet_base = adjust_rgb(stone_top_base, 0.56);
    let s = TILE_WORLD_SIZE;

    for poly in &contours {
        let seg_count = if poly.closed { poly.points.len() } else { poly.points.len().saturating_sub(1) };
        stats.smooth_segment_count += seg_count;
        for i in 0..seg_count {
            let a = poly.points[i];
            let b = poly.points[(i + 1) % poly.points.len()];
            let dx = b[0] - a[0];
            let dz = b[1] - a[1];
            let len = dx.hypot(dz);
            if len < 0.04 { continue; }
            // Outward normal pointing from land into water (consistent across all 14 Marching Squares cases)
            let nx = dz / len;
            let nz = -dx / len;
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let h = hash_f(mid[0], mid[1]);

            let lx_c = ((mid[0] - nx * 0.45) / s).round().clamp(0.0, (map.width - 1) as f32) as usize;
            let lz_c = ((mid[1] - nz * 0.45) / s).round().clamp(0.0, (map.height - 1) as f32) as usize;
            let land_y = map.surface_height_at_cell(lx_c, lz_c).clamp(-0.02, 0.72);
            let curb_in = 0.24f32;
            let curb_out = 0.22f32;
            let y_top = land_y + 0.065 + (h - 0.5) * 0.022;
            let y_lip = land_y * 0.45 + 0.015;
            let y_sub = -0.36;

            let block_var = 0.90 + h * 0.20;
            let top_c = mix_rgb(
                adjust_rgb(stone_top_base, block_var),
                moss_tint,
                if !is_cold && !is_lava_map && h > 0.62 { 0.28 } else { 0.0 },
            );
            let lip_c = adjust_rgb(top_c, 0.84);
            let wet_c = adjust_rgb(stone_wet_base, block_var);

            let a_in = [a[0] - nx * curb_in, y_top, a[1] - nz * curb_in];
            let b_in = [b[0] - nx * curb_in, y_top, b[1] - nz * curb_in];
            let a_out = [a[0] + nx * curb_out, y_lip, a[1] + nz * curb_out];
            let b_out = [b[0] + nx * curb_out, y_lip, b[1] + nz * curb_out];
            let a_sub = [a[0] + nx * (curb_out + 0.06), y_sub, a[1] + nz * (curb_out + 0.06)];
            let b_sub = [b[0] + nx * (curb_out + 0.06), y_sub, b[1] + nz * (curb_out + 0.06)];

            let n_top = [nx * 0.16, 0.98, nz * 0.16];
            let n_face = [nx * 0.96, 0.28, nz * 0.96];
            push_quad(
                opaque_verts, opaque_inds,
                GpuVertex { pos: a_in, normal: n_top, color: [top_c.x, top_c.y, top_c.z], mat_params: [0.06, 0.55, 0.0, 0.96], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                GpuVertex { pos: b_in, normal: n_top, color: [top_c.x, top_c.y, top_c.z], mat_params: [0.06, 0.55, 0.0, 0.96], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                GpuVertex { pos: b_out, normal: n_top, color: [lip_c.x, lip_c.y, lip_c.z], mat_params: [0.06, 0.55, 0.0, 0.90], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                GpuVertex { pos: a_out, normal: n_top, color: [lip_c.x, lip_c.y, lip_c.z], mat_params: [0.06, 0.55, 0.0, 0.90], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
            );
            push_quad(
                opaque_verts, opaque_inds,
                GpuVertex { pos: a_out, normal: n_face, color: [lip_c.x, lip_c.y, lip_c.z], mat_params: [0.0, 0.72, 0.0, 0.88], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                GpuVertex { pos: b_out, normal: n_face, color: [lip_c.x, lip_c.y, lip_c.z], mat_params: [0.0, 0.72, 0.0, 0.88], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                GpuVertex { pos: b_sub, normal: n_face, color: [wet_c.x, wet_c.y, wet_c.z], mat_params: [0.0, 0.85, 0.0, 0.72], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                GpuVertex { pos: a_sub, normal: n_face, color: [wet_c.x, wet_c.y, wet_c.z], mat_params: [0.0, 0.85, 0.0, 0.72], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
            );
            stats.embankment_stones += 1;

            if !is_cold && !is_lava_map {
                if i % 3 == 0 && h > 0.34 {
                    let lx = mid[0] + nx * (0.48 + h * 0.34);
                    let lz = mid[1] + nz * (0.48 + h * 0.34);
                    push_lotus_pad(opaque_verts, opaque_inds, lx, -0.045, lz, 0.16 + h * 0.10, h > 0.66);
                    stats.lotus_pads += 1;
                }
                if i % 4 == 2 && h > 0.25 {
                    push_reed_tuft(opaque_verts, opaque_inds, mid[0] - nx * 0.08, land_y + 0.01, mid[1] - nz * 0.08, h);
                    stats.reed_tufts += 1;
                }
            }
        }
    }

    let petal_c = hex_to_rgb("#F7B4CA");
    for gy in 1..map.height.saturating_sub(1) {
        for gx in 1..map.width.saturating_sub(1) {
            let tid = map.tile_at(gx, gy);
            if tid != 1 && tid != 2 && tid != 10 { continue; }
            let h = hash_f(gx as f32 * 1.37, gy as f32 * 2.19);
            if h < 0.88 || is_cold || is_lava_map { continue; }
            let near_garden = tid == 10
                || map.tile_at(gx + 1, gy) == 10
                || map.tile_at(gx - 1, gy) == 10
                || map.tile_at(gx, gy + 1) == 2;
            if !near_garden { continue; }
            let wx = gx as f32 * s + (h - 0.94) * 4.5;
            let wz = gy as f32 * s + ((h * 19.3).fract() - 0.5) * 0.8;
            let wy = map.surface_height_at_cell(gx, gy) + 0.018;
            let r = 0.22 + (h * 7.1).fract() * 0.14;
            push_quad(
                trans_verts, trans_inds,
                GpuVertex { pos: [wx - r, wy, wz - r], normal: [0.0, 1.0, 0.0], color: [petal_c.x, petal_c.y, petal_c.z], mat_params: [0.0, 0.85, 0.0, 0.52], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
                GpuVertex { pos: [wx + r, wy, wz - r], normal: [0.0, 1.0, 0.0], color: [petal_c.x, petal_c.y, petal_c.z], mat_params: [0.0, 0.85, 0.0, 0.52], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
                GpuVertex { pos: [wx + r, wy, wz + r], normal: [0.0, 1.0, 0.0], color: [petal_c.x, petal_c.y, petal_c.z], mat_params: [0.0, 0.85, 0.0, 0.52], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
                GpuVertex { pos: [wx - r, wy, wz + r], normal: [0.0, 1.0, 0.0], color: [petal_c.x, petal_c.y, petal_c.z], mat_params: [0.0, 0.85, 0.0, 0.52], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
            );
            stats.district_decals += 1;
        }
    }

    stats
}
