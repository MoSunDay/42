//! High-craft pure-Rust Guofeng 9-Slice panel, plaque, button, input, and divider rasterizers.
//! Every pixel is deterministically synthesized from declarative [`UiAssetBlueprint`] parameters.

use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::image::RgbaImage;

use super::sdf::{
    draw_aa_capsule, draw_aa_circle, draw_aa_diamond, draw_aa_ring, sd_rounded_box, to_rgba,
};
use super::UiAssetBlueprint;

/// Subtle deterministic silk-scroll weave modulation (keeps 9-slice interiors crisp & rich).
#[inline]
fn silk_grain(x: u32, y: u32) -> f32 {
    let v = ((x as f32 * 0.45).sin() * (y as f32 * 0.45).cos()) * 0.012;
    v + if (x + y).is_multiple_of(4) { 0.008 } else { 0.0 }
}

/// Render a Guofeng 9-slice carved dark-ink & gilt-jade frame with optional Ruyi cloud brackets.
pub fn render_panel_9slice(bp: &UiAssetBlueprint) -> RgbaImage {
    let (w, h) = (bp.width, bp.height);
    let mut img = RgbaImage::new(w, h);
    let c_top = hex_to_rgb(&bp.palette.bg_top);
    let c_bot = hex_to_rgb(&bp.palette.bg_bot);
    let c_border = hex_to_rgb(&bp.palette.border);
    let c_hi = hex_to_rgb(&bp.palette.highlight);
    let c_rim = hex_to_rgb(&bp.palette.inner_rim);
    let c_acc = hex_to_rgb(&bp.palette.accent);
    let fw = w as f32;
    let fh = h as f32;
    let rad = bp.radius.min(fw * 0.4).min(fh * 0.4);

    for y in 0..h {
        let ty = y as f32 / (fh - 1.0).max(1.0);
        let base_fill = c_top.lerp(c_bot, ty);
        for x in 0..w {
            let px = x as f32 + 0.5 - fw * 0.5;
            let py = y as f32 + 0.5 - fh * 0.5;
            let dist = sd_rounded_box(px, py, fw * 0.5 - 1.5, fh * 0.5 - 1.5, rad);
            if dist > 1.5 {
                continue;
            }
            if dist > 0.2 {
                // Soft outer dark drop-halo
                let shadow_a = ((1.5 - dist) / 1.3).clamp(0.0, 1.0) * 110.0;
                img.set_pixel(x as i32, y as i32, [4, 6, 12, shadow_a.round() as u8]);
                continue;
            }
            let aa = (0.6 - dist).clamp(0.0, 1.0);
            let (col, base_a) = if dist > -1.3 {
                (Vec3::new(0.04, 0.05, 0.09), 255.0)
            } else if dist > -3.4 {
                // Beveled outer gilt border (brighter at top, deeper bronze at bottom)
                (c_hi.lerp(c_border, (ty * 0.85 + 0.15).clamp(0.0, 1.0)), 255.0)
            } else if bp.ornaments.double_gilt_rim && dist > -5.2 {
                (c_rim, 252.0)
            } else if bp.ornaments.double_gilt_rim && dist > -6.4 {
                (c_hi.lerp(c_border, 0.45), 245.0)
            } else {
                let g = silk_grain(x, y);
                let mut f = base_fill + Vec3::new(g, g, g);
                if bp.ornaments.top_specular_sheen && ty < 0.24 {
                    let s = (1.0 - ty / 0.24).powi(2) * 0.10;
                    f = f + Vec3::new(s * 1.1, s * 0.96, s * 0.72);
                }
                if bp.ornaments.inner_scroll_glow {
                    let radial = ((px / (fw * 0.5)).powi(2) + (py / (fh * 0.5)).powi(2)).sqrt();
                    let glow = (1.0 - radial).clamp(0.0, 1.0) * 0.07;
                    f = f + c_acc * glow;
                }
                (f.clamp01(), bp.alpha as f32)
            };
            img.set_pixel(x as i32, y as i32, to_rgba(col, (aa * base_a).round() as u8));
        }
    }

    if bp.ornaments.corner_cloud_scroll && w >= 64 && h >= 48 {
        draw_ruyi_corner_brackets(&mut img, c_border, c_hi, c_acc, bp.ornaments.jade_studs);
    }
    img
}

fn draw_ruyi_corner_brackets(
    img: &mut RgbaImage,
    c_border: Vec3,
    c_hi: Vec3,
    c_acc: Vec3,
    jade_studs: bool,
) {
    let w = img.width as f32;
    let h = img.height as f32;
    let arm = (w.min(h) * 0.17).clamp(10.0, 18.0);
    let pad = 7.5f32;
    let gold_hi = to_rgba(c_hi, 238);
    let gold_mid = to_rgba(c_border, 225);
    let jade = to_rgba(c_acc, 240);

    for &(sx, sy) in &[(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let ox = if sx < 0.0 { pad } else { w - pad };
        let oy = if sy < 0.0 { pad } else { h - pad };
        let dx = -sx;
        let dy = -sy;
        // L-shaped gilt cloud bracket + inner curl
        draw_aa_capsule(img, ox, oy, ox + dx * arm, oy, 1.25, gold_hi);
        draw_aa_capsule(img, ox, oy, ox, oy + dy * arm, 1.25, gold_hi);
        draw_aa_capsule(
            img,
            ox + dx * (arm * 0.55),
            oy + dy * 3.5,
            ox + dx * (arm * 0.92),
            oy + dy * 3.5,
            0.95,
            gold_mid,
        );
        draw_aa_capsule(
            img,
            ox + dx * 3.5,
            oy + dy * (arm * 0.55),
            ox + dx * 3.5,
            oy + dy * (arm * 0.92),
            0.95,
            gold_mid,
        );
        // Ruyi curl knot at inner corner elbow
        draw_aa_ring(img, ox + dx * 4.5, oy + dy * 4.5, 2.3, 0.75, gold_hi);
        if jade_studs {
            draw_aa_diamond(img, ox + dx * 1.2, oy + dy * 1.2, 2.8, 2.8, jade);
            draw_aa_circle(img, ox + dx * 1.2, oy + dy * 1.2, 1.1, gold_hi);
        }
    }
}

/// Render an imperial Guofeng signboard plaque banner (`《仙盟斩道》` Login Header Crest).
pub fn render_plaque_banner(bp: &UiAssetBlueprint) -> RgbaImage {
    let (w, h) = (bp.width, bp.height);
    let mut img = RgbaImage::new(w, h);
    let c_top = hex_to_rgb(&bp.palette.bg_top);
    let c_bot = hex_to_rgb(&bp.palette.bg_bot);
    let c_border = hex_to_rgb(&bp.palette.border);
    let c_hi = hex_to_rgb(&bp.palette.highlight);
    let c_acc = hex_to_rgb(&bp.palette.accent);
    let fw = w as f32;
    let fh = h as f32;

    for y in 0..h {
        let ty = y as f32 / (fh - 1.0).max(1.0);
        for x in 0..w {
            let px = x as f32 + 0.5 - fw * 0.5;
            let py = y as f32 + 0.5 - fh * 0.5;
            // Subtle imperial upturned eaves arch along top edge + stepped side shoulders
            let nx = (px / (fw * 0.5)).abs();
            let arch_lift = (nx * nx) * 3.2;
            let shoulder_pinch = if nx > 0.78 { ((nx - 0.78) / 0.22) * 5.0 } else { 0.0 };
            let local_hh = (fh * 0.5 - 3.5 - shoulder_pinch).max(10.0);
            let dist = sd_rounded_box(px, py + arch_lift * 0.35, fw * 0.5 - 4.0, local_hh, bp.radius.min(14.0));
            if dist > 1.2 {
                continue;
            }
            let aa = (0.8 - dist).clamp(0.0, 1.0);
            let col = if dist > -1.2 {
                Vec3::new(0.04, 0.05, 0.09)
            } else if dist > -3.6 {
                c_hi.lerp(c_border, ty * 0.8 + 0.1)
            } else if dist > -5.0 {
                c_border * 0.45
            } else if dist > -6.2 {
                c_hi
            } else {
                let radial = ((px / (fw * 0.38)).powi(2) + (py / (fh * 0.55)).powi(2)).sqrt();
                let lantern = (1.0 - radial).clamp(0.0, 1.0).powi(2) * 0.22;
                let g = silk_grain(x, y);
                let base = c_top.lerp(c_bot, ty) + c_border * lantern + Vec3::new(g, g, g);
                base.clamp01()
            };
            let a = (aa * if dist > -6.2 { 255.0 } else { bp.alpha as f32 }).round() as u8;
            img.set_pixel(x as i32, y as i32, to_rgba(col, a));
        }
    }

    let gold_hi = to_rgba(c_hi, 245);
    let gold_mid = to_rgba(c_border, 220);
    let jade = to_rgba(c_acc, 240);
    let cy = fh * 0.5;
    // Top center lotus-crest finial & flanking cloud-scroll knots
    draw_aa_diamond(&mut img, fw * 0.5, 6.5, 9.0, 4.2, gold_hi);
    draw_aa_diamond(&mut img, fw * 0.5, 6.5, 4.2, 2.2, jade);
    draw_aa_diamond(&mut img, fw * 0.5, fh - 6.5, 7.0, 3.0, gold_mid);

    for side in [-1.0f32, 1.0f32] {
        let kx = fw * 0.5 + side * (fw * 0.40);
        draw_aa_ring(&mut img, kx, cy, 6.0, 1.3, gold_hi);
        draw_aa_diamond(&mut img, kx, cy, 3.6, 3.6, jade);
        draw_aa_capsule(&mut img, kx - side * 8.0, cy - 6.0, kx - side * 16.0, cy - 6.0, 1.0, gold_mid);
        draw_aa_capsule(&mut img, kx - side * 8.0, cy + 6.0, kx - side * 16.0, cy + 6.0, 1.0, gold_mid);
    }
    img
}

/// Render a Guofeng 9-slice gilded CTA or celadon-jade secondary button with silk sheen & rivets.
pub fn render_button_9slice(bp: &UiAssetBlueprint) -> RgbaImage {
    let (w, h) = (bp.width, bp.height);
    let mut img = RgbaImage::new(w, h);
    let c_top = hex_to_rgb(&bp.palette.bg_top);
    let c_bot = hex_to_rgb(&bp.palette.bg_bot);
    let c_border = hex_to_rgb(&bp.palette.border);
    let c_hi = hex_to_rgb(&bp.palette.highlight);
    let c_acc = hex_to_rgb(&bp.palette.accent);
    let fw = w as f32;
    let fh = h as f32;
    let rad = bp.radius.min(fh * 0.45);

    for y in 0..h {
        let ty = y as f32 / (fh - 1.0).max(1.0);
        for x in 0..w {
            let px = x as f32 + 0.5 - fw * 0.5;
            let py = y as f32 + 0.5 - fh * 0.5;
            let dist = sd_rounded_box(px, py, fw * 0.5 - 1.0, fh * 0.5 - 1.0, rad);
            if dist > 1.0 {
                continue;
            }
            let aa = (0.75 - dist).clamp(0.0, 1.0);
            let col = if dist > -1.0 {
                Vec3::new(0.04, 0.04, 0.07)
            } else if dist > -2.6 {
                c_hi.lerp(c_border, (ty * 1.1).clamp(0.0, 1.0))
            } else if bp.ornaments.double_gilt_rim && dist > -3.8 {
                c_border * 0.45
            } else {
                let mut fill = c_top.lerp(c_bot, ty);
                if bp.ornaments.top_specular_sheen && ty < 0.44 {
                    let s = (1.0 - ty / 0.44).powi(2) * 0.20;
                    fill = fill + Vec3::new(s, s * 0.94, s * 0.78);
                }
                if ty > 0.80 {
                    let rim_up = ((ty - 0.80) / 0.20) * 0.12;
                    fill = fill + c_acc * rim_up;
                }
                fill.clamp01()
            };
            let a = (aa * if dist > -3.8 { 255.0 } else { bp.alpha as f32 }).round() as u8;
            img.set_pixel(x as i32, y as i32, to_rgba(col, a));
        }
    }

    if bp.ornaments.side_rivets && w >= 48 {
        let hi = to_rgba(c_hi, 240);
        let acc = to_rgba(c_acc, 230);
        let cy = fh * 0.5;
        for rx in [9.5f32, fw - 9.5f32] {
            draw_aa_diamond(&mut img, rx, cy, 3.2, 3.2, hi);
            draw_aa_circle(&mut img, rx, cy, 1.1, acc);
        }
    }
    img
}

/// Render a recessed carved inkstone input-box 9-slice (normal & golden-focused variants).
pub fn render_input_9slice(bp: &UiAssetBlueprint) -> RgbaImage {
    let (w, h) = (bp.width, bp.height);
    let mut img = RgbaImage::new(w, h);
    let c_top = hex_to_rgb(&bp.palette.bg_top);
    let c_bot = hex_to_rgb(&bp.palette.bg_bot);
    let c_border = hex_to_rgb(&bp.palette.border);
    let c_hi = hex_to_rgb(&bp.palette.highlight);
    let fw = w as f32;
    let fh = h as f32;
    let rad = bp.radius.min(fh * 0.42);

    for y in 0..h {
        let ty = y as f32 / (fh - 1.0).max(1.0);
        for x in 0..w {
            let px = x as f32 + 0.5 - fw * 0.5;
            let py = y as f32 + 0.5 - fh * 0.5;
            let dist = sd_rounded_box(px, py, fw * 0.5 - 1.0, fh * 0.5 - 1.0, rad);
            if dist > 0.9 {
                continue;
            }
            let aa = (0.75 - dist).clamp(0.0, 1.0);
            let col = if dist > -1.9 {
                c_border.lerp(c_hi, if ty > 0.65 { 0.45 } else { 0.15 })
            } else if bp.ornaments.inset_shadow && dist > -4.8 && py < 0.0 {
                // Top recessed inner bevel shadow
                (c_top * 0.55).clamp01()
            } else {
                c_top.lerp(c_bot, ty).clamp01()
            };
            let a = (aa * if dist > -1.9 { 255.0 } else { bp.alpha as f32 }).round() as u8;
            img.set_pixel(x as i32, y as i32, to_rgba(col, a));
        }
    }
    img
}

/// Render a horizontal Guofeng cloud-knot filigree divider (`divider_ornament`).
pub fn render_divider_ornament(bp: &UiAssetBlueprint) -> RgbaImage {
    let (w, h) = (bp.width, bp.height);
    let mut img = RgbaImage::new(w, h);
    let c_border = hex_to_rgb(&bp.palette.border);
    let c_hi = hex_to_rgb(&bp.palette.highlight);
    let c_acc = hex_to_rgb(&bp.palette.accent);
    let fw = w as f32;
    let cy = h as f32 * 0.5;

    for x in 0..w {
        let nx = ((x as f32 + 0.5) - fw * 0.5).abs() / (fw * 0.5).max(1.0);
        let fade = (1.0 - nx.powf(1.35)).clamp(0.0, 1.0);
        let col = c_hi.lerp(c_border, nx);
        let a = (fade * 220.0).round() as u8;
        let y_mid = cy.round() as i32;
        img.blend_pixel(x as i32, y_mid, to_rgba(col, a));
        if fade > 0.35 {
            img.blend_pixel(x as i32, y_mid - 1, to_rgba(c_border, (fade * 80.0).round() as u8));
            img.blend_pixel(x as i32, y_mid + 1, to_rgba(c_border, (fade * 80.0).round() as u8));
        }
    }

    let cx = fw * 0.5;
    let r = (h as f32 * 0.36).clamp(3.0, 7.0);
    draw_aa_diamond(&mut img, cx, cy, r * 1.8, r, to_rgba(c_hi, 245));
    draw_aa_diamond(&mut img, cx, cy, r * 0.9, r * 0.55, to_rgba(c_acc, 245));
    draw_aa_circle(&mut img, cx - r * 3.1, cy, 1.7, to_rgba(c_border, 220));
    draw_aa_circle(&mut img, cx + r * 3.1, cy, 1.7, to_rgba(c_border, 220));
    img
}
