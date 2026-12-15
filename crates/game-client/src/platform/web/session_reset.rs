//! Clean client-side account logout, world/panel state teardown & WebSocket reconnect helpers.

use game_data::ClassId;
use shared_proto::{BattleSide, UnitRef};
use wasm_bindgen::prelude::*;

use crate::battle_scene::BattleClientState;
use crate::render_core::{Camera25D, DEFAULT_WORLD_HALF_HEIGHT};
use crate::scene_layout::{map_spawn_tile, tile_to_world};

use super::transport::{BrowserSceneState, WebSocketTransport};
use super::WasmBrowserClient;

impl WasmBrowserClient {
    /// Tear down all account/character-scoped gameplay, battle, map, peer, and UI panel states
    /// while preserving GPU resources, loaded CJK fonts, asset catalog, and system audio settings.
    pub(super) fn clear_character_and_world_state(&mut self) {
        self.self_char_cache = None;
        self.in_battle = false;
        self.dojo_state = None;
        self.dojo_speed_scale = 1.0;
        self.battle_state = BattleClientState::new(
            self.game_data.clone(),
            self.catalog.clone(),
            UnitRef {
                side: BattleSide::TeamA,
                slot: 0,
            },
            ClassId::Tianjian,
        );
        self.battle_rail_ui = crate::ui::ui_battle_rail::BattleRailUiState::default();

        self.peers.clear();
        self.walk_path.clear();
        self.walk_dest_marker = None;
        self.wasd_dir = (0.0, 0.0);
        self.is_walking = false;
        self.pending_interaction = None;
        self.arrived_interaction = None;

        self.active_map_id = "M01".to_string();
        self.active_map = self
            .game_data
            .map("M01")
            .and_then(|spec| self.catalog.load_map(&spec.map_grid_id).ok());
        let (init_sx, init_sy) = self
            .active_map
            .as_ref()
            .map(map_spawn_tile)
            .unwrap_or((11, 9));
        let (init_wx, init_wz) = tile_to_world(init_sx as f32, init_sy as f32);
        self.player_wx = init_wx;
        self.player_wz = init_wz;
        self.player_yaw_deg = 0.0;
        self.last_sent_tile = (init_sx as u16, init_sy as u16);

        self.world_zoom = DEFAULT_WORLD_HALF_HEIGHT;
        self.showcase_yaw_deg = 0.0;
        self.creator_zoom_anim = 0.0;
        self.camera = Camera25D::login_showcase();
        self.scene_state = BrowserSceneState::default();

        self.pet_workbench = crate::ui::pet_workbench::PetWorkbenchState::new(self.game_data.clone());
        self.rust_pet_panel_open = false;
        self.item_ui = crate::ui::item_workbench_host::XianItemUiState::new();
        self.sect_hall_ui = crate::ui::ui_sect_hall::SectHallUiState {
            delegated_to_xianguide: true,
            ..crate::ui::ui_sect_hall::SectHallUiState::default()
        };

        let mut preserved_settings = self.world_hud_ui.settings.clone();
        preserved_settings.open = false;
        self.world_hud_ui = crate::ui::ui_world_hud::WorldHudUiState {
            settings: preserved_settings,
            ..crate::ui::ui_world_hud::WorldHudUiState::default()
        };
        self.world_chat_ui = crate::ui::ui_world_chat::WorldChatUiState::default();
        self.party_panel = crate::ui::party_panel::PartyPanelState::new();
        self.party_ui_state = crate::ui::ui_party_formation::PartyFormationUiState::default();
        self.growth_panel = crate::ui::growth_panel::GrowthPanelState::new(self.game_data.clone());
        self.rust_growth_panel_open = false;
        self.social_panel = crate::ui::social_panel::SocialPanelState::new(self.game_data.clone());
        self.rust_social_panel_open = false;
        self.life_ui = crate::ui::life_state::LifeClientState::default();
        self.life_wb_sel = crate::ui::life_workbench::LifeWorkbenchSelection::default();
        self.guide_ui = crate::ui::guide::GuideClientState::new();
        self.npc_bond_ui = crate::ui::npc_bond::NpcBondUiState::new();
        self.pending_cross_map_nav = None;
        self.challenge_dialogue_ui =
            crate::ui::ui_challenge_dialogue::ChallengeDialogueUiState::default();
    }

    /// Close the active WebSocket cleanly (detaching any server session) and open a fresh socket.
    pub(super) fn reconnect_clean_ws(&mut self) {
        self.transport = None;
        if let Some(url) = self.last_ws_url.clone() {
            if let Ok(tr) = WebSocketTransport::connect(&url) {
                self.transport = Some(tr);
            }
        }
    }

    /// Complete client-side logout back to the Login stage, resetting all per-account state
    /// and optionally establishing a fresh unauthenticated WebSocket immediately.
    /// Apply UI-emitted remember-account intents (`SetRememberEnabled` / `ForgetAccount`) to storage.
    pub(super) fn sync_auth_store_actions(&mut self) {
        let actions = self.auth_creator_ui.drain_store_actions();
        if actions.is_empty() {
            return;
        }
        for act in actions {
            match act {
                crate::ui::ui_auth_creator::RememberStoreAction::SetRememberEnabled(enabled) => {
                    self.remembered_accounts =
                        crate::platform::account_store::set_remember_enabled(
                            &self.remembered_accounts,
                            enabled,
                        );
                }
                crate::ui::ui_auth_creator::RememberStoreAction::ForgetAccount { username } => {
                    self.remembered_accounts =
                        crate::platform::account_store::remove_remembered_account(
                            &self.remembered_accounts,
                            &username,
                        );
                }
            }
        }
        let _ = crate::platform::account_store::save_remembered_accounts(&self.remembered_accounts);
        self.auth_creator_ui.remembered_accounts = self.remembered_accounts.accounts.clone();
    }

    pub(super) fn perform_logout_to_login(
        &mut self,
        clear_password: bool,
        status_override: Option<(String, bool)>,
        reconnect_ws: bool,
    ) {
        self.clear_character_and_world_state();
        self.auth_creator_ui
            .reset_to_login(clear_password, status_override);
        self.auth_creator_ui.hydrate_from_store(
            &self.remembered_accounts,
            crate::platform::account_store::current_unix_ms(),
        );
        self.scene_state.mode = "login".to_string();
        if reconnect_ws {
            self.reconnect_clean_ws();
        }
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Cleanly log out of the current account, reset all client state, and return to the login modal.
    pub fn logout_to_login(&mut self) {
        self.perform_logout_to_login(
            true,
            Some(("已退出当前账号，请输入账号重新登录".to_string(), false)),
            true,
        );
    }
}
