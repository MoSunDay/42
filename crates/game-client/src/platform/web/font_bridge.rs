//! Thin WASM bridge for installing display/calligraphy/numeric subset fonts
//! across the primary `egui` host and every background tab host.

use wasm_bindgen::prelude::*;

use super::WasmBrowserClient;
use crate::ui::egui_host::EguiHostState;

/// Per-host font installer backed by `EguiHostState` subset-font slots.
type FontInstaller = fn(&mut EguiHostState, Vec<u8>) -> Result<usize, String>;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Load Noto Serif CJK Bold display/title subset font across all tabs.
    pub fn load_egui_display_font(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.install_font_all_tabs(EguiHostState::install_display_font, bytes)
    }

    /// Load AR PL UKai CN calligraphy subset font across all tabs.
    pub fn load_egui_calligraphy_font(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.install_font_all_tabs(EguiHostState::install_calligraphy_font, bytes)
    }

    /// Load Noto Sans Mono Bold tabular numeric subset font across all tabs.
    pub fn load_egui_numeric_font(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.install_font_all_tabs(EguiHostState::install_numeric_font, bytes)
    }
}

impl WasmBrowserClient {
    /// Install `bytes` into the active host (propagating errors) and best-effort into all tab hosts.
    fn install_font_all_tabs(&mut self, install: FontInstaller, bytes: &[u8]) -> Result<u32, JsValue> {
        let n = install(&mut self.egui_host, bytes.to_vec())
            .map_err(|e| JsValue::from_str(&e))?
            as u32;
        for tab in self.tab_slots.iter_mut().flatten() {
            let _ = install(&mut tab.egui_host, bytes.to_vec());
        }
        Ok(n)
    }
}
