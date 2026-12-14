//! Pure-functional sleek heroic 3:7 parted bangs, curved airy wisps, dragon crown tufts,
//! and flush layered cheek locks.

use crate::core::math3d::Vec3;

use super::front_framing::{head_center, head_pt};
use super::strand::{make_hair_lock, LockProfile, LockShade, OutwardMode};
use super::{push_colored, ColoredMesh, HairCtx};

/// Sleek heroic 3:7 parted bangs, side-curved airy wisps & sculpted cheek locks
/// (`high_ponytail`, `noble_knot`, `side_braid`, `dragon_crown`, `warrior_knot`).
pub fn add_heroic_asymmetric_front(
    bangs: &mut ColoredMesh,
    sides: &mut ColoredMesh,
    ctx: &HairCtx,
    style: &str,
) {
    let hc = head_center(ctx);
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;
    let is_braid = style == "side_braid";
    let is_dragon = style == "dragon_crown";
    let is_noble = style == "noble_knot";

    let part_pt = head_pt(ctx, 0.24, 0.84, 0.46, 0.019);

    // 1. Primary lush sweeping fluted diagonal bang across upper forehead
    let main_sweep = [
        part_pt,
        head_pt(ctx, -0.08, 0.64, 0.74, 0.025),
        head_pt(ctx, -0.48, 0.44, 0.74, 0.023),
        head_pt(ctx, -0.84, 0.12, 0.52, 0.017),
    ];
    push_colored(
        bangs,
        make_hair_lock(
            &main_sweep,
            &[0.030 * hs, 0.048 * hs, 0.038 * hs, 0.014 * hs],
            &[0.011 * hs, 0.016 * hs, 0.013 * hs, 0.006 * hs],
            OutwardMode::FromCenter(hc),
            5,
            LockProfile::FlutedWide,
            0.16,
            ctx.pal,
            LockShade::OUTER,
        ),
    );

    // 2. Opposing sculpted temple arch sweeping gracefully toward +X
    let opp_sweep = [
        part_pt,
        head_pt(ctx, 0.54, 0.62, 0.60, 0.024),
        head_pt(ctx, 0.82, 0.28, 0.50, 0.020),
        head_pt(ctx, 0.92, -0.04, 0.36, 0.016),
    ];
    push_colored(
        bangs,
        make_hair_lock(
            &opp_sweep,
            &[0.026 * hs, 0.038 * hs, 0.032 * hs, 0.012 * hs],
            &[0.010 * hs, 0.014 * hs, 0.011 * hs, 0.005 * hs],
            OutwardMode::FromCenter(hc),
            5,
            LockProfile::BeveledRibbon,
            -0.14,
            ctx.pal,
            LockShade::OUTER,
        ),
    );

    // 3. Smooth side-curved feathered forehead layers (lush diagonal arcs, NOT vertical spikes!)
    type BangLayer = ([f32; 3], [f32; 3], [f32; 3], f32, bool);
    let layers: &[BangLayer] = &[
        ([0.20, 0.80, 0.54], [-0.14, 0.55, 0.82], [-0.42, 0.36, 0.84], 0.024, false),
        ([0.16, 0.78, 0.58], [-0.02, 0.52, 0.85], [-0.18, 0.36, 0.91], 0.016, true),
        ([0.28, 0.78, 0.54], [0.42, 0.52, 0.76], [0.62, 0.32, 0.74], 0.020, false),
        ([-0.12, 0.70, 0.70], [-0.48, 0.42, 0.78], [-0.70, 0.20, 0.68], 0.017, true),
    ];
    for (idx, &(p0, p1, p2, w, is_wisp)) in layers.iter().enumerate() {
        let lift_tip = if is_dragon { 0.022 } else { 0.018 };
        let pts = [
            head_pt(ctx, p0[0], p0[1], p0[2], 0.019),
            head_pt(ctx, p1[0], p1[1], p1[2], 0.023),
            head_pt(ctx, p2[0], p2[1], p2[2], lift_tip),
        ];
        push_colored(
            bangs,
            make_hair_lock(
                &pts,
                &[w * 0.85 * hs, w * hs, 0.0045 * hs],
                &[0.007 * hs, 0.008 * hs, 0.003 * hs],
                OutwardMode::FromCenter(hc),
                4,
                if is_wisp { LockProfile::DelicateWisp } else { LockProfile::BeveledRibbon },
                if idx % 2 == 0 { 0.16 } else { -0.16 },
                ctx.pal,
                if is_wisp { LockShade::WISP } else { LockShade::OUTER },
            ),
        );
    }

    // 4. Sleek regal crown framing tufts for the prince silhouette
    if is_dragon {
        for &s in &[-1.0f32, 1.0f32] {
            let tuft = [
                head_pt(ctx, s * 0.28, 0.78, 0.44, 0.016),
                head_pt(ctx, s * 0.58, 0.72, 0.24, 0.019),
                head_pt(ctx, s * 0.80, 0.52, 0.16, 0.017),
            ];
            push_colored(
                bangs,
                make_hair_lock(
                    &tuft,
                    &[0.020 * hs, 0.022 * hs, 0.006 * hs],
                    &[0.009 * hs, 0.009 * hs, 0.004 * hs],
                    OutwardMode::FromCenter(hc),
                    4,
                    LockProfile::BeveledRibbon,
                    s * 0.26,
                    ctx.pal,
                    LockShade::WISP,
                ),
            );
        }
    }

    // 5. Sleek dual-layered cheekbone & jawline framing locks ("鬓发 / 龙须")
    let main_len = if is_noble {
        1.42
    } else if is_braid {
        1.24
    } else if is_dragon {
        1.30
    } else {
        1.14
    };
    for &s in &[-1.0f32, 1.0f32] {
        let lock_pts = [
            head_pt(ctx, s * 0.82, 0.34, 0.42, 0.015),
            Vec3::new(cx + s * rx * 0.96, cy - ry * 0.16, cz + rz * 0.38),
            Vec3::new(cx + s * rx * 0.88, cy - ry * (main_len * 0.62), cz + rz * 0.44),
            Vec3::new(cx + s * rx * 0.66, cy - ry * main_len, cz + rz * 0.42),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &lock_pts,
                &[0.023 * hs, 0.022 * hs, 0.015 * hs, 0.0045 * hs],
                &[0.010 * hs, 0.010 * hs, 0.008 * hs, 0.0035 * hs],
                OutwardMode::FromCenter(hc),
                5,
                LockProfile::BeveledRibbon,
                -s * 0.22,
                ctx.pal,
                LockShade::OUTER,
            ),
        );

        let fine_len = main_len * if is_noble { 1.18 } else { 0.82 };
        let fine_pts = [
            head_pt(ctx, s * 0.86, 0.22, 0.26, 0.015),
            Vec3::new(cx + s * rx * 1.00, cy - ry * 0.26, cz + rz * 0.28),
            Vec3::new(cx + s * rx * 0.84, cy - ry * fine_len, cz + rz * 0.32),
        ];
        push_colored(
            sides,
            make_hair_lock(
                &fine_pts,
                &[0.012 * hs, 0.010 * hs, 0.003 * hs],
                &[0.006 * hs, 0.005 * hs, 0.0025 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::DelicateWisp,
                s * 0.24,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }
}
