//! Reusable Guofeng Carved-Jade Octagonal & Circular Medallion Portrait Frame (`ui_portrait_frame.rs`).
//!
//! Pure functional `egui` widget rendering high-definition 3/4 Portrait Studio textures inside
//! layered jade-gold bezels with sect watermark accents, Tiangan tier borders, burn embers,
//! and miniature bottom-right vermilion/gilt seal stamps.

use std::f32::consts::TAU;

use game_data::Grade;

use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::ui_theme::{grade_color, BG_INSET, BORDER_GOLD, EMBER_HI, GOLD_HI};

/// Silhouette geometry of a Guofeng portrait frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortraitFrameShape {
    /// Carved octagonal jade plaque (`八角玉雕肖像框`) — Hero HUD, Battle Hero, NPC Dialogue, Pet Detail.
    OctagonJade,
    /// Carved circular jade medallion (`圆形玉璧肖像框`) — Starter Pet badge, Battle Pet, Roster thumbs.
    CircularMedallion,
}

/// Immutable display descriptor for painting one Guofeng portrait frame.
#[derive(Debug, Clone, Copy)]
pub struct PortraitFrameSpec<'a> {
    pub size: f32,
    pub shape: PortraitFrameShape,
    pub theme: PortraitTheme,
    pub grade: Option<Grade>,
    pub badge: Option<&'a str>,
    pub fallback_glyph: &'a str,
    pub burn_active: bool,
    pub clickable: bool,
}

fn theme_accent_color32(theme: PortraitTheme) -> egui::Color32 {
    let (_, _, _, halo, _) = theme.palette_rgb();
    egui::Color32::from_rgb(
        (halo.x.clamp(0.0, 1.0) * 255.0) as u8,
        (halo.y.clamp(0.0, 1.0) * 255.0) as u8,
        (halo.z.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

fn theme_bg_color32(theme: PortraitTheme) -> egui::Color32 {
    let (top, bot, _, _, _) = theme.palette_rgb();
    let mid = top.lerp(bot, 0.5);
    egui::Color32::from_rgb(
        (mid.x.clamp(0.0, 1.0) * 255.0) as u8,
        (mid.y.clamp(0.0, 1.0) * 255.0) as u8,
        (mid.z.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

fn octagon_points(rect: egui::Rect, cut: f32) -> Vec<egui::Pos2> {
    let c = cut.min(rect.width() * 0.28).min(rect.height() * 0.28);
    vec![
        egui::pos2(rect.min.x + c, rect.min.y),
        egui::pos2(rect.max.x - c, rect.min.y),
        egui::pos2(rect.max.x, rect.min.y + c),
        egui::pos2(rect.max.x, rect.max.y - c),
        egui::pos2(rect.max.x - c, rect.max.y),
        egui::pos2(rect.min.x + c, rect.max.y),
        egui::pos2(rect.min.x, rect.max.y - c),
        egui::pos2(rect.min.x, rect.min.y + c),
    ]
}

fn paint_sect_watermark(p: &egui::Painter, rect: egui::Rect, theme: PortraitTheme) {
    let accent = theme_accent_color32(theme).linear_multiply(0.28);
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;
    match theme {
        PortraitTheme::TianJian => {
            // Delicate vertical sword-aura hairline + crossguard hint
            p.line_segment([egui::pos2(c.x, c.y - r), egui::pos2(c.x, c.y + r)], egui::Stroke::new(1.0, accent));
            p.line_segment(
                [egui::pos2(c.x - r * 0.45, c.y + r * 0.35), egui::pos2(c.x + r * 0.45, c.y + r * 0.35)],
                egui::Stroke::new(1.0, accent),
            );
        }
        PortraitTheme::XuanLei => {
            // Subtle zig-zag thunder sigil hint
            let pts = vec![
                egui::pos2(c.x + r * 0.2, c.y - r * 0.8),
                egui::pos2(c.x - r * 0.25, c.y - r * 0.05),
                egui::pos2(c.x + r * 0.15, c.y + r * 0.05),
                egui::pos2(c.x - r * 0.2, c.y + r * 0.8),
            ];
            p.add(egui::Shape::line(pts, egui::Stroke::new(1.1, accent)));
        }
        PortraitTheme::LingXu => {
            p.circle_stroke(c, r * 0.78, egui::Stroke::new(1.0, accent));
            p.circle_filled(egui::pos2(c.x, c.y - r * 0.35), r * 0.12, accent);
            p.circle_stroke(egui::pos2(c.x, c.y + r * 0.35), r * 0.12, egui::Stroke::new(1.0, accent));
        }
        PortraitTheme::JiShi => {
            for i in 0..4 {
                let a = (i as f32) * (TAU * 0.25);
                let pt = egui::pos2(c.x + a.cos() * r * 0.55, c.y + a.sin() * r * 0.55);
                p.circle_stroke(pt, r * 0.24, egui::Stroke::new(0.9, accent));
            }
        }
        _ => {
            p.circle_stroke(c, r * 0.82, egui::Stroke::new(0.9, accent));
        }
    }
}

/// Allocate and paint one Guofeng jade/gold portrait frame inside `ui`, returning its `egui::Response`.
pub fn paint_guofeng_portrait_frame(
    ui: &mut egui::Ui,
    texture: Option<egui::TextureId>,
    spec: PortraitFrameSpec<'_>,
) -> egui::Response {
    let sense = if spec.clickable { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(spec.size, spec.size), sense);
    let p = ui.painter();
    let hovered = resp.hovered();

    let base_border = if spec.burn_active {
        EMBER_HI
    } else if let Some(g) = spec.grade {
        grade_color(g)
    } else {
        BORDER_GOLD
    };
    let border_col = if hovered { GOLD_HI } else { base_border };
    let accent_col = theme_accent_color32(spec.theme);
    let mat_bg = theme_bg_color32(spec.theme);
    let bevel = (spec.size * 0.14).clamp(5.0, 14.0);

    // 1. Soft dark shadow + outer jade-gold frame mat
    match spec.shape {
        PortraitFrameShape::OctagonJade => {
            let shadow = octagon_points(rect.translate(egui::vec2(0.0, 1.5)), bevel);
            p.add(egui::Shape::convex_polygon(
                shadow,
                egui::Color32::from_rgba_unmultiplied(4, 7, 14, 155),
                egui::Stroke::NONE,
            ));
            let outer = octagon_points(rect, bevel);
            p.add(egui::Shape::convex_polygon(outer, mat_bg, egui::Stroke::NONE));
        }
        PortraitFrameShape::CircularMedallion => {
            let r = spec.size * 0.5;
            p.circle_filled(rect.center() + egui::vec2(0.0, 1.5), r, egui::Color32::from_rgba_unmultiplied(4, 7, 14, 150));
            p.circle_filled(rect.center(), r, mat_bg);
        }
    }

    // 2. Portrait image (or sect watermark + calligraphic fallback glyph)
    let inner_pad = (spec.size * 0.055).clamp(2.0, 4.5);
    let img_rect = rect.shrink(inner_pad);
    if let Some(tid) = texture {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        match spec.shape {
            PortraitFrameShape::OctagonJade => {
                p.image(tid, img_rect, uv, egui::Color32::WHITE);
            }
            PortraitFrameShape::CircularMedallion => {
                let segs = 24u32;
                let c = img_rect.center();
                let rad = img_rect.width().min(img_rect.height()) * 0.5;
                let mut mesh = egui::Mesh::with_texture(tid);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: c,
                    uv: egui::pos2(0.5, 0.5),
                    color: egui::Color32::WHITE,
                });
                for i in 0..segs {
                    let a = (i as f32) * (TAU / segs as f32);
                    let (sa, ca) = a.sin_cos();
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: egui::pos2(c.x + ca * rad, c.y + sa * rad),
                        uv: egui::pos2(0.5 + ca * 0.5, 0.5 + sa * 0.5),
                        color: egui::Color32::WHITE,
                    });
                }
                for i in 0..segs {
                    let next = if i + 1 == segs { 1 } else { i + 2 };
                    mesh.indices.extend_from_slice(&[0, i + 1, next]);
                }
                p.add(egui::Shape::mesh(mesh));
            }
        }
        // Subtle top-to-bottom glossy glass sheen accent on hover
        if hovered {
            p.rect_filled(
                img_rect,
                3.0,
                egui::Color32::from_rgba_unmultiplied(255, 240, 200, 20),
            );
        }
    } else {
        p.rect_filled(img_rect, 4.0, BG_INSET);
        paint_sect_watermark(p, img_rect, spec.theme);
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            spec.fallback_glyph,
            egui::FontId::proportional((spec.size * 0.36).clamp(11.0, 28.0)),
            GOLD_HI,
        );
    }

    // 3. Multi-layer carved-jade & gilded filigree bezel stroke + corner rivets
    let stroke_w = if hovered { 2.0 } else { 1.55 };
    match spec.shape {
        PortraitFrameShape::OctagonJade => {
            let outer_pts = octagon_points(rect, bevel);
            let inner_pts = octagon_points(rect.shrink(2.2), (bevel - 1.4).max(3.0));
            // Mask outer corners cleanly so square texture edges never poke beyond the octagon bevel
            let mask_col = egui::Color32::from_rgba_unmultiplied(12, 18, 30, 235);
            let corners = [
                vec![rect.left_top(), outer_pts[0], outer_pts[7]],
                vec![rect.right_top(), outer_pts[2], outer_pts[1]],
                vec![rect.right_bottom(), outer_pts[4], outer_pts[3]],
                vec![rect.left_bottom(), outer_pts[6], outer_pts[5]],
            ];
            for tri in corners {
                p.add(egui::Shape::convex_polygon(tri, mask_col, egui::Stroke::NONE));
            }
            p.add(egui::Shape::closed_line(
                inner_pts,
                egui::Stroke::new(0.85, accent_col.linear_multiply(0.55)),
            ));
            p.add(egui::Shape::closed_line(
                outer_pts.clone(),
                egui::Stroke::new(stroke_w, border_col),
            ));
            // 4 gilt corner rivets on beveled facets
            let rivet_r = (spec.size * 0.032).clamp(1.4, 2.6);
            for &[a, b] in &[[0, 7], [1, 2], [3, 4], [5, 6]] {
                let mid = outer_pts[a].lerp(outer_pts[b], 0.5);
                p.circle_filled(mid, rivet_r, GOLD_HI);
            }
        }
        PortraitFrameShape::CircularMedallion => {
            let c = rect.center();
            let r = spec.size * 0.5;
            p.circle_stroke(c, (r - 2.2).max(2.0), egui::Stroke::new(0.9, accent_col.linear_multiply(0.55)));
            p.circle_stroke(c, r - 0.8, egui::Stroke::new(stroke_w, border_col));
            // 4 cardinal jade-gold beads around medallion rim
            let bead_r = (spec.size * 0.036).clamp(1.3, 2.5);
            for i in 0..4 {
                let a = (i as f32) * (TAU * 0.25);
                p.circle_filled(egui::pos2(c.x + a.cos() * (r - 1.2), c.y + a.sin() * (r - 1.2)), bead_r, GOLD_HI);
            }
        }
    }

    // 4. Optional top-left burn ember spark
    if spec.burn_active {
        let sp = egui::pos2(rect.min.x + bevel * 0.85, rect.min.y + bevel * 0.85);
        p.circle_filled(sp, (spec.size * 0.065).clamp(2.5, 4.8), EMBER_HI);
        p.circle_filled(sp, (spec.size * 0.032).clamp(1.2, 2.4), GOLD_HI);
    }

    // 5. Optional bottom-right miniature Guofeng vermilion/gold seal stamp (`印章`)
    if let Some(badge) = spec.badge {
        if !badge.is_empty() {
            let b_sz = (spec.size * 0.28).clamp(13.5, 22.0);
            let badge_rect = egui::Rect::from_min_size(
                egui::pos2(rect.max.x - b_sz - 0.5, rect.max.y - b_sz * 0.92 - 0.5),
                egui::vec2(b_sz, b_sz * 0.92),
            );
            let seal_fill = if spec.burn_active {
                egui::Color32::from_rgba_unmultiplied(150, 32, 24, 240)
            } else {
                egui::Color32::from_rgba_unmultiplied(16, 22, 38, 238)
            };
            p.rect_filled(badge_rect, 3.0, seal_fill);
            p.rect_stroke(
                badge_rect,
                3.0,
                egui::Stroke::new(0.95, border_col),
                egui::StrokeKind::Inside,
            );
            p.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge,
                egui::FontId::proportional((b_sz * 0.60).clamp(8.5, 13.0)),
                GOLD_HI,
            );
        }
    }

    resp
}
