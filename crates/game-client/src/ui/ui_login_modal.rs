//! Pure-Rust WASM/Native `egui 0.36` Stage 1 Flagship Xianxia Turn-Based MMORPG Login Screen.
//!
//! Combines:
//! - Full-viewport animated Guofeng dawn-moonlight mountain panorama (`ui_login_backdrop`)
//! - Monumental floating calligraphic `仙盟斩道` title crest & cinnabar seal (`ui_login_logo`)
//! - Lower-center translucent jade-ink login pavilion (`ui_login_card_frame` + `assets/ui/*.yaml`)
//!   with classic MMORPG realm selector pill (`天京一区 · 凌霄仙境 · 流畅`), spacious carved inkstone
//!   inputs, dominant gilded `踏入仙途` CTA, and serene footer strip.

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_auth_creator::AuthCreatorUiState;
use crate::ui::ui_login_backdrop::paint_xianxia_login_backdrop;
use crate::ui::ui_login_logo::{paint_login_footer, paint_login_title_crest};
use crate::ui::ui_login_remembered::{
    render_remember_toggle_row, render_remembered_account_picker, render_saved_token_banner,
};
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button,
    skinned_text_edit,
};
use crate::ui::ui_theme::{
    BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub(crate) fn render_login_modal(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
    ws_connected: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    let screen = ctx.content_rect();
    let time_sec = state.last_frame_sec as f32;
    let bg_painter = ctx.layer_painter(egui::LayerId::background());

    // 1. Living Guofeng dawn-moonlight mountain & cloud-sea panorama
    paint_xianxia_login_backdrop(&bg_painter, screen, time_sec);

    // 2. Heroic floating calligraphic title crest & cinnabar seal in the upper sky
    let mut skin = std::mem::take(&mut state.skin);
    paint_login_title_crest(ctx, &bg_painter, screen, &mut skin, catalog, time_sec);
    paint_login_footer(&bg_painter, screen);

    // 3. Lower-center translucent jade-ink login pavilion card
    let card_offset_y = (screen.height() * 0.145).clamp(72.0, 118.0);
    egui::Area::new(egui::Id::new("xm_rust_login_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, card_offset_y))
        .show(ctx, |ui| {
            let shadow_idx = ui.painter().add(egui::Shape::Noop);
            let card_resp = ui.scope(|ui| {
                show_skinned_panel(
                    ui,
                    &mut skin,
                    catalog,
                    "ui_login_card_frame",
                    egui::Margin::symmetric(26, 20),
                    |ui, skin| {
                        ui.set_width(412.0);
                        render_realm_status_bar(ui, skin, catalog, ws_connected, time_sec);
                        ui.add_space(6.0);
                        paint_skinned_divider(ui, skin, catalog, 412.0);
                        ui.add_space(8.0);

                        let mut enter_hit = false;

                        ui.label(
                            egui::RichText::new("仙盟账号")
                                .size(12.5)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let r = skinned_text_edit(
                                ui,
                                skin,
                                catalog,
                                &mut state.username,
                                300.0,
                                "请输入仙盟账号",
                                false,
                            );
                            if r.changed() {
                                state.clear_saved_token_mode();
                            }
                            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                enter_hit = true;
                            }
                            let rand_btn = skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_jade_9slice",
                                None,
                                Some("ui_emblem_dice"),
                                "随机新号",
                                egui::vec2(104.0, 34.0),
                                TEXT_PRIMARY,
                                12.0,
                                true,
                            );
                            if rand_btn.clicked() {
                                state.fill_random_account();
                            }
                        });
                        ui.add_space(10.0);

                        ui.label(
                            egui::RichText::new("通行密码")
                                .size(12.5)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.add_space(4.0);
                        if state.using_saved_token() {
                            render_saved_token_banner(ui, state, skin, catalog, outbound);
                            if !ui.ctx().egui_wants_keyboard_input()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                enter_hit = true;
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let r = skinned_text_edit(
                                    ui,
                                    skin,
                                    catalog,
                                    &mut state.password,
                                    332.0,
                                    "请输入通行密码",
                                    !state.show_password,
                                );
                                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    enter_hit = true;
                                }
                                let eye_lbl = if state.show_password { "隐藏" } else { "显示" };
                                let eye_btn = skinned_button(
                                    ui,
                                    skin,
                                    catalog,
                                    "ui_btn_jade_9slice",
                                    None,
                                    None,
                                    eye_lbl,
                                    egui::vec2(72.0, 34.0),
                                    JADE_HI,
                                    12.0,
                                    true,
                                );
                                if eye_btn.clicked() {
                                    state.show_password = !state.show_password;
                                }
                            });
                        }
                        ui.add_space(8.0);
                        render_remember_toggle_row(ui, state, skin, catalog);
                        render_remembered_account_picker(ui, state, outbound);
                        if let Some((_, ref warn_msg)) = state.duplicate_tab_warning {
                            ui.add_space(6.0);
                            egui::Frame::new()
                                .fill(egui::Color32::from_rgba_unmultiplied(72, 46, 14, 185))
                                .stroke(egui::Stroke::new(0.8, BORDER_GOLD))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(warn_msg).size(11.0).color(GOLD_HI),
                                        )
                                        .wrap(),
                                    );
                                });
                        }
                        ui.add_space(10.0);

                        let busy = state.pending.is_some();
                        let primary_lbl = match state.pending {
                            Some("register") => "正在注册新号…",
                            Some("login") => "正在踏入仙途…",
                            _ => "踏入仙途",
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let login_btn = skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_cta_gold_9slice",
                                Some("ui_btn_cta_gold_hover_9slice"),
                                Some("ui_emblem_sword_crest"),
                                primary_lbl,
                                egui::vec2(282.0, 42.0),
                                GOLD_HI,
                                15.0,
                                !busy,
                            );
                            if login_btn.clicked() || (enter_hit && !busy) {
                                state.submit_login(ws_connected, false, outbound);
                            }
                            let reg_btn = skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_jade_9slice",
                                None,
                                None,
                                "注册新号",
                                egui::vec2(120.0, 42.0),
                                TEXT_PRIMARY,
                                13.0,
                                !busy,
                            );
                            if reg_btn.clicked() {
                                state.submit_login(ws_connected, true, outbound);
                            }
                        });

                        ui.add_space(10.0);
                        render_status_caption(ui, state);
                    },
                );
            });
            let card_rect = card_resp.response.rect;
            ui.painter().set(
                shadow_idx,
                egui::Shape::rect_filled(
                    card_rect.expand(8.0).translate(egui::vec2(0.0, 6.0)),
                    14.0,
                    egui::Color32::from_rgba_unmultiplied(3, 7, 16, 138),
                ),
            );
        });
    state.skin = skin;
}

/// Classic turn-based MMORPG realm/server pill bar (`天京一区 · 凌霄仙境 · 流畅`).
fn render_realm_status_bar(
    ui: &mut egui::Ui,
    skin: &mut crate::ui::ui_skin::UiSkinCache,
    catalog: Option<&AssetCatalog>,
    ws_connected: bool,
    time_sec: f32,
) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(10, 22, 42, 205))
        .stroke(egui::Stroke::new(
            0.9,
            egui::Color32::from_rgba_unmultiplied(223, 179, 84, 112),
        ))
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);

                // Animated breathing server-status orb
                let (orb_rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                let pulse = 0.65 + 0.35 * (time_sec * 3.0).sin();
                let orb_col = if ws_connected { SAFE_HI } else { BORDER_GOLD };
                ui.painter().circle_filled(
                    orb_rect.center(),
                    5.2,
                    orb_col.gamma_multiply(0.28 * pulse),
                );
                ui.painter().circle_filled(orb_rect.center(), 3.2, orb_col);

                ui.label(
                    egui::RichText::new("天京一区 · 凌霄仙境")
                        .size(12.5)
                        .strong()
                        .color(GOLD_HI),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (badge_txt, badge_col, badge_bg) = if ws_connected {
                        (
                            "流畅",
                            SAFE_HI,
                            egui::Color32::from_rgba_unmultiplied(18, 68, 56, 175),
                        )
                    } else {
                        (
                            "连接中…",
                            BORDER_GOLD,
                            egui::Color32::from_rgba_unmultiplied(72, 54, 18, 175),
                        )
                    };
                    egui::Frame::new()
                        .fill(badge_bg)
                        .stroke(egui::Stroke::new(0.8, badge_col.gamma_multiply(0.75)))
                        .corner_radius(egui::CornerRadius::same(9))
                        .inner_margin(egui::Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(badge_txt).size(10.5).strong().color(badge_col));
                        });
                });
            });
        });
}

fn render_status_caption(ui: &mut egui::Ui, state: &AuthCreatorUiState) {
    if state.status_is_error {
        egui::Frame::new()
            .fill(egui::Color32::from_rgba_unmultiplied(92, 20, 26, 155))
            .stroke(egui::Stroke::new(0.9, PVP_HI))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(egui::RichText::new(&state.status_text).size(11.5).color(PVP_HI))
                        .wrap(),
                );
            });
    } else {
        ui.vertical_centered(|ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&state.status_text)
                        .size(11.5)
                        .color(TEXT_SECONDARY),
                )
                .wrap(),
            );
        });
    }
}
