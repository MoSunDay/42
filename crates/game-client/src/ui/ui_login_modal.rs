//! Pure-Rust WASM/Native `egui 0.36` Stage 1 Declarative-Skinned Login & Registration Modal.
//!
//! Renders the centered Guofeng imperial plaque + Ruyi cloud-scroll 9-slice card (`ui_login_card_frame`),
//! carved inkstone text inputs (`ui_input_slot_9slice` / `ui_input_slot_focus_9slice`), gilded CTA
//! button, jade secondary buttons, and procedural emblem badges (`assets/ui/*.yaml`, zero `?` tofu).

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_auth_creator::AuthCreatorUiState;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, paint_skinned_plaque, show_skinned_panel,
    skinned_button, skinned_text_edit,
};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

pub(crate) fn render_login_modal(
    ctx: &egui::Context,
    state: &mut AuthCreatorUiState,
    catalog: Option<&AssetCatalog>,
    ws_connected: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    // Subtle dark-indigo atmospheric scrim framing the centered Guofeng hall plaque
    let screen = ctx.content_rect();
    let scrim = egui::Color32::from_rgba_unmultiplied(6, 10, 22, 92);
    ctx.layer_painter(egui::LayerId::background())
        .rect_filled(screen, 0.0, scrim);

    egui::Area::new(egui::Id::new("xm_rust_login_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let mut skin = std::mem::take(&mut state.skin);
            show_skinned_panel(
                ui,
                &mut skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(22, 18),
                |ui, skin| {
                    ui.set_width(384.0);
                    paint_skinned_plaque(
                        ui,
                        skin,
                        catalog,
                        "ui_login_plaque_banner",
                        egui::vec2(384.0, 68.0),
                        "《仙盟斩道》",
                        "素衣入世 · 问道长生 · 声明式程序化引擎",
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let inner_w = ui.available_width();
                        let badge_w = 188.0;
                        ui.add_space(((inner_w - badge_w) * 0.5).max(0.0));
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 15.0);
                        let (txt, col) = if ws_connected {
                            ("仙域二进制网关已连通", SAFE_HI)
                        } else {
                            ("正在连接仙域网关…", BORDER_GOLD)
                        };
                        ui.label(egui::RichText::new(txt).size(11.5).color(col));
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 384.0);
                    ui.add_space(6.0);

                    ui.label(egui::RichText::new("仙盟账号").size(12.0).strong().color(GOLD_HI));
                    ui.add_space(3.0);
                    let mut enter_hit = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let r = skinned_text_edit(
                            ui,
                            skin,
                            catalog,
                            &mut state.username,
                            272.0,
                            "输入账号（支持中文/字母，可自动或手动注册）",
                            false,
                        );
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
                            egui::vec2(104.0, 32.0),
                            TEXT_PRIMARY,
                            11.5,
                            true,
                        );
                        if rand_btn.clicked() {
                            state.fill_random_account();
                        }
                    });
                    ui.add_space(8.0);

                    ui.label(egui::RichText::new("通行密码").size(12.0).strong().color(GOLD_HI));
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let r = skinned_text_edit(
                            ui,
                            skin,
                            catalog,
                            &mut state.password,
                            314.0,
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
                            egui::vec2(62.0, 32.0),
                            JADE_HI,
                            11.5,
                            true,
                        );
                        if eye_btn.clicked() {
                            state.show_password = !state.show_password;
                        }
                    });
                    ui.add_space(12.0);

                    let busy = state.pending.is_some();
                    let primary_lbl = match state.pending {
                        Some("register") => "正在注册新号…",
                        Some("login") => "正在登录验证…",
                        _ => "登录仙盟 · 踏入仙途",
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let login_btn = skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_cta_gold_9slice",
                            Some("ui_btn_cta_gold_hover_9slice"),
                            Some("ui_emblem_sword_crest"),
                            primary_lbl,
                            egui::vec2(266.0, 38.0),
                            GOLD_HI,
                            13.5,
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
                            egui::vec2(110.0, 38.0),
                            TEXT_PRIMARY,
                            12.5,
                            !busy,
                        );
                        if reg_btn.clicked() {
                            state.submit_login(ws_connected, true, outbound);
                        }
                    });

                    ui.add_space(10.0);
                    egui::Frame::new()
                        .fill(BG_INSET.gamma_multiply(0.92))
                        .stroke(egui::Stroke::new(
                            0.9,
                            if state.status_is_error { PVP_HI } else { BORDER_SUBTLE },
                        ))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let c = if state.status_is_error { PVP_HI } else { TEXT_SECONDARY };
                            ui.label(egui::RichText::new(&state.status_text).size(11.0).color(c));
                        });
                },
            );
            state.skin = skin;
        });
}
