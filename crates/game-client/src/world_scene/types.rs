//! Pure value types, enums & PVP button parity evaluator for 2.5D world scenes.

use game_data::ClassId;
use shared_proto::{EntitySummary, GameErrorCode};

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
    pub target_party_id: Option<u64>,
    pub is_target_map_owner: bool,
    pub has_potential_aura: bool,
    pub pvp_button: PvpButtonState,
    pub can_p2p_trade: bool,
    pub can_invite_party: bool,
    pub can_apply_party: bool,
}

/// Overhead nameplate & guild/overlord/party crown badge projected above heroes in 2.5D space.
#[derive(Debug, Clone)]
pub struct OverheadTag {
    pub char_id: u64,
    pub world_pos: [f32; 3],
    pub name: String,
    pub guild_badge: Option<String>,
    pub party_badge: Option<String>,
    pub is_party_leader: bool,
    pub party_follow_index: Option<u8>,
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

