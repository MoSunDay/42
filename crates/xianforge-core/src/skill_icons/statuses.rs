//! Battle Buff/Debuff status micro-icons (22 distinct high-contrast SDF glyphs).

use crate::core::math3d::Vec3;
use crate::image::RgbaImage;

use super::sdf::{
    add_glow, over, paint_sdf, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_crescent_arc,
    sd_diamond, sd_heart, sd_hexagon, sd_polyline, sd_ring, sd_shield, sd_star, sd_sword,
    sd_teardrop, smoothstep,
};

/// Render any battle Buff/Debuff status key as a crisp, high-contrast `size x size` micro-icon.
pub fn render_status_icon_rgba(status_key: &str, size: u32) -> RgbaImage {
    let size = size.clamp(16, 128);
    let canon = canonical_status_key(status_key);
    let is_neg = is_negative_status(canon);

    let (bg_top, bg_bot, rim, glyph_main, glyph_hi) = if is_neg {
        match canon {
            "seal_magic" | "seal_both" | "chaos" | "wraith_countdown" => (
                rgb(68, 22, 92),
                rgb(24, 10, 38),
                rgb(226, 138, 255),
                rgb(252, 212, 118),
                rgb(255, 248, 224),
            ),
            "poison" => (
                rgb(22, 74, 34),
                rgb(10, 30, 18),
                rgb(122, 244, 114),
                rgb(168, 255, 134),
                rgb(240, 255, 232),
            ),
            "burn" | "anti_heal" | "bleed" | "taunt" => (
                rgb(94, 22, 28),
                rgb(36, 8, 12),
                rgb(252, 114, 114),
                rgb(255, 162, 74),
                rgb(255, 244, 212),
            ),
            "rest" | "med_resist" | "dazed" => (
                rgb(86, 48, 14),
                rgb(34, 18, 8),
                rgb(251, 176, 76),
                rgb(255, 224, 132),
                rgb(255, 250, 232),
            ),
            _ => (
                rgb(82, 24, 42),
                rgb(28, 10, 20),
                rgb(248, 113, 113),
                rgb(254, 202, 202),
                rgb(255, 246, 246),
            ),
        }
    } else {
        match canon {
            "shield" | "phys_immune" | "phys_dmg_reduce" => (
                rgb(18, 66, 94),
                rgb(8, 26, 44),
                rgb(125, 226, 255),
                rgb(252, 224, 128),
                rgb(255, 252, 236),
            ),
            "magic_dmg_reduce" | "matk_mdef_up" => (
                rgb(32, 48, 104),
                rgb(12, 18, 46),
                rgb(148, 198, 255),
                rgb(198, 240, 255),
                rgb(255, 250, 235),
            ),
            _ => (
                rgb(16, 76, 60),
                rgb(8, 30, 26),
                rgb(78, 234, 182),
                rgb(218, 255, 236),
                rgb(255, 246, 206),
            ),
        }
    };

    let mut img = RgbaImage::new(size, size);
    let aa = (2.6 / size as f32).max(0.025);

    for py in 0..size {
        let ny = ((py as f32 + 0.5) / size as f32) * 2.0 - 1.0;
        let ty = (ny + 1.0) * 0.5;
        for px in 0..size {
            let nx = ((px as f32 + 0.5) / size as f32) * 2.0 - 1.0;
            let box_d = sd_box(nx, ny, 0.94, 0.94, 0.24);
            let alpha = smoothstep(aa, -aa, box_d);
            if alpha <= 0.001 {
                continue;
            }
            let mut col = bg_top.lerp(bg_bot, ty);
            let r2 = nx * nx + ny * ny;
            col = add_glow(col, rim, (-r2 * 2.0).exp() * 0.24);

            // Bold high-contrast status pictogram
            col = draw_status_glyph(canon, nx, ny, aa, glyph_main, glyph_hi, rim, col);

            // Crisp color-coded outer rim
            let rim_d = (sd_box(nx, ny, 0.87, 0.87, 0.20)).abs() - 0.065;
            col = over(col, rim, smoothstep(aa, -aa, rim_d));

            let mapped = col.clamp01();
            img.set_pixel(
                px as i32,
                py as i32,
                [
                    (mapped.x * 255.0 + 0.5) as u8,
                    (mapped.y * 255.0 + 0.5) as u8,
                    (mapped.z * 255.0 + 0.5) as u8,
                    (alpha * 255.0 + 0.5) as u8,
                ],
            );
        }
    }

    img
}

pub fn canonical_status_key(key: &str) -> &'static str {
    match key {
        "seal_magic" | "seal_magic_and_shred" => "seal_magic",
        "seal_both" => "seal_both",
        "seal_artifact" => "seal_artifact",
        "seal_medicine" => "seal_medicine",
        "chaos" => "chaos",
        "burn" => "burn",
        "anti_heal" => "anti_heal",
        "def_down_major" | "pdef_down" => "def_down_major",
        "mdef_down" => "mdef_down",
        "spd_down" => "spd_down",
        "rest" => "rest",
        "shield" => "shield",
        "phys_immune" => "phys_immune",
        "magic_dmg_reduce" | "magic_immune" => "magic_dmg_reduce",
        "phys_dmg_reduce" => "phys_dmg_reduce",
        "seal_immune" => "seal_immune",
        "counter_stance" => "counter_stance",
        "spd_up" => "spd_up",
        "patk_up" | "patk_pdef_up" => "patk_pdef_up",
        "matk_up" | "matk_mdef_up" | "matk_crit_up" => "matk_mdef_up",
        "delayed_strike" => "delayed_strike",
        "med_resist" => "med_resist",
        "dazed" => "dazed",
        "poison" => "poison",
        "bleed" => "bleed",
        "stealth" => "stealth",
        "perception" => "perception",
        "bastion_oath_guard" => "bastion_oath_guard",
        "jade_aegis_reflect" => "jade_aegis_reflect",
        "wraith_countdown" => "wraith_countdown",
        "taunt" => "taunt",
        "lifesteal_chase_buff" => "lifesteal_chase_buff",
        _ => "shield",
    }
}

fn is_negative_status(canon: &str) -> bool {
    matches!(
        canon,
        "seal_magic"
            | "seal_both"
            | "seal_artifact"
            | "seal_medicine"
            | "chaos"
            | "burn"
            | "anti_heal"
            | "def_down_major"
            | "mdef_down"
            | "spd_down"
            | "rest"
            | "med_resist"
            | "dazed"
            | "poison"
            | "bleed"
            | "wraith_countdown"
            | "taunt"
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_status_glyph(
    canon: &str,
    x: f32,
    y: f32,
    aa: f32,
    main: Vec3,
    hi: Vec3,
    rim: Vec3,
    mut col: Vec3,
) -> Vec3 {
    let red = rgb(248, 72, 86);
    match canon {
        "seal_magic" => {
            // Vertical talisman strip + cinnabar bar
            let slip = sd_box(x, y, 0.24, 0.56, 0.05);
            col = paint_sdf(col, slip, aa, main, rim, 0.18, 0.45);
            let bar = sd_capsule(x, y, 0.0, -0.36, 0.0, 0.36, 0.055)
                .min(sd_capsule(x, y, -0.14, -0.12, 0.14, -0.12, 0.045));
            col = over(col, red, smoothstep(aa, -aa, bar));
            col
        }
        "seal_both" => {
            // Bold crossed lock chains
            let x1 = sd_capsule(x, y, -0.48, -0.48, 0.48, 0.48, 0.09);
            let x2 = sd_capsule(x, y, 0.48, -0.48, -0.48, 0.48, 0.09);
            let core = sd_diamond(x, y, 0.26, 0.26);
            col = paint_sdf(col, x1.min(x2), aa, main, rim, 0.18, 0.5);
            col = paint_sdf(col, core, aa, hi, rim, 0.12, 0.5);
            col
        }
        "seal_artifact" => {
            // Vase silhouette slashed with crimson ban bar
            let body = sd_circle(x, y - 0.10, 0.34).min(sd_box(x, y + 0.34, 0.16, 0.16, 0.04));
            col = paint_sdf(col, body, aa, rgb(245, 200, 102), rim, 0.14, 0.35);
            let ban = sd_capsule(x, y, -0.52, -0.52, 0.52, 0.52, 0.085);
            col = paint_sdf(col, ban, aa, red, red, 0.12, 0.55);
            col
        }
        "seal_medicine" => {
            // Pill capsule slashed with crimson ban bar
            let pill = sd_capsule(x, y, -0.22, 0.22, 0.22, -0.22, 0.22);
            col = paint_sdf(col, pill, aa, rgb(92, 232, 168), rim, 0.14, 0.35);
            let ban = sd_capsule(x, y, -0.52, -0.52, 0.52, 0.52, 0.085);
            col = paint_sdf(col, ban, aa, red, red, 0.12, 0.55);
            col
        }
        "chaos" => {
            // Hypnotic magenta swirl
            let r = (x * x + y * y).sqrt();
            let a = y.atan2(x);
            let sp = ((r * 13.0 - a * 2.0).sin().abs() - 0.32) * 0.07;
            let d = sp.max(r - 0.62);
            col = paint_sdf(col, d, aa, hi, rim, 0.18, 0.6);
            col
        }
        "burn" => {
            let f1 = sd_teardrop(x, y - 0.06, 0.36, -0.64);
            let f2 = sd_teardrop(x, y - 0.12, 0.18, -0.32);
            col = paint_sdf(col, f1, aa, main, rim, 0.22, 0.7);
            col = paint_sdf(col, f2, aa, hi, hi, 0.12, 0.6);
            col
        }
        "anti_heal" => {
            let h = sd_heart(x, y + 0.02, 0.48);
            col = paint_sdf(col, h, aa, rgb(74, 198, 148), rim, 0.14, 0.35);
            let slash = sd_capsule(x, y, -0.54, 0.54, 0.54, -0.54, 0.09);
            col = paint_sdf(col, slash, aa, red, red, 0.16, 0.7);
            col
        }
        "def_down_major" => {
            let sh = sd_shield(x, y + 0.04, 0.46, 0.52);
            col = paint_sdf(col, sh, aa, main, rim, 0.16, 0.45);
            let crack = sd_polyline(x, y, &[(-0.04, -0.40), (0.12, -0.06), (-0.12, 0.14), (0.06, 0.44)], 0.065);
            col = over(col, rgb(32, 8, 16), smoothstep(aa, -aa, crack));
            col
        }
        "mdef_down" => {
            let hex = (sd_hexagon(x, y, 0.50)).abs() - 0.08;
            let down = sd_polyline(x, y, &[(-0.24, -0.06), (0.0, 0.26), (0.24, -0.06)], 0.075);
            col = paint_sdf(col, hex, aa, rgb(192, 132, 252), rim, 0.16, 0.5);
            col = paint_sdf(col, down, aa, hi, red, 0.14, 0.6);
            col
        }
        "spd_down" => {
            let arrow = sd_capsule(x, y, 0.0, -0.48, 0.0, 0.36, 0.085)
                .min(sd_polyline(x, y, &[(-0.34, 0.10), (0.0, 0.46), (0.34, 0.10)], 0.085));
            col = paint_sdf(col, arrow, aa, rgb(138, 206, 255), rim, 0.18, 0.55);
            col
        }
        "rest" => {
            // Bold hourglass
            let top = sd_box(x, y + 0.46, 0.42, 0.07, 0.02);
            let bot = sd_box(x, y - 0.46, 0.42, 0.07, 0.02);
            let body = sd_polyline(x, y, &[(-0.34, -0.40), (0.34, 0.40)], 0.085)
                .min(sd_polyline(x, y, &[(0.34, -0.40), (-0.34, 0.40)], 0.085));
            col = paint_sdf(col, top.min(bot).min(body), aa, main, rim, 0.16, 0.55);
            col
        }
        "shield" => {
            let sh = sd_shield(x, y + 0.02, 0.50, 0.56);
            col = paint_sdf(col, sh, aa, main, rim, 0.22, 0.65);
            let inner = sd_shield(x, y + 0.02, 0.26, 0.30);
            col = over(col, hi, smoothstep(aa, -aa, inner));
            col
        }
        "phys_immune" => {
            let sh = sd_shield(x, y + 0.02, 0.52, 0.58);
            col = paint_sdf(col, sh, aa, rgb(252, 212, 92), rim, 0.24, 0.8);
            let st = sd_star(x, y, 4.0, 0.34, 0.08);
            col = paint_sdf(col, st, aa, hi, hi, 0.14, 0.75);
            col
        }
        "magic_dmg_reduce" => {
            let dome = sd_ring(x, y, 0.48, 0.085);
            let hex = sd_hexagon(x, y, 0.28);
            col = paint_sdf(col, dome, aa, main, rim, 0.20, 0.65);
            col = paint_sdf(col, hex, aa, hi, rim, 0.14, 0.55);
            col
        }
        "phys_dmg_reduce" => {
            let buckler = sd_ring(x, y, 0.46, 0.095);
            let boss = sd_circle(x, y, 0.20);
            col = paint_sdf(col, buckler.min(boss), aa, main, rim, 0.18, 0.6);
            col
        }
        "seal_immune" => {
            let ring = sd_ring(x, y, 0.48, 0.075);
            let star = sd_star(x, y, 4.0, 0.34, 0.09);
            col = paint_sdf(col, ring, aa, hi, rim, 0.18, 0.65);
            col = paint_sdf(col, star, aa, main, hi, 0.14, 0.65);
            col
        }
        "counter_stance" => {
            let (rx, ry) = rot2(x, y, -0.55);
            let (b, h) = sd_sword(rx, ry, 0.78);
            let arc = sd_crescent_arc(x, y, 0.50, 0.2, 1.3, 0.075);
            col = paint_sdf(col, b.min(h), aa, hi, rim, 0.16, 0.55);
            col = paint_sdf(col, arc, aa, rgb(252, 212, 102), rim, 0.16, 0.65);
            col
        }
        "spd_up" => {
            let up = sd_capsule(x, y, 0.0, -0.38, 0.0, 0.48, 0.085)
                .min(sd_polyline(x, y, &[(-0.36, -0.10), (0.0, -0.48), (0.36, -0.10)], 0.085));
            col = paint_sdf(col, up, aa, hi, rim, 0.20, 0.7);
            col
        }
        "patk_pdef_up" => {
            let c1 = sd_polyline(x, y + 0.14, &[(-0.38, 0.14), (0.0, -0.22), (0.38, 0.14)], 0.085);
            let c2 = sd_polyline(x, y - 0.22, &[(-0.38, 0.14), (0.0, -0.22), (0.38, 0.14)], 0.085);
            col = paint_sdf(col, c1.min(c2), aa, rgb(252, 214, 106), rim, 0.20, 0.7);
            col
        }
        "matk_mdef_up" => {
            let st = sd_star(x, y, 6.0, 0.54, 0.20);
            col = paint_sdf(col, st, aa, main, rim, 0.22, 0.75);
            let core = sd_circle(x, y, 0.14);
            col = over(col, hi, smoothstep(aa, -aa, core));
            col
        }
        "delayed_strike" => {
            let arc = sd_crescent_arc(x, y, 0.46, -0.8, 1.75, 0.10);
            let st = sd_star(x, y, 4.0, 0.30, 0.06);
            col = paint_sdf(col, arc, aa, rgb(252, 210, 96), rim, 0.20, 0.7);
            col = paint_sdf(col, st, aa, hi, hi, 0.14, 0.75);
            col
        }
        "med_resist" => {
            let pill = sd_capsule(x, y, -0.24, 0.24, 0.24, -0.24, 0.22);
            let ring = sd_ring(x, y, 0.54, 0.065);
            col = paint_sdf(col, pill, aa, main, rim, 0.16, 0.55);
            col = paint_sdf(col, ring, aa, red, red, 0.14, 0.6);
            col
        }
        other => {
            if let Some(extra) = super::statuses_extra::draw_extra_status_glyph(other, x, y, aa, main, hi, rim, col) {
                return extra;
            }
            let st = sd_star(x, y, 4.0, 0.48, 0.14);
            col = paint_sdf(col, st, aa, hi, rim, 0.18, 0.65);
            col
        }
    }
}
