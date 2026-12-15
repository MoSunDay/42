//! Thin WASM platform bridge routing XianGuide pure-Rust `egui` overlays and semantic
//! quick-jump actions without inflating `egui_bridge.rs`.

use game_data::GameData;
use wasm_bindgen::prelude::*;
use shared_proto::{CharSnapshot, ClientMsg, GuideClientMsg};

use crate::catalog::AssetCatalog;
use crate::ui::guide::{
    rotate_guide_anchor_frame, show_guide_coach_modal, show_guide_handbook_modal,
    show_active_auto_nav_beacon, show_guide_quiz_drawer, show_guide_spotlight_overlay,
    show_guide_tracker_card_with_daily, show_guide_world_beacon, tick_guide_dwell,
    GuideClientState, GuideUiAction, GuideWorldBeaconCtx,
};
use crate::ui::ui_skin::UiSkinCache;

use super::WasmBrowserClient;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_wasm_guide_overlays(
    ctx: &egui::Context,
    guide_ui: &mut GuideClientState,
    npc_talks_today: (u8, u8),
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    show_world_hud: bool,
    show_battle_hud: bool,
    beacon_ctx: Option<&GuideWorldBeaconCtx<'_>>,
    dt_secs: f32,
    time_secs: f32,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<GuideUiAction>,
) {
    tick_guide_dwell(guide_ui, dt_secs);
    if char_snap.is_none() || (!show_world_hud && !show_battle_hud) {
        rotate_guide_anchor_frame(ctx);
        return;
    }
    if show_world_hud && !show_battle_hud {
        if let Some(bctx) = beacon_ctx {
            let _ = show_guide_world_beacon(ctx, guide_ui, game_data, bctx, time_secs);
            if let Some(ref nav_target) = guide_ui.daily_tracker.active_auto_nav {
                let _ = show_active_auto_nav_beacon(ctx, nav_target, bctx, time_secs);
            }
        }
    }
    show_guide_tracker_card_with_daily(
        ctx,
        guide_ui,
        game_data,
        char_snap,
        npc_talks_today,
        catalog,
        skin,
        show_battle_hud,
        outbound,
        actions,
    );
    if !show_battle_hud {
        let _ = show_guide_quiz_drawer(ctx, guide_ui, game_data, catalog, skin, outbound);
        let _ = show_guide_coach_modal(ctx, guide_ui, catalog, skin, outbound);
        let _ = show_guide_handbook_modal(ctx, guide_ui, game_data, catalog, skin, outbound);
    }
    let _ = show_guide_spotlight_overlay(ctx, guide_ui, game_data, time_secs);
    rotate_guide_anchor_frame(ctx);
}

/// Dispatch semantic `GuideUiAction`s triggered by the "青莲引路" tracker card.
pub(super) fn apply_guide_ui_actions(
    client: &mut WasmBrowserClient,
    actions: Vec<GuideUiAction>,
    outbound: &mut Vec<ClientMsg>,
) {
    for action in actions {
        match action {
            GuideUiAction::OpenSectHallModal => {
                client.open_rust_sect_hall(true);
            }
            GuideUiAction::TeleportMap(map_id) => {
                outbound.push(ClientMsg::EnterMap { map_id });
            }
            GuideUiAction::StartDrill(drill_id) => {
                outbound.push(ClientMsg::Guide(GuideClientMsg::StartGuideDrill {
                    drill_id,
                }));
            }
            GuideUiAction::OpenQuizDrawer(_) => {
                client.guide_ui.quiz_modal_open = true;
            }
            GuideUiAction::OpenHandbook => {
                client.guide_ui.handbook_open = true;
            }
            GuideUiAction::OpenCoachModal => {
                client.guide_ui.coach_modal_open = true;
            }
            GuideUiAction::OpenPanel(path) => {
                dispatch_panel_path(client, &path);
            }
            GuideUiAction::AutoNavigate(target) => {
                super::auto_nav::start_auto_navigate(client, target, outbound);
            }
            GuideUiAction::OpenNpcRoster => {
                client.npc_bond_ui.open_roster(outbound);
            }
            GuideUiAction::OpenDailyChecklist => {
                client.world_hud_ui.daily_checklist_open = true;
            }
        }
    }
}

fn dispatch_panel_path(client: &mut WasmBrowserClient, path: &str) {
    let mut parts = path.split(':');
    let root = parts.next().unwrap_or("");
    let sub = parts.next().unwrap_or("");
    match root {
        "growth" => client.open_rust_growth_panel(sub),
        "social" => client.open_rust_social_panel(sub),
        "bag" => client.open_rust_bag_tab(if sub.is_empty() { "bag" } else { sub }),
        "pets" => client.open_rust_pet_panel(true),
        "party" => client.open_rust_party_panel(true),
        "map" => client.open_rust_world_map(true),
        "life" => {
            if sub == "choose" || sub == "profession" {
                client.life_ui.profession_modal_open = true;
            } else {
                client.life_ui.workbench_open = true;
            }
        }
        "char" => client.open_rust_char_stats(true),
        _ => {}
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Inspect live XianGuide pure-Rust UI & progress snapshot as compact JSON.
    pub fn guide_status_json(&self) -> String {
        let snap = self.guide_ui.snapshot.as_ref();
        serde_json::json!({
            "has_snapshot": snap.is_some(),
            "mode": snap.map(|s| format!("{:?}", s.mode)),
            "current_step_id": snap.and_then(|s| s.current_step_id.clone()),
            "replay_chapter_id": snap.and_then(|s| s.replay_chapter_id.clone()),
            "completed_count": snap.map_or(0, |s| s.completed_count),
            "claimed_count": snap.map_or(0, |s| s.claimed_steps.len()),
            "total_count": snap.map_or(0, |s| s.total_count),
            "handbook_open": self.guide_ui.handbook_open,
            "quiz_modal_open": self.guide_ui.quiz_modal_open,
            "coach_modal_open": self.guide_ui.coach_modal_open,
            "principle_drawer_open": self.guide_ui.principle_drawer_open,
            "last_coach_drill_id": self.guide_ui.last_coach_summary.as_ref().map(|c| c.drill_id.clone()),
            "last_coach_won": self.guide_ui.last_coach_summary.as_ref().map(|c| c.won),
            "last_coach_turns": self.guide_ui.last_coach_summary.as_ref().map_or(0, |c| c.turns.len()),
            "toast_text": self.guide_ui.toast_text.clone(),
        })
        .to_string()
    }

    pub fn open_guide_handbook(&mut self, open: bool) {
        self.guide_ui.handbook_open = open;
    }

    pub fn open_guide_quiz_drawer(&mut self, open: bool) {
        self.guide_ui.quiz_modal_open = open;
    }

    pub fn open_guide_coach_modal(&mut self, open: bool) {
        self.guide_ui.coach_modal_open = open;
    }

    pub fn open_guide_principle_drawer(&mut self, open: bool) {
        self.guide_ui.principle_drawer_open = open;
    }
}
