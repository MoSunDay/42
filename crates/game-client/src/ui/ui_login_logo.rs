//! Grand Calligraphic Xianxia MMORPG Title Crest & Footer Strip for Stage 1 Login.
//!
//! Renders the monumental floating `仙 盟 斩 道` title emblem with warm gilded glow,
//! vermilion cinnabar seal stamp, ornamental sword-cloud filigree, and refined poetic tagline
//! directly over the moonlit sky panorama (zero developer jargon, zero missing CJK glyphs).

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use crate::ui::typography::{font_calligraphy, font_display};

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_login_backdrop::paint_soft_radial_glow;
use crate::ui::ui_skin::UiSkinCache;
use crate::ui::ui_theme::{BORDER_GOLD, GOLD_HI};

/// Paint the grand hero game title crest in the upper sky region of the login viewport.
pub(crate) fn paint_login_title_crest(
    ctx: &egui::Context,
    painter: &Painter,
    screen: Rect,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    time_sec: f32,
) {
    let w = screen.width();
    let h = screen.height();
    let cx = screen.center().x;
    let cy = screen.top() + (h * 0.215).clamp(112.0, 210.0);
    let title_sz = (h * 0.072).clamp(44.0, 62.0);

    // Silky smooth elliptical golden aura behind title (zero concentric disc banding!)
    let breath = 1.0 + 0.035 * (time_sec * 1.1).sin();
    paint_soft_radial_glow(
        painter,
        Pos2::new(cx, cy + 4.0),
        title_sz * 4.2 * breath,
        title_sz * 1.95 * breath,
        Color32::from_rgba_unmultiplied(255, 214, 132, 68),
        Color32::from_rgba_unmultiplied(238, 178, 96, 22),
    );

    // Subtle concentric celestial compass aura behind crest
    painter.circle_stroke(
        Pos2::new(cx, cy),
        title_sz * 1.18,
        Stroke::new(0.9, Color32::from_rgba_unmultiplied(235, 192, 108, 42)),
    );
    painter.circle_stroke(
        Pos2::new(cx, cy),
        title_sz * 1.38,
        Stroke::new(0.6, Color32::from_rgba_unmultiplied(154, 218, 228, 32)),
    );

    // Top ornamental sword crest + double golden filigree wings
    let top_y = cy - title_sz * 0.86;
    let wing_w = (title_sz * 2.55).min(w * 0.24);
    let gold_wing = Color32::from_rgba_unmultiplied(232, 188, 98, 155);
    let jade_wing = Color32::from_rgba_unmultiplied(142, 218, 226, 105);
    painter.line_segment([Pos2::new(cx - wing_w, top_y), Pos2::new(cx - 22.0, top_y)], Stroke::new(1.2, gold_wing));
    painter.line_segment([Pos2::new(cx + 22.0, top_y), Pos2::new(cx + wing_w, top_y)], Stroke::new(1.2, gold_wing));
    painter.line_segment(
        [Pos2::new(cx - wing_w * 0.72, top_y + 4.0), Pos2::new(cx - 26.0, top_y + 4.0)],
        Stroke::new(0.7, jade_wing),
    );
    painter.line_segment(
        [Pos2::new(cx + 26.0, top_y + 4.0), Pos2::new(cx + wing_w * 0.72, top_y + 4.0)],
        Stroke::new(0.7, jade_wing),
    );
    for &sx in &[-1.0_f32, 1.0] {
        paint_diamond(painter, Pos2::new(cx + sx * (wing_w + 5.0), top_y), 3.6, GOLD_HI);
        paint_diamond(painter, Pos2::new(cx + sx * 22.0, top_y), 2.8, BORDER_GOLD);
    }
    if let Some(tex) = skin.ensure(ctx, catalog, "ui_emblem_sword_crest").cloned() {
        let icon_r = Rect::from_center_size(Pos2::new(cx, top_y), Vec2::splat(22.0));
        painter.image(
            tex.handle.id(),
            icon_r,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    // Monumental calligraphic title with multi-pass golden aura & deep ink drop shadow
    let title_text = "仙  盟  斩  道";
    let font = font_calligraphy(title_sz);
    let glow_col = Color32::from_rgba_unmultiplied(248, 192, 92, 52);
    for &(dx, dy) in &[(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
        painter.text(Pos2::new(cx + dx, cy + dy), Align2::CENTER_CENTER, title_text, font.clone(), glow_col);
    }
    painter.text(
        Pos2::new(cx + 2.5, cy + 3.8),
        Align2::CENTER_CENTER,
        title_text,
        font.clone(),
        Color32::from_rgba_unmultiplied(4, 9, 20, 228),
    );
    painter.text(
        Pos2::new(cx, cy + 1.3),
        Align2::CENTER_CENTER,
        title_text,
        font.clone(),
        Color32::from_rgb(228, 174, 78),
    );
    let title_galley = painter.layout_no_wrap(title_text.to_string(), font, Color32::from_rgb(255, 246, 214));
    let title_w = title_galley.size().x;
    let title_pos = Pos2::new(cx - title_w * 0.5, cy - title_galley.size().y * 0.5);
    painter.galley(title_pos, title_galley, Color32::from_rgb(255, 246, 214));

    // Traditional vermilion cinnabar seal stamp (朱砂篆印: 仙道) right next to the title
    let seal_rect = Rect::from_center_size(
        Pos2::new(cx + title_w * 0.5 + 24.0, cy + 1.0),
        Vec2::new(24.0, 42.0),
    );
    painter.rect_filled(seal_rect, 3.0, Color32::from_rgba_unmultiplied(158, 30, 34, 232));
    painter.rect_stroke(
        seal_rect,
        3.0,
        Stroke::new(1.4, Color32::from_rgb(240, 122, 102)),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        seal_rect.shrink(2.5),
        1.5,
        Stroke::new(0.6, Color32::from_rgba_unmultiplied(255, 224, 178, 165)),
        egui::StrokeKind::Inside,
    );
    let seal_font = font_calligraphy(13.5);
    painter.text(
        Pos2::new(seal_rect.center().x, seal_rect.center().y - 9.0),
        Align2::CENTER_CENTER,
        "仙",
        seal_font.clone(),
        Color32::from_rgb(255, 242, 212),
    );
    painter.text(
        Pos2::new(seal_rect.center().x, seal_rect.center().y + 9.0),
        Align2::CENTER_CENTER,
        "道",
        seal_font,
        Color32::from_rgb(255, 242, 212),
    );

    // Lower poetic subtitle ribbon (zero tech jargon!)
    let sub_y = cy + title_sz * 0.72;
    let sub_text = "御剑凌云 · 灵兽相伴 · 共赴三界仙途";
    let sub_font = font_display(14.5);
    painter.text(
        Pos2::new(cx + 1.0, sub_y + 1.5),
        Align2::CENTER_CENTER,
        sub_text,
        sub_font.clone(),
        Color32::from_rgba_unmultiplied(5, 10, 22, 210),
    );
    painter.text(
        Pos2::new(cx, sub_y),
        Align2::CENTER_CENTER,
        sub_text,
        sub_font,
        Color32::from_rgb(220, 236, 248),
    );
    paint_diamond(painter, Pos2::new(cx - 142.0, sub_y), 3.0, BORDER_GOLD);
    paint_diamond(painter, Pos2::new(cx + 142.0, sub_y), 3.0, BORDER_GOLD);
}

/// Paint the understated MMORPG client atmospheric footer bar pinned along the bottom edge.
pub(crate) fn paint_login_footer(painter: &Painter, screen: Rect) {
    let bar = Rect::from_min_max(Pos2::new(screen.left(), screen.bottom() - 28.0), screen.right_bottom());
    painter.rect_filled(bar, 0.0, Color32::from_rgba_unmultiplied(6, 12, 24, 178));
    painter.hline(
        bar.x_range(),
        bar.top(),
        Stroke::new(0.8, Color32::from_rgba_unmultiplied(223, 179, 84, 62)),
    );
    let cy = bar.center().y;
    let muted = Color32::from_rgba_unmultiplied(178, 196, 218, 190);
    let soft_gold = Color32::from_rgba_unmultiplied(238, 206, 138, 205);
    let font = FontId::proportional(11.0);
    painter.text(Pos2::new(bar.left() + 22.0, cy), Align2::LEFT_CENTER, "天京仙域 · 回合制仙侠网游", font.clone(), soft_gold);
    painter.text(
        Pos2::new(bar.center().x, cy),
        Align2::CENTER_CENTER,
        "素衣入世 · 四大仙门 · 灵兽同行 · 帮派争锋",
        font.clone(),
        muted,
    );
    painter.text(Pos2::new(bar.right() - 22.0, cy), Align2::RIGHT_CENTER, "适度修仙 · 享乐三界", font, muted);
}

fn paint_diamond(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let pts = vec![
        center + Vec2::new(0.0, -r),
        center + Vec2::new(r, 0.0),
        center + Vec2::new(0.0, r),
        center + Vec2::new(-r, 0.0),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}
