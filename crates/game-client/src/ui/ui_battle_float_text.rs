//! Pure-Functional Guofeng Calligraphy Floating Combat Text Engine (`ui_battle_float_text.rs`).
//!
//! Renders animated combat damage, 1.45× oversized calligraphy crits (`暴`), magic combo seals (`法连`),
//! shield shatter stamps (`破盾`), emerald jade heals, and cinnabar status tags projected directly from
//! 3D battlefield coordinates through `Camera25D`.

use xianforge_core::core::math3d::Vec3;

use crate::battle_scene::{BattleClientState, FloatingCombatText, FloatingTextKind};
use crate::ui::typography::{rich_calligraphy_in, rich_numeric_in};
use crate::ui::ui_theme::{
    BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
};

/// Pure pop-bounce scale curve for floating combat numbers (peaks at 1.45× for `CritDamage`).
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

fn float_style(ft: &FloatingCombatText) -> (Option<&'static str>, egui::Color32, egui::Color32, f32) {
    match ft.kind {
        FloatingTextKind::CritDamage => (Some("暴"), egui::Color32::from_rgb(255, 198, 72), egui::Color32::from_rgb(168, 28, 22), 21.0),
        FloatingTextKind::Damage => (None, egui::Color32::from_rgb(248, 244, 232), egui::Color32::from_rgb(18, 20, 30), 15.5),
        FloatingTextKind::MagicCombo => (Some("法连"), egui::Color32::from_rgb(212, 168, 255), egui::Color32::from_rgb(66, 26, 108), 17.5),
        FloatingTextKind::ShieldBreak => (Some("破盾"), EMBER_HI, egui::Color32::from_rgb(138, 34, 18), 17.0),
        FloatingTextKind::Heal => (Some("愈"), SAFE_HI, egui::Color32::from_rgb(14, 58, 46), 16.0),
        FloatingTextKind::Revive => (Some("还魂"), GOLD_HI, egui::Color32::from_rgb(76, 52, 16), 17.5),
        FloatingTextKind::Status => (Some("印"), JADE_HI, egui::Color32::from_rgb(24, 38, 62), 14.0),
        FloatingTextKind::PvpChargeDelta => (None, GOLD_HI, egui::Color32::from_rgb(42, 30, 16), 13.0),
        FloatingTextKind::MedicineResistance => (Some("抗药"), PVP_HI, egui::Color32::from_rgb(78, 22, 28), 13.5),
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

        let (seal_tag, fg, seal_bg, base_sz) = float_style(ft);
        let font_sz = (base_sz * scale).clamp(11.0, 34.0);
        let fg_a = fg.linear_multiply(alpha);
        let outline_a = egui::Color32::from_rgba_unmultiplied(10, 10, 16, (alpha * 225.0) as u8);

        let display_str = if ft.kind == FloatingTextKind::MagicCombo && ft.combo_index > 1 {
            format!("{} ×{}", ft.text, ft.combo_index)
        } else if ft.shield_absorbed > 0 {
            format!("{} (盾-{})", ft.text, ft.shield_absorbed)
        } else {
            ft.text.clone()
        };

        let rich = match ft.kind {
            FloatingTextKind::CritDamage | FloatingTextKind::Revive | FloatingTextKind::ShieldBreak => {
                rich_calligraphy_in(ctx, display_str.clone(), font_sz, fg_a)
            }
            FloatingTextKind::Damage | FloatingTextKind::Heal | FloatingTextKind::MagicCombo => {
                rich_numeric_in(ctx, display_str.clone(), font_sz, fg_a)
            }
            _ => egui::RichText::new(display_str.clone()).size(font_sz).strong().color(fg_a),
        };
        let font_id = match ft.kind {
            FloatingTextKind::CritDamage | FloatingTextKind::Revive | FloatingTextKind::ShieldBreak => {
                if crate::ui::typography::has_guofeng_fonts(ctx) {
                    crate::ui::typography::font_calligraphy(font_sz)
                } else {
                    egui::FontId::proportional(font_sz)
                }
            }
            FloatingTextKind::Damage | FloatingTextKind::Heal | FloatingTextKind::MagicCombo => {
                if crate::ui::typography::has_guofeng_fonts(ctx) {
                    crate::ui::typography::font_numeric(font_sz)
                } else {
                    egui::FontId::monospace(font_sz)
                }
            }
            _ => egui::FontId::proportional(font_sz),
        };
        let _ = rich;

        let main_galley = painter.layout_no_wrap(display_str, font_id, fg_a);
        let g_sz = main_galley.size();
        let text_pos = egui::pos2(center.x - g_sz.x * 0.5, center.y - g_sz.y * 0.5);

        // Optional carved Guofeng cinnabar/jade seal stamp directly left of the text
        if let Some(tag) = seal_tag {
            let seal_sz = egui::vec2((tag.chars().count() as f32 * 13.0 + 9.0) * scale.min(1.2), 18.0 * scale.min(1.2));
            let seal_r = egui::Rect::from_min_size(
                egui::pos2(text_pos.x - seal_sz.x - 5.0, center.y - seal_sz.y * 0.5),
                seal_sz,
            );
            painter.rect_filled(seal_r, 3.5, seal_bg.linear_multiply(alpha));
            painter.rect_stroke(seal_r, 3.5, egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(alpha)), egui::StrokeKind::Inside);
            painter.text(
                seal_r.center(),
                egui::Align2::CENTER_CENTER,
                tag,
                egui::FontId::proportional((10.5 * scale.min(1.2)).clamp(9.5, 14.0)),
                TEXT_PRIMARY.linear_multiply(alpha),
            );
        }

        // Crisp 4-direction ink outline + main luminous text
        for (ox, oy) in [(-1.4, 0.0), (1.4, 0.0), (0.0, -1.4), (0.0, 1.4)] {
            painter.galley(text_pos + egui::vec2(ox, oy), main_galley.clone(), outline_a);
        }
        painter.galley(text_pos, main_galley, fg_a);
        painted += 1;
    }
    painted
}
