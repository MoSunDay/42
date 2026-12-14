//! Pure-functional sculpted updo styles: coiled twin buns (`twin_buns`), tall regal Daoist chignon
//! (`taoist_bun`), 14-plait interlocking side braid (`side_braid`), noble topknot (`noble_knot`),
//! and tapered nape locks.

use crate::core::ir::{AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;

use super::back_cascades::add_layered_back_cascade;
use super::front_framing::head_pt;
use super::ornaments::{make_cloth_hair_tie, make_coiled_bun, make_sculpted_braid};
use super::strand::{make_hair_lock, LockProfile, LockShade, OutwardMode};
use super::{finalize_hair_part, push_colored, ColoredMesh, HairCtx, HairPalette};

/// Swept-up sculpted nape locks hugging the back of the neck for tied-up styles.
pub fn add_tapered_nape_locks(model: &mut AssetModel, ctx: &HairCtx, mat_hair: &MaterialSpec) {
    let hs = ctx.head_scale;
    let hc = Vec3::new(ctx.head_c[0], ctx.head_c[1], ctx.head_c[2]);
    let mut nape: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());
    for &(nx, w, len_y) in &[
        (-0.42f32, 0.022f32, -0.82f32),
        (-0.18, 0.024, -0.90),
        (0.18, 0.024, -0.90),
        (0.42, 0.022, -0.82),
    ] {
        let pts = [
            head_pt(ctx, nx, -0.35, -0.85, 0.015),
            head_pt(ctx, nx * 0.86, -0.66, -0.72, 0.012),
            head_pt(ctx, nx * 0.62, len_y, -0.58, 0.007),
        ];
        push_colored(
            &mut nape,
            make_hair_lock(
                &pts,
                &[w * hs, w * 0.80 * hs, 0.005 * hs],
                &[0.009 * hs, 0.008 * hs, 0.004 * hs],
                OutwardMode::FromCenter(hc),
                3,
                LockProfile::BeveledRibbon,
                0.0,
                ctx.pal,
                LockShade::INNER,
            ),
        );
    }
    model.add_part(finalize_hair_part("hair_nape_locks", "head", nape, mat_hair.clone()));
}

/// Sculpted twin coiled buns + hair loop tendrils + layered feathered cascade (`twin_buns`).
pub fn build_twin_buns(
    model: &mut AssetModel,
    ctx: &HairCtx,
    mat_hair: &MaterialSpec,
    mat_cord: &MaterialSpec,
    with_plain_ties: bool,
) {
    let [cx, cy, cz] = ctx.head_c;
    let [rx, ry, _] = ctx.head_r;
    let hs = ctx.head_scale;
    let hc = Vec3::new(cx, cy, cz);

    for &(s, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (bx, by, bz) = (cx + s * rx * 0.84, cy + ry * 0.86, cz - 0.022 * hs);
        let mut bun = make_coiled_bun(
            0.066 * hs,
            0.062 * hs,
            0.062 * hs,
            [bx, by, bz],
            [8.0, 0.0, -s * 24.0],
            3.4 * s,
            ctx.pal,
        );
        let loop_pts = [
            Vec3::new(bx + s * 0.022 * hs, by - 0.018 * hs, bz - 0.012 * hs),
            Vec3::new(bx + s * 0.056 * hs, by - 0.075 * hs, bz - 0.020 * hs),
            Vec3::new(bx + s * 0.040 * hs, by - 0.145 * hs, bz + 0.004 * hs),
        ];
        push_colored(
            &mut bun,
            make_hair_lock(
                &loop_pts,
                &[0.016 * hs, 0.015 * hs, 0.004 * hs],
                &[0.008 * hs, 0.007 * hs, 0.003 * hs],
                OutwardMode::FromCenter(hc),
                4,
                LockProfile::BeveledRibbon,
                s * 0.36,
                ctx.pal,
                LockShade::WISP,
            ),
        );
        model.add_part(finalize_hair_part(format!("hair_bun_{tag}"), "head", bun, mat_hair.clone()));

        if with_plain_ties {
            let tie = make_cloth_hair_tie(
                [bx - s * 0.020 * hs, by - 0.030 * hs, bz],
                0.044 * hs,
                0.007 * hs,
                [8.0, 0.0, -s * 24.0],
                Vec3::new(s * 0.14, -0.84, -0.52),
                0.088 * hs,
                ctx.pal,
            );
            model.add_part(finalize_hair_part(format!("plain_bun_tie_{tag}"), "head", tie, mat_cord.clone()));
        }
    }

    add_layered_back_cascade(model, ctx, mat_hair, "hair_back_long", "hair_back_long_tips", 0.98, 0.50, 0.042, false);
}

/// Tall regal spiral Daoist topknot chignon + ivory wood skewer + sleek immortal back cascade (`taoist_bun`).
pub fn build_taoist_bun(
    model: &mut AssetModel,
    ctx: &HairCtx,
    mat_hair: &MaterialSpec,
    mat_cord: &MaterialSpec,
    with_plain_ties: bool,
) {
    let [cx, cy, cz] = ctx.head_c;
    let [_, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;
    let (bx, by, bz) = (cx, cy + ry * 1.08, cz - rz * 0.14);

    // Tall, slender, regal Xianxia immortal chignon (clearly proportioned & dignified!)
    let mut bun = make_coiled_bun(0.052 * hs, 0.062 * hs, 0.050 * hs, [bx, by, bz], [6.0, 0.0, 0.0], 3.8, ctx.pal);
    push_colored(
        &mut bun,
        make_coiled_bun(
            0.038 * hs,
            0.052 * hs,
            0.036 * hs,
            [bx, by + 0.056 * hs, bz - 0.004 * hs],
            [6.0, 0.0, 0.0],
            -4.2,
            ctx.pal,
        ),
    );
    model.add_part(finalize_hair_part("taoist_bun", "head", bun, mat_hair.clone()));

    if with_plain_ties {
        let mut tie = make_cloth_hair_tie(
            [bx, by - 0.016 * hs, bz],
            0.047 * hs,
            0.0075 * hs,
            [6.0, 0.0, 0.0],
            Vec3::new(0.0, -0.90, -0.44),
            0.105 * hs,
            ctx.pal,
        );
        let wood_pal = HairPalette {
            base: hex_to_rgb("#C9BA9E"),
            root: hex_to_rgb("#9B8C72"),
            inner: hex_to_rgb("#9B8C72"),
            mid_hi: hex_to_rgb("#E5DAC4"),
            tip: hex_to_rgb("#B8A689"),
            cord: ctx.pal.cord,
            cord_dark: ctx.pal.cord_dark,
        };
        let pin = make_hair_lock(
            &[
                Vec3::new(bx - 0.095 * hs, by + 0.038 * hs, bz),
                Vec3::new(bx, by + 0.041 * hs, bz),
                Vec3::new(bx + 0.095 * hs, by + 0.038 * hs, bz),
            ],
            &[0.005 * hs, 0.0055 * hs, 0.004 * hs],
            &[0.005 * hs, 0.0055 * hs, 0.004 * hs],
            OutwardMode::FixedDir(Vec3::new(0.0, 0.0, 1.0)),
            3,
            LockProfile::BeveledRibbon,
            0.0,
            wood_pal,
            LockShade::OUTER,
        );
        push_colored(&mut tie, pin);
        model.add_part(finalize_hair_part("plain_bun_tie", "head", tie, mat_cord.clone()));
    }

    add_layered_back_cascade(model, ctx, mat_hair, "taoist_back_hair", "taoist_back_tips", 0.84, 0.48, 0.024, false);
}

/// True 14-plait interlocking chevron side braid draping cleanly over left collarbone (`side_braid`).
pub fn build_side_braid(
    model: &mut AssetModel,
    ctx: &HairCtx,
    mat_hair: &MaterialSpec,
    mat_cord: &MaterialSpec,
    with_plain_ties: bool,
) {
    let hs = ctx.head_scale;
    let mut braid_mesh: ColoredMesh = (Vec::new(), Vec::new(), Vec::new());

    type GatherTrack = ([f32; 3], [f32; 3], [f32; 3], f32);
    let gather_tracks: &[GatherTrack] = &[
        ([-0.075, -0.02, -0.038], [0.005, -0.15, -0.068], [0.095, -0.24, -0.015], 0.044),
        ([-0.030, 0.00, -0.045], [0.045, -0.13, -0.068], [0.108, -0.23, -0.004], 0.046),
        ([0.045, -0.02, -0.032], [0.098, -0.15, -0.038], [0.118, -0.24, 0.016], 0.040),
    ];
    for &(p0, p1, p2, w) in gather_tracks {
        let pts = [
            Vec3::new(p0[0] * hs, p0[1] * hs, p0[2] * hs),
            Vec3::new(p1[0] * hs, p1[1] * hs, p1[2] * hs),
            Vec3::new(p2[0] * hs, p2[1] * hs, p2[2] * hs),
        ];
        push_colored(
            &mut braid_mesh,
            make_hair_lock(
                &pts,
                &[w * 0.82 * hs, w * hs, w * 0.60 * hs],
                &[0.014 * hs, 0.015 * hs, 0.012 * hs],
                OutwardMode::FixedDir(Vec3::new(0.25, 0.0, -1.0)),
                4,
                LockProfile::FlutedWide,
                0.16,
                ctx.pal,
                LockShade::OUTER,
            ),
        );
    }

    // Rests cleanly over left shoulder & front-left chest with zero arm clipping!
    let braid_curve = [
        Vec3::new(0.092 * hs, -0.22 * hs, -0.008 * hs),
        Vec3::new(0.128 * hs, -0.31 * hs, 0.062 * hs),
        Vec3::new(0.126 * hs, -0.41 * hs, 0.132 * hs),
        Vec3::new(0.106 * hs, -0.52 * hs, 0.168 * hs),
        Vec3::new(0.092 * hs, -0.60 * hs, 0.178 * hs),
    ];
    push_colored(
        &mut braid_mesh,
        make_sculpted_braid(
            &braid_curve,
            &[0.035 * hs, 0.033 * hs, 0.028 * hs, 0.022 * hs, 0.016 * hs],
            14,
            Vec3::new(0.42, 0.12, 0.90),
            ctx.pal,
        ),
    );

    let tie_pos = Vec3::new(0.091 * hs, -0.614 * hs, 0.178 * hs);
    for &(dx, dz, len, w) in &[
        (-0.013f32, 0.008f32, 0.092f32, 0.012f32),
        (0.000, 0.014, 0.108, 0.014),
        (0.013, 0.008, 0.090, 0.012),
        (0.004, -0.009, 0.082, 0.010),
    ] {
        let pts = [
            tie_pos,
            tie_pos + Vec3::new(dx * 0.7 * hs, -len * 0.52 * hs, dz * 0.8 * hs),
            tie_pos + Vec3::new(dx * 1.4 * hs, -len * hs, dz * 1.3 * hs),
        ];
        push_colored(
            &mut braid_mesh,
            make_hair_lock(
                &pts,
                &[w * 0.75 * hs, w * hs, 0.003 * hs],
                &[0.006 * hs, 0.007 * hs, 0.0025 * hs],
                OutwardMode::FixedDir(Vec3::new(0.38, 0.0, 0.92)),
                3,
                LockProfile::DelicateWisp,
                dx * 14.0,
                ctx.pal,
                LockShade::WISP,
            ),
        );
    }

    model.add_part(finalize_hair_part("hair_braid_base", "hair_tail", braid_mesh, mat_hair.clone()));

    if with_plain_ties {
        let tie = make_cloth_hair_tie(
            [tie_pos.x, tie_pos.y, tie_pos.z],
            0.018 * hs,
            0.005 * hs,
            [10.0, 0.0, -8.0],
            Vec3::new(0.24, -0.88, 0.42),
            0.064 * hs,
            ctx.pal,
        );
        model.add_part(finalize_hair_part("plain_hair_tie", "hair_tail", tie, mat_cord.clone()));
    }
}

/// Elevated aristocratic Guofeng half-up topknot + cleanly draped ribbon tie + layered cascade (`noble_knot`).
pub fn build_noble_knot(
    model: &mut AssetModel,
    ctx: &HairCtx,
    mat_hair: &MaterialSpec,
    mat_cord: &MaterialSpec,
    with_plain_ties: bool,
) {
    let [cx, cy, cz] = ctx.head_c;
    let [_, ry, rz] = ctx.head_r;
    let hs = ctx.head_scale;
    let (bx, by, bz) = (cx, cy + ry * 1.07, cz - rz * 0.28);

    let mut bun = make_coiled_bun(0.056 * hs, 0.068 * hs, 0.054 * hs, [bx, by, bz], [14.0, 0.0, 0.0], 3.8, ctx.pal);
    push_colored(
        &mut bun,
        make_coiled_bun(
            0.036 * hs,
            0.038 * hs,
            0.036 * hs,
            [bx, by + 0.056 * hs, bz - 0.008 * hs],
            [14.0, 0.0, 0.0],
            -4.2,
            ctx.pal,
        ),
    );
    model.add_part(finalize_hair_part("noble_knot_bun", "head", bun, mat_hair.clone()));

    if with_plain_ties {
        let tie = make_cloth_hair_tie(
            [bx, by - 0.024 * hs, bz + 0.004 * hs],
            0.048 * hs,
            0.008 * hs,
            [14.0, 0.0, 0.0],
            Vec3::new(0.0, -0.88, -0.46),
            0.135 * hs,
            ctx.pal,
        );
        model.add_part(finalize_hair_part("plain_hair_tie", "head", tie, mat_cord.clone()));
    }

    add_layered_back_cascade(model, ctx, mat_hair, "hair_noble_back", "hair_noble_tips", 0.94, 0.52, 0.032, false);
}
