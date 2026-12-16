//! Unified Dark-Ink & Gold-Jade Guofeng Theme for Native `egui 0.36` UI screens.
//!
//! Mirrors the browser design-system palette (`styles/tokens.css`):
//! - Deep abyss ink panels (`#0a0f1d` / `#10172b`) with warm gilt borders (`#dfb354`)
//! - Canonical 天干五品（戊/丁/丙/乙/甲）quality colors, Guofeng seal stamps, and burn ember accent
//! - Custom rounded progress bars for HP / MP / Rage / Artifact Charges / Roll Percentiles
//! - Reusable Guofeng card containers & anchored window builders eliminating overlap clutter

use game_data::Grade;
use xianforge_core::{default_embedded_ui_tokens, UiDesignTokens};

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


/// Access the unified Guofeng UI Design Tokens loaded from `assets/ui/tokens.yaml`.
pub fn ui_tokens() -> &'static UiDesignTokens {
    default_embedded_ui_tokens()
}

/// Resolve a color token key (e.g. `"gold_hi"`, `"bg_parchment"`, or `"$colors.jade_hi"`) into `egui::Color32`.
pub fn token_color32(key_or_hex: &str, fallback_hex: &str) -> egui::Color32 {
    let [r, g, b] = ui_tokens().color_rgb(key_or_hex, fallback_hex);
    egui::Color32::from_rgb(r, g, b)
}

/// Build an `egui::Frame` driven directly by a named container material preset in `assets/ui/tokens.yaml`
/// (`"scroll_parchment"` | `"lacquer_gilt"` | `"jade_carved"` | `"ink_mist"`).
pub fn material_card_frame(preset_id: &str) -> egui::Frame {
    let tokens = ui_tokens();
    if let Some(m) = tokens.material(preset_id) {
        let [r, g, b] = tokens.color_rgb(&m.bg_top, "#141D35");
        let [br, bg, bb] = tokens.color_rgb(&m.border, "#CFA04A");
        return egui::Frame::new()
            .fill(egui::Color32::from_rgba_unmultiplied(r, g, b, m.alpha))
            .stroke(egui::Stroke::new(1.2, egui::Color32::from_rgb(br, bg, bb)))
            .corner_radius(egui::CornerRadius::same(m.radius.round() as u8))
            .inner_margin(egui::Margin::symmetric(tokens.spacing.md as i8, tokens.spacing.sm as i8));
    }
    guofeng_card_frame(BORDER_GOLD)
}

/// Apply the unified Guofeng Dark-Ink & Gold-Jade visual style from `assets/ui/tokens.yaml`.
pub fn apply_guofeng_theme(ctx: &egui::Context) {
    let t = ui_tokens();
    let bg_panel = token_color32("bg_panel", "#0E1528");
    let bg_card = token_color32("bg_card", "#141D35");
    let bg_inset = token_color32("bg_inset", "#090F1E");
    let border_gold = token_color32("border_gold", "#CFA04A");
    let border_subtle = token_color32("border_subtle", "#3E4B6A");
    let text_primary = token_color32("text_primary", "#F4EFE2");
    let gold_hi = token_color32("gold_hi", "#FCE8A6");
    let r_md = t.radii.md.round().clamp(2.0, 16.0) as u8;
    let r_sm = t.radii.sm.round().clamp(2.0, 12.0) as u8;

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = bg_panel;
    visuals.panel_fill = bg_panel;
    visuals.faint_bg_color = bg_card;
    visuals.extreme_bg_color = bg_inset;
    visuals.window_stroke = egui::Stroke::new(1.2, border_gold);
    visuals.window_corner_radius = egui::CornerRadius::same(r_md);
    visuals.override_text_color = Some(text_primary);
    visuals.selection.bg_fill = egui::Color32::from_rgb(120, 84, 24);
    visuals.selection.stroke = egui::Stroke::new(1.0, gold_hi);

    visuals.widgets.noninteractive.bg_fill = bg_card;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border_subtle);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(r_sm);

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
    ctx.all_styles_mut(|st| {
        st.interaction.show_tooltips_only_when_still = false;
        st.interaction.tooltip_delay = 0.08;
        st.interaction.tooltip_grace_time = 0.35;
    });

    // Ensure semantic Guofeng font families (`display`/`calligraphy`/`numeric`) always exist
    // even on raw headless contexts or pre-stream WASM boot frames (never overwrites real subsets).
    let flag = egui::Id::new("xm_guofeng_fonts_bound");
    if !ctx.data(|d| d.get_temp::<bool>(flag).unwrap_or(false)) {
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        let mono = fonts.families.get(&egui::FontFamily::Monospace).cloned().unwrap_or_else(|| prop.clone());
        fonts.families.insert(egui::FontFamily::Name(std::sync::Arc::from("display")), prop.clone());
        fonts.families.insert(egui::FontFamily::Name(std::sync::Arc::from("calligraphy")), prop);
        fonts.families.insert(egui::FontFamily::Name(std::sync::Arc::from("numeric")), mono);
        ctx.set_fonts(fonts);
        ctx.data_mut(|d| d.insert_temp(flag, true));
    }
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
