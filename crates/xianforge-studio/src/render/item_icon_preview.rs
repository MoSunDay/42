//! Pure-Rust Tiangan 5-tier frame + badge compositor for XianForge Studio Item Workshop previews.
//!
//! Renders any `assets/items/*.yaml` 3D blueprint via 2x SSAA deferred Guofeng shading and
//! composites a live 5-tier frame (`戊/丁/丙/乙/甲`), optional burn aura, gem level badge, and
//! bound padlock seal into PNG bytes.

use std::path::Path;

use game_data::{BindPolicy, GameData, Grade, ItemDomainRef};
use xianforge_core::{build_equipment_icon_by_id, PaperDollTier};

use crate::builders::compile_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::render::rasterizer::{compute_camera_framing, render_model_frame, RenderOptions};
use crate::render::RgbaImage;

/// Tiangan 5-tier visual frame palette (`border`, `inner_rim`, `bg_center`, `bg_edge`).
fn grade_frame_palette(grade: Grade) -> ([u8; 4], [u8; 4], [u8; 3], [u8; 3]) {
    match grade {
        Grade::Wu => ([138, 148, 166, 255], [90, 98, 112, 220], [34, 38, 46], [18, 20, 26]),
        Grade::Ding => ([34, 197, 94, 255], [134, 239, 172, 220], [18, 48, 34], [12, 24, 18]),
        Grade::Bing => ([59, 130, 246, 255], [147, 197, 253, 230], [18, 36, 68], [12, 20, 38]),
        Grade::Yi => ([168, 85, 247, 255], [216, 180, 254, 240], [42, 20, 66], [20, 12, 34]),
        Grade::Jia => ([245, 158, 11, 255], [254, 240, 138, 255], [64, 42, 14], [28, 18, 8]),
    }
}

/// Render a 2x SSAA item icon with Tiangan 5-tier frame overlay + optional badges as PNG bytes.
pub fn render_item_grade_preview_png(
    assets_dir: &Path,
    target_id: &str,
    grade_str: Option<&str>,
    gem_level_override: Option<u8>,
    bound_override: Option<bool>,
    burn_active: bool,
    size: u32,
) -> Result<Vec<u8>, String> {
    let data = GameData::load_embedded().map_err(|e| format!("GameData load failed: {e}"))?;
    let def_opt = data.items.resolve(target_id);
    let asset_id = def_opt.map(|d| d.icon_asset_id.as_str()).unwrap_or(target_id);
    let grade = grade_str
        .and_then(Grade::parse_flex)
        .or_else(|| def_opt.and_then(|d| d.fixed_grade))
        .unwrap_or(Grade::Bing);
    let gem_level = gem_level_override.or_else(|| {
        def_opt.and_then(|d| match d.domain_ref {
            ItemDomainRef::Gem { level, .. } => Some(level),
            _ => None,
        })
    });
    let bound = bound_override
        .unwrap_or_else(|| def_opt.map(|d| d.bind_policy == BindPolicy::BindOnPickup).unwrap_or(false));

    let tier = match grade {
        Grade::Wu => PaperDollTier::Wu,
        Grade::Ding => PaperDollTier::Ding,
        Grade::Bing => PaperDollTier::Bing,
        Grade::Yi => PaperDollTier::Yi,
        Grade::Jia => PaperDollTier::Jia,
    };
    let model = if let Some(eq_model) = build_equipment_icon_by_id(asset_id, tier, burn_active) {
        eq_model
    } else {
        let (bp, _) = load_blueprint(asset_id, assets_dir)?;
        compile_blueprint(&bp)?
    };
    let dim = size.clamp(64, 256);
    let framing = compute_camera_framing(&model, 20.0);
    let fg = render_model_frame(
        &model,
        Some("idle"),
        0,
        framing,
        RenderOptions {
            width: dim,
            height: dim,
            yaw_deg: 16.0,
            pitch_deg: 20.0,
            ssaa: 2,
            outline_px: 1.1,
            shadow: true,
            bloom: true,
        },
    );

    let mut out = RgbaImage::new(dim, dim);
    let (border, inner, bg_c, bg_e) = grade_frame_palette(grade);
    paint_radial_bg(&mut out, bg_c, bg_e, burn_active);
    out.blit(&fg, 0, 0);
    draw_tiangan_frame(&mut out, border, inner, burn_active);
    if let Some(lv) = gem_level {
        draw_level_pill(&mut out, lv.clamp(1, 10));
    }
    if bound {
        draw_lock_seal(&mut out);
    }
    out.to_png_bytes()
}

fn paint_radial_bg(img: &mut RgbaImage, center: [u8; 3], edge: [u8; 3], burn_active: bool) {
    let w = img.width as f32;
    let h = img.height as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let max_r = (cx * cx + cy * cy).sqrt().max(1.0);
    for y in 0..img.height {
        for x in 0..img.width {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let t = ((dx * dx + dy * dy).sqrt() / max_r).clamp(0.0, 1.0);
            let mut r = center[0] as f32 * (1.0 - t) + edge[0] as f32 * t;
            let mut g = center[1] as f32 * (1.0 - t) + edge[1] as f32 * t;
            let mut b = center[2] as f32 * (1.0 - t) + edge[2] as f32 * t;
            if burn_active && t > 0.55 {
                let k = ((t - 0.55) / 0.45).powi(2);
                r = (r + 145.0 * k).min(255.0);
                g = (g + 42.0 * k).min(255.0);
                b = (b * (1.0 - 0.4 * k)).max(0.0);
            }
            img.set_pixel(x as i32, y as i32, [r as u8, g as u8, b as u8, 255]);
        }
    }
}

fn draw_tiangan_frame(img: &mut RgbaImage, border: [u8; 4], inner: [u8; 4], burn_active: bool) {
    let w = img.width as i32;
    let h = img.height as i32;
    let outer = if burn_active { [239, 68, 68, 255] } else { border };
    for inset in 0..3 {
        stroke_rect(img, inset, inset, w - inset * 2, h - inset * 2, outer);
    }
    stroke_rect(img, 3, 3, w - 6, h - 6, inner);
    // Guofeng corner accents (4 corners)
    let c = (w / 10).clamp(6, 14);
    for &(x0, y0) in &[(3, 3), (w - 3 - c, 3), (3, h - 3 - c), (w - 3 - c, h - 3 - c)] {
        fill_rect(img, x0, y0, c, 2, inner);
        fill_rect(img, x0, y0, 2, c, inner);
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

fn draw_level_pill(img: &mut RgbaImage, level: u8) {
    let scale = if img.width >= 96 { 2 } else { 1 };
    let chars: Vec<char> = format!("L{level}").chars().collect();
    let pw = chars.len() as i32 * 4 * scale + 3 * scale;
    let ph = 9 * scale;
    let x0 = (img.width as i32 - 6 - pw).max(5);
    let y0 = 6;
    let (bg, rim, fg) = if level >= 7 {
        ([92, 20, 22, 232], [251, 191, 36, 255], [254, 240, 138, 255])
    } else if level >= 5 {
        ([24, 52, 78, 228], [125, 211, 252, 255], [224, 242, 254, 255])
    } else {
        ([18, 42, 38, 225], [110, 231, 183, 245], [209, 250, 229, 255])
    };
    fill_rect(img, x0, y0, pw, ph, bg);
    stroke_rect(img, x0, y0, pw, ph, rim);
    let mut cx = x0 + 2 * scale;
    for ch in chars {
        for (ry, &bits) in glyph_3x5(ch).iter().enumerate() {
            for rx in 0..3 {
                if (bits & (1 << (2 - rx))) != 0 {
                    fill_rect(img, cx + rx * scale, y0 + 2 * scale + ry as i32 * scale, scale, scale, fg);
                }
            }
        }
        cx += 4 * scale;
    }
}

fn draw_lock_seal(img: &mut RgbaImage) {
    let scale = if img.width >= 96 { 2 } else { 1 };
    let x0 = 6;
    let y0 = (img.height as i32 - 6 - 12 * scale).max(6);
    fill_rect(img, x0, y0, 11 * scale, 12 * scale, [24, 18, 16, 224]);
    stroke_rect(img, x0, y0, 11 * scale, 12 * scale, [194, 138, 84, 245]);
    fill_rect(img, x0 + 3 * scale, y0 + 2 * scale, 5 * scale, scale, [226, 212, 190, 255]);
    fill_rect(img, x0 + 3 * scale, y0 + 3 * scale, scale, 2 * scale, [226, 212, 190, 255]);
    fill_rect(img, x0 + 7 * scale, y0 + 3 * scale, scale, 2 * scale, [226, 212, 190, 255]);
    fill_rect(img, x0 + 2 * scale, y0 + 5 * scale, 7 * scale, 5 * scale, [180, 122, 66, 255]);
    fill_rect(img, x0 + 5 * scale, y0 + 7 * scale, scale, 2 * scale, [28, 18, 12, 255]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_procedural_equipment_icon_for_all_four_weapon_types() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.parent().unwrap().parent().unwrap().join("assets");
        for target in [
            "app_weapon_qingfeng_sword",
            "app_weapon_chiyan_spear",
            "app_weapon_xuanlei_staff",
            "app_weapon_mozhu_fan",
        ] {
            let png = render_item_grade_preview_png(&assets_dir, target, Some("Jia"), None, Some(false), true, 64)
                .unwrap_or_else(|e| panic!("failed preview for {target}: {e}"));
            assert!(png.len() > 200 && &png[0..4] == b"\x89PNG", "invalid PNG for {target}");
        }
    }
}
