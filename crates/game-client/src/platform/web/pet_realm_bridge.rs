//! Thin WASM platform bridge routing `L01` hourly Bing+ visible spawn picking,
//! projected floating nameplates, pre-battle confirmation modal, post-capture showcase modal,
//! and 「御灵驿站 / 炼灵古炉」 NPC/furnace shortcuts without inflating `egui_bridge.rs`.

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg, PetRealmSpawnState};
use xianforge_core::MapData;

use crate::catalog::AssetCatalog;
use crate::render_core::Camera25D;
use crate::scene_layout::{
    pick_pet_realm_spawn_screen, tile_to_world, HOURLY_SPAWN_ENGAGE_RADIUS_WORLD,
};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::pet_workbench::PetWorkbenchTab;
use crate::ui::ui_pet_capture_modal::render_pet_capture_showcase_modal;
use crate::ui::ui_pet_capture_state::PetCaptureUiAction;
use crate::ui::ui_pet_realm_spawns::{
    project_pet_realm_spawns, render_pet_realm_engage_confirm_modal,
    render_pet_realm_spawn_nameplates, PetRealmSpawnOverlayAction,
};
use crate::ui::ui_pet_sanctuary_modal::render_pet_sanctuary_supply_modal;
use crate::ui::ui_skin::UiSkinCache;
use crate::ui::ui_world_hud::WorldHudUiState;

use super::transport::PendingWorldInteraction;
use super::WasmBrowserClient;

/// Combined UI intents emitted by Pet Realm scene overlays, capture showcase & sanctuary supply modals.
#[derive(Debug, Default)]
pub(super) struct PetRealmBridgeActions {
    pub spawn_actions: Vec<PetRealmSpawnOverlayAction>,
    pub capture_actions: Vec<PetCaptureUiAction>,
}

/// Render `L01` floating 2.5D spawn nameplates, pre-battle engage confirmation modal,
/// post-capture 3-factor rating showcase modal, and 「御灵驿站」 sanctuary supply modal.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_wasm_pet_realm_overlays(
    ctx: &egui::Context,
    world_hud_ui: &mut WorldHudUiState,
    char_snap: Option<&CharSnapshot>,
    active_map_id: &str,
    active_map: Option<&MapData>,
    game_data: &GameData,
    camera: &Camera25D,
    phys_w: u32,
    phys_h: u32,
    pixels_per_point: f32,
    time_sec: f32,
    show_world_hud: bool,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut PetRealmBridgeActions,
) {
    if show_world_hud && active_map_id == game_data.pet_realm.map_id {
        if let Some(map) = active_map {
            let projected = project_pet_realm_spawns(
                &world_hud_ui.pet_realm.active_spawns,
                map,
                camera,
                phys_w,
                phys_h,
                pixels_per_point,
                time_sec,
            );
            render_pet_realm_spawn_nameplates(
                ctx,
                &projected,
                world_hud_ui.pet_realm.now_ms,
                &mut actions.spawn_actions,
            );
        }
        render_pet_realm_engage_confirm_modal(
            ctx,
            &mut world_hud_ui.pet_realm,
            catalog,
            skin,
            outbound,
        );
        render_pet_sanctuary_supply_modal(
            ctx,
            &mut world_hud_ui.capture_ui,
            &world_hud_ui.pet_realm,
            char_snap,
            game_data,
            catalog,
            skin,
            outbound,
            &mut actions.capture_actions,
        );
    } else {
        world_hud_ui.pet_realm.pending_engage_spawn_id = None;
        world_hud_ui.capture_ui.sanctuary_supply_open = false;
    }

    // Post-capture 3-factor rating showcase modal is presented right after battle ends in world view
    if show_world_hud {
        render_pet_capture_showcase_modal(
            ctx,
            &mut world_hud_ui.capture_ui,
            char_snap,
            game_data,
            catalog,
            skin,
            icon_cache,
            outbound,
            &mut actions.capture_actions,
        );
    }
}

/// Apply all Pet Realm spawn walk-and-engage, workbench shortcut & market filter intents.
pub(super) fn apply_pet_realm_actions(
    client: &mut WasmBrowserClient,
    actions: PetRealmBridgeActions,
) {
    if let Some(sfx_id) = client.world_hud_ui.capture_ui.pending_celebration_sfx.take() {
        if client.catalog.has_audio(sfx_id) {
            client.battle_state.pending_sfx.push(sfx_id.to_string());
            client.battle_state.pending_sfx_cues.push(
                crate::assets::audio_runtime::BattleSfxCue::with_duck(sfx_id, false, 1.0),
            );
        }
    }
    for action in actions.spawn_actions {
        match action {
            PetRealmSpawnOverlayAction::WalkAndEngage {
                spawn_id,
                label,
                pos_x,
                pos_y,
            } => {
                let (wx, wz) = tile_to_world(pos_x as f32, pos_y as f32);
                initiate_pet_realm_spawn_approach(client, spawn_id, label, wx, wz);
            }
        }
    }
    for action in actions.capture_actions {
        match action {
            PetCaptureUiAction::OpenPetWorkbench {
                pet_id,
                open_fusion_tab,
            } => {
                if let Some(pid) = pet_id {
                    client.pet_workbench.selected_pet_id = Some(pid);
                }
                client.pet_workbench.active_tab = if open_fusion_tab {
                    PetWorkbenchTab::FusionFurnace
                } else {
                    PetWorkbenchTab::RosterAndSkills
                };
                client.open_rust_pet_panel(true);
            }
            PetCaptureUiAction::OpenPetMarketFilter { .. } => {
                client.item_ui.open_tab("market");
            }
        }
    }
}

/// Route 「御灵仙使」 & 「炼灵古炉」 NPC/prop arrivals on `L01`. Returns `true` if handled.
pub(super) fn try_route_pet_realm_npc_arrival(
    client: &mut WasmBrowserClient,
    label: &str,
) -> bool {
    if client.active_map_id != client.game_data.pet_realm.map_id {
        return false;
    }
    if label.contains("御灵仙使") || label.contains("御灵驿站") {
        client.world_hud_ui.capture_ui.sanctuary_supply_open = true;
        return true;
    }
    if label.contains("炼灵古炉") {
        client.pet_workbench.active_tab = PetWorkbenchTab::FusionFurnace;
        client.open_rust_pet_panel(true);
        return true;
    }
    false
}

/// Attempt to pick a 3D hourly Bing+ spawn under `(norm_x, norm_y)` on `L01`.
/// Returns `Some(json)` if a spawn was clicked (handling immediate modal or auto-walk).
pub(super) fn try_pick_pet_realm_spawn_click(
    client: &mut WasmBrowserClient,
    norm_x: f32,
    norm_y: f32,
) -> Option<String> {
    if client.active_map_id != client.game_data.pet_realm.map_id {
        return None;
    }
    let map = client.active_map.as_ref()?;
    let picked = pick_pet_realm_spawn_screen(
        &client.world_hud_ui.pet_realm.active_spawns,
        map,
        &client.camera,
        client.surface_config.width,
        client.surface_config.height,
        norm_x,
        norm_y,
        client.last_frame_sec,
    )?;
    if picked.state != PetRealmSpawnState::Available {
        return Some(
            serde_json::json!({
                "kind": "pet_realm_spawn_busy",
                "spawn_id": picked.spawn_id,
                "name": picked.pet_name,
            })
            .to_string(),
        );
    }
    let ready = initiate_pet_realm_spawn_approach(
        client,
        picked.spawn_id,
        picked.pet_name.clone(),
        picked.wx,
        picked.wz,
    );
    Some(
        serde_json::json!({
            "kind": if ready { "pet_realm_spawn_ready" } else { "pet_realm_spawn_walk" },
            "spawn_id": picked.spawn_id,
            "name": picked.pet_name,
        })
        .to_string(),
    )
}

/// If already within engage radius, opens confirm modal immediately (`true`); otherwise starts A* walk (`false`).
fn initiate_pet_realm_spawn_approach(
    client: &mut WasmBrowserClient,
    spawn_id: u64,
    label: String,
    wx: f32,
    wz: f32,
) -> bool {
    let dist = ((wx - client.player_wx).powi(2) + (wz - client.player_wz).powi(2)).sqrt();
    if dist <= HOURLY_SPAWN_ENGAGE_RADIUS_WORLD {
        client.walk_path.clear();
        client.walk_dest_marker = None;
        client.pending_interaction = None;
        client.world_hud_ui.pet_realm.pending_engage_spawn_id = Some(spawn_id);
        true
    } else {
        client.pending_interaction = Some(PendingWorldInteraction::PetRealmSpawn {
            spawn_id,
            label,
            wx,
            wz,
        });
        let _ = client.start_world_path((wx, wz));
        false
    }
}
