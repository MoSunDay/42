//! Pure-functional battle targeting cursor styles, action colors, verbs & non-interactive
//! foreground cursor badge overlay (`法术 / 普攻 / 药品 / 法器 / 保护 / 捕捉`).

use egui::{Color32, Pos2, Rect, Shape, Stroke, Vec2};

use crate::ui::ui_battle_target::PendingBattleAction;
use crate::ui::ui_theme::{BG_CARD, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY};

/// Semantic cursor style for active battle target selection (synced to browser CSS SVG cursor & egui badge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleCursorStyle {
    Default,
    Attack,
    Skill,
    Medicine,
    Artifact,
    Protect,
    Capture,
}

/// Resolve the semantic cursor style for the current pending battle action.
pub const fn battle_cursor_style_for_action(action: Option<&PendingBattleAction>) -> BattleCursorStyle {
    match action {
        None => BattleCursorStyle::Default,
        Some(PendingBattleAction::BasicAttack) => BattleCursorStyle::Attack,
        Some(PendingBattleAction::UseSkill { .. }) => BattleCursorStyle::Skill,
        Some(PendingBattleAction::UseMedicine { .. }) => BattleCursorStyle::Medicine,
        Some(PendingBattleAction::UseArtifact { .. }) => BattleCursorStyle::Artifact,
        Some(PendingBattleAction::ProtectAlly) => BattleCursorStyle::Protect,
        Some(PendingBattleAction::CapturePet { .. }) => BattleCursorStyle::Capture,
    }
}

/// Stable cursor identifier bridged to `web-client/boot_shell.js` for hardware-rate custom SVG cursors.
pub const fn battle_cursor_kind_str(action: Option<&PendingBattleAction>) -> &'static str {
    match battle_cursor_style_for_action(action) {
        BattleCursorStyle::Default => "default",
        BattleCursorStyle::Attack => "battle_attack",
        BattleCursorStyle::Skill => "battle_skill",
        BattleCursorStyle::Medicine => "battle_medicine",
        BattleCursorStyle::Artifact => "battle_artifact",
        BattleCursorStyle::Protect => "battle_protect",
        BattleCursorStyle::Capture => "battle_capture",
    }
}

/// Short Chinese verb displayed over a hovered valid target unit.
pub const fn action_target_verb(action: &PendingBattleAction) -> &'static str {
    match action {
        PendingBattleAction::BasicAttack => "点击攻击",
        PendingBattleAction::UseSkill { .. } => "点击施法",
        PendingBattleAction::UseMedicine { .. } => "点击用药",
        PendingBattleAction::UseArtifact { .. } => "点击祭器",
        PendingBattleAction::ProtectAlly => "点击保护",
        PendingBattleAction::CapturePet { .. } => "点击捕捉",
    }
}

/// Short category tag prefix for the floating targeting cursor badge.
pub const fn action_short_category(action: &PendingBattleAction) -> &'static str {
    match action {
        PendingBattleAction::BasicAttack => "攻击",
        PendingBattleAction::UseSkill { .. } => "法术",
        PendingBattleAction::UseMedicine { .. } => "药品",
        PendingBattleAction::UseArtifact { .. } => "法器",
        PendingBattleAction::ProtectAlly => "保护",
        PendingBattleAction::CapturePet { .. } => "捕捉",
    }
}

/// Signature Guofeng accent color `(idle_ring, hovered_ring)` per pending battle action.
pub const fn action_accent_colors(action: &PendingBattleAction) -> (Color32, Color32) {
    match action {
        PendingBattleAction::BasicAttack => (EMBER_HI, Color32::from_rgb(255, 118, 86)),
        PendingBattleAction::UseSkill { .. } => (Color32::from_rgb(86, 212, 248), Color32::from_rgb(168, 244, 255)),
        PendingBattleAction::UseMedicine { .. } => (JADE_HI, SAFE_HI),
        PendingBattleAction::UseArtifact { .. } => (BORDER_GOLD, GOLD_HI),
        PendingBattleAction::ProtectAlly => (Color32::from_rgb(92, 174, 255), Color32::from_rgb(162, 220, 255)),
        PendingBattleAction::CapturePet { .. } => (Color32::from_rgb(198, 128, 255), Color32::from_rgb(242, 198, 255)),
    }
}

/// Paint a crisp font-independent vector glyph for each battle action style inside `rect`.
fn paint_action_vector_glyph(painter: &egui::Painter, rect: Rect, style: BattleCursorStyle, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.44).max(4.0);
    match style {
        BattleCursorStyle::Attack => {
            painter.line_segment([c + Vec2::new(-r * 0.85, r * 0.85), c + Vec2::new(r * 0.90, -r * 0.90)], Stroke::new(2.2, col));
            painter.line_segment([c + Vec2::new(-r * 0.55, r * 0.05), c + Vec2::new(-r * 0.05, r * 0.55)], Stroke::new(1.8, GOLD_HI));
            painter.circle_filled(c + Vec2::new(r * 0.88, -r * 0.88), 1.6, Color32::WHITE);
        }
        BattleCursorStyle::Skill => {
            let pts = vec![
                c + Vec2::new(0.0, -r),
                c + Vec2::new(r * 0.28, -r * 0.28),
                c + Vec2::new(r, 0.0),
                c + Vec2::new(r * 0.28, r * 0.28),
                c + Vec2::new(0.0, r),
                c + Vec2::new(-r * 0.28, r * 0.28),
                c + Vec2::new(-r, 0.0),
                c + Vec2::new(-r * 0.28, -r * 0.28),
            ];
            painter.add(Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 190), Stroke::new(1.1, Color32::WHITE)));
            painter.circle_filled(c, r * 0.22, Color32::WHITE);
        }
        BattleCursorStyle::Medicine => {
            painter.circle_stroke(c, r * 0.88, Stroke::new(1.3, col));
            painter.line_segment([c + Vec2::new(-r * 0.52, 0.0), c + Vec2::new(r * 0.52, 0.0)], Stroke::new(2.4, col));
            painter.line_segment([c + Vec2::new(0.0, -r * 0.52), c + Vec2::new(0.0, r * 0.52)], Stroke::new(2.4, col));
        }
        BattleCursorStyle::Artifact => {
            let pts = vec![
                c + Vec2::new(0.0, -r),
                c + Vec2::new(r * 0.86, 0.0),
                c + Vec2::new(0.0, r),
                c + Vec2::new(-r * 0.86, 0.0),
            ];
            painter.add(Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 165), Stroke::new(1.3, GOLD_HI)));
            painter.circle_filled(c, r * 0.26, Color32::WHITE);
        }
        BattleCursorStyle::Protect => {
            let pts = vec![
                c + Vec2::new(-r * 0.72, -r * 0.72),
                c + Vec2::new(r * 0.72, -r * 0.72),
                c + Vec2::new(r * 0.66, r * 0.14),
                c + Vec2::new(0.0, r * 0.94),
                c + Vec2::new(-r * 0.66, r * 0.14),
            ];
            painter.add(Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 155), Stroke::new(1.4, Color32::WHITE)));
        }
        BattleCursorStyle::Capture => {
            painter.circle_stroke(c, r * 0.88, Stroke::new(1.5, col));
            painter.circle_stroke(c, r * 0.42, Stroke::new(1.1, GOLD_HI));
            painter.circle_filled(c, 1.8, Color32::WHITE);
        }
        BattleCursorStyle::Default => {}
    }
}

/// Paint the non-interactive foreground targeting badge & target lock-on aura beside the live cursor.
pub fn render_battle_targeting_cursor_overlay(
    ctx: &egui::Context,
    action: &PendingBattleAction,
    hovered_valid_target: bool,
    pulse: f32,
) {
    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    let Some(pos) = ctx.pointer_hover_pos() else {
        return;
    };

    let style = battle_cursor_style_for_action(Some(action));
    let (idle_col, hi_col) = action_accent_colors(action);
    let accent = if hovered_valid_target { hi_col } else { idle_col };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("xm_battle_target_cursor_overlay"),
    ));

    if hovered_valid_target {
        let r = 13.0 + pulse * 3.5;
        painter.circle_stroke(
            pos,
            r,
            Stroke::new(2.0, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 235)),
        );
        painter.circle_stroke(
            pos,
            r + 4.5,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(GOLD_HI.r(), GOLD_HI.g(), GOLD_HI.b(), 140)),
        );
    }

    let title = format!("{} · {}", action_short_category(action), action.display_name());
    let sub = if hovered_valid_target { action_target_verb(action) } else { "右键取消" };
    let title_galley = painter.layout_no_wrap(title, egui::FontId::proportional(11.0), TEXT_PRIMARY);
    let sub_galley = painter.layout_no_wrap(sub.to_string(), egui::FontId::proportional(9.5), if hovered_valid_target { GOLD_HI } else { TEXT_SECONDARY });

    let text_w = title_galley.size().x.max(sub_galley.size().x);
    let pill_w = 24.0 + text_w + 14.0;
    let pill_h = 32.0;
    let screen = ctx.content_rect();
    let mut origin = Pos2::new(pos.x + 20.0, pos.y + 18.0);
    if origin.x + pill_w > screen.max.x - 6.0 {
        origin.x = (pos.x - pill_w - 14.0).max(screen.min.x + 6.0);
    }
    if origin.y + pill_h > screen.max.y - 6.0 {
        origin.y = (pos.y - pill_h - 14.0).max(screen.min.y + 6.0);
    }
    let pill = Rect::from_min_size(origin, Vec2::new(pill_w, pill_h));
    let fill = Color32::from_rgba_unmultiplied(BG_CARD.r(), BG_CARD.g(), BG_CARD.b(), 232);
    painter.rect_filled(pill, 6.0, fill);
    painter.rect_stroke(
        pill,
        6.0,
        Stroke::new(if hovered_valid_target { 1.6 } else { 1.1 }, accent),
        egui::StrokeKind::Inside,
    );

    let icon_rect = Rect::from_min_size(Pos2::new(pill.min.x + 5.0, pill.center().y - 8.0), Vec2::new(16.0, 16.0));
    paint_action_vector_glyph(&painter, icon_rect, style, accent);
    painter.galley(Pos2::new(icon_rect.max.x + 5.0, pill.min.y + 3.5), title_galley, TEXT_PRIMARY);
    painter.galley(Pos2::new(icon_rect.max.x + 5.0, pill.min.y + 17.5), sub_galley, TEXT_SECONDARY);
}
