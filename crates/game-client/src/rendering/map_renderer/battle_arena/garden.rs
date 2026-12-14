//! Shimmering Spirit Lotus Pond (or Molten Lava Chasm), Animated Shoreline Foam Collars,
//! Sculpted Corner Taihu Rock Islets (`太湖石假山`) & Floating Jade Lotus Blossoms.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, mix_rgb};

use crate::render_core::GpuVertex;

use super::super::{push_quad, push_vert, SHADER_LAVA, SHADER_TERRAIN, SHADER_WATER};
use super::{ArenaPalette, DAIS_CZ, DAIS_RX, DAIS_RZ, SHADER_STONE};

/// Build a sculpted organic multi-faceted Guofeng garden boulder / mossy crag islet.
#[allow(clippy::too_many_arguments)]
fn append_sculpted_rock(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y_base: f32,
    cz: f32,
    rx: f32,
    rz: f32,
    h: f32,
    seed: u32,
    pal: &ArenaPalette,
) {
    let segs = 9usize;
    let top_c = mix_rgb(pal.rock, pal.rock_moss, 0.58);
    let mid_c = pal.rock;
    let bot_c = adjust_rgb(pal.rock, 0.66);
    let pat = pal.outer_pat_id as f32 / 15.0;

    let apex = push_vert(
        verts,
        [cx + ((seed % 5) as f32 - 2.0) * 0.08, y_base + h, cz],
        [0.08, 0.96, 0.22],
        [top_c.x, top_c.y, top_c.z],
        [pat, 0.85, 0.0, 1.0],
        SHADER_TERRAIN,
    );
    let mid_ring = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32) + (seed as f32) * 0.37;
        let j = 0.78 + 0.36 * (((seed.wrapping_mul(31) + i as u32 * 17) % 10) as f32 / 10.0);
        let (sa, ca) = a.sin_cos();
        let n = Vec3::new(ca * 0.58, 0.76, sa * 0.58).normalized();
        let c = mix_rgb(mid_c, top_c, 0.35);
        push_vert(
            verts,
            [cx + ca * rx * 0.62 * j, y_base + h * 0.58, cz + sa * rz * 0.62 * j],
            [n.x, n.y, n.z],
            [c.x, c.y, c.z],
            [pat, 0.88, 0.0, 0.95],
            SHADER_TERRAIN,
        );
    }
    let bot_ring = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32) + (seed as f32) * 0.37;
        let j = 0.82 + 0.32 * (((seed.wrapping_mul(19) + i as u32 * 23) % 10) as f32 / 10.0);
        let (sa, ca) = a.sin_cos();
        let n = Vec3::new(ca * 0.72, 0.54, sa * 0.72).normalized();
        push_vert(
            verts,
            [cx + ca * rx * j, y_base, cz + sa * rz * j],
            [n.x, n.y, n.z],
            [bot_c.x, bot_c.y, bot_c.z],
            [pat, 0.92, 0.0, 0.86],
            SHADER_TERRAIN,
        );
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        inds.extend_from_slice(&[apex, mid_ring + i as u32, mid_ring + n as u32]);
        inds.extend_from_slice(&[mid_ring + i as u32, bot_ring + i as u32, bot_ring + n as u32]);
        inds.extend_from_slice(&[mid_ring + i as u32, bot_ring + n as u32, mid_ring + n as u32]);
    }
}

/// Floating jade lotus pad with pie-notch silhouette & layered blooming pink/ivory lotus petals!
#[allow(clippy::too_many_arguments)]
fn append_lotus_cluster(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    scale: f32,
    has_bloom: bool,
    yaw: f32,
    pal: &ArenaPalette,
) {
    let pad_c = pal.lotus_pad;
    let pad_hi = mix_rgb(pal.lotus_pad, Vec3::ONE, 0.16);
    let r = 0.44 * scale;
    let segs = 10usize;
    let center = verts.len() as u32;
    verts.push(GpuVertex {
        pos: [cx, y + 0.014, cz],
        normal: [0.0, 1.0, 0.0],
        color: [pad_hi.x, pad_hi.y, pad_hi.z],
        mat_params: [0.0, 0.65, 0.0, 1.0],
        flags_and_bone: SHADER_STONE,
        ..GpuVertex::default()
    });
    let rim = verts.len() as u32;
    // Sweep 325° so each pad has a genuine organic lotus-leaf notch!
    for i in 0..=segs {
        let a = yaw + (TAU * 0.90) * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        verts.push(GpuVertex {
            pos: [cx + ca * r, y + 0.010, cz + sa * r],
            normal: [0.0, 1.0, 0.0],
            color: [pad_c.x, pad_c.y, pad_c.z],
            mat_params: [0.0, 0.72, 0.0, 1.0],
            flags_and_bone: SHADER_STONE,
            ..GpuVertex::default()
        });
    }
    for i in 0..segs {
        inds.extend_from_slice(&[center, rim + i as u32, rim + (i + 1) as u32]);
    }

    if !has_bloom {
        return;
    }
    // 6 sculpted upturned lotus petals + warm golden stamen core
    let petal_outer = pal.lotus_bloom;
    let petal_tip = mix_rgb(pal.lotus_bloom, Vec3::ONE, 0.42);
    let stamen = pal.gold;
    let bx = cx + 0.08 * scale;
    let bz = cz - 0.04 * scale;
    for p in 0..6 {
        let a = yaw + TAU * (p as f32) / 6.0;
        let (sa, ca) = a.sin_cos();
        let tx = -sa * 0.08 * scale;
        let tz = ca * 0.08 * scale;
        let mk = |pos: [f32; 3], c: Vec3| GpuVertex {
            pos,
            normal: [ca * 0.4, 0.88, sa * 0.4],
            color: [c.x, c.y, c.z],
            mat_params: [0.0, 0.45, 0.14, 1.0],
            flags_and_bone: SHADER_STONE,
            ..GpuVertex::default()
        };
        push_quad(
            verts, inds,
            mk([bx, y + 0.025, bz], petal_outer),
            mk([bx + ca * 0.12 * scale + tx, y + 0.065 * scale, bz + sa * 0.12 * scale + tz], petal_outer),
            mk([bx + ca * 0.22 * scale, y + 0.115 * scale, bz + sa * 0.22 * scale], petal_tip),
            mk([bx + ca * 0.12 * scale - tx, y + 0.065 * scale, bz + sa * 0.12 * scale - tz], petal_outer),
        );
    }
    // Warm stamen center bud
    let sc = verts.len() as u32;
    verts.push(GpuVertex {
        pos: [bx, y + 0.10 * scale, bz],
        normal: [0.0, 1.0, 0.0],
        color: [stamen.x, stamen.y, stamen.z],
        mat_params: [0.0, 0.4, 0.32, 1.0],
        flags_and_bone: SHADER_STONE,
        ..GpuVertex::default()
    });
    for i in 0..6 {
        let a = TAU * (i as f32) / 6.0;
        let (sa, ca) = a.sin_cos();
        verts.push(GpuVertex {
            pos: [bx + ca * 0.055 * scale, y + 0.06 * scale, bz + sa * 0.055 * scale],
            normal: [ca * 0.5, 0.85, sa * 0.5],
            color: [stamen.x, stamen.y, stamen.z],
            mat_params: [0.0, 0.4, 0.28, 1.0],
            flags_and_bone: SHADER_STONE,
            ..GpuVertex::default()
        });
    }
    for i in 0..6 {
        let n = (i + 1) % 6;
        inds.extend_from_slice(&[sc, sc + 1 + i as u32, sc + 1 + n as u32]);
    }
}

/// Animated shoreline ripple & foam collar (`metallic = 0.86` inside `SHADER_WATER`) hugging an ellipse.
#[allow(clippy::too_many_arguments)]
fn append_shoreline_foam_collar(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    rx_in: f32,
    rz_in: f32,
    band_w: f32,
    segs: usize,
    pal: &ArenaPalette,
) {
    let mc = [pal.moat.x, pal.moat.y, pal.moat.z];
    let in_base = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        push_vert(verts, [cx + ca * rx_in, y, cz + sa * rz_in], [0.0, 1.0, 0.0], mc, [0.88, 0.22, 0.14, 0.86], SHADER_WATER);
    }
    let out_base = verts.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        push_vert(
            verts,
            [cx + ca * (rx_in + band_w), y, cz + sa * (rz_in + band_w)],
            [0.0, 1.0, 0.0],
            mc,
            [0.0, 0.22, 0.14, 0.0],
            SHADER_WATER,
        );
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        inds.extend_from_slice(&[in_base + i as u32, out_base + i as u32, out_base + n as u32]);
        inds.extend_from_slice(&[in_base + i as u32, out_base + n as u32, in_base + n as u32]);
    }
}

pub(super) fn append_valley_pond_and_garden(
    opaque_verts: &mut Vec<GpuVertex>,
    opaque_inds: &mut Vec<u32>,
    trans_verts: &mut Vec<GpuVertex>,
    trans_inds: &mut Vec<u32>,
    pal: &ArenaPalette,
) {
    let pat_norm = pal.outer_pat_id as f32 / 15.0;

    // 1. Deep pond seabed / canyon valley spanning full viewport horizon (zero void edges!)
    let v_in = [pal.valley.x, pal.valley.y, pal.valley.z];
    let v_out = [pal.mist.x, pal.mist.y, pal.mist.z];
    push_quad(
        opaque_verts, opaque_inds,
        GpuVertex { pos: [-30.0, -0.76, -28.0], normal: [0.0, 1.0, 0.0], color: v_out, mat_params: [pat_norm, 0.90, 0.0, 0.95], flags_and_bone: SHADER_TERRAIN, ..GpuVertex::default() },
        GpuVertex { pos: [30.0, -0.76, -28.0], normal: [0.0, 1.0, 0.0], color: v_out, mat_params: [pat_norm, 0.90, 0.0, 0.95], flags_and_bone: SHADER_TERRAIN, ..GpuVertex::default() },
        GpuVertex { pos: [30.0, -0.64, 26.0], normal: [0.0, 1.0, 0.0], color: v_in, mat_params: [pat_norm, 0.85, 0.0, 0.95], flags_and_bone: SHADER_TERRAIN, ..GpuVertex::default() },
        GpuVertex { pos: [-30.0, -0.64, 26.0], normal: [0.0, 1.0, 0.0], color: v_in, mat_params: [pat_norm, 0.85, 0.0, 0.95], flags_and_bone: SHADER_TERRAIN, ..GpuVertex::default() },
    );

    // 2. Shimmering animated lotus pond (or glowing magma river on M09)
    let water_y = -0.34f32;
    let mc = [pal.moat.x, pal.moat.y, pal.moat.z];
    let water_shader = if pal.is_lava { SHADER_LAVA } else { SHADER_WATER };
    let (wv, wi) = if pal.is_lava {
        (&mut *opaque_verts, &mut *opaque_inds)
    } else {
        (&mut *trans_verts, &mut *trans_inds)
    };
    push_quad(
        wv, wi,
        GpuVertex { pos: [-26.0, water_y, -24.0], normal: [0.0, 1.0, 0.0], color: mc, mat_params: [0.06, 0.22, 0.16, 0.84], flags_and_bone: water_shader, ..GpuVertex::default() },
        GpuVertex { pos: [26.0, water_y, -24.0], normal: [0.0, 1.0, 0.0], color: mc, mat_params: [0.06, 0.22, 0.16, 0.84], flags_and_bone: water_shader, ..GpuVertex::default() },
        GpuVertex { pos: [26.0, water_y, 22.0], normal: [0.0, 1.0, 0.0], color: mc, mat_params: [0.06, 0.22, 0.16, 0.84], flags_and_bone: water_shader, ..GpuVertex::default() },
        GpuVertex { pos: [-26.0, water_y, 22.0], normal: [0.0, 1.0, 0.0], color: mc, mat_params: [0.06, 0.22, 0.16, 0.84], flags_and_bone: water_shader, ..GpuVertex::default() },
    );
    if !pal.is_lava {
        append_shoreline_foam_collar(
            trans_verts, trans_inds, 0.0, water_y + 0.008, DAIS_CZ,
            DAIS_RX + 0.86, DAIS_RZ + 0.76, 0.85, 36, pal,
        );
    }

    // 3. Sculpted corner garden islets & mossy Taihu rock banks framed cleanly inside the 4 viewport corners!
    let islets: [(f32, f32, f32, f32, f32, u32); 10] = [
        // Upper-left scenic islet cluster
        (-8.2, -5.5, 2.3, 1.6, 1.05, 11),
        (-6.7, -6.2, 1.4, 1.1, 0.78, 19),
        // Upper-right scenic islet cluster
        (8.2, -5.5, 2.3, 1.6, 1.10, 29),
        (6.8, -6.2, 1.4, 1.1, 0.82, 37),
        // Lower-left water-garden rocks (visible bottom-left corner!)
        (-8.4, 6.2, 2.2, 1.7, 0.86, 47),
        (-6.4, 7.2, 1.4, 1.1, 0.62, 59),
        // Lower-right water-garden rocks (visible bottom-right corner!)
        (8.4, 6.2, 2.2, 1.7, 0.88, 71),
        (6.5, 7.2, 1.4, 1.1, 0.64, 83),
        // Far flank garden shore stones
        (-9.6, 0.2, 1.5, 1.8, 0.75, 97),
        (9.6, 0.2, 1.5, 1.8, 0.75, 109),
    ];
    for (ix, iz, rx, rz, h, seed) in islets {
        append_sculpted_rock(opaque_verts, opaque_inds, ix, -0.58, iz, rx, rz, h, seed, pal);
        if !pal.is_lava {
            append_shoreline_foam_collar(trans_verts, trans_inds, ix, water_y + 0.008, iz, rx * 0.92, rz * 0.92, 0.55, 14, pal);
        }
    }

    // 4. Floating jade lotus pads & blooming pink/white spirit lotuses across the visible pond corners
    if !pal.is_lava {
        let lotuses: [(f32, f32, f32, bool, f32); 14] = [
            (-5.4, -6.1, 0.95, true, 0.4),
            (-4.4, -6.5, 0.72, false, 2.1),
            (5.3, -6.1, 0.98, true, 1.2),
            (4.3, -6.5, 0.74, false, 3.8),
            (-6.2, 6.0, 1.05, true, 0.8),
            (-5.1, 6.6, 0.82, false, 2.7),
            (-3.8, 7.3, 0.92, true, 4.4),
            (6.1, 5.9, 1.02, true, 1.9),
            (5.0, 6.6, 0.80, false, 3.5),
            (3.9, 7.3, 0.90, true, 5.1),
            (-8.8, -2.5, 0.88, !pal.is_frost, 1.4),
            (8.8, -1.6, 0.86, !pal.is_frost, 2.8),
            (-8.6, 2.4, 0.90, true, 0.5),
            (8.7, 3.4, 0.86, true, 4.0),
        ];
        for (lx, lz, sc, bloom, yaw) in lotuses {
            append_lotus_cluster(opaque_verts, opaque_inds, lx, water_y, lz, sc, bloom, yaw, pal);
        }
    }
}
