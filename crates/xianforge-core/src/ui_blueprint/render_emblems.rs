//! Crisp anti-aliased procedural Guofeng emblem icons (`emblem_icon`) for Login & CreateChar UI,
//! replacing every missing-glyph `?` emoji with declarative `xianforge-core` vector rasterization.

use crate::core::palette::hex_to_rgb;
use crate::image::RgbaImage;

use super::sdf::{
    draw_aa_capsule, draw_aa_circle, draw_aa_diamond, draw_aa_ring, sd_rounded_box, to_rgba,
};
use super::{UiAssetBlueprint, UiGlyphKind};

/// Render a declarative Guofeng emblem icon (`32×32`..`64×64`) with optional medallion backing.
pub fn render_emblem_icon(bp: &UiAssetBlueprint) -> RgbaImage {
    let (w, h) = (bp.width, bp.height);
    let mut img = RgbaImage::new(w, h);
    let c_top = hex_to_rgb(&bp.palette.bg_top);
    let c_bot = hex_to_rgb(&bp.palette.bg_bot);
    let c_border = hex_to_rgb(&bp.palette.border);
    let c_hi = hex_to_rgb(&bp.palette.highlight);
    let c_acc = hex_to_rgb(&bp.palette.accent);
    let s = w.min(h) as f32;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    // Optional rounded jade-gold badge backing when alpha > 0
    if bp.alpha > 0 {
        let rad = bp.radius.min(s * 0.48);
        for y in 0..h {
            let ty = y as f32 / (h as f32 - 1.0).max(1.0);
            for x in 0..w {
                let px = x as f32 + 0.5 - cx;
                let py = y as f32 + 0.5 - cy;
                let d = sd_rounded_box(px, py, w as f32 * 0.5 - 1.0, h as f32 * 0.5 - 1.0, rad);
                if d > 0.8 {
                    continue;
                }
                let aa = (0.75 - d).clamp(0.0, 1.0);
                let col = if d > -2.0 {
                    c_hi.lerp(c_border, ty)
                } else {
                    c_top.lerp(c_bot, ty)
                };
                let a = (aa * if d > -2.0 { 255.0 } else { bp.alpha as f32 }).round() as u8;
                img.set_pixel(x as i32, y as i32, to_rgba(col, a));
            }
        }
    }

    let hi = to_rgba(c_hi, 255);
    let mid = to_rgba(c_border, 240);
    let acc = to_rgba(c_acc, 245);
    let stroke = (s * 0.068).clamp(1.2, 2.8);

    match bp.ornaments.glyph {
        UiGlyphKind::SwordCrest => {
            // Xianxia spirit-sword rising through a celestial diamond seal
            draw_aa_ring(&mut img, cx, cy, s * 0.34, stroke * 0.55, mid);
            draw_aa_capsule(&mut img, cx, cy - s * 0.34, cx, cy + s * 0.24, stroke * 0.95, hi);
            draw_aa_diamond(&mut img, cx, cy - s * 0.32, s * 0.08, s * 0.12, hi);
            // Cross-guard wings & pommel jade gem
            draw_aa_capsule(
                &mut img,
                cx - s * 0.22,
                cy + s * 0.08,
                cx + s * 0.22,
                cy + s * 0.08,
                stroke * 0.85,
                mid,
            );
            draw_aa_diamond(&mut img, cx, cy + s * 0.08, s * 0.09, s * 0.09, acc);
            draw_aa_circle(&mut img, cx, cy + s * 0.29, s * 0.065, hi);
        }
        UiGlyphKind::Dice => {
            // Carved jade-gold divination die with 5 luminous pips
            let box_r = s * 0.27;
            for y in 0..h {
                for x in 0..w {
                    let px = x as f32 + 0.5 - cx;
                    let py = y as f32 + 0.5 - cy;
                    let d = sd_rounded_box(px, py, box_r, box_r, s * 0.09);
                    if d <= 0.6 && d >= -stroke * 1.15 {
                        let cov = (0.75 - d.abs().min(0.6)).clamp(0.0, 1.0);
                        img.blend_pixel(x as i32, y as i32, [hi[0], hi[1], hi[2], (cov * 245.0) as u8]);
                    }
                }
            }
            let off = s * 0.135;
            let pr = (s * 0.055).clamp(1.3, 2.4);
            draw_aa_circle(&mut img, cx, cy, pr * 1.15, acc);
            for (dx, dy) in [(-off, -off), (off, -off), (-off, off), (off, off)] {
                draw_aa_circle(&mut img, cx + dx, cy + dy, pr, hi);
            }
        }
        UiGlyphKind::Reset => {
            // 270-degree circular return arc + crisp arrowhead
            let r = s * 0.27;
            let steps = 28usize;
            for i in 0..steps {
                let a0 = -2.35 + (i as f32 / steps as f32) * 4.55;
                let a1 = -2.35 + ((i + 1) as f32 / steps as f32) * 4.55;
                draw_aa_capsule(
                    &mut img,
                    cx + r * a0.cos(),
                    cy + r * a0.sin(),
                    cx + r * a1.cos(),
                    cy + r * a1.sin(),
                    stroke * 0.78,
                    hi,
                );
            }
            let tip_x = cx + r * (-2.35f32).cos();
            let tip_y = cy + r * (-2.35f32).sin();
            draw_aa_capsule(&mut img, tip_x, tip_y, tip_x + s * 0.14, tip_y - s * 0.02, stroke * 0.8, acc);
            draw_aa_capsule(&mut img, tip_x, tip_y, tip_x + s * 0.02, tip_y + s * 0.14, stroke * 0.8, acc);
        }
        UiGlyphKind::Rotate => {
            // Turntable compass ring + horizontal orbit arrow
            draw_aa_ring(&mut img, cx, cy, s * 0.27, stroke * 0.65, mid);
            draw_aa_diamond(&mut img, cx, cy, s * 0.10, s * 0.10, acc);
            draw_aa_capsule(&mut img, cx - s * 0.30, cy, cx - s * 0.18, cy - s * 0.10, stroke * 0.75, hi);
            draw_aa_capsule(&mut img, cx - s * 0.30, cy, cx - s * 0.18, cy + s * 0.10, stroke * 0.75, hi);
            draw_aa_capsule(&mut img, cx + s * 0.30, cy, cx + s * 0.18, cy - s * 0.10, stroke * 0.75, hi);
            draw_aa_capsule(&mut img, cx + s * 0.30, cy, cx + s * 0.18, cy + s * 0.10, stroke * 0.75, hi);
        }
        UiGlyphKind::Male => {
            // Crisp Jianxia Mars circle + diagonal spearhead
            let r = s * 0.20;
            let ocx = cx - s * 0.06;
            let ocy = cy + s * 0.07;
            draw_aa_ring(&mut img, ocx, ocy, r, stroke * 0.82, hi);
            let sx = ocx + r * 0.72;
            let sy = ocy - r * 0.72;
            let tx = cx + s * 0.27;
            let ty = cy - s * 0.27;
            draw_aa_capsule(&mut img, sx, sy, tx, ty, stroke * 0.82, acc);
            draw_aa_capsule(&mut img, tx, ty, tx - s * 0.14, ty + s * 0.01, stroke * 0.82, acc);
            draw_aa_capsule(&mut img, tx, ty, tx - s * 0.01, ty + s * 0.14, stroke * 0.82, acc);
        }
        UiGlyphKind::Female => {
            // Crisp Venus circle + lotus-cross hairpin stem
            let r = s * 0.19;
            let ocy = cy - s * 0.10;
            draw_aa_ring(&mut img, cx, ocy, r, stroke * 0.82, hi);
            draw_aa_capsule(&mut img, cx, ocy + r, cx, cy + s * 0.31, stroke * 0.82, acc);
            draw_aa_capsule(
                &mut img,
                cx - s * 0.13,
                cy + s * 0.20,
                cx + s * 0.13,
                cy + s * 0.20,
                stroke * 0.82,
                acc,
            );
        }
        UiGlyphKind::BackArrow => {
            // Carved return chevron + tail bar
            draw_aa_capsule(&mut img, cx - s * 0.24, cy, cx + s * 0.24, cy, stroke * 0.85, hi);
            draw_aa_capsule(&mut img, cx - s * 0.24, cy, cx - s * 0.04, cy - s * 0.18, stroke * 0.85, acc);
            draw_aa_capsule(&mut img, cx - s * 0.24, cy, cx - s * 0.04, cy + s * 0.18, stroke * 0.85, acc);
        }
        UiGlyphKind::Lotus => {
            // Three-petal Xianxia spirit lotus
            draw_aa_diamond(&mut img, cx, cy - s * 0.04, s * 0.11, s * 0.26, hi);
            draw_aa_diamond(&mut img, cx - s * 0.17, cy + s * 0.08, s * 0.14, s * 0.11, acc);
            draw_aa_diamond(&mut img, cx + s * 0.17, cy + s * 0.08, s * 0.14, s * 0.11, acc);
            draw_aa_capsule(&mut img, cx - s * 0.22, cy + s * 0.24, cx + s * 0.22, cy + s * 0.24, stroke * 0.75, mid);
        }
        UiGlyphKind::EyeOpen => {
            draw_aa_diamond(&mut img, cx, cy, s * 0.32, s * 0.17, mid);
            draw_aa_circle(&mut img, cx, cy, s * 0.12, hi);
            draw_aa_circle(&mut img, cx, cy, s * 0.055, acc);
        }
        UiGlyphKind::EyeClosed => {
            draw_aa_diamond(&mut img, cx, cy, s * 0.30, s * 0.14, mid);
            draw_aa_capsule(&mut img, cx - s * 0.25, cy + s * 0.20, cx + s * 0.25, cy - s * 0.20, stroke * 0.85, hi);
        }
        UiGlyphKind::Spark | UiGlyphKind::None => {
            draw_aa_diamond(&mut img, cx, cy, s * 0.09, s * 0.30, hi);
            draw_aa_diamond(&mut img, cx, cy, s * 0.30, s * 0.09, hi);
            draw_aa_circle(&mut img, cx, cy, s * 0.075, acc);
        }
    }
    img
}
