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


/// Generate all 20 procedural Guofeng UI components in memory for `仙盟问道`.
pub fn generate_xianmeng_ui_components() -> Vec<UiComponentSpec> {
    let mut out = Vec::with_capacity(20);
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

    push("frame_grade_c.png", make_slot_frame(96, "grade_c", false), [16, 16, 16, 16], "slot_grade_c");
    push("frame_grade_b.png", make_slot_frame(96, "grade_b", false), [16, 16, 16, 16], "slot_grade_b");
    push("frame_grade_a.png", make_slot_frame(96, "grade_a", false), [16, 16, 16, 16], "slot_grade_a");
    push("frame_grade_s.png", make_slot_frame(96, "grade_s", false), [16, 16, 16, 16], "slot_grade_s");
    push("frame_potential_ignited.png", make_slot_frame(96, "potential_ignited", true), [16, 16, 16, 16], "slot_potential_ignited");

    push("badge_safe_zone.png", make_rounded_panel(140, 40, 14.0, "#1F6F54", "#114030", "#6EE7B7", "#D1FAE5", false), [14, 10, 14, 10], "zone_safe");
    push("badge_pvp_zone.png", make_rounded_panel(140, 40, 14.0, "#991B1B", "#520E14", "#FCA5A5", "#FEE2E2", false), [14, 10, 14, 10], "zone_pvp");
    push("badge_guild_lord.png", make_rounded_panel(140, 40, 14.0, "#854D0E", "#422006", "#FACC15", "#FEF08A", false), [14, 10, 14, 10], "zone_guild");
    push("badge_tradable_aplus.png", make_emblem_badge(64, "#3B1D5E", "#1C0D30", "#E8B94E", "tradable"), [8, 8, 8, 8], "tradable_aplus");
    push("badge_bound_cb.png", make_emblem_badge(64, "#1F2937", "#0F172A", "#94A3B8", "bound"), [8, 8, 8, 8], "bound_cb");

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
    doc.insert("target_game", Value::Str("仙盟问道 (game-client)".into()));
    doc.insert("components", slices);
    doc
}
