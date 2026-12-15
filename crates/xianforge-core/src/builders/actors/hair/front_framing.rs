//! Pure-functional sculpted forehead bangs, sleek temple transitions, Daoist swept hairlines,
//! and Guofeng princess/fairy framing locks conformed to the deformed human head surface.

use crate::core::ir::{AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::primitives::deform_human_head_local;

use super::front_heroic::add_heroic_asymmetric_front;
use super::strand::{make_hair_lock, LockProfile, LockShade, OutwardMode};
use super::{finalize_hair_part, push_colored, ColoredMesh, HairCtx};

/// Evaluate a point hovering at exact outward clearance `lift` above the deformed skull surface.
#[inline]
pub fn head_pt(ctx: &HairCtx, nx: f32, ny: f32, nz: f32, lift: f32) -> Vec3 {
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, rz] = ctx.head_r;
    let d = Vec3::new(nx, ny, nz).normalized();
    let surf = deform_human_head_local(Vec3::new(rx * d.x, ry * d.y, rz * d.z), ry, rz);
    let out_n = Vec3::new(d.x / rx, d.y / ry, d.z / rz).normalized();
    Vec3::new(cx, cy, cz) + surf + out_n * (lift * ctx.head_scale)
}

#[inline]
pub fn head_center(ctx: &HairCtx) -> Vec3 {
    Vec3::new(ctx.head_c[0], ctx.head_c[1], ctx.head_c[2])
}

/// Flush temple & behind-ear hair transition locks (zero bald ear gap, zero temple lump!).
fn add_temple_and_ear_transitions(out: &mut ColoredMesh, ctx: &HairCtx, style: &str) {
    let hc = head_center(ctx);
    let hs = ctx.head_scale;
    for &s in &[-1.0f32, 1.0f32] {
        // Sleek behind-ear tuck nested flush along the lower cranium toward the nape
        let behind_pts = [
            head_pt(ctx, s * 0.74, 0.50, 0.04, 0.012),
            head_pt(ctx, s * 0.96, 0.14, -0.24, 0.015),
            head_pt(ctx, s * 0.88, -0.28, -0.44, 0.014),
            head_pt(ctx, s * 0.58, -0.66, -0.58, 0.010),
        ];
        push_colored(
            out,
            make_hair_lock(
                &behind_pts,
                &[0.026 * hs, 0.030 * hs, 0.024 * hs, 0.009 * hs],
                &[0.009 * hs, 0.010 * hs, 0.009 * hs, 0.005 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::BeveledRibbon,
                -s * 0.10,
                ctx.pal,
                LockShade::INNER,
            ),
        );

        // Delicate tapered sideburn wisp hugging right in front of the ear
        let sideburn_pts = [
            head_pt(ctx, s * 0.82, 0.36, 0.38, 0.012),
            head_pt(ctx, s * 0.96, 0.06, 0.22, 0.012),
            head_pt(ctx, s * 0.94, -0.20, 0.14, 0.009),
        ];
        push_colored(
            out,
            make_hair_lock(
                &sideburn_pts,
                &[0.018 * hs, 0.014 * hs, 0.005 * hs],
                &[0.007 * hs, 0.006 * hs, 0.003 * hs],
                OutwardMode::FromCenter(hc),
                3,
                LockProfile::DelicateWisp,
                s * 0.12,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        // Flush swept-up temple stream for tied-up styles (blended smoothly into crown cap!)
        if matches!(style, "high_ponytail" | "taoist_bun" | "noble_knot" | "warrior_knot") {
            let [cx, cy, cz] = ctx.head_c;
            let [_, ry, rz] = ctx.head_r;
            let target = match style {
                "high_ponytail" => Vec3::new(cx + s * 0.018, cy + ry * 0.94, cz - rz * 0.56),
                "taoist_bun" => Vec3::new(cx + s * 0.016, cy + ry * 1.01, cz - rz * 0.14),
                _ => Vec3::new(cx + s * 0.018, cy + ry * 1.00, cz - rz * 0.28),
            };
            let gather_pts = [
                head_pt(ctx, s * 0.86, 0.22, 0.26, 0.012),
                head_pt(ctx, s * 0.68, 0.62, -0.14, 0.016),
                target,
            ];
            push_colored(
                out,
                make_hair_lock(
                    &gather_pts,
                    &[0.022 * hs, 0.026 * hs, 0.016 * hs],
                    &[0.008 * hs, 0.010 * hs, 0.007 * hs],
                    OutwardMode::FromCenter(hc),
                    4,
                    LockProfile::BeveledRibbon,
                    0.0,
                    ctx.pal,
                    LockShade::OUTER,
                ),
            );
        }
    }
}

/// Sleek combed-back Xianxia immortal hairline + graceful slender dragon-whisker temple locks (`taoist_bun`).
fn add_daoist_front(bangs: &mut ColoredMesh, sides: &mut ColoredMesh, ctx: &HairCtx) {
    let hc = head_center(ctx);
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;
    let knot = Vec3::new(cx, cy + ry * 1.02, cz - rz * 0.14);

    // Smooth, low-profile swept-back temple waves framing the clean immortal forehead (zero garlic ribs!)
    for &s in &[-1.0f32, 1.0f32] {
        let wave_pts = [
            head_pt(ctx, s * 0.34, 0.58, 0.74, 0.010),
            head_pt(ctx, s * 0.42, 0.80, 0.42, 0.018),
            Vec3::new(knot.x + s * 0.020 * hs, knot.y, knot.z + 0.010 * hs),
        ];
        push_colored(
            bangs,
            make_hair_lock(
                &wave_pts,
                &[0.026 * hs, 0.034 * hs, 0.018 * hs],
                &[0.007 * hs, 0.011 * hs, 0.009 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::FlutedWide,
                -s * 0.10,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        // Cheek-hugging slender Guofeng immortal dragon-whisker lock ("仙侠龙须") curving gracefully inward
        let whisker_pts = [
            head_pt(ctx, s * 0.68, 0.48, 0.54, 0.012),
            Vec3::new(cx + s * rx * 0.94, cy + ry * 0.08, cz + rz * 0.48),
            Vec3::new(cx + s * rx * 0.90, cy - ry * 0.62, cz + rz * 0.46),
            Vec3::new(cx + s * rx * 0.66, cy - ry * 1.24, cz + rz * 0.42),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &whisker_pts,
                &[0.018 * hs, 0.017 * hs, 0.012 * hs, 0.004 * hs],
                &[0.008 * hs, 0.008 * hs, 0.006 * hs, 0.003 * hs],
                OutwardMode::FromCenter(hc),
                5,
                LockProfile::BeveledRibbon,
                -s * 0.24,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }
}

/// Lush, graceful Guofeng curved princess bangs + soft side-swept airy wisps (`flowing_long` & `twin_buns`).
fn add_guofeng_fairy_front(bangs: &mut ColoredMesh, sides: &mut ColoredMesh, ctx: &HairCtx, style: &str) {
    let hc = head_center(ctx);
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;
    let is_long = style == "flowing_long";

    for &s in &[-1.0f32, 1.0f32] {
        // Primary sculpted curtain bang sweeping smoothly from crown parting down past outer brow to temple
        let outer_pts = [
            head_pt(ctx, 0.02 + s * 0.04, 0.88, 0.44, 0.018),
            head_pt(ctx, s * 0.40, 0.62, 0.68, 0.024),
            head_pt(ctx, s * 0.74, 0.30, 0.60, 0.021),
            head_pt(ctx, s * 0.92, -0.08, 0.38, 0.016),
        ];
        push_colored(
            bangs,
            make_hair_lock(
                &outer_pts,
                &[0.028 * hs, 0.044 * hs, 0.036 * hs, 0.014 * hs],
                &[0.010 * hs, 0.015 * hs, 0.012 * hs, 0.006 * hs],
                OutwardMode::FromCenter(hc),
                5,
                LockProfile::FlutedWide,
                -s * 0.14,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        // Graceful sweeping inner-brow bang curving gently sideways (lush crescent, NOT a stiff vertical spike!)
        let mid_pts = [
            head_pt(ctx, 0.02 + s * 0.05, 0.84, 0.50, 0.019),
            head_pt(ctx, s * 0.24, 0.55, 0.80, 0.024),
            head_pt(ctx, s * 0.48, 0.34, 0.82, 0.020),
            head_pt(ctx, s * 0.64, 0.24, 0.74, 0.016),
        ];
        push_colored(
            bangs,
            make_hair_lock(
                &mid_pts,
                &[0.022 * hs, 0.030 * hs, 0.022 * hs, 0.007 * hs],
                &[0.009 * hs, 0.012 * hs, 0.009 * hs, 0.004 * hs],
                OutwardMode::FromCenter(hc),
                5,
                LockProfile::BeveledRibbon,
                s * 0.14,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        // Soft curved airy forehead strand framing inner brow gently
        let wisp_pts = [
            head_pt(ctx, 0.02 + s * 0.04, 0.80, 0.58, 0.018),
            head_pt(ctx, s * 0.13, 0.53, 0.84, 0.022),
            head_pt(ctx, s * 0.26, 0.36, 0.89, 0.018),
        ];
        push_colored(
            bangs,
            make_hair_lock(
                &wisp_pts,
                &[0.016 * hs, 0.018 * hs, 0.005 * hs],
                &[0.007 * hs, 0.008 * hs, 0.003 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::BeveledRibbon,
                -s * 0.16,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }

    // One silky off-center curving forehead wisp softening the center parting
    let center_wisp = [
        head_pt(ctx, 0.02, 0.80, 0.58, 0.019),
        head_pt(ctx, -0.02, 0.55, 0.84, 0.022),
        head_pt(ctx, -0.10, 0.37, 0.91, 0.018),
    ];
    push_colored(
        bangs,
        make_hair_lock(
            &center_wisp,
            &[0.014 * hs, 0.015 * hs, 0.004 * hs],
            &[0.006 * hs, 0.007 * hs, 0.003 * hs],
            OutwardMode::FromCenter(hc),
            4,
            LockProfile::DelicateWisp,
            0.16,
            ctx.pal,
            LockShade::WISP,
        ),
    );

    // Layered cheek-hugging hime locks + sleek collarbone front silk drapes
    for &s in &[-1.0f32, 1.0f32] {
        let cheek_pts = [
            head_pt(ctx, s * 0.78, 0.34, 0.46, 0.015),
            Vec3::new(cx + s * rx * 0.96, cy - ry * 0.18, cz + rz * 0.44),
            Vec3::new(cx + s * rx * 0.88, cy - ry * 0.72, cz + rz * 0.48),
            Vec3::new(cx + s * rx * 0.64, cy - ry * 1.15, cz + rz * 0.52),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &cheek_pts,
                &[0.023 * hs, 0.024 * hs, 0.017 * hs, 0.005 * hs],
                &[0.010 * hs, 0.011 * hs, 0.008 * hs, 0.004 * hs],
                OutwardMode::FromCenter(hc),
                5,
                LockProfile::BeveledRibbon,
                -s * 0.24,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        let drape_len = if is_long { 2.02 } else { 1.46 };
        let front_z = if is_long { rz * 0.56 } else { rz * 0.40 };
        let drape_pts = [
            head_pt(ctx, s * 0.86, 0.24, 0.24, 0.015),
            Vec3::new(cx + s * rx * 1.02, cy - ry * 0.34, cz + rz * 0.24),
            Vec3::new(cx + s * rx * 0.94, cy - ry * (drape_len * 0.62), cz + front_z * 0.86),
            Vec3::new(cx + s * rx * 0.76, cy - ry * drape_len, cz + front_z),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &drape_pts,
                &[0.025 * hs, 0.028 * hs, 0.021 * hs, 0.006 * hs],
                &[0.011 * hs, 0.012 * hs, 0.009 * hs, 0.004 * hs],
                OutwardMode::FromCenter(hc),
                5,
                LockProfile::FlutedWide,
                -s * 0.20,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        let fly_pts = [
            head_pt(ctx, s * 0.82, 0.22, 0.38, 0.017),
            Vec3::new(cx + s * rx * 1.02, cy - ry * 0.36, cz + rz * 0.34),
            Vec3::new(cx + s * rx * 0.96, cy - ry * 0.94, cz + rz * 0.30),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &fly_pts,
                &[0.010 * hs, 0.009 * hs, 0.003 * hs],
                &[0.005 * hs, 0.0045 * hs, 0.0025 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::DelicateWisp,
                s * 0.30,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }
}

/// Airy multi-layer criss-crossing feathered forehead wisps & cheek flyaway strands
/// (eliminates heavy helmet silhouette across all Guofeng hairstyles).
fn add_airy_crisscross_feathered_bangs(
    bangs: &mut ColoredMesh,
    sides: &mut ColoredMesh,
    ctx: &HairCtx,
    style: &str,
) {
    let hc = head_center(ctx);
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;
    let is_daoist = style == "taoist_bun";

    // Criss-crossing lightweight forehead feathered ribbons hovering cleanly above eyebrows
    let cross_specs: &[(f32, f32, f32, f32)] = if is_daoist {
        &[(-0.28, -0.44, 0.34, 0.16), (0.28, 0.44, 0.34, -0.16)]
    } else {
        &[
            (-0.18, 0.08, 0.25, 0.22),
            (0.16, -0.10, 0.24, -0.22),
            (-0.36, -0.14, 0.22, 0.18),
            (0.36, 0.14, 0.22, -0.18),
        ]
    };
    for &(sx, ex, drop_y, twist) in cross_specs {
        let mid_x = (sx + ex) * 0.52;
        let pts = [
            head_pt(ctx, sx * 0.72, 0.78, 0.44, 0.015),
            head_pt(ctx, mid_x, 0.50, 0.80, 0.017),
            head_pt(ctx, ex, drop_y, 0.91, 0.013),
        ];
        push_colored(
            bangs,
            make_hair_lock(
                &pts,
                &[0.013 * hs, 0.011 * hs, 0.0028 * hs],
                &[0.0055 * hs, 0.0045 * hs, 0.0018 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::FeatheredRibbon,
                twist,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }

    // Gossamer jawline & collarbone wind-kissed side tendrils
    for &s in &[-1.0f32, 1.0f32] {
        let len_k = if ctx.is_female { 1.38 } else { 0.96 };
        let pts = [
            head_pt(ctx, s * 0.76, 0.28, 0.50, 0.017),
            Vec3::new(cx + s * rx * 1.01, cy - ry * 0.26, cz + rz * 0.48),
            Vec3::new(cx + s * rx * 0.90, cy - ry * (0.68 * len_k), cz + rz * 0.44),
            Vec3::new(cx + s * rx * 0.74, cy - ry * len_k, cz + rz * 0.50),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &pts,
                &[0.014 * hs, 0.012 * hs, 0.007 * hs, 0.0022 * hs],
                &[0.005 * hs, 0.0045 * hs, 0.003 * hs, 0.0014 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::FeatheredRibbon,
                -s * 0.28,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }
}

/// Build all front bangs, crown wisps, temple transitions & cheek/collarbone framing locks.
pub fn build_front_and_side_locks(
    model: &mut AssetModel,
    ctx: &HairCtx,
    style: &str,
    mat_hair: &MaterialSpec,
) {
    let mut bangs: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());
    let mut sides: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());

    add_temple_and_ear_transitions(&mut sides, ctx, style);

    match style {
        "taoist_bun" => add_daoist_front(&mut bangs, &mut sides, ctx),
        "flowing_long" | "twin_buns" => add_guofeng_fairy_front(&mut bangs, &mut sides, ctx, style),
        _ => add_heroic_asymmetric_front(&mut bangs, &mut sides, ctx, style),
    }

    add_airy_crisscross_feathered_bangs(&mut bangs, &mut sides, ctx, style);

    if !bangs.0.is_empty() {
        model.add_part(finalize_hair_part("hair_bangs", "head", bangs, mat_hair.clone()));
    }
    if !sides.0.is_empty() {
        model.add_part(finalize_hair_part("hair_sidelocks", "head", sides, mat_hair.clone()));
    }
}
