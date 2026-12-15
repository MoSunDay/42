//! Pure-Rust WASM/Native `egui 0.36` Three-Realms Panoramic Xianxia Scroll Map Modal (`三界山河仙录`).
//!
//! Features:
//! - Four-Realm Jade Tab Bar: `九州凡尘 (10域)` / `仙界·九重天 (H01–H09)` / `冥界·十八层地狱 (N01–N18)` / `秘境仙门 (25境)`
//! - 20x-detail procedural hand-painted Qinglv Shanshui / Cloud Sea / Abyssal Cavern scroll canvases
//!   with 22 miniature Guofeng landmarks, curved flowing spirit veins, Bagua compass, cinnabar seal,
//!   smooth zoom/pan, and cross-realm ascension/descent portal transitions
//! - Right-hand Jade-Slip Detail Scroll (`灵境玉简`) with lore, guardian, drops, neighbor jumps & scene pathfinding
//! - Zero-clipping adaptive geometry verified across 1280×720, 1440×900, and 1920×1080

use game_data::RealmPlane;
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_guofeng_art::paint_modal_scroll_header;
use crate::ui::ui_pet_realm_hud::render_pet_realm_map_card;
use crate::ui::ui_skin::{show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{BG_INSET, BORDER_GOLD, GOLD_HI, JADE_HI, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::ui::ui_world_hud::{WorldHudAction, WorldHudContext, WorldHudUiState};
use crate::ui::world_map::canvas_realms::paint_realm_map_canvas;
use crate::ui::world_map::detail_scroll::render_detail_scroll_column;
use crate::ui::world_map::secret_realms_view::render_secret_realms_directory;
use crate::ui::world_map::{MapModalTab, WorldMapViewState};

const VIEW_STATE_KEY: &str = "xm_three_realms_map_view_v1";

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
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(5, 9, 20, 134));

    let mut view = ctx
        .data(|d| d.get_temp::<WorldMapViewState>(egui::Id::new(VIEW_STATE_KEY)))
        .unwrap_or_default();

    // Auto-sync plane & selection whenever active map changes
    if view.last_synced_active_map != wctx.active_map_id {
        view.last_synced_active_map = wctx.active_map_id.to_string();
        view.selected_map_id = wctx.active_map_id.to_string();
        view.zoom = 1.0;
        view.pan_norm = [0.0, 0.0];
        if let Some(plane) = wctx.game_data.realm_atlas.plane_of(wctx.active_map_id) {
            view.active_tab = MapModalTab::from_plane(plane);
        } else if wctx.game_data.expansion_map(wctx.active_map_id).is_some() {
            view.active_tab = MapModalTab::SecretRealms;
        } else {
            view.active_tab = MapModalTab::Kyushu;
            view.selected_map_id = "M01".to_string();
        }
    }

    let modal_w = (screen.width() - 44.0).clamp(720.0, 1020.0);
    let right_w = (modal_w * 0.30).clamp(268.0, 314.0);
    let left_w = (modal_w - right_w - 14.0).max(410.0);
    let show_pet_card = view.active_tab == MapModalTab::Kyushu;
    let canvas_h = (screen.height() - if show_pet_card { 256.0 } else { 196.0 }).clamp(336.0, 520.0);

    egui::Area::new(egui::Id::new("xm_rust_world_map_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_skin_lacquer_gilt",
                egui::Margin::symmetric(15, 12),
                |ui, skin| {
                    ui.set_width(modal_w);
                    let header_title = match view.active_tab {
                        MapModalTab::Kyushu => "三界山河仙录 · 九州山河舆图 (M)",
                        MapModalTab::NineHeavens => "三界山河仙录 · 仙界九重天舆图 (M)",
                        MapModalTab::EighteenHells => "三界山河仙录 · 冥界十八层地狱舆图 (M)",
                        MapModalTab::SecretRealms => "三界山河仙录 · 秘境仙门总录 (M)",
                    };
                    if paint_modal_scroll_header(
                        ui,
                        skin,
                        catalog,
                        "ui_icon_map",
                        header_title,
                        "滚轮缩放 · 拖拽漫游 · 单击阅览灵境玉简 · 双击或点右侧玉简即刻御剑直达",
                        modal_w,
                    ) {
                        state.world_map_open = false;
                    }

                    // Top Navigation Bar: 4-Realm Jade Tabs + Right Layer Filter Chips
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for tab in MapModalTab::ALL {
                            let active = view.active_tab == tab;
                            let btn_skin = if active { "ui_btn_cta_gold_9slice" } else { "ui_btn_jade_9slice" };
                            let txt_col = if active { egui::Color32::from_rgb(24, 16, 6) } else { TEXT_PRIMARY };
                            let tab_w = match tab {
                                MapModalTab::EighteenHells => 104.0,
                                MapModalTab::SecretRealms => 86.0,
                                _ => 82.0,
                            };
                            if skinned_button(
                                ui, skin, catalog, btn_skin, if active { Some("ui_btn_cta_gold_hover_9slice") } else { None }, None,
                                tab.short_label(), egui::vec2(tab_w, 25.0), txt_col, 11.2, true,
                            )
                            .clicked()
                            {
                                switch_tab(&mut view, tab, wctx.active_map_id);
                            }
                        }

                        if view.active_tab.to_plane().is_some() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                render_layer_toggle(ui, "星阶", &mut view.show_tiers);
                                render_layer_toggle(ui, "云雾", &mut view.show_atmosphere);
                                render_layer_toggle(ui, "灵脉", &mut view.show_veins);
                            });
                        }
                    });
                    ui.add_space(7.0);

                    ui.horizontal_top(|ui| {
                        // Left: 20x-detail Three-Realms Scroll Canvas (or 25-Map Secret Realms Directory)
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            if let Some(plane) = view.active_tab.to_plane() {
                                let ev = paint_realm_map_canvas(
                                    ui,
                                    egui::vec2(left_w, canvas_h),
                                    plane,
                                    &wctx.game_data.realm_atlas,
                                    wctx.active_map_id,
                                    &mut view,
                                );
                                if let Some(sel) = ev.selected_map_id {
                                    view.selected_map_id = sel;
                                }
                                if let Some(tp_id) = ev.teleport_map_id {
                                    if tp_id != wctx.active_map_id {
                                        outbound.push(ClientMsg::EnterMap { map_id: tp_id });
                                        state.world_map_open = false;
                                    }
                                }
                                if let Some((target_plane, target_id)) = ev.switch_plane {
                                    view.active_tab = MapModalTab::from_plane(target_plane);
                                    view.selected_map_id = target_id;
                                    view.zoom = 1.0;
                                    view.pan_norm = [0.0, 0.0];
                                }
                                if show_pet_card {
                                    ui.add_space(6.0);
                                    if render_pet_realm_map_card(ui, &mut state.pet_realm, wctx, catalog, skin, outbound) {
                                        state.world_map_open = false;
                                    }
                                }
                            } else if let Some((clicked_id, double_clicked)) = render_secret_realms_directory(
                                ui,
                                egui::vec2(left_w, canvas_h),
                                wctx.game_data,
                                wctx.active_map_id,
                                &view.selected_map_id,
                            ) {
                                view.selected_map_id = clicked_id.clone();
                                if double_clicked && clicked_id != wctx.active_map_id {
                                    outbound.push(ClientMsg::EnterMap { map_id: clicked_id });
                                    state.world_map_open = false;
                                }
                            }
                        });

                        ui.add_space(12.0);

                        // Right: Jade-Slip Realm Detail Scroll + Scene Quick-Pathfinding
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            if render_detail_scroll_column(
                                ui,
                                right_w,
                                canvas_h,
                                state,
                                &mut view,
                                wctx,
                                catalog,
                                skin,
                                outbound,
                                actions,
                            ) {
                                state.world_map_open = false;
                            }
                        });
                    });
                },
            );
        });

    ctx.data_mut(|d| d.insert_temp(egui::Id::new(VIEW_STATE_KEY), view));
}

fn switch_tab(view: &mut WorldMapViewState, tab: MapModalTab, active_map_id: &str) {
    if view.active_tab == tab {
        return;
    }
    view.active_tab = tab;
    view.zoom = 1.0;
    view.pan_norm = [0.0, 0.0];
    view.selected_map_id = match tab {
        MapModalTab::Kyushu => {
            if active_map_id.starts_with('M') { active_map_id.to_string() } else { "M01".to_string() }
        }
        MapModalTab::NineHeavens => {
            if active_map_id.starts_with('H') { active_map_id.to_string() } else { "H01".to_string() }
        }
        MapModalTab::EighteenHells => {
            if active_map_id.starts_with('N') { active_map_id.to_string() } else { "N01".to_string() }
        }
        MapModalTab::SecretRealms => "L01".to_string(),
    };
}

fn render_layer_toggle(ui: &mut egui::Ui, label: &str, flag: &mut bool) {
    let col = if *flag { GOLD_HI } else { TEXT_SECONDARY };
    let border = if *flag { BORDER_GOLD.linear_multiply(0.85) } else { JADE_HI.linear_multiply(0.25) };
    let fill = if *flag { egui::Color32::from_rgba_unmultiplied(44, 38, 22, 188) } else { BG_INSET };
    let btn = egui::Button::new(egui::RichText::new(label).size(10.2).color(col))
        .fill(fill)
        .stroke(egui::Stroke::new(0.85, border))
        .min_size(egui::vec2(42.0, 22.0));
    if ui.add(btn).clicked() {
        *flag = !*flag;
    }
}

/// Helper for tests & external triggers to programmatically switch the open modal plane tab.
pub fn set_world_map_modal_plane(ctx: &egui::Context, plane: RealmPlane, selected_id: Option<&str>) {
    let mut view = ctx
        .data(|d| d.get_temp::<WorldMapViewState>(egui::Id::new(VIEW_STATE_KEY)))
        .unwrap_or_default();
    view.active_tab = MapModalTab::from_plane(plane);
    if let Some(id) = selected_id {
        view.selected_map_id = id.to_string();
    }
    view.last_synced_active_map = selected_id.unwrap_or("M01").to_string();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(VIEW_STATE_KEY), view));
}
