//! 10 Extended Battle Status Micro-Icons (`dazed`, `poison`, `bleed`, `stealth`, `perception`,
//! `bastion_oath_guard`, `jade_aegis_reflect`, `wraith_countdown`, `taunt`, `lifesteal_chase_buff`).

use crate::core::math3d::Vec3;

use super::sdf::{
    over, paint_sdf, rgb, rot2, sd_box, sd_capsule, sd_circle, sd_crescent_arc, sd_diamond,
    sd_hexagon, sd_polyline, sd_ring, sd_shield, sd_star, sd_teardrop, smoothstep,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_extra_status_glyph(
    canon: &str,
    x: f32,
    y: f32,
    aa: f32,
    main: Vec3,
    hi: Vec3,
    rim: Vec3,
    mut col: Vec3,
) -> Option<Vec3> {
    let red = rgb(248, 72, 86);
    match canon {
        "dazed" => {
            let orbit = sd_ring(x, y, 0.44, 0.055);
            let s1 = sd_star(x - 0.28, y + 0.14, 4.0, 0.22, 0.06);
            let s2 = sd_star(x + 0.26, y - 0.16, 4.0, 0.22, 0.06);
            col = paint_sdf(col, orbit, aa, main, rim, 0.16, 0.55);
            col = paint_sdf(col, s1.min(s2), aa, hi, rim, 0.16, 0.75);
        }
        "poison" => {
            let drop = sd_teardrop(x, y - 0.08, 0.32, -0.56);
            let b1 = sd_circle(x - 0.34, y - 0.26, 0.11);
            let b2 = sd_circle(x + 0.34, y - 0.12, 0.09);
            col = paint_sdf(col, drop, aa, rgb(92, 236, 98), rim, 0.20, 0.65);
            col = paint_sdf(col, b1.min(b2), aa, rgb(192, 120, 255), hi, 0.14, 0.6);
        }
        "bleed" => {
            let d1 = sd_teardrop(x - 0.12, y - 0.04, 0.28, -0.52);
            let d2 = sd_teardrop(x + 0.24, y + 0.14, 0.16, -0.30);
            col = paint_sdf(col, d1.min(d2), aa, red, rgb(255, 130, 140), 0.20, 0.7);
        }
        "stealth" => {
            // Ethereal phantom crescent veil + shadowy eye slit
            let crescent = sd_crescent_arc(x, y, 0.46, -1.35, 1.35, 0.11);
            let eye = sd_diamond(x - 0.04, y, 0.24, 0.11);
            col = paint_sdf(col, crescent, aa, rgb(110, 206, 255), rim, 0.22, 0.72);
            col = paint_sdf(col, eye, aa, hi, rim, 0.14, 0.65);
        }
        "perception" => {
            // Heavenly golden eye piercing stealth
            let outer = sd_diamond(x, y, 0.56, 0.30);
            let iris = sd_circle(x, y, 0.19);
            let pupil = sd_star(x, y, 4.0, 0.12, 0.04);
            col = paint_sdf(col, outer, aa, rgb(252, 212, 92), rim, 0.20, 0.72);
            col = over(col, rgb(32, 84, 148), smoothstep(aa, -aa, iris));
            col = paint_sdf(col, pupil, aa, hi, hi, 0.12, 0.8);
        }
        "bastion_oath_guard" => {
            let sh = sd_shield(x, y + 0.04, 0.48, 0.54);
            let crown = sd_ring(x, y + 0.42, 0.22, 0.055);
            col = paint_sdf(col, sh, aa, rgb(252, 214, 96), rim, 0.22, 0.75);
            col = paint_sdf(col, crown, aa, hi, rim, 0.14, 0.65);
        }
        "jade_aegis_reflect" => {
            let hex = sd_hexagon(x, y, 0.50);
            let inner = (sd_hexagon(x, y, 0.30)).abs() - 0.055;
            let refl = sd_polyline(x, y, &[(-0.22, 0.12), (0.0, -0.16), (0.22, 0.12)], 0.065);
            col = paint_sdf(col, hex, aa, rgb(48, 224, 184), rim, 0.20, 0.68);
            col = paint_sdf(col, inner.min(refl), aa, hi, hi, 0.14, 0.72);
        }
        "wraith_countdown" => {
            let flame = sd_teardrop(x, y - 0.04, 0.38, -0.60);
            let bar = sd_box(x, y + 0.04, 0.18, 0.055, 0.02)
                .min(sd_capsule(x, y, 0.0, -0.20, 0.0, 0.26, 0.055));
            col = paint_sdf(col, flame, aa, rgb(166, 98, 255), rgb(110, 228, 255), 0.24, 0.78);
            col = over(col, hi, smoothstep(aa, -aa, bar));
        }
        "taunt" => {
            let ring = sd_ring(x, y, 0.46, 0.075);
            let h = sd_capsule(x, y, -0.56, 0.0, 0.56, 0.0, 0.065);
            let v = sd_capsule(x, y, 0.0, -0.56, 0.0, 0.56, 0.065);
            col = paint_sdf(col, ring.min(h).min(v), aa, red, rgb(255, 198, 120), 0.20, 0.72);
        }
        "lifesteal_chase_buff" => {
            let (rx, ry) = rot2(x, y, 0.35);
            let arc = sd_crescent_arc(rx, ry, 0.46, -1.2, 1.4, 0.12);
            let fang = sd_teardrop(x + 0.14, y - 0.06, 0.18, -0.34);
            col = paint_sdf(col, arc, aa, red, rgb(255, 180, 96), 0.20, 0.72);
            col = paint_sdf(col, fang, aa, hi, red, 0.14, 0.70);
        }
        _ => return None,
    }
    Some(col)
}
