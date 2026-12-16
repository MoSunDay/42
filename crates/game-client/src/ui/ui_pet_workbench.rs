//! Unified Native + WASM Pure-Rust `egui 0.36` 20x Guofeng Summon Pet Window Facade.
//!
//! Delegates full 20x presentation (360° Daoist stage, 6-axis Bagua radar, 3-factor rating bar,
//! speed tuning gauge, 9-slot SDF skill badge matrix + rich tooltips, dual-radar fusion altar,
//! 32-species illustrated museum codex & medicine step-decay chart) to `crate::ui::pet_ui`.

use game_data::Grade;
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::pet_ui::show_pet_workbench_full;
use crate::ui::pet_workbench::PetWorkbenchState;
use crate::ui::ui_skin::UiSkinCache;
use crate::ui::ui_theme::apply_guofeng_theme;

/// Full 20x Guofeng Summon Pet Window with direct `AssetCatalog`, `UiSkinCache` & `ItemIconCache`
/// access (used by Native and Browser WASM `egui_bridge`).
#[allow(clippy::too_many_arguments)]
pub fn show_pet_workbench_window_with_catalog(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut PetWorkbenchState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut noop = |_: &str, _: Grade, _: u32| None;
    show_pet_workbench_full(
        ctx,
        open,
        state,
        catalog,
        Some(skin),
        icon_cache,
        &mut noop,
        outbound,
    );
}

/// Render the classic/fallback Summon Pet window inside any active Native or WASM `egui` frame
/// (retained for full backwards compatibility with existing callers & headless E2E tests).
pub fn show_pet_workbench_window<F>(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut PetWorkbenchState,
    mut icon_lookup: F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    show_pet_workbench_full(
        ctx,
        open,
        state,
        None,
        None,
        None,
        &mut icon_lookup,
        outbound,
    );
}

/// Headless/Native standalone single-frame helper (used by automated UI verification tests).
pub fn render_pet_workbench_egui_frame(
    ctx: &egui::Context,
    state: &mut PetWorkbenchState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut open = true;
    let mut output = ctx.run_ui(raw_input, |ui| {
        show_pet_workbench_window(ui.ctx(), &mut open, state, |_, _, _| None, outbound);
    });
    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
