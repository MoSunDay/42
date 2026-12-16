//! Right-Upper-Left 360° Interactive Daoist Formation Pet Showcase Stage (`stage_panel.rs`).
//!
//! Renders the selected Summoned Beast over a living Daoist formation pedestal (`paint_stage_pedestal_backdrop`),
//! supporting smooth horizontal mouse-drag 360° rotation, grade/burn seals, and loadout buttons.

use game_data::Grade;
use shared_proto::ClientMsg;

use crate::ui::pet_ui::PetUiServices;
use crate::ui::pet_workbench::{PetWorkbenchCard, PetWorkbenchState};
use crate::ui::typography::{rich_caption, rich_heading_in};
use crate::ui::ui_guofeng_art::paint_stage_pedestal_backdrop;
use crate::ui::ui_pet_subtabs::{push_or_banner, role_cn};
use crate::ui::ui_theme::{
    grade_color, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render the 196px interactive 360-degree Daoist Formation Pet Showcase Stage.
pub fn render_pet_stage_panel<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    card: &PetWorkbenchCard,
    services: &mut PetUiServices<'_, F>,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    let is_starter = card.loadout_slot == Some(0);
    let is_carried = card.loadout_slot.is_some();
    let frame_border = if card.burn_active { EMBER_HI } else { BORDER_GOLD };

    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(1.1, frame_border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(184.0);
            ui.set_min_height(266.0);

            ui.vertical_centered(|ui| {
                // Name + Role + Deployment Status
                ui.label(rich_heading_in(ui.ctx(), &card.name, 14.5, grade_color(card.grade)));
                let st_lbl = if is_starter {
                    ("参战首发", GOLD_HI)
                } else if is_carried {
                    ("随身携带", SAFE_HI)
                } else {
                    ("仙府休养", TEXT_SECONDARY)
                };
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(role_cn(card.role)).size(10.0).color(JADE_HI));
                    ui.colored_label(TEXT_SECONDARY, "·");
                    ui.label(egui::RichText::new(st_lbl.0).size(10.0).strong().color(st_lbl.1));
                });

                ui.add_space(4.0);

                // 360° Interactive Daoist Formation Stage Canvas (168 × 154)
                let stage_size = egui::vec2(168.0, 154.0);
                let (stage_rect, stage_resp) = ui.allocate_exact_size(stage_size, egui::Sense::click_and_drag());
                if stage_resp.dragged() {
                    state.stage_yaw_deg = (state.stage_yaw_deg + stage_resp.drag_delta().x * 1.15).rem_euclid(360.0);
                }
                if stage_resp.double_clicked() {
                    state.stage_yaw_deg = 24.0;
                }

                let t_sec = ui.input(|i| i.time as f32);
                let accent = if card.burn_active { EMBER_HI } else { grade_color(card.grade) };
                paint_stage_pedestal_backdrop(ui.painter(), stage_rect, accent, t_sec);

                // Turntable 3D figure layered cleanly over the glowing formation pedestal
                let aid = state.asset_id_for_archetype(&card.archetype_id).to_string();
                let tid = services
                    .pet_turntable(ui.ctx(), &aid, card.grade, state.stage_yaw_deg, 224)
                    .or_else(|| services.pet_portrait(ui.ctx(), &aid, card.grade, 160));
                if let Some(tex) = tid {
                    let bob = (t_sec * 2.2).sin() * 2.0;
                    let img_rect = egui::Rect::from_center_size(
                        stage_rect.center() + egui::vec2(0.0, -2.0 + bob),
                        egui::vec2(142.0, 142.0),
                    );
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(tex, img_rect, uv, egui::Color32::WHITE);
                } else {
                    ui.painter().text(
                        stage_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "灵",
                        egui::FontId::proportional(28.0),
                        grade_color(card.grade),
                    );
                }

                // Top-left carved grade vermilion/gilt seal stamp
                let seal_r = egui::Rect::from_min_size(stage_rect.min + egui::vec2(6.0, 6.0), egui::vec2(26.0, 18.0));
                ui.painter().rect_filled(seal_r, 4.0, egui::Color32::from_rgba_unmultiplied(16, 18, 30, 215));
                ui.painter().rect_stroke(seal_r, 4.0, egui::Stroke::new(1.0, grade_color(card.grade)), egui::StrokeKind::Inside);
                ui.painter().text(
                    seal_r.center(),
                    egui::Align2::CENTER_CENTER,
                    card.grade.zh_name(),
                    egui::FontId::proportional(11.0),
                    grade_color(card.grade),
                );

                // Bottom micro rotate hint
                let hint_pos = egui::pos2(stage_rect.center().x, stage_rect.max.y - 9.0);
                ui.painter().text(
                    hint_pos,
                    egui::Align2::CENTER_CENTER,
                    format!("拖拽赏 360° · {}°", state.stage_yaw_deg.round() as i32),
                    egui::FontId::proportional(9.0),
                    TEXT_SECONDARY,
                );
                stage_resp.on_hover_text("左右拖拽可 360° 旋转观赏灵兽 3D 全身姿，双击复位默认视角");

                ui.add_space(4.0);

                // Lineage / Trade / Burn status strip
                let trade_badge = if card.burn_active {
                    ("燃魂 +10% · 帮战后消", EMBER_HI)
                } else if card.tradable {
                    ("丙+可交易", SAFE_HI)
                } else {
                    ("契约绑定", TEXT_SECONDARY)
                };
                ui.horizontal(|ui| {
                    ui.label(rich_caption(format!("第{}代", card.generation.max(1))).size(9.8));
                    ui.colored_label(BORDER_SUBTLE, "·");
                    ui.label(egui::RichText::new(trade_badge.0).size(9.8).color(trade_badge.1));
                });

                ui.add_space(5.0);

                // Sculpted Loadout Action Row
                ui.horizontal(|ui| {
                    let deploy_lbl = if is_starter { "★ 参战中" } else { "★ 参战" };
                    let deploy_btn = egui::Button::new(
                        egui::RichText::new(deploy_lbl)
                            .size(11.0)
                            .strong()
                            .color(if is_starter { TEXT_SECONDARY } else { GOLD_HI }),
                    )
                    .fill(egui::Color32::from_rgba_unmultiplied(46, 36, 18, 224))
                    .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(if is_starter { 0.4 } else { 0.9 })))
                    .corner_radius(5.0)
                    .min_size(egui::vec2(82.0, 25.0));
                    if ui.add_enabled(!is_starter, deploy_btn).clicked() {
                        push_or_banner(
                            state.request_set_loadout(card.pet_id, 0),
                            outbound,
                            &mut state.feedback_banner,
                        );
                    }

                    if is_carried {
                        let rest_btn = egui::Button::new(egui::RichText::new("休息").size(11.0).color(TEXT_PRIMARY))
                            .min_size(egui::vec2(78.0, 25.0));
                        if ui
                            .add(rest_btn)
                            .on_hover_text("休息后不占携带位，非燃魂丙+灵兽可上架交易行")
                            .clicked()
                        {
                            push_or_banner(
                                state.request_set_loadout(card.pet_id, u8::MAX),
                                outbound,
                                &mut state.feedback_banner,
                            );
                        }
                    } else if let Some(free) = state.first_free_carry_slot() {
                        let carry_btn = egui::Button::new(egui::RichText::new("携带").size(11.0).color(SAFE_HI))
                            .min_size(egui::vec2(78.0, 25.0));
                        if ui.add(carry_btn).clicked() {
                            push_or_banner(
                                state.request_set_loadout(card.pet_id, free),
                                outbound,
                                &mut state.feedback_banner,
                            );
                        }
                    } else {
                        ui.label(rich_caption("携带已满").size(10.0));
                    }
                });
            });
        });
}
