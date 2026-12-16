//! Three-tier carved Guofeng plaque frames & trigger micro-seals for Summoned Beast skill icons:
//! - Low (`低阶`): Celadon Jade rounded tablet (`青玉玉简`) with recessed groove & 4 silver-jade pins
//! - High (`高阶`): Amethyst-Gold bevelled octagonal plaque (`紫金浮雕牌`) with top spirit-pearl crown
//! - Special (`特技`): Imperial Gilt double-medallion seal (`鎏金龙纹御印`) with 8 crown pearls
//!
//! Pure functional analytic SDF rendering (zero external assets, WASM & Native identical).

use std::f32::consts::TAU;

use crate::core::math3d::Vec3;

use super::pet_palette::{PetSkillIconTier, PetSkillIconTrigger};
use super::sdf::{
    add_glow, over, rgb, sd_box, sd_circle, sd_diamond, sd_octagon, sd_ring, sd_star, smoothstep,
};

/// Apply natural top-left lacquer glaze sheen + soft corner ink vignette prior to border carving.
#[inline]
pub(super) fn apply_pet_lacquer_finish(nx: f32, ny: f32, col: Vec3) -> Vec3 {
    let vig = (1.0 - 0.26 * (nx * nx + ny * ny)).clamp(0.62, 1.0);
    let mut out = col * vig;
    let glint = smoothstep(0.45, -0.78, nx * 0.52 + ny * 0.85) * 0.085;
    out = add_glow(out, rgb(255, 250, 236), glint);
    out
}

/// Apply the 3-tier sculpted Guofeng border + top-right trigger micro-seal, returning `(rgb, alpha)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_pet_badge_frame(
    x: f32,
    y: f32,
    r: f32,
    ang: f32,
    aa: f32,
    tier: PetSkillIconTier,
    trigger: PetSkillIconTrigger,
    col: Vec3,
) -> (Vec3, f32) {
    let (mut out, alpha) = match tier {
        PetSkillIconTier::Low => frame_low_jade_tablet(x, y, aa, col),
        PetSkillIconTier::High => frame_high_amethyst_gilt(x, y, aa, col),
        PetSkillIconTier::Special => frame_special_imperial_seal(x, y, r, ang, aa, col),
    };
    if alpha <= 0.001 {
        return (Vec3::ZERO, 0.0);
    }
    out = paint_trigger_micro_seal(x, y, aa, trigger, tier, out);
    (out, alpha)
}

/// Low tier (`低阶`): Celadon Jade rounded square tablet with antique bronze hairline & 4 corner rivets.
fn frame_low_jade_tablet(x: f32, y: f32, aa: f32, mut col: Vec3) -> (Vec3, f32) {
    let outer_d = sd_box(x, y, 0.96, 0.96, 0.17);
    let alpha = smoothstep(aa, -aa, outer_d);
    if alpha <= 0.001 {
        return (Vec3::ZERO, 0.0);
    }

    let groove = sd_box(x, y, 0.86, 0.86, 0.11).abs() - 0.018;
    col = over(col, rgb(10, 16, 22), smoothstep(aa, -aa, groove) * 0.84);

    let rim = sd_box(x, y, 0.915, 0.915, 0.14).abs() - 0.036;
    let sheen = ((x * 0.55 - y * 0.82) * 0.5 + 0.5).clamp(0.0, 1.0);
    let rim_col = rgb(62, 134, 126).lerp(rgb(168, 232, 214), sheen.powf(0.9));
    col = over(col, rim_col, smoothstep(aa, -aa, rim));

    let hair = sd_box(x, y, 0.885, 0.885, 0.12).abs() - 0.007;
    col = over(col, rgb(212, 246, 234), smoothstep(aa, -aa, hair) * 0.72);

    for &(cx, cy) in &[(-0.79, -0.79), (0.79, -0.79), (-0.79, 0.79), (0.79, 0.79)] {
        let pin = sd_circle(x - cx, y - cy, 0.044);
        col = over(col, rgb(198, 240, 228), smoothstep(aa, -aa, pin) * 0.88);
    }

    (col, alpha)
}

/// High tier (`高阶`): Sculpted amethyst-gold bevelled octagonal plaque with top spirit-pearl crown.
fn frame_high_amethyst_gilt(x: f32, y: f32, aa: f32, mut col: Vec3) -> (Vec3, f32) {
    let outer_d = sd_octagon(x, y, 0.965);
    let alpha = smoothstep(aa, -aa, outer_d);
    if alpha <= 0.001 {
        return (Vec3::ZERO, 0.0);
    }

    let groove = sd_octagon(x, y, 0.845).abs() - 0.022;
    col = over(col, rgb(16, 10, 28), smoothstep(aa, -aa, groove) * 0.88);

    let rim = sd_octagon(x, y, 0.91).abs() - 0.042;
    let sheen = ((x * 0.62 - y * 0.78) * 0.5 + 0.5).clamp(0.0, 1.0);
    let rim_col = rgb(148, 96, 214).lerp(rgb(252, 216, 138), sheen.powf(0.82));
    col = over(col, rim_col, smoothstep(aa, -aa, rim));

    let hair = sd_octagon(x, y, 0.875).abs() - 0.010;
    col = over(col, rgb(255, 234, 174), smoothstep(aa, -aa, hair) * 0.86);

    for &(cx, cy) in &[(0.0, 0.89), (-0.89, 0.0), (0.89, 0.0)] {
        let clasp = sd_diamond(x - cx, y - cy, 0.068, 0.068);
        col = over(col, rgb(255, 232, 168), smoothstep(aa, -aa, clasp) * 0.94);
    }

    let crown_bg = sd_diamond(x, y + 0.875, 0.13, 0.09);
    col = over(col, rgb(244, 198, 104), smoothstep(aa, -aa, crown_bg));
    let pearl = sd_circle(x, y + 0.875, 0.056);
    col = add_glow(col, rgb(216, 148, 255), (-pearl.max(0.0) / 0.11).exp() * 0.45);
    col = over(col, rgb(246, 212, 255), smoothstep(aa, -aa, pearl));

    (col, alpha)
}

/// Special tier (`稀世特技`): Imperial gilt ornate double medallion with 8 radiant studs & Bagua rim.
fn frame_special_imperial_seal(
    x: f32,
    y: f32,
    r: f32,
    ang: f32,
    aa: f32,
    mut col: Vec3,
) -> (Vec3, f32) {
    let lobe = (ang * 8.0).cos() * 0.018;
    let outer_d = r - (0.955 + lobe);
    let alpha = smoothstep(aa, -aa, outer_d);
    if alpha <= 0.001 {
        return (Vec3::ZERO, 0.0);
    }

    let moat = (r - 0.825).abs() - 0.028;
    col = over(col, rgb(34, 12, 10), smoothstep(aa, -aa, moat) * 0.90);

    let rim = (r - 0.905).abs() - 0.048;
    let sheen = ((x * 0.65 - y * 0.76) * 0.5 + 0.5).clamp(0.0, 1.0);
    let gold_col = rgb(196, 128, 36).lerp(rgb(255, 240, 178), sheen.powf(0.78));
    col = over(col, gold_col, smoothstep(aa, -aa, rim));

    let inner_wire = sd_ring(x, y, 0.852, 0.010);
    col = over(col, rgb(255, 246, 206), smoothstep(aa, -aa, inner_wire) * 0.90);

    let step = TAU / 8.0;
    let nearest = (ang / step).round() * step;
    let bx = nearest.cos() * 0.905;
    let by = nearest.sin() * 0.905;
    let bead_d = sd_circle(x - bx, y - by, 0.046);
    col = over(col, rgb(255, 248, 218), smoothstep(aa, -aa, bead_d));
    let bead_core = sd_circle(x - bx, y - by, 0.024);
    col = over(col, rgb(246, 98, 62), smoothstep(aa, -aa, bead_core) * 0.75);

    let apex = sd_star(x, y + 0.89, 4.0, 0.115, 0.038);
    col = add_glow(col, rgb(255, 220, 118), (-apex.max(0.0) / 0.10).exp() * 0.55);
    col = over(col, rgb(255, 250, 224), smoothstep(aa, -aa, apex));

    (col, alpha)
}

/// Top-right carved micro-seal distinguishing Active / OnMedicine / OnDeath triggers cleanly.
fn paint_trigger_micro_seal(
    x: f32,
    y: f32,
    aa: f32,
    trigger: PetSkillIconTrigger,
    tier: PetSkillIconTier,
    mut col: Vec3,
) -> Vec3 {
    if trigger == PetSkillIconTrigger::Passive {
        return col;
    }
    let (cx, cy) = match tier {
        PetSkillIconTier::Special => (0.55, -0.55),
        PetSkillIconTier::High => (0.52, -0.52),
        PetSkillIconTier::Low => (0.62, -0.62),
    };
    let lx = x - cx;
    let ly = y - cy;
    let disc = sd_circle(lx, ly, 0.150);
    let ring = sd_ring(lx, ly, 0.150, 0.018);
    let (bg, fg, rim) = match trigger {
        PetSkillIconTrigger::Active => (rgb(62, 18, 16), rgb(255, 232, 152), rgb(248, 162, 72)),
        PetSkillIconTrigger::OnMedicine => (rgb(14, 52, 42), rgb(164, 252, 220), rgb(96, 224, 182)),
        PetSkillIconTrigger::OnDeath => (rgb(56, 16, 28), rgb(255, 162, 108), rgb(244, 88, 74)),
        PetSkillIconTrigger::Passive => unreachable!(),
    };
    col = over(col, bg, smoothstep(aa, -aa, disc) * 0.92);
    col = over(col, rim, smoothstep(aa, -aa, ring));
    let glyph = match trigger {
        PetSkillIconTrigger::Active => sd_star(lx, ly, 4.0, 0.11, 0.032),
        PetSkillIconTrigger::OnMedicine => {
            sd_circle(lx, ly + 0.02, 0.06).min(sd_circle(lx, ly - 0.055, 0.038))
        }
        PetSkillIconTrigger::OnDeath => sd_diamond(lx, ly, 0.065, 0.095),
        PetSkillIconTrigger::Passive => 1.0,
    };
    col = over(col, fg, smoothstep(aa, -aa, glyph));
    col
}
