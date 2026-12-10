//! Platform-neutral (Native + WASM) Login, 4-Class Preview, 2.5D World Roaming,
//! AOI Entity Tracking, and Safe/PVP Territory Conqueror Interaction State.

use std::collections::BTreeMap;

use game_data::{ClassId, GameData, Grade, MapSpec};
use shared_proto::{
    CharSnapshot, ClientMsg, EntitySummary, GameErrorCode, ServerMsg,
};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{find_walkable_path, MapData};

use crate::catalog::AssetCatalog;
use crate::render_core::{Camera25D, SceneDrawRequest};

/// High-level client screen flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientScreen {
    Login,
    ClassSelect,
    WorldRoaming,
    InBattle,
}

/// Read-only preview card displayed on the 4-Class Selection screen.
#[derive(Debug, Clone)]
pub struct ClassPreviewCard {
    pub class_id: ClassId,
    pub name: String,
    pub role_label: String,
    pub hero_asset_id: String,
    pub base_aptitude: u16,
    pub default_skill_rank: u8,
    pub bonus_route_points: u8,
    pub passive_name: String,
    pub passive_desc: String,
    /// All 6 core active skills unlocked immediately at Rank 1 (zero level grinding!).
    pub core_skills: Vec<(String, String, u32)>, // (name, description, mp_cost)
    /// Mutually exclusive / tactical route specialization branches (spent with fixed 6 points).
    pub route_branches: Vec<(String, String)>, // (name, description)
}

#[derive(Debug, Clone)]
pub struct LoginUiState {
    pub username: String,
    pub password: String,
    pub char_name: String,
    pub selected_class: ClassId,
    pub status_message: String,
    pub class_previews: Vec<ClassPreviewCard>,
}

/// Top HUD map & PVP territory banner state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneBannerState {
    pub map_id: String,
    pub map_name: String,
    pub is_pvp: bool,
    pub owner_guild_id: Option<u64>,
    pub owner_guild_name: Option<String>,
    pub self_is_owner: bool,
    /// e.g. `【安全区 · 天京仙城】` or `【开放 PVP · 苍莽剑冢 · 占领帮派：青龙盟】`
    pub banner_text: String,
    /// Procedural 9-Slice UI atlas key (`ui:badge_safe_zone.png` / `ui:badge_pvp_zone.png` / `ui:badge_guild_lord.png`).
    pub badge_atlas_key: &'static str,
}

/// Exact reason why the "发起切磋/PVP" button is disabled in the player interaction popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PvpBlockReason {
    SafeZoneNoPvp,
    SameGuildProtected,
    TargetIsMapOwnerProtected,
    TargetInBattle,
    SelfInBattle,
}

impl PvpBlockReason {
    pub fn to_error_code(self) -> GameErrorCode {
        match self {
            Self::SafeZoneNoPvp => GameErrorCode::SafeZoneNoPvp,
            Self::SameGuildProtected => GameErrorCode::SameGuildProtected,
            Self::TargetIsMapOwnerProtected => GameErrorCode::TargetIsMapOwnerProtected,
            Self::TargetInBattle | Self::SelfInBattle => GameErrorCode::TargetBusyInBattle,
        }
    }
}

/// Visual & interactive state of the "发起切磋/PVP" button when clicking another player on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PvpButtonState {
    Disabled {
        reason: PvpBlockReason,
        label: String,
        tooltip: String,
    },
    EnabledNormal {
        label: String,
        tooltip: String,
    },
    HighlightedConqueror {
        label: String,
        tooltip: String,
    },
}

impl PvpButtonState {
    pub fn is_enabled(&self) -> bool {
        !matches!(self, Self::Disabled { .. })
    }

    pub fn is_highlighted_conqueror(&self) -> bool {
        matches!(self, Self::HighlightedConqueror { .. })
    }

    pub fn tooltip(&self) -> &str {
        match self {
            Self::Disabled { tooltip, .. }
            | Self::EnabledNormal { tooltip, .. }
            | Self::HighlightedConqueror { tooltip, .. } => tooltip,
        }
    }
}

/// Context popup shown when clicking another player in AOI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerInteractionMenu {
    pub target_char_id: u64,
    pub target_name: String,
    pub target_class: ClassId,
    pub target_guild_id: Option<u64>,
    pub target_guild_name: Option<String>,
    pub is_target_map_owner: bool,
    pub has_potential_aura: bool,
    pub pvp_button: PvpButtonState,
    pub can_p2p_trade: bool,
}

/// Overhead nameplate & guild/overlord crown badge projected above heroes in 2.5D space.
#[derive(Debug, Clone)]
pub struct OverheadTag {
    pub char_id: u64,
    pub world_pos: [f32; 3],
    pub name: String,
    pub guild_badge: Option<String>,
    pub is_map_owner_lord: bool,
    pub has_potential_aura: bool,
    pub in_battle: bool,
    pub is_self: bool,
}

/// Directional WASD step input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasdDirection {
    Up,
    Down,
    Left,
    Right,
}

/// Interactive NPC or Portal located near the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearbyInteractable {
    pub kind: String, // "npc" | "portal" | "boss" | "guild_flag"
    pub label: String,
    pub grid_x: usize,
    pub grid_y: usize,
    pub target_map_id: Option<String>,
}

/// Pure-function UI parity evaluator matching server `evaluate_wild_pvp_challenge` 1:1.
pub fn evaluate_pvp_button_state(
    is_pvp_map: bool,
    owner_guild_id: Option<u64>,
    self_guild_id: Option<u64>,
    self_in_battle: bool,
    target: &EntitySummary,
) -> PvpButtonState {
    if !is_pvp_map {
        return PvpButtonState::Disabled {
            reason: PvpBlockReason::SafeZoneNoPvp,
            label: "发起切磋/PVP（安全区）".into(),
            tooltip: "当前处于安全区，禁止发起野外 PVP".into(),
        };
    }
    if self_in_battle {
        return PvpButtonState::Disabled {
            reason: PvpBlockReason::SelfInBattle,
            label: "发起切磋/PVP".into(),
            tooltip: "自身正在战斗中，无法再次发起 PVP".into(),
        };
    }
    if target.in_battle {
        return PvpButtonState::Disabled {
            reason: PvpBlockReason::TargetInBattle,
            label: "发起切磋/PVP（战斗中）".into(),
            tooltip: "目标玩家正在战斗中".into(),
        };
    }
    if self_guild_id.is_some() && self_guild_id == target.guild_id {
        return PvpButtonState::Disabled {
            reason: PvpBlockReason::SameGuildProtected,
            label: "同帮成员".into(),
            tooltip: "同帮派成员不可互相发起野外 PVP".into(),
        };
    }
    let self_is_owner = owner_guild_id.is_some() && self_guild_id == owner_guild_id;
    let target_is_owner =
        target.is_map_owner_guild || (owner_guild_id.is_some() && target.guild_id == owner_guild_id);

    if target_is_owner && !self_is_owner {
        return PvpButtonState::Disabled {
            reason: PvpBlockReason::TargetIsMapOwnerProtected,
            label: "发起切磋/PVP（领主保护）".into(),
            tooltip: "对方为本地图所属帮派，不可主动发起 PVP".into(),
        };
    }
    if self_is_owner && !target_is_owner {
        return PvpButtonState::HighlightedConqueror {
            label: "领主宣战 · 发起 PVP".into(),
            tooltip: "己方为本地图占领帮派，享有单向宣战清场特权".into(),
        };
    }
    PvpButtonState::EnabledNormal {
        label: "发起切磋/PVP".into(),
        tooltip: "开放 PVP 争夺区，可立即发起 10v10 切磋宣战".into(),
    }
}

/// Complete client-side Login, Class-Select, and 2.5D World Roaming / AOI / PVP controller.
pub struct WorldClientState {
    pub data: GameData,
    pub catalog: AssetCatalog,
    pub screen: ClientScreen,
    pub login: LoginUiState,
    pub session_token: Option<String>,
    pub self_char: Option<CharSnapshot>,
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
                status_message: "欢迎踏入《仙盟问道》· 四大职业默认 1 级全解锁 6 核心技 + 6 点道途专精".into(),
                class_previews,
            },
            session_token: None,
            self_char: None,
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

    /// Click-to-pathfind across the current 2.5D map walkability grid (`xianforge_core::find_walkable_path`).
    pub fn click_tile_to_move(&mut self, target_x: usize, target_y: usize) -> Option<ClientMsg> {
        let me = self.self_char.as_ref()?;
        let grid = self.current_map_grid.as_ref()?;
        let start = clamp_to_walkable(grid, me.pos_x as usize, me.pos_y as usize);
        let path = find_walkable_path(grid, start, (target_x, target_y))?;
        if path.len() < 2 {
            return None;
        }
        let next_step = path[1];
        self.facing_yaw_deg = yaw_between(start, next_step);
        self.active_path = path[1..].to_vec();
        Some(ClientMsg::MoveTo {
            x: next_step.0 as u16,
            y: next_step.1 as u16,
        })
    }

    /// Advance along the active click-to-move path by 1 tile (called on movement tick).
    pub fn step_active_path(&mut self) -> Option<ClientMsg> {
        if self.active_path.len() <= 1 {
            self.active_path.clear();
            return None;
        }
        let cur = self.active_path.remove(0);
        let next = self.active_path[0];
        self.facing_yaw_deg = yaw_between(cur, next);
        Some(ClientMsg::MoveTo {
            x: next.0 as u16,
            y: next.1 as u16,
        })
    }

    /// WASD directional single-step movement honoring the map's walkability grid.
    pub fn step_wasd(&mut self, dir: WasdDirection) -> Option<ClientMsg> {
        let me = self.self_char.as_ref()?;
        let grid = self.current_map_grid.as_ref()?;
        let (dx, dy): (isize, isize) = match dir {
            WasdDirection::Up => (0, -1),
            WasdDirection::Down => (0, 1),
            WasdDirection::Left => (-1, 0),
            WasdDirection::Right => (1, 0),
        };
        let nx = me.pos_x as isize + dx;
        let ny = me.pos_y as isize + dy;
        if nx < 0 || ny < 0 {
            return None;
        }
        let (ux, uy) = (nx as usize, ny as usize);
        if !grid.is_walkable(ux, uy) {
            return None;
        }
        self.active_path.clear();
        self.facing_yaw_deg = yaw_between((me.pos_x as usize, me.pos_y as usize), (ux, uy));
        Some(ClientMsg::MoveTo {
            x: ux as u16,
            y: uy as u16,
        })
    }

    /// List portals, NPCs, guild flags, and challenge bosses within `radius` tiles of the player.
    pub fn nearby_interactables(&self, radius: usize) -> Vec<NearbyInteractable> {
        let (Some(me), Some(grid)) = (self.self_char.as_ref(), self.current_map_grid.as_ref()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for mk in &grid.markers {
            if mk.kind == "spawn" {
                continue;
            }
            let dist = (me.pos_x as isize - mk.x as isize).unsigned_abs()
                + (me.pos_y as isize - mk.y as isize).unsigned_abs();
            if dist <= radius {
                let target_map_id = if mk.kind == "portal" && !mk.target_map.is_empty() {
                    self.data
                        .maps
                        .maps
                        .iter()
                        .find(|m| m.map_grid_id == mk.target_map)
                        .map(|m| m.id.clone())
                } else {
                    None
                };
                out.push(NearbyInteractable {
                    kind: mk.kind.clone(),
                    label: mk.label.clone(),
                    grid_x: mk.x,
                    grid_y: mk.y,
                    target_map_id,
                });
            }
        }
        out
    }

    /// Trigger portal transition if standing near a portal marker, or jump directly to any map ID.
    pub fn request_enter_map(&self, map_id: &str) -> Result<ClientMsg, String> {
        if self.data.map(map_id).is_none() {
            return Err(format!("Unknown map id '{map_id}'"));
        }
        Ok(ClientMsg::EnterMap {
            map_id: map_id.to_string(),
        })
    }

    /// Compute the top Safe/PVP + Territory Conqueror banner state.
    pub fn zone_banner(&self) -> ZoneBannerState {
        let map_name = self
            .data
            .map(&self.current_map_id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| self.current_map_id.clone());
        let self_guild = self.self_char.as_ref().and_then(|c| c.guild_id);
        let self_is_owner = self.owner_guild_id.is_some() && self_guild == self.owner_guild_id;

        if !self.is_pvp {
            ZoneBannerState {
                map_id: self.current_map_id.clone(),
                map_name: map_name.clone(),
                is_pvp: false,
                owner_guild_id: None,
                owner_guild_name: None,
                self_is_owner: false,
                banner_text: format!("【安全区 · {map_name}】"),
                badge_atlas_key: "ui:badge_safe_zone.png",
            }
        } else {
            let owner_str = self
                .owner_guild_name
                .as_deref()
                .unwrap_or("无主争夺区");
            let badge_atlas_key = if self_is_owner {
                "ui:badge_guild_lord.png"
            } else {
                "ui:badge_pvp_zone.png"
            };
            ZoneBannerState {
                map_id: self.current_map_id.clone(),
                map_name: map_name.clone(),
                is_pvp: true,
                owner_guild_id: self.owner_guild_id,
                owner_guild_name: self.owner_guild_name.clone(),
                self_is_owner,
                banner_text: format!("【开放 PVP · {map_name} · 占领帮派：{owner_str}】"),
                badge_atlas_key,
            }
        }
    }

    /// Click an AOI player to open their interaction popup (with exact One-Way PVP Conqueror feedback).
    pub fn click_player(&mut self, target_char_id: u64) -> Option<PlayerInteractionMenu> {
        let target = self.aoi_entities.get(&target_char_id)?.clone();
        self.selected_target_char_id = Some(target_char_id);
        Some(self.build_interaction_menu(&target))
    }

    pub fn active_interaction_menu(&self) -> Option<PlayerInteractionMenu> {
        let tid = self.selected_target_char_id?;
        let target = self.aoi_entities.get(&tid)?;
        Some(self.build_interaction_menu(target))
    }

    fn build_interaction_menu(&self, target: &EntitySummary) -> PlayerInteractionMenu {
        let self_guild_id = self.self_char.as_ref().and_then(|c| c.guild_id);
        let pvp_button = evaluate_pvp_button_state(
            self.is_pvp,
            self.owner_guild_id,
            self_guild_id,
            self.self_in_battle,
            target,
        );
        PlayerInteractionMenu {
            target_char_id: target.char_id,
            target_name: target.name.clone(),
            target_class: target.class_id,
            target_guild_id: target.guild_id,
            target_guild_name: target.guild_name.clone(),
            is_target_map_owner: target.is_map_owner_guild,
            has_potential_aura: target.has_potential_aura,
            pvp_button,
            can_p2p_trade: !self.self_in_battle && !target.in_battle,
        }
    }

    /// Attempt to press the "发起切磋/PVP" button; blocks locally with exact tooltip if disabled,
    /// or returns `ClientMsg::InitiatePvp` when allowed!
    pub fn try_initiate_pvp(&self, target_char_id: u64) -> Result<ClientMsg, (PvpBlockReason, String)> {
        let target = self.aoi_entities.get(&target_char_id).ok_or_else(|| {
            (
                PvpBlockReason::TargetInBattle,
                "目标玩家已离开视野".to_string(),
            )
        })?;
        let menu = self.build_interaction_menu(target);
        match menu.pvp_button {
            PvpButtonState::Disabled { reason, tooltip, .. } => Err((reason, tooltip)),
            PvpButtonState::EnabledNormal { .. } | PvpButtonState::HighlightedConqueror { .. } => {
                Ok(ClientMsg::InitiatePvp { target_char_id })
            }
        }
    }

    /// Overhead tags for self + all AOI players (name, `[帮派名]`, conqueror lord crown, potential aura).
    pub fn overhead_tags(&self) -> Vec<OverheadTag> {
        let mut tags = Vec::new();
        if let Some(me) = &self.self_char {
            let self_is_owner =
                self.owner_guild_id.is_some() && me.guild_id == self.owner_guild_id;
            tags.push(OverheadTag {
                char_id: me.char_id,
                world_pos: grid_to_world(me.pos_x as f32, me.pos_y as f32, 1.85),
                name: me.name.clone(),
                guild_badge: me.guild_name.as_ref().map(|g| {
                    if self_is_owner {
                        format!("👑 [{g}·领主]")
                    } else {
                        format!("[{g}]")
                    }
                }),
                is_map_owner_lord: self_is_owner,
                has_potential_aura: self.self_has_potential_aura(),
                in_battle: self.self_in_battle,
                is_self: true,
            });
        }
        for ent in self.aoi_entities.values() {
            let is_lord = ent.is_map_owner_guild
                || (self.owner_guild_id.is_some() && ent.guild_id == self.owner_guild_id);
            tags.push(OverheadTag {
                char_id: ent.char_id,
                world_pos: grid_to_world(ent.pos_x as f32, ent.pos_y as f32, 1.85),
                name: ent.name.clone(),
                guild_badge: ent.guild_name.as_ref().map(|g| {
                    if is_lord {
                        format!("👑 [{g}·领主]")
                    } else {
                        format!("[{g}]")
                    }
                }),
                is_map_owner_lord: is_lord,
                has_potential_aura: ent.has_potential_aura,
                in_battle: ent.in_battle,
                is_self: false,
            });
        }
        tags
    }

    /// Build live 2.5D GPU draw calls (`WgpuRenderer`) for Login/ClassSelect or WorldRoaming!
    pub fn build_25d_scene_draws(&self, time_sec: f32) -> (Camera25D, Vec<SceneDrawRequest>) {
        match self.screen {
            ClientScreen::Login | ClientScreen::ClassSelect => {
                let mut draws = Vec::with_capacity(5);
                let mut pav = SceneDrawRequest::new("scene_changan_pavilion", [0.0, 0.0, -3.2]);
                pav.scale = 1.4;
                draws.push(pav);

                let positions = [-2.4f32, -0.8, 0.8, 2.4];
                for (idx, preview) in self.login.class_previews.iter().enumerate() {
                    let selected = preview.class_id == self.login.selected_class;
                    let x = positions.get(idx).copied().unwrap_or(0.0);
                    let z = if selected { 0.9 } else { 0.2 };
                    let mut req = SceneDrawRequest::new(&preview.hero_asset_id, [x, 0.0, z]);
                    req.scale = if selected { 1.18 } else { 0.94 };
                    req.yaw_deg = if selected { (time_sec * 35.0).sin() * 24.0 } else { 0.0 };
                    req.anim_name = Some(if selected { "cast" } else { "idle" }.into());
                    req.time_sec = time_sec;
                    req.potential_ignited = selected;
                    req.grade_highlight = if selected { Some(Grade::S) } else { None };
                    draws.push(req);
                }

                let cam = Camera25D {
                    target: Vec3::new(0.0, 0.85, 0.0),
                    half_height: 3.1,
                    yaw_deg: 0.0,
                    pitch_deg: 25.0,
                    distance: 20.0,
                    outline_px: 1.25,
                };
                (cam, draws)
            }
            ClientScreen::WorldRoaming | ClientScreen::InBattle => {
                let (self_gx, self_gy) = self
                    .self_char
                    .as_ref()
                    .map(|c| (c.pos_x as f32, c.pos_y as f32))
                    .unwrap_or((10.0, 8.0));
                let self_world = grid_to_world(self_gx, self_gy, 0.0);
                let mut draws = Vec::new();

                // 1. Map landmarks, NPCs, portals, guild banners from active 2.5D MapData
                if let Some(grid) = &self.current_map_grid {
                    for prop in &grid.props {
                        if self.catalog.has_visual(&prop.asset_id) {
                            let wp = grid_to_world(prop.x as f32, prop.y as f32, 0.0);
                            let mut r = SceneDrawRequest::new(&prop.asset_id, wp);
                            r.scale = prop.scale;
                            r.time_sec = time_sec;
                            if prop.asset_id == "scene_guild_banner" && self.owner_guild_id.is_some() {
                                r.grade_highlight = Some(Grade::S);
                            }
                            draws.push(r);
                        }
                    }
                }

                // 2. Self hero
                if let Some(me) = &self.self_char {
                    let mut r = SceneDrawRequest::new(&me.hero_asset_id, self_world);
                    r.yaw_deg = self.facing_yaw_deg;
                    r.anim_name = Some(
                        if self.active_path.is_empty() { "idle" } else { "walk" }.into(),
                    );
                    r.time_sec = time_sec;
                    r.potential_ignited = self.self_has_potential_aura();
                    if self.owner_guild_id.is_some() && me.guild_id == self.owner_guild_id {
                        r.grade_highlight = Some(Grade::S);
                    }
                    draws.push(r);
                }

                // 3. All other AOI players on the same map
                for ent in self.aoi_entities.values() {
                    let wp = grid_to_world(ent.pos_x as f32, ent.pos_y as f32, 0.0);
                    let mut r = SceneDrawRequest::new(&ent.hero_asset_id, wp);
                    r.anim_name = Some(if ent.in_battle { "attack" } else { "idle" }.into());
                    r.time_sec = time_sec;
                    r.potential_ignited = ent.has_potential_aura;
                    if ent.is_map_owner_guild {
                        r.grade_highlight = Some(Grade::S);
                    } else if Some(ent.char_id) == self.selected_target_char_id {
                        r.grade_highlight = Some(Grade::A);
                    }
                    draws.push(r);
                }

                let cam = Camera25D {
                    target: Vec3::new(self_world[0], 0.85, self_world[2]),
                    half_height: 4.5,
                    yaw_deg: 0.0,
                    pitch_deg: 25.0,
                    distance: 22.0,
                    outline_px: 1.25,
                };
                (cam, draws)
            }
        }
    }
}

fn build_class_previews(data: &GameData) -> Vec<ClassPreviewCard> {
    data.classes
        .classes
        .iter()
        .map(|cls| {
            let core_skills = cls
                .skills
                .iter()
                .filter(|s| s.required_talent.is_none())
                .map(|s| (s.name.clone(), s.description.clone(), s.mp_cost))
                .collect();
            let route_branches = cls
                .talents
                .iter()
                .map(|t| (t.name.clone(), t.description.clone()))
                .collect();
            ClassPreviewCard {
                class_id: cls.id,
                name: cls.name.clone(),
                role_label: cls.role_label.clone(),
                hero_asset_id: cls.hero_asset_id.clone(),
                base_aptitude: data.classes.character_base_aptitude,
                default_skill_rank: data.classes.default_skill_rank,
                bonus_route_points: data.classes.bonus_skill_points,
                passive_name: cls.passive.name.clone(),
                passive_desc: cls.passive.description.clone(),
                core_skills,
                route_branches,
            }
        })
        .collect()
}

fn grid_to_world(gx: f32, gy: f32, y_height: f32) -> [f32; 3] {
    [(gx - 10.0) * 1.15, y_height, (gy - 8.0) * 1.15]
}

fn yaw_between(from: (usize, usize), to: (usize, usize)) -> f32 {
    let dx = to.0 as f32 - from.0 as f32;
    let dz = to.1 as f32 - from.1 as f32;
    dx.atan2(dz).to_degrees()
}

fn clamp_to_walkable(grid: &MapData, x: usize, y: usize) -> (usize, usize) {
    let cx = x.min(grid.width.saturating_sub(1));
    let cy = y.min(grid.height.saturating_sub(1));
    if grid.is_walkable(cx, cy) {
        return (cx, cy);
    }
    if let Some(sp) = grid.markers.iter().find(|m| m.kind == "spawn" && grid.is_walkable(m.x, m.y)) {
        return (sp.x, sp.y);
    }
    for yy in 0..grid.height {
        for xx in 0..grid.width {
            if grid.is_walkable(xx, yy) {
                return (xx, yy);
            }
        }
    }
    (0, 0)
}
