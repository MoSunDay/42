//! 灵虚宫 (7) procedural skill & passive SDF icon motifs.

use std::f32::consts::{PI, TAU};

use crate::core::math3d::Vec3;

use super::frame::{MotifColors, SchoolPalette};
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_diamond,
    sd_hexagon, sd_octagon, sd_petal, sd_polyline, sd_ring, sd_shield, sd_star, smoothstep,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_lingxu_motif(
    id: &str,
    x: f32,
    y: f32,
    r: f32,
    ang: f32,
    aa: f32,
    pal: &SchoolPalette,
    c: &MotifColors,
    mut col: Vec3,
) -> Option<Vec3> {
    let MotifColors { gold, cream, crimson, ice, violet, .. } = *c;
    match id {
        "lingxu_fengshen_seal" => {
            // Octagonal Bagua seal backdrop + cinnabar-gold Daoist talisman slip angled diagonally
            let oct = (sd_octagon(x, y, 0.62)).abs() - 0.025;
            col = paint_sdf(col, oct, aa, gold, pal.aura, 0.14, 0.45);
            // 8 trigram ticks around octagon
            let sector = (ang / (TAU / 8.0)).round() * (TAU / 8.0);
            let (tx, ty) = rot2(x, y, -sector);
            let tick = sd_box(tx - 0.51, ty, 0.022, 0.09, 0.008);
            col = paint_sdf(col, tick, aa, pal.primary, violet, 0.08, 0.3);

            // Diagonal imperial gold talisman paper
            let (px, py) = rot2(x, y, -0.26);
            let slip = sd_box(px, py, 0.25, 0.62, 0.045);
            col = paint_sdf_stroke(col, slip, aa, rgb(248, 206, 110), rgb(140, 42, 34), 0.032, gold, 0.22, 0.55);
            // Cinnabar Daoist rune calligraphy strokes inside talisman
            let rune = sd_polyline(px, py, &[(0.0, -0.44), (0.0, 0.40)], 0.028)
                .min(sd_polyline(px, py, &[(-0.14, -0.28), (0.14, -0.28), (-0.11, -0.05), (0.13, -0.05)], 0.024))
                .min(sd_polyline(px, py, &[(-0.12, 0.15), (0.12, 0.15), (0.0, 0.34)], 0.024));
            col = paint_sdf(col, rune, aa, crimson, rgb(255, 92, 72), 0.10, 0.55);
            Some(col)
        }

        "lingxu_suomai_seal" => {
            // Hexagonal frost-crystal prison + twin crossed golden spirit chains
            let hex_ring = (sd_hexagon(x, y, 0.54)).abs() - 0.03;
            col = paint_sdf(col, hex_ring, aa, ice, rgb(76, 194, 255), 0.20, 0.65);
            // 6 radiating frost spokes
            for k in 0..3 {
                let (rx, ry) = rot2(x, y, k as f32 * PI / 3.0);
                let spoke = sd_capsule(rx, ry, 0.0, -0.56, 0.0, 0.56, 0.024);
                let barb = sd_capsule(rx.abs(), ry.abs(), 0.0, 0.32, 0.14, 0.44, 0.018);
                col = paint_sdf(col, spoke.min(barb), aa, rgb(198, 245, 255), ice, 0.11, 0.42);
            }
            // Crossed golden locking chains
            for sgn in [-1.0f32, 1.0] {
                let (cx, cy) = rot2(x, y, sgn * 0.785);
                let link_y = ((cy + 0.09).rem_euclid(0.18)) - 0.09;
                let link = (sd_box(cx, link_y, 0.075, 0.068, 0.032)).abs() - 0.022;
                let clipped = link.max(cy.abs() - 0.62);
                col = paint_sdf(col, clipped, aa, gold, rgb(255, 198, 74), 0.12, 0.55);
            }
            // Central lock crystal
            let core = sd_diamond(x, y, 0.18, 0.22);
            col = paint_sdf_stroke(col, core, aa, cream, gold, 0.028, ice, 0.16, 0.65);
            Some(col)
        }

        "lingxu_mishen_chaos" => {
            // Hypnotic logarithmic violet-magenta spiral + phantom eye at center
            let spiral_val = (r * 16.0 - ang * 2.0).sin();
            let spiral_band = (spiral_val.abs() - 0.22) * 0.055;
            let spiral_d = spiral_band.max(r - 0.74).max(0.18 - r);
            col = paint_sdf(col, spiral_d, aa, rgb(216, 108, 255), rgb(168, 56, 245), 0.18, 0.55);

            // Outer phantom eye almond shape
            let eye_top = sd_circle(x, y + 0.46, 0.66);
            let eye_bot = sd_circle(x, y - 0.46, 0.66);
            let eye = eye_top.max(eye_bot);
            col = paint_sdf_stroke(col, eye, aa, rgb(42, 16, 78), rgb(245, 186, 255), 0.038, violet, 0.22, 0.65);

            // Glowing magenta-gold iris + vertical slit pupil
            let iris = sd_circle(x, y, 0.18);
            col = paint_sdf(col, iris, aa, rgb(255, 114, 212), rgb(255, 92, 198), 0.18, 0.75);
            let slit = sd_diamond(x, y, 0.048, 0.155);
            col = over(col, rgb(20, 8, 36), smoothstep(aa, -aa, slit));
            let glint = sd_circle(x + 0.06, y + 0.05, 0.035);
            col = over(col, cream, smoothstep(aa, -aa, glint));
            Some(col)
        }

        "lingxu_shigu_mark" => {
            // Shattered dark armor shield pierced by 3 venomous indigo-gold curse needles
            let sh = sd_shield(x, y + 0.04, 0.52, 0.56);
            col = paint_sdf_stroke(col, sh, aa, rgb(46, 40, 76), rgb(142, 128, 192), 0.035, violet, 0.16, 0.4);
            // Jagged fracture crack running down shield
            let crack = sd_polyline(
                x,
                y,
                &[(-0.04, -0.44), (0.09, -0.18), (-0.11, 0.05), (0.07, 0.28), (-0.02, 0.48)],
                0.028,
            );
            col = paint_sdf(col, crack, aa, rgb(122, 255, 188), rgb(62, 232, 148), 0.14, 0.72);
            // Three diagonal armor-piercing curse spikes
            for &(ox, oy, a) in &[(-0.34, -0.26, 0.72), (0.36, -0.24, -0.72), (0.0, -0.42, 0.0)] {
                let (rx, ry) = rot2(x - ox, y - oy, a);
                let needle = sd_diamond(rx, ry, 0.065, 0.30);
                col = paint_sdf(col, needle, aa, rgb(216, 152, 255), violet, 0.12, 0.55);
            }
            Some(col)
        }

        "lingxu_chengxin_cleanse" => {
            // Pure luminous Taiji clarity orb + outward dispelling light halo & 4 purification sparkles
            let halo = sd_ring(x, y, 0.62, 0.022);
            col = paint_sdf(col, halo, aa, rgb(146, 238, 255), ice, 0.16, 0.6);

            // Radiant Taiji disc
            let disc = sd_circle(x, y, 0.42);
            let yang_side = if x > 0.0 { 1.0 } else { -1.0 };
            let upper_c = sd_circle(x, y + 0.21, 0.21);
            let lower_c = sd_circle(x, y - 0.21, 0.21);
            let is_light = (yang_side < 0.0 || upper_c < 0.0) && lower_c >= 0.0;
            let fill_c = if is_light { rgb(228, 252, 255) } else { rgb(72, 86, 168) };
            col = paint_sdf_stroke(col, disc, aa, fill_c, gold, 0.032, ice, 0.22, 0.7);
            // Yin-yang eyes
            let dot_top = sd_circle(x, y + 0.21, 0.065);
            let dot_bot = sd_circle(x, y - 0.21, 0.065);
            col = over(col, rgb(64, 78, 158), smoothstep(aa, -aa, dot_top));
            col = over(col, cream, smoothstep(aa, -aa, dot_bot));

            // 4 cardinal dispelling 4-point sparkles
            for &(sx, sy) in &[(-0.56, -0.48), (0.58, -0.42), (-0.54, 0.50), (0.52, 0.52)] {
                let st = sd_star(x - sx, y - sy, 4.0, 0.14, 0.03);
                col = paint_sdf(col, st, aa, cream, ice, 0.09, 0.55);
            }
            Some(col)
        }

        "lingxu_taiyi_thunder" => {
            // Daoist golden compass + descending indigo-gold thunder spear
            let ring = sd_ring(x, y, 0.56, 0.025);
            col = paint_sdf(col, ring, aa, gold, pal.aura, 0.14, 0.45);
            let bolt = sd_polyline(
                x,
                y,
                &[(0.18, -0.72), (-0.12, -0.14), (0.14, -0.06), (-0.18, 0.68)],
                0.062,
            );
            col = paint_sdf_stroke(col, bolt, aa, cream, rgb(120, 186, 255), 0.034, rgb(124, 152, 255), 0.25, 0.85);
            // Side electric arcs
            let fork1 = sd_polyline(x, y, &[(-0.08, -0.12), (-0.42, 0.08), (-0.54, 0.30)], 0.022);
            let fork2 = sd_polyline(x, y, &[(0.12, -0.04), (0.44, -0.22), (0.56, -0.04)], 0.022);
            col = paint_sdf(col, fork1.min(fork2), aa, gold, ice, 0.12, 0.55);
            // Impact star
            let imp = sd_star(x + 0.18, y - 0.62, 4.0, 0.22, 0.04);
            col = paint_sdf(col, imp, aa, cream, gold, 0.14, 0.65);
            Some(col)
        }

        "passive_lingxu_foresight" => {
            // Twin swept violet-gold wind wings framing a luminous foresight eye
            for sgn in [-1.0f32, 1.0] {
                let mx = x * sgn;
                for (i, (oy, ang_w, len)) in [(-0.24, -0.35, 0.58), (-0.02, -0.10, 0.54), (0.20, 0.16, 0.44)]
                    .into_iter()
                    .enumerate()
                {
                    let (rx, ry) = rot2(mx - 0.18, y - oy, ang_w);
                    let feather = sd_petal(ry, -rx, len, 0.105 - i as f32 * 0.012);
                    col = paint_sdf(col, feather, aa, pal.primary.lerp(gold, i as f32 * 0.35), violet, 0.12, 0.45);
                }
            }
            let star = sd_star(x, y, 4.0, 0.34, 0.11);
            col = paint_sdf_stroke(col, star, aa, cream, gold, 0.028, ice, 0.20, 0.72);
            let pupil = sd_circle(x, y, 0.085);
            col = over(col, rgb(88, 52, 186), smoothstep(aa, -aa, pupil));
            Some(col)
        }

        _ => None,
    }
}
