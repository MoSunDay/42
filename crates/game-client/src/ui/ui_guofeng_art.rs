//! Pure-Functional Guofeng Painted Art & Architectural Primitives for Core System Modals.
//!
//! Eliminates dead-black empty states and monotone button walls across all flagship interfaces:
//! - Hand-painted Kyushu Mountain & River Scroll Map Canvas (`paint_kyushu_map_canvas`)
//! - Daoist Formation 3D Showcase Stage Pedestal (`paint_stage_pedestal_backdrop`)
//! - Ink-line Empty Equipment Silhouettes (`paint_equip_slot_silhouette`)
//! - Luminous Empty-State Medallion with CTA (`paint_empty_state_medallion`)
//! - Carved 5-Axis Jade Pentagon Radar Dial (`paint_five_axis_jade_radar`)
//! - Unified Scroll Header Bar (`paint_modal_scroll_header`)

use std::f32::consts::TAU;

use game_data::EquipSlot;

use crate::assets::catalog::AssetCatalog;
use crate::ui::typography::{rich_caption, rich_heading_in};
use crate::ui::ui_skin::{paint_inline_emblem, paint_skinned_divider, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, TEXT_PRIMARY,
};

/// Unified Guofeng calligraphy/serif scroll modal header bar. Returns `true` if close was clicked.
#[allow(clippy::too_many_arguments)]
pub fn paint_modal_scroll_header(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    emblem_id: &str,
    title: &str,
    subtitle: &str,
    divider_width: f32,
) -> bool {
    let mut close_clicked = false;
    ui.horizontal(|ui| {
        paint_inline_emblem(ui, skin, catalog, emblem_id, 20.0);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(rich_heading_in(ui.ctx(), title, 15.5, GOLD_HI));
            if !subtitle.is_empty() {
                ui.label(rich_caption(subtitle).size(10.5));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if skinned_button(
                ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                "关闭", egui::vec2(62.0, 26.0), TEXT_PRIMARY, 11.5, true,
            )
            .clicked()
            {
                close_clicked = true;
            }
        });
    });
    ui.add_space(4.0);
    paint_skinned_divider(ui, skin, catalog, divider_width);
    ui.add_space(6.0);
    close_clicked
}

/// Luminous Guofeng empty-state medallion replacing cold black voids. Returns `true` if CTA clicked.
pub fn paint_empty_state_medallion(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    glyph: &str,
    title: &str,
    hint: &str,
    cta_label: Option<&str>,
) -> bool {
    let mut cta_clicked = false;
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(15, 22, 36, 172))
        .stroke(egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.42)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2((width - 28.0).max(80.0), (height - 24.0).max(60.0)));
            ui.vertical_centered(|ui| {
                ui.add_space(((height - 118.0) * 0.35).max(4.0));
                let (m_rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                let p = ui.painter();
                let c = m_rect.center();
                p.circle_filled(c, 22.0, egui::Color32::from_rgba_unmultiplied(28, 54, 62, 115));
                p.circle_stroke(c, 22.0, egui::Stroke::new(1.1, JADE_HI.linear_multiply(0.55)));
                p.circle_stroke(c, 17.0, egui::Stroke::new(0.7, BORDER_GOLD.linear_multiply(0.45)));
                p.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    egui::FontId::proportional(18.0),
                    GOLD_HI.linear_multiply(0.88),
                );
                ui.add_space(6.0);
                ui.label(rich_heading_in(ui.ctx(), title, 12.5, TEXT_PRIMARY));
                ui.add_space(2.0);
                ui.label(rich_caption(hint).size(10.5));
                if let Some(cta) = cta_label {
                    ui.add_space(7.0);
                    let btn = egui::Button::new(egui::RichText::new(cta).size(11.0).color(GOLD_HI))
                        .fill(egui::Color32::from_rgba_unmultiplied(44, 34, 18, 220))
                        .stroke(egui::Stroke::new(1.0, BORDER_GOLD))
                        .corner_radius(egui::CornerRadius::same(5));
                    if ui.add(btn).clicked() {
                        cta_clicked = true;
                    }
                }
            });
        });
    cta_clicked
}

/// Glowing Xianxia Daoist formation stage backdrop behind 3D hero, pet, or market try-on previews.
pub fn paint_stage_pedestal_backdrop(
    painter: &egui::Painter,
    rect: egui::Rect,
    accent: egui::Color32,
    time_sec: f32,
) {
    // Deep celadon-ink gradient strata (zero pure-black flat box)
    painter.rect_filled(rect, 7.0, egui::Color32::from_rgb(13, 21, 34));
    let top_haze = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), rect.height() * 0.56));
    painter.rect_filled(
        top_haze,
        7.0,
        egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 20),
    );
    // Luminous Daoist pedestal ellipse near bottom
    let ped_c = egui::pos2(rect.center().x, rect.max.y - rect.height() * 0.16);
    let rx = rect.width() * 0.40;
    let ry = (rect.height() * 0.085).clamp(7.0, 18.0);
    for &(scale, alpha) in &[(1.18, 26u8), (0.94, 48), (0.68, 72)] {
        let pts: Vec<egui::Pos2> = (0..28)
            .map(|i| {
                let a = (i as f32 / 28.0) * TAU;
                egui::pos2(ped_c.x + a.cos() * rx * scale, ped_c.y + a.sin() * ry * scale)
            })
            .collect();
        painter.add(egui::Shape::closed_line(
            pts,
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha)),
        ));
    }
    // Subtle rotating rune ticks along outer pedestal ring
    let rot = time_sec * 0.35;
    for k in 0..8 {
        let a = rot + (k as f32) * (TAU / 8.0);
        let p0 = egui::pos2(ped_c.x + a.cos() * rx * 0.94, ped_c.y + a.sin() * ry * 0.94);
        let p1 = egui::pos2(ped_c.x + a.cos() * rx * 1.12, ped_c.y + a.sin() * ry * 1.12);
        painter.line_segment(
            [p0, p1],
            egui::Stroke::new(1.1, GOLD_HI.linear_multiply(0.42)),
        );
    }
    // Delicate corner cloud brackets
    let m = 6.0;
    let corner_col = BORDER_GOLD.linear_multiply(0.55);
    for (cx, cy, dx, dy) in [
        (rect.min.x + m, rect.min.y + m, 9.0, 9.0),
        (rect.max.x - m, rect.min.y + m, -9.0, 9.0),
        (rect.min.x + m, rect.max.y - m, 9.0, -9.0),
        (rect.max.x - m, rect.max.y - m, -9.0, -9.0),
    ] {
        painter.line_segment([egui::pos2(cx, cy), egui::pos2(cx + dx, cy)], egui::Stroke::new(1.1, corner_col));
        painter.line_segment([egui::pos2(cx, cy), egui::pos2(cx, cy + dy)], egui::Stroke::new(1.1, corner_col));
    }
    painter.rect_stroke(rect, 7.0, egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.7)), egui::StrokeKind::Inside);
}

/// Delicate Guofeng ink-line silhouette for an empty equipment slot (`武器/头盔/铠甲/项链/腰带/鞋子`).
pub fn paint_equip_slot_silhouette(
    painter: &egui::Painter,
    rect: egui::Rect,
    slot: EquipSlot,
    accent: egui::Color32,
) {
    let c = rect.center();
    let s = (rect.width().min(rect.height()) * 0.30).max(7.0);
    let st = egui::Stroke::new(1.3, accent.linear_multiply(0.55));
    match slot {
        EquipSlot::Weapon => {
            painter.line_segment([egui::pos2(c.x - s, c.y + s), egui::pos2(c.x + s, c.y - s)], st);
            painter.line_segment([egui::pos2(c.x - s * 0.55, c.y + s * 0.12), egui::pos2(c.x - s * 0.08, c.y + s * 0.58)], st);
        }
        EquipSlot::Helmet => {
            let pts = vec![
                egui::pos2(c.x - s * 0.78, c.y + s * 0.55),
                egui::pos2(c.x - s * 0.72, c.y - s * 0.25),
                egui::pos2(c.x, c.y - s * 0.85),
                egui::pos2(c.x + s * 0.72, c.y - s * 0.25),
                egui::pos2(c.x + s * 0.78, c.y + s * 0.55),
            ];
            painter.add(egui::Shape::closed_line(pts, st));
        }
        EquipSlot::Armor => {
            let pts = vec![
                egui::pos2(c.x - s * 0.82, c.y - s * 0.52),
                egui::pos2(c.x - s * 0.35, c.y - s * 0.75),
                egui::pos2(c.x + s * 0.35, c.y - s * 0.75),
                egui::pos2(c.x + s * 0.82, c.y - s * 0.52),
                egui::pos2(c.x + s * 0.62, c.y + s * 0.78),
                egui::pos2(c.x - s * 0.62, c.y + s * 0.78),
            ];
            painter.add(egui::Shape::closed_line(pts, st));
        }
        EquipSlot::Necklace => {
            painter.circle_stroke(egui::pos2(c.x, c.y - s * 0.12), s * 0.64, st);
            painter.circle_filled(egui::pos2(c.x, c.y + s * 0.62), s * 0.24, accent.linear_multiply(0.42));
        }
        EquipSlot::Belt => {
            let band = egui::Rect::from_center_size(c, egui::vec2(s * 1.85, s * 0.68));
            painter.rect_stroke(band, 3.0, st, egui::StrokeKind::Inside);
            painter.circle_stroke(c, s * 0.25, st);
        }
        EquipSlot::Boots => {
            let pts = vec![
                egui::pos2(c.x - s * 0.42, c.y - s * 0.75),
                egui::pos2(c.x + s * 0.18, c.y - s * 0.75),
                egui::pos2(c.x + s * 0.18, c.y + s * 0.25),
                egui::pos2(c.x + s * 0.85, c.y + s * 0.42),
                egui::pos2(c.x + s * 0.85, c.y + s * 0.76),
                egui::pos2(c.x - s * 0.45, c.y + s * 0.76),
            ];
            painter.add(egui::Shape::closed_line(pts, st));
        }
    }
}

/// Refined 5-axis carved jade & gold pentagon radar dial for Sect Initiation Hall.
pub fn paint_five_axis_jade_radar(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    labels: &[&str; 5],
    values: [u8; 5],
    accent: egui::Color32,
) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    let center = rect.center() + egui::vec2(0.0, 4.0);
    let radius = (size.x.min(size.y) * 0.34).max(36.0);
    let pt = |idx: usize, ratio: f32| -> egui::Pos2 {
        let ang = -TAU * 0.25 + (idx as f32) * (TAU / 5.0);
        egui::pos2(center.x + ang.cos() * radius * ratio, center.y + ang.sin() * radius * ratio)
    };
    // Carved jade backdrop disc
    p.circle_filled(center, radius * 1.08, egui::Color32::from_rgba_unmultiplied(14, 24, 38, 170));
    p.circle_stroke(center, radius * 1.08, egui::Stroke::new(0.85, BORDER_GOLD.linear_multiply(0.45)));
    for &(ring, alpha) in &[(0.34_f32, 0.35), (0.67, 0.50), (1.0, 0.75)] {
        let poly: Vec<egui::Pos2> = (0..5).map(|i| pt(i, ring)).collect();
        p.add(egui::Shape::closed_line(poly, egui::Stroke::new(0.85, BORDER_SUBTLE.linear_multiply(alpha))));
    }
    for i in 0..5 {
        p.line_segment([center, pt(i, 1.0)], egui::Stroke::new(0.7, BORDER_SUBTLE.linear_multiply(0.55)));
    }
    let val_poly: Vec<egui::Pos2> = (0..5)
        .map(|i| pt(i, (values[i] as f32 / 100.0).clamp(0.12, 1.0)))
        .collect();
    p.add(egui::Shape::convex_polygon(
        val_poly.clone(),
        egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 82),
        egui::Stroke::new(1.8, accent),
    ));
    for (i, &vp) in val_poly.iter().enumerate() {
        p.circle_filled(vp, 3.0, GOLD_HI);
        let lp = pt(i, 1.28);
        p.text(
            lp,
            egui::Align2::CENTER_CENTER,
            format!("{} {}", labels[i], values[i]),
            egui::FontId::proportional(10.0),
            TEXT_PRIMARY,
        );
    }
}

