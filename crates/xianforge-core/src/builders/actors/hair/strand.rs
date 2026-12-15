//! Pure-functional sculpted hair strand (`make_hair_lock`) and anatomically conformed
//! parted cranium hair volume (`make_sculpted_hair_cap`).

use std::f32::consts::{PI, TAU};

use crate::core::math3d::{catmull_rom_chain, Vec3};
use crate::core::palette::mix_rgb;
use crate::core::primitives::deform_human_head_local;

use super::{ColoredMesh, HairCtx, HairPalette};

/// Cross-section sculpting profile for a hair lock.
#[derive(Debug, Clone, Copy)]
pub enum LockProfile {
    /// 7-point sculpted beveled crescent with smooth central silk crest & tapered knife edges.
    BeveledRibbon,
    /// 9-point double-fluted wide flowing lock with delicate central silk valley & twin crests.
    FlutedWide,
    /// 4-point slender diamond needle wisp for airy bangs & stray flyaways.
    DelicateWisp,
    /// 9-point ultra-thin feathered silk ribbon with razor-tapered gossamer tip & dual micro-crests.
    FeatheredRibbon,
}

/// Controls how a hair lock's flat face orients along its spline.
#[derive(Debug, Clone, Copy)]
pub enum OutwardMode {
    /// Face outward away from a reference point (e.g. head center so bangs & sidelocks hug the skull).
    FromCenter(Vec3),
    /// Face toward a fixed world/bone direction (e.g. `-Z` for cascading back hair).
    FixedDir(Vec3),
}

/// Shading mood along a hair lock.
#[derive(Debug, Clone, Copy)]
pub struct LockShade {
    pub root_ao: f32,
    pub tip_lift: f32,
    pub inner_layer: bool,
}

impl LockShade {
    pub const OUTER: Self = Self { root_ao: 0.36, tip_lift: 0.32, inner_layer: false };
    pub const INNER: Self = Self { root_ao: 0.62, tip_lift: 0.10, inner_layer: true };
    pub const WISP: Self = Self { root_ao: 0.24, tip_lift: 0.44, inner_layer: false };
}

/// Pure linear sampler along a control track `vals` for parameter `t in [0, 1]`.
pub fn sample_track(vals: &[f32], t: f32) -> f32 {
    if vals.is_empty() {
        return 0.01;
    }
    if vals.len() == 1 {
        return vals[0];
    }
    let pos = t.clamp(0.0, 1.0) * (vals.len() - 1) as f32;
    let i0 = (pos.floor() as usize).min(vals.len() - 1);
    let i1 = (i0 + 1).min(vals.len() - 1);
    let frac = pos - i0 as f32;
    vals[i0] * (1.0 - frac) + vals[i1] * frac
}

fn profile_ring(profile: LockProfile) -> &'static [(f32, f32, f32)] {
    match profile {
        LockProfile::BeveledRibbon => &[
            (0.00, 1.00, 0.06),
            (0.60, 0.60, 0.02),
            (1.00, -0.06, -0.04),
            (0.45, -0.52, -0.11),
            (-0.45, -0.52, -0.11),
            (-1.00, -0.06, -0.04),
            (-0.60, 0.60, 0.02),
        ],
        LockProfile::FlutedWide => &[
            (0.00, 0.80, -0.03),
            (0.45, 1.04, 0.06),
            (0.84, 0.56, 0.01),
            (1.00, -0.08, -0.05),
            (0.42, -0.50, -0.12),
            (-0.42, -0.50, -0.12),
            (-1.00, -0.08, -0.05),
            (-0.84, 0.56, 0.01),
            (-0.45, 1.04, 0.06),
        ],
        LockProfile::DelicateWisp => &[
            (0.00, 0.95, 0.06),
            (1.00, 0.00, -0.04),
            (0.00, -0.62, -0.09),
            (-1.00, 0.00, -0.04),
        ],
        LockProfile::FeatheredRibbon => &[
            (0.00, 0.62, -0.02),
            (0.36, 0.96, 0.08),
            (0.76, 0.44, 0.02),
            (1.02, -0.02, -0.03),
            (0.42, -0.28, -0.09),
            (-0.42, -0.28, -0.09),
            (-1.02, -0.02, -0.03),
            (-0.76, 0.44, 0.02),
            (-0.36, 0.96, 0.08),
        ],
    }
}

/// Pure sculpted hair-lock generator sweeping a beveled crescent/fluted/wisp profile along a spline.
#[allow(clippy::too_many_arguments)]
pub fn make_hair_lock(
    points: &[Vec3],
    widths: &[f32],
    thicknesses: &[f32],
    outward: OutwardMode,
    subdivisions: usize,
    profile: LockProfile,
    twist_end_rad: f32,
    pal: HairPalette,
    shade: LockShade,
) -> ColoredMesh {
    let spine = catmull_rom_chain(points, subdivisions);
    let n = spine.len();
    if n < 2 {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let ring = profile_ring(profile);
    let sides = ring.len();

    let mut tangents = vec![Vec3::ZERO; n];
    tangents[0] = (spine[1] - spine[0]).normalized();
    tangents[n - 1] = (spine[n - 1] - spine[n - 2]).normalized();
    for i in 1..(n - 1) {
        tangents[i] = (spine[i + 1] - spine[i - 1]).normalized();
    }

    let mut verts = Vec::with_capacity(n * sides + 2);
    let mut colors = Vec::with_capacity(n * sides + 2);
    let mut prev_nrm = Vec3::new(0.0, 0.0, 1.0);
    let root_base_col = if shade.inner_layer { pal.inner } else { pal.root };
    let mid_base_col = if shade.inner_layer { mix_rgb(pal.inner, pal.base, 0.58) } else { pal.base };

    for i in 0..n {
        let u = i as f32 / (n - 1).max(1) as f32;
        let t = tangents[i];
        let raw_out = match outward {
            OutwardMode::FromCenter(c) => (spine[i] - c).normalized(),
            OutwardMode::FixedDir(d) => d.normalized(),
        };
        let proj = raw_out - t * raw_out.dot(t);
        let base_nrm = if proj.len() > 1e-4 {
            let candidate = proj.normalized();
            if i > 0 && candidate.dot(prev_nrm) < -0.5 { prev_nrm } else { candidate }
        } else {
            let alt = if t.y.abs() < 0.9 { Vec3::UP } else { Vec3::new(1.0, 0.0, 0.0) };
            (alt - t * alt.dot(t)).normalized()
        };
        prev_nrm = base_nrm;
        let base_right = t.cross(base_nrm).normalized();

        let (st, ct) = (twist_end_rad * u * u).sin_cos();
        let nrm = (base_nrm * ct + base_right * st).normalized();
        let right = (base_right * ct - base_nrm * st).normalized();

        // Silky root taper so locks emerge organically without root lumps + gossamer feathered tip taper
        let is_feather = matches!(profile, LockProfile::FeatheredRibbon | LockProfile::DelicateWisp);
        let root_taper = 0.54 + 0.46 * (u / 0.16).clamp(0.0, 1.0);
        let tip_start = if is_feather { 0.56 } else { 0.64 };
        let tip_env = if u > tip_start {
            let k = ((u - tip_start) / (1.0 - tip_start)).clamp(0.0, 1.0);
            let smooth = k * k * (3.0 - 2.0 * k);
            1.0 - (if is_feather { 0.95 } else { 0.91 }) * smooth
        } else {
            1.0
        };
        let w = (sample_track(widths, u) * root_taper * tip_env).max(0.0007);
        let th = (sample_track(thicknesses, u) * root_taper * tip_env * if is_feather { 0.78 } else { 1.0 }).max(0.0005);

        let root_w = (1.0 - (u / 0.28).clamp(0.0, 1.0)).powi(2) * shade.root_ao;
        let hi_band = (-((u - 0.38) / 0.26).powi(2)).exp() * if shade.inner_layer { 0.07 } else { 0.24 };
        let tip_w = ((u - 0.58) / 0.42).clamp(0.0, 1.0).powf(1.4) * shade.tip_lift;
        let mut long_col = mix_rgb(mid_base_col, root_base_col, root_w);
        long_col = mix_rgb(long_col, pal.mid_hi, hi_band);
        long_col = mix_rgb(long_col, pal.tip, tip_w);

        for &(rx_u, ny_u, d_sh) in ring {
            verts.push(spine[i] + right * (rx_u * w) + nrm * (ny_u * th));
            let c = if d_sh >= 0.0 {
                mix_rgb(long_col, pal.mid_hi, d_sh * 1.25)
            } else {
                mix_rgb(long_col, pal.inner, (-d_sh) * 1.55)
            };
            colors.push(c.clamp01());
        }
    }

    let mut faces = Vec::with_capacity((n - 1) * sides * 2 + sides * 2);
    let s = sides as u32;
    for i in 0..(n - 1) {
        let r0 = (i as u32) * s;
        let r1 = r0 + s;
        for j in 0..s {
            let jn = (j + 1) % s;
            faces.push([r0 + j, r0 + jn, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r1 + j]);
        }
    }

    let root_idx = verts.len() as u32;
    verts.push(spine[0] - tangents[0] * (sample_track(widths, 0.0) * 0.20));
    colors.push(root_base_col);
    for j in 0..s {
        faces.push([root_idx, (j + 1) % s, j]);
    }

    let tip_idx = verts.len() as u32;
    let tip_ext = (sample_track(widths, 1.0) * 1.25).clamp(0.008, 0.032);
    verts.push(spine[n - 1] + tangents[n - 1] * tip_ext);
    colors.push(mix_rgb(mid_base_col, pal.tip, (shade.tip_lift * 1.15).clamp(0.0, 0.62)));
    let last_r = ((n - 1) as u32) * s;
    for j in 0..s {
        faces.push([last_r + j, last_r + (j + 1) % s, tip_idx]);
    }

    (verts, colors, faces)
}

/// Pure skull-conformed sculpted cranium hair volume with velvety hairline, subtle crown lift,
/// refined parting valley, fine combed silk sheen, and tapered nape contour.
pub fn make_sculpted_hair_cap(ctx: &HairCtx, style: &str) -> ColoredMesh {
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, rz] = ctx.head_r;
    let pal = ctx.pal;

    let part_x: Option<f32> = match style {
        "flowing_long" | "twin_buns" => Some(0.02),
        "side_braid" => Some(0.26),
        "high_ponytail" | "noble_knot" | "dragon_crown" => Some(0.22),
        _ => None,
    };
    let crown_lift = match style {
        "flowing_long" | "twin_buns" => 0.020,
        "taoist_bun" | "noble_knot" => 0.015,
        "merchant_cap" => 0.009,
        _ => 0.018,
    } * ctx.head_scale;
    let gather_target: Option<Vec3> = match style {
        "high_ponytail" => Some(Vec3::new(0.0, ry * 0.94, -rz * 0.56)),
        "taoist_bun" => Some(Vec3::new(0.0, ry * 1.00, -rz * 0.14)),
        "noble_knot" => Some(Vec3::new(0.0, ry * 1.00, -rz * 0.28)),
        "warrior_knot" => Some(Vec3::new(0.0, ry * 0.98, -rz * 0.25)),
        _ => None,
    };

    let rings = 20usize;
    let sectors = 40usize;
    let mut verts = Vec::with_capacity(1 + rings * sectors);
    let mut colors = Vec::with_capacity(1 + rings * sectors);

    let top_local = deform_human_head_local(Vec3::new(0.0, ry, 0.0), ry, rz);
    let top_part_dip = part_x.map_or(0.0, |px| (-((px / 0.14).powi(2))).exp() * 0.004);
    verts.push(Vec3::new(
        cx + top_local.x,
        cy + top_local.y + 0.015 * ctx.head_scale + crown_lift - top_part_dip,
        cz + top_local.z - 0.004 * ctx.head_scale,
    ));
    colors.push(if part_x.is_some() {
        mix_rgb(pal.base, pal.root, 0.24)
    } else {
        mix_rgb(pal.base, pal.mid_hi, 0.18)
    });

    for i in 1..=rings {
        let is_tuck = i == rings;
        let effective_t = if is_tuck { 1.0 } else { (i as f32) / ((rings - 1) as f32) };

        for j in 0..sectors {
            let theta = TAU * (j as f32) / (sectors as f32);
            let (st, ct) = theta.sin_cos();

            let front_w = st.max(0.0);
            let back_w = (-st).max(0.0);
            let side_w = (1.0 - st.abs()).powf(1.2);
            let front_base = if style == "taoist_bun" { 0.345 } else { 0.370 };
            let widow_arch = if style == "taoist_bun" {
                (-((ct / 0.22).powi(2))).exp() * 0.020 * front_w
            } else {
                -(-((ct / 0.30).powi(2))).exp() * 0.015 * front_w
            };
            let phi_max = PI
                * (front_base * front_w + 0.790 * back_w + 0.560 * side_w + widow_arch)
                    .clamp(0.31, 0.81);

            let phi = effective_t * phi_max;
            let (sp, cp) = phi.sin_cos();
            let dir = Vec3::new(sp * ct, cp, sp * st);
            let skull = deform_human_head_local(Vec3::new(rx * dir.x, ry * dir.y, rz * dir.z), ry, rz);
            let out_n = Vec3::new(dir.x / rx, dir.y / ry, dir.z / rz).normalized();

            let edge_feather = (1.0 - effective_t.powf(4.0)).clamp(0.0, 1.0);
            let back_fullness = 1.0 + 0.28 * back_w * (1.0 - cp.abs() * 0.45);
            let side_fullness = 1.0 + 0.12 * side_w * cp.max(0.0);
            let base_thick = 0.015 * ctx.head_scale * back_fullness * side_fullness * edge_feather;

            let mut y_lift = crown_lift * (cp - 0.18).max(0.0).powf(1.35);

            let (part_disp, part_ao) = if let Some(px) = part_x {
                let top_mask =
                    ((cp - 0.34) / 0.66).clamp(0.0, 1.0) * ((st + 0.50) / 1.50).clamp(0.0, 1.0);
                let dx = dir.x - px;
                let valley = (-(dx / 0.085).powi(2)).exp();
                let pillow = (-(((dx.abs() - 0.24) / 0.22).powi(2))).exp();
                ((0.0065 * pillow - 0.0050 * valley) * top_mask * ctx.head_scale, valley * top_mask * 0.44)
            } else {
                (0.0, 0.0)
            };

            // Velvety fine combed silk fluting: fades cleanly on front forehead so hairline is never bumpy!
            let front_smooth = 1.0 - 0.72 * front_w * effective_t;
            let groove_env = sp * (1.0 - (1.0 - effective_t).powi(3)) * edge_feather * front_smooth;
            let groove_val = (theta * 16.0 + cp * 1.1).sin() * 0.65 + (theta * 31.0 - cp * 1.8 + 0.6).sin() * 0.35;
            let groove_disp = groove_val * 0.0017 * ctx.head_scale * groove_env;

            let gather_shift = if let Some(gt) = gather_target {
                let pull = (-((skull - gt).len() / (0.145 * ctx.head_scale)).powi(2)).exp();
                y_lift += pull * 0.005 * ctx.head_scale;
                (gt - skull) * (pull * 0.20)
            } else {
                Vec3::ZERO
            };

            let tuck_in = if is_tuck { -0.009 * ctx.head_scale } else { 0.0 };
            let mut pos = skull + out_n * (base_thick + part_disp + groove_disp + tuck_in) + gather_shift;
            pos.y += y_lift;
            verts.push(Vec3::new(cx + pos.x, cy + pos.y, cz + pos.z));

            let nape_ao = (back_w * effective_t.powf(1.8) * 0.48 + effective_t.powf(3.2) * 0.30).clamp(0.0, 0.68);
            let crown_sheen = ((cp - 0.25).max(0.0) * 0.28).clamp(0.0, 0.28);
            let mut c = mix_rgb(pal.base, pal.root, (nape_ao + part_ao).clamp(0.0, 0.76));
            c = mix_rgb(c, pal.mid_hi, crown_sheen);
            c = if groove_val > 0.0 {
                mix_rgb(c, pal.mid_hi, groove_val * 0.11 * groove_env)
            } else {
                mix_rgb(c, pal.inner, (-groove_val) * 0.16 * groove_env)
            };
            colors.push(c.clamp01());
        }
    }

    let mut faces = Vec::with_capacity(sectors + (rings - 1) * sectors * 2);
    let s = sectors as u32;
    for j in 0..s {
        faces.push([0, 1 + (j + 1) % s, 1 + j]);
    }
    for i in 0..(rings - 1) {
        let r0 = 1 + (i as u32) * s;
        let r1 = r0 + s;
        for j in 0..s {
            let jn = (j + 1) % s;
            faces.push([r0 + j, r0 + jn, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r1 + j]);
        }
    }

    (verts, colors, faces)
}
