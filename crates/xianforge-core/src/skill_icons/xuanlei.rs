//! 玄雷殿 (7) procedural skill & passive SDF icon motifs.

use std::f32::consts::{PI, TAU};

use crate::core::math3d::Vec3;

use super::frame::MotifColors;
use super::sdf::{
    paint_sdf, paint_sdf_stroke, rgb, rot2, sd_circle, sd_crescent_arc, sd_diamond, sd_hexagon,
    sd_petal, sd_polyline, sd_ring, sd_star, sd_teardrop,
};

pub(super) fn draw_xuanlei_motif(
    id: &str,
    x: f32,
    y: f32,
    aa: f32,
    c: &MotifColors,
    mut col: Vec3,
) -> Option<Vec3> {
    let MotifColors { gold, cream, crimson, ice, violet, flame, .. } = *c;
    match id {
        "xuanlei_sky_thunder" => {
            // Triple forked heavenly lightning bolts descending from storm swirl into electric ground ring
            let ring = sd_ring(x, y - 0.50, 0.44, 0.026);
            col = paint_sdf(col, ring, aa, violet, rgb(168, 85, 247), 0.16, 0.55);
            let main_bolt = sd_polyline(
                x,
                y,
                &[(0.06, -0.76), (-0.16, -0.22), (0.14, -0.10), (-0.14, 0.38), (0.04, 0.66)],
                0.062,
            );
            let left_bolt = sd_polyline(
                x,
                y,
                &[(-0.34, -0.68), (-0.48, -0.18), (-0.30, -0.06), (-0.46, 0.44)],
                0.036,
            );
            let right_bolt = sd_polyline(
                x,
                y,
                &[(0.42, -0.64), (0.28, -0.16), (0.48, -0.02), (0.34, 0.48)],
                0.036,
            );
            col = paint_sdf(col, left_bolt.min(right_bolt), aa, rgb(216, 180, 254), violet, 0.16, 0.65);
            col = paint_sdf_stroke(col, main_bolt, aa, cream, rgb(192, 128, 255), 0.035, violet, 0.28, 0.92);
            Some(col)
        }

        "xuanlei_chiyang_lotus" => {
            // Blazing 8-petal crimson-gold solar fire lotus blooming around incandescent sun core!
            let mut outer_petals = 1e6f32;
            let mut inner_petals = 1e6f32;
            for k in 0..8 {
                let a = k as f32 * (TAU / 8.0);
                let (rx, ry) = rot2(x, y, a);
                outer_petals = outer_petals.min(sd_petal(rx, ry, 0.68, 0.19));
                let (ix, iy) = rot2(x, y, a + TAU / 16.0);
                inner_petals = inner_petals.min(sd_petal(ix, iy, 0.48, 0.15));
            }
            col = paint_sdf_stroke(col, outer_petals, aa, flame, crimson, 0.024, flame, 0.22, 0.72);
            col = paint_sdf_stroke(col, inner_petals, aa, gold, flame, 0.020, gold, 0.16, 0.62);
            let core = sd_circle(x, y, 0.17);
            col = paint_sdf(col, core, aa, cream, gold, 0.22, 0.9);
            Some(col)
        }

        "xuanlei_mana_drain_bolt" => {
            // Twin siphoning azure-violet thunder spirals draining blue mana droplets into a vortex!
            let s1 = sd_crescent_arc(x, y, 0.56, 0.6, 1.9, 0.056);
            let s2 = sd_crescent_arc(x, y, 0.56, 0.6 + PI, 1.9, 0.056);
            col = paint_sdf(col, s1, aa, rgb(92, 206, 255), rgb(56, 168, 255), 0.20, 0.72);
            col = paint_sdf(col, s2, aa, rgb(216, 134, 255), violet, 0.20, 0.72);
            // 3 siphoned mana drops spiraling inward
            for &(dx, dy) in &[(-0.42, -0.34), (0.44, -0.20), (0.04, 0.46)] {
                let drop = sd_teardrop(x - dx, y - dy, 0.095, -0.18);
                col = paint_sdf(col, drop, aa, rgb(146, 232, 255), rgb(56, 189, 248), 0.12, 0.6);
            }
            // Dark-violet devouring core orb
            let core = sd_circle(x, y, 0.20);
            col = paint_sdf_stroke(col, core, aa, rgb(32, 14, 62), rgb(138, 224, 255), 0.04, violet, 0.20, 0.75);
            Some(col)
        }

        "xuanlei_shield_breaker" => {
            // Shattered hexagonal barrier exploding into shards around a blazing wind-thunder lance!
            let hex_top = sd_hexagon(x + 0.09, y + 0.09, 0.48).max(x - y + 0.06);
            let hex_bot = sd_hexagon(x - 0.09, y - 0.09, 0.48).max(-(x - y - 0.06));
            col = paint_sdf_stroke(col, hex_top.min(hex_bot), aa, rgb(36, 98, 152), rgb(132, 228, 255), 0.036, ice, 0.16, 0.48);
            // Flying barrier shards
            for &(sx, sy, a) in &[(-0.48, -0.44, 0.5), (0.50, 0.42, -0.6), (0.46, -0.38, 1.1), (-0.42, 0.46, -0.4)] {
                let (rx, ry) = rot2(x - sx, y - sy, a);
                let shard = sd_diamond(rx, ry, 0.065, 0.13);
                col = paint_sdf(col, shard, aa, rgb(172, 240, 255), ice, 0.10, 0.55);
            }
            // Piercing jagged electric violet-gold thunder lance splitting the shield diagonally
            let lance = sd_polyline(
                x,
                y,
                &[(-0.62, -0.60), (-0.10, -0.22), (0.04, 0.06), (0.60, 0.58)],
                0.058,
            );
            col = paint_sdf_stroke(col, lance, aa, cream, rgb(232, 134, 255), 0.034, violet, 0.26, 0.92);
            let spark = sd_star(x, y, 4.0, 0.28, 0.055);
            col = paint_sdf(col, spark, aa, cream, gold, 0.16, 0.85);
            Some(col)
        }

        "xuanlei_karma_flame" => {
            // Triple tongues of violet-crimson karmic fire rising from a burning hexagonal curse ring
            let ring = (sd_hexagon(x, y - 0.34, 0.44)).abs() - 0.025;
            col = paint_sdf(col, ring, aa, gold, flame, 0.14, 0.5);
            // Left, right & towering central karma flame tongues
            let f_l = sd_teardrop(x + 0.34, y - 0.10, 0.22, -0.46);
            let f_r = sd_teardrop(x - 0.34, y - 0.10, 0.22, -0.46);
            let f_c = sd_teardrop(x, y - 0.04, 0.32, -0.72);
            col = paint_sdf(col, f_l.min(f_r), aa, rgb(228, 72, 156), rgb(192, 46, 168), 0.20, 0.65);
            col = paint_sdf_stroke(col, f_c, aa, flame, crimson, 0.03, flame, 0.26, 0.82);
            let inner = sd_teardrop(x, y - 0.08, 0.16, -0.38);
            col = paint_sdf(col, inner, aa, cream, gold, 0.14, 0.72);
            Some(col)
        }

        "xuanlei_spirit_focus" => {
            // 4 converging elemental qi streams spiraling into a blazing celestial star core
            for k in 0..4 {
                let a = k as f32 * (PI * 0.5) + 0.35;
                let arc = sd_crescent_arc(x, y, 0.52, a, 0.78, 0.052);
                let c_arc = if k % 2 == 0 { violet } else { gold };
                col = paint_sdf(col, arc, aa, c_arc, c_arc, 0.18, 0.65);
            }
            let orb = sd_circle(x, y, 0.28);
            col = paint_sdf_stroke(col, orb, aa, rgb(255, 224, 152), violet, 0.036, gold, 0.25, 0.85);
            let star = sd_star(x, y, 4.0, 0.34, 0.065);
            col = paint_sdf(col, star, aa, cream, cream, 0.14, 0.75);
            Some(col)
        }

        "passive_xuanlei_resonance" => {
            // Twin interlocking crescents: electric violet thunder left + blazing solar flame right
            let left_arc = sd_crescent_arc(x, y, 0.54, PI, 1.38, 0.085);
            let right_arc = sd_crescent_arc(x, y, 0.54, 0.0, 1.38, 0.085);
            col = paint_sdf_stroke(col, left_arc, aa, rgb(224, 178, 255), violet, 0.025, violet, 0.22, 0.8);
            col = paint_sdf_stroke(col, right_arc, aa, rgb(255, 212, 134), flame, 0.025, flame, 0.22, 0.8);
            // Resonating dual-spark center
            let bolt = sd_polyline(x, y, &[(-0.14, -0.32), (0.08, -0.04), (-0.08, 0.04), (0.14, 0.32)], 0.042);
            col = paint_sdf(col, bolt, aa, cream, gold, 0.18, 0.85);
            Some(col)
        }

        _ => None,
    }
}
