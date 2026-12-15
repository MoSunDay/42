//! Right-Side Jade-Slip Realm Detail Scroll (`灵境玉简详情卷`) & Scene Quick-Pathfinding.

use game_data::{GameData, RealmPlane};
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::typography::{font_body, rich_caption, rich_heading_in};
use crate::ui::ui_skin::{skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::{WorldHudAction, WorldHudContext, WorldHudUiState};
use crate::ui::world_map::{parse_hex_color32, MapModalTab, WorldMapViewState};

/// Render the right-hand Jade-Slip Detail Card + Current-Scene Quick-Pathfinding pane.
/// Returns `true` if a teleport or walk action should close the world map modal.
#[allow(clippy::too_many_arguments)]
pub fn render_detail_scroll_column(
    ui: &mut egui::Ui,
    right_w: f32,
    canvas_h: f32,
    state: &mut WorldHudUiState,
    view: &mut WorldMapViewState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) -> bool {
    let mut should_close = false;

    // 1. Selected Realm / Expansion Jade-Slip Detail Card
    let detail_ok = if let Some(node) = wctx.game_data.realm_node(&view.selected_map_id) {
        let is_here = node.id == wctx.active_map_id;
        let accent = parse_hex_color32(&node.accent_hex, GOLD_HI);
        let zone_col = if node.is_pvp { PVP_HI } else { SAFE_HI };

        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(egui::Stroke::new(1.1, if is_here { GOLD_HI } else { BORDER_GOLD.linear_multiply(0.68) }))
            .corner_radius(egui::CornerRadius::same(7))
            .inner_margin(egui::Margin::symmetric(11, 9))
            .show(ui, |ui| {
                ui.set_width(right_w - 22.0);
                // Title + ID seal
                ui.horizontal(|ui| {
                    ui.label(rich_heading_in(ui.ctx(), &node.name, 14.5, GOLD_HI));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("[{}]", node.id)).font(font_body(10.0)).color(TEXT_SECONDARY));
                    });
                });

                // Plane + Stratum + PVP/Safe + Star badge strip
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 3.0);
                    paint_tag_chip(ui, node.stratum.short_label(), accent);
                    paint_tag_chip(ui, if node.is_pvp { "赤域争锋" } else { "青域安澜" }, zone_col);
                    paint_tag_chip(ui, &format!("推荐 {}★", node.recommended_star), GOLD_HI);
                    if is_here {
                        paint_tag_chip(ui, "当前所在", JADE_HI);
                    }
                });

                ui.add_space(5.0);
                // Poetic lore & guardian parchment box
                egui::Frame::new()
                    .fill(BG_INSET)
                    .stroke(egui::Stroke::new(0.7, BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(right_w - 40.0);
                        ui.label(egui::RichText::new(&node.realm_title).size(10.5).strong().color(accent));
                        ui.label(egui::RichText::new(&node.lore).size(10.5).color(TEXT_PRIMARY.linear_multiply(0.92)));
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(format!("镇守 · {}", node.guardian)).size(10.0).color(GOLD_HI.linear_multiply(0.88)));
                        if node.plane == RealmPlane::MortalKyushu && node.is_pvp && is_here {
                            if let Some(ref g) = state.map_owner_guild {
                                ui.label(egui::RichText::new(format!("占领仙盟 · {g}")).size(10.0).color(SAFE_HI));
                            }
                        }
                    });

                // Featured Drops resolved from GameData
                ui.add_space(5.0);
                if node.featured_drops.is_empty() {
                    ui.label(rich_caption("主城仙枢：百业坊市、跨界云舟与门派接引齐备。").size(10.0));
                } else {
                    ui.label(egui::RichText::new("灵境特产").size(10.5).strong().color(JADE_HI));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                        for drop_id in node.featured_drops.iter().take(4) {
                            let (lbl, col) = resolve_drop_badge(wctx.game_data, drop_id);
                            paint_tag_chip(ui, &lbl, col);
                        }
                    });
                }

                // Adjacent spirit-vein quick-jump chips
                let neighbors = wctx.game_data.realm_atlas.neighbors_of(&node.id);
                if !neighbors.is_empty() {
                    ui.add_space(5.0);
                    ui.label(egui::RichText::new("灵脉直连").size(10.2).strong().color(TEXT_SECONDARY));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                        let mut jump_to: Option<String> = None;
                        for nbr in neighbors.iter().take(4) {
                            let btn = egui::Button::new(
                                egui::RichText::new(&nbr.short_name)
                                    .size(9.8)
                                    .color(if nbr.is_pvp { PVP_HI } else { JADE_HI }),
                            )
                            .fill(BG_INSET)
                            .stroke(egui::Stroke::new(0.7, BORDER_GOLD.linear_multiply(0.42)));
                            if ui.add(btn).clicked() {
                                jump_to = Some(nbr.id.clone());
                            }
                        }
                        if let Some(next_id) = jump_to {
                            view.selected_map_id = next_id;
                        }
                    });
                }

                ui.add_space(7.0);
                let cta_lbl = if is_here {
                    "身处此境".to_string()
                } else {
                    format!("{} · {}", node.plane.teleport_verb(), node.short_name)
                };
                let btn_skin = if is_here { "ui_btn_jade_9slice" } else { "ui_btn_cta_gold_9slice" };
                if skinned_button(
                    ui,
                    skin,
                    catalog,
                    btn_skin,
                    None,
                    None,
                    &cta_lbl,
                    egui::vec2(right_w - 24.0, 29.0),
                    if is_here { TEXT_SECONDARY } else { egui::Color32::from_rgb(24, 16, 6) },
                    11.8,
                    !is_here,
                )
                .clicked()
                {
                    outbound.push(ClientMsg::EnterMap { map_id: node.id.clone() });
                    should_close = true;
                }
            });
        true
    } else if let Some(em) = wctx.game_data.expansion_map(&view.selected_map_id) {
        let is_here = em.id == wctx.active_map_id;
        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(egui::Stroke::new(1.1, BORDER_GOLD.linear_multiply(0.70)))
            .corner_radius(egui::CornerRadius::same(7))
            .inner_margin(egui::Margin::symmetric(11, 9))
            .show(ui, |ui| {
                ui.set_width(right_w - 22.0);
                ui.label(rich_heading_in(ui.ctx(), &em.name, 14.0, GOLD_HI));
                ui.horizontal_wrapped(|ui| {
                    paint_tag_chip(ui, em.category.zh_label(), JADE_HI);
                    paint_tag_chip(ui, if em.is_pvp { "赤域争锋" } else { "秘境安域" }, if em.is_pvp { PVP_HI } else { SAFE_HI });
                });
                ui.add_space(4.0);
                ui.label(rich_caption(format!("所属主域：{} · 尺寸 {}×{}", em.parent_hub_id, em.min_width, em.min_height)));
                ui.add_space(7.0);
                let cta = if is_here { "身处此境".to_string() } else { format!("踏入秘境 · {}", em.id) };
                if skinned_button(
                    ui, skin, catalog, if is_here { "ui_btn_jade_9slice" } else { "ui_btn_cta_gold_9slice" },
                    None, None, &cta, egui::vec2(right_w - 24.0, 29.0),
                    if is_here { TEXT_SECONDARY } else { egui::Color32::from_rgb(24, 16, 6) },
                    11.8, !is_here,
                )
                .clicked()
                {
                    outbound.push(ClientMsg::EnterMap { map_id: em.id.clone() });
                    should_close = true;
                }
            });
        true
    } else {
        false
    };

    if !detail_ok {
        view.active_tab = MapModalTab::Kyushu;
        view.selected_map_id = "M01".to_string();
    }

    // 2. Current-Scene Quick-Pathfinding (NPCs & Portals)
    ui.add_space(8.0);
    let nav_h = (canvas_h - 210.0).clamp(112.0, 224.0);
    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(0.9, BORDER_SUBTLE))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(right_w - 22.0);
            ui.label(rich_heading_in(ui.ctx(), "当前场景快捷寻路", 12.2, JADE_HI));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(nav_h).show(ui, |ui| {
                if let Some(map) = wctx.active_map {
                    let mut any_poi = false;
                    for prop in map.props.iter().filter(|p| p.asset_id.starts_with("npc_")) {
                        any_poi = true;
                        let lbl = format!("仙官 · {} ({},{})", prop.label, prop.x, prop.y);
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            &lbl, egui::vec2(right_w - 34.0, 24.0), TEXT_PRIMARY, 10.6, true,
                        )
                        .clicked()
                        {
                            actions.push(WorldHudAction::WalkToTile(prop.x as u16, prop.y as u16));
                            should_close = true;
                        }
                        ui.add_space(3.0);
                    }
                    for mk in map.markers.iter().filter(|m| m.kind == "portal") {
                        any_poi = true;
                        let lbl = format!("传送阵 · {} ({},{})", mk.label, mk.x, mk.y);
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            &lbl, egui::vec2(right_w - 34.0, 24.0), GOLD_HI, 10.6, true,
                        )
                        .clicked()
                        {
                            actions.push(WorldHudAction::WalkToTile(mk.x as u16, mk.y as u16));
                            should_close = true;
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

    should_close
}

fn paint_tag_chip(ui: &mut egui::Ui, text: &str, col: egui::Color32) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 26))
        .stroke(egui::Stroke::new(0.75, col.linear_multiply(0.72)))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(9.6).color(col));
        });
}

fn resolve_drop_badge(data: &GameData, drop_id: &str) -> (String, egui::Color32) {
    if let Some(a) = data.artifact(drop_id) {
        return (a.name.clone(), GOLD_HI);
    }
    if data.gems.spirit_anchor_jade.id == drop_id {
        return (data.gems.spirit_anchor_jade.name.clone(), grade_color(data.gems.spirit_anchor_jade.grade));
    }
    if let Some(g) = data.gems.gems.iter().find(|g| g.id == drop_id) {
        return (g.name.clone(), JADE_HI);
    }
    if let Some(m) = data.medicines.medicines.iter().find(|m| m.id == drop_id) {
        return (m.name.clone(), grade_color(m.grade));
    }
    if let Some(e) = data.enlightenment.schools.iter().find(|e| e.id == drop_id) {
        return (e.name.clone(), egui::Color32::from_rgb(196, 136, 255));
    }
    if let Some(item) = data.items.get(drop_id) {
        return (item.name.clone(), GOLD_HI);
    }
    (drop_id.to_string(), TEXT_SECONDARY)
}
