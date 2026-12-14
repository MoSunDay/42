//! Seamless 360-degree outer horizon panorama skirt, two-layer Song-dynasty ink-wash
//! mountain ridges, and drifting cloud-sea mist veils driven declaratively by `BiomeTheme`.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::{biome_theme_for_map, MapData};

use crate::render_core::GpuVertex;
use crate::scene_layout::TILE_WORLD_SIZE;

use super::{push_quad, FLAG_UNLIT, SHADER_LAVA, SHADER_TERRAIN, SHADER_WATER};

/// Sculpt a seamless 360-degree outer panorama apron around the playable map boundary
/// driven by `assets/maps/biome_themes/*.yaml`:
/// - Continuous outer valley / ocean / lava skirt
/// - Layer 1: Near sculpted mineral-green / volcanic / glacial mountain ridges
/// - Layer 2: Far ink-wash distant mountain peaks fading into atmospheric mist
/// - Layer 3: Translucent drifting cloud-sea mist ribbons (`云海山岚`)
pub(super) fn append_outer_horizon_skirt(
    map: &MapData,
    opaque_verts: &mut Vec<GpuVertex>,
    opaque_inds: &mut Vec<u32>,
    trans_verts: &mut Vec<GpuVertex>,
    trans_inds: &mut Vec<u32>,
) {
    let s = TILE_WORLD_SIZE;
    let half = s * 0.5;
    let min_x = -half;
    let max_x = (map.width as f32) * s - half;
    let min_z = -half;
    let max_z = (map.height as f32) * s - half;
    let pad = 26.0f32;

    let theme = biome_theme_for_map(&map.id);
    let water_rgb = hex_to_rgb(&map.atmosphere.water_color);
    let fog_rgb = hex_to_rgb(&theme.lighting.fog_color);
    let ground_inner = hex_to_rgb(&theme.horizon.ground_inner);
    let ground_outer = mix_rgb(hex_to_rgb(&theme.horizon.ground_outer), fog_rgb, 0.35);
    let ridge_near = hex_to_rgb(&theme.horizon.ridge_near);
    let ridge_far = mix_rgb(hex_to_rgb(&theme.horizon.ridge_far), fog_rgb, 0.42);
    let mist_col = hex_to_rgb(&theme.horizon.cloud_mist_color);
    let mist_alpha = theme.horizon.cloud_mist_alpha;
    let pat_norm = (theme.horizon.terrain_pattern as f32) / 15.0;
    let base_y = theme.horizon.base_y;
    let is_ocean_map = theme.horizon.is_ocean;
    let is_lava_map = theme.horizon.is_lava;

    let gi = [ground_inner.x, ground_inner.y, ground_inner.z];
    let go = [ground_outer.x, ground_outer.y, ground_outer.z];
    let n_up = [0.0, 1.0, 0.0];
    let outer_y = base_y - 0.55;

    #[allow(clippy::type_complexity)]
    let wings: [([f32; 3], [f32; 3], [f32; 3], [f32; 3]); 4] = [
        ([min_x - pad, outer_y, min_z - pad], [min_x, base_y, min_z], [min_x, base_y, max_z], [min_x - pad, outer_y, max_z + pad]),
        ([max_x, base_y, min_z], [max_x + pad, outer_y, min_z - pad], [max_x + pad, outer_y, max_z + pad], [max_x, base_y, max_z]),
        ([min_x - pad, outer_y, min_z - pad], [max_x + pad, outer_y, min_z - pad], [max_x, base_y, min_z], [min_x, base_y, min_z]),
        ([min_x, base_y, max_z], [max_x, base_y, max_z], [max_x + pad, outer_y, max_z + pad], [min_x - pad, outer_y, max_z + pad]),
    ];

    for (idx, (p0, p1, p2, p3)) in wings.into_iter().enumerate() {
        let (c0, c1, c2, c3) = match idx {
            0 => (go, gi, gi, go),
            1 => (gi, go, go, gi),
            2 => (go, go, gi, gi),
            _ => (gi, gi, go, go),
        };
        let (ao0, ao1, ao2, ao3) = match idx {
            0 => (0.95, 0.78, 0.78, 0.95),
            1 => (0.78, 0.95, 0.95, 0.78),
            2 => (0.95, 0.95, 0.78, 0.78),
            _ => (0.78, 0.78, 0.95, 0.95),
        };
        let skirt_shader = if is_lava_map && (idx == 0 || idx == 2) { SHADER_LAVA } else { SHADER_TERRAIN };
        push_quad(
            opaque_verts, opaque_inds,
            GpuVertex { pos: p0, normal: n_up, color: c0, mat_params: [pat_norm, 0.9, 0.0, ao0], flags_and_bone: skirt_shader, ..GpuVertex::default() },
            GpuVertex { pos: p1, normal: n_up, color: c1, mat_params: [pat_norm, 0.9, 0.0, ao1], flags_and_bone: skirt_shader, ..GpuVertex::default() },
            GpuVertex { pos: p2, normal: n_up, color: c2, mat_params: [pat_norm, 0.9, 0.0, ao2], flags_and_bone: skirt_shader, ..GpuVertex::default() },
            GpuVertex { pos: p3, normal: n_up, color: c3, mat_params: [pat_norm, 0.9, 0.0, ao3], flags_and_bone: skirt_shader, ..GpuVertex::default() },
        );

        if is_ocean_map {
            let wy = -0.14;
            let wc = [water_rgb.x, water_rgb.y, water_rgb.z];
            let s_in = 0.25f32;
            let s_out = 0.0f32;
            let (s0, s1, s2, s3) = match idx {
                0 => (s_out, s_in, s_in, s_out),
                1 => (s_in, s_out, s_out, s_in),
                2 => (s_out, s_out, s_in, s_in),
                _ => (s_in, s_in, s_out, s_out),
            };
            push_quad(
                trans_verts, trans_inds,
                GpuVertex { pos: [p0[0], wy, p0[2]], normal: n_up, color: wc, mat_params: [s0, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, uv: [s0, 0.85], tangent: [0.0, 1.0, 0.5, 1.0], ..GpuVertex::default() },
                GpuVertex { pos: [p1[0], wy, p1[2]], normal: n_up, color: wc, mat_params: [s1, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, uv: [s1, 0.85], tangent: [0.0, 1.0, 0.5, 1.0], ..GpuVertex::default() },
                GpuVertex { pos: [p2[0], wy, p2[2]], normal: n_up, color: wc, mat_params: [s2, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, uv: [s2, 0.85], tangent: [0.0, 1.0, 0.5, 1.0], ..GpuVertex::default() },
                GpuVertex { pos: [p3[0], wy, p3[2]], normal: n_up, color: wc, mat_params: [s3, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, uv: [s3, 0.85], tangent: [0.0, 1.0, 0.5, 1.0], ..GpuVertex::default() },
            );
        }
    }

    let ridge_pat_norm = if is_lava_map { 5.0 / 15.0 } else if map.id.contains("kunlun") { 4.0 / 15.0 } else { 2.0 / 15.0 };
    let mut append_ridge_cluster = |cx: f32, cz: f32, r_x: f32, r_z: f32, peak_h: f32, col: Vec3, seed: u32| {
        let segs = 10usize;
        let peak_col = mix_rgb(col, fog_rgb, 0.28);
        let foot_col = adjust_rgb(col, 0.68);
        for sub in 0..2u32 {
            let off_a = (seed as f32) * 1.7 + (sub as f32) * 2.1;
            let px = cx + off_a.cos() * (r_x * 0.34 * sub as f32);
            let pz = cz + off_a.sin() * (r_z * 0.34 * sub as f32);
            let h = peak_h * (1.0 - 0.26 * sub as f32);
            let scale_r = 1.0 - 0.18 * sub as f32;

            let apex = opaque_verts.len() as u32;
            opaque_verts.push(GpuVertex {
                pos: [px, base_y + h, pz],
                normal: [0.0, 1.0, 0.0],
                color: [peak_col.x, peak_col.y, peak_col.z],
                mat_params: [ridge_pat_norm, 0.95, 0.0, 1.0],
                flags_and_bone: SHADER_TERRAIN,
                ..GpuVertex::default()
            });
            let rim = opaque_verts.len() as u32;
            for i in 0..segs {
                let a = (i as f32 / segs as f32) * TAU;
                let jitter = 0.82 + 0.32 * (((seed.wrapping_mul(31) + i as u32 * 13) % 10) as f32 / 10.0);
                let (sa, ca) = a.sin_cos();
                let n = Vec3::new(ca * 0.65, 0.72, sa * 0.65).normalized();
                opaque_verts.push(GpuVertex {
                    pos: [px + ca * r_x * scale_r * jitter, base_y - 0.35, pz + sa * r_z * scale_r * jitter],
                    normal: [n.x, n.y, n.z],
                    color: [foot_col.x, foot_col.y, foot_col.z],
                    mat_params: [ridge_pat_norm, 0.95, 0.0, 0.86],
                    flags_and_bone: SHADER_TERRAIN,
                    ..GpuVertex::default()
                });
            }
            for i in 0..segs {
                let n = (i + 1) % segs;
                opaque_inds.extend_from_slice(&[apex, rim + n as u32, rim + i as u32]);
            }
        }
    };

    let span_x = (max_x - min_x).max(12.0);
    let span_z = (max_z - min_z).max(12.0);
    for i in 0..5u32 {
        let t = (i as f32 + 0.5) / 5.0;
        let h_near = 1.65 + ((i * 7) % 4) as f32 * 0.45;
        let h_far = 3.15 + ((i * 11) % 4) as f32 * 0.65;
        // Layer 1: Near scenic mineral-tone ridges
        append_ridge_cluster(min_x - 6.8 - (i % 2) as f32 * 2.4, min_z + t * span_z, 3.8, 5.2, h_near, ridge_near, i + 11);
        append_ridge_cluster(max_x + 6.8 + (i % 2) as f32 * 2.4, min_z + t * span_z, 3.8, 5.2, h_near * 0.95, ridge_near, i + 23);
        append_ridge_cluster(min_x + t * span_x, min_z - 6.8 - (i % 2) as f32 * 2.2, 5.4, 3.8, h_near * 1.15, ridge_near, i + 37);
        append_ridge_cluster(min_x + t * span_x, max_z + 7.0 + (i % 2) as f32 * 2.2, 5.2, 3.6, h_near * 0.80, ridge_near, i + 53);

        // Layer 2: Far ink-wash shanshui silhouettes
        append_ridge_cluster(min_x - 16.5, min_z + t * span_z, 6.2, 7.6, h_far, ridge_far, i + 71);
        append_ridge_cluster(max_x + 16.5, min_z + t * span_z, 6.2, 7.6, h_far * 0.92, ridge_far, i + 83);
        append_ridge_cluster(min_x + t * span_x, min_z - 16.5, 7.8, 6.0, h_far * 1.18, ridge_far, i + 97);
    }

    // Layer 3: Drifting Song-dynasty cloud-sea mist veil (`云海山岚`) floating between near & far ridges
    if mist_alpha > 0.05 {
        let mc = [mist_col.x, mist_col.y, mist_col.z];
        let my = base_y + 1.05;
        let mist_bands: [([f32; 3], [f32; 3], [f32; 3], [f32; 3]); 3] = [
            ([min_x - 15.5, my, min_z - 12.0], [min_x - 8.5, my + 0.15, min_z - 12.0], [min_x - 8.5, my + 0.15, max_z + 12.0], [min_x - 15.5, my, max_z + 12.0]),
            ([max_x + 8.5, my + 0.15, min_z - 12.0], [max_x + 15.5, my, min_z - 12.0], [max_x + 15.5, my, max_z + 12.0], [max_x + 8.5, my + 0.15, max_z + 12.0]),
            ([min_x - 14.0, my, min_z - 15.5], [max_x + 14.0, my, min_z - 15.5], [max_x + 14.0, my + 0.18, min_z - 8.5], [min_x - 14.0, my + 0.18, min_z - 8.5]),
        ];
        for (p0, p1, p2, p3) in mist_bands {
            push_quad(
                trans_verts, trans_inds,
                GpuVertex { pos: p0, normal: n_up, color: mc, mat_params: [0.0, 0.9, 0.0, mist_alpha * 0.55], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
                GpuVertex { pos: p1, normal: n_up, color: mc, mat_params: [0.0, 0.9, 0.0, mist_alpha], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
                GpuVertex { pos: p2, normal: n_up, color: mc, mat_params: [0.0, 0.9, 0.0, mist_alpha], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
                GpuVertex { pos: p3, normal: n_up, color: mc, mat_params: [0.0, 0.9, 0.0, mist_alpha * 0.55], flags_and_bone: FLAG_UNLIT, ..GpuVertex::default() },
            );
        }
    }
}
