//! Pure-Rust Native + WASM `egui 0.36` XianLife Vigor HUD Capsule & Floating Battle Vigor Toasts.
//!
//! Redesigned for zero overlap & zero text collision:
//! - Anchors dynamically beneath the top-left Hero + Daily Checklist stack (`left_hud_stack_bottom`).
//! - Displays a carved emerald jade vigor vial gauge (`精力玉瓶`) with full rules in hover tooltip.
//! - Keeps concise status badge cleanly separated from right-aligned `凝符` / `用符(N)` buttons.

use shared_proto::{ClientMsg, LifeCommand};

use crate::ui::life_state::{wire_badge_label, wire_profession_title, LifeClientState};
use crate::ui::typography::{rich_caption, rich_numeric};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
};
use crate::ui::ui_world_hud::left_hud_stack_bottom;

/// Paint a compact carved jade vigor vial bar (`精力玉瓶进度条`).
fn paint_jade_vigor_vial(ui: &mut egui::Ui, current: u32, max_v: u32, width: f32) -> egui::Response {
    let ratio = (current as f32 / max_v.max(1) as f32).clamp(0.0, 1.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 16.0), egui::Sense::hover());
    let p = ui.painter();

    // Left jade gourd/vial emblem circle
    let vial_c = egui::pos2(rect.min.x + 8.0, rect.center().y);
    p.circle_filled(vial_c, 7.0, egui::Color32::from_rgb(16, 46, 46));
    p.circle_filled(vial_c + egui::vec2(0.0, 2.0 * (1.0 - ratio)), (5.4 * ratio).max(1.5), JADE_HI);
    p.circle_stroke(vial_c, 7.0, egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.85)));

    // Right rounded emerald progress track
    let track = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 19.0, rect.min.y + 1.5),
        egui::pos2(rect.max.x, rect.max.y - 1.5),
    );
    p.rect_filled(track, 5.0, BG_INSET);
    if ratio > 0.005 {
        let fill_w = (track.width() - 2.0) * ratio;
        let fill_r = egui::Rect::from_min_size(
            egui::pos2(track.min.x + 1.0, track.min.y + 1.0),
            egui::vec2(fill_w.max(3.0), track.height() - 2.0),
        );
        p.rect_filled(fill_r, 4.0, egui::Color32::from_rgb(38, 168, 146));
        // Subtle top jade sheen highlight
        let sheen_r = egui::Rect::from_min_size(
            fill_r.min,
            egui::vec2(fill_r.width(), (fill_r.height() * 0.42).max(1.5)),
        );
        p.rect_filled(sheen_r, 3.0, egui::Color32::from_rgba_unmultiplied(180, 255, 238, 65));
    }
    p.rect_stroke(track, 5.0, egui::Stroke::new(0.85, BORDER_SUBTLE), egui::StrokeKind::Inside);
    p.text(
        track.center(),
        egui::Align2::CENTER_CENTER,
        format!("精力 {current} / {max_v}"),
        egui::FontId::proportional(10.0),
        TEXT_PRIMARY,
    );
    resp
}

/// Render the compact emerald Vigor (`精力`) HUD capsule cleanly below the top-left HUD stack.
pub fn show_life_vigor_hud(
    ctx: &egui::Context,
    state: &mut LifeClientState,
    outbound: &mut Vec<ClientMsg>,
) {
    let p = &state.profile;
    let max_v = p.max_vigor.max(1);
    let prof_text = p.profession.map(wire_profession_title).unwrap_or("未择一艺");
    let badge_text = wire_badge_label(p.profession, p.badge);
    let bonus_pct = p.bonus_bps as f32 / 100.0;
    let top_y = left_hud_stack_bottom(ctx);

    egui::Area::new(egui::Id::new("xm_rust_life_vigor_hud"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, top_y))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 32, 208))
                .stroke(egui::Stroke::new(0.95, BORDER_GOLD.linear_multiply(0.68)))
                .corner_radius(egui::CornerRadius::same(7))
                .inner_margin(egui::Margin::symmetric(9, 6))
                .show(ui, |ui| {
                    ui.set_width(248.0);
                    // Row 1: Profession title + compact right-aligned 工坊 / 择艺 actions
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            if p.profession.is_some() { GOLD_HI } else { JADE_HI },
                            egui::RichText::new(format!("百艺 · {prof_text}")).size(11.5).strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let btn_lbl = if p.profession.is_some() { "转修" } else { "择艺" };
                            let learn_r = ui.small_button(btn_lbl);
                            crate::ui::guide::register_ui_anchor(ui.ctx(), "life.btn_learn", learn_r.rect);
                            if learn_r.clicked() {
                                state.profession_modal_open = !state.profession_modal_open;
                                if !state.profile_loaded {
                                    outbound.push(ClientMsg::Life(LifeCommand::QueryProfile));
                                }
                            }
                            let craft_r = ui.small_button("工坊");
                            crate::ui::guide::register_ui_anchor(ui.ctx(), "life.btn_craft", craft_r.rect);
                            crate::ui::guide::register_ui_anchor(ui.ctx(), "hud.vigor_bar", craft_r.rect);
                            if craft_r.clicked() {
                                state.workbench_open = !state.workbench_open;
                                outbound.push(ClientMsg::Life(LifeCommand::QueryProfile));
                            }
                        });
                    });

                    ui.add_space(3.0);
                    // Row 2: Carved Jade Vigor Vial Gauge (hover reveals complete vigor & talisman rules)
                    let vial_resp = paint_jade_vigor_vial(ui, p.current_vigor, max_v, 246.0);
                    vial_resp.on_hover_text(
                        "【战养百艺 · 精力法则】\n\
                         • 任意对战（帮战/押镖/野外PVP/六爻/星宿/五岳/太虚/九重天/切磋/抓宠）获胜增长精力，战败扣减精力。\n\
                         • 每人限学一技，所有打造/炼丹/炼器/训兽均消耗精力。\n\
                         • 闲置精力可凝为可交易「凝精灵符」（100精力+2000银）挂商会售卖；每日最多用符 5 张（+80/张）。",
                    );

                    ui.add_space(3.0);
                    // Row 3: Right-allocated 凝符/用符 buttons first, then left-truncated status badge (zero collision!)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let can_craft = p.current_vigor >= 100;
                        if ui
                            .add_enabled(can_craft, egui::Button::new("凝符").small())
                            .on_hover_text("消耗 100 精力 + 2,000 银两 -> 1 张丙品可交易「凝精灵符」")
                            .clicked()
                        {
                            outbound.push(ClientMsg::Life(LifeCommand::CraftVigorTalisman { count: 1 }));
                        }
                        let rem = p.daily_talisman_limit.saturating_sub(p.daily_talisman_used);
                        let can_use = rem > 0 && p.current_vigor < max_v;
                        if ui
                            .add_enabled(can_use, egui::Button::new(format!("用符({rem})")).small())
                            .on_hover_text("消耗 1 张背包「凝精灵符」恢复 +80 精力（每日上限 5 张）")
                            .clicked()
                        {
                            outbound.push(ClientMsg::Life(LifeCommand::UseVigorTalisman { count: 1 }));
                        }

                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let status_text = if let Some(rank) = p.current_rank {
                                format!("#{rank} {badge_text} +{bonus_pct:.1}%")
                            } else if p.profession.is_some() {
                                format!("排行分 {} · 总 {}", p.season_score, p.lifetime_score)
                            } else {
                                "限学一技 · 可凝符交易".to_string()
                            };
                            ui.add(
                                egui::Label::new(
                                    if p.current_rank.is_some() {
                                        rich_numeric(status_text, GOLD_HI).size(10.5)
                                    } else {
                                        rich_caption(status_text).size(10.5)
                                    },
                                )
                                .truncate(),
                            );
                        });
                    });

                    if let Some(banner) = &state.last_banner {
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(egui::RichText::new(banner).size(10.5).color(TEXT_PRIMARY)).truncate());
                    }
                });
        });
}

/// Render animated rising `+/-` vigor popups over World HUD and Battle Settlement overlays.
pub fn show_vigor_floating_toasts(
    ctx: &egui::Context,
    state: &LifeClientState,
    in_battle: bool,
) {
    if state.toasts.is_empty() {
        return;
    }
    let anchor = if in_battle { egui::Align2::CENTER_TOP } else { egui::Align2::LEFT_TOP };
    let base_off = if in_battle {
        egui::vec2(0.0, 96.0)
    } else {
        egui::vec2(298.0, left_hud_stack_bottom(ctx))
    };
    egui::Area::new(egui::Id::new("xm_rust_life_vigor_toasts"))
        .anchor(anchor, base_off)
        .interactable(false)
        .show(ctx, |ui| {
            for toast in &state.toasts {
                let col = if toast.delta >= 0 { SAFE_HI } else { PVP_HI };
                let sign = if toast.delta >= 0 { "+" } else { "" };
                ui.colored_label(
                    col,
                    egui::RichText::new(format!("精力 {sign}{}（{}）", toast.delta, toast.reason))
                        .strong()
                        .size(12.5),
                );
            }
        });
}
