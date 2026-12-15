//! Pure-Rust WASM/Native `egui 0.36` Kyushu Mountain & River Scroll Map Modal (`九州山河舆图`).
//!
//! Replaces flat full-width teleport pill lists with an interactive hand-painted Guofeng map canvas:
//! - Left (`524×388`): 10 canonical realms (`M01`–`M10`) plotted on Kyushu mountain/river contours with
//!   silk-road routes, emerald safe halos, crimson PVP territorial halos, and pulsing player beacon.
//! - Right (`292px`): Selected realm preview scroll card (status seal, featured drops, golden sheen
//!   one-click teleport CTA), Wanling Spirit Realm entry card, and Current-Scene quick-pathfinding.

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::typography::{rich_caption, rich_heading_in};
use crate::ui::ui_guofeng_art::paint_modal_scroll_header;
use crate::ui::ui_kyushu_map_canvas::paint_kyushu_map_canvas;
use crate::ui::ui_pet_realm_hud::render_pet_realm_map_card;
use crate::ui::ui_skin::{show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::{WorldHudAction, WorldHudContext, WorldHudUiState};

const SELECTED_MAP_KEY: &str = "xm_kyushu_selected_map_id";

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
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 118));

    let mut selected_id = ctx
        .data(|d| d.get_temp::<String>(egui::Id::new(SELECTED_MAP_KEY)))
        .filter(|id| wctx.game_data.maps.maps.iter().any(|m| m.id == *id))
        .unwrap_or_else(|| wctx.active_map_id.to_string());

    let modal_w = (screen.width() - 48.0).clamp(640.0, 860.0);
    let left_w = (modal_w - 318.0).max(340.0);
    let right_w = (modal_w - left_w - 14.0).max(264.0);

    egui::Area::new(egui::Id::new("xm_rust_world_map_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_skin_lacquer_gilt",
                egui::Margin::symmetric(16, 14),
                |ui, skin| {
                    ui.set_width(modal_w);
                    if paint_modal_scroll_header(
                        ui,
                        skin,
                        catalog,
                        "ui_icon_map",
                        "九州山河舆图 · 十方仙域与灵境导览 (M)",
                        "单击山河地标阅览特产与疆域，双击或点右侧传送卷立即御剑直达",
                        modal_w,
                    ) {
                        state.world_map_open = false;
                    }

                    ui.horizontal_top(|ui| {
                        // Left: Hand-painted Kyushu mountain & river map canvas + Wanling Realm card
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            if let Some((clicked_id, double_clicked)) = paint_kyushu_map_canvas(
                                ui,
                                egui::vec2(left_w, 344.0),
                                &wctx.game_data.maps.maps,
                                wctx.active_map_id,
                                &selected_id,
                            ) {
                                selected_id = clicked_id.clone();
                                if double_clicked && clicked_id != wctx.active_map_id {
                                    outbound.push(ClientMsg::EnterMap { map_id: clicked_id });
                                    state.world_map_open = false;
                                }
                            }
                            ui.add_space(8.0);
                            if render_pet_realm_map_card(ui, &mut state.pet_realm, wctx, catalog, skin, outbound) {
                                state.world_map_open = false;
                            }
                        });

                        ui.add_space(12.0);

                        // Right: Selected Territory Scroll Card + Current Scene Quick-Pathfinding
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            if let Some(spec) = wctx
                                .game_data
                                .maps
                                .maps
                                .iter()
                                .find(|m| m.id == selected_id)
                                .or_else(|| wctx.game_data.maps.maps.first())
                            {
                                let is_here = spec.id == wctx.active_map_id;
                                let (zone_lbl, zone_col) = if spec.is_pvp {
                                    ("赤域 · 开放 PVP 争锋", PVP_HI)
                                } else {
                                    ("青域 · 安全仙境", SAFE_HI)
                                };
                                egui::Frame::new()
                                    .fill(BG_CARD)
                                    .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.75)))
                                    .corner_radius(egui::CornerRadius::same(7))
                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(right_w - 24.0);
                                        ui.horizontal(|ui| {
                                            ui.label(rich_heading_in(ui.ctx(), &spec.name, 14.0, GOLD_HI));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.colored_label(zone_col, egui::RichText::new(zone_lbl).size(10.5).strong());
                                            });
                                        });
                                        ui.add_space(3.0);
                                        ui.label(rich_caption(format!(
                                            "地标编号 {} · {}",
                                            spec.id,
                                            if spec.is_main_city {
                                                "仙盟枢纽主城 · 商会/拜师/帮派总坛"
                                            } else if spec.conquerable {
                                                "帮派可占领灵脉，产出高阶法器与宝石"
                                            } else {
                                                "和平修炼与采药灵地，无恶意切磋风险"
                                            }
                                        )).size(10.5));
                                        if !spec.featured_drops.is_empty() {
                                            ui.add_space(5.0);
                                            ui.label(egui::RichText::new("疆域核心特产").size(10.5).strong().color(JADE_HI));
                                            let drop_names: Vec<String> = spec
                                                .featured_drops
                                                .iter()
                                                .take(4)
                                                .map(|id| {
                                                    wctx.game_data
                                                        .items
                                                        .resolve(id)
                                                        .map(|d| d.name.clone())
                                                        .unwrap_or_else(|| id.clone())
                                                })
                                                .collect();
                                            ui.label(egui::RichText::new(drop_names.join(" · ")).size(10.5).color(TEXT_PRIMARY));
                                        }
                                        ui.add_space(8.0);
                                        let cta_lbl = if is_here { "身处此境" } else { "御剑传送至此境" };
                                        let btn_skin = if is_here { "ui_btn_jade_9slice" } else { "ui_btn_cta_gold_9slice" };
                                        if skinned_button(
                                            ui,
                                            skin,
                                            catalog,
                                            btn_skin,
                                            None,
                                            None,
                                            cta_lbl,
                                            egui::vec2(right_w - 26.0, 30.0),
                                            if is_here { TEXT_SECONDARY } else { egui::Color32::from_rgb(24, 16, 6) },
                                            12.0,
                                            !is_here,
                                        )
                                        .clicked()
                                        {
                                            outbound.push(ClientMsg::EnterMap { map_id: spec.id.clone() });
                                            state.world_map_open = false;
                                        }
                                    });
                            }

                            ui.add_space(10.0);
                            egui::Frame::new()
                                .fill(BG_INSET)
                                .stroke(egui::Stroke::new(0.9, BORDER_SUBTLE))
                                .corner_radius(egui::CornerRadius::same(7))
                                .inner_margin(egui::Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width(right_w - 24.0);
                                    ui.label(rich_heading_in(ui.ctx(), "当前场景快捷寻路", 12.5, JADE_HI));
                                    ui.add_space(5.0);
                                    egui::ScrollArea::vertical().max_height(216.0).show(ui, |ui| {
                                        if let Some(map) = wctx.active_map {
                                            let mut any_poi = false;
                                            for prop in map.props.iter().filter(|p| p.asset_id.starts_with("npc_")) {
                                                any_poi = true;
                                                let lbl = format!("仙官 · {} ({},{})", prop.label, prop.x, prop.y);
                                                if skinned_button(
                                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                                    &lbl, egui::vec2(right_w - 34.0, 26.0), TEXT_PRIMARY, 11.0, true,
                                                )
                                                .clicked()
                                                {
                                                    actions.push(WorldHudAction::WalkToTile(prop.x as u16, prop.y as u16));
                                                    state.world_map_open = false;
                                                }
                                                ui.add_space(3.0);
                                            }
                                            for mk in map.markers.iter().filter(|m| m.kind == "portal") {
                                                any_poi = true;
                                                let lbl = format!("传送阵 · {} ({},{})", mk.label, mk.x, mk.y);
                                                if skinned_button(
                                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                                    &lbl, egui::vec2(right_w - 34.0, 26.0), GOLD_HI, 11.0, true,
                                                )
                                                .clicked()
                                                {
                                                    actions.push(WorldHudAction::WalkToTile(mk.x as u16, mk.y as u16));
                                                    state.world_map_open = false;
                                                }
                                                ui.add_space(3.0);
                                            }
                                            if !any_poi {
                                                ui.label(rich_caption("当前场景暂无命名仙官或传送阵点。"));
                                            }
                                        } else {
                                            ui.label(rich_caption("正在加载当前场景舆图数据…"));
                                        }
                                    });
                                });
                        });
                    });
                },
            );
        });

    ctx.data_mut(|d| d.insert_temp(egui::Id::new(SELECTED_MAP_KEY), selected_id));
}
