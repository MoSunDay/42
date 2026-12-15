//! World mode 2D HUD overlay projection, scene state sync, WebSocket bridge & WebAudio playback.

use js_sys::Float32Array;
use shared_proto::{
    BattleSide, CharSnapshot, ClientMsg, EntitySummary, EquippedAppearanceEntry, GameErrorCode,
    ServerMsg, UnitRef,
};
use wasm_bindgen::prelude::*;
use web_sys::AudioContext;
use xianforge_core::core::math3d::Vec3;

use crate::audio_engine::AUDIO_SAMPLE_RATE;
use crate::platform::{AudioUnlockState, PlatformTransport, TransportState};
use crate::scene_layout::{tile_to_world, world_to_tile_f32};

use super::transport::{BrowserSceneState, SmoothPeerActor, WebSocketTransport};
use super::{PendingWorldInteraction, WasmBrowserClient};

impl WasmBrowserClient {
    pub(super) fn build_world_overlay_json(&self, w: u32, h: u32) -> String {
        // World mode projected overlays (elevation-accurate!)
        let (tx, ty) = world_to_tile_f32(self.player_wx, self.player_wz);
        let self_y = self.surface_y_at_world(self.player_wx, self.player_wz);
        let self_uv = self
            .camera
            .project_to_norm(Vec3::new(self.player_wx, self_y + 2.05, self.player_wz), w, h);

        let mut peer_labels = Vec::new();
        for p in self.peers.values() {
            let py = self.surface_y_at_world(p.wx, p.wz);
            if let Some([su, sv]) = self
                .camera
                .project_to_norm(Vec3::new(p.wx, py + 2.05, p.wz), w, h)
            {
                if (-0.1..=1.1).contains(&su) && (-0.1..=1.1).contains(&sv) {
                    let (ptx, pty) = world_to_tile_f32(p.wx, p.wz);
                    peer_labels.push(serde_json::json!({
                        "char_id": p.char_id,
                        "name": p.name,
                        "guild_name": p.guild_name,
                        "is_lord": p.is_map_owner_guild,
                        "in_battle": p.in_battle,
                        "party_id": p.party_id,
                        "is_party_leader": p.is_party_leader,
                        "party_follow_index": p.party_follow_index,
                        "u": su,
                        "v": sv,
                        "tile_x": ptx,
                        "tile_y": pty,
                    }));
                }
            }
        }

        let mut npc_labels = Vec::new();
        let mut portal_labels = Vec::new();
        let mut region_name = String::new();
        if let Some(ref map) = self.active_map {
            let gx = tx.round().clamp(0.0, (map.width.saturating_sub(1)) as f32) as usize;
            let gy = ty.round().clamp(0.0, (map.height.saturating_sub(1)) as f32) as usize;
            if let Some(reg) = map.region_at(gx, gy) {
                region_name = reg.name.clone();
            }
            let map_npcs = self.game_data.npcs_on_map(&self.active_map_id);
            if !map_npcs.is_empty() {
                for npc in map_npcs {
                    let (wx, wz) = tile_to_world(npc.pos_x as f32, npc.pos_y as f32);
                    let wy = map.sample_surface_height(npc.pos_x as f32, npc.pos_y as f32);
                    if let Some([su, sv]) = self.camera.project_to_norm(Vec3::new(wx, wy + 2.02, wz), w, h) {
                        if (-0.1..=1.1).contains(&su) && (-0.1..=1.1).contains(&sv) {
                            let aff = self.npc_bond_ui.bond_for(&npc.id).map_or(0, |b| b.affinity);
                            let tag = format!(
                                "[{}] {} · {}",
                                xianbond::sect_zh_name(npc.class_id),
                                npc.name,
                                self.npc_bond_ui.player_rating_label
                            );
                            npc_labels.push(serde_json::json!({
                                "npc_id": npc.id,
                                "label": tag,
                                "name": npc.name,
                                "pet_name": npc.fixed_pet.pet_name,
                                "affinity": aff,
                                "asset_id": npc.fixed_appearance.fallback_asset_id,
                                "tile_x": npc.pos_x,
                                "tile_y": npc.pos_y,
                                "u": su,
                                "v": sv,
                            }));
                        }
                    }
                }
            } else {
                for prop in &map.props {
                    if !prop.asset_id.starts_with("npc_") {
                        continue;
                    }
                    let (wx, wz) = tile_to_world(prop.x as f32, prop.y as f32);
                    let wy = map.sample_surface_height(prop.x as f32, prop.y as f32);
                    if let Some([su, sv]) = self.camera.project_to_norm(Vec3::new(wx, wy + 1.98, wz), w, h) {
                        if (-0.1..=1.1).contains(&su) && (-0.1..=1.1).contains(&sv) {
                            npc_labels.push(serde_json::json!({
                                "label": prop.label,
                                "asset_id": prop.asset_id,
                                "tile_x": prop.x,
                                "tile_y": prop.y,
                                "u": su,
                                "v": sv,
                            }));
                        }
                    }
                }
            }
            for mk in &map.markers {
                if mk.kind != "portal" {
                    continue;
                }
                let (wx, wz) = tile_to_world(mk.x as f32, mk.y as f32);
                let wy = map.sample_surface_height(mk.x as f32, mk.y as f32);
                if let Some([su, sv]) = self.camera.project_to_norm(Vec3::new(wx, wy + 1.45, wz), w, h) {
                    if (-0.1..=1.1).contains(&su) && (-0.1..=1.1).contains(&sv) {
                        portal_labels.push(serde_json::json!({
                            "label": mk.label,
                            "target_map_id": self.resolve_portal_target_map_id(&mk.target_map),
                            "tile_x": mk.x,
                            "tile_y": mk.y,
                            "u": su,
                            "v": sv,
                        }));
                    }
                }
            }
        }

        let walk_path_tiles: Vec<[f32; 2]> = self
            .walk_path
            .iter()
            .map(|&(wx, wz)| {
                let (px, py) = world_to_tile_f32(wx, wz);
                [px, py]
            })
            .collect();

        let walk_dest = self.walk_dest_marker.map(|(wx, wz)| {
            let (dx, dy) = world_to_tile_f32(wx, wz);
            let wy = self
                .active_map
                .as_ref()
                .map(|m| m.sample_surface_height(dx, dy))
                .unwrap_or(0.0);
            let uv = self
                .camera
                .project_to_norm(Vec3::new(wx, wy + 0.08, wz), w, h);
            let label = match &self.pending_interaction {
                Some(PendingWorldInteraction::Npc { label, .. }) => Some(label.as_str()),
                Some(PendingWorldInteraction::Portal { label, .. }) => Some(label.as_str()),
                Some(PendingWorldInteraction::PetRealmSpawn { label, .. }) => Some(label.as_str()),
                None => None,
            };
            serde_json::json!({
                "tile_x": dx.round().max(0.0) as u16,
                "tile_y": dy.round().max(0.0) as u16,
                "u": uv.map(|p| p[0]),
                "v": uv.map(|p| p[1]),
                "label": label,
            })
        });

        serde_json::json!({
            "mode": self.scene_state.mode,
            "tile_x": tx.round().max(0.0) as u16,
            "tile_y": ty.round().max(0.0) as u16,
            "tile_fx": tx,
            "tile_fy": ty,
            "player_yaw_deg": self.player_yaw_deg,
            "region_name": region_name,
            "walk_path_tiles": walk_path_tiles,
            "walk_dest": walk_dest,
            "walking": self.is_walking,
            "zoom": self.world_zoom,
            "self_label": self_uv.map(|[su, sv]| serde_json::json!({
                "name": self.scene_state.self_name,
                "guild_name": self.scene_state.self_guild_name,
                "is_lord": self.scene_state.self_is_lord,
                "is_party_leader": self.scene_state.self_is_party_leader,
                "party_follow_index": self.scene_state.self_party_follow_index,
                "u": su,
                "v": sv,
            })),
            "peers": peer_labels,
            "npcs": npc_labels,
            "portals": portal_labels,
        })
        .to_string()
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Update the live 2.5D rendered scene (`login` | `world` | `battle`, map, self & AOI peers).
    pub fn set_scene_state_json(&mut self, json: &str) -> Result<(), JsValue> {
        let parsed: BrowserSceneState = serde_json::from_str(json)
            .map_err(|e| JsValue::from_str(&format!("Invalid scene state JSON: {e}")))?;
        self.ensure_map_loaded(&parsed.map_id);

        // Smoothly reconcile AOI peer actors so moving players glide instead of teleporting!
        let mut seen_ids = Vec::with_capacity(parsed.peers.len());
        for p in &parsed.peers {
            seen_ids.push(p.char_id);
            let (twx, twz) = tile_to_world(p.tile_x as f32, p.tile_y as f32);
            if let Some(existing) = self.peers.get_mut(&p.char_id) {
                existing.name = p.name.clone();
                existing.guild_name = p.guild_name.clone();
                existing.is_map_owner_guild = p.is_map_owner_guild;
                existing.asset_id = p.asset_id.clone();
                existing.equipped_appearances = p.equipped_appearances.clone();
                existing.appearance = p.appearance.clone();
                existing.target_wx = twx;
                existing.target_wz = twz;
                existing.potential_ignited = p.potential_ignited;
                existing.in_battle = p.in_battle;
                existing.party_id = p.party_id;
                existing.is_party_leader = p.is_party_leader;
                existing.party_follow_index = p.party_follow_index;
            } else {
                self.peers.insert(
                    p.char_id,
                    SmoothPeerActor {
                        char_id: p.char_id,
                        name: p.name.clone(),
                        guild_name: p.guild_name.clone(),
                        is_map_owner_guild: p.is_map_owner_guild,
                        asset_id: p.asset_id.clone(),
                        equipped_appearances: p.equipped_appearances.clone(),
                        appearance: p.appearance.clone(),
                        wx: twx,
                        wz: twz,
                        target_wx: twx,
                        target_wz: twz,
                        yaw_deg: 0.0,
                        is_walking: false,
                        potential_ignited: p.potential_ignited,
                        in_battle: p.in_battle,
                        party_id: p.party_id,
                        is_party_leader: p.is_party_leader,
                        party_follow_index: p.party_follow_index,
                    },
                );
            }
        }
        self.peers.retain(|id, _| seen_ids.contains(id));

        self.scene_state = parsed;
        if self.rust_auth_ui_enabled && self.self_char_cache.is_none() {
            self.scene_state.mode = self.auth_creator_ui.stage_str().to_string();
            self.scene_state.login_appearance = Some(self.auth_creator_ui.appearance.clone());
            self.scene_state.login_closeup = self.auth_creator_ui.closeup;
        }
        Ok(())
    }

    pub fn connect_ws(&mut self, ws_url: &str) -> Result<(), JsValue> {
        self.default_ws_url = Some(ws_url.to_string());
        self.last_ws_url = Some(ws_url.to_string());
        self.transport = None;
        let tr = WebSocketTransport::connect(ws_url).map_err(|e| JsValue::from_str(&e))?;
        self.transport = Some(tr);
        Ok(())
    }

    pub fn transport_state(&self) -> String {
        match self.transport.as_ref().map(|t| t.state()) {
            Some(TransportState::Connecting) => "Connecting".to_string(),
            Some(TransportState::Connected) => "Connected".to_string(),
            Some(TransportState::Disconnected) => "Disconnected".to_string(),
            Some(TransportState::Error(e)) => format!("Error:{e}"),
            None => "None".to_string(),
        }
    }

    pub fn send_client_msg_json(&mut self, json: &str) -> Result<(), JsValue> {
        let msg: ClientMsg = serde_json::from_str(json)
            .map_err(|e| JsValue::from_str(&format!("Invalid ClientMsg JSON: {e}")))?;
        match &msg {
            ClientMsg::SubmitTurnCommand { turn, .. }
            | ClientMsg::SubmitTeamTurnCommands { turn, .. } => {
                self.battle_state.submitted_turn = Some(*turn);
            }
            _ => {}
        }
        let tr = self
            .transport
            .as_mut()
            .ok_or_else(|| JsValue::from_str("WebSocket not connected"))?;
        tr.send(&msg).map_err(|e| JsValue::from_str(&e))
    }

    /// Poll incoming binary `ServerMsg`s, feeding live CharSnapshot, Map/AOI & Battle events straight
    /// into our pure-Rust state machines (zero JS DOM orchestration needed!).
    pub fn poll_server_messages_json(&mut self) -> String {
        let msgs = self.drain_and_apply_server_messages();
        serde_json::to_string(&msgs).unwrap_or_else(|_| "[]".to_string())
    }
}

impl WasmBrowserClient {
    /// Shared non-blocking ServerMsg processor used by both the active tab and background tabs.
    pub(super) fn drain_and_apply_server_messages(&mut self) -> Vec<ServerMsg> {
        let msgs = self
            .transport
            .as_mut()
            .map(|t| t.poll_incoming())
            .unwrap_or_default();

        let has_fresh_remember_token = msgs
            .iter()
            .any(|m| matches!(m, ServerMsg::RememberTokenIssued { .. }));
        let mut auto_outbound: Vec<ClientMsg> = Vec::new();
        for msg in &msgs {
            self.auth_creator_ui.apply_server_msg(msg);
            self.sect_hall_ui.apply_server_msg(msg);
            self.party_panel.apply_server_msg(msg);
            self.world_chat_ui.apply_server_msg(msg, &self.game_data);
            self.social_panel.apply_server_msg(msg.clone());
            crate::ui::life_state::apply_life_server_msg(&mut self.life_ui, msg);
            crate::ui::guide::apply_guide_server_msg(&mut self.guide_ui, msg);
            crate::ui::npc_bond::apply_npc_bond_server_msg(&mut self.npc_bond_ui, msg);
            crate::ui::ui_challenge_dialogue::apply_challenge_tier_server_msg(&mut self.challenge_dialogue_ui, msg);
            crate::ui::ui_pet_realm_hud::apply_pet_realm_server_msg(&mut self.world_hud_ui.pet_realm, msg);
            crate::ui::ui_pet_capture_state::apply_pet_capture_server_msg(&mut self.world_hud_ui.capture_ui, msg);
            match msg {
                ServerMsg::MapEntered {
                    map_id,
                    is_pvp,
                    owner_guild_id,
                    owner_guild_name,
                    entities,
                } => {
                    self.world_hud_ui.map_is_pvp = *is_pvp;
                    self.world_hud_ui.map_owner_guild = owner_guild_name.clone();
                    self.scene_state.map_id = map_id.clone();
                    self.scene_state.has_territory_lord = owner_guild_id.is_some();
                    let self_gid = self.self_char_cache.as_ref().and_then(|c| c.guild_id);
                    self.scene_state.self_is_lord = owner_guild_id.is_some() && *owner_guild_id == self_gid;
                    self.ensure_map_loaded(map_id);
                    let self_id = self.self_char_cache.as_ref().map(|c| c.char_id);
                    let (sx, sy) = self_id
                        .and_then(|sid| entities.iter().find(|e| e.char_id == sid))
                        .map(|e| (e.pos_x, e.pos_y))
                        .or_else(|| self.self_char_cache.as_ref().map(|c| (c.pos_x, c.pos_y)))
                        .unwrap_or((11, 9));
                    let _ = self.teleport_player_tile(map_id, sx, sy);
                    self.sync_peers_from_summaries(entities, self_id);
                    if *map_id == self.game_data.pet_realm.map_id {
                        auto_outbound.push(ClientMsg::QueryPetRealmStatus { map_id: map_id.clone() });
                    }
                    if !self.npc_bond_ui.roster_queried {
                        self.npc_bond_ui.roster_queried = true;
                        auto_outbound.push(ClientMsg::NpcBond(shared_proto::NpcBondClientMsg::QueryRoster));
                    }
                    super::auto_nav::resume_cross_map_nav_if_arrived(self);
                }
                ServerMsg::AoiSync { map_id, entered, moved, left } => {
                    if *map_id == self.active_map_id {
                        let self_id = self.self_char_cache.as_ref().map(|c| c.char_id);
                        for cid in left {
                            self.peers.remove(cid);
                        }
                        for e in entered {
                            if Some(e.char_id) != self_id {
                                self.upsert_peer_summary(e);
                            }
                        }
                        for &(cid, tx, ty) in moved {
                            if Some(cid) == self_id {
                                if self_id.is_some_and(|sid| self.party_panel.is_following_leader(sid)) {
                                    self.follow_server_tile(tx, ty);
                                }
                            } else if let Some(peer) = self.peers.get_mut(&cid) {
                                let (twx, twz) = tile_to_world(tx as f32, ty as f32);
                                peer.target_wx = twx;
                                peer.target_wz = twz;
                            }
                        }
                    }
                }
                ServerMsg::LoginOk { has_char, .. } => {
                    if !has_char {
                        self.clear_character_and_world_state();
                        self.showcase_yaw_deg = 0.0;
                        self.scene_state.mode = "create".to_string();
                        self.scene_state.login_closeup = false;
                        self.scene_state.login_appearance =
                            Some(self.auth_creator_ui.appearance.clone());
                    } else if self.self_char_cache.is_some() {
                        self.clear_character_and_world_state();
                    }
                    if self.remembered_accounts.remember_enabled && !has_fresh_remember_token {
                        auto_outbound.push(ClientMsg::IssueRememberToken {
                            device_label: "web-wasm".to_string(),
                        });
                    }
                }
                ServerMsg::RememberTokenIssued {
                    username,
                    remember_token,
                    expires_at_ms,
                } => {
                    let now_ms = crate::platform::account_store::current_unix_ms();
                    self.remembered_accounts =
                        crate::platform::account_store::upsert_remembered_account(
                            &self.remembered_accounts,
                            username,
                            remember_token,
                            *expires_at_ms,
                            now_ms,
                        );
                    let _ = crate::platform::account_store::save_remembered_accounts(
                        &self.remembered_accounts,
                    );
                    self.auth_creator_ui.remembered_accounts =
                        self.remembered_accounts.accounts.clone();
                }
                ServerMsg::CharSnapshot(snap) => {
                    let active_uname = if !self.auth_creator_ui.username.trim().is_empty() {
                        Some(self.auth_creator_ui.username.trim().to_string())
                    } else {
                        self.remembered_accounts.last_username.clone()
                    };
                    if let Some(uname) = active_uname {
                        let sect_zh = if snap.sect_chosen {
                            Some(crate::ui::ui_world_hud::class_zh_name(snap.class_id))
                        } else {
                            Some("素衣散修")
                        };
                        let now_ms = crate::platform::account_store::current_unix_ms();
                        self.remembered_accounts =
                            crate::platform::account_store::update_char_metadata(
                                &self.remembered_accounts,
                                &uname,
                                &snap.name,
                                sect_zh,
                                now_ms,
                            );
                        let _ = crate::platform::account_store::save_remembered_accounts(
                            &self.remembered_accounts,
                        );
                    }
                    let char_switched = self
                        .self_char_cache
                        .as_ref()
                        .is_none_or(|prev| prev.char_id != snap.char_id);
                    if char_switched && self.self_char_cache.is_some() {
                        self.clear_character_and_world_state();
                    }
                    self.battle_state.sync_char_loadout(snap);
                    self.pet_workbench.sync_snapshot((**snap).clone());
                    self.growth_panel.sync_char((**snap).clone());
                    if snap.sect_chosen {
                        self.sect_hall_ui.modal_open = false;
                        self.sect_hall_ui.pending_pledge = false;
                    }
                    self.sync_scene_state_from_char(snap);
                    self.self_char_cache = Some((**snap).clone());
                    if !self.in_battle {
                        self.scene_state.mode = "world".to_string();
                    }
                    if char_switched {
                        auto_outbound.push(ClientMsg::EnterMap {
                            map_id: if snap.map_id.is_empty() { "M01".to_string() } else { snap.map_id.clone() },
                        });
                        auto_outbound.push(ClientMsg::Guide(shared_proto::GuideClientMsg::QueryGuideState));
                    }
                }
                ServerMsg::Error {
                    code: GameErrorCode::DuplicateLogin | GameErrorCode::SessionInvalidated,
                    message,
                } =>
                {
                    let was_authed = self.self_char_cache.is_some()
                        || self.auth_creator_ui.stage != crate::ui::ui_auth_creator::AuthStage::Login;
                    if was_authed {
                        auto_outbound.clear();
                        self.perform_logout_to_login(false, Some((message.clone(), true)), true);
                    }
                }
                ServerMsg::Error {
                    code: GameErrorCode::InvalidToken,
                    ..
                } => {
                    if self.self_char_cache.is_none()
                        && !self.auth_creator_ui.username.trim().is_empty()
                    {
                        self.remembered_accounts =
                            crate::platform::account_store::clear_token_keep_username(
                                &self.remembered_accounts,
                                &self.auth_creator_ui.username,
                            );
                        let _ = crate::platform::account_store::save_remembered_accounts(
                            &self.remembered_accounts,
                        );
                    }
                }
                ServerMsg::PetFusionResult { .. } | ServerMsg::PetSkillUpgraded { .. } => {
                    self.pet_workbench.apply_server_event(msg);
                }
                ServerMsg::BattleStart(bsnap) | ServerMsg::BattleReconnect(bsnap) => {
                    if let Some(ref me) = self.self_char_cache {
                        if let Some(u) = bsnap
                            .units
                            .iter()
                            .find(|u| !u.is_pet && u.name == me.name)
                        {
                            self.battle_state.self_unit_ref = u.unit_ref;
                        } else {
                            self.battle_state.self_unit_ref = UnitRef {
                                side: BattleSide::TeamA,
                                slot: 0,
                            };
                        }
                        self.battle_state.sync_char_loadout(me);
                    }
                    self.battle_state.apply_server_msg(msg.clone());
                    self.battle_rail_ui.reset_for_new_battle();
                    self.rust_pet_panel_open = false;
                    self.rust_growth_panel_open = false;
                    self.rust_social_panel_open = false;
                    self.party_ui_state.open = false;
                    self.world_hud_ui.world_map_open = false;
                    self.in_battle = true;
                    self.dojo_state = None;
                    self.walk_path.clear();
                    self.walk_dest_marker = None;
                    self.wasd_dir = (0.0, 0.0);
                    self.is_walking = false;
                }
                ServerMsg::TurnResolution { .. } => {
                    self.battle_state.apply_server_msg(msg.clone());
                }
                ServerMsg::BattleEnd { .. } => {
                    // Keep battle viewport alive while final events finish playing & settlement banner shows!
                    self.battle_state.apply_server_msg(msg.clone());
                }
                ServerMsg::InventoryFeedback { inventory, .. } => {
                    if let Some(ref mut me) = self.self_char_cache {
                        me.inventory = inventory.clone();
                    }
                    self.item_ui.apply_server_msg(msg);
                }
                ServerMsg::MarketListings { .. } => {
                    self.item_ui.apply_server_msg(msg);
                }
                _ => {}
            }
        }
        if !auto_outbound.is_empty() {
            if let Some(ref mut tr) = self.transport {
                for m in &auto_outbound {
                    let _ = tr.send(m);
                }
            }
        }
        msgs
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {

    pub fn unlock_audio_on_gesture(&mut self) -> Result<(), JsValue> {
        let ctx = match &self.audio_ctx {
            Some(c) => c.clone(),
            None => {
                let c = AudioContext::new()?;
                self.audio_ctx = Some(c.clone());
                c
            }
        };
        let _ = ctx.resume()?;
        self.audio_unlock = AudioUnlockState::Unlocked;
        self.boot_info.audio_unlock = AudioUnlockState::Unlocked;
        Ok(())
    }

    pub fn play_worker_pcm(
        &self,
        interleaved_pcm: &Float32Array,
        loop_bgm: bool,
    ) -> Result<(), JsValue> {
        let ctx = self
            .audio_ctx
            .as_ref()
            .ok_or_else(|| JsValue::from_str("AudioContext locked: call unlock_audio_on_gesture first"))?;
        let raw = interleaved_pcm.to_vec();
        let frames = raw.len() / 2;
        if frames == 0 {
            return Ok(());
        }
        let abuf = ctx.create_buffer(2, frames as u32, AUDIO_SAMPLE_RATE as f32)?;
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for i in 0..frames {
            left.push(raw[i * 2]);
            right.push(raw[i * 2 + 1]);
        }
        abuf.copy_to_channel(&left, 0)?;
        abuf.copy_to_channel(&right, 1)?;
        let src = ctx.create_buffer_source()?;
        src.set_buffer(Some(&abuf));
        src.set_loop(loop_bgm);
        src.connect_with_audio_node(&ctx.destination())?;
        src.start()?;
        Ok(())
    }

}

impl WasmBrowserClient {
    fn sync_scene_state_from_char(&mut self, snap: &CharSnapshot) {
        self.scene_state.self_name = snap.name.clone();
        self.scene_state.self_guild_name = snap.guild_name.clone();
        self.scene_state.self_asset_id = if snap.hero_asset_id.is_empty() {
            "hero_plain_male".to_string()
        } else {
            snap.hero_asset_id.clone()
        };
        self.scene_state.self_potential_ignited = snap.equipment.iter().any(|e| e.equipped && e.potential_active);
        self.scene_state.self_equipped_appearances = snap
            .equipment
            .iter()
            .filter(|e| e.equipped && !e.appearance_id.is_empty())
            .map(|e| EquippedAppearanceEntry {
                slot: e.slot,
                appearance_id: e.appearance_id.clone(),
                grade: e.grade,
                burn_active: e.burn_active,
            })
            .collect();
        let use_app = !snap.sect_chosen || self.scene_state.self_asset_id.starts_with("hero_plain_");
        self.scene_state.self_appearance = if use_app { Some(snap.appearance.clone()) } else { None };
    }

    fn sync_peers_from_summaries(&mut self, entities: &[EntitySummary], self_id: Option<u64>) {
        self.peers.clear();
        for e in entities {
            if Some(e.char_id) != self_id {
                self.upsert_peer_summary(e);
            }
        }
    }

    fn upsert_peer_summary(&mut self, e: &EntitySummary) {
        let (twx, twz) = tile_to_world(e.pos_x as f32, e.pos_y as f32);
        let use_app = !e.sect_chosen || e.hero_asset_id.starts_with("hero_plain_");
        let app = if use_app { Some(e.appearance.clone()) } else { None };
        self.peers.insert(
            e.char_id,
            SmoothPeerActor {
                char_id: e.char_id,
                name: e.name.clone(),
                guild_name: e.guild_name.clone(),
                is_map_owner_guild: e.is_map_owner_guild,
                asset_id: e.hero_asset_id.clone(),
                equipped_appearances: e.equipped_appearances.clone(),
                appearance: app,
                wx: twx,
                wz: twz,
                target_wx: twx,
                target_wz: twz,
                yaw_deg: 0.0,
                is_walking: false,
                potential_ignited: e.has_potential_aura,
                in_battle: e.in_battle,
                party_id: e.party_id,
                is_party_leader: e.is_party_leader,
                party_follow_index: e.party_follow_index,
            },
        );
    }
}
