//! Pure-functional pixel-accurate badge compositing for XianItem procedural icons:
//!   - Gem level badge (`L1`..`L10`) in top-right (jade-gold for Lv1~6, crimson-gold for Lv7~10)
//!   - Bound lock seal (procedural bronze padlock glyph) in bottom-left for bound items
//!
//! Zero external PNG assets, 100% deterministic and `wasm32`-compatible.

use game_data::{BindPolicy, ItemDef, ItemDomainRef};
use xianforge_core::RgbaImage;

/// Declarative overlay badge specification composited on top of a procedural item icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ItemIconBadgeSpec {
    pub gem_level: Option<u8>,
    pub bound: bool,
}

/// Derive icon badge metadata purely from a canonical [`ItemDef`] and optional instance bind override.
pub fn derive_item_icon_badges(def: &ItemDef, bound_override: Option<bool>) -> ItemIconBadgeSpec {
    let gem_level = match &def.domain_ref {
        ItemDomainRef::Gem { level, .. } => Some((*level).clamp(1, 10)),
        _ => None,
    };
    let bound = bound_override.unwrap_or(def.bind_policy == BindPolicy::BindOnPickup);
    ItemIconBadgeSpec { gem_level, bound }
}

/// Composite gem level (`L1`..`L10`) and bound padlock badges directly onto `img`.
pub fn composite_item_icon_badges(img: &mut RgbaImage, spec: ItemIconBadgeSpec) {
    if let Some(level) = spec.gem_level {
        draw_gem_level_badge(img, level.clamp(1, 10));
    }
    if spec.bound {
        draw_bound_lock_badge(img);
    }
}

/// Crisp 3×5 bitmap font rows (3 bits per row, MSB = left pixel).
const fn glyph_3x5(ch: char) -> [u8; 5] {
    match ch {
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        _ => [0; 5],
    }
}

fn fill_rect(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, col: [u8; 4]) {
    for dy in 0..h {
        for dx in 0..w {
            img.blend_pixel(x0 + dx, y0 + dy, col);
        }
    }
}

fn stroke_rect(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, col: [u8; 4]) {
    for dx in 0..w {
        img.blend_pixel(x0 + dx, y0, col);
        img.blend_pixel(x0 + dx, y0 + h - 1, col);
    }
    for dy in 0..h {
        img.blend_pixel(x0, y0 + dy, col);
        img.blend_pixel(x0 + w - 1, y0 + dy, col);
    }
}

fn draw_gem_level_badge(img: &mut RgbaImage, level: u8) {
    let s = img.width.min(img.height) as i32;
    if s < 32 {
        return;
    }
    let scale = if s >= 96 { 2 } else { 1 };
    let label = format!("L{level}");
    let chars: Vec<char> = label.chars().collect();
    let glyph_w = 3 * scale;
    let glyph_h = 5 * scale;
    let gap = scale;
    let pad_x = 2 * scale + 1;
    let pad_y = 2 * scale;
    let text_w = chars.len() as i32 * glyph_w + (chars.len().saturating_sub(1)) as i32 * gap;
    let pill_w = text_w + pad_x * 2;
    let pill_h = glyph_h + pad_y * 2;

    let margin = 4;
    let x0 = (img.width as i32 - margin - pill_w).max(margin);
    let y0 = margin;

    let (bg, border, fg) = if level >= 7 {
        ([92, 20, 22, 232], [251, 191, 36, 255], [254, 240, 138, 255])
    } else if level >= 5 {
        ([24, 52, 78, 228], [125, 211, 252, 255], [224, 242, 254, 255])
    } else {
        ([18, 42, 38, 225], [110, 231, 183, 245], [209, 250, 229, 255])
    };
    fill_rect(img, x0, y0, pill_w, pill_h, bg);
    stroke_rect(img, x0, y0, pill_w, pill_h, border);

    let mut cx = x0 + pad_x;
    let cy = y0 + pad_y;
    for ch in chars {
        let rows = glyph_3x5(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..3 {
                if (bits & (1 << (2 - rx))) != 0 {
                    fill_rect(
                        img,
                        cx + rx * scale,
                        cy + ry as i32 * scale,
                        scale,
                        scale,
                        fg,
                    );
                }
            }
        }
        cx += glyph_w + gap;
    }
}

fn draw_bound_lock_badge(img: &mut RgbaImage) {
    let s = img.width.min(img.height) as i32;
    if s < 32 {
        return;
    }
    let scale = if s >= 96 { 2 } else { 1 };
    let badge_w = 11 * scale;
    let badge_h = 12 * scale;
    let margin = 4;
    let x0 = margin;
    let y0 = (img.height as i32 - margin - badge_h).max(margin);

    let bg = [24, 18, 16, 224];
    let rim = [194, 138, 84, 245];
    let shackle = [226, 212, 190, 255];
    let body = [180, 122, 66, 255];
    let keyhole = [28, 18, 12, 255];

    fill_rect(img, x0, y0, badge_w, badge_h, bg);
    stroke_rect(img, x0, y0, badge_w, badge_h, rim);

    // Padlock shackle (top arch)
    fill_rect(img, x0 + 3 * scale, y0 + 2 * scale, 5 * scale, scale, shackle);
    fill_rect(img, x0 + 3 * scale, y0 + 3 * scale, scale, 2 * scale, shackle);
    fill_rect(img, x0 + 7 * scale, y0 + 3 * scale, scale, 2 * scale, shackle);

    // Padlock body
    fill_rect(img, x0 + 2 * scale, y0 + 5 * scale, 7 * scale, 5 * scale, body);
    // Keyhole center dot
    fill_rect(img, x0 + 5 * scale, y0 + 7 * scale, scale, 2 * scale, keyhole);
}
