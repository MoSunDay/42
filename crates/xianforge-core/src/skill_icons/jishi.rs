//! 济世谷 (9) procedural skill & passive SDF icon motifs.

use std::f32::consts::{PI, TAU};

use crate::core::math3d::Vec3;

use super::frame::MotifColors;
use super::sdf::{
    over, paint_sdf, paint_sdf_stroke, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_crescent_arc,
    sd_diamond, sd_heart, sd_petal, sd_polyline, sd_ring, sd_shield, sd_star, sd_teardrop,
    smoothstep,
};

pub(super) fn draw_jishi_motif(
    id: &str,
    x: f32,
    y: f32,
    aa: f32,
    c: &MotifColors,
    mut col: Vec3,
) -> Option<Vec3> {
    let MotifColors { gold, cream, ice, jade, .. } = *c;
    match id {
        "jishi_spring_rain" => {
            // Flowing jade-emerald spring breeze sweeping 5 luminescent healing rain droplets over a leaf!
            let breeze1 = sd_crescent_arc(x - 0.10, y + 0.18, 0.62, 1.25, 1.05, 0.048);
            let breeze2 = sd_crescent_arc(x + 0.14, y - 0.10, 0.48, 1.35, 0.95, 0.038);
            col = paint_sdf(col, breeze1.min(breeze2), aa, jade, rgb(34, 211, 168), 0.18, 0.62);

            // Budding jade spirit leaf at bottom-right
            let (lx, ly) = rot2(x - 0.16, y - 0.44, -0.68);
            let leaf = sd_petal(lx, ly, 0.48, 0.18);
            col = paint_sdf_stroke(col, leaf, aa, rgb(92, 242, 168), rgb(24, 146, 108), 0.024, jade, 0.16, 0.5);

            // 5 luminous healing rain droplets
            for &(dx, dy, dr) in &[
                (-0.40, -0.34, 0.105),
                (-0.08, -0.44, 0.12),
                (0.28, -0.32, 0.11),
                (-0.28, 0.08, 0.10),
                (0.14, -0.02, 0.115),
            ] {
                let drop = sd_teardrop(x - dx, y - dy, dr, -dr * 2.0);
                col = paint_sdf_stroke(col, drop, aa, cream.lerp(jade, 0.45), jade, 0.016, jade, 0.14, 0.65);
            }
            Some(col)
        }

        "jishi_revive_dew" => {
            // Radiant golden-white sacred 5-petal lotus cradling a descending elixir droplet + soft golden light beam!
            let beam = sd_box(x, y + 0.24, 0.12, 0.44, 0.06);
            col = paint_sdf(col, beam, aa, rgb(255, 246, 200), gold, 0.24, 0.55);

            // Golden blooming lotus bowl at bottom half (silky Vesica Piscis petals)
            let mut petals = 1e6f32;
            for &(a, len, w) in &[
                (0.0f32, 0.44f32, 0.16f32),
                (-0.46, 0.48, 0.15),
                (0.46, 0.48, 0.15),
                (-0.96, 0.44, 0.13),
                (0.96, 0.44, 0.13),
            ] {
                let (rx, ry) = rot2(x, y - 0.54, a);
                petals = petals.min(sd_petal(rx, ry, len, w));
            }
            col = paint_sdf_stroke(col, petals, aa, rgb(255, 232, 148), rgb(214, 148, 42), 0.022, gold, 0.20, 0.68);

            // Suspended sacred golden-jade elixir droplet above lotus
            let dew = sd_teardrop(x, y + 0.18, 0.18, -0.58);
            col = paint_sdf_stroke(col, dew, aa, cream, gold, 0.025, gold, 0.22, 0.85);
            let plus = sd_box(x, y + 0.14, 0.08, 0.024, 0.01).min(sd_box(x, y + 0.14, 0.024, 0.08, 0.01));
            col = over(col, jade, smoothstep(aa, -aa, plus));
            Some(col)
        }

        "jishi_shield_heal" => {
            // Warm jade-gold protective dome cradling a glowing heart-core & healing cross!
            let dome = sd_ring(x, y, 0.60, 0.044);
            col = paint_sdf_stroke(col, dome, aa, rgb(176, 255, 230), gold, 0.02, jade, 0.22, 0.72);
            let dome_fill = sd_circle(x, y, 0.56);
            col = over(col, rgb(28, 128, 114), smoothstep(aa, -aa, dome_fill) * 0.34);

            // Radiant heart core
            let heart = sd_heart(x, y + 0.03, 0.42);
            col = paint_sdf_stroke(col, heart, aa, rgb(124, 248, 194), gold, 0.026, jade, 0.20, 0.72);

            // Crisp golden healing cross inside heart
            let cross = sd_box(x, y + 0.02, 0.14, 0.042, 0.014).min(sd_box(x, y + 0.02, 0.042, 0.14, 0.014));
            col = paint_sdf(col, cross, aa, cream, gold, 0.10, 0.6);
            Some(col)
        }

        "jishi_lotus_cleanse" => {
            // Pure cyan-jade 8-petal blooming lotus emitting concentric cleansing ripples
            let r1 = sd_ring(x, y, 0.66, 0.02);
            let r2 = sd_ring(x, y, 0.50, 0.016);
            col = paint_sdf(col, r1.min(r2), aa, ice, jade, 0.14, 0.48);

            let mut petals = 1e6f32;
            for k in 0..8 {
                let (rx, ry) = rot2(x, y, k as f32 * (TAU / 8.0));
                petals = petals.min(sd_petal(rx, ry, 0.54, 0.16));
            }
            col = paint_sdf_stroke(col, petals, aa, rgb(166, 252, 236), rgb(44, 188, 168), 0.022, jade, 0.20, 0.65);

            // Pure golden-white cleansing core orb
            let core = sd_circle(x, y, 0.16);
            col = paint_sdf_stroke(col, core, aa, cream, gold, 0.024, ice, 0.18, 0.8);
            Some(col)
        }

        "jishi_panshi_buff" => {
            // Stout amber-jade mountain peak & imperial stone-seal crest with upward golden power chevrons!
            let peak_c = sd_diamond(x, y - 0.18, 0.52, 0.62).max(y - 0.42);
            let peak_l = sd_diamond(x + 0.34, y - 0.24, 0.34, 0.44).max(y - 0.42);
            let peak_r = sd_diamond(x - 0.34, y - 0.24, 0.34, 0.44).max(y - 0.42);
            let mtns = peak_c.min(peak_l).min(peak_r);
            col = paint_sdf_stroke(col, mtns, aa, rgb(62, 162, 134), gold, 0.032, jade, 0.18, 0.5);

            // Upward golden power chevrons rising above peak
            for oy in [-0.36f32, -0.56] {
                let chev = sd_polyline(x, y - oy, &[(-0.28, 0.12), (0.0, -0.10), (0.28, 0.12)], 0.042);
                col = paint_sdf(col, chev, aa, cream.lerp(gold, 0.55), gold, 0.14, 0.68);
            }
            // Ground seal bar
            let base_bar = sd_box(x, y - 0.50, 0.58, 0.055, 0.02);
            col = paint_sdf(col, base_bar, aa, gold, gold, 0.10, 0.45);
            Some(col)
        }

        "jishi_qiming_buff" => {
            // Celestial azure-jade astrolabe star & concentric enlightenment rings with arcane beams!
            let r_out = sd_ring(x, y, 0.58, 0.028);
            let r_in = sd_ring(x, y, 0.34, 0.022);
            col = paint_sdf(col, r_out, aa, gold, jade, 0.16, 0.5);
            col = paint_sdf(col, r_in, aa, ice, ice, 0.14, 0.55);

            // 6-point enlightenment star
            let st = sd_star(x, y, 6.0, 0.52, 0.15);
            col = paint_sdf_stroke(col, st, aa, rgb(186, 250, 255), gold, 0.024, ice, 0.22, 0.78);
            let core = sd_circle(x, y, 0.12);
            col = paint_sdf(col, core, aa, cream, gold, 0.14, 0.8);
            // Orbiting starlight nodes
            for k in 0..4 {
                let a = k as f32 * (PI * 0.5) + 0.785;
                let nd = sd_circle(x - a.cos() * 0.58, y - a.sin() * 0.58, 0.06);
                col = paint_sdf(col, nd, aa, gold, gold, 0.08, 0.55);
            }
            Some(col)
        }

        "jishi_phys_ward" => {
            // Heavy gilded-jade mountain-tower Aegis shield with impervious golden diamond core!
            let aura_ring = sd_ring(x, y, 0.68, 0.022);
            col = paint_sdf(col, aura_ring, aa, gold, gold, 0.18, 0.62);

            let sh = sd_shield(x, y + 0.02, 0.58, 0.66);
            col = paint_sdf_stroke(col, sh, aa, rgb(42, 138, 118), gold, 0.052, gold, 0.22, 0.7);
            // Reinforced golden cross-ribs across shield
            let rib = sd_capsule(x, y, 0.0, -0.50, 0.0, 0.52, 0.032)
                .min(sd_capsule(x, y, -0.44, -0.10, 0.44, -0.10, 0.032));
            col = paint_sdf(col, rib, aa, gold, gold, 0.10, 0.45);
            // Invincible blazing diamond jewel at shield boss
            let boss = sd_diamond(x, y + 0.08, 0.19, 0.24);
            col = paint_sdf_stroke(col, boss, aa, cream, rgb(255, 198, 62), 0.028, gold, 0.20, 0.85);
            Some(col)
        }

        "jishi_lotus_wrath" => {
            // Surging turquoise-jade tidal wave crested by a razor-edged blooming cyan lotus!
            let wave1 = sd_crescent_arc(x + 0.06, y - 0.16, 0.58, 1.75, 1.35, 0.105);
            let wave2 = sd_crescent_arc(x - 0.16, y - 0.02, 0.46, 2.25, 1.15, 0.072);
            col = paint_sdf_stroke(col, wave1, aa, rgb(76, 232, 224), rgb(18, 148, 158), 0.026, rgb(45, 212, 191), 0.24, 0.82);
            col = paint_sdf(col, wave2, aa, rgb(186, 255, 248), ice, 0.16, 0.65);

            // Sharp radiant turquoise-gold lotus cresting the wave top-right
            let mut petals = 1e6f32;
            for &(a, len) in &[(-0.78f32, 0.36f32), (-0.32, 0.44), (0.14, 0.46), (0.60, 0.38)] {
                let (rx, ry) = rot2(x - 0.14, y + 0.02, a);
                petals = petals.min(sd_petal(rx, ry, len, 0.125));
            }
            col = paint_sdf_stroke(col, petals, aa, rgb(212, 255, 244), jade, 0.02, jade, 0.20, 0.72);
            // Luminous spray droplets
            for &(sx, sy) in &[(-0.46, -0.34), (-0.24, -0.52), (0.48, -0.44)] {
                let sp = sd_circle(x - sx, y - sy, 0.048);
                col = paint_sdf(col, sp, aa, cream, ice, 0.08, 0.55);
            }
            Some(col)
        }

        "passive_jishi_mercy" => {
            // Classic jade-gold immortal elixir gourd (悬壶) haloed by life-saving golden aura!
            let halo = sd_ring(x, y, 0.62, 0.026);
            col = paint_sdf(col, halo, aa, gold, jade, 0.18, 0.65);
            // Gourd lower bulb + upper bulb + cinched gold waist ribbon + cork
            let bot = sd_circle(x, y - 0.20, 0.34);
            let top = sd_circle(x, y + 0.22, 0.21);
            let neck = sd_box(x, y + 0.44, 0.085, 0.08, 0.02);
            let gourd = bot.min(top).min(neck);
            col = paint_sdf_stroke(col, gourd, aa, rgb(92, 228, 178), gold, 0.032, jade, 0.20, 0.68);
            // Cinched crimson-gold waist sash
            let sash = sd_box(x, y + 0.02, 0.22, 0.048, 0.02);
            col = paint_sdf(col, sash, aa, rgb(246, 176, 62), gold, 0.10, 0.55);
            // Radiant mercy star inside lower bulb
            let st = sd_star(x, y - 0.20, 4.0, 0.18, 0.04);
            col = paint_sdf(col, st, aa, cream, gold, 0.12, 0.75);
            Some(col)
        }

        _ => None,
    }
}
