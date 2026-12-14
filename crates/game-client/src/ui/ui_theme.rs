//! Unified Dark-Ink & Gold-Jade Guofeng Theme for Native `egui 0.36` UI screens.
//!
//! Mirrors the browser design-system palette (`styles/tokens.css`):
//! - Deep abyss ink panels (`#0a0f1d` / `#10172b`) with warm gilt borders (`#dfb354`)
//! - Canonical 天干五品（戊/丁/丙/乙/甲）quality colors, Guofeng seal stamps, and burn ember accent
//! - Custom rounded progress bars for HP / MP / Rage / Artifact Charges / Roll Percentiles
//! - Reusable Guofeng card containers & anchored window builders eliminating overlap clutter

use game_data::Grade;

pub const BG_PANEL: egui::Color32 = egui::Color32::from_rgb(10, 15, 29);
pub const BG_CARD: egui::Color32 = egui::Color32::from_rgb(16, 23, 43);
pub const BG_INSET: egui::Color32 = egui::Color32::from_rgb(7, 11, 22);
pub const BORDER_GOLD: egui::Color32 = egui::Color32::from_rgb(223, 179, 84);
pub const BORDER_SUBTLE: egui::Color32 = egui::Color32::from_rgb(64, 78, 112);

pub const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(236, 241, 249);
pub const TEXT_SECONDARY: egui::Color32 = egui::Color32::from_rgb(165, 180, 204);
pub const GOLD_HI: egui::Color32 = egui::Color32::from_rgb(255, 241, 188);
pub const JADE_HI: egui::Color32 = egui::Color32::from_rgb(125, 211, 252);
pub const SAFE_HI: egui::Color32 = egui::Color32::from_rgb(52, 211, 153);
pub const PVP_HI: egui::Color32 = egui::Color32::from_rgb(248, 113, 113);
pub const EMBER_HI: egui::Color32 = egui::Color32::from_rgb(249, 115, 22);

/// Canonical quality color for 五品（戊/丁/丙/乙/甲）equipment, gems, artifacts, pets & medicines.
pub const fn grade_color(grade: Grade) -> egui::Color32 {
    match grade {
        Grade::Wu => egui::Color32::from_rgb(154, 150, 140),   // 戊品 · 素灰
        Grade::Ding => egui::Color32::from_rgb(108, 168, 226), // 丁品 · 青蓝
        Grade::Bing => egui::Color32::from_rgb(52, 211, 153),  // 丙品 · 碧玉（首阶可交易）
        Grade::Yi => egui::Color32::from_rgb(192, 132, 252),   // 乙品 · 紫霄
        Grade::Jia => egui::Color32::from_rgb(251, 191, 36),   // 甲品 · 仙金
    }
}

/// Recessed seal background tint for Guofeng square TianGan stamp badges (`[甲]..[戊]`).
pub const fn grade_seal_bg(grade: Grade) -> egui::Color32 {
    match grade {
        Grade::Wu => egui::Color32::from_rgb(38, 37, 34),
        Grade::Ding => egui::Color32::from_rgb(20, 38, 62),
        Grade::Bing => egui::Color32::from_rgb(16, 52, 44),
        Grade::Yi => egui::Color32::from_rgb(46, 24, 72),
        Grade::Jia => egui::Color32::from_rgb(94, 30, 18), // 朱印金字
    }
}

/// Canonical tradability badge label under the XianEquip rule (`丙品起自由可交易`, `戊/丁绑定`).
pub const fn grade_trade_badge(grade: Grade) -> &'static str {
    if grade.is_tradable() {
        "丙+可交易"
    } else {
        "绑定"
    }
}

/// Paint a crisp square Guofeng TianGan seal stamp (`甲 / 乙 / 丙 / 丁 / 戊`) with double-line rim.
pub fn render_tiangan_seal(ui: &mut egui::Ui, grade: Grade) -> egui::Response {
    let fg = grade_color(grade);
    let bg = grade_seal_bg(grade);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 20.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, bg);
    p.rect_stroke(rect, 3.0, egui::Stroke::new(1.2, fg), egui::StrokeKind::Inside);
    p.rect_stroke(
        rect.shrink(2.0),
        2.0,
        egui::Stroke::new(0.5, fg.linear_multiply(0.65)),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        grade.zh_name(),
        egui::FontId::proportional(11.5),
        fg,
    );
    resp.on_hover_text(format!("{} · {}", grade.zh_title(), grade_trade_badge(grade)))
}

/// Apply the unified Guofeng Dark-Ink & Gold-Jade visual style onto an `egui::Context`.
pub fn apply_guofeng_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_PANEL;
    visuals.faint_bg_color = BG_CARD;
    visuals.extreme_bg_color = BG_INSET;
    visuals.window_stroke = egui::Stroke::new(1.2, BORDER_GOLD);
    visuals.window_corner_radius = egui::CornerRadius::same(8);
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = egui::Color32::from_rgb(120, 84, 24);
    visuals.selection.stroke = egui::Stroke::new(1.0, GOLD_HI);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(22, 31, 56);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(138, 108, 52));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(38, 50, 86);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.2, GOLD_HI);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(148, 102, 24);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.4, GOLD_HI);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);

    ctx.set_visuals(visuals);
}

/// Standard Guofeng recessed card frame with customizable accent border color.
pub fn guofeng_card_frame(border: egui::Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 7))
}

/// Render a crisp rounded stat progress bar (HP / MP / Rage / Charge / Roll Percentile).
pub fn render_stat_bar(
    ui: &mut egui::Ui,
    label: &str,
    cur: u32,
    max: u32,
    fill_color: egui::Color32,
    width: f32,
) {
    let denom = max.max(1) as f32;
    let frac = (cur as f32 / denom).clamp(0.0, 1.0);
    let desired = egui::vec2(width, 15.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, BG_INSET);
    let fill_rect = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * frac, rect.height()));
    painter.rect_filled(fill_rect, 4.0, fill_color);
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(0.8, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{label} {cur}/{max}"),
        egui::FontId::proportional(10.5),
        TEXT_PRIMARY,
    );
}

/// Compact parameterized dark-ink frame helper shared across HUD/Bag/Battle.
pub fn boxed_frame(fill: egui::Color32, stroke: egui::Color32, width: f32, radius: u8, mx: i8, my: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(width, stroke))
        .corner_radius(egui::CornerRadius::same(radius))
        .inner_margin(egui::Margin::symmetric(mx, my))
}

/// Paint a rounded bordered procedural texture tile with centered text fallback.
#[allow(clippy::too_many_arguments)]
pub fn paint_tex_tile(
    p: &egui::Painter,
    rect: egui::Rect,
    tid: Option<egui::TextureId>,
    bg: egui::Color32,
    stroke: egui::Color32,
    radius: f32,
    fallback: &str,
    font_px: f32,
    fg: egui::Color32,
) {
    p.rect_filled(rect, radius, bg);
    if let Some(id) = tid {
        p.image(id, rect.shrink(1.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    } else if !fallback.is_empty() {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, fallback, egui::FontId::proportional(font_px), fg);
    }
    p.rect_stroke(rect, radius, egui::Stroke::new(1.2, stroke), egui::StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guofeng_theme_applies_dark_ink_gold_visuals_and_distinct_grade_colors() {
        let ctx = egui::Context::default();
        apply_guofeng_theme(&ctx);
        let vis = ctx.style_of(egui::Theme::Dark).visuals.clone();
        assert_eq!(vis.window_fill, BG_PANEL);
        assert_eq!(vis.window_stroke.color, BORDER_GOLD);
        let grades = [Grade::Wu, Grade::Ding, Grade::Bing, Grade::Yi, Grade::Jia];
        for i in 0..grades.len() {
            for j in (i + 1)..grades.len() {
                assert_ne!(grade_color(grades[i]), grade_color(grades[j]));
                assert_ne!(grade_seal_bg(grades[i]), grade_seal_bg(grades[j]));
            }
        }
        assert_eq!(grade_trade_badge(Grade::Wu), "绑定");
        assert_eq!(grade_trade_badge(Grade::Ding), "绑定");
        assert_eq!(grade_trade_badge(Grade::Bing), "丙+可交易");
        assert_eq!(grade_trade_badge(Grade::Yi), "丙+可交易");
        assert_eq!(grade_trade_badge(Grade::Jia), "丙+可交易");
    }
}
