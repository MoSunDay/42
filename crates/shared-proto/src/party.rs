//! Shared wire protocol types for the 5-member Party, Leader Trail Follow & Free Formation system.

use game_data::ClassId;
pub use game_data::{FormationPos, PartyEffectKind};
use serde::{Deserialize, Serialize};

/// Member runtime follow status within a 1..=5 player party.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyMemberStatus {
    /// Party leader driving world movement, map transfers, formation & activity launches.
    Leader,
    /// Actively following the leader's trail; moves, changes maps, and enters battles with leader.
    Following,
    /// Temporarily away ("暂离"): keeps party slot & formation slot, free to roam/trade solo.
    Away,
    /// Disconnected within grace window; AI takes over if inside battle.
    Offline,
}

/// Optional recruitment goal tag displayed in the nearby-party finder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyGoalTag {
    #[default]
    FreeRoam,
    DailyActivities,
    FivePeaks,
    StarMansion,
    HexagramTrial,
    GuildWar,
    WildPvp,
}

/// Per-member snapshot inside `PartySnapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyMemberView {
    pub char_id: u64,
    /// Ordered member slot index (`0..5`, leader typically `0`).
    pub slot_idx: u8,
    pub name: String,
    pub class_id: ClassId,
    pub hero_asset_id: String,
    pub guild_id: Option<u64>,
    pub guild_name: Option<String>,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub status: PartyMemberStatus,
    pub formation_pos: FormationPos,
    pub effect: PartyEffectKind,
    pub in_battle: bool,
    /// `true` when this party slot is occupied by a recruited humanized NPC companion.
    #[serde(default)]
    pub is_npc: bool,
    /// Canonical `npc_*` identifier from `game-data` when `is_npc == true`.
    #[serde(default)]
    pub npc_id: Option<String>,
    /// Concrete TianGan rating label aligned to the player (e.g. `"丙"`, `"乙"`, `"甲+"`).
    #[serde(default)]
    pub rating_label: String,
    /// Fixed summon spirit-beast name when `is_npc == true`.
    #[serde(default)]
    pub pet_name: Option<String>,
    /// Fixed summon spirit-beast archetype ID when `is_npc == true`.
    #[serde(default)]
    pub pet_archetype_id: Option<String>,
    /// Current friendship affinity with the party leader (`0..=1000`).
    #[serde(default)]
    pub affinity: u16,
}

/// Outgoing invitation delivered to an invited player via `ServerMsg::PartyInviteReceived`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyInviteView {
    pub party_id: u64,
    pub leader_char_id: u64,
    pub leader_name: String,
    pub goal_tag: PartyGoalTag,
    pub member_count: u8,
    pub max_size: u8,
}

/// Pending join application visible to the party leader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyApplicationView {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    pub guild_name: Option<String>,
    pub requested_at_ms: i64,
}

/// Lightweight public listing item returned by `PartyCommand::ListNearby`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartySummaryView {
    pub party_id: u64,
    pub leader_char_id: u64,
    pub leader_name: String,
    pub leader_class: ClassId,
    pub map_id: String,
    pub goal_tag: PartyGoalTag,
    pub auto_approve: bool,
    pub member_count: u8,
    pub max_size: u8,
    pub in_battle: bool,
}

/// Authoritative full party state broadcast whenever membership, status, or formation changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartySnapshot {
    pub party_id: u64,
    pub leader_char_id: u64,
    pub goal_tag: PartyGoalTag,
    pub auto_approve: bool,
    pub in_battle: bool,
    pub members: Vec<PartyMemberView>,
    pub pending_applications: Vec<PartyApplicationView>,
}

/// Client-to-server party management & free-formation commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartyCommand {
    /// Create a new 1..=5 player party (caller becomes leader; defaults all slots to `Balanced`).
    Create {
        goal_tag: PartyGoalTag,
        auto_approve: bool,
    },
    /// Update recruitment goal tag or auto-approve policy (leader only).
    UpdateSettings {
        goal_tag: PartyGoalTag,
        auto_approve: bool,
    },
    /// Query current party snapshot.
    Query,
    /// List open parties on the current map (or nearby recruitment board).
    ListNearby,
    /// Invite a player by `char_id` (leader only).
    Invite { target_char_id: u64 },
    /// Accept or decline an incoming party invite.
    RespondInvite { party_id: u64, accept: bool },
    /// Apply to join an existing party.
    Apply { party_id: u64 },
    /// Approve or reject a pending application (leader only).
    ApproveApplication { char_id: u64, accept: bool },
    /// Leave the current party.
    Leave,
    /// Kick a member from the party (leader only, blocked during battle).
    Kick { char_id: u64 },
    /// Transfer leadership to another online member (leader only).
    TransferLeader { target_char_id: u64 },
    /// Disband the entire party (leader only, blocked during battle).
    Disband,
    /// Temporarily step away ("暂离"): stop following leader while keeping slot.
    SetAway,
    /// Return to following the leader ("归队", auto-transfers across maps if needed).
    ReturnToParty,
    /// Move a member to any valid `(col, row)` in `5×3` (auto-swaps if occupied; leader only).
    SetMemberPosition {
        member_char_id: u64,
        pos: FormationPos,
    },
    /// Assign any of the 5 balanced party effects to a member (duplicates allowed; leader only).
    SetMemberEffect {
        member_char_id: u64,
        effect: PartyEffectKind,
    },
    /// One-click apply the same party effect to all current members (leader only).
    ApplyEffectToAll { effect: PartyEffectKind },
    /// One-click apply a named `5×3` coordinate preset from `party_formation.toml` (leader only).
    ApplyFormationPreset { preset_id: String },
    /// Broadcast a validated structured recruitment card on the server-wide World channel (leader only).
    PostWorldRecruit {
        activity_ids: Vec<String>,
        needed_classes: Vec<ClassId>,
        min_members: u8,
        message: String,
    },
    /// Query all active server-wide daily/activity recruitment cards across maps.
    ListGlobalRecruits {
        activity_id: Option<String>,
        goal_tag: Option<PartyGoalTag>,
    },
}
