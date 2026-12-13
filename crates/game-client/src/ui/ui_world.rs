//! Native `egui 0.36` UI screens for Login, 4-Class Preview, and 2.5D World Roaming / AOI / PVP HUD.

use shared_proto::ClientMsg;

use crate::ui_theme::{
    apply_guofeng_theme, guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
};
use crate::world_scene::{ClientScreen, PvpButtonState, WorldClientState};

/// Render one immediate-mode `egui` frame for Login / ClassSelect / WorldRoaming,
/// pushing user-triggered protocol commands into `outbound`.
pub fn render_world_egui_frame(
    ctx: &egui::Context,
    state: &mut WorldClientState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };

    let mut output = ctx.run_ui(raw_input, |ui| match state.screen {
        ClientScreen::Login => {
            egui::Window::new("仙盟斩道 · 账号登录")
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.colored_label(GOLD_HI, &state.login.status_message);
                    ui.horizontal(|ui| {
                        ui.label("账号:");
                        ui.text_edit_singleline(&mut state.login.username);
                    });
                    ui.horizontal(|ui| {
                        ui.label("密码:");
                        ui.text_edit_singleline(&mut state.login.password);
                    });
                    ui.horizontal(|ui| {
                        if ui.button("注册并登录").clicked() {
                            outbound.push(state.build_register_msg());
                        }
                        if ui.button("登录仙盟").clicked() {
                            outbound.push(state.build_login_msg());
                        }
                    });
                });
        }
        ClientScreen::ClassSelect => {
            egui::Window::new("仙盟斩道 · 四大职业创角选职（核心技能默认全解锁）")
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .default_width(760.0)
                .show(ui.ctx(), |ui| {
                    ui.colored_label(GOLD_HI, &state.login.status_message);
                    ui.horizontal(|ui| {
                        ui.label("角色道号:");
                        ui.text_edit_singleline(&mut state.login.char_name);
                    });
                    ui.separator();
                    let mut chosen = state.login.selected_class;
                    ui.horizontal(|ui| {
                        for card in &state.login.class_previews {
                            let label = format!("{}（{}）", card.name, card.role_label);
                            if ui.selectable_label(chosen == card.class_id, label).clicked() {
                                chosen = card.class_id;
                            }
                        }
                    });
                    state.login.selected_class = chosen;

                    if let Some(card) = state
                        .login
                        .class_previews
                        .iter()
                        .find(|c| c.class_id == state.login.selected_class)
                    {
                        guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
                            ui.colored_label(
                                GOLD_HI,
                                format!(
                                    "{} · {} | 人物固定资质 {} | 全部 6 核心技默认 {} 级解锁 + 固定 {} 点道途专精",
                                    card.name,
                                    card.role_label,
                                    card.base_aptitude,
                                    card.default_skill_rank,
                                    card.bonus_route_points
                                ),
                            );
                            ui.colored_label(JADE_HI, format!("职业被动【{}】：{}", card.passive_name, card.passive_desc));
                            ui.label("默认已解锁核心技能：");
                            for (sname, sdesc, mp) in &card.core_skills {
                                ui.label(format!("  • {sname}（耗蓝 {mp} MP）：{sdesc}"));
                            }
                            ui.label("可选道途专精分支（固定 6 点自由分配，无练级刷经验）：");
                            for (rname, rdesc) in &card.route_branches {
                                ui.label(format!("  ◆ {rname}：{rdesc}"));
                            }
                        });
                    }

                    ui.separator();
                    if ui.button("确认创角 · 踏入天京仙城").clicked() {
                        outbound.push(state.build_create_char_msg());
                    }
                });
        }
        ClientScreen::WorldRoaming | ClientScreen::InBattle => {
            let banner = state.zone_banner();
            egui::Window::new("顶部地图与领地状态栏")
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 12.0))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.colored_label(
                        if banner.is_pvp { PVP_HI } else { SAFE_HI },
                        egui::RichText::new(&banner.banner_text).strong().size(15.0),
                    );
                    if let Some(bgm) = &state.active_bgm_id {
                        ui.label(format!(
                            "当前音律：{bgm} | 徽标：{} | 同图玩家：{}",
                            banner.badge_atlas_key,
                            state.aoi_entities.len()
                        ));
                    }
                    if let Some((code, msg)) = &state.last_error {
                        ui.colored_label(PVP_HI, format!("[{code:?}] {msg}"));
                    }
                });

            // 10-Map Portal Bar (5 Safe + 5 PVP), anchored Top-Right
            egui::Window::new("十方仙域传送阵")
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 12.0))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    for m in &state.data.maps.maps {
                        let tag = if m.is_pvp { "PVP" } else { "安全" };
                        let label = egui::RichText::new(format!("[{tag}] {} ({})", m.name, m.id))
                            .color(if m.is_pvp { PVP_HI } else { SAFE_HI });
                        if ui.button(label).clicked() {
                            if let Ok(cmd) = state.request_enter_map(&m.id) {
                                outbound.push(cmd);
                            }
                        }
                    }
                });

            // AOI Player Roster & Overhead Badges, anchored Bottom-Left
            let tags = state.overhead_tags();
            let mut clicked_id = None;
            egui::Window::new("视野内同图修士 (AOI)")
                .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    for tag in &tags {
                        let guild = tag.guild_badge.as_deref().unwrap_or("[散修]");
                        let aura = if tag.has_potential_aura { " [潜能]" } else { "" };
                        let battle = if tag.in_battle { " [战斗中]" } else { "" };
                        let line = format!("{} {}{}{}", tag.name, guild, aura, battle);
                        if tag.is_self {
                            ui.colored_label(GOLD_HI, format!("(己方) {line}"));
                        } else if ui.button(line).clicked() {
                            clicked_id = Some(tag.char_id);
                        }
                    }
                });
            if let Some(tid) = clicked_id {
                state.click_player(tid);
            }

            // Clicked Player Interaction Popup, anchored Center
            if let Some(menu) = state.active_interaction_menu() {
                egui::Window::new(format!("交互菜单 · {}", menu.target_name))
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        let gstr = menu.target_guild_name.as_deref().unwrap_or("无帮派");
                        ui.label(format!(
                            "帮派：{gstr}{}",
                            if menu.is_target_map_owner {
                                " [本图占领领主]"
                            } else {
                                ""
                            }
                        ));
                        match &menu.pvp_button {
                            PvpButtonState::Disabled { label, tooltip, .. } => {
                                ui.add_enabled(false, egui::Button::new(label));
                                ui.colored_label(GOLD_HI, tooltip);
                            }
                            PvpButtonState::EnabledNormal { label, tooltip } => {
                                if ui.button(label).on_hover_text(tooltip).clicked() {
                                    outbound.push(ClientMsg::InitiatePvp {
                                        target_char_id: menu.target_char_id,
                                    });
                                }
                            }
                            PvpButtonState::HighlightedConqueror { label, tooltip } => {
                                let btn = egui::Button::new(
                                    egui::RichText::new(label).color(GOLD_HI).strong(),
                                );
                                if ui.add(btn).on_hover_text(tooltip).clicked() {
                                    outbound.push(ClientMsg::InitiatePvp {
                                        target_char_id: menu.target_char_id,
                                    });
                                }
                                ui.colored_label(GOLD_HI, tooltip);
                            }
                        }
                    });
            }
        }
    });

    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
