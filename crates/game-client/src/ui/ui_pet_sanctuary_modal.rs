//! Pure-Rust WASM/Native `egui 0.36` 「御灵驿站 · 御灵仙使」 Sanctuary Supply & Hourly Log Modal.
//!
//! Enables zero-map-switching pet progression inside `L01`:
//! - Inspect Bag stocks of capture tools, lure incense & upgrade pills
//! - Burn lure incense directly, jump to Market filter for capture tools, or open 炼灵古炉 workbench
//! - View live & session-recorded hourly Bing+ spawn history.

use game_data::{GameData, Grade, ItemCategory, ItemSubCategory};
use shared_proto::{CharSnapshot, ClientMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_battle_capture::{
    capture_tool_bag_count, CAPTURE_TOOL_JADE_NET_ID, CAPTURE_TOOL_ROPE_ID,
};
use crate::ui::ui_pet_capture_state::{PetCaptureModalState, PetCaptureUiAction};
use crate::ui::ui_pet_realm_hud::{grade_zh_tag, pet_realm_hourly_badge, PetRealmHudState};
use crate::ui::ui_pet_realm_spawns::hourly_spawn_grade_color;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

/// Build a canonical `ClientMsg::MarketQueryFiltered` targeting a specific Pet Realm supply item.
pub fn build_pet_supply_market_query(item_def_id: &str) -> ClientMsg {
    ClientMsg::MarketQueryFiltered {
        category: Some(ItemCategory::Treasure),
        sub_category: Some(ItemSubCategory::PetCaptureTool),
        item_def_id: Some(item_def_id.to_string()),
        grade_filter: None,
        min_price: None,
        max_price: None,
        keyword: None,
    }
}

/// Render the 「御灵驿站 · 御灵仙使」 Supply & Hourly Spawn Log modal when opened on `L01`.
#[allow(clippy::too_many_arguments)]
pub fn render_pet_sanctuary_supply_modal(
    ctx: &egui::Context,
    state: &mut PetCaptureModalState,
    pet_hud: &PetRealmHudState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<PetCaptureUiAction>,
) {
    if !state.sanctuary_supply_open {
        return;
    }
    let lure_id = game_data.pet_realm.lure_incense_item_id.as_str();
    let rope_qty = capture_tool_bag_count(char_snap, CAPTURE_TOOL_ROPE_ID);
    let net_qty = capture_tool_bag_count(char_snap, CAPTURE_TOOL_JADE_NET_ID);
    let lure_qty = capture_tool_bag_count(char_snap, lure_id);
    let silver = char_snap.map_or(0, |c| c.silver);
    let upgrade_pills = char_snap.map_or(0, |c| c.pet_upgrade_pills);
    let (badge_txt, badge_col) = pet_realm_hourly_badge(pet_hud);
    let mut close = false;

    egui::Area::new(egui::Id::new("xm_pet_sanctuary_supply_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    ui.set_width(510.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(
                            egui::RichText::new("御灵驿站 · 御灵仙使秘境补给与明雷出货录")
                                .size(14.0).strong().color(GOLD_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                "关闭", egui::vec2(58.0, 24.0), TEXT_SECONDARY, 11.0, true,
                            ).clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 510.0);
                    ui.add_space(6.0);

                    egui::Frame::new()
                        .fill(BG_INSET.gamma_multiply(0.92))
                        .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.78)))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(490.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "银两 {silver} · 缚灵索 ×{rope_qty} · 玄玉捕灵网 ×{net_qty} · 引灵香 ×{lure_qty} · 化灵丹 ×{upgrade_pills}"
                                ))
                                .size(11.0).color(TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                                if skinned_button(
                                    ui, skin, catalog, "ui_btn_cta_gold_9slice",
                                    Some("ui_btn_cta_gold_hover_9slice"), None,
                                    &format!("点燃引灵香 ({lure_qty})"), egui::vec2(118.0, 26.0),
                                    GOLD_HI, 11.0, lure_qty > 0,
                                ).clicked() {
                                    outbound.push(ClientMsg::UsePetLureIncense);
                                }
                                if skinned_button(
                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                    "坊市购缚灵索", egui::vec2(106.0, 26.0), JADE_HI, 11.0, true,
                                ).clicked() {
                                    outbound.push(build_pet_supply_market_query(CAPTURE_TOOL_ROPE_ID));
                                    actions.push(PetCaptureUiAction::OpenPetMarketFilter {
                                        item_def_id: CAPTURE_TOOL_ROPE_ID,
                                    });
                                    close = true;
                                }
                                if skinned_button(
                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                    "坊市购捕灵网", egui::vec2(106.0, 26.0),
                                    hourly_spawn_grade_color(Grade::Yi), 11.0, true,
                                ).clicked() {
                                    outbound.push(build_pet_supply_market_query(CAPTURE_TOOL_JADE_NET_ID));
                                    actions.push(PetCaptureUiAction::OpenPetMarketFilter {
                                        item_def_id: CAPTURE_TOOL_JADE_NET_ID,
                                    });
                                    close = true;
                                }
                                if skinned_button(
                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                    "直开炼灵古炉", egui::vec2(106.0, 26.0), SAFE_HI, 11.0, true,
                                ).clicked() {
                                    actions.push(PetCaptureUiAction::OpenPetWorkbench {
                                        pet_id: None,
                                        open_fusion_tab: true,
                                    });
                                    close = true;
                                }
                            });
                        });

                    ui.add_space(7.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("整点丙+明雷实时态势与出货记录")
                                .size(12.0).strong().color(GOLD_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("刷新情报").clicked() {
                                outbound.push(ClientMsg::QueryPetRealmStatus {
                                    map_id: game_data.pet_realm.map_id.clone(),
                                });
                            }
                            ui.label(egui::RichText::new(&badge_txt).size(11.0).strong().color(badge_col));
                        });
                    });
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(BG_CARD.gamma_multiply(0.92))
                        .stroke(egui::Stroke::new(0.9, BORDER_SUBTLE))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(490.0);
                            if state.hourly_history.is_empty() {
                                ui.label(
                                    egui::RichText::new("暂未记录整点明雷出货，每小时整点将在万灵栖境刷新保底丙+神兽。")
                                        .size(11.0).color(TEXT_SECONDARY),
                                );
                            } else {
                                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                                    for h in &state.hourly_history {
                                        let g_col = hourly_spawn_grade_color(h.grade);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "[{}·评{}] {}",
                                                    grade_zh_tag(h.grade),
                                                    h.rating_score,
                                                    h.pet_name
                                                ))
                                                .size(11.5).strong().color(g_col),
                                            );
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(
                                                    egui::RichText::new(&h.status_label)
                                                        .size(10.5).color(JADE_HI),
                                                );
                                            });
                                        });
                                    }
                                });
                            }
                        });
                },
            );
        });

    if close {
        state.sanctuary_supply_open = false;
    }
}
