//! Seamless 360-degree outer horizon panorama skirt & sculpted distant Guofeng mountain ridges.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::MapData;

use crate::render_core::GpuVertex;
use crate::scene_layout::TILE_WORLD_SIZE;

use super::{push_quad, push_vert, SHADER_LAVA, SHADER_TERRAIN, SHADER_WATER};

/// Sculpt a seamless 360-degree outer panorama apron around the playable map boundary so players
/// never see bare clear-color void even when standing on edge spawn points or zooming all the way out.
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

    // Detect perimeter theme from map id / border tiles
    let mut border_water = 0usize;
    let mut border_total = 0usize;
    for x in 0..map.width {
        for y in [0, map.height.saturating_sub(1)] {
            let t = map.tile_at(x, y);
            border_total += 1;
            if t == 6 || t == 13 || t == 3 {
                border_water += 1;
            }
        }
    }
    let is_ocean_map = border_water * 3 >= border_total.max(1)
        || map.id.contains("canglan")
        || map.id.contains("leize");
    let is_lava_map = map.id.contains("huoshan");
    let is_frost_map = map.id.contains("kunlun");
    let is_abyss_map = map.id.contains("youming");

    let water_rgb = hex_to_rgb(&map.atmosphere.water_color);
    let fog_rgb = hex_to_rgb(&map.atmosphere.fog_color);
    let (ground_inner, ground_outer, pat_id, base_y, ridge_col) = if is_ocean_map {
        (
            adjust_rgb(water_rgb, 0.34),
            adjust_rgb(fog_rgb, 0.52),
            3u8,
            -0.46f32,
            hex_to_rgb("#1C5B7A"),
        )
    } else if is_lava_map {
        (
            hex_to_rgb("#2C2228"),
            hex_to_rgb("#1E1216"),
            5u8,
            -0.38,
            hex_to_rgb("#482824"),
        )
    } else if is_frost_map {
        (
            hex_to_rgb("#7BAAD4"),
            mix_rgb(hex_to_rgb("#5A88B4"), fog_rgb, 0.5),
            4u8,
            -0.22,
            hex_to_rgb("#9EC6E8"),
        )
    } else if is_abyss_map {
        (
            hex_to_rgb("#261E3B"),
            hex_to_rgb("#171127"),
            12u8,
            -0.42,
            hex_to_rgb("#3A2B5C"),
        )
    } else if map.id.contains("jianzhong") {
        (
            hex_to_rgb("#494A54"),
            mix_rgb(hex_to_rgb("#353640"), fog_rgb, 0.45),
            5u8,
            -0.30,
            hex_to_rgb("#5E5966"),
        )
    } else {
        // Lush Guofeng emerald mountain valley apron (Changan, Qingqiu, Baicao, Mozhu, Sects)
        (
            hex_to_rgb("#2F6D52"),
            mix_rgb(hex_to_rgb("#224B3E"), fog_rgb, 0.50),
            2u8,
            -0.26,
            hex_to_rgb("#417B62"),
        )
    };

    let pat_norm = pat_id as f32 / 15.0;
    let gi = [ground_inner.x, ground_inner.y, ground_inner.z];
    let go = [ground_outer.x, ground_outer.y, ground_outer.z];
    let n_up = [0.0, 1.0, 0.0];
    let outer_y = base_y - 0.55;

    // 4 seamless trapezoidal apron wings (West, East, North, South) surrounding the map perimeter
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
        let skirt_shader = if is_lava_map && (idx == 0 || idx == 3) {
            SHADER_LAVA
        } else {
            SHADER_TERRAIN
        };
        push_quad(
            opaque_verts,
            opaque_inds,
            GpuVertex { pos: p0, normal: n_up, color: c0, mat_params: [pat_norm, 0.85, 0.0, ao0], flags_and_bone: skirt_shader, _pad: [0, 0] },
            GpuVertex { pos: p1, normal: n_up, color: c1, mat_params: [pat_norm, 0.85, 0.0, ao1], flags_and_bone: skirt_shader, _pad: [0, 0] },
            GpuVertex { pos: p2, normal: n_up, color: c2, mat_params: [pat_norm, 0.85, 0.0, ao2], flags_and_bone: skirt_shader, _pad: [0, 0] },
            GpuVertex { pos: p3, normal: n_up, color: c3, mat_params: [pat_norm, 0.85, 0.0, ao3], flags_and_bone: skirt_shader, _pad: [0, 0] },
        );
    }

    // Animated translucent ocean sheet over outer apron for island / sea / marsh maps
    if is_ocean_map {
        let wy = -0.105f32;
        let wc = [water_rgb.x, water_rgb.y, water_rgb.z];
        #[allow(clippy::type_complexity)]
        let ocean_wings: [([f32; 3], [f32; 3], [f32; 3], [f32; 3]); 4] = [
            ([min_x - pad, wy, min_z - pad], [min_x, wy, min_z], [min_x, wy, max_z], [min_x - pad, wy, max_z + pad]),
            ([max_x, wy, min_z], [max_x + pad, wy, min_z - pad], [max_x + pad, wy, max_z + pad], [max_x, wy, max_z]),
            ([min_x - pad, wy, min_z - pad], [max_x + pad, wy, min_z - pad], [max_x, wy, min_z], [min_x, wy, min_z]),
            ([min_x, wy, max_z], [max_x, wy, max_z], [max_x + pad, wy, max_z + pad], [min_x - pad, wy, max_z + pad]),
        ];
        for (p0, p1, p2, p3) in ocean_wings {
            push_quad(
                trans_verts,
                trans_inds,
                GpuVertex { pos: p0, normal: n_up, color: wc, mat_params: [0.0, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                GpuVertex { pos: p1, normal: n_up, color: wc, mat_params: [0.0, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                GpuVertex { pos: p2, normal: n_up, color: wc, mat_params: [0.0, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                GpuVertex { pos: p3, normal: n_up, color: wc, mat_params: [0.0, 0.2, 0.1, 0.80], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
            );
        }
    }

    // Sculpted distant Guofeng ink-wash mountain / glacier / basalt ridge ranges hugging the outer horizon
    let ridge_pat_norm = if is_frost_map {
        4.0 / 15.0
    } else if is_lava_map || is_abyss_map {
        5.0 / 15.0
    } else {
        2.0 / 15.0
    };
    let mut append_ridge_cluster = |cx: f32, cz: f32, r_x: f32, r_z: f32, h: f32, seed: u32| {
        // 3 overlapping organic asymmetric peaks per cluster so outer mountains look natural, never circular cones
        let sub_peaks: [(f32, f32, f32, f32); 3] = [
            (0.0, 0.0, 1.0, 1.0),
            (r_x * 0.42, r_z * 0.36, 0.72, 0.74),
            (-r_x * 0.38, -r_z * 0.34, 0.66, 0.68),
        ];
        for (k, (ox, oz, scale_r, scale_h)) in sub_peaks.into_iter().enumerate() {
            let segs = 10usize;
            let px = cx + ox;
            let pz = cz + oz;
            let peak_col = mix_rgb(ridge_col, mix_rgb(fog_rgb, Vec3::ONE, 0.18), 0.34);
            let foot_col = mix_rgb(adjust_rgb(ridge_col, 0.68), ground_inner, 0.45);
            let apex = push_vert(
                opaque_verts,
                [px + ((seed as f32 + k as f32).sin() * 0.4), base_y + h * scale_h, pz],
                [0.12, 0.96, 0.22],
                [peak_col.x, peak_col.y, peak_col.z],
                [ridge_pat_norm, 0.92, 0.0, 1.0],
                SHADER_TERRAIN,
            );
            let rim = opaque_verts.len() as u32;
            for i in 0..segs {
                let a = TAU * (i as f32 / segs as f32) + ((seed + k as u32) as f32 * 0.41);
                let jitter = 0.76 + 0.44 * (((seed.wrapping_mul(31) + i as u32 * 17 + k as u32 * 13) % 10) as f32 / 10.0);
                let (sa, ca) = a.sin_cos();
                let n = Vec3::new(ca * 0.65, 0.72, sa * 0.65).normalized();
                opaque_verts.push(GpuVertex {
                    pos: [px + ca * r_x * scale_r * jitter, base_y - 0.35, pz + sa * r_z * scale_r * jitter],
                    normal: [n.x, n.y, n.z],
                    color: [foot_col.x, foot_col.y, foot_col.z],
                    mat_params: [ridge_pat_norm, 0.95, 0.0, 0.86],
                    flags_and_bone: SHADER_TERRAIN,
                    _pad: [0, 0],
                });
            }
            for i in 0..segs {
                let n = (i + 1) % segs;
                opaque_inds.extend_from_slice(&[apex, rim + n as u32, rim + i as u32]);
            }
        }
    };

    // Place scenic outer ridge ranges along West, East, North, South horizons (well outside playable area)
    let span_x = (max_x - min_x).max(12.0);
    let span_z = (max_z - min_z).max(12.0);
    for i in 0..5u32 {
        let t = (i as f32 + 0.5) / 5.0;
        let h = 1.65 + ((i * 7) % 4) as f32 * 0.45;
        append_ridge_cluster(min_x - 6.8 - (i % 2) as f32 * 2.4, min_z + t * span_z, 3.8, 5.2, h, i + 11);
        append_ridge_cluster(max_x + 6.8 + (i % 2) as f32 * 2.4, min_z + t * span_z, 3.8, 5.2, h * 0.95, i + 23);
        append_ridge_cluster(min_x + t * span_x, min_z - 6.8 - (i % 2) as f32 * 2.2, 5.4, 3.8, h * 1.15, i + 37);
        append_ridge_cluster(min_x + t * span_x, max_z + 7.0 + (i % 2) as f32 * 2.2, 5.2, 3.6, h * 0.80, i + 53);
    }
}
