//! Thin WASM platform bridge rendering XianTier 「问道选星」 dialogue overlays,
//! procedural star-tier emblems/SFX cues, and NPC arrival routing.

use game_data::{DialogueChallengeKind, GameData};
use shared_proto::{CharSnapshot, ClientMsg};

use crate::assets::audio_runtime::BattleSfxCue;
use crate::AssetCatalog;
use crate::battle_scene::BattleClientState;
use crate::ui::challenge_tier_state::{
    build_open_dialogue_msg, classify_npc_challenge_kind, take_pending_challenge_sfx,
    tick_challenge_tier_toast, ChallengeDialogueUiState,
};
use crate::ui::ui_battle_tier_hud::show_battle_tier_hud_badge_with_assets;
use crate::ui::ui_challenge_dialogue::{
    show_challenge_dialogue_modal_with_portraits, show_first_clear_milestone_toast,
};
use crate::ui::ui_skin::UiSkinCache;

/// Tick and render XianTier dialogue modal + top HUD badge + first-clear milestone toast,
/// and flush any triggered XianForge star-tier SFX cue into the audio queue.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_wasm_challenge_overlays(
    ctx: &egui::Context,
    state: &mut ChallengeDialogueUiState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: &AssetCatalog,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut crate::ui::item_icon_cache::ItemIconCache>,
    battle_st: &mut BattleClientState,
    show_battle_hud: bool,
    dt_secs: f32,
    outbound: &mut Vec<ClientMsg>,
) {
    tick_challenge_tier_toast(state, dt_secs);
    if show_battle_hud {
        show_battle_tier_hud_badge_with_assets(ctx, state, Some((skin, catalog)));
    }
    show_challenge_dialogue_modal_with_portraits(
        ctx,
        state,
        char_snap,
        game_data,
        Some((skin, catalog)),
        icon_cache,
        outbound,
    );
    show_first_clear_milestone_toast(ctx, state);
    if let Some(sfx_id) = take_pending_challenge_sfx(state) {
        if catalog.has_audio(sfx_id) {
            let duck = sfx_id == "sfx_star_tier_jia_plus_gong";
            battle_st.pending_sfx.push(sfx_id.to_string());
            battle_st
                .pending_sfx_cues
                .push(BattleSfxCue::with_duck(sfx_id, duck, if duck { 1.0 } else { 0.88 }));
        }
    }
}

/// Attempt to route an arrived world NPC interaction into an authoritative `OpenDialogue` packet.
/// Returns `true` if handled as a challenge NPC, or `false` to fall through to utility NPC routes.
pub(super) fn try_route_challenge_npc_arrival(
    label: &str,
    active_map_id: &str,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    let Some(kind) = classify_npc_challenge_kind(label, active_map_id) else {
        return false;
    };
    let floor = (kind == DialogueChallengeKind::NineHeavensTower).then_some(1);
    outbound.push(build_open_dialogue_msg(kind, active_map_id, None, floor));
    true
}

use crate::platform::PlatformTransport;
use super::WasmBrowserClient;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Switch the selected star tier (`1..=7`) inside an open XianTier 「问道选星」 dialogue modal.
    pub fn select_challenge_star_tier(&mut self, star_u8: u8) -> bool {
        let Some(star) = game_data::ChallengeStar::from_u8(star_u8) else {
            return false;
        };
        crate::ui::challenge_tier_state::select_challenge_star(&mut self.challenge_dialogue_ui, star)
    }

    /// Launch the currently selected star tier from the open 「问道选星」 modal over live `/ws`.
    pub fn launch_selected_challenge(&mut self, interactive: bool) -> bool {
        self.challenge_dialogue_ui.interactive_mode = interactive;
        let Some(msg) = crate::ui::challenge_tier_state::build_start_challenge_msg(
            &self.challenge_dialogue_ui,
        ) else {
            return false;
        };
        if let Some(ref mut tr) = self.transport {
            let _ = tr.send(&msg);
            self.challenge_dialogue_ui.active_offer = None;
            return true;
        }
        false
    }

    /// JSON telemetry of the live XianTier dialogue modal & active battle star badge.
    pub fn challenge_tier_status_json(&self) -> String {
        let offer = self.challenge_dialogue_ui.active_offer.as_ref();
        let badge = self.challenge_dialogue_ui.active_battle_tier.as_ref();
        serde_json::json!({
            "offer_open": offer.is_some(),
            "offer_kind": offer.map(|o| o.kind.activity_id()),
            "option_count": offer.map_or(0, |o| o.options.len()),
            "selected_star": self.challenge_dialogue_ui.selected_star.as_u8(),
            "in_battle": self.in_battle,
            "active_battle_star": badge.map(|b| b.star.as_u8()),
            "active_battle_tiangan": badge.map(|b| b.tiangan_label.as_str()),
            "active_battle_burn": badge.map_or(false, |b| b.burn_active),
            "active_battle_gem_level": badge.map_or(0, |b| b.gem_level),
            "active_battle_silver_mult_bps": badge.map_or(0, |b| b.silver_mult_bps),
        })
        .to_string()
    }
}
