//! Platform-neutral (Native + WASM) Login, 4-Class Preview, 2.5D World Roaming,
//! AOI Entity Tracking, and Safe/PVP Territory Conqueror Interaction State.

mod draws;
mod navigation;
mod types;

pub use types::*;

use std::collections::BTreeMap;

use game_data::{ClassId, GameData, MapSpec};
use shared_proto::{
    CharSnapshot, ClientMsg, EntitySummary, GameErrorCode, PartyMemberStatus, PartySnapshot,
    ServerMsg,
};
use xianforge_core::MapData;

use crate::catalog::AssetCatalog;
use draws::build_class_previews;

/// Complete client-side Login, Class-Select, and 2.5D World Roaming / AOI / PVP controller.
pub struct WorldClientState {
    pub data: GameData,
    pub catalog: AssetCatalog,
    pub screen: ClientScreen,
    pub login: LoginUiState,
    pub session_token: Option<String>,
    pub self_char: Option<CharSnapshot>,
    pub self_party: Option<PartySnapshot>,
    pub self_in_battle: bool,
    pub current_map_id: String,
    pub current_map_grid: Option<MapData>,
    pub is_pvp: bool,
    pub owner_guild_id: Option<u64>,
    pub owner_guild_name: Option<String>,
    pub aoi_entities: BTreeMap<u64, EntitySummary>,
    pub active_path: Vec<(usize, usize)>,
    pub facing_yaw_deg: f32,
    pub selected_target_char_id: Option<u64>,
    pub active_bgm_id: Option<String>,
    pub last_error: Option<(GameErrorCode, String)>,
    pub notice_log: Vec<String>,
}

impl WorldClientState {
    pub fn new(data: GameData, catalog: AssetCatalog) -> Self {
        let class_previews = build_class_previews(&data);
        Self {
            data,
            catalog,
            screen: ClientScreen::Login,
            login: LoginUiState {
                username: String::new(),
                password: String::new(),
                char_name: String::new(),
                selected_class: ClassId::Tianjian,
                status_message: "欢迎踏入《仙盟斩道》· 四大职业默认 1 级全解锁 6 核心技 + 6 点道途专精".into(),
                class_previews,
            },
            session_token: None,
            self_char: None,
            self_party: None,
            self_in_battle: false,
            current_map_id: "M01".to_string(),
            current_map_grid: None,
            is_pvp: false,
            owner_guild_id: None,
            owner_guild_name: None,
            aoi_entities: BTreeMap::new(),
            active_path: Vec::new(),
            facing_yaw_deg: 0.0,
            selected_target_char_id: None,
            active_bgm_id: Some("bgm_changan_city".to_string()),
            last_error: None,
            notice_log: Vec::new(),
        }
    }

    pub fn build_register_msg(&self) -> ClientMsg {
        ClientMsg::Register {
            username: self.login.username.trim().to_string(),
            password: self.login.password.clone(),
        }
    }

    pub fn build_login_msg(&self) -> ClientMsg {
        ClientMsg::Login {
            username: self.login.username.trim().to_string(),
            password: self.login.password.clone(),
        }
    }

    pub fn build_create_char_msg(&self) -> ClientMsg {
        ClientMsg::CreateChar {
            name: self.login.char_name.trim().to_string(),
            class_id: self.login.selected_class,
        }
    }

    pub fn select_class(&mut self, class_id: ClassId) {
        self.login.selected_class = class_id;
    }

    pub fn self_char_id(&self) -> Option<u64> {
        self.self_char.as_ref().map(|c| c.char_id)
    }

    /// True when the local character is an actively following non-leader party member
    /// whose movement is driven by the leader's snake trail.
    pub fn is_following_party_leader(&self) -> bool {
        let (Some(me), Some(party)) = (self.self_char_id(), self.self_party.as_ref()) else {
            return false;
        };
        if party.leader_char_id == me {
            return false;
        }
        party
            .members
            .iter()
            .find(|m| m.char_id == me)
            .is_some_and(|m| m.status == PartyMemberStatus::Following)
    }

    pub fn self_has_potential_aura(&self) -> bool {
        self.self_char
            .as_ref()
            .is_some_and(|c| c.equipment.iter().any(|e| e.equipped && e.potential_active))
    }

    pub fn current_map_spec(&self) -> Option<&MapSpec> {
        self.data.map(&self.current_map_id)
    }

    /// Apply any incoming authoritative `ServerMsg` from `/ws` and sync screen, AOI, map grid, and BGM.
    pub fn apply_server_msg(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::LoginOk {
                session_token,
                has_char,
            } => {
                self.session_token = Some(session_token);
                self.last_error = None;
                self.screen = if has_char {
                    ClientScreen::WorldRoaming
                } else {
                    ClientScreen::ClassSelect
                };
                self.login.status_message = if has_char {
                    "登录成功，正在同步角色与世界视野…".into()
                } else {
                    "登录成功！请选择四大职业创建角色（核心技能默认全解锁，零练级负担）".into()
                };
            }
            ServerMsg::CharSnapshot(snap) => {
                let map_id = snap.map_id.clone();
                self.self_char = Some(*snap);
                if self.screen != ClientScreen::InBattle {
                    self.screen = ClientScreen::WorldRoaming;
                }
                if self.current_map_grid.is_none() || self.current_map_id != map_id {
                    self.load_local_map_grid(&map_id);
                }
            }
            ServerMsg::MapEntered {
                map_id,
                is_pvp,
                owner_guild_id,
                owner_guild_name,
                entities,
            } => {
                self.current_map_id = map_id.clone();
                self.is_pvp = is_pvp;
                self.owner_guild_id = owner_guild_id;
                self.owner_guild_name = owner_guild_name;
                self.selected_target_char_id = None;
                self.active_path.clear();
                self.aoi_entities.clear();
                for e in entities {
                    if Some(e.char_id) == self.self_char_id() {
                        if let Some(ref mut me) = self.self_char {
                            me.map_id = map_id.clone();
                            me.pos_x = e.pos_x;
                            me.pos_y = e.pos_y;
                        }
                    } else {
                        self.aoi_entities.insert(e.char_id, e);
                    }
                }
                self.load_local_map_grid(&map_id);
                if self.screen != ClientScreen::InBattle {
                    self.screen = ClientScreen::WorldRoaming;
                }
            }
            ServerMsg::AoiSync {
                map_id,
                entered,
                moved,
                left,
            } => {
                if map_id != self.current_map_id {
                    return;
                }
                for e in entered {
                    if Some(e.char_id) == self.self_char_id() {
                        if let Some(ref mut me) = self.self_char {
                            me.pos_x = e.pos_x;
                            me.pos_y = e.pos_y;
                        }
                    } else {
                        self.aoi_entities.insert(e.char_id, e);
                    }
                }
                for (cid, x, y) in moved {
                    if Some(cid) == self.self_char_id() {
                        if let Some(ref mut me) = self.self_char {
                            me.pos_x = x;
                            me.pos_y = y;
                        }
                    } else if let Some(ent) = self.aoi_entities.get_mut(&cid) {
                        ent.pos_x = x;
                        ent.pos_y = y;
                    }
                }
                for cid in left {
                    self.aoi_entities.remove(&cid);
                    if self.selected_target_char_id == Some(cid) {
                        self.selected_target_char_id = None;
                    }
                }
            }
            ServerMsg::BattleStart(_) | ServerMsg::BattleReconnect(_) => {
                self.self_in_battle = true;
                self.screen = ClientScreen::InBattle;
                self.active_bgm_id = Some("bgm_guild_war_battle".to_string());
            }
            ServerMsg::BattleEnd { .. } => {
                self.self_in_battle = false;
                self.screen = ClientScreen::WorldRoaming;
                if let Some(ms) = self.data.map(&self.current_map_id) {
                    self.active_bgm_id = Some(ms.bgm_asset_id.clone());
                }
            }
            ServerMsg::Error { code, message } => {
                self.notice_log.push(format!("[{code:?}] {message}"));
                self.last_error = Some((code, message));
            }
            ServerMsg::GuildSnapshot(g) => {
                if let Some(ref mut me) = self.self_char {
                    me.guild_id = Some(g.guild_id);
                    me.guild_name = Some(g.name);
                }
            }
            ServerMsg::PartySnapshot(snap) => {
                self.self_party = snap;
                if self.is_following_party_leader() {
                    self.active_path.clear();
                }
            }
            ServerMsg::PartyEventNotice { message } => {
                self.notice_log.push(message);
            }
            _ => {}
        }
    }

    fn load_local_map_grid(&mut self, map_id: &str) {
        if let Some(spec) = self.data.map(map_id) {
            self.active_bgm_id = Some(spec.bgm_asset_id.clone());
            self.is_pvp = spec.is_pvp;
            if let Ok(grid) = self.catalog.load_map(&spec.map_grid_id) {
                self.current_map_grid = Some(grid);
            }
        }
    }

}
