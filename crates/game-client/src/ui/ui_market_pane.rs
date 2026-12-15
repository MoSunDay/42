//! Cross-platform (`Native + wasm32`) `egui 0.36` Full-Category Market Pane Renderer
//! embedded inside the unified XianItem Bag / Warehouse / Market window (`ui_bag.rs`).

use game_data::{sub_categories_for, GameData, ItemCategory};
use shared_proto::{CharSnapshot, ClientMsg, MarketListingView};

use crate::catalog::AssetCatalog;
use crate::ui::bag_panel::{build_market_filter_query, BagPanelState};
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::{paint_item_icon, ItemIconCache};
use crate::ui::ui_equip_hover::{
    build_equip_hover_model, ensure_equip_hover_preview_tex, show_equip_hover_popup,
    resolve_equip_preview_asset_id,
};
use crate::ui::ui_bag::BagInteractionEvent;
use crate::ui::ui_item_tooltip::{build_item_tooltip_model, format_crafter_inscription, render_item_tooltip_body};
use crate::ui_theme::{guofeng_card_frame, render_tiangan_seal, BORDER_GOLD, JADE_HI, SAFE_HI};

/// Render the dynamic 2-level category filter bar and listing cards for all tradable item categories.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_market_pane(
    ui: &mut egui::Ui,
    state: &mut BagPanelState,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    listings: &[MarketListingView],
    outbound: &mut Vec<ClientMsg>,
    events: &mut Vec<BagInteractionEvent>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(state.market_category.is_none(), "全品类").clicked() {
            state.market_category = None;
            state.market_sub_category = None;
        }
        for spec in &data.items.categories.categories {
            if !spec.market_visible {
                continue;
            }
            if ui.selectable_label(state.market_category == Some(spec.id), &spec.zh_name).clicked() {
                state.market_category = Some(spec.id);
                state.market_sub_category = None;
            }
        }
    });
    if let Some(cat) = state.market_category {
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(state.market_sub_category.is_none(), "全部子类").clicked() {
                state.market_sub_category = None;
            }
            for sub in sub_categories_for(cat) {
                let lbl = data
                    .items
                    .sub_category_spec(sub)
                    .map(|s| s.zh_name.as_str())
                    .unwrap_or(sub.code());
                if ui.selectable_label(state.market_sub_category == Some(sub), lbl).clicked() {
                    state.market_sub_category = Some(sub);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.label("关键词:");
        ui.text_edit_singleline(&mut state.market_keyword);
        if ui.button("筛选查询").clicked() {
            outbound.push(build_market_filter_query(state));
        }
    });
    ui.separator();
    for l in listings {
        let item_def = data.items.resolve(&l.item_def_id);
        let market_eq = match &l.item {
            shared_proto::MarketItemPayload::Equipment(eq) => Some(eq),
            _ => None,
        };
        let is_equip_listing = market_eq.is_some()
            || item_def.is_some_and(|d| d.category == ItemCategory::Equipment);
        let mut m_eq_hovered = false;
        let card_resp = guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
            ui.horizontal(|ui| {
                let icon_resp = if is_equip_listing {
                    let eq_aid = resolve_equip_preview_asset_id(market_eq, item_def);
                    let burn = market_eq.map(|e| e.burn_active).unwrap_or(false);
                    paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, eq_aid, l.grade, burn, false, 36.0)
                } else {
                    paint_item_icon(ui, icon_cache.as_deref_mut(), catalog, item_def, l.grade, Some(false), 32.0)
                };
                if icon_resp.clicked() {
                    events.push(BagInteractionEvent::InspectItem {
                        item_def_id: l.item_def_id.clone(),
                        grade: l.grade,
                        bound: false,
                        item_uid: None,
                    });
                }
                render_tiangan_seal(ui, l.grade);
                let title = item_def.map(|d| d.name.as_str()).unwrap_or(l.item_def_id.as_str());
                let title_resp = ui.add(
                    egui::Label::new(egui::RichText::new(format!("[{}] {}", l.category, title)).color(JADE_HI))
                        .sense(egui::Sense::hover()),
                );
                if is_equip_listing {
                    m_eq_hovered = icon_resp.hovered() || title_resp.hovered();
                } else if let Some(def) = item_def {
                    let mut model = build_item_tooltip_model(def, Some(snap), data, Some(l.grade), Some(false), None);
                    if let shared_proto::MarketItemPayload::Equipment(eq) = &l.item {
                        model.crafter_inscription = format_crafter_inscription(eq.crafter_name.as_deref(), eq.crafter_badge.as_deref());
                    }
                    let mut dummy_id = false;
                    let mut dummy_intents = Vec::new();
                    let anchor = if title_resp.hovered() { title_resp.clone() } else { icon_resp.clone() };
                    anchor.on_hover_ui(|tip_ui| {
                        render_item_tooltip_body(tip_ui, &model, def, catalog, None, false, &mut dummy_id, &mut dummy_intents);
                    });
                }
                ui.colored_label(SAFE_HI, format!("{} 银两 · 卖家 {}", l.price_silver, l.seller_name));
                if ui.small_button("购买").clicked() {
                    outbound.push(ClientMsg::MarketBuyQty { listing_id: l.listing_id, qty: None });
                }
            });
        }).response;
        if is_equip_listing && (m_eq_hovered || ui.rect_contains_pointer(card_resp.rect)) {
            let hover_model = build_equip_hover_model(
                market_eq, item_def, Some(snap), data, Some(l.grade), Some(false), "交易行",
            );
            let enlarged_tex = ensure_equip_hover_preview_tex(
                ui.ctx(), icon_cache.as_deref_mut(), catalog, &hover_model.appearance_id,
                hover_model.grade, hover_model.burn_active, hover_model.bound,
            );
            show_equip_hover_popup(ui, ("mkt_equip_hover", l.listing_id), &hover_model, enlarged_tex);
        }
    }
}
