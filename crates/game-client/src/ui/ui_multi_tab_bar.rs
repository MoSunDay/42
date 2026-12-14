//! Pure-Rust WASM/Native `egui 0.36` Slim Guofeng Top Multi-Tab Bar (up to 5 concurrent sessions).
//!
//! Renders a 28px translucent jade-ink bar at the top edge of the canvas (zero JS DOM overlays)
//! displaying 1..=5 session tabs, status orbs, alert dots, `[+ 多开 N/5]`, and a battle-close
//! confirmation modal to prevent accidental disconnects mid-combat.

use crate::platform::tab_manager::{TabAlertKind, TabSummary, MAX_MULTI_TABS};
use crate::ui::ui_theme::{
    BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

/// Fixed slim height of the top multi-tab bar in logical egui points.
pub const MULTI_TAB_BAR_HEIGHT: f32 = 28.0;

const TOP_INSET_KEY: &str = "xm_rust_multi_tab_top_inset";

/// Query the active top safe inset reserved by [`show_multi_tab_bar`] (`0.0` if not mounted).
pub fn active_top_tab_inset(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new(TOP_INSET_KEY)))
        .unwrap_or(0.0)
}

/// User interaction emitted by the top multi-tab strip for [`super::super::platform::web::WasmBrowserClient`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiTabUiAction {
    SwitchTab(usize),
    OpenNewTab,
    CloseTab(usize),
}

/// Shared UI state for the built-in multi-tab bar (confirmation modal when closing an in-battle tab).
#[derive(Debug, Clone, Default)]
pub struct MultiTabBarUiState {
    pub pending_close_confirm: Option<(usize, String)>,
}

fn tab_status_color(tab: &TabSummary) -> egui::Color32 {
    if !tab.ws_connected {
        PVP_HI
    } else if tab.in_battle {
        GOLD_HI
    } else if tab.in_party {
        JADE_HI
    } else if tab.stage == "world" {
        SAFE_HI
    } else {
        TEXT_SECONDARY
    }
}

fn tab_alert_color(alert: TabAlertKind) -> egui::Color32 {
    match alert {
        TabAlertKind::PvpAmbush | TabAlertKind::Disconnected => PVP_HI,
        TabAlertKind::BattleActionRequired => GOLD_HI,
        TabAlertKind::PartyInvite => JADE_HI,
        TabAlertKind::UnreadChat => EMBER_HI,
        TabAlertKind::None => TEXT_SECONDARY,
    }
}

/// Render the slim Guofeng top multi-tab bar (`1..=5` tabs) and optional battle-close confirm modal.
pub fn show_multi_tab_bar(
    ctx: &egui::Context,
    tabs: &[TabSummary],
    ui_state: &mut MultiTabBarUiState,
) -> Option<MultiTabUiAction> {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(TOP_INSET_KEY), MULTI_TAB_BAR_HEIGHT));

    let mut action: Option<MultiTabUiAction> = None;

    let frame = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(7, 13, 25, 232))
        .stroke(egui::Stroke::new(
            0.8,
            BORDER_GOLD.gamma_multiply(0.42),
        ))
        .inner_margin(egui::Margin::symmetric(8, 3));
    let bar_w = ctx.content_rect().width().max(320.0);

    egui::Area::new(egui::Id::new("xm_rust_multi_tab_bar"))
        .fixed_pos(egui::pos2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_min_size(egui::vec2((bar_w - 16.0).max(304.0), MULTI_TAB_BAR_HEIGHT - 6.0));
                ui.set_max_height(MULTI_TAB_BAR_HEIGHT - 6.0);
                ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                for tab in tabs {
                    let bg = if tab.active {
                        egui::Color32::from_rgba_unmultiplied(24, 42, 66, 235)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(12, 20, 36, 185)
                    };
                    let stroke_col = if tab.active {
                        GOLD_HI
                    } else if tab.alert != TabAlertKind::None {
                        tab_alert_color(tab.alert).gamma_multiply(0.85)
                    } else {
                        BORDER_SUBTLE
                    };

                    let pill = egui::Frame::new()
                        .fill(bg)
                        .stroke(egui::Stroke::new(if tab.active { 1.0 } else { 0.7 }, stroke_col))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;

                                // Status orb
                                let (orb_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(7.0, 7.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(
                                    orb_rect.center(),
                                    3.2,
                                    tab_status_color(tab),
                                );

                                // Clickable tab label
                                let caption = match tab.sect_zh.as_deref() {
                                    Some(sect) if tab.char_name.is_some() => {
                                        let short: String = sect.chars().take(2).collect();
                                        format!("[{}] {}·{}", tab.slot_index + 1, tab.title, short)
                                    }
                                    _ => format!("[{}] {}", tab.slot_index + 1, tab.title),
                                };
                                let lbl_btn = ui.add(
                                    egui::Button::new(
                                        egui::RichText::new(&caption)
                                            .size(11.0)
                                            .strong()
                                            .color(if tab.active { GOLD_HI } else { TEXT_PRIMARY }),
                                    )
                                    .frame(false),
                                );
                                if lbl_btn.clicked() && !tab.active {
                                    action = Some(MultiTabUiAction::SwitchTab(tab.slot_index));
                                }

                                // Urgent background alert badge
                                if let Some(alert_lbl) = tab.alert.label_zh() {
                                    let col = tab_alert_color(tab.alert);
                                    ui.label(
                                        egui::RichText::new(alert_lbl)
                                            .size(9.5)
                                            .strong()
                                            .color(col),
                                    );
                                } else if tab.unread_count > 0 && !tab.active {
                                    ui.label(
                                        egui::RichText::new(format!("({})", tab.unread_count))
                                            .size(9.5)
                                            .color(EMBER_HI),
                                    );
                                }

                                // Close button (battle-guarded)
                                let close_btn = ui.add(
                                    egui::Button::new(
                                        egui::RichText::new("×")
                                            .size(11.5)
                                            .color(TEXT_SECONDARY),
                                    )
                                    .frame(false),
                                );
                                if close_btn.clicked() {
                                    if tab.in_battle {
                                        ui_state.pending_close_confirm =
                                            Some((tab.slot_index, tab.title.clone()));
                                    } else {
                                        action = Some(MultiTabUiAction::CloseTab(tab.slot_index));
                                    }
                                }
                            });
                        });

                    if tab.active {
                        let r = pill.response.rect;
                        ui.painter().line_segment(
                            [
                                egui::pos2(r.left() + 6.0, r.bottom()),
                                egui::pos2(r.right() - 6.0, r.bottom()),
                            ],
                            egui::Stroke::new(1.8, GOLD_HI),
                        );
                    }
                }

                // Right-aligned [+ 多开 N/5] & hotkey hint
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new("F1-F5 切窗")
                            .size(10.0)
                            .color(TEXT_SECONDARY),
                    );
                    let can_add = tabs.len() < MAX_MULTI_TABS;
                    let add_lbl = format!("+ 多开 ({}/{MAX_MULTI_TABS})", tabs.len());
                    let add_btn = ui.add_enabled(
                        can_add,
                        egui::Button::new(
                            egui::RichText::new(add_lbl)
                                .size(11.0)
                                .strong()
                                .color(if can_add { JADE_HI } else { TEXT_SECONDARY }),
                        )
                        .fill(egui::Color32::from_rgba_unmultiplied(16, 36, 48, 210))
                        .stroke(egui::Stroke::new(
                            0.8,
                            if can_add { JADE_HI } else { BORDER_SUBTLE },
                        )),
                    );
                    if !can_add {
                        add_btn.on_disabled_hover_text("内置多开最多支持 5 个窗口");
                    } else if add_btn.clicked() {
                        action = Some(MultiTabUiAction::OpenNewTab);
                    }
                });
                });
            });
        });

    // In-battle close confirmation guard modal
    if let Some((slot_idx, title)) = ui_state.pending_close_confirm.clone() {
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Area::new(egui::Id::new("xm_rust_tab_close_confirm"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(11, 20, 36, 245))
                    .stroke(egui::Stroke::new(1.2, BORDER_GOLD))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_width(320.0);
                        ui.label(
                            egui::RichText::new("确认关闭战斗中窗口")
                                .size(13.5)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "窗口 #{}（{}）正在战斗中，关闭后将断开该账号会话，确认关闭？",
                                slot_idx + 1,
                                title
                            ))
                            .size(11.5)
                            .color(TEXT_PRIMARY),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button(egui::RichText::new("确认关闭").color(PVP_HI).strong())
                                .clicked()
                            {
                                confirmed = true;
                            }
                            if ui
                                .button(egui::RichText::new("取消").color(TEXT_PRIMARY))
                                .clicked()
                            {
                                cancelled = true;
                            }
                        });
                    });
            });
        if confirmed {
            ui_state.pending_close_confirm = None;
            action = Some(MultiTabUiAction::CloseTab(slot_idx));
        } else if cancelled {
            ui_state.pending_close_confirm = None;
        }
    }

    action
}
