//! Native & `wasm32-unknown-unknown` pure Rust client core for 《仙盟问道》.

pub mod catalog;

pub use catalog::{
    AssetCatalog, AssetCoverageReport, EmbeddedBlueprint, AUDIO_BLUEPRINTS, MAP_BLUEPRINTS,
    VISUAL_BLUEPRINTS,
};

pub fn client_capabilities() -> (&'static str, usize) {
    ("xianmeng-client-procedural-runtime", xianforge_core::audio::ALL_INSTRUMENTS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_links_xianforge_core_procedurally() {
        let (name, instruments) = client_capabilities();
        assert_eq!(name, "xianmeng-client-procedural-runtime");
        assert_eq!(instruments, 12);
        let ui = xianforge_core::generate_xianmeng_ui_components();
        assert_eq!(ui.len(), 20);
    }
}
