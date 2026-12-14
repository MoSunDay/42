//! Non-blocking, click-through Guofeng jade-gold pulsing spotlight overlay rendered purely on
//! `egui::Order::Foreground` painter (zero pointer capture, zero modal lock, multi-DPI safe).

use game_data::GameData;
use shared_proto::WireGuideMode;

use crate::ui::ui_theme::{GOLD_HI, JADE_HI, TEXT_PRIMARY};

use super::anchor_registry::{
    resolve_spotlight_target, snapshot_ui_anchors, ResolvedSpotlightTarget,
};
use super::{active_step_spec, GuideClientState};

/// Computed click-through spotlight paint geometry (purely testable across arbitrary resolutions).
#[derive(Debug, Clone, PartialEq)]
pub struct SpotlightLayout {
    pub target_rect: egui::Rect,
    pub halo_rect: egui::Rect,
    pub bubble_rect: egui::Rect,
    pub arrow_tip: egui::Pos2,
    pub arrow_base_left: egui::Pos2,
    pub arrow_base_right: egui::Pos2,
    pub bubble_above: bool,
}

/// Pure function computing adaptive halo + bubble + arrow geometry clamped cleanly inside `screen`.
pub fn compute_spotlight_layout(
    screen: egui::Rect,
    target_rect: egui::Rect,
    pulse_01: f32,
    bubble_width: f32,
) -> SpotlightLayout {
    let expand = 3.0 + 3.5 * pulse_01.clamp(0.0, 1.0);
    let halo_rect = target_rect.expand(expand);
    let bubble_w = bubble_width.clamp(120.0, (screen.width() - 24.0).max(120.0));
    let bubble_h = 28.0;
    let gap = 12.0;

    let bubble_above = target_rect.center().y > screen.center().y;
    let ideal_x = target_rect.center().x - bubble_w * 0.5;
    let clamped_x = ideal_x.clamp(screen.left() + 8.0, (screen.right() - bubble_w - 8.0).max(8.0));

    let (bubble_y, arrow_tip_y, arrow_base_y) = if bubble_above {
        let by = (halo_rect.top() - gap - bubble_h).max(screen.top() + 8.0);
        (by, halo_rect.top() - 2.0, by + bubble_h)
    } else {
        let by = (halo_rect.bottom() + gap).min((screen.bottom() - bubble_h - 8.0).max(8.0));
        (by, halo_rect.bottom() + 2.0, by)
    };

    let bubble_rect = egui::Rect::from_min_size(egui::pos2(clamped_x, bubble_y), egui::vec2(bubble_w, bubble_h));
    let ax = target_rect
        .center()
        .x
        .clamp(bubble_rect.left() + 14.0, bubble_rect.right() - 14.0);

    SpotlightLayout {
        target_rect,
        halo_rect,
        bubble_rect,
        arrow_tip: egui::pos2(ax, arrow_tip_y),
        arrow_base_left: egui::pos2(ax - 6.0, arrow_base_y),
        arrow_base_right: egui::pos2(ax + 6.0, arrow_base_y),
        bubble_above,
    }
}

/// Paint the non-blocking click-through jade-gold pulsing spotlight around the active step's
/// resolved UI anchor. Returns `Some(ResolvedSpotlightTarget)` when painted.
pub fn show_guide_spotlight_overlay(
    ctx: &egui::Context,
    state: &GuideClientState,
    game_data: &GameData,
    time_secs: f32,
) -> Option<ResolvedSpotlightTarget> {
    let snap = state.snapshot.as_ref()?;
    if snap.mode != WireGuideMode::Active || state.collapsed {
        return None;
    }
    let step = active_step_spec(game_data, snap)?;
    let registry = snapshot_ui_anchors(ctx);
    let resolved = resolve_spotlight_target(&registry, &step.ui_anchor_id)?;

    let screen = ctx.content_rect();
    let pulse = 0.5 + 0.5 * (time_secs * 4.2).sin();
    let est_w = (resolved.hint_zh.chars().count() as f32 * 13.0 + 26.0).clamp(136.0, 260.0);
    let layout = compute_spotlight_layout(screen, resolved.rect, pulse, est_w);

    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("xm_xianguide_spotlight_layer"),
    ));

    // 1. Soft breathing outer jade glow (100% click-through)
    let glow_alpha = (70.0 + 90.0 * pulse) as u8;
    let jade_glow = egui::Color32::from_rgba_unmultiplied(JADE_HI.r(), JADE_HI.g(), JADE_HI.b(), glow_alpha);
    painter.rect_stroke(
        layout.halo_rect,
        6.0,
        egui::Stroke::new(3.0, jade_glow),
        egui::StrokeKind::Outside,
    );

    // 2. Crisp inner gold pulse border + Guofeng corner L-brackets
    let gold_alpha = (180.0 + 75.0 * pulse) as u8;
    let gold_stroke = egui::Stroke::new(
        2.0,
        egui::Color32::from_rgba_unmultiplied(GOLD_HI.r(), GOLD_HI.g(), GOLD_HI.b(), gold_alpha),
    );
    painter.rect_stroke(
        layout.target_rect.expand(1.5),
        4.0,
        gold_stroke,
        egui::StrokeKind::Outside,
    );
    paint_corner_brackets(&painter, layout.halo_rect, gold_stroke);

    // 3. Lightweight arrow + speech bubble (click-through painter, zero input capture)
    let bubble_bg = egui::Color32::from_rgba_unmultiplied(15, 24, 32, 232);
    painter.rect_filled(layout.bubble_rect, 6.0, bubble_bg);
    painter.rect_stroke(
        layout.bubble_rect,
        6.0,
        egui::Stroke::new(1.2, GOLD_HI),
        egui::StrokeKind::Inside,
    );
    painter.add(egui::Shape::convex_polygon(
        vec![layout.arrow_tip, layout.arrow_base_left, layout.arrow_base_right],
        bubble_bg,
        egui::Stroke::new(1.0, GOLD_HI),
    ));
    painter.text(
        layout.bubble_rect.center(),
        egui::Align2::CENTER_CENTER,
        &resolved.hint_zh,
        egui::FontId::proportional(11.5),
        TEXT_PRIMARY,
    );

    Some(resolved)
}

fn paint_corner_brackets(painter: &egui::Painter, r: egui::Rect, stroke: egui::Stroke) {
    let arm = (r.width().min(r.height()) * 0.25).clamp(6.0, 14.0);
    let corners = [
        (r.left_top(), egui::vec2(arm, 0.0), egui::vec2(0.0, arm)),
        (r.right_top(), egui::vec2(-arm, 0.0), egui::vec2(0.0, arm)),
        (r.left_bottom(), egui::vec2(arm, 0.0), egui::vec2(0.0, -arm)),
        (r.right_bottom(), egui::vec2(-arm, 0.0), egui::vec2(0.0, -arm)),
    ];
    for (p, dx, dy) in corners {
        painter.line_segment([p, p + dx], stroke);
        painter.line_segment([p, p + dy], stroke);
    }
}
