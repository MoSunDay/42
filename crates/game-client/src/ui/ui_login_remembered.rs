//! Pure-Rust `egui 0.36` remembered-account widgets for the Xianxia Login Screen:
//! - Saved-credential jade-gold banner (one-click login without retyping password)
//! - Compact "记住账号" checkbox + saved-accounts drawer toggle
//! - Collapsible multi-account quick-switch list (`角色名 · 门派 · 账号` + 忘号)

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::platform::account_store::{current_unix_ms, has_usable_token};
use crate::ui::ui_auth_creator::AuthCreatorUiState;
use crate::ui::ui_skin::{skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render the saved-credential replacement row when `state.using_saved_token()` is true.
pub(crate) fn render_saved_token_banner(
    ui: &mut egui::Ui,
    state: &mut AuthCreatorUiState,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut switch_to_password = false;
    let mut forget_current = false;

    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(12, 34, 42, 200))
        .stroke(egui::Stroke::new(
            0.9,
            SAFE_HI.gamma_multiply(0.65),
        ))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new("已记住安全凭据 · 直接点击下方登录")
                        .size(11.5)
                        .strong()
                        .color(SAFE_HI),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let forget_btn = skinned_button(
                        ui,
                        skin,
                        catalog,
                        "ui_btn_jade_9slice",
                        None,
                        None,
                        "忘号",
                        egui::vec2(52.0, 26.0),
                        PVP_HI,
                        11.0,
                        true,
                    );
                    if forget_btn.clicked() {
                        forget_current = true;
                    }
                    let pw_btn = skinned_button(
                        ui,
                        skin,
                        catalog,
                        "ui_btn_jade_9slice",
                        None,
                        None,
                        "改用密码",
                        egui::vec2(72.0, 26.0),
                        JADE_HI,
                        11.0,
                        true,
                    );
                    if pw_btn.clicked() {
                        switch_to_password = true;
                    }
                });
            });
        });

    if switch_to_password {
        state.clear_saved_token_mode();
    } else if forget_current {
        let uname = state.username.trim().to_string();
        state.request_forget_account(&uname, outbound);
    }
}

/// Render the `"记住账号（下次直接登录）"` checkbox and optional saved-accounts drawer toggle.
pub(crate) fn render_remember_toggle_row(
    ui: &mut egui::Ui,
    state: &mut AuthCreatorUiState,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
) {
    ui.horizontal(|ui| {
        let mut checked = state.remember_account;
        let resp = ui.checkbox(
            &mut checked,
            egui::RichText::new("记住账号（下次直接登录）")
                .size(11.5)
                .color(TEXT_PRIMARY),
        );
        if resp.changed() {
            state.set_remember_account_opt(checked);
        }

        let count = state.remembered_accounts.len();
        if count > 0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let lbl = if state.account_picker_open {
                    format!("收起历史账号 ({count})")
                } else {
                    format!("历史账号 ({count})")
                };
                let toggle = skinned_button(
                    ui,
                    skin,
                    catalog,
                    "ui_btn_jade_9slice",
                    None,
                    None,
                    &lbl,
                    egui::vec2(118.0, 24.0),
                    GOLD_HI,
                    11.0,
                    true,
                );
                if toggle.clicked() {
                    state.account_picker_open = !state.account_picker_open;
                }
            });
        }
    });
}

/// Render collapsible quick-switch list of remembered accounts (up to 10 slots).
pub(crate) fn render_remembered_account_picker(
    ui: &mut egui::Ui,
    state: &mut AuthCreatorUiState,
    outbound: &mut Vec<ClientMsg>,
) {
    if !state.account_picker_open || state.remembered_accounts.is_empty() {
        return;
    }

    let now_ms = current_unix_ms();
    let mut pick_username: Option<String> = None;
    let mut forget_username: Option<String> = None;
    let active_u = state.username.trim().to_string();

    ui.add_space(6.0);
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(8, 16, 30, 224))
        .stroke(egui::Stroke::new(0.8, BORDER_GOLD.gamma_multiply(0.55)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(132.0)
                .show(ui, |ui| {
                    for entry in &state.remembered_accounts {
                        let selected = entry.username == active_u;
                        let usable = has_usable_token(entry, now_ms);
                        let display = match (&entry.last_char_name, &entry.last_sect_zh) {
                            (Some(cname), Some(sect)) => {
                                format!("{cname} · {sect}（{}）", entry.username)
                            }
                            (Some(cname), None) => format!("{cname}（{}）", entry.username),
                            _ => entry.username.clone(),
                        };

                        let row_bg = if selected {
                            egui::Color32::from_rgba_unmultiplied(32, 54, 78, 195)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(14, 24, 42, 145)
                        };
                        egui::Frame::new()
                            .fill(row_bg)
                            .stroke(egui::Stroke::new(
                                0.7,
                                if selected { GOLD_HI } else { BORDER_SUBTLE },
                            ))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let btn = ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(&display)
                                                .size(11.5)
                                                .color(if selected { GOLD_HI } else { TEXT_PRIMARY }),
                                        )
                                        .frame(false),
                                    );
                                    if btn.clicked() {
                                        pick_username = Some(entry.username.clone());
                                    }

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button(
                                                    egui::RichText::new("忘号")
                                                        .size(10.5)
                                                        .color(PVP_HI),
                                                )
                                                .clicked()
                                            {
                                                forget_username = Some(entry.username.clone());
                                            }
                                            let badge_txt = if usable { "一键登录" } else { "需输密码" };
                                            let badge_col = if usable { SAFE_HI } else { TEXT_SECONDARY };
                                            ui.label(
                                                egui::RichText::new(badge_txt)
                                                    .size(10.0)
                                                    .color(badge_col),
                                            );
                                        },
                                    );
                                });
                            });
                        ui.add_space(3.0);
                    }
                });
        });

    if let Some(u) = pick_username {
        state.select_remembered_by_username(&u, now_ms);
    }
    if let Some(u) = forget_username {
        state.request_forget_account(&u, outbound);
    }
}
