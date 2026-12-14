//! Pure-functional sculpted hair buns, interlocking chevron braids, wrapped cloth hair ties,
//! and branched crystalline dragon horns.

use std::f32::consts::{PI, TAU};

use crate::core::math3d::{catmull_rom_chain, Mat4, Vec3};
use crate::core::palette::mix_rgb;

use super::strand::{make_hair_lock, sample_track, LockProfile, LockShade, OutwardMode};
use super::{push_colored, ColoredMesh, HairPalette};

/// Sculpted helical-coiled hair chignon/bun with silky twisted ridges and recessed wrap waist.
#[allow(clippy::too_many_arguments)]
pub fn make_coiled_bun(
    rx: f32,
    ry: f32,
    rz: f32,
    center: [f32; 3],
    tilt_deg: [f32; 3],
    coil_turns: f32,
    pal: HairPalette,
) -> ColoredMesh {
    let rings = 14usize;
    let sectors = 24usize;
    let rot = Mat4::trs([0.0; 3], tilt_deg, [1.0; 3]);
    let [cx, cy, cz] = center;

    let mut verts = Vec::with_capacity(2 + (rings - 1) * sectors);
    let mut colors = Vec::with_capacity(2 + (rings - 1) * sectors);

    let xform = |p: Vec3| -> Vec3 {
        let q = rot.transform_point(p);
        Vec3::new(cx + q.x, cy + q.y, cz + q.z)
    };

    verts.push(xform(Vec3::new(0.0, ry * 1.02, 0.0)));
    colors.push(mix_rgb(pal.base, pal.mid_hi, 0.22));

    for i in 1..rings {
        let phi = PI * (i as f32) / (rings as f32);
        let (sp, cp) = phi.sin_cos();
        let waist = 1.0 - 0.14 * (-((cp + 0.55) / 0.28).powi(2)).exp();
        for j in 0..sectors {
            let theta = TAU * (j as f32) / (sectors as f32);
            let (st, ct) = theta.sin_cos();
            let spiral = (theta * 5.0 + phi * coil_turns).sin() * 0.65
                + (theta * 10.0 + phi * coil_turns * 1.8).sin() * 0.35;
            let ridge = 1.0 + 0.048 * sp * spiral;
            verts.push(xform(Vec3::new(
                rx * sp * ct * waist * ridge,
                ry * cp,
                rz * sp * st * waist * ridge,
            )));

            let base_ao = ((-cp).max(0.0) * 0.48).clamp(0.0, 0.48);
            let mut c = mix_rgb(pal.base, pal.root, base_ao);
            c = if spiral > 0.0 {
                mix_rgb(c, pal.mid_hi, spiral * 0.16 * sp)
            } else {
                mix_rgb(c, pal.inner, (-spiral) * 0.22 * sp)
            };
            colors.push(c.clamp01());
        }
    }

    verts.push(xform(Vec3::new(0.0, -ry * 0.92, 0.0)));
    colors.push(pal.root);

    let mut faces = Vec::new();
    let s = sectors as u32;
    for j in 0..s {
        faces.push([0, 1 + (j + 1) % s, 1 + j]);
    }
    for i in 0..(rings - 2) {
        let r0 = 1 + (i as u32) * s;
        let r1 = r0 + s;
        for j in 0..s {
            let jn = (j + 1) % s;
            faces.push([r0 + j, r0 + jn, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r1 + j]);
        }
    }
    let bot = (verts.len() - 1) as u32;
    let last_r = 1 + ((rings - 2) as u32) * s;
    for j in 0..s {
        faces.push([bot, last_r + j, last_r + (j + 1) % s]);
    }

    (verts, colors, faces)
}

/// True interlocking 3-strand chevron/herringbone braid made of overlapping alternating angled plaits.
pub fn make_sculpted_braid(
    points: &[Vec3],
    radii: &[f32],
    segments: usize,
    outward_dir: Vec3,
    pal: HairPalette,
) -> ColoredMesh {
    let spine = catmull_rom_chain(points, 5);
    if spine.len() < 2 || segments < 4 {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let mut cum = vec![0.0f32; spine.len()];
    for i in 1..spine.len() {
        cum[i] = cum[i - 1] + (spine[i] - spine[i - 1]).len();
    }
    let total_len = cum[spine.len() - 1].max(1e-4);

    let sample_pt = |u: f32| -> (Vec3, Vec3) {
        let target = u.clamp(0.0, 1.0) * total_len;
        let mut idx = 0usize;
        while idx + 2 < spine.len() && cum[idx + 1] < target {
            idx += 1;
        }
        let seg_l = (cum[idx + 1] - cum[idx]).max(1e-5);
        let frac = ((target - cum[idx]) / seg_l).clamp(0.0, 1.0);
        (spine[idx].lerp(spine[idx + 1], frac), (spine[idx + 1] - spine[idx]).normalized())
    };

    let mut out: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());
    let base_out = outward_dir.normalized();

    for k in 0..segments {
        let u0 = (k as f32) / (segments as f32);
        let u1 = ((k as f32) + 1.55).min(segments as f32) / (segments as f32);
        let um = (u0 + u1) * 0.5;
        let (p0, t0) = sample_pt(u0);
        let (pm, tm) = sample_pt(um);
        let (p1, _) = sample_pt(u1);

        let nrm = (base_out - tm * base_out.dot(tm)).normalized();
        let right = tm.cross(nrm).normalized();
        let r = sample_track(radii, um);
        let side = if k % 2 == 0 { 1.0f32 } else { -1.0f32 };

        let plait_pts = [
            p0 + right * (side * r * 0.85) - nrm * (r * 0.12) - t0 * (r * 0.25),
            pm + right * (side * r * 0.34) + nrm * (r * 0.58),
            p1 - right * (side * r * 0.42) + nrm * (r * 0.14),
        ];
        push_colored(
            &mut out,
            make_hair_lock(
                &plait_pts,
                &[r * 0.58, r * 0.82, r * 0.46],
                &[r * 0.36, r * 0.50, r * 0.28],
                OutwardMode::FixedDir(nrm),
                3,
                LockProfile::BeveledRibbon,
                side * 0.22,
                pal,
                LockShade { root_ao: 0.44, tip_lift: 0.15, inner_layer: false },
            ),
        );
    }

    out
}

/// Sculpted double-wrapped plain cloth hair-tie band with neat knot & softly draped ribbon tails.
pub fn make_cloth_hair_tie(
    center: [f32; 3],
    major_r: f32,
    minor_r: f32,
    tilt_deg: [f32; 3],
    tail_dir: Vec3,
    tail_len: f32,
    pal: HairPalette,
) -> ColoredMesh {
    let mut out: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());
    let rot = Mat4::trs([0.0; 3], tilt_deg, [1.0; 3]);
    let c = Vec3::new(center[0], center[1], center[2]);
    let cord_pal = HairPalette {
        base: pal.cord,
        root: pal.cord_dark,
        inner: pal.cord_dark,
        mid_hi: mix_rgb(pal.cord, Vec3::ONE, 0.22),
        tip: pal.cord,
        cord: pal.cord,
        cord_dark: pal.cord_dark,
    };

    for &dy in &[-minor_r * 0.52, minor_r * 0.52] {
        let seg_u = 18usize;
        let seg_v = 8usize;
        let mut verts = Vec::with_capacity(seg_u * seg_v);
        let mut cols = Vec::with_capacity(seg_u * seg_v);
        for i in 0..seg_u {
            let u = TAU * (i as f32) / (seg_u as f32);
            let (su, cu) = u.sin_cos();
            let ripple = 1.0 + 0.03 * (u * 3.0).sin();
            for j in 0..seg_v {
                let v = TAU * (j as f32) / (seg_v as f32);
                let (sv, cv) = v.sin_cos();
                let rad = major_r * ripple + minor_r * cv;
                verts.push(c + rot.transform_point(Vec3::new(rad * cu, dy + minor_r * sv * 0.85, rad * su)));
                cols.push(mix_rgb(pal.cord_dark, pal.cord, 0.45 + (sv * 0.5 + 0.5) * 0.35 + (cv * 0.5 + 0.5) * 0.25));
            }
        }
        let mut faces = Vec::with_capacity(seg_u * seg_v * 2);
        let mv = seg_v as u32;
        for i in 0..seg_u {
            let inext = (i + 1) % seg_u;
            for j in 0..seg_v {
                let jnext = (j + 1) % seg_v;
                let a = (i as u32) * mv + (j as u32);
                let b = (inext as u32) * mv + (j as u32);
                let d = (i as u32) * mv + (jnext as u32);
                let e = (inext as u32) * mv + (jnext as u32);
                faces.push([a, d, e]);
                faces.push([a, e, b]);
            }
        }
        push_colored(&mut out, (verts, cols, faces));
    }

    if tail_len > 0.01 {
        let dir = tail_dir.normalized();
        let knot_pos = c + rot.transform_point(Vec3::new(0.0, 0.0, -major_r * 0.92));
        let side_ax = if dir.y.abs() < 0.92 { dir.cross(Vec3::UP).normalized() } else { Vec3::new(1.0, 0.0, 0.0) };
        for &s in &[-1.0f32, 1.0f32] {
            let p0 = knot_pos + side_ax * (s * minor_r * 0.85);
            let p1 = p0 + dir * (tail_len * 0.48) + side_ax * (s * tail_len * 0.14) + Vec3::new(0.0, -tail_len * 0.22, 0.0);
            let p2 = p0 + dir * tail_len + side_ax * (s * tail_len * 0.24) + Vec3::new(0.0, -tail_len * 0.58, 0.0);
            push_colored(
                &mut out,
                make_hair_lock(
                    &[p0, p1, p2],
                    &[minor_r * 0.85, minor_r * 1.02, minor_r * 0.45],
                    &[minor_r * 0.34, minor_r * 0.30, minor_r * 0.18],
                    OutwardMode::FixedDir(Vec3::new(0.0, 0.15, -1.0)),
                    3,
                    LockProfile::BeveledRibbon,
                    s * 0.18,
                    cord_pal,
                    LockShade::WISP,
                ),
            );
        }
    }

    out
}

