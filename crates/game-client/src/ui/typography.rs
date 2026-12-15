//! Pure-functional Guofeng Multi-Font Typography System (`typography.rs`).
//!
//! Binds the 4 font families registered in `egui_host.rs` (`display` Noto Serif CJK Bold,
//! `calligraphy` AR PL UKai CN, `Proportional` Noto Sans CJK SC body, `numeric` Noto Sans Mono Bold)
//! to the 6-level size scale from `assets/ui/tokens.yaml`:
//! - `Display` (26px calligraphy/serif grand banners & crit callouts)
//! - `Title` (17.5px bold serif panel plaques)
//! - `Heading` (14px section titles)
//! - `Body` (12.5px clear body copy)
//! - `Caption` (10.5px secondary annotations)
//! - `Numeric` (13px tabular monospace stats/currency/timers — zero horizontal jitter)

use std::sync::Arc;

use crate::ui::egui_host::{FONT_FAMILY_CALLIGRAPHY, FONT_FAMILY_DISPLAY, FONT_FAMILY_NUMERIC};
use crate::ui::ui_theme::{token_color32, ui_tokens, GOLD_HI, TEXT_PRIMARY, TEXT_SECONDARY};

/// Semantic 6-level Guofeng typography role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypographyRole {
    Display,
    Title,
    Heading,
    Body,
    Caption,
    Numeric,
}

pub fn font_display(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(Arc::from(FONT_FAMILY_DISPLAY)))
}

pub fn font_calligraphy(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(Arc::from(FONT_FAMILY_CALLIGRAPHY)))
}

pub fn font_body(size: f32) -> egui::FontId {
    egui::FontId::proportional(size)
}

pub fn font_numeric(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(Arc::from(FONT_FAMILY_NUMERIC)))
}

/// Resolve canonical `egui::FontId` from `assets/ui/tokens.yaml` for a 6-level semantic role.
pub fn font_for_role(role: TypographyRole) -> egui::FontId {
    let ty = ui_tokens().typography;
    match role {
        TypographyRole::Display => font_calligraphy(ty.display_px),
        TypographyRole::Title => font_display(ty.title_px),
        TypographyRole::Heading => font_display(ty.heading_px),
        TypographyRole::Body => font_body(ty.body_px),
        TypographyRole::Caption => font_body(ty.caption_px),
        TypographyRole::Numeric => font_numeric(ty.number_px),
    }
}

pub fn rich_display(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text)
        .font(font_for_role(TypographyRole::Display))
        .color(token_color32("gold_hi", "#FCE8A6"))
}

pub fn rich_title(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text)
        .font(font_for_role(TypographyRole::Title))
        .color(token_color32("gold_hi", "#FCE8A6"))
}

pub fn rich_heading(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text)
        .font(font_for_role(TypographyRole::Heading))
        .color(token_color32("text_primary", "#F4EFE2"))
}

pub fn rich_body(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text)
        .font(font_for_role(TypographyRole::Body))
        .color(TEXT_PRIMARY)
}

pub fn rich_caption(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text)
        .font(font_for_role(TypographyRole::Caption))
        .color(TEXT_SECONDARY)
}

pub fn rich_numeric(text: impl Into<String>, color: egui::Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(font_for_role(TypographyRole::Numeric))
        .color(color)
}

/// Paint crisp Guofeng plaque/banner text with 8-direction dark ink outline & micro drop shadow
/// (guarantees legible contrast on scrolls, sky backdrops, and battle callouts).
#[allow(clippy::too_many_arguments)]
pub fn paint_outlined_plaque_text(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    text: &str,
    font: egui::FontId,
    fill: egui::Color32,
    outline: egui::Color32,
    outline_px: f32,
) {
    let o = outline_px.clamp(0.6, 3.0);
    // Soft downward drop shadow
    painter.text(
        pos + egui::vec2(0.0, o * 1.35),
        align,
        text,
        font.clone(),
        egui::Color32::from_rgba_unmultiplied(4, 6, 12, 175),
    );
    // 8-direction calligraphic ink contour
    let dirs = [
        (-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o),
        (-o * 0.72, -o * 0.72), (o * 0.72, -o * 0.72),
        (-o * 0.72, o * 0.72), (o * 0.72, o * 0.72),
    ];
    for (dx, dy) in dirs {
        painter.text(pos + egui::vec2(dx, dy), align, text, font.clone(), outline);
    }
    painter.text(pos, align, text, font, fill);
}

/// Paint a grand Guofeng gold-foil calligraphy/serif title with deep ink contour, warm gold body,
/// and subtle champagne upper rim highlight (ideal for login logo, panel plaques & crit banners).
pub fn paint_gold_foil_title(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    text: &str,
    size: f32,
    use_calligraphy: bool,
) {
    let font = if use_calligraphy { font_calligraphy(size) } else { font_display(size) };
    let ink = egui::Color32::from_rgba_unmultiplied(16, 12, 8, 235);
    let outline_px = (size * 0.065).clamp(1.0, 2.4);
    let gold_deep = token_color32("border_gold", "#CFA04A");
    let gold_bright = token_color32("gold_hi", "#FCE8A6");

    // 1. Deep ink outline & carved gold base
    paint_outlined_plaque_text(painter, pos, align, text, font.clone(), gold_deep, ink, outline_px);
    // 2. Slightly lifted luminous champagne gold foil highlight pass
    painter.text(
        pos + egui::vec2(0.0, -0.7),
        align,
        text,
        font,
        egui::Color32::from_rgba_unmultiplied(gold_bright.r(), gold_bright.g(), gold_bright.b(), 230),
    );
}

/// Paint a centered Guofeng gold-foil plaque title directly inside an `egui::Ui` row.
pub fn ui_gold_plaque_heading(ui: &mut egui::Ui, text: &str, size: f32) {
    let desired = egui::vec2(ui.available_width().max(120.0), (size * 1.42).max(22.0));
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    paint_gold_foil_title(ui.painter(), rect.center(), egui::Align2::CENTER_CENTER, text, size, false);
}

/// Guard function detecting bare Emoji or unsupported dingbats that would render as `?` tofu.
pub const fn is_forbidden_ui_emoji_char(ch: char) -> bool {
    let cp = ch as u32;
    (cp >= 0x1F300 && cp <= 0x1FAFF)
        || matches!(cp, 0x2694 | 0x26A0 | 0x2726 | 0x2756 | 0x274C | 0x2705 | 0x26A1 | 0x2699)
}

/// Return the first forbidden bare emoji/tofu symbol in `s`, if any.
pub fn find_forbidden_ui_emoji(s: &str) -> Option<char> {
    s.chars().find(|&ch| is_forbidden_ui_emoji_char(ch))
}

/// Paint a Guofeng tabular numeric badge (`value` in `numeric` monospace + optional `unit` suffix).
pub fn ui_tabular_stat(ui: &mut egui::Ui, label: &str, value: &str, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(rich_caption(label));
        ui.label(rich_numeric(value, if color == egui::Color32::TRANSPARENT { GOLD_HI } else { color }));
    });
}

/// RichText styled in Guofeng Calligraphy Kai (`楷体`) for poetic taglines & master inscriptions.
pub fn rich_calligraphy(text: impl Into<String>, color: egui::Color32) -> egui::RichText {
    egui::RichText::new(text).font(font_calligraphy(12.5)).color(color)
}

/// Format an unsigned integer with comma grouping (`128,500`) for tabular Guofeng numeric display.
pub fn format_grouped_u64(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Returns `true` when `EguiHostState` or `apply_guofeng_theme` has bound named Guofeng font families.
pub fn has_guofeng_fonts(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new("xm_guofeng_fonts_bound")).unwrap_or(false))
}

/// Context-safe serif heading (uses Noto Serif `display` when bound, graceful proportional fallback otherwise).
pub fn rich_heading_in(ctx: &egui::Context, text: impl Into<String>, size: f32, color: egui::Color32) -> egui::RichText {
    if has_guofeng_fonts(ctx) {
        egui::RichText::new(text).font(font_display(size)).color(color)
    } else {
        egui::RichText::new(text).size(size).strong().color(color)
    }
}

/// Context-safe calligraphy accent (uses AR PL UKai `calligraphy` when bound, graceful italic fallback otherwise).
pub fn rich_calligraphy_in(ctx: &egui::Context, text: impl Into<String>, size: f32, color: egui::Color32) -> egui::RichText {
    if has_guofeng_fonts(ctx) {
        egui::RichText::new(text).font(font_calligraphy(size)).color(color)
    } else {
        egui::RichText::new(text).size(size).italics().color(color)
    }
}

/// Context-safe tabular numeric label (uses Noto Sans Mono `numeric` when bound, monospace fallback otherwise).
pub fn rich_numeric_in(ctx: &egui::Context, text: impl Into<String>, size: f32, color: egui::Color32) -> egui::RichText {
    if has_guofeng_fonts(ctx) {
        egui::RichText::new(text).font(font_numeric(size)).color(color)
    } else {
        egui::RichText::new(text).font(egui::FontId::monospace(size)).color(color)
    }
}
