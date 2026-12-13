//! 天剑阁 (7) procedural skill & passive SDF icon motifs.

use std::f32::consts::PI;

use crate::core::math3d::Vec3;

use super::frame::MotifColors;
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_capsule, sd_crescent_arc, sd_heart, sd_ring,
    sd_shield, sd_star, sd_sword, smoothstep,
};

pub(super) fn draw_tianjian_motif(
    id: &str,
    x: f32,
    y: f32,
    aa: f32,
    c: &MotifColors,
    mut col: Vec3,
) -> Option<Vec3> {
    let MotifColors { gold, cream, crimson, ice, jade, flame, .. } = *c;
    match id {
        "tianjian_triple_slash" => {
            // Three dramatic sweeping diagonal frost-cyan & gold crescent sword-slash arcs centered cleanly!
            let arcs = [
                (-0.34f32, 0.16f32, 0.56f32, -0.72f32, 0.068f32, rgb(104, 218, 255)),
                (-0.14f32, 0.24f32, 0.64f32, -0.78f32, 0.082f32, rgb(214, 248, 255)),
                (0.08f32, 0.32f32, 0.60f32, -0.84f32, 0.088f32, gold),
            ];
            for (ox, oy, rad, ang0, thick, c_arc) in arcs {
                let d = sd_crescent_arc(x - ox, y - oy, rad, ang0, 1.05, thick);
                col = paint_sdf_stroke(col, d, aa, cream.lerp(c_arc, 0.48), c_arc, 0.022, c_arc, 0.18, 0.68);
            }
            // High-energy triple impact sparks along the sweeping tips
            for &(sx, sy) in &[(-0.32, -0.34), (0.04, -0.38), (0.42, -0.18)] {
                let sp = sd_star(x - sx, y - sy, 4.0, 0.15, 0.026);
                col = paint_sdf(col, sp, aa, cream, gold, 0.10, 0.68);
            }
            Some(col)
        }

        "tianjian_frost_blades" => {
            // Sweeping rain of 5 frost-cyan flying swords plunging diagonally down-right
            let swords = [
                (-0.46f32, -0.34f32, 0.42f32),
                (-0.18, -0.14, 0.52),
                (0.08, -0.36, 0.46),
                (0.36, -0.12, 0.48),
                (-0.08, 0.28, 0.46),
            ];
            // Icy wind streak trails behind swords
            let (wx, wy) = rot2(x, y, 2.38);
            let streak = (sd_capsule(wx, wy, -0.18, -0.75, -0.18, 0.72, 0.015))
                .min(sd_capsule(wx, wy, 0.22, -0.68, 0.22, 0.68, 0.015));
            col = paint_sdf(col, streak, aa, ice, rgb(56, 189, 248), 0.14, 0.45);

            for (sx, sy, sc) in swords {
                let (rx, ry) = rot2(x - sx, y - sy, 2.38); // pointing down-right
                let (blade, hilt) = sd_sword(rx, ry, sc);
                col = paint_sdf(col, hilt, aa, gold, gold, 0.08, 0.35);
                col = paint_sdf_stroke(col, blade, aa, rgb(224, 250, 255), rgb(72, 206, 255), 0.018, ice, 0.14, 0.55);
            }
            Some(col)
        }

        "tianjian_pierce_star" => {
            // Single lethal gilded greatsword piercing straight through a shattered radiant star ring!
            let ring = sd_ring(x + 0.06, y - 0.06, 0.44, 0.028);
            col = paint_sdf(col, ring, aa, ice, rgb(56, 189, 248), 0.18, 0.55);
            // Bright comet burst at blade tip (top-right)
            let burst = sd_star(x - 0.34, y + 0.34, 4.0, 0.42, 0.065);
            col = paint_sdf(col, burst, aa, cream, gold, 0.22, 0.85);
            // Diagonal piercing sword from bottom-left to top-right
            let (rx, ry) = rot2(x, y, -0.785);
            let (blade, hilt) = sd_sword(rx, ry, 1.05);
            col = paint_sdf_stroke(col, hilt, aa, gold, rgb(146, 94, 24), 0.02, gold, 0.12, 0.45);
            col = paint_sdf_stroke(col, blade, aa, rgb(240, 252, 255), rgb(84, 212, 255), 0.024, ice, 0.20, 0.72);
            // Glowing fuller line along blade spine
            let fuller = sd_capsule(rx, ry, 0.0, -0.58, 0.0, 0.18, 0.016);
            col = paint_sdf(col, fuller, aa, gold, gold, 0.08, 0.5);
            Some(col)
        }

        "tianjian_cangfeng_strike" => {
            // Condensing golden-amber vortex ring + poised gleaming sword-hilt drawing back for burst
            let swirl1 = sd_crescent_arc(x, y, 0.62, 0.4, 2.15, 0.055);
            let swirl2 = sd_crescent_arc(x, y, 0.46, 3.5, 2.05, 0.045);
            col = paint_sdf(col, swirl1, aa, gold, flame, 0.20, 0.65);
            col = paint_sdf(col, swirl2, aa, ice, rgb(56, 189, 248), 0.16, 0.55);
            // Poised upright sword gleaming with condensed golden edge
            let (rx, ry) = rot2(x, y, 0.32);
            let (blade, hilt) = sd_sword(rx, ry + 0.05, 0.88);
            col = paint_sdf(col, hilt, aa, rgb(214, 152, 54), gold, 0.10, 0.45);
            col = paint_sdf_stroke(col, blade, aa, cream, gold, 0.026, gold, 0.22, 0.72);
            // Charging focus core flare at crossguard
            let flare = sd_star(rx, ry - 0.18, 4.0, 0.28, 0.045);
            col = paint_sdf(col, flare, aa, cream, gold, 0.16, 0.8);
            Some(col)
        }

        "tianjian_antiheal_blade" => {
            // Fractured emerald vitality heart severed by a crimson-obsidian diagonal blade!
            let h_left = sd_heart(x + 0.06, y + 0.04, 0.56).max(x + y - 0.05);
            let h_right = sd_heart(x - 0.06, y - 0.04, 0.56).max(-(x + y + 0.05));
            col = paint_sdf_stroke(col, h_left.min(h_right), aa, rgb(52, 168, 128), rgb(16, 76, 62), 0.026, jade, 0.14, 0.35);
            // Jagged crimson anti-heal slash cutting across
            let slash = sd_crescent_arc(x - 0.18, y + 0.18, 0.78, 2.35, 0.92, 0.092);
            col = paint_sdf_stroke(col, slash, aa, rgb(255, 212, 214), crimson, 0.032, rgb(236, 36, 64), 0.25, 0.9);
            // Blood-red cross-slash sparks
            let spark = sd_capsule(x, y, -0.58, 0.58, 0.58, -0.58, 0.022);
            col = paint_sdf(col, spark, aa, cream, crimson, 0.16, 0.7);
            Some(col)
        }

        "tianjian_counter_guard" => {
            // Octagonal frosted-cyan deflection shield + upright silver-gold blade + parry shock arcs
            let sh = sd_shield(x, y + 0.02, 0.56, 0.62);
            col = paint_sdf_stroke(col, sh, aa, rgb(26, 78, 122), rgb(134, 224, 255), 0.042, ice, 0.20, 0.6);
            let sh_inner = sd_shield(x, y + 0.02, 0.38, 0.42);
            col = over(col, rgb(44, 122, 178), smoothstep(aa, -aa, sh_inner) * 0.65);

            // Upright sword guarding the center
            let (blade, hilt) = sd_sword(x, y - 0.02, 0.86);
            col = paint_sdf(col, hilt, aa, gold, gold, 0.10, 0.45);
            col = paint_sdf_stroke(col, blade, aa, cream, ice, 0.02, ice, 0.14, 0.55);

            // Twin outward golden counter-parry arcs on left & right
            let arc_l = sd_crescent_arc(x, y, 0.68, PI, 0.72, 0.042);
            let arc_r = sd_crescent_arc(x, y, 0.68, 0.0, 0.72, 0.042);
            col = paint_sdf(col, arc_l.min(arc_r), aa, gold, gold, 0.14, 0.65);
            Some(col)
        }

        "passive_tianjian_edge" => {
            // Radiant golden-cyan sword crown with blazing 4-point crit star at apex
            let (blade, hilt) = sd_sword(x, y + 0.08, 0.96);
            col = paint_sdf(col, hilt, aa, gold, gold, 0.12, 0.5);
            col = paint_sdf_stroke(col, blade, aa, cream, ice, 0.025, ice, 0.18, 0.65);
            // Swept blade-aura wings
            let wing_l = sd_crescent_arc(x + 0.12, y + 0.06, 0.56, 2.75, 0.85, 0.055);
            let wing_r = sd_crescent_arc(x - 0.12, y + 0.06, 0.56, 0.39, 0.85, 0.055);
            col = paint_sdf(col, wing_l.min(wing_r), aa, gold, flame, 0.16, 0.62);
            let crit_star = sd_star(x, y + 0.50, 4.0, 0.28, 0.055);
            col = paint_sdf(col, crit_star, aa, cream, gold, 0.16, 0.8);
            Some(col)
        }

        _ => None,
    }
}
