//! Pure-Rust Native + WASM `egui 0.36` XianLife Vigor HUD Capsule & Floating Battle Vigor Toasts.

use shared_proto::{ClientMsg, LifeCommand};

use crate::ui::life_state::{wire_badge_label, wire_profession_title, LifeClientState};
use crate::ui::ui_theme::{
    guofeng_card_frame, render_stat_bar, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render the compact emerald Vigor (`精力`) HUD capsule anchored directly beneath the top-left
/// character unit frame, with live profession badge, quick 「凝精灵符」 controls, and hover rules.
pub fn show_life_vigor_hud(
    ctx: &egui::Context,
    state: &mut LifeClientState,
    outbound: &mut Vec<ClientMsg>,
) {
    let p = &state.profile;
    let max_v = p.max_vigor.max(1);
    let prof_text = p
        .profession
        .map(wire_profession_title)
        .unwrap_or("未择生活技能");
    let badge_text = wire_badge_label(p.profession, p.badge);
    let bonus_pct = p.bonus_bps as f32 / 100.0;

    egui::Area::new(egui::Id::new("xm_rust_life_vigor_hud"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 146.0))
        .show(ctx, |ui| {
            guofeng_card_frame(BORDER_GOLD.linear_multiply(0.85)).show(ui, |ui| {
                ui.set_width(276.0);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        if p.profession.is_some() { GOLD_HI } else { JADE_HI },
                        format!("百艺 · {prof_text}"),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn_lbl = if p.profession.is_some() { "转修/择业" } else { "择定一艺" };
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

                let bar_resp = ui
                    .vertical(|ui| {
                        render_stat_bar(
                            ui,
                            "精力",
                            p.current_vigor,
                            max_v,
                            JADE_HI,
                            252.0,
                        );
                    })
                    .response;
                bar_resp.on_hover_text(
                    "【战养百艺 · 精力法则】
                     • 任意对战（帮战/押镖/野外PVP/六爻/星宿/五岳/太虚/九重天/切磋/抓宠）获胜均增长精力，战败则扣减精力。
                     • 离线不自动恢复；所有打造、炼丹、炼器、训兽均消耗精力。
                     • 闲置精力可随时凝为可交易「凝精灵符」（100精力+2000银）丢商会售卖；单人每日最多服符 5 张（+80/张）。",
                );

                ui.horizontal(|ui| {
                    if let Some(rank) = p.current_rank {
                        let ep = p.active_rank_epoch.unwrap_or(1);
                        ui.colored_label(
                            GOLD_HI,
                            format!(
                                "第{ep}期公示 #{rank} {badge_text} (+{bonus_pct:.1}%) · 排行分 {} | 总积分 {}",
                                p.season_score, p.lifetime_score
                            ),
                        );
                    } else if p.profession.is_some() {
                        ui.colored_label(
                            TEXT_SECONDARY,
                            format!(
                                "本期排行分 {} | 总积分 {}（7天结算公示生效）",
                                p.season_score, p.lifetime_score
                            ),
                        );
                    } else {
                        ui.colored_label(
                            TEXT_SECONDARY,
                            "每人限学一技 · 可凝符挂商会卖",
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_craft = p.current_vigor >= 100;
                        if ui
                            .add_enabled(can_craft, egui::Button::new("凝符").small())
                            .on_hover_text("消耗 100 精力 + 2,000 银两 -> 1 张丙品可交易「凝精灵符」（0 生活积分）")
                            .clicked()
                        {
                            outbound.push(ClientMsg::Life(LifeCommand::CraftVigorTalisman {
                                count: 1,
                            }));
                        }
                        let rem = p.daily_talisman_limit.saturating_sub(p.daily_talisman_used);
                        let can_use = rem > 0 && p.current_vigor < max_v;
                        if ui
                            .add_enabled(can_use, egui::Button::new(format!("用符({rem})")).small())
                            .on_hover_text("消耗 1 张背包「凝精灵符」恢复 +80 精力（每日上限 5 张）")
                            .clicked()
                        {
                            outbound.push(ClientMsg::Life(LifeCommand::UseVigorTalisman {
                                count: 1,
                            }));
                        }
                    });
                });

                if let Some(banner) = &state.last_banner {
                    ui.colored_label(TEXT_PRIMARY, banner);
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
    let anchor = if in_battle {
        egui::Align2::CENTER_TOP
    } else {
        egui::Align2::LEFT_TOP
    };
    let base_offset = if in_battle {
        egui::vec2(0.0, 92.0)
    } else {
        egui::vec2(300.0, 148.0)
    };

    for (idx, toast) in state.toasts.iter().enumerate() {
        let progress = (toast.age_secs / toast.duration_secs.max(0.1)).clamp(0.0, 1.0);
        let alpha = (1.0 - progress * progress).clamp(0.15, 1.0);
        let rise_y = -progress * 38.0 - (idx as f32 * 26.0);
        let (text, base_color) = if toast.capped_at_max && toast.delta >= 0 {
            (
                format!("+{} 精力 · 已达上限 ({})", toast.delta, toast.reason),
                GOLD_HI,
            )
        } else if toast.delta >= 0 {
            (format!("+{} 精力 · {}", toast.delta, toast.reason), SAFE_HI)
        } else {
            (format!("{} 精力 · {}", toast.delta, toast.reason), PVP_HI)
        };
        let color = base_color.linear_multiply(alpha);

        egui::Area::new(egui::Id::new(("xm_life_vigor_toast", idx)))
            .anchor(anchor, base_offset + egui::vec2(0.0, rise_y))
            .interactable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                guofeng_card_frame(color.linear_multiply(0.8)).show(ui, |ui| {
                    ui.colored_label(color, egui::RichText::new(text).strong().size(14.0));
                });
            });
    }
}
