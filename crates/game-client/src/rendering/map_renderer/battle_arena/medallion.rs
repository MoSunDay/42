//! Authentic Inlaid Guofeng Taiji & Eight-Trigram (`八卦`) Courtyard Relief Medallion,
//! Cardinal Lotus Petals, Octagonal Brocade Track & Soft Drifting Perimeter Mist.

use std::f32::consts::{PI, TAU};

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, mix_rgb};

use crate::render_core::GpuVertex;

use super::super::decals::append_ring;
use super::super::{push_quad, FLAG_UNLIT};
use super::{ArenaPalette, DAIS_CZ, DAIS_RX, DAIS_RZ};

/// Push a flat unlit inlaid bar on the courtyard surface rotated by `angle_rad` around `(0, cz)`.
#[allow(clippy::too_many_arguments)]
fn push_floor_bar(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    angle_rad: f32,
    half_len: f32,
    half_thick: f32,
    col: Vec3,
    emissive: f32,
    alpha: f32,
) {
    let (sa, ca) = angle_rad.sin_cos();
    // Tangent along bar = (-sa, ca), radial = (ca, sa)
    let tx = -sa * half_len;
    let tz = ca * half_len;
    let rx = ca * half_thick;
    let rz = sa * half_thick;
    let mk = |x: f32, z: f32| GpuVertex {
        pos: [x, y, z],
        normal: [0.0, 1.0, 0.0],
        color: [col.x, col.y, col.z],
        mat_params: [0.0, 0.55, emissive, alpha],
        flags_and_bone: FLAG_UNLIT,
        ..GpuVertex::default()
    };
    push_quad(
        verts, inds,
        mk(cx - tx - rx, cz - tz - rz),
        mk(cx + tx - rx, cz + tz - rz),
        mk(cx + tx + rx, cz + tz + rz),
        mk(cx - tx + rx, cz - tz + rz),
    );
}

/// Push a soft flat circle disc on the courtyard floor (`y`).
#[allow(clippy::too_many_arguments)]
fn push_floor_disc(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    r: f32,
    segs: usize,
    col: Vec3,
    emissive: f32,
    alpha: f32,
) {
    let center = verts.len() as u32;
    verts.push(GpuVertex {
        pos: [cx, y, cz],
        normal: [0.0, 1.0, 0.0],
        color: [col.x, col.y, col.z],
        mat_params: [0.0, 0.55, emissive, alpha],
        flags_and_bone: FLAG_UNLIT,
        ..GpuVertex::default()
    });
    let rim = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        verts.push(GpuVertex {
            pos: [cx + ca * r, y, cz + sa * r],
            normal: [0.0, 1.0, 0.0],
            color: [col.x, col.y, col.z],
            mat_params: [0.0, 0.55, emissive, alpha],
            flags_and_bone: FLAG_UNLIT,
            ..GpuVertex::default()
        });
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        inds.extend_from_slice(&[center, rim + i as u32, rim + n as u32]);
    }
}

/// Sculpted disjoint Taiji Yin-Yang inlay at the heart of the courtyard (zero double-blend overlap seams!).
fn append_taiji_center(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, y: f32, pal: &ArenaPalette) {
    let r = 0.94f32;
    let yang_c = mix_rgb(pal.marble, pal.gold, 0.18);
    let yin_c = mix_rgb(pal.trim_channel, pal.valley, 0.36);
    let gold = adjust_rgb(pal.gold, 0.86);
    let rot = -PI * 0.25;
    let (sr, cr) = rot.sin_cos();
    let to_world = |lx: f32, lz: f32| -> [f32; 3] {
        [lx * cr - lz * sr, y + 0.001, DAIS_CZ + lx * sr + lz * cr]
    };

    let nr = 10usize;
    let nt = 40usize;
    let is_yang = |lx: f32, lz: f32| -> bool {
        let d_pos = (lx * lx + (lz - r * 0.5).powi(2)).sqrt();
        let d_neg = (lx * lx + (lz + r * 0.5).powi(2)).sqrt();
        if d_pos <= r * 0.5 {
            true
        } else if d_neg <= r * 0.5 {
            false
        } else {
            lx >= 0.0
        }
    };
    let mk = |p: [f32; 3], c: Vec3, em: f32, al: f32| GpuVertex {
        pos: p,
        normal: [0.0, 1.0, 0.0],
        color: [c.x, c.y, c.z],
        mat_params: [0.0, 0.55, em, al],
        flags_and_bone: FLAG_UNLIT,
        ..GpuVertex::default()
    };
    for ir in 0..nr {
        let r0 = r * (ir as f32) / (nr as f32);
        let r1 = r * ((ir + 1) as f32) / (nr as f32);
        let rm = (r0 + r1) * 0.5;
        for it in 0..nt {
            let a0 = TAU * (it as f32) / (nt as f32);
            let a1 = TAU * ((it + 1) as f32) / (nt as f32);
            let am = (a0 + a1) * 0.5;
            let (sm, cm) = am.sin_cos();
            let yang = is_yang(cm * rm, sm * rm);
            let (col, em) = if yang { (yang_c, 0.07) } else { (yin_c, 0.04) };
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            push_quad(
                verts, inds,
                mk(to_world(c0 * r0, s0 * r0), col, em, 0.44),
                mk(to_world(c1 * r0, s1 * r0), col, em, 0.44),
                mk(to_world(c1 * r1, s1 * r1), col, em, 0.44),
                mk(to_world(c0 * r1, s0 * r1), col, em, 0.44),
            );
        }
    }

    for half in [-1.0f32, 1.0f32] {
        let cz_l = half * r * 0.5;
        let segs = 14usize;
        let start_a = if half > 0.0 { -PI * 0.5 } else { PI * 0.5 };
        for i in 0..segs {
            let a0 = start_a + PI * (i as f32) / (segs as f32);
            let a1 = start_a + PI * ((i + 1) as f32) / (segs as f32);
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let ri = r * 0.5 - 0.022;
            let ro = r * 0.5 + 0.022;
            push_quad(
                verts, inds,
                mk(to_world(c0 * ri, cz_l + s0 * ri), gold, 0.12, 0.46),
                mk(to_world(c1 * ri, cz_l + s1 * ri), gold, 0.12, 0.46),
                mk(to_world(c1 * ro, cz_l + s1 * ro), gold, 0.12, 0.46),
                mk(to_world(c0 * ro, cz_l + s0 * ro), gold, 0.12, 0.46),
            );
        }
    }
    let eye_yang = to_world(0.0, r * 0.5);
    let eye_yin = to_world(0.0, -r * 0.5);
    push_floor_disc(verts, inds, eye_yang[0], y + 0.003, eye_yang[2], r * 0.15, 14, yin_c, 0.04, 0.68);
    push_floor_disc(verts, inds, eye_yin[0], y + 0.003, eye_yin[2], r * 0.15, 14, yang_c, 0.08, 0.68);
}

/// Render all 8 authentic Bagua Trigrams (`乾兑离震巽坎艮坤`) inlaid in antique gold around the Taiji compass.
fn append_eight_trigrams(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, y: f32, gold: Vec3) {
    // Each trigram: 3-bit mask [inner, middle, outer] where true = solid yang bar, false = split yin bar
    let trigrams: [[bool; 3]; 8] = [
        [true, true, true],    // 乾
        [true, true, false],   // 兑
        [true, false, true],   // 离
        [true, false, false],  // 震
        [false, true, true],   // 巽
        [false, true, false],  // 坎
        [false, false, true],  // 艮
        [false, false, false], // 坤
    ];
    let radii = [1.46f32, 1.66f32, 1.86f32];
    for (k, bars) in trigrams.iter().enumerate() {
        let a = TAU * (k as f32) / 8.0 + TAU / 16.0;
        let (sa, ca) = a.sin_cos();
        let tx = -sa;
        let tz = ca;
        for (line_idx, &solid) in bars.iter().enumerate() {
            let rad = radii[line_idx];
            let bx = ca * rad;
            let bz = DAIS_CZ + sa * rad;
            if solid {
                push_floor_bar(verts, inds, bx, y, bz, a, 0.32, 0.042, gold, 0.10, 0.42);
            } else {
                for s in [-1.0f32, 1.0f32] {
                    push_floor_bar(
                        verts, inds,
                        bx + tx * (s * 0.19),
                        y,
                        bz + tz * (s * 0.19),
                        a,
                        0.125,
                        0.042,
                        gold,
                        0.10,
                        0.42,
                    );
                }
            }
        }
    }
}

/// Paint delicate cardinal lotus-petal inlays & octagonal outer brocade frame on the martial floor.
fn append_lotus_and_brocade_frame(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, y: f32, pal: &ArenaPalette) {
    let gold = adjust_rgb(pal.gold, 0.86);
    let jade = mix_rgb(pal.trim_channel, pal.gold, 0.35);

    // Concentric crisp compass rings framing Taiji & Bagua
    append_ring(verts, inds, 0.0, y + 0.003, DAIS_CZ, 0.94, 1.04, 32, 0.0, gold, 0.12, 0.46);
    append_ring(verts, inds, 0.0, y + 0.002, DAIS_CZ, 1.18, 1.24, 32, 0.0, jade, 0.08, 0.34);
    append_ring(verts, inds, 0.0, y + 0.002, DAIS_CZ, 2.12, 2.24, 8, 0.0, gold, 0.12, 0.44);
    append_ring(verts, inds, 0.0, y + 0.001, DAIS_CZ, 2.34, 2.40, 8, 0.0, jade, 0.08, 0.32);

    // 8 fine radial spokes separating the 8 Bagua chambers
    for k in 0..8 {
        let a = TAU * (k as f32) / 8.0;
        let (sa, ca) = a.sin_cos();
        let mid_r = 1.68;
        push_floor_bar(
            verts, inds,
            ca * mid_r, y + 0.001, DAIS_CZ + sa * mid_r,
            a + PI * 0.5, 0.44, 0.024, gold, 0.08, 0.34,
        );
    }

    // 4 Cardinal lotus-petal diamonds at N / S / E / W
    for k in 0..4 {
        let a = TAU * (k as f32) / 4.0;
        let (sa, ca) = a.sin_cos();
        let tx = -sa;
        let tz = ca;
        let r0 = 2.42;
        let r_mid = 2.86;
        let r1 = 3.24;
        let w = 0.28;
        let mk = |x: f32, z: f32, al: f32| GpuVertex {
            pos: [x, y + 0.001, z],
            normal: [0.0, 1.0, 0.0],
            color: [gold.x, gold.y, gold.z],
            mat_params: [0.0, 0.55, 0.10, al],
            flags_and_bone: FLAG_UNLIT,
            ..GpuVertex::default()
        };
        push_quad(
            verts, inds,
            mk(ca * r0, DAIS_CZ + sa * r0, 0.32),
            mk(ca * r_mid + tx * w, DAIS_CZ + sa * r_mid + tz * w, 0.26),
            mk(ca * r1, DAIS_CZ + sa * r1, 0.36),
            mk(ca * r_mid - tx * w, DAIS_CZ + sa * r_mid - tz * w, 0.26),
        );
    }

    // Wide outer elliptical brocade track (`r ≈ 5.15`) + 16 inlaid gilt studs along courtyard rim
    let segs = 32usize;
    let (ox, oz) = (DAIS_RX * 0.80, DAIS_RZ * 0.80);
    let (ix, iz) = (DAIS_RX * 0.785, DAIS_RZ * 0.785);
    for i in 0..segs {
        let a0 = TAU * (i as f32) / (segs as f32);
        let a1 = TAU * (((i + 1) % segs) as f32) / (segs as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let mk = |x: f32, z: f32| GpuVertex {
            pos: [x, y + 0.001, z],
            normal: [0.0, 1.0, 0.0],
            color: [gold.x, gold.y, gold.z],
            mat_params: [0.0, 0.6, 0.08, 0.24],
            flags_and_bone: FLAG_UNLIT,
            ..GpuVertex::default()
        };
        push_quad(
            verts, inds,
            mk(c0 * ix, DAIS_CZ + s0 * iz),
            mk(c1 * ix, DAIS_CZ + s1 * iz),
            mk(c1 * ox, DAIS_CZ + s1 * oz),
            mk(c0 * ox, DAIS_CZ + s0 * oz),
        );
    }
}

/// Soft atmospheric cloud-mist ribbons drifting over the far water perimeter (adds dreamy Guofeng depth).
fn append_perimeter_mist_ribbons(verts: &mut Vec<GpuVertex>, inds: &mut Vec<u32>, pal: &ArenaPalette) {
    let mist_c = mix_rgb(pal.mist, Vec3::ONE, 0.38);
    let ribbons: [(f32, f32, f32, f32, f32, f32); 8] = [
        (-8.6, -6.2, 3.6, 1.5, -0.18, 0.22),
        (-2.6, -6.8, 4.2, 1.4, -0.16, 0.20),
        (3.4, -6.7, 4.0, 1.4, -0.16, 0.20),
        (8.8, -5.9, 3.6, 1.5, -0.18, 0.22),
        (-9.8, 1.2, 2.8, 2.2, -0.22, 0.16),
        (9.8, 1.0, 2.8, 2.2, -0.22, 0.16),
        (-8.2, 7.6, 3.8, 1.5, -0.24, 0.18),
        (8.2, 7.6, 3.8, 1.5, -0.24, 0.18),
    ];
    for (cx, cz, hw, hd, cy, alpha) in ribbons {
        // Feathered 5-vertex soft diamond mist puff (center bright, corners transparent — zero hard box seams!)
        let base = verts.len() as u32;
        let mk = |x: f32, z: f32, a: f32| GpuVertex {
            pos: [x, cy, z],
            normal: [0.0, 1.0, 0.0],
            color: [mist_c.x, mist_c.y, mist_c.z],
            mat_params: [0.0, 0.9, 0.22, a],
            flags_and_bone: FLAG_UNLIT,
            ..GpuVertex::default()
        };
        verts.push(mk(cx, cz, alpha));
        verts.push(mk(cx - hw, cz, 0.0));
        verts.push(mk(cx, cz - hd, 0.0));
        verts.push(mk(cx + hw, cz, 0.0));
        verts.push(mk(cx, cz + hd, 0.0));
        inds.extend_from_slice(&[
            base, base + 1, base + 2,
            base, base + 2, base + 3,
            base, base + 3, base + 4,
            base, base + 4, base + 1,
        ]);
    }
}

pub(super) fn append_taiji_bagua_medallion_and_mist(
    trans_verts: &mut Vec<GpuVertex>,
    trans_inds: &mut Vec<u32>,
    pal: &ArenaPalette,
) {
    let y = 0.012f32;
    let gold = adjust_rgb(pal.gold, 0.86);
    append_taiji_center(trans_verts, trans_inds, y, pal);
    append_eight_trigrams(trans_verts, trans_inds, y + 0.002, gold);
    append_lotus_and_brocade_frame(trans_verts, trans_inds, y, pal);
    append_perimeter_mist_ribbons(trans_verts, trans_inds, pal);
}
