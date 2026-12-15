//! Cross-platform (`Native + wasm32`) `egui 0.36` Dark-Ink & Gold-Jade UI Renderer
//! for Unified Bag (`乾坤百宝袋`), Warehouse (`仙府仓库`) & Full-Category Market.

use game_data::{sub_categories_for, GameData, Grade, ItemCategory, UsableContext};
use shared_proto::{CharSnapshot, ClientMsg, InventoryAction, ItemContainer, MarketListingView};

use crate::catalog::AssetCatalog;
use crate::ui::bag_panel::{
    build_batch_salvage_wu_ding, build_move_row_msg, collect_container_rows, BagPanelState,
    NativeBagTab,
};
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::{paint_item_icon, ItemIconCache};
use crate::ui::ui_equip_hover::{
    build_equip_hover_model, ensure_equip_hover_preview_tex, show_equip_hover_popup,
    resolve_equip_preview_asset_id,
};
use crate::ui::ui_bag_equipped::render_bag_equipped_sidebar;
use crate::ui::ui_guofeng_art::{paint_empty_state_medallion, paint_modal_scroll_header};
use crate::ui::ui_item_tooltip::{build_item_tooltip_model, render_item_tooltip_body};
use crate::ui::ui_market_pane::render_market_pane;
use crate::ui::ui_skin::{
    paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui_theme::{
    apply_guofeng_theme, grade_color, guofeng_card_frame, render_tiangan_seal, GOLD_HI, SAFE_HI,
    TEXT_PRIMARY,
};

/// Cross-platform interactive UI events emitted by the Bag/Warehouse/Market window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BagInteractionEvent {
    InspectItem { item_def_id: String, grade: Grade, bound: bool, item_uid: Option<u64> },
    ShareToChat { kind: String, grade: Grade, item_def_id: String, name: String },
}

/// Render the unified Bag / Warehouse / Full-Category Market window with inspect & chat-share events.
#[allow(clippy::too_many_arguments)]
pub fn show_bag_window_with_events(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut BagPanelState,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    listings: &[MarketListingView],
    feedback_banner: Option<&str>,
    outbound: &mut Vec<ClientMsg>,
    events: &mut Vec<BagInteractionEvent>,
) {
    let mut local_skin = UiSkinCache::new();
    show_bag_window_with_events_and_skin(
        ctx, open, state, snap, data, catalog, &mut local_skin, icon_cache, listings,
        feedback_banner, outbound, events,
    );
}

/// Declarative-skinned unified Bag / Warehouse / Full-Category Market window sharing `UiSkinCache`.
#[allow(clippy::too_many_arguments)]
pub fn show_bag_window_with_events_and_skin(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut BagPanelState,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    listings: &[MarketListingView],
    feedback_banner: Option<&str>,
    outbound: &mut Vec<ClientMsg>,
    events: &mut Vec<BagInteractionEvent>,
) {
    if !*open {
        return;
    }
    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("xm_bag_scrim")))
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 105));

    let mut close_clicked = false;
    egui::Area::new(egui::Id::new("xm_rust_bag_warehouse_market"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_skin_lacquer_gilt", egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    let bag_w = (screen.width() - 36.0).clamp(860.0, 1040.0);
                    ui.set_width(bag_w);
                    if paint_modal_scroll_header(
                        ui, skin, catalog, "ui_icon_bag",
                        "乾坤百宝袋 · 仙府仓库与仙盟交易行",
                        "左观实时 3D 纸娃娃换装，右理典籍珍宝（Shift+点击图标可分享至世界频道）",
                        bag_w,
                    ) {
                        close_clicked = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (tab, lbl, w) in [
                            (NativeBagTab::Bag, "乾坤百宝袋", 104.0),
                            (NativeBagTab::Warehouse, "仙府仓库", 92.0),
                            (NativeBagTab::MarketAllCategories, "全品类交易行", 114.0),
                        ] {
                            let sel = state.active_tab == tab;
                            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                            if skinned_button(ui, skin, catalog, bg, None, None, lbl, egui::vec2(w, 28.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true).clicked() {
                                state.active_tab = tab;
                            }
                        }
                        ui.separator();
                        ui.colored_label(
                            GOLD_HI,
                            format!(
                                "银两 {} | 灵尘 {} | 定灵玉 {}",
                                snap.silver,
                                snap.inventory.stack_count("mat_salvage_dust", None),
                                snap.spirit_anchor_jades
                            ),
                        );
                    });
                    if let Some(msg) = feedback_banner {
                        ui.colored_label(SAFE_HI, format!("[提示] {msg}"));
                    }
                    ui.add_space(3.0);
                    paint_skinned_divider(ui, skin, catalog, (bag_w - 24.0).max(760.0));
                    ui.add_space(4.0);

                    match state.active_tab {
                        NativeBagTab::Bag | NativeBagTab::Warehouse => {
                            ui.horizontal_top(|ui| {
                                render_bag_equipped_sidebar(ui, snap, data, catalog, icon_cache.as_deref_mut(), outbound, events);
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.set_width((bag_w - 384.0).max(460.0));
                                    render_container_pane(ui, state, snap, data, catalog, icon_cache.as_deref_mut(), outbound, events);
                                });
                            });
                        }
                        NativeBagTab::MarketAllCategories => {
                            render_market_pane(ui, state, snap, data, catalog, icon_cache, listings, outbound, events);
                        }
                    }
                },
            );
        });
    if close_clicked {
        *open = false;
    }
}

/// Render the unified Bag / Warehouse / Full-Category Market window inside an active PC or WASM `egui` frame.
#[allow(clippy::too_many_arguments)]
pub fn show_bag_window(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut BagPanelState,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    listings: &[MarketListingView],
    outbound: &mut Vec<ClientMsg>,
) {
    let mut ignored = Vec::new();
    show_bag_window_with_events(ctx, open, state, snap, data, catalog, icon_cache, listings, None, outbound, &mut ignored);
}

/// Render one standalone headless `egui 0.36` frame for unified Bag, Warehouse & Market.
pub fn render_bag_egui_frame(
    ctx: &egui::Context,
    state: &mut BagPanelState,
    snap: &CharSnapshot,
    data: &GameData,
    listings: &[MarketListingView],
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };

    let mut open = true;
    let mut output = ctx.run_ui(raw_input, |ui| {
        show_bag_window(ui.ctx(), &mut open, state, snap, data, None, None, listings, outbound);
    });

    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}

#[allow(clippy::too_many_arguments)]
fn render_container_pane(
    ui: &mut egui::Ui,
    state: &mut BagPanelState,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
    events: &mut Vec<BagInteractionEvent>,
) {
    let container = if state.active_tab == NativeBagTab::Bag { ItemContainer::Bag } else { ItemContainer::Warehouse };
    let opposite = if container == ItemContainer::Bag { ItemContainer::Warehouse } else { ItemContainer::Bag };

    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(state.category.is_none(), "全部").clicked() {
            state.category = None;
            state.sub_category = None;
        }
        for spec in &data.items.categories.categories {
            if ui.selectable_label(state.category == Some(spec.id), &spec.zh_name).clicked() {
                state.category = Some(spec.id);
                state.sub_category = None;
            }
        }
    });

    if let Some(cat) = state.category {
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(state.sub_category.is_none(), "全部子类").clicked() {
                state.sub_category = None;
            }
            for sub in sub_categories_for(cat) {
                let lbl = data
                    .items
                    .sub_category_spec(sub)
                    .map(|s| s.zh_name.as_str())
                    .unwrap_or(sub.code());
                if ui.selectable_label(state.sub_category == Some(sub), lbl).clicked() {
                    state.sub_category = Some(sub);
                }
            }
        });
    }

    ui.horizontal(|ui| {
        ui.label("检索:");
        ui.text_edit_singleline(&mut state.keyword);
        ui.checkbox(&mut state.tradable_only, "仅丙+可交易");
        if ui.button("一键整理").clicked() {
            outbound.push(ClientMsg::Inventory(InventoryAction::SortContainer { container }));
        }
        if container == ItemContainer::Bag && ui.button("批量分解戊/丁").clicked() {
            if let Some(msg) = build_batch_salvage_wu_ding(snap, data) {
                outbound.push(msg);
            }
        }
    });
    ui.separator();

    let rows = collect_container_rows(snap, data, state, container);
    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
        if rows.is_empty() {
            paint_empty_state_medallion(
                ui,
                460.0,
                168.0,
                "囊",
                "此卷珍宝暂空",
                "切换上方分类或检索条件，亦可前往养成工坊打造神兵、灵境探索寻宝。",
                None,
            );
        }
        for row in &rows {
            let item_def = data.items.resolve(&row.item_def_id);
            let equip_snap = if row.category == ItemCategory::Equipment {
                row.item_uid.and_then(|uid| snap.equipment.iter().find(|e| e.item_id == uid))
            } else {
                None
            };
            let is_equip_row = row.category == ItemCategory::Equipment || equip_snap.is_some();
            let mut eq_hovered = false;
            let card_resp = guofeng_card_frame(grade_color(row.grade)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let icon_resp = if is_equip_row {
                        let eq_aid = resolve_equip_preview_asset_id(equip_snap, item_def);
                        let burn = equip_snap.map(|e| e.burn_active).unwrap_or(false);
                        paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, eq_aid, row.grade, burn, row.bound, 40.0)
                    } else {
                        paint_item_icon(ui, icon_cache.as_deref_mut(), catalog, item_def, row.grade, Some(row.bound), 38.0)
                    };
                    if icon_resp.clicked() {
                        if ui.input(|i| i.modifiers.shift) {
                            let kind = match row.category {
                                ItemCategory::Equipment => "eq",
                                ItemCategory::Artifact => "art",
                                _ => "item",
                            };
                            events.push(BagInteractionEvent::ShareToChat {
                                kind: kind.into(),
                                grade: row.grade,
                                item_def_id: row.item_def_id.clone(),
                                name: row.name.clone(),
                            });
                        } else {
                            events.push(BagInteractionEvent::InspectItem {
                                item_def_id: row.item_def_id.clone(),
                                grade: row.grade,
                                bound: row.bound,
                                item_uid: row.item_uid,
                            });
                        }
                    }
                    render_tiangan_seal(ui, row.grade);
                    let name_resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("{} ×{}", row.name, row.count))
                                .color(grade_color(row.grade)),
                        )
                        .sense(egui::Sense::hover()),
                    );
                    if is_equip_row {
                        eq_hovered = icon_resp.hovered() || name_resp.hovered();
                    } else if let Some(def) = item_def {
                        let model = build_item_tooltip_model(def, Some(snap), data, Some(row.grade), Some(row.bound), row.item_uid);
                        let mut dummy_id = false;
                        let mut dummy_intents = Vec::new();
                        let anchor = if name_resp.hovered() { name_resp.clone() } else { icon_resp.clone() };
                        anchor.on_hover_ui(|tip_ui| {
                            render_item_tooltip_body(tip_ui, &model, def, catalog, None, false, &mut dummy_id, &mut dummy_intents);
                        });
                    }
                    ui.label(if row.tradable { "[可交易]" } else { "[绑定]" });
                    if container == ItemContainer::Bag {
                        if let Some(uid) = row.item_uid {
                            if row.category == ItemCategory::Equipment {
                                let lbl = if row.identified { "穿戴" } else { "鉴定" };
                                if ui.small_button(lbl).clicked() {
                                    outbound.push(if row.identified {
                                        ClientMsg::EquipItem { item_id: uid }
                                    } else {
                                        ClientMsg::IdentifyEquipment { item_id: uid }
                                    });
                                }
                            }
                        } else if row.usable_context == UsableContext::OpenContainer {
                            if ui.small_button("开启").clicked() {
                                outbound.push(ClientMsg::Inventory(InventoryAction::OpenContainerItem {
                                    item_def_id: row.item_def_id.clone(),
                                    qty: 1,
                                    choice_item_def_id: None,
                                }));
                            }
                        } else if matches!(row.usable_context, UsableContext::WorldOnly | UsableContext::Both)
                            && ui.small_button("使用").clicked()
                        {
                            outbound.push(ClientMsg::Inventory(InventoryAction::UseItem {
                                item_def_id: row.item_def_id.clone(),
                                qty: 1,
                                target_uid: None,
                            }));
                        }
                        if row.tradable && row.item_uid.is_none() && ui.small_button("单价上架").clicked() {
                            outbound.push(ClientMsg::MarketListStack {
                                item_def_id: row.item_def_id.clone(),
                                count: row.count,
                                unit_price_silver: state.sell_unit_price_draft.max(100),
                            });
                        }
                    }
                    let move_lbl = if opposite == ItemContainer::Warehouse { "存仓库" } else { "取回背包" };
                    if ui.small_button(move_lbl).clicked() {
                        outbound.push(build_move_row_msg(row, opposite));
                    }
                });
            }).response;
            if is_equip_row && (eq_hovered || ui.rect_contains_pointer(card_resp.rect)) {
                let status_hint = if container == ItemContainer::Warehouse { "仙府仓库" } else { "背包中" };
                let hover_model = build_equip_hover_model(
                    equip_snap, item_def, Some(snap), data, Some(row.grade), Some(row.bound), status_hint,
                );
                let enlarged_tex = ensure_equip_hover_preview_tex(
                    ui.ctx(), icon_cache.as_deref_mut(), catalog, &hover_model.appearance_id,
                    hover_model.grade, hover_model.burn_active, hover_model.bound,
                );
                show_equip_hover_popup(
                    ui,
                    ("bag_equip_row_hover", row.item_uid.unwrap_or(0), &row.item_def_id),
                    &hover_model,
                    enlarged_tex,
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::bag_panel::build_market_filter_query;
    use game_data::ClassId;
    use shared_proto::{CombatStats, HeroAppearance, InventoryView, ItemStackEntry};

    fn sample_snapshot() -> CharSnapshot {
        CharSnapshot {
            char_id: 1, name: "测试道君".into(), class_id: ClassId::Tianjian, sect_chosen: true,
            hero_asset_id: "hero_jianxiake".into(), appearance: HeroAppearance::default(),
            unlocked_skills: Vec::new(), skill_points_total: 6, talents: Vec::new(),
            stats: CombatStats::default(), map_id: "M01".into(), pos_x: 10, pos_y: 10,
            silver: 88_000, guild_id: None, guild_name: None, equipment: Vec::new(),
            artifacts: Vec::new(), pets: Vec::new(), gems: Vec::new(), medicines: Vec::new(),
            spirit_anchor_jades: 2, burn_renewal_elixirs: 1, crafting_materials: Vec::new(),
            pet_upgrade_pills: 0, pet_skill_books: Vec::new(), daily_quotas: Vec::new(),
            forge_sacrifice: Default::default(),
            inventory: InventoryView {
                bag_capacity: 120, warehouse_capacity: 200, equip_uids: Vec::new(), artifact_uids: Vec::new(),
                stacks: vec![
                    ItemStackEntry { item_def_id: "gem_chiyang_lv07".into(), count: 3, bound: false, container: ItemContainer::Bag },
                    ItemStackEntry { item_def_id: "box_gem_pouch_lv1_3".into(), count: 2, bound: true, container: ItemContainer::Bag },
                    ItemStackEntry { item_def_id: "mat_jianzhong_star_steel".into(), count: 10, bound: false, container: ItemContainer::Warehouse },
                ],
            },
        }
    }

    #[test]
    fn native_egui_bag_warehouse_and_market_render_and_filter_all_10_categories() {
        let data = GameData::load_embedded().unwrap();
        let snap = sample_snapshot();
        let mut st = BagPanelState::default();

        assert_eq!(collect_container_rows(&snap, &data, &st, ItemContainer::Bag).len(), 2);
        assert_eq!(collect_container_rows(&snap, &data, &st, ItemContainer::Warehouse).len(), 1);
        st.category = Some(ItemCategory::Gem);
        let gems = collect_container_rows(&snap, &data, &st, ItemContainer::Bag);
        assert_eq!(gems.len(), 1);
        assert!(gems[0].tradable);
        assert!(matches!(
            build_move_row_msg(&gems[0], ItemContainer::Warehouse),
            ClientMsg::Inventory(InventoryAction::MoveContainer { to: ItemContainer::Warehouse, .. })
        ));
        st.market_category = Some(ItemCategory::Material);
        assert!(matches!(
            build_market_filter_query(&st),
            ClientMsg::MarketQueryFiltered { category: Some(ItemCategory::Material), .. }
        ));

        let ctx = egui::Context::default();
        let mut outbound = Vec::new();
        for tab in [NativeBagTab::Bag, NativeBagTab::Warehouse, NativeBagTab::MarketAllCategories] {
            st.active_tab = tab;
            let shapes = render_bag_egui_frame(&ctx, &mut st, &snap, &data, &[], &mut outbound);
            assert!(shapes > 0, "expected rendered shapes for tab {tab:?}");
        }
    }
}
