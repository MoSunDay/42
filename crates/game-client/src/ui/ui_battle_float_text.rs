//! Pure-Functional Guofeng Calligraphy Floating Combat Text Engine (`ui_battle_float_text.rs`).
//!
//! Renders animated combat damage (orange-red), 1.48× oversized bold deep-red crits (`暴`),
//! magic combo seals (`法连`), shield shatter stamps (`破盾`), emerald jade heals, and cinnabar
//! status tags projected directly from 3D battlefield coordinates through `Camera25D`.

use xianforge_core::core::math3d::Vec3;

use crate::battle_scene::{BattleClientState, FloatingCombatText, FloatingTextKind};
use crate::ui::ui_theme::{
    BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
};

/// Pure visual style specification for a floating combat text category.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatTextStyle {
    pub seal_tag: Option<&'static str>,
    pub fg: egui::Color32,
    pub seal_bg: egui::Color32,
    pub outline: egui::Color32,
    pub base_size: f32,
    pub bold: bool,
}

/// Pure pop-bounce scale curve for floating combat numbers (peaks at 1.48× for `CritDamage`).
pub fn eval_float_text_scale(kind: FloatingTextKind, u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    let peak = match kind {
        FloatingTextKind::CritDamage => 1.48,
        FloatingTextKind::ShieldBreak | FloatingTextKind::MagicCombo => 1.28,
        FloatingTextKind::Revive => 1.25,
        _ => 1.08,
    };
    let settle = match kind {
        FloatingTextKind::CritDamage => 1.18,
        FloatingTextKind::ShieldBreak | FloatingTextKind::MagicCombo => 1.06,
        _ => 0.96,
    };
    if u < 0.16 {
        let f = u / 0.16;
        0.55 + (peak - 0.55) * (1.0 - (1.0 - f) * (1.0 - f))
    } else if u < 0.38 {
        let f = (u - 0.16) / 0.22;
        peak + (settle - peak) * f
    } else {
        settle
    }
}

/// Pure alpha envelope: crisp pop-in, solid hold, smooth ink-fade tail.
pub fn eval_float_text_alpha(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u < 0.08 {
        (u / 0.08).clamp(0.0, 1.0)
    } else if u > 0.72 {
        (1.0 - (u - 0.72) / 0.28).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Subtle horizontal micro-shake for high-impact crits & shield breaks during first 22% of flight.
pub fn eval_crit_shake_x(kind: FloatingTextKind, u: f32, id: u64) -> f32 {
    if !matches!(kind, FloatingTextKind::CritDamage | FloatingTextKind::ShieldBreak) || u > 0.24 {
        return 0.0;
    }
    let decay = (1.0 - u / 0.24).clamp(0.0, 1.0);
    let phase = (id as f32 * 1.7) + u * 64.0;
    phase.sin() * 5.2 * decay
}

/// Pure style resolver:
/// - `CritDamage`: deep crimson red + bold (`深红加粗`)
/// - `Damage`: vivid orange-red (`橙红色`)
pub fn eval_float_text_style(kind: FloatingTextKind) -> FloatTextStyle {
    let ink_outline = egui::Color32::from_rgb(10, 10, 16);
    match kind {
        FloatingTextKind::CritDamage => FloatTextStyle {
            seal_tag: Some("暴"),
            fg: egui::Color32::from_rgb(204, 22, 34),
            seal_bg: egui::Color32::from_rgb(132, 14, 24),
            outline: egui::Color32::from_rgb(22, 4, 8),
            base_size: 22.5,
            bold: true,
        },
        FloatingTextKind::Damage => FloatTextStyle {
            seal_tag: None,
            fg: egui::Color32::from_rgb(255, 102, 38),
            seal_bg: egui::Color32::from_rgb(56, 22, 14),
            outline: egui::Color32::from_rgb(18, 10, 14),
            base_size: 16.0,
            bold: false,
        },
        FloatingTextKind::MagicCombo => FloatTextStyle {
            seal_tag: Some("法连"),
            fg: egui::Color32::from_rgb(212, 168, 255),
            seal_bg: egui::Color32::from_rgb(66, 26, 108),
            outline: ink_outline,
            base_size: 17.5,
            bold: false,
        },
        FloatingTextKind::ShieldBreak => FloatTextStyle {
            seal_tag: Some("破盾"),
            fg: EMBER_HI,
            seal_bg: egui::Color32::from_rgb(138, 34, 18),
            outline: ink_outline,
            base_size: 17.0,
            bold: true,
        },
        FloatingTextKind::Heal => FloatTextStyle {
            seal_tag: Some("愈"),
            fg: SAFE_HI,
            seal_bg: egui::Color32::from_rgb(14, 58, 46),
            outline: ink_outline,
            base_size: 16.0,
            bold: false,
        },
        FloatingTextKind::Revive => FloatTextStyle {
            seal_tag: Some("还魂"),
            fg: GOLD_HI,
            seal_bg: egui::Color32::from_rgb(76, 52, 16),
            outline: ink_outline,
            base_size: 17.5,
            bold: false,
        },
        FloatingTextKind::Status => FloatTextStyle {
            seal_tag: Some("印"),
            fg: JADE_HI,
            seal_bg: egui::Color32::from_rgb(24, 38, 62),
            outline: ink_outline,
            base_size: 14.0,
            bold: false,
        },
        FloatingTextKind::PvpChargeDelta => FloatTextStyle {
            seal_tag: None,
            fg: GOLD_HI,
            seal_bg: egui::Color32::from_rgb(42, 30, 16),
            outline: ink_outline,
            base_size: 13.0,
            bold: false,
        },
        FloatingTextKind::MedicineResistance => FloatTextStyle {
            seal_tag: Some("抗药"),
            fg: PVP_HI,
            seal_bg: egui::Color32::from_rgb(78, 22, 28),
            outline: ink_outline,
            base_size: 13.5,
            bold: false,
        },
    }
}

fn select_float_font(ctx: &egui::Context, kind: FloatingTextKind, font_sz: f32) -> egui::FontId {
    let has_gf = crate::ui::typography::has_guofeng_fonts(ctx);
    match kind {
        FloatingTextKind::CritDamage => {
            if has_gf {
                crate::ui::typography::font_display(font_sz)
            } else {
                egui::FontId::proportional(font_sz)
            }
        }
        FloatingTextKind::Revive | FloatingTextKind::ShieldBreak => {
            if has_gf {
                crate::ui::typography::font_calligraphy(font_sz)
            } else {
                egui::FontId::proportional(font_sz)
            }
        }
        FloatingTextKind::Damage | FloatingTextKind::Heal | FloatingTextKind::MagicCombo => {
            if has_gf {
                crate::ui::typography::font_numeric(font_sz)
            } else {
                egui::FontId::monospace(font_sz)
            }
        }
        _ => egui::FontId::proportional(font_sz),
    }
}

fn format_float_display(ft: &FloatingCombatText) -> String {
    if ft.kind == FloatingTextKind::MagicCombo && ft.combo_index > 1 {
        format!("{} ×{}", ft.text, ft.combo_index)
    } else if ft.shield_absorbed > 0 {
        format!("{} (盾-{})", ft.text, ft.shield_absorbed)
    } else {
        ft.text.clone()
    }
}

/// Paint all active floating combat numbers & calligraphy stamps on the battle foreground layer.
/// Returns the count of floating combat texts rendered in this frame.
pub fn render_battle_floating_texts(ctx: &egui::Context, battle: &BattleClientState) -> usize {
    if battle.floating_texts.is_empty() {
        return 0;
    }
    let screen = ctx.content_rect();
    let vw = screen.width().max(1.0);
    let vh = screen.height().max(1.0);
    let (cam, _) = battle.build_25d_battle_draws(battle.battle_clock_sec());
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("xm_battle_floating_combat_texts"),
    ));

    let mut painted = 0usize;
    for ft in &battle.floating_texts {
        let u = (ft.elapsed_sec / ft.duration_sec.max(0.05)).clamp(0.0, 1.0);
        let alpha = eval_float_text_alpha(u);
        if alpha <= 0.02 {
            continue;
        }
        let Some([nu, nv]) = cam.project_to_norm(
            Vec3::new(ft.world_pos[0], ft.world_pos[1], ft.world_pos[2]),
            vw as u32,
            vh as u32,
        ) else {
            continue;
        };
        if !(-0.1..=1.1).contains(&nu) || !(-0.1..=1.1).contains(&nv) {
            continue;
        }

        let scale = eval_float_text_scale(ft.kind, u);
        let shake_x = eval_crit_shake_x(ft.kind, u, ft.id);
        let rise_px = u * 34.0 + (ft.combo_index as f32) * 14.0;
        let center = egui::pos2(
            screen.min.x + nu * vw + shake_x,
            (screen.min.y + nv * vh - rise_px).clamp(screen.min.y + 84.0, screen.max.y - 24.0),
        );

        let style = eval_float_text_style(ft.kind);
        let font_sz = (style.base_size * scale).clamp(11.0, 36.0);
        let fg_a = style.fg.linear_multiply(alpha);
        let outline_a = egui::Color32::from_rgba_unmultiplied(
            style.outline.r(),
            style.outline.g(),
            style.outline.b(),
            (alpha * 235.0) as u8,
        );

        let display_str = format_float_display(ft);
        let font_id = select_float_font(ctx, ft.kind, font_sz);
        let main_galley = painter.layout_no_wrap(display_str, font_id, fg_a);
        let g_sz = main_galley.size();
        let text_pos = egui::pos2(center.x - g_sz.x * 0.5, center.y - g_sz.y * 0.5);

        // Optional carved Guofeng cinnabar/jade seal stamp directly left of the text
        if let Some(tag) = style.seal_tag {
            let seal_sz = egui::vec2(
                (tag.chars().count() as f32 * 13.0 + 9.0) * scale.min(1.2),
                18.0 * scale.min(1.2),
            );
            let seal_r = egui::Rect::from_min_size(
                egui::pos2(text_pos.x - seal_sz.x - 5.0, center.y - seal_sz.y * 0.5),
                seal_sz,
            );
            painter.rect_filled(seal_r, 3.5, style.seal_bg.linear_multiply(alpha));
            painter.rect_stroke(
                seal_r,
                3.5,
                egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(alpha)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                seal_r.center(),
                egui::Align2::CENTER_CENTER,
                tag,
                egui::FontId::proportional((10.5 * scale.min(1.2)).clamp(9.5, 14.0)),
                TEXT_PRIMARY.linear_multiply(alpha),
            );
        }

        if style.bold {
            // Heavy 8-direction outline + subtle warm rim + multi-pass bold glyph fill for crits
            let rim_a = egui::Color32::from_rgba_unmultiplied(255, 188, 168, (alpha * 95.0) as u8);
            for (ox, oy) in [(-2.4, 0.0), (2.4, 0.0), (0.0, -2.4), (0.0, 2.4)] {
                painter.galley(text_pos + egui::vec2(ox, oy), main_galley.clone(), rim_a);
            }
            for (ox, oy) in [
                (-1.9, 0.0), (1.9, 0.0), (0.0, -1.9), (0.0, 1.9),
                (-1.4, -1.4), (1.4, -1.4), (-1.4, 1.4), (1.4, 1.4),
            ] {
                painter.galley(text_pos + egui::vec2(ox, oy), main_galley.clone(), outline_a);
            }
            for (ox, oy) in [(-0.85, 0.0), (0.85, 0.0), (0.0, -0.55), (0.0, 0.55)] {
                painter.galley(text_pos + egui::vec2(ox, oy), main_galley.clone(), fg_a);
            }
            painter.galley(text_pos, main_galley, fg_a);
        } else {
            // Crisp 4-direction ink outline + main luminous text
            for (ox, oy) in [(-1.4, 0.0), (1.4, 0.0), (0.0, -1.4), (0.0, 1.4)] {
                painter.galley(text_pos + egui::vec2(ox, oy), main_galley.clone(), outline_a);
            }
            painter.galley(text_pos, main_galley, fg_a);
        }
        painted += 1;
    }
    painted
}
