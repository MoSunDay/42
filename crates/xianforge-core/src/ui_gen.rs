//! Procedural Pure Rust Guofeng 9-Slice UI Kit Generator (zero filesystem / zero static PNGs).
//! Directly reusable by both Native and WASM `game-client` to synthesize HUD textures in memory.

use crate::core::data::Value;
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, rarity_palette};
use crate::image::RgbaImage;

#[derive(Debug, Clone)]
pub struct UiComponentSpec {
    pub filename: String,
    pub role: String,
    pub slice_9: [i64; 4],
    pub image: RgbaImage,
}

fn to_rgba(c: Vec3, a: u8) -> [u8; 4] {
    [
        (c.x.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.y.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.z.clamp(0.0, 1.0) * 255.0).round() as u8,
        a,
    ]
}

#[allow(clippy::too_many_arguments)]
fn make_rounded_panel(
    w: u32,
    h: u32,
    radius: f32,
    top_hex: &str,
    bot_hex: &str,
    border_hex: &str,
    hi_hex: &str,
    corner_filigree: bool,
) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    let c_top = hex_to_rgb(top_hex);
    let c_bot = hex_to_rgb(bot_hex);
    let c_b = hex_to_rgb(border_hex);
    let c_hi = hex_to_rgb(hi_hex);

    let fw = w as f32;
    let fh = h as f32;
    for y in 0..h {
        let ty = y as f32 / (fh - 1.0).max(1.0);
        let fill = c_top.lerp(c_bot, ty);
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = (fx - fw * 0.5).abs() - (fw * 0.5 - radius);
            let dy = (fy - fh * 0.5).abs() - (fh * 0.5 - radius);
            let dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius;
            if dist > 0.8 {
                continue;
            }
            let aa = (0.8 - dist).clamp(0.0, 1.0);
            let col = if dist > -1.8 {
                Vec3::new(0.07, 0.06, 0.10)
            } else if dist > -4.5 {
                c_b
            } else if dist > -6.0 {
                c_hi
            } else {
                // Subtle top specular sheen
                let sheen = if ty < 0.28 { (1.0 - ty / 0.28) * 0.10 } else { 0.0 };
                (fill + Vec3::new(sheen, sheen * 0.92, sheen * 0.72)).clamp01()
            };
            let alpha = (aa * if dist > -6.0 { 255.0 } else { 236.0 }).round() as u8;
            img.set_pixel(x as i32, y as i32, to_rgba(col, alpha));
        }
    }

    if corner_filigree && w >= 64 && h >= 40 {
        let cs = (w.min(h) / 8).clamp(8, 22) as i32;
        let off = 6i32;
        let pts = [
            (off, off),
            (w as i32 - off - cs, off),
            (off, h as i32 - off - cs),
            (w as i32 - off - cs, h as i32 - off - cs),
        ];
        for (cx, cy) in pts {
            img.stroke_rect(cx, cy, cs, cs, 2, to_rgba(c_hi, 230));
            img.fill_rect(cx + 3, cy + 3, (cs - 6).max(2), (cs - 6).max(2), to_rgba(c_b, 200));
        }
    }
    img
}

fn make_slot_frame(size: u32, rarity: &str, ignited: bool) -> RgbaImage {
    let rp = rarity_palette(rarity);
    let mut img = make_rounded_panel(size, size, 10.0, rp.bg_top, rp.bg_bot, rp.border, rp.border_hi, true);
    // Clear transparent interior window so item icons layer cleanly inside or behind!
    let pad = 10u32;
    for y in pad..(size - pad) {
        for x in pad..(size - pad) {
            let p = img.get_pixel(x, y);
            img.set_pixel(x as i32, y as i32, [p[0], p[1], p[2], 72]);
        }
    }
    if ignited {
        let s = size as i32;
        for step in (4..(s - 4)).step_by(5) {
            let wave = (((step as f32 * 0.32).sin() * 0.5 + 0.5) * 6.0) as i32 + 2;
            img.fill_rect(step, 2, 3, wave, [255, 136, 36, 210]);
            img.fill_rect(step, s - 2 - wave, 3, wave, [255, 92, 24, 220]);
            img.fill_rect(2, step, wave, 3, [255, 165, 58, 200]);
            img.fill_rect(s - 2 - wave, step, wave, 3, [255, 165, 58, 200]);
        }
        img.stroke_rect(3, 3, s - 6, s - 6, 2, [255, 240, 162, 245]);
    }
    img
}

fn make_emblem_badge(size: u32, bg_top: &str, bg_bot: &str, ring_hex: &str, glyph: &str) -> RgbaImage {
    let mut img = make_rounded_panel(size, size, size as f32 * 0.45, bg_top, bg_bot, ring_hex, "#FFF0B8", false);
    let cx = size as i32 / 2;
    let cy = size as i32 / 2;
    let gold = to_rgba(hex_to_rgb("#FFE594"), 255);
    match glyph {
        "tradable" => {
            // Jade diamond coin with square center hole (A+ 交易行玉币印)
            for dy in -14i32..=14i32 {
                for dx in -14i32..=14i32 {
                    let man = dx.abs() + dy.abs();
                    if man <= 14 && (dx.abs() > 4 || dy.abs() > 4) {
                        img.set_pixel(cx + dx, cy + dy, gold);
                    }
                }
            }
        }
        _ => {
            // Bound lock glyph (C/B 绑定铜锁)
            img.stroke_rect(cx - 8, cy - 15, 16, 14, 3, gold);
            img.fill_rect(cx - 12, cy - 2, 24, 17, gold);
            img.fill_rect(cx - 3, cy + 4, 6, 7, [30, 22, 18, 255]);
        }
    }
    img
}


fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt()
}

fn draw_aa_circle(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, rgba: [u8; 4]) {
    let x0 = (cx - r - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - r - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (cy + r + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - r;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

fn draw_aa_ring(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, half_thick: f32, rgba: [u8; 4]) {
    let x0 = (cx - r - half_thick - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - r - half_thick - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r + half_thick + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (cy + r + half_thick + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = (((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - r).abs() - half_thick;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

fn draw_aa_capsule(img: &mut RgbaImage, ax: f32, ay: f32, bx: f32, by: f32, radius: f32, rgba: [u8; 4]) {
    let x0 = (ax.min(bx) - radius - 2.0).floor().max(0.0) as i32;
    let y0 = (ay.min(by) - radius - 2.0).floor().max(0.0) as i32;
    let x1 = (ax.max(bx) + radius + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (ay.max(by) + radius + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sd_segment(x as f32 + 0.5, y as f32 + 0.5, ax, ay, bx, by) - radius;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

fn draw_aa_diamond(img: &mut RgbaImage, cx: f32, cy: f32, rx: f32, ry: f32, rgba: [u8; 4]) {
    let x0 = (cx - rx - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - ry - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + rx + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (cy + ry + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx).abs() / rx.max(1.0);
            let dy = (y as f32 + 0.5 - cy).abs() / ry.max(1.0);
            let d = (dx + dy - 1.0) * rx.min(ry) * 0.7;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

fn make_class_emblem(size: u32, kind: &str) -> RgbaImage {
    let (top, bot, ring, accent_hex) = match kind {
        "lingxu" => ("#173B5E", "#0C1E33", "#67E8F9", "#CCFBF1"),
        "tianjian" => ("#5E241C", "#2B0F0C", "#F6C453", "#FFF2BE"),
        "xuanlei" => ("#3A1F63", "#1A0D33", "#C084FC", "#F3E8FF"),
        _ => ("#144D3D", "#0A2820", "#34D399", "#D1FAE5"),
    };
    let mut img = make_rounded_panel(size, size, size as f32 * 0.46, top, bot, ring, accent_hex, false);
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let fg = to_rgba(hex_to_rgb(accent_hex), 255);
    let glow = to_rgba(hex_to_rgb(ring), 175);

    draw_aa_ring(&mut img, cx, cy, s * 0.34, 1.2, glow);
    match kind {
        "lingxu" => {
            // Bagua crescent seal + floating talisman core
            draw_aa_ring(&mut img, cx, cy, s * 0.21, 2.2, fg);
            draw_aa_diamond(&mut img, cx, cy, s * 0.10, s * 0.14, fg);
            draw_aa_capsule(&mut img, cx - s * 0.26, cy, cx - s * 0.14, cy, 1.8, fg);
            draw_aa_capsule(&mut img, cx + s * 0.14, cy, cx + s * 0.26, cy, 1.8, fg);
        }
        "tianjian" => {
            // Crossed celestial swords
            draw_aa_capsule(&mut img, cx - s * 0.22, cy + s * 0.22, cx + s * 0.22, cy - s * 0.22, 2.5, fg);
            draw_aa_capsule(&mut img, cx + s * 0.22, cy + s * 0.22, cx - s * 0.22, cy - s * 0.22, 2.5, fg);
            draw_aa_diamond(&mut img, cx, cy - s * 0.25, s * 0.06, s * 0.09, fg);
            draw_aa_capsule(&mut img, cx - s * 0.24, cy + s * 0.10, cx - s * 0.10, cy + s * 0.24, 1.8, glow);
            draw_aa_capsule(&mut img, cx + s * 0.24, cy + s * 0.10, cx + s * 0.10, cy + s * 0.24, 1.8, glow);
        }
        "xuanlei" => {
            // Celestial thunderbolt
            draw_aa_capsule(&mut img, cx + s * 0.06, cy - s * 0.26, cx - s * 0.12, cy + s * 0.01, 2.8, fg);
            draw_aa_capsule(&mut img, cx - s * 0.12, cy + s * 0.01, cx + s * 0.12, cy - s * 0.01, 2.8, fg);
            draw_aa_capsule(&mut img, cx + s * 0.12, cy - s * 0.01, cx - s * 0.06, cy + s * 0.26, 2.8, fg);
            draw_aa_circle(&mut img, cx, cy, s * 0.06, glow);
        }
        _ => {
            // Healing spirit lotus + vital cross
            draw_aa_diamond(&mut img, cx, cy - s * 0.06, s * 0.10, s * 0.20, fg);
            draw_aa_diamond(&mut img, cx - s * 0.14, cy + s * 0.06, s * 0.12, s * 0.09, glow);
            draw_aa_diamond(&mut img, cx + s * 0.14, cy + s * 0.06, s * 0.12, s * 0.09, glow);
            draw_aa_capsule(&mut img, cx - s * 0.16, cy + s * 0.20, cx + s * 0.16, cy + s * 0.20, 2.0, fg);
        }
    }
    img
}

fn make_dock_icon(size: u32, kind: &str) -> RgbaImage {
    let mut img = make_rounded_panel(size, size, 10.0, "#1E2A48", "#0F1629", "#D8A954", "#FCE59D", false);
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let gold = to_rgba(hex_to_rgb("#FFF1BC"), 255);
    let accent = to_rgba(hex_to_rgb("#38BDF8"), 235);
    let warm = to_rgba(hex_to_rgb("#F6B73C"), 240);

    match kind {
        "combat" => {
            draw_aa_capsule(&mut img, cx - s * 0.22, cy + s * 0.22, cx + s * 0.22, cy - s * 0.22, 2.2, gold);
            draw_aa_capsule(&mut img, cx + s * 0.22, cy + s * 0.22, cx - s * 0.22, cy - s * 0.22, 2.2, gold);
            draw_aa_circle(&mut img, cx, cy, s * 0.07, warm);
        }
        "activities" => {
            draw_aa_ring(&mut img, cx, cy, s * 0.24, 1.8, warm);
            draw_aa_diamond(&mut img, cx, cy, s * 0.08, s * 0.24, gold);
            draw_aa_diamond(&mut img, cx, cy, s * 0.24, s * 0.08, gold);
        }
        "growth" => {
            // Anvil / forge diamond & hammer
            draw_aa_diamond(&mut img, cx, cy - s * 0.06, s * 0.18, s * 0.18, accent);
            draw_aa_diamond(&mut img, cx, cy - s * 0.06, s * 0.09, s * 0.09, gold);
            draw_aa_capsule(&mut img, cx - s * 0.22, cy + s * 0.20, cx + s * 0.22, cy + s * 0.20, 2.4, warm);
        }
        "talents" => {
            // Constellation 3-node branch
            draw_aa_capsule(&mut img, cx, cy + s * 0.20, cx - s * 0.18, cy - s * 0.14, 1.8, warm);
            draw_aa_capsule(&mut img, cx, cy + s * 0.20, cx + s * 0.18, cy - s * 0.14, 1.8, accent);
            draw_aa_circle(&mut img, cx, cy + s * 0.20, s * 0.08, gold);
            draw_aa_circle(&mut img, cx - s * 0.18, cy - s * 0.14, s * 0.08, gold);
            draw_aa_circle(&mut img, cx + s * 0.18, cy - s * 0.14, s * 0.08, accent);
        }
        "artifacts" => {
            // Sacred bell / spirit orb
            draw_aa_ring(&mut img, cx, cy - s * 0.02, s * 0.22, 2.0, gold);
            draw_aa_circle(&mut img, cx, cy - s * 0.02, s * 0.10, accent);
            draw_aa_capsule(&mut img, cx - s * 0.16, cy + s * 0.22, cx + s * 0.16, cy + s * 0.22, 2.0, warm);
        }
        "pets" => {
            // Spirit paw emblem
            draw_aa_circle(&mut img, cx, cy + s * 0.08, s * 0.13, gold);
            draw_aa_circle(&mut img, cx - s * 0.17, cy - s * 0.06, s * 0.065, warm);
            draw_aa_circle(&mut img, cx - s * 0.06, cy - s * 0.18, s * 0.065, warm);
            draw_aa_circle(&mut img, cx + s * 0.07, cy - s * 0.18, s * 0.065, warm);
            draw_aa_circle(&mut img, cx + s * 0.17, cy - s * 0.06, s * 0.065, warm);
        }
        "guild" => {
            // War banner & spear pole
            draw_aa_capsule(&mut img, cx - s * 0.16, cy - s * 0.24, cx - s * 0.16, cy + s * 0.24, 2.0, gold);
            draw_aa_capsule(&mut img, cx - s * 0.14, cy - s * 0.20, cx + s * 0.20, cy - s * 0.10, 4.5, warm);
            draw_aa_capsule(&mut img, cx - s * 0.14, cy - s * 0.02, cx + s * 0.18, cy - s * 0.10, 4.2, gold);
        }
        "market" => {
            // Ancient square-hole coin
            draw_aa_ring(&mut img, cx, cy, s * 0.22, 3.6, gold);
            let sq = (s * 0.14) as i32;
            img.stroke_rect((cx - sq as f32 * 0.5) as i32, (cy - sq as f32 * 0.5) as i32, sq, sq, 2, warm);
        }
        "map" => {
            // Compass scroll
            draw_aa_ring(&mut img, cx, cy, s * 0.24, 1.8, accent);
            draw_aa_diamond(&mut img, cx, cy, s * 0.07, s * 0.21, gold);
            draw_aa_circle(&mut img, cx, cy, s * 0.05, warm);
        }
        _ => {
            // Settings eight-point lotus gear
            draw_aa_ring(&mut img, cx, cy, s * 0.16, 3.0, gold);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let x0 = cx + ang.cos() * s * 0.17;
                let y0 = cy + ang.sin() * s * 0.17;
                let x1 = cx + ang.cos() * s * 0.27;
                let y1 = cy + ang.sin() * s * 0.27;
                draw_aa_capsule(&mut img, x0, y0, x1, y1, 2.0, warm);
            }
        }
    }
    img
}

fn make_currency_icon(size: u32, kind: &str) -> RgbaImage {
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    if kind == "silver" {
        let mut img = make_rounded_panel(size, size, size as f32 * 0.45, "#26334F", "#121A2D", "#CBD5E1", "#F8FAFC", false);
        let body = to_rgba(hex_to_rgb("#E2E8F0"), 255);
        let hi = to_rgba(hex_to_rgb("#FFFFFF"), 255);
        // Classic Yuanbao silver ingot
        draw_aa_capsule(&mut img, cx - s * 0.22, cy + s * 0.06, cx + s * 0.22, cy + s * 0.06, s * 0.11, body);
        draw_aa_circle(&mut img, cx, cy - s * 0.06, s * 0.13, hi);
        img
    } else {
        let mut img = make_rounded_panel(size, size, size as f32 * 0.45, "#593E11", "#261805", "#FBBF24", "#FEF08A", false);
        let jade = to_rgba(hex_to_rgb("#34D399"), 255);
        let gold = to_rgba(hex_to_rgb("#FEF08A"), 255);
        // Radiant S-grade Taixu Spirit Anchor Jade
        draw_aa_ring(&mut img, cx, cy, s * 0.27, 2.2, gold);
        draw_aa_diamond(&mut img, cx, cy, s * 0.17, s * 0.22, jade);
        draw_aa_diamond(&mut img, cx, cy, s * 0.07, s * 0.10, gold);
        img
    }
}

fn make_status_icon(size: u32, kind: &str) -> RgbaImage {
    let (top, bot, ring, fg_hex) = match kind {
        "seal" => ("#6E1423", "#2F070E", "#F87171", "#FEE2E2"),
        "shield" => ("#12456B", "#082238", "#38BDF8", "#E0F2FE"),
        "burn" => ("#7C2D12", "#3B1106", "#FB923C", "#FEF08A"),
        "antiheal" => ("#581C4B", "#260921", "#F472B6", "#FCE7F3"),
        "buff" => ("#065F46", "#032E22", "#34D399", "#D1FAE5"),
        _ => ("#78350F", "#3B1805", "#FBBF24", "#FEF3C7"),
    };
    let mut img = make_rounded_panel(size, size, 8.0, top, bot, ring, fg_hex, false);
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let fg = to_rgba(hex_to_rgb(fg_hex), 255);
    match kind {
        "seal" => {
            draw_aa_capsule(&mut img, cx - s * 0.22, cy - s * 0.22, cx + s * 0.22, cy + s * 0.22, 2.2, fg);
            draw_aa_capsule(&mut img, cx + s * 0.22, cy - s * 0.22, cx - s * 0.22, cy + s * 0.22, 2.2, fg);
        }
        "shield" => {
            draw_aa_diamond(&mut img, cx, cy, s * 0.22, s * 0.26, fg);
        }
        "burn" => {
            draw_aa_circle(&mut img, cx, cy + s * 0.06, s * 0.15, fg);
            draw_aa_diamond(&mut img, cx, cy - s * 0.08, s * 0.12, s * 0.20, fg);
        }
        "antiheal" => {
            draw_aa_circle(&mut img, cx, cy, s * 0.18, to_rgba(hex_to_rgb("#F472B6"), 220));
            draw_aa_capsule(&mut img, cx - s * 0.24, cy + s * 0.22, cx + s * 0.24, cy - s * 0.22, 2.2, fg);
        }
        "buff" => {
            draw_aa_capsule(&mut img, cx - s * 0.20, cy + s * 0.08, cx, cy - s * 0.18, 2.4, fg);
            draw_aa_capsule(&mut img, cx + s * 0.20, cy + s * 0.08, cx, cy - s * 0.18, 2.4, fg);
            draw_aa_capsule(&mut img, cx, cy - s * 0.14, cx, cy + s * 0.22, 2.2, fg);
        }
        _ => {
            // Medicine resistance warning exclamation
            draw_aa_capsule(&mut img, cx, cy - s * 0.20, cx, cy + s * 0.06, 2.4, fg);
            draw_aa_circle(&mut img, cx, cy + s * 0.20, 2.4, fg);
        }
    }
    img
}

fn make_target_reticle(size: u32) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let gold = to_rgba(hex_to_rgb("#FFE58F"), 250);
    let red = to_rgba(hex_to_rgb("#F87171"), 235);
    draw_aa_ring(&mut img, cx, cy, s * 0.36, 1.8, gold);
    draw_aa_ring(&mut img, cx, cy, s * 0.24, 1.2, red);
    draw_aa_capsule(&mut img, cx, s * 0.06, cx, s * 0.20, 1.6, gold);
    draw_aa_capsule(&mut img, cx, s * 0.80, cx, s * 0.94, 1.6, gold);
    draw_aa_capsule(&mut img, s * 0.06, cy, s * 0.20, cy, 1.6, gold);
    draw_aa_capsule(&mut img, s * 0.80, cy, s * 0.94, cy, 1.6, gold);
    draw_aa_diamond(&mut img, cx, cy, s * 0.08, s * 0.08, red);
    img
}

/// Generate all 44 procedural Guofeng UI components in memory for `仙盟斩道`.
pub fn generate_xianmeng_ui_components() -> Vec<UiComponentSpec> {
    let mut out = Vec::with_capacity(44);
    let mut push = |fname: &str, image: RgbaImage, slice_9: [i64; 4], role: &str| {
        out.push(UiComponentSpec {
            filename: fname.to_string(),
            role: role.to_string(),
            slice_9,
            image,
        });
    };

    push("panel_9slice.png", make_rounded_panel(256, 256, 16.0, "#1E2842", "#101626", "#D8A954", "#FFE594", true), [32, 32, 32, 32], "window_panel");
    push("btn_normal.png", make_rounded_panel(192, 56, 12.0, "#384B78", "#222E4D", "#D8A954", "#FCE39A", true), [20, 14, 20, 14], "button_normal");
    push("btn_hover.png", make_rounded_panel(192, 56, 12.0, "#506BA3", "#2E406B", "#F2C55C", "#FFF2BD", true), [20, 14, 20, 14], "button_hover");
    push("btn_pressed.png", make_rounded_panel(192, 56, 12.0, "#243252", "#162036", "#B88A38", "#D8A954", false), [20, 14, 20, 14], "button_pressed");
    push("btn_disabled.png", make_rounded_panel(192, 56, 12.0, "#2B303A", "#1C2028", "#646E80", "#8A94A6", false), [20, 14, 20, 14], "button_disabled");

    push("bar_frame_bg.png", make_rounded_panel(220, 26, 8.0, "#151A28", "#0C101A", "#B89046", "#EBD08A", false), [12, 6, 12, 6], "bar_background");
    push("bar_hp_fill.png", make_rounded_panel(212, 18, 6.0, "#E5484D", "#9E1F28", "#FF8A8A", "#FFD6D6", false), [8, 4, 8, 4], "bar_hp");
    push("bar_mp_fill.png", make_rounded_panel(212, 18, 6.0, "#38BDF8", "#1D4ED8", "#7DD3FC", "#E0F2FE", false), [8, 4, 8, 4], "bar_mp");
    push("bar_spirit_fill.png", make_rounded_panel(212, 18, 6.0, "#FACC15", "#B45309", "#FDE047", "#FEF9C3", false), [8, 4, 8, 4], "bar_artifact_spirit");

    let mut dock = make_rounded_panel(640, 76, 14.0, "#1D243A", "#101524", "#D8A954", "#FFE594", true);
    for i in 0..10 {
        let sx = 18 + i * 61;
        dock.stroke_rect(sx, 11, 54, 54, 2, [216, 169, 84, 210]);
        dock.fill_rect(sx + 3, 14, 48, 48, [12, 16, 28, 170]);
    }
    push("artifact_dock_10.png", dock, [20, 14, 20, 14], "artifact_dock_10");

    push("frame_grade_wu.png", make_slot_frame(96, "grade_wu", false), [16, 16, 16, 16], "slot_grade_wu");
    push("frame_grade_ding.png", make_slot_frame(96, "grade_ding", false), [16, 16, 16, 16], "slot_grade_ding");
    push("frame_grade_bing.png", make_slot_frame(96, "grade_bing", false), [16, 16, 16, 16], "slot_grade_bing");
    push("frame_grade_yi.png", make_slot_frame(96, "grade_yi", false), [16, 16, 16, 16], "slot_grade_yi");
    push("frame_grade_jia.png", make_slot_frame(96, "grade_jia", false), [16, 16, 16, 16], "slot_grade_jia");
    push("frame_grade_c.png", make_slot_frame(96, "grade_ding", false), [16, 16, 16, 16], "slot_grade_c");
    push("frame_grade_b.png", make_slot_frame(96, "grade_bing", false), [16, 16, 16, 16], "slot_grade_b");
    push("frame_grade_a.png", make_slot_frame(96, "grade_yi", false), [16, 16, 16, 16], "slot_grade_a");
    push("frame_grade_s.png", make_slot_frame(96, "grade_jia", false), [16, 16, 16, 16], "slot_grade_s");
    push("frame_potential_ignited.png", make_slot_frame(96, "potential_ignited", true), [16, 16, 16, 16], "slot_potential_ignited");

    push("badge_safe_zone.png", make_rounded_panel(140, 40, 14.0, "#1F6F54", "#114030", "#6EE7B7", "#D1FAE5", false), [14, 10, 14, 10], "zone_safe");
    push("badge_pvp_zone.png", make_rounded_panel(140, 40, 14.0, "#991B1B", "#520E14", "#FCA5A5", "#FEE2E2", false), [14, 10, 14, 10], "zone_pvp");
    push("badge_guild_lord.png", make_rounded_panel(140, 40, 14.0, "#854D0E", "#422006", "#FACC15", "#FEF08A", false), [14, 10, 14, 10], "zone_guild");
    push("badge_tradable_bingplus.png", make_emblem_badge(64, "#144B3C", "#0B241E", "#52DFB8", "tradable"), [8, 8, 8, 8], "tradable_bingplus");
    push("badge_bound_wuding.png", make_emblem_badge(64, "#1F2937", "#0F172A", "#94A3B8", "bound"), [8, 8, 8, 8], "bound_wuding");
    push("badge_tradable_aplus.png", make_emblem_badge(64, "#3B1D5E", "#1C0D30", "#E8B94E", "tradable"), [8, 8, 8, 8], "tradable_aplus");
    push("badge_bound_cb.png", make_emblem_badge(64, "#1F2937", "#0F172A", "#94A3B8", "bound"), [8, 8, 8, 8], "bound_cb");

    // 4 Class Emblems
    push("emblem_class_lingxu.png", make_class_emblem(64, "lingxu"), [8, 8, 8, 8], "class_lingxu");
    push("emblem_class_tianjian.png", make_class_emblem(64, "tianjian"), [8, 8, 8, 8], "class_tianjian");
    push("emblem_class_xuanlei.png", make_class_emblem(64, "xuanlei"), [8, 8, 8, 8], "class_xuanlei");
    push("emblem_class_jishi.png", make_class_emblem(64, "jishi"), [8, 8, 8, 8], "class_jishi");

    // 10 Main Function Dock Icons
    for kind in [
        "combat", "activities", "growth", "talents", "artifacts",
        "pets", "guild", "market", "map", "settings",
    ] {
        push(&format!("icon_dock_{kind}.png"), make_dock_icon(48, kind), [6, 6, 6, 6], &format!("dock_{kind}"));
    }

    // 2 Currency & Treasure Icons
    push("icon_currency_silver.png", make_currency_icon(48, "silver"), [6, 6, 6, 6], "currency_silver");
    push("icon_currency_taixu_jade.png", make_currency_icon(48, "taixu_jade"), [6, 6, 6, 6], "currency_taixu_jade");

    // 6 Battle Status Icons
    for st in ["seal", "shield", "burn", "antiheal", "buff", "med_resist"] {
        push(&format!("icon_status_{st}.png"), make_status_icon(36, st), [4, 4, 4, 4], &format!("status_{st}"));
    }

    // 2 Tactical Combat Overlays
    push("frame_speed_bar.png", make_rounded_panel(320, 48, 12.0, "#1A243C", "#0D1323", "#D8A954", "#FFE594", true), [24, 10, 24, 10], "speed_timeline_frame");
    push("reticle_target.png", make_target_reticle(64), [8, 8, 8, 8], "battle_reticle");

    out
}

pub fn ui_slices_metadata(components: &[UiComponentSpec]) -> Value {
    let mut slices = Value::empty_map();
    for c in components {
        let mut entry = Value::empty_map();
        entry.insert("file", Value::Str(c.filename.clone()));
        entry.insert("width", Value::Int(c.image.width as i64));
        entry.insert("height", Value::Int(c.image.height as i64));
        entry.insert("role", Value::Str(c.role.clone()));
        entry.insert("slice_9", Value::Seq(c.slice_9.iter().map(|&v| Value::Int(v)).collect()));
        slices.insert(c.filename.trim_end_matches(".png").to_string(), entry);
    }
    let mut doc = Value::empty_map();
    doc.insert("schema_version", Value::Str("1.0".into()));
    doc.insert("kit_id", Value::Str("ui_xianmeng_kit".into()));
    doc.insert("target_game", Value::Str("仙盟斩道 (game-client)".into()));
    doc.insert("components", slices);
    doc
}
