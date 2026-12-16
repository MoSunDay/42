//! 6-Axis Guofeng Bagua Jade Combat Radar Chart (`气血/物攻/法攻/物防/法防/速度`).
//!
//! Supports both full Workbench inspection mode (with numeric labels, hover telemetry & legend)
//! and compact mode (for Battle Summon & Capture Showcase dialogs), plus dual-pet overlay.

use std::f32::consts::TAU;

use crate::ui::typography::{font_body};
use crate::ui::ui_theme::{
    BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Six canonical Guofeng stat labels ordered clockwise from top (`-90 deg`).
pub const SIX_STAT_LABELS: [&str; 6] = ["气血", "物攻", "速度", "法攻", "法防", "物防"];

/// Reorder `[HP, PATK, MATK, PDEF, MDEF, SPD]` into harmonious hexagonal pairs:
/// Top=`气血`, Top-Right=`物攻`, Bot-Right=`速度`, Bot=`法攻`, Bot-Left=`法防`, Top-Left=`物防`.
const AXIS_ORDER: [usize; 6] = [0, 1, 5, 2, 4, 3];

/// Immutable data series for one radar polygon.
#[derive(Debug, Clone)]
pub struct PetRadarSeries<'a> {
    pub label: &'a str,
    /// Normalized `[HP, PATK, MATK, PDEF, MDEF, SPD]` in `[0.12, 1.0]`.
    pub norm: [f32; 6],
    /// Raw values `[HP, PATK, MATK, PDEF, MDEF, SPD]` for hover/value readout.
    pub raw: Option<[u32; 6]>,
    pub accent: egui::Color32,
}

/// Paint a refined 6-axis Guofeng Bagua Jade radar chart inside `ui`.
pub fn paint_pet_six_axis_radar(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    primary: &PetRadarSeries<'_>,
    overlay: Option<&PetRadarSeries<'_>>,
    burn_active: bool,
    compact: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    let center = rect.center() + egui::vec2(0.0, if compact { 1.0 } else { 2.0 });
    let radius = (size.x.min(size.y) * if compact { 0.31 } else { 0.33 }).max(28.0);

    let pt = |axis_idx: usize, ratio: f32| -> egui::Pos2 {
        let ang = -TAU * 0.25 + (axis_idx as f32) * (TAU / 6.0);
        egui::pos2(center.x + ang.cos() * radius * ratio, center.y + ang.sin() * radius * ratio)
    };

    // 1. Carved Xuanqing-jade Bagua dial disc + subtle concentric glow
    let disc_r = radius * 1.08;
    p.circle_filled(center, disc_r, egui::Color32::from_rgba_unmultiplied(12, 22, 34, 188));
    p.circle_filled(center, radius * 0.56, egui::Color32::from_rgba_unmultiplied(24, 48, 56, 56));
    let rim_col = if burn_active {
        EMBER_HI.linear_multiply(0.75)
    } else {
        BORDER_GOLD.linear_multiply(0.50)
    };
    p.circle_stroke(center, disc_r, egui::Stroke::new(1.0, rim_col));
    p.circle_stroke(
        center,
        disc_r + 2.5,
        egui::Stroke::new(0.6, JADE_HI.linear_multiply(if burn_active { 0.35 } else { 0.24 })),
    );

    // 2. Three nested hexagonal jade web rings (33% / 66% / 100%) + 6 radial jade bones
    for &(ring_ratio, alpha) in &[(0.33_f32, 0.34_f32), (0.66, 0.52), (1.0, 0.80)] {
        let hex: Vec<egui::Pos2> = (0..6).map(|i| pt(i, ring_ratio)).collect();
        p.add(egui::Shape::closed_line(
            hex,
            egui::Stroke::new(
                if ring_ratio > 0.9 { 0.95 } else { 0.75 },
                BORDER_SUBTLE.linear_multiply(alpha),
            ),
        ));
    }
    for i in 0..6 {
        let end = pt(i, 1.0);
        p.line_segment([center, end], egui::Stroke::new(0.7, BORDER_SUBTLE.linear_multiply(0.55)));
        p.circle_filled(end, 1.6, BORDER_GOLD.linear_multiply(0.65));
    }

    // 3. Optional secondary overlay (role benchmark or second fusion parent)
    if let Some(ov) = overlay {
        let ov_pts: Vec<egui::Pos2> = (0..6)
            .map(|i| pt(i, ov.norm[AXIS_ORDER[i]].clamp(0.12, 1.0)))
            .collect();
        let fill = egui::Color32::from_rgba_unmultiplied(ov.accent.r(), ov.accent.g(), ov.accent.b(), 36);
        p.add(egui::Shape::convex_polygon(
            ov_pts.clone(),
            fill,
            egui::Stroke::new(1.1, ov.accent.linear_multiply(0.72)),
        ));
        for &v in &ov_pts {
            p.circle_filled(v, 2.0, ov.accent.linear_multiply(0.85));
        }
    }

    // 4. Primary pet 6-axis polygon with luminous mineral tint + gilded vertex pearls
    let pri_pts: Vec<egui::Pos2> = (0..6)
        .map(|i| pt(i, primary.norm[AXIS_ORDER[i]].clamp(0.12, 1.0)))
        .collect();
    let pri_fill = egui::Color32::from_rgba_unmultiplied(
        primary.accent.r(),
        primary.accent.g(),
        primary.accent.b(),
        84,
    );
    p.add(egui::Shape::convex_polygon(
        pri_pts.clone(),
        pri_fill,
        egui::Stroke::new(1.85, primary.accent),
    ));

    let inner_pts: Vec<egui::Pos2> = (0..6)
        .map(|i| pt(i, (primary.norm[AXIS_ORDER[i]] * 0.62).clamp(0.08, 0.92)))
        .collect();
    p.add(egui::Shape::closed_line(
        inner_pts,
        egui::Stroke::new(0.75, GOLD_HI.linear_multiply(0.32)),
    ));

    // 5. Vertex pearls & axis labels
    let lbl_font = font_body(if compact { 9.2 } else { 10.2 });
    let num_font = super::font_numeric_in(ui.ctx(), if compact { 8.5 } else { 9.5 });
    for i in 0..6 {
        let vp = pri_pts[i];
        p.circle_filled(vp, if compact { 2.5 } else { 3.2 }, GOLD_HI);
        p.circle_stroke(
            vp,
            if compact { 3.5 } else { 4.4 },
            egui::Stroke::new(0.8, primary.accent.linear_multiply(0.65)),
        );

        let lp = pt(i, if compact { 1.32 } else { 1.30 });
        let raw_idx = AXIS_ORDER[i];
        if !compact {
            if let Some(raw) = primary.raw {
                p.text(
                    lp + egui::vec2(0.0, -5.0),
                    egui::Align2::CENTER_CENTER,
                    SIX_STAT_LABELS[i],
                    lbl_font.clone(),
                    TEXT_SECONDARY,
                );
                p.text(
                    lp + egui::vec2(0.0, 6.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{}", raw[raw_idx]),
                    num_font.clone(),
                    TEXT_PRIMARY,
                );
                continue;
            }
        }
        p.text(
            lp,
            egui::Align2::CENTER_CENTER,
            SIX_STAT_LABELS[i],
            lbl_font.clone(),
            TEXT_PRIMARY,
        );
    }

    p.circle_filled(center, 2.0, if burn_active { EMBER_HI } else { GOLD_HI.linear_multiply(0.75) });

    if resp.hovered() {
        resp.clone().on_hover_ui(|ui| {
            ui.colored_label(GOLD_HI, format!("六维战力详析 · {}", primary.label));
            if let Some(raw) = primary.raw {
                for i in 0..6 {
                    let ri = AXIS_ORDER[i];
                    let pct = (primary.norm[ri] * 100.0).round() as u32;
                    let cmp = overlay
                        .and_then(|o| o.raw.map(|r| r[ri]))
                        .map(|v| format!("  (对照 {v})"))
                        .unwrap_or_default();
                    ui.label(format!("{}：{}  [{}%]{cmp}", SIX_STAT_LABELS[i], raw[ri], pct));
                }
            }
            if let Some(ov) = overlay {
                ui.colored_label(ov.accent, format!("叠加虚影：{}", ov.label));
            }
        });
    }

    resp
}
