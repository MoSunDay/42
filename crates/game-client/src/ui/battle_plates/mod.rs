//! Pure-functional `egui 0.36` battlefield unit overhead vital bars (HP + ally MP)
//! and underfoot single-line nameplates with deterministic collision-free 2D layout.
//!
//! Visual presentation:
//! - Above every unit head: crisp vital bars (all allies — characters & pets — display BOTH HP 血条 + MP 蓝条;
//!   enemies display HP 血条 + wild capture badges when capturable).
//! - Below every unit feet: crisp dark-ink pill displaying the full character or pet name without wrapping or overlap.

pub mod layout;

use std::sync::Arc;

use crate::battle_scene::BattleClientState;
use crate::ui::ui_battle_target::PendingBattleAction;
use crate::ui::ui_theme::{BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI};

pub use layout::{
    battle_hud_exclusion_rects, compute_battle_plate_layouts, format_unit_plate_name,
    resolve_non_overlapping_rects, unit_live_world_pos, unit_plate_name_color,
    BattleUnitPlateLayout,
};
use layout::{
    build_measured_plates, solve_layouts, MeasuredUnitPlate, BAR_GAP_Y, BAR_PAD_X, BAR_PAD_Y,
    HP_BAR_H, MP_BAR_H,
};

const ALLY_HP_COL: egui::Color32 = egui::Color32::from_rgb(46, 212, 138);
const ALLY_MP_COL: egui::Color32 = egui::Color32::from_rgb(48, 142, 250);
const ALLY_MP_DEAD_COL: egui::Color32 = egui::Color32::from_rgb(36, 92, 168);
const ENEMY_HP_COL: egui::Color32 = egui::Color32::from_rgb(224, 66, 72);
const SHIELD_SHEEN_COL: egui::Color32 = egui::Color32::from_rgb(226, 238, 255);
const ALLY_HP_TRACK: egui::Color32 = egui::Color32::from_rgb(16, 28, 32);
const ALLY_MP_TRACK: egui::Color32 = egui::Color32::from_rgb(14, 24, 46);
const ENEMY_HP_TRACK: egui::Color32 = egui::Color32::from_rgb(32, 16, 20);
fn plate_bg() -> egui::Color32 { egui::Color32::from_rgba_unmultiplied(8, 12, 22, 218) }

fn paint_vital_bar_plate(
    painter: &egui::Painter,
    layout: &BattleUnitPlateLayout,
    m: &MeasuredUnitPlate,
) {
    let stroke_col = if layout.is_selected {
        GOLD_HI
    } else if layout.is_ally {
        JADE_HI.linear_multiply(0.75)
    } else {
        BORDER_SUBTLE
    };
    let stroke_w = if layout.is_selected { 1.25 } else { 0.85 };
    painter.rect_filled(layout.bar_rect, 3.0, plate_bg());
    painter.rect_stroke(
        layout.bar_rect,
        3.0,
        egui::Stroke::new(stroke_w, stroke_col),
        egui::StrokeKind::Inside,
    );

    let mut y = layout.bar_rect.min.y + BAR_PAD_Y;
    for (galley, col) in &m.badge_galleys {
        let bx = layout.bar_rect.center().x - galley.size().x * 0.5;
        painter.galley(egui::pos2(bx, y), Arc::clone(galley), *col);
        y += galley.size().y + 1.5;
    }

    let inner_x = layout.bar_rect.min.x + BAR_PAD_X;
    let inner_w = (layout.bar_rect.width() - BAR_PAD_X * 2.0).max(8.0);

    // 1. HP Bar (血条) — emerald green for allies, crimson red for enemies
    let hp_rect = egui::Rect::from_min_size(egui::pos2(inner_x, y), egui::vec2(inner_w, HP_BAR_H));
    painter.rect_filled(hp_rect, 1.8, if layout.is_ally { ALLY_HP_TRACK } else { ENEMY_HP_TRACK });
    if layout.hp_frac > 0.0 {
        let fill = egui::Rect::from_min_size(
            hp_rect.min,
            egui::vec2(hp_rect.width() * layout.hp_frac, hp_rect.height()),
        );
        painter.rect_filled(fill, 1.8, if layout.is_ally { ALLY_HP_COL } else { ENEMY_HP_COL });
        if layout.has_shield {
            let sheen = egui::Rect::from_min_size(hp_rect.min, egui::vec2(hp_rect.width(), 2.5));
            painter.rect_filled(sheen, 1.0, SHIELD_SHEEN_COL);
        }
    }

    // 2. MP Bar (蓝条) — displayed on ALL ally characters AND ALL ally pets
    if layout.show_mp_bar {
        let mp_y = y + HP_BAR_H + BAR_GAP_Y;
        let mp_rect =
            egui::Rect::from_min_size(egui::pos2(inner_x, mp_y), egui::vec2(inner_w, MP_BAR_H));
        painter.rect_filled(mp_rect, 1.8, ALLY_MP_TRACK);
        if layout.mp_frac > 0.0 {
            let mp_col = if layout.alive { ALLY_MP_COL } else { ALLY_MP_DEAD_COL };
            let fill = egui::Rect::from_min_size(
                mp_rect.min,
                egui::vec2(mp_rect.width() * layout.mp_frac, mp_rect.height()),
            );
            painter.rect_filled(fill, 1.8, mp_col);
        }
    }

    // 3. Compact Status Micro-Badges (up to 4 crisp 12px color-coded seals directly below vital bars)
    if !m.status_chips.is_empty() {
        let chip_y = if layout.show_mp_bar {
            y + HP_BAR_H + BAR_GAP_Y + MP_BAR_H + 2.0
        } else {
            y + HP_BAR_H + 2.0
        };
        let chip_w = 14.2_f32;
        let total_w = m.status_chips.len() as f32 * (chip_w + 1.5) - 1.5;
        let mut cx = layout.bar_rect.center().x - total_w * 0.5;
        for (txt, col) in &m.status_chips {
            let cr = egui::Rect::from_min_size(egui::pos2(cx, chip_y), egui::vec2(chip_w, 11.0));
            painter.rect_filled(cr, 2.5, egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 36));
            painter.rect_stroke(cr, 2.5, egui::Stroke::new(0.75, col.linear_multiply(0.85)), egui::StrokeKind::Inside);
            painter.text(cr.center(), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(8.0), *col);
            cx += chip_w + 1.5;
        }
    }
}

fn paint_name_pill(
    painter: &egui::Painter,
    layout: &BattleUnitPlateLayout,
    m: &MeasuredUnitPlate,
) {
    let stroke_col = if layout.is_selected {
        GOLD_HI
    } else if layout.is_self {
        BORDER_GOLD
    } else if layout.is_ally {
        egui::Color32::from_rgba_unmultiplied(88, 184, 218, 155)
    } else {
        egui::Color32::from_rgba_unmultiplied(186, 94, 102, 138)
    };
    let stroke_w = if layout.is_selected {
        1.2
    } else if layout.is_self {
        1.0
    } else {
        0.85
    };
    painter.rect_filled(layout.name_rect, 3.5, plate_bg());
    painter.rect_stroke(
        layout.name_rect,
        3.5,
        egui::Stroke::new(stroke_w, stroke_col),
        egui::StrokeKind::Inside,
    );

    if let Some(galley) = &m.name_galley {
        let pos = egui::pos2(
            layout.name_rect.center().x - galley.size().x * 0.5,
            layout.name_rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(pos, Arc::clone(galley), m.name_color);
    }
}

/// Render collision-free overhead HP/(ally MP) bars and underfoot single-line nameplates
/// for EVERY character and pet on the battlefield.
pub fn render_battlefield_unit_plates(
    ctx: &egui::Context,
    battle: &BattleClientState,
    pending_action: Option<&PendingBattleAction>,
    pulse: f32,
) -> Vec<BattleUnitPlateLayout> {
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("xm_battle_unit_plates"),
    ));
    let measured = build_measured_plates(battle, screen, pending_action, pulse, Some(&painter));
    let layouts = solve_layouts(battle, &measured, screen);
    for (layout, m) in layouts.iter().zip(measured.iter()) {
        paint_vital_bar_plate(&painter, layout, m);
        paint_name_pill(&painter, layout, m);
    }
    layouts
}
