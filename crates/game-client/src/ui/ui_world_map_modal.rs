//! Pure-Rust WASM/Native `egui 0.36` Declarative-Skinned 10-Map Teleport & Current-Scene Directory Modal.
//!
//! Zero static PNGs, zero missing glyphs (`xianmeng_cjk.otf` 100% covered).

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_pet_realm_hud::render_pet_realm_map_card;
use crate::ui::ui_world_hud::{WorldHudAction, WorldHudContext, WorldHudUiState};

pub(crate) fn render_world_map_modal(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) {
    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("xm_map_modal_scrim")))
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 105));

    egui::Area::new(egui::Id::new("xm_rust_world_map_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    ui.set_width(590.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 17.0);
                        ui.label(
                            egui::RichText::new("九州仙域 · 十方传送与场景导览 (M)")
                                .size(15.0)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                "关闭", egui::vec2(64.0, 26.0), TEXT_PRIMARY, 11.5, true,
                            ).clicked() {
                                state.world_map_open = false;
                            }
                        });
                    });
                    ui.add_space(3.0);
                    paint_skinned_divider(ui, skin, catalog, 590.0);
                    ui.add_space(5.0);
                    if render_pet_realm_map_card(ui, &mut state.pet_realm, wctx, catalog, skin, outbound) {
                        state.world_map_open = false;
                    }
                    ui.add_space(6.0);

                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(332.0);
                            ui.label(egui::RichText::new("十方主城与野外领地（点击即刻传送）").size(12.0).strong().color(GOLD_HI));
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical().max_height(360.0).min_scrolled_height(330.0).show(ui, |ui| {
                                for m in &wctx.game_data.maps.maps {
                                    let here = m.id == wctx.active_map_id;
                                    let (tag, col) = if m.is_pvp { ("PVP", PVP_HI) } else { ("安全", SAFE_HI) };
                                    let txt = format!("[{tag}] {} · {}{}", m.id, m.name, if here { "（当前）" } else { "" });
                                    let bg = if here { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                                    let btn = skinned_button(
                                        ui, skin, catalog, bg, None, None, &txt,
                                        egui::vec2(316.0, 25.0), if here { GOLD_HI } else { col }, 11.5, !here,
                                    );
                                    if btn.clicked() {
                                        outbound.push(ClientMsg::EnterMap { map_id: m.id.clone() });
                                        state.world_map_open = false;
                                    }
                                    ui.add_space(2.0);
                                }
                            });
                        });
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.set_width(240.0);
                            ui.label(egui::RichText::new("当前场景快捷寻路").size(12.0).strong().color(JADE_HI));
                            ui.add_space(4.0);
                            egui::Frame::new()
                                .fill(BG_INSET.gamma_multiply(0.88))
                                .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                                .corner_radius(egui::CornerRadius::same(5))
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical().max_height(318.0).min_scrolled_height(300.0).show(ui, |ui| {
                                        ui.set_width(222.0);
                                        if let Some(map) = wctx.active_map {
                                            for prop in map.props.iter().filter(|p| p.asset_id.starts_with("npc_")) {
                                                let lbl = format!("[人物] {} ({},{})", prop.label, prop.x, prop.y);
                                                if skinned_button(
                                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None, &lbl,
                                                    egui::vec2(214.0, 25.0), TEXT_PRIMARY, 11.0, true,
                                                ).clicked() {
                                                    actions.push(WorldHudAction::WalkToTile(prop.x as u16, prop.y as u16));
                                                    state.world_map_open = false;
                                                }
                                                ui.add_space(3.0);
                                            }
                                            for mk in map.markers.iter().filter(|m| m.kind == "portal") {
                                                let lbl = format!("[传送] {} ({},{})", mk.label, mk.x, mk.y);
                                                if skinned_button(
                                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None, &lbl,
                                                    egui::vec2(214.0, 25.0), JADE_HI, 11.0, true,
                                                ).clicked() {
                                                    actions.push(WorldHudAction::WalkToTile(mk.x as u16, mk.y as u16));
                                                    state.world_map_open = false;
                                                }
                                                ui.add_space(3.0);
                                            }
                                        } else {
                                            ui.label(egui::RichText::new("正在加载当前地图导览…").size(11.0).color(TEXT_SECONDARY));
                                        }
                                    });
                                });
                        });
                    });
                },
            );
        });
}
