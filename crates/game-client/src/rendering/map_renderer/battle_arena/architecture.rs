//! Multi-ring sunlit Guofeng Jade Dais, true tangent-aligned white-jade balustrades (`望柱寻杖`),
//! ceremonial south marble stairway (`丹陛石阶`), and twin arched spirit-pond bridges (`玉带拱桥`).

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, mix_rgb};

use crate::render_core::GpuVertex;

use super::super::{push_quad, push_vert, SHADER_CLIFF, SHADER_TERRAIN};
use super::{
    push_oriented_box, push_prism, ArenaPalette, DAIS_CZ, DAIS_RX, DAIS_RZ, PAT_SANCTUARY_SLAB,
    SHADER_METAL, SHADER_STONE,
};

/// Build a smooth multi-ring radial dais with sunlit central court, recessed jade border & beveled curb.
fn append_sculpted_main_dais(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, pal: &ArenaPalette) {
    let segs = 36usize;
    let slab_pat = PAT_SANCTUARY_SLAB as f32 / 15.0;
    let curb_pat = 8.0 / 15.0;

    // 5 concentric rings: inner court -> mid court -> recessed jade channel -> raised white-jade rim
    let rings: [(f32, f32, Vec3, f32, f32); 5] = [
        (0.36, 0.002, mix_rgb(pal.dais_center, Vec3::ONE, 0.07), slab_pat, 0.99),
        (0.76, 0.000, mix_rgb(pal.dais_center, pal.dais_edge, 0.42), slab_pat, 0.96),
        (0.855, -0.012, pal.trim_channel, curb_pat, 0.86),
        (0.905, -0.010, mix_rgb(pal.trim_channel, pal.dais_edge, 0.35), curb_pat, 0.90),
        (1.000, 0.010, mix_rgb(pal.marble, pal.dais_center, 0.22), curb_pat, 1.00),
    ];

    let center_c = mix_rgb(pal.dais_center, Vec3::ONE, 0.12);
    let center = push_vert(
        verts,
        [0.0, 0.004, DAIS_CZ],
        [0.0, 1.0, 0.0],
        [center_c.x, center_c.y, center_c.z],
        [slab_pat, 0.25, 0.0, 1.0],
        SHADER_TERRAIN,
    );

    let mut ring_starts = Vec::with_capacity(rings.len());
    for &(rf, ry, col, pat, ao) in &rings {
        let base = verts.len() as u32;
        ring_starts.push(base);
        for i in 0..segs {
            let a = TAU * (i as f32) / (segs as f32);
            let (sa, ca) = a.sin_cos();
            // Subtle sunlight gradient: slightly warmer/brighter toward upper-left sun, richer south-east depth
            let sun = (-ca * 0.35 - sa * 0.45) * 0.045;
            let c = adjust_rgb(col, 1.0 + sun);
            let edge_soft = if rf > 0.84 { 0.42 } else { 0.28 };
            push_vert(
                verts,
                [ca * DAIS_RX * rf, ry, DAIS_CZ + sa * DAIS_RZ * rf],
                [0.0, 1.0, 0.0],
                [c.x, c.y, c.z],
                [pat, edge_soft, 0.0, ao],
                SHADER_TERRAIN,
            );
        }
    }

    // Center fan -> Ring 0
    for i in 0..segs {
        let n = (i + 1) % segs;
        inds.extend_from_slice(&[center, ring_starts[0] + i as u32, ring_starts[0] + n as u32]);
    }
    // Concentric quads between adjacent rings
    for r in 0..(rings.len() - 1) {
        let b0 = ring_starts[r];
        let b1 = ring_starts[r + 1];
        for i in 0..segs {
            let n = (i + 1) % segs;
            inds.extend_from_slice(&[b0 + i as u32, b1 + i as u32, b1 + n as u32]);
            inds.extend_from_slice(&[b0 + i as u32, b1 + n as u32, b0 + n as u32]);
        }
    }

    // Carved beveled stone skirt dropping from main dais (`y = 0.01`) to lower jade terrace (`y = -0.22`)
    let wall_top = mix_rgb(pal.marble, pal.dais_edge, 0.35);
    let wall_bot = adjust_rgb(pal.terrace, 0.74);
    for i in 0..segs {
        let a0 = TAU * (i as f32) / (segs as f32);
        let a1 = TAU * (((i + 1) % segs) as f32) / (segs as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let nrm = Vec3::new((c0 + c1) * 0.5, 0.24, (s0 + s1) * 0.5).normalized();
        let mk = |p: [f32; 3], c: Vec3| GpuVertex {
            pos: p,
            normal: [nrm.x, nrm.y, nrm.z],
            color: [c.x, c.y, c.z],
            mat_params: [0.0, 0.76, 0.0, 1.0],
            flags_and_bone: SHADER_CLIFF,
            ..GpuVertex::default()
        };
        push_quad(
            verts, inds,
            mk([c0 * DAIS_RX, 0.010, DAIS_CZ + s0 * DAIS_RZ], wall_top),
            mk([c1 * DAIS_RX, 0.010, DAIS_CZ + s1 * DAIS_RZ], wall_top),
            mk([c1 * (DAIS_RX + 0.16), -0.22, DAIS_CZ + s1 * (DAIS_RZ + 0.16)], wall_bot),
            mk([c0 * (DAIS_RX + 0.16), -0.22, DAIS_CZ + s0 * (DAIS_RZ + 0.16)], wall_bot),
        );
    }

    // Lower outer jade terrace (`y = -0.22 -> -0.52`) resting cleanly in the spirit pond
    let (lrx, lrz) = (DAIS_RX + 0.82, DAIS_RZ + 0.72);
    let outer_pat = pal.outer_pat_id as f32 / 15.0;
    let t_in = mix_rgb(pal.terrace, pal.dais_edge, 0.24);
    let t_out = adjust_rgb(pal.terrace, 0.86);
    let l_in = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        push_vert(verts, [ca * DAIS_RX, -0.22, DAIS_CZ + sa * DAIS_RZ], [0.0, 1.0, 0.0], [t_in.x, t_in.y, t_in.z], [outer_pat, 0.65, 0.0, 0.84], SHADER_TERRAIN);
    }
    let l_out = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        push_vert(verts, [ca * lrx, -0.22, DAIS_CZ + sa * lrz], [0.0, 1.0, 0.0], [t_out.x, t_out.y, t_out.z], [outer_pat, 0.72, 0.0, 0.94], SHADER_TERRAIN);
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        inds.extend_from_slice(&[l_in + i as u32, l_out + i as u32, l_out + n as u32]);
        inds.extend_from_slice(&[l_in + i as u32, l_out + n as u32, l_in + n as u32]);
    }
    let sub_top = adjust_rgb(pal.terrace, 0.78);
    let sub_bot = adjust_rgb(pal.valley, 0.70);
    for i in 0..segs {
        let a0 = TAU * (i as f32) / (segs as f32);
        let a1 = TAU * (((i + 1) % segs) as f32) / (segs as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let nrm = Vec3::new((c0 + c1) * 0.5, 0.20, (s0 + s1) * 0.5).normalized();
        let mk = |p: [f32; 3], c: Vec3| GpuVertex {
            pos: p,
            normal: [nrm.x, nrm.y, nrm.z],
            color: [c.x, c.y, c.z],
            mat_params: [0.0, 0.80, 0.0, 1.0],
            flags_and_bone: SHADER_CLIFF,
            ..GpuVertex::default()
        };
        push_quad(
            verts, inds,
            mk([c0 * lrx, -0.22, DAIS_CZ + s0 * lrz], sub_top),
            mk([c1 * lrx, -0.22, DAIS_CZ + s1 * lrz], sub_top),
            mk([c1 * (lrx + 0.24), -0.52, DAIS_CZ + s1 * (lrz + 0.24)], sub_bot),
            mk([c0 * (lrx + 0.24), -0.52, DAIS_CZ + s0 * (lrz + 0.24)], sub_bot),
        );
    }
}

/// Sculpted white-jade newel post (`望柱`) with plinth, tapered shaft & gilded lotus-bud cap.
fn append_lotus_newel_post(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, x: f32, y_base: f32, z: f32, scale: f32, pal: &ArenaPalette) {
    let jade = pal.marble;
    let trim = adjust_rgb(pal.marble, 0.90);
    push_prism(verts, inds, x, y_base, y_base + 0.09 * scale, z, 0.135 * scale, 0.120 * scale, 8, trim, SHADER_STONE);
    push_prism(verts, inds, x, y_base + 0.09 * scale, y_base + 0.49 * scale, z, 0.092 * scale, 0.082 * scale, 8, jade, SHADER_STONE);
    push_prism(verts, inds, x, y_base + 0.49 * scale, y_base + 0.54 * scale, z, 0.110 * scale, 0.096 * scale, 8, trim, SHADER_STONE);
    push_prism(verts, inds, x, y_base + 0.54 * scale, y_base + 0.63 * scale, z, 0.072 * scale, 0.022 * scale, 8, pal.gold, SHADER_METAL);
}

/// True tangent-aligned Guofeng white-jade balustrades (`望柱寻杖石栏`) along north & upper-flank rim.
fn append_carved_balustrades(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, pal: &ArenaPalette) {
    let segs = 28usize;
    let (rx, rz) = (DAIS_RX - 0.14, DAIS_RZ - 0.14);
    let mut posts = Vec::with_capacity(segs);
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        let px = ca * rx;
        let pz = DAIS_CZ + sa * rz;
        // Leave south camera opening (`pz > 3.55`) & narrow north ceremonial entry (`|px| < 1.15 && pz < -4.2`) clear!
        let open_south = pz > 3.55;
        let open_north_gate = pz < -4.2 && px.abs() < 1.05;
        posts.push((px, pz, !open_south && !open_north_gate));
    }

    let jade = pal.marble;
    let rail_shade = adjust_rgb(pal.marble, 0.91);
    let plaque_c = mix_rgb(pal.marble, pal.dais_center, 0.35);

    for i in 0..segs {
        let (px, pz, active) = posts[i];
        if !active {
            continue;
        }
        append_lotus_newel_post(verts, inds, px, 0.008, pz, 0.96, pal);

        let (nx, nz, next_active) = posts[(i + 1) % segs];
        if !next_active {
            continue;
        }
        let dx = nx - px;
        let dz = nz - pz;
        let span = (dx * dx + dz * dz).sqrt();
        if span < 0.25 || span > 3.2 {
            continue;
        }
        let yaw = dz.atan2(dx);
        let mx = (px + nx) * 0.5;
        let mz = (pz + nz) * 0.5;
        let half_len = (span * 0.5 - 0.08).max(0.12);

        // Plinth curb (`地栿`), lower beam, top handrail (`寻杖`), carved relief plaque & 3 slender balusters
        push_oriented_box(verts, inds, mx, 0.008, 0.082, mz, half_len, 0.068, yaw, rail_shade, SHADER_STONE);
        push_oriented_box(verts, inds, mx, 0.135, 0.185, mz, half_len, 0.044, yaw, jade, SHADER_STONE);
        push_oriented_box(verts, inds, mx, 0.395, 0.455, mz, half_len, 0.056, yaw, jade, SHADER_STONE);
        push_oriented_box(verts, inds, mx, 0.205, 0.375, mz, half_len * 0.44, 0.026, yaw, plaque_c, SHADER_STONE);
        push_oriented_box(verts, inds, mx, 0.255, 0.325, mz, half_len * 0.16, 0.036, yaw, pal.gold, SHADER_METAL);

        for frac in [0.24f32, 0.76f32] {
            let bx = px + dx * frac;
            let bz = pz + dz * frac;
            push_oriented_box(verts, inds, bx, 0.180, 0.400, bz, 0.034, 0.034, yaw, jade, SHADER_STONE);
        }
    }
}

/// Ceremonial south marble stairway with flanking cheek-walls (`垂带`) & twin arched pond bridges.
fn append_stairs_and_arched_bridges(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, pal: &ArenaPalette) {
    let jade = pal.marble;
    let tread_shade = adjust_rgb(pal.marble, 0.92);
    let step_z0 = DAIS_CZ + DAIS_RZ - 0.02;

    // 4-step ceremonial south stairway descending smoothly to lower terrace (`y = 0.0 -> -0.22`)
    for step in 0..4 {
        let sf = step as f32;
        let y_hi = -0.015 - sf * 0.054;
        let y_lo = y_hi - 0.064;
        let cz = step_z0 + 0.16 + sf * 0.26;
        let hw = 1.72 + sf * 0.08;
        push_oriented_box(verts, inds, 0.0, y_lo, y_hi, cz, hw, 0.145, 0.0, if step % 2 == 0 { jade } else { tread_shade }, SHADER_STONE);
    }
    // Flanking carved cheek-walls (`垂带`) & foot lotus posts
    for side in [-1.0f32, 1.0f32] {
        let cx = side * 1.98;
        push_oriented_box(verts, inds, cx, -0.23, 0.09, step_z0 + 0.56, 0.15, 0.58, 0.0, jade, SHADER_STONE);
        push_oriented_box(verts, inds, cx, 0.09, 0.13, step_z0 + 0.56, 0.07, 0.52, 0.0, pal.gold, SHADER_METAL);
        append_lotus_newel_post(verts, inds, cx, -0.22, step_z0 + 1.12, 0.82, pal);
    }

    // Ceremonial north terrace landing & stepped approach linking north balustrade opening to north focal landmark
    let north_z = DAIS_CZ - DAIS_RZ;
    for step in 0..3 {
        let sf = step as f32;
        let y_hi = -0.02 - sf * 0.065;
        let y_lo = y_hi - 0.075;
        let cz = north_z - 0.12 - sf * 0.24;
        push_oriented_box(verts, inds, 0.0, y_lo, y_hi, cz, 1.18 + sf * 0.08, 0.135, 0.0, if step % 2 == 0 { jade } else { tread_shade }, SHADER_STONE);
    }
    // Raised white-jade shrine plinth on north terrace for focal landmark + twin side censer pedestals
    push_oriented_box(verts, inds, 0.0, -0.46, -0.20, north_z - 1.10, 1.85, 0.72, 0.0, mix_rgb(pal.marble, pal.terrace, 0.30), SHADER_STONE);
    for side in [-1.0f32, 1.0f32] {
        push_prism(verts, inds, side * 2.55, -0.42, -0.18, north_z - 0.52, 0.62, 0.52, 8, tread_shade, SHADER_STONE);
    }

    // Twin smooth continuous-arch jade bridges (`玉带拱桥`) starting cleanly from the outer terrace rim
    let bridge_specs: [(f32, f32, f32); 2] = [
        (8.75, -3.55, -0.44),
        (-8.75, 4.35, -0.44),
    ];
    let plank_pat = 1.0; // pattern index 15 (15/15)
    for (bx, bz, yaw) in bridge_specs {
        let (sy, cy) = yaw.sin_cos();
        let segs = 10usize;
        let span = 2.55f32;
        let half_w = 0.66f32;
        let deck_c = mix_rgb(pal.marble, pal.dais_center, 0.22);
        let mk_deck = |x: f32, y: f32, z: f32, c: Vec3| GpuVertex {
            pos: [x, y, z],
            normal: [0.0, 1.0, 0.0],
            color: [c.x, c.y, c.z],
            mat_params: [plank_pat, 0.55, 0.0, 1.0],
            flags_and_bone: SHADER_TERRAIN,
            ..GpuVertex::default()
        };
        let arch_pt = |t: f32, side_off: f32, y_add: f32| -> [f32; 3] {
            let d = t * span;
            let ay = -0.22 + (1.0 - (t * 2.0).powi(2)) * 0.22 + y_add;
            [bx + d * cy - side_off * sy, ay, bz + d * sy + side_off * cy]
        };
        for s in 0..segs {
            let t0 = (s as f32) / (segs as f32) - 0.5;
            let t1 = ((s + 1) as f32) / (segs as f32) - 0.5;
            let p00 = arch_pt(t0, -half_w, 0.0);
            let p10 = arch_pt(t1, -half_w, 0.0);
            let p11 = arch_pt(t1, half_w, 0.0);
            let p01 = arch_pt(t0, half_w, 0.0);
            push_quad(verts, inds, mk_deck(p00[0], p00[1], p00[2], deck_c), mk_deck(p10[0], p10[1], p10[2], deck_c), mk_deck(p11[0], p11[1], p11[2], deck_c), mk_deck(p01[0], p01[1], p01[2], deck_c));
            let tm = (t0 + t1) * 0.5;
            let arch_ym = -0.22 + (1.0 - (tm * 2.0).powi(2)) * 0.22;
            let seg_hl = span / (segs as f32) * 0.54;
            for r_side in [-1.0f32, 1.0f32] {
                let rp = arch_pt(tm, r_side * (half_w + 0.02), 0.0);
                push_oriented_box(verts, inds, rp[0], arch_ym - 0.14, arch_ym + 0.05, rp[2], seg_hl, 0.058, yaw, jade, SHADER_STONE);
                push_oriented_box(verts, inds, rp[0], arch_ym + 0.18, arch_ym + 0.24, rp[2], seg_hl, 0.044, yaw, jade, SHADER_STONE);
            }
        }
        for end_s in [-1.0f32, 1.0f32] {
            for r_side in [-1.0f32, 1.0f32] {
                let pp = arch_pt(end_s * 0.48, r_side * (half_w + 0.03), 0.0);
                append_lotus_newel_post(verts, inds, pp[0], -0.24, pp[2], 0.62, pal);
            }
        }
    }
}

pub(super) fn append_sanctuary_dais_and_balustrades(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    pal: &ArenaPalette,
) {
    append_sculpted_main_dais(verts, inds, pal);
    append_carved_balustrades(verts, inds, pal);
    append_stairs_and_arched_bridges(verts, inds, pal);
}
