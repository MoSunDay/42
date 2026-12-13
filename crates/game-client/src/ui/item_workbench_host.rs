//! Unified Cross-Platform (`Native + wasm32`) XianItem Pure-Rust UI Controller.
//!
//! Coordinates `BagPanelState`, `ItemIconCache`, `ui_bag`, `ui_item_tooltip`, and `ui_chat_links`
//! inside one single Rust `egui 0.36` host state shared by PC Native and Browser WASM clients.

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg, MarketListingView, ServerMsg};

use crate::catalog::AssetCatalog;
use crate::ui::bag_panel::{BagPanelState, NativeBagTab};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_bag::{show_bag_window_with_events_and_skin, BagInteractionEvent};
use crate::ui::ui_chat_links::{
    format_chat_item_link, parse_chat_item_links, resolve_link_to_inspect, ChatMessageSegment,
};
use crate::ui::ui_item_tooltip::{
    show_pinned_item_modal, ItemTooltipIntent, PinnedItemInspect,
};
use crate::ui::ui_skin::UiSkinCache;

/// Live pure-Rust cross-platform controller for all XianItem UI panels (Bag, Warehouse, Market,
/// Unified Item Tooltip Modal, and Chat Item Links).
#[derive(Default)]
pub struct XianItemUiState {
    pub bag_open: bool,
    pub bag_state: BagPanelState,
    pub icon_cache: ItemIconCache,
    pub market_listings: Vec<MarketListingView>,
    pub pinned_item: Option<PinnedItemInspect>,
    pub last_feedback: Option<String>,
    pending_outbound: Vec<ClientMsg>,
    pending_intents: Vec<ItemTooltipIntent>,
}

impl XianItemUiState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open the unified XianItem window directly onto `"bag"`, `"warehouse"`, or `"market"`.
    pub fn open_tab(&mut self, tab: &str) {
        self.bag_state.active_tab = match tab.trim().to_ascii_lowercase().as_str() {
            "warehouse" | "wh" => NativeBagTab::Warehouse,
            "market" | "stall" => NativeBagTab::MarketAllCategories,
            _ => NativeBagTab::Bag,
        };
        self.bag_open = true;
    }

    /// Open the unified read-only Item Tooltip modal from a canonical `ItemDefId` or `[[item:...]]` link token.
    pub fn open_inspect_from_token_or_id(&mut self, raw: &str, data: &GameData) -> bool {
        for seg in parse_chat_item_links(raw) {
            if let ChatMessageSegment::Link(link) = seg {
                if let Some(insp) = resolve_link_to_inspect(&link, data) {
                    self.pinned_item = Some(insp);
                    return true;
                }
            }
        }
        if let Some(def) = data.items.resolve(raw.trim()) {
            self.pinned_item = Some(PinnedItemInspect::from_def_id(def.id.as_str()));
            return true;
        }
        false
    }

    /// Synchronize incoming server state (`MarketListings`, `InventoryFeedback`) into the Rust UI.
    pub fn apply_server_msg(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::MarketListings { listings } => {
                self.market_listings = listings.clone();
            }
            ServerMsg::InventoryFeedback { summary, .. } => {
                self.last_feedback = Some(summary.clone());
            }
            _ => {}
        }
    }

    /// Render all active XianItem Rust `egui` windows/modals for the current frame.
    pub fn paint_all(
        &mut self,
        ctx: &egui::Context,
        snap: Option<&CharSnapshot>,
        data: &GameData,
        catalog: Option<&AssetCatalog>,
    ) {
        let mut local_skin = UiSkinCache::new();
        self.paint_all_skinned(ctx, snap, data, catalog, &mut local_skin);
    }

    /// Render all active XianItem Rust `egui` windows/modals sharing the declarative `UiSkinCache`.
    pub fn paint_all_skinned(
        &mut self,
        ctx: &egui::Context,
        snap: Option<&CharSnapshot>,
        data: &GameData,
        catalog: Option<&AssetCatalog>,
        skin: &mut UiSkinCache,
    ) {
        let mut events = Vec::new();
        if let Some(ch) = snap {
            show_bag_window_with_events_and_skin(
                ctx,
                &mut self.bag_open,
                &mut self.bag_state,
                ch,
                data,
                catalog,
                skin,
                Some(&mut self.icon_cache),
                &self.market_listings,
                self.last_feedback.as_deref(),
                &mut self.pending_outbound,
                &mut events,
            );
        }

        for ev in events {
            match ev {
                BagInteractionEvent::InspectItem {
                    item_def_id,
                    grade,
                    bound,
                    item_uid,
                } => {
                    self.pinned_item = Some(PinnedItemInspect {
                        item_def_id,
                        grade_override: Some(grade),
                        bound_override: Some(bound),
                        item_uid,
                        show_canonical_id: false,
                    });
                }
                BagInteractionEvent::ShareToChat {
                    kind,
                    grade,
                    item_def_id,
                    name,
                } => {
                    let link_token = format_chat_item_link(&kind, grade, &item_def_id, &name);
                    self.pending_intents
                        .push(ItemTooltipIntent::ShareToChat { link_token });
                }
            }
        }

        let mut modal_intents = Vec::new();
        show_pinned_item_modal(
            ctx,
            &mut self.pinned_item,
            snap,
            data,
            catalog,
            Some(&mut self.icon_cache),
            &mut modal_intents,
        );
        for intent in modal_intents {
            if let ItemTooltipIntent::TeleportToMap { ref map_id, .. } = intent {
                self.pending_outbound.push(ClientMsg::EnterMap {
                    map_id: map_id.clone(),
                });
            }
            self.pending_intents.push(intent);
        }
    }

    pub fn drain_outbound(&mut self) -> Vec<ClientMsg> {
        std::mem::take(&mut self.pending_outbound)
    }

    pub fn drain_intents(&mut self) -> Vec<ItemTooltipIntent> {
        std::mem::take(&mut self.pending_intents)
    }

    pub fn has_visible_window(&self) -> bool {
        self.bag_open || self.pinned_item.is_some()
    }
}
