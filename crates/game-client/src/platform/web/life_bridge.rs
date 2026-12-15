//! Thin WASM platform bridge routing XianLife pure-Rust `egui` overlays (HUD, profession modal,
//! four-track workbench, leaderboard & commissions) without inflating `egui_bridge.rs`.

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg};

use crate::ui::life_state::{tick_life_toasts, LifeClientState};
use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::life_workbench::{show_life_workbench_window_with_icons, LifeWorkbenchSelection};
use crate::ui::ui_life_hud::show_vigor_floating_toasts;
use crate::ui::ui_life_profession_modal::show_life_profession_modal;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_wasm_life_overlays(
    ctx: &egui::Context,
    life_ui: &mut LifeClientState,
    life_wb_sel: &mut LifeWorkbenchSelection,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    show_world_hud: bool,
    show_battle_hud: bool,
    dt_secs: f32,
    now_ms: i64,
    outbound: &mut Vec<ClientMsg>,
) {
    tick_life_toasts(life_ui, dt_secs);
    if show_world_hud || show_battle_hud {
        show_vigor_floating_toasts(ctx, life_ui, show_battle_hud);
    }
    if !show_battle_hud {
        if let Some(snap) = char_snap {
            show_life_workbench_window_with_icons(ctx, life_ui, life_wb_sel, snap, game_data, catalog, icon_cache, outbound);
            show_life_profession_modal(ctx, life_ui, snap.silver, now_ms, outbound);
        }
    }
}
