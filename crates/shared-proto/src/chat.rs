//! Shared wire protocol types for multi-channel MMO chat (`World` / `Party` / `Guild` / `Map`)
//! and structured `PartyRecruitCard` daily-task recruitment broadcasts shared by humans & agents.

use game_data::ClassId;
use serde::{Deserialize, Serialize};

use crate::party::PartyGoalTag;

/// Maximum Unicode character length accepted by the server for a single chat or recruit line.
pub const MAX_CHAT_MESSAGE_CHARS: usize = 120;

/// Minimum per-character cooldown (ms) between ordinary World-channel broadcasts.
pub const WORLD_CHAT_COOLDOWN_MS: i64 = 5_000;

/// Minimum per-character cooldown (ms) between structured World recruitment shouts.
pub const WORLD_RECRUIT_COOLDOWN_MS: i64 = 15_000;

/// Default lifetime (ms) of an active global recruitment listing before automatic expiration.
pub const DEFAULT_RECRUIT_TTL_MS: i64 = 180_000;

/// Network-routed MMO chat channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatChannelKind {
    /// Server-wide broadcast channel (rate-limited, carries optional `PartyRecruitCard`).
    World,
    /// Current party members only.
    Party,
    /// Current guild members only.
    Guild,
    /// Characters currently on the same map.
    Map,
}

/// Authoritative structured party recruitment card attached to World broadcasts & global finder.
/// Human clients render it as a clickable one-tap apply badge; agents consume it directly without
/// brittle regex scraping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyRecruitCard {
    pub party_id: u64,
    pub leader_char_id: u64,
    pub leader_name: String,
    pub leader_class: ClassId,
    pub map_id: String,
    pub goal_tag: PartyGoalTag,
    /// Validated `activities.toml` activity IDs planned for this squad run.
    pub activity_ids: Vec<String>,
    /// Optional preferred sect classes (empty = any sect welcome).
    pub needed_classes: Vec<ClassId>,
    pub min_members: u8,
    pub current_size: u8,
    pub max_size: u8,
    pub auto_approve: bool,
    pub expires_at_ms: i64,
}
