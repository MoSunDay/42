//! Pure-functional seamless waterfall back cascades, sleek high ponytail plume,
//! and unified back/crown style dispatcher (`hair_tail` + `hair_tail_2`).

use std::collections::BTreeMap;

use crate::core::ir::{AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;

use super::back_updos::{
    add_tapered_nape_locks, build_noble_knot, build_side_braid, build_taoist_bun, build_twin_buns,
};
use super::ornaments::{make_cloth_hair_tie, make_coiled_bun};
use super::strand::{make_hair_lock, LockProfile, LockShade, OutwardMode};
use super::{finalize_hair_part, push_colored, ColoredMesh, HairCtx};

/// Convert a point authored in `hair_tail` local space into child bone `hair_tail_2` local space.
#[inline]
pub fn to_tail2(p: Vec3, hs: f32) -> Vec3 {
    p + Vec3::new(0.0, 0.18 * hs, 0.04 * hs)
}

/// Seamless continuous-drape layered back cascade: starts flush over the upper occiput (zero mid-head
/// horizontal shelf!) and flows smoothly across `hair_tail` + `hair_tail_2` into staggered feathered tips.
#[allow(clippy::too_many_arguments)]
pub fn add_layered_back_cascade(
    model: &mut AssetModel,
    ctx: &HairCtx,
    mat_hair: &MaterialSpec,
    upper_name: &str,
    lower_name: &str,
    width_scale: f32,
    length: f32,
    flare: f32,
    include_shoulder_curtains: bool,
) {
    let hs = ctx.head_scale;
    let mut upper: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());
    let mut lower: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());

    // 1. Deep inner nape-hugging volume curtain (eliminates neck gap & casts natural depth under outer locks)
    for &(sx, w) in &[(-0.048f32, 0.046f32), (0.0, 0.058), (0.048, 0.046)] {
        let len_m = length * (0.86 - sx.abs() * 1.2);
        let pts = [
            Vec3::new(sx * 0.68 * width_scale * hs, 0.015 * hs, -0.014 * hs),
            Vec3::new(sx * 0.90 * width_scale * hs, -0.14 * hs, -0.046 * hs),
            Vec3::new(sx * 1.04 * width_scale * hs, -len_m * 0.60 * hs, -0.030 * hs),
            Vec3::new(sx * 1.10 * width_scale * hs, -len_m * hs, -0.036 * hs),
        ];
        push_colored(
            &mut upper,
            make_hair_lock(
                &pts,
                &[w * 0.80 * hs, w * hs, w * 0.92 * hs, 0.012 * hs],
                &[0.014 * hs, 0.018 * hs, 0.015 * hs, 0.006 * hs],
                OutwardMode::FixedDir(Vec3::new(sx * 1.6, 0.0, -1.0)),
                5,
                LockProfile::BeveledRibbon,
                0.0,
                ctx.pal,
                LockShade::INNER,
            ),
        );
    }

    // 2. Five continuous sculpted fluted locks emerging smoothly from upper crown over occiput (ZERO shelf!)
    let main_specs: &[(f32, f32, f32, f32, f32)] = &[
        (-0.092, 0.78, 0.040, -0.22, -0.010),
        (-0.046, 0.91, 0.046, -0.10, 0.012),
        (0.000, 0.98, 0.050, 0.04, 0.022),
        (0.046, 0.91, 0.046, 0.10, 0.012),
        (0.092, 0.78, 0.040, 0.22, -0.010),
    ];
    for &(sx, len_f, w, twist, y_root) in main_specs {
        let x0 = sx * 0.56 * width_scale * hs;
        let x1 = sx * 0.95 * width_scale * hs;
        let x2 = (sx * 1.10 * width_scale + sx.signum() * flare * 0.42) * hs;
        let x3 = (sx * 1.18 * width_scale + sx.signum() * flare * 0.82) * hs;
        let y_end = -length * len_f * 0.84 * hs;
        // Continuous velvety drape curving seamlessly along the rounded occiput & upper back
        let z_root = (-0.022 + sx.abs() * 0.22) * hs;
        let z_occ = (-0.070 + sx.abs() * 0.28) * hs;
        let z_mid = (-0.060 + sx.abs() * 0.24) * hs;
        let z_tip = (-0.056 + sx.abs() * 0.18) * hs;
        let pts = [
            Vec3::new(x0, y_root * hs, z_root),
            Vec3::new(x1, -0.12 * hs, z_occ),
            Vec3::new(x2, y_end * 0.58, z_mid),
            Vec3::new(x3, y_end, z_tip),
        ];
        push_colored(
            &mut upper,
            make_hair_lock(
                &pts,
                &[w * 0.72 * hs, w * 1.04 * hs, w * 0.90 * hs, 0.009 * hs],
                &[0.011 * hs, 0.014 * hs, 0.012 * hs, 0.005 * hs],
                OutwardMode::FixedDir(Vec3::new(sx * 2.3, 0.08, -1.0)),
                5,
                LockProfile::FlutedWide,
                twist,
                ctx.pal,
                LockShade::OUTER,
            ),
        );
    }

    // 3. Shoulder-hugging lateral silk curtains bridging front drapes cleanly into back cascade
    if include_shoulder_curtains {
        for &s in &[-1.0f32, 1.0f32] {
            let pts = [
                Vec3::new(s * 0.086 * width_scale * hs, -0.04 * hs, 0.012 * hs),
                Vec3::new(s * 0.126 * width_scale * hs, -0.22 * hs, -0.008 * hs),
                Vec3::new(s * 0.132 * width_scale * hs, -length * 0.68 * hs, -0.008 * hs),
                Vec3::new(s * 0.114 * width_scale * hs, -length * 0.92 * hs, 0.010 * hs),
            ];
            push_colored(
                &mut upper,
                make_hair_lock(
                    &pts,
                    &[0.030 * hs, 0.036 * hs, 0.028 * hs, 0.007 * hs],
                    &[0.011 * hs, 0.013 * hs, 0.010 * hs, 0.004 * hs],
                    OutwardMode::FixedDir(Vec3::new(s * 0.85, 0.0, -0.52)),
                    5,
                    LockProfile::FlutedWide,
                    -s * 0.22,
                    ctx.pal,
                    LockShade::OUTER,
                ),
            );
        }
    }

    // 4. Lower feathered S-wave tips bound to `hair_tail_2`, aligned cleanly on the exact same drape curve!
    let tip_specs: &[(f32, f32, f32, f32, bool)] = &[
        (-0.084, 0.86, 0.030, -0.28, false),
        (-0.042, 0.97, 0.035, -0.14, false),
        (0.002, 1.04, 0.038, 0.08, false),
        (0.044, 0.95, 0.035, 0.16, false),
        (0.086, 0.84, 0.030, 0.28, false),
        (-0.108, 0.74, 0.014, -0.36, true),
        (0.108, 0.74, 0.014, 0.36, true),
    ];
    for &(sx, len_f, w, twist, is_wisp) in tip_specs {
        let p0 = Vec3::new(sx * 0.88 * width_scale * hs, -0.18 * hs, (-0.062 + sx.abs() * 0.24) * hs);
        let p1 = Vec3::new((sx * 1.08 * width_scale + sx.signum() * flare * 0.35) * hs, -length * len_f * 0.56 * hs, (-0.056 + sx.abs() * 0.20) * hs);
        let p2 = Vec3::new((sx * 1.18 * width_scale + sx.signum() * flare * 0.72) * hs, -length * len_f * 0.82 * hs, (-0.062 + sx.abs() * 0.16) * hs);
        let p3 = Vec3::new((sx * 1.24 * width_scale + sx.signum() * flare * 1.05) * hs, -length * len_f * hs, (-0.052 + sx.abs() * 0.14) * hs);
        let pts = [to_tail2(p0, hs), to_tail2(p1, hs), to_tail2(p2, hs), to_tail2(p3, hs)];
        push_colored(
            &mut lower,
            make_hair_lock(
                &pts,
                &[w * 0.80 * hs, w * 0.98 * hs, w * 0.70 * hs, 0.004 * hs],
                &[0.010 * hs, 0.011 * hs, 0.008 * hs, 0.003 * hs],
                OutwardMode::FixedDir(Vec3::new(sx * 2.2, 0.05, -1.0)),
                4,
                if is_wisp { LockProfile::DelicateWisp } else { LockProfile::BeveledRibbon },
                twist,
                ctx.pal,
                if is_wisp { LockShade::WISP } else { LockShade::OUTER },
            ),
        );
    }

    model.add_part(finalize_hair_part(upper_name, "hair_tail", upper, mat_hair.clone()));
    model.add_part(finalize_hair_part(lower_name, "hair_tail_2", lower, mat_hair.clone()));
}

/// Sleek, high-sweeping tiered 12-lock heroic high ponytail (`high_ponytail`).
fn build_high_ponytail(
    model: &mut AssetModel,
    ctx: &HairCtx,
    mat_hair: &MaterialSpec,
    mat_cord: &MaterialSpec,
    with_plain_ties: bool,
) {
    let [cx, cy, cz] = ctx.head_c;
    let [_, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;

    add_tapered_nape_locks(model, ctx, mat_hair);

    if with_plain_ties {
        let tie = make_cloth_hair_tie(
            [cx, cy + ry * 0.94, cz - rz * 0.56],
            0.040 * hs,
            0.008 * hs,
            [34.0, 0.0, 0.0],
            Vec3::new(0.0, -0.82, -0.56),
            0.130 * hs,
            ctx.pal,
        );
        model.add_part(finalize_hair_part("plain_hair_tie", "head", tie, mat_cord.clone()));
    }

    let mut upper: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());
    let mut lower: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());

    // Sleek cinched neck rising cleanly out of the tie and cascading in a silky waterfall arch
    let core_pts = [
        Vec3::new(0.0, 0.005 * hs, 0.016 * hs),
        Vec3::new(0.0, 0.105 * hs, -0.052 * hs),
        Vec3::new(0.0, -0.025 * hs, -0.140 * hs),
        Vec3::new(0.0, -0.255 * hs, -0.160 * hs),
    ];
    push_colored(
        &mut upper,
        make_hair_lock(
            &core_pts,
            &[0.030 * hs, 0.048 * hs, 0.044 * hs, 0.013 * hs],
            &[0.024 * hs, 0.034 * hs, 0.028 * hs, 0.009 * hs],
            OutwardMode::FixedDir(Vec3::new(0.0, 0.35, -0.94)),
            5,
            LockProfile::BeveledRibbon,
            0.0,
            ctx.pal,
            LockShade::INNER,
        ),
    );

    let upper_strands: &[(f32, f32, f32, f32, f32)] = &[
        (0.00, 0.132, -0.168, 0.038, 0.06),
        (-0.044, 0.108, -0.150, 0.032, -0.20),
        (0.044, 0.108, -0.150, 0.032, 0.20),
        (-0.074, 0.068, -0.126, 0.025, -0.32),
        (0.074, 0.068, -0.126, 0.025, 0.32),
    ];
    for &(sx, peak_y, peak_z, w, twist) in upper_strands {
        let pts = [
            Vec3::new(sx * 0.18 * hs, 0.010 * hs, 0.014 * hs),
            Vec3::new(sx * 0.68 * hs, peak_y * hs, (peak_z * 0.44) * hs),
            Vec3::new(sx * 1.10 * hs, (peak_y - 0.14) * hs, peak_z * hs),
            Vec3::new(sx * 1.22 * hs, -0.29 * hs, (peak_z - 0.012) * hs),
        ];
        push_colored(
            &mut upper,
            make_hair_lock(
                &pts,
                &[w * 0.56 * hs, w * 1.00 * hs, w * 0.84 * hs, 0.008 * hs],
                &[0.012 * hs, 0.015 * hs, 0.012 * hs, 0.004 * hs],
                OutwardMode::FixedDir(Vec3::new(sx * 3.4, 0.32, -0.92)),
                5,
                LockProfile::FlutedWide,
                twist,
                ctx.pal,
                LockShade::OUTER,
            ),
        );
    }

    let tip_specs: &[(f32, f32, f32, f32, bool)] = &[
        (0.00, -0.45, 0.034, 0.12, false),
        (-0.044, -0.40, 0.028, -0.22, false),
        (0.044, -0.40, 0.028, 0.22, false),
        (-0.078, -0.34, 0.022, -0.34, false),
        (0.078, -0.34, 0.022, 0.34, false),
        (-0.064, -0.43, 0.011, -0.44, true),
        (0.064, -0.43, 0.011, 0.44, true),
    ];
    for &(sx, end_y, w, twist, is_wisp) in tip_specs {
        let p0 = Vec3::new(sx * 0.86 * hs, -0.10 * hs, -0.132 * hs);
        let p1 = Vec3::new(sx * 1.08 * hs, -0.24 * hs, (-0.166 - if is_wisp { 0.014 } else { 0.0 }) * hs);
        let p2 = Vec3::new(sx * 1.16 * hs, end_y * hs, (-0.144 + sx.abs() * 0.18) * hs);
        let pts = [to_tail2(p0, hs), to_tail2(p1, hs), to_tail2(p2, hs)];
        push_colored(
            &mut lower,
            make_hair_lock(
                &pts,
                &[w * 0.82 * hs, w * hs, 0.004 * hs],
                &[0.010 * hs, 0.011 * hs, 0.003 * hs],
                OutwardMode::FixedDir(Vec3::new(sx * 3.0, 0.12, -1.0)),
                4,
                if is_wisp { LockProfile::DelicateWisp } else { LockProfile::BeveledRibbon },
                twist,
                ctx.pal,
                if is_wisp { LockShade::WISP } else { LockShade::OUTER },
            ),
        );
    }

    model.add_part(finalize_hair_part("ponytail_main", "hair_tail", upper, mat_hair.clone()));
    model.add_part(finalize_hair_part("ponytail_tips", "hair_tail_2", lower, mat_hair.clone()));
}

/// Build back hair, crown bun/ponytail/braid, dragon horns & plain cloth ties for any style.
#[allow(clippy::too_many_arguments)]
pub fn build_back_and_crown_style(
    model: &mut AssetModel,
    ctx: &HairCtx,
    style: &str,
    _palette: &BTreeMap<String, String>,
    mat_hair: &MaterialSpec,
    mat_cord: &MaterialSpec,
    with_plain_ties: bool,
) {
    let [cx, cy, cz] = ctx.head_c;
    let [_, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;

    match style {
        "high_ponytail" => build_high_ponytail(model, ctx, mat_hair, mat_cord, with_plain_ties),
        "twin_buns" => build_twin_buns(model, ctx, mat_hair, mat_cord, with_plain_ties),
        "taoist_bun" => build_taoist_bun(model, ctx, mat_hair, mat_cord, with_plain_ties),
        "side_braid" => build_side_braid(model, ctx, mat_hair, mat_cord, with_plain_ties),
        "noble_knot" => build_noble_knot(model, ctx, mat_hair, mat_cord, with_plain_ties),
        "flowing_long" => {
            if with_plain_ties {
                let tie = make_cloth_hair_tie(
                    [cx, cy + ry * 0.36, cz - rz * 0.99],
                    0.036 * hs,
                    0.0060 * hs,
                    [82.0, 0.0, 0.0],
                    Vec3::new(0.0, -0.98, -0.16),
                    0.135 * hs,
                    ctx.pal,
                );
                model.add_part(finalize_hair_part("plain_hair_tie", "head", tie, mat_cord.clone()));
            }
            add_layered_back_cascade(
                model,
                ctx,
                mat_hair,
                "hair_flowing_long_main",
                "hair_flowing_long_tips",
                1.08,
                0.66,
                0.040,
                true,
            );
        }
        "dragon_crown" => {
            if with_plain_ties {
                let tie = make_cloth_hair_tie(
                    [cx, cy + ry * 0.42, cz - rz * 0.96],
                    0.034 * hs,
                    0.0060 * hs,
                    [78.0, 0.0, 0.0],
                    Vec3::new(0.0, -0.96, -0.22),
                    0.125 * hs,
                    ctx.pal,
                );
                model.add_part(finalize_hair_part("plain_hair_tie", "head", tie, mat_cord.clone()));
            }
            add_layered_back_cascade(
                model,
                ctx,
                mat_hair,
                "hair_back_dragon",
                "hair_back_dragon_tips",
                1.04,
                0.55,
                0.052,
                false,
            );
        }
        "merchant_cap" => {}
        _ => {
            add_tapered_nape_locks(model, ctx, mat_hair);
            let bun = make_coiled_bun(
                0.054 * hs,
                0.056 * hs,
                0.054 * hs,
                [cx, cy + ry * 1.03, cz - rz * 0.24],
                [12.0, 0.0, 0.0],
                3.6,
                ctx.pal,
            );
            model.add_part(finalize_hair_part("warrior_knot", "head", bun, mat_hair.clone()));
            if with_plain_ties {
                let tie = make_cloth_hair_tie(
                    [cx, cy + ry * 0.96, cz - rz * 0.24],
                    0.046 * hs,
                    0.007 * hs,
                    [12.0, 0.0, 0.0],
                    Vec3::new(0.0, -0.84, -0.54),
                    0.090 * hs,
                    ctx.pal,
                );
                model.add_part(finalize_hair_part("plain_hair_tie", "head", tie, mat_cord.clone()));
            }
        }
    }
}
