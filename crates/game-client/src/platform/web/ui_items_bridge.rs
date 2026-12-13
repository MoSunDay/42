//! Browser WASM `wasm_bindgen` bridge for unified pure-Rust `egui` XianItem panels
//! (Bag, Warehouse, Full-Category Market, Unified Item Tooltip Modal & Chat Item Links).

use wasm_bindgen::prelude::*;

use super::WasmBrowserClient;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Open or close the pure-Rust WASM `egui` Unified Bag / Warehouse / Full-Category Market window.
    pub fn set_rust_bag_open(&mut self, open: bool) {
        self.item_ui.bag_open = open;
    }

    pub fn rust_bag_open(&self) -> bool {
        self.item_ui.bag_open
    }

    /// Open the pure-Rust WASM `egui` window directly on `"bag"`, `"warehouse"`, or `"market"`.
    pub fn open_rust_bag_tab(&mut self, tab: &str) {
        self.item_ui.open_tab(tab);
    }

    /// Open the unified pure-Rust Item Tooltip read-only detail modal from a canonical `ItemDefId`
    /// or `[[item|eq|pet|art:Grade:id:name]]` chat link token.
    pub fn open_rust_item_inspect(&mut self, id_or_chat_link: &str) -> bool {
        self.item_ui
            .open_inspect_from_token_or_id(id_or_chat_link, &self.game_data)
    }

    /// Close the floating pure-Rust Item Detail Modal if currently visible.
    pub fn close_rust_item_inspect(&mut self) {
        self.item_ui.pinned_item = None;
    }

    /// Drain pending pure-Rust UI intents (`teleport_to_map`, `open_activity`, `share_to_chat`) as JSON.
    pub fn drain_rust_item_intents_json(&mut self) -> String {
        let intents = self.item_ui.drain_intents();
        serde_json::to_string(&intents).unwrap_or_else(|_| "[]".into())
    }

    /// Telemetry snapshot of the pure-Rust cross-platform XianItem UI panels.
    pub fn rust_item_ui_status_json(&self) -> String {
        serde_json::json!({
            "bag_open": self.item_ui.bag_open,
            "has_pinned_inspect": self.item_ui.pinned_item.is_some(),
            "icon_cache_len": self.item_ui.icon_cache.len(),
            "market_listings_cached": self.item_ui.market_listings.len(),
            "last_feedback": self.item_ui.last_feedback,
        })
        .to_string()
    }
}
