//! CLI subcommands & pure parsers for MMO multi-channel chat (`chat`),
//! daily activity quota inspection (`daily`), and party/world recruitment (`party`).

use clap::Subcommand;
use game_data::{ClassId, PartyEffectKind};
use shared_proto::{ChatChannelKind, PartyGoalTag};

use crate::cli::parse_class_id;

#[derive(Debug, Subcommand)]
pub enum ChatAction {
    /// Send a message to a server-routed chat channel (`world|party|guild|map`)
    Send {
        /// Target channel: `world`, `party`, `guild`, or `map`
        #[arg(long, default_value = "world")]
        channel: String,
        /// Message body (validated against server length & anti-spam rate limits)
        #[arg(long)]
        message: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DailyAction {
    /// Inspect remaining daily activity quotas, banked charges & party/solo readiness
    Status,
}

#[derive(Debug, Subcommand)]
pub enum PartyAction {
    /// Query current party snapshot, member positions & 5-effect assignments
    Status,
    /// List open parties on the current map
    List,
    /// Create a new 1..=5 member party (all slots default to Balanced)
    Create {
        #[arg(long, default_value = "free_roam")]
        goal: String,
        #[arg(long, default_value_t = false)]
        auto_approve: bool,
    },
    /// Broadcast a structured World-channel recruitment card (leader only, 15s cooldown)
    Recruit {
        /// Comma-separated `activities.toml` IDs (e.g. `five_peaks_purge,star_mansions`)
        #[arg(long)]
        activities: String,
        /// Optional comma-separated needed sect classes (e.g. `jishi,lingxu`)
        #[arg(long, default_value = "")]
        need_classes: String,
        /// Minimum member count desired before departing (`1..=5`)
        #[arg(long, default_value_t = 3)]
        min_members: u8,
        /// Optional natural Chinese shout line (empty -> server generates clean summary)
        #[arg(long, default_value = "")]
        message: String,
    },
    /// Query active server-wide World recruitment cards across all maps
    Search {
        /// Filter by planned `activities.toml` activity ID
        #[arg(long)]
        activity: Option<String>,
        /// Filter by `PartyGoalTag` (`daily_activities|five_peaks|star_mansion|hexagram_trial|...`)
        #[arg(long)]
        goal: Option<String>,
    },
    /// Invite a player by character ID (leader only)
    Invite {
        #[arg(long)]
        char_id: u64,
    },
    /// Accept an incoming party invitation
    Accept {
        #[arg(long)]
        party_id: u64,
    },
    /// Decline an incoming party invitation
    Decline {
        #[arg(long)]
        party_id: u64,
    },
    /// Apply to join an open party by party ID
    Apply {
        #[arg(long)]
        party_id: u64,
    },
    /// Approve or reject a pending application (leader only)
    Approve {
        #[arg(long)]
        char_id: u64,
        #[arg(long, default_value_t = false)]
        reject: bool,
    },
    /// Leave the current party
    Leave,
    /// Kick a member from the party (leader only)
    Kick {
        #[arg(long)]
        char_id: u64,
    },
    /// Transfer leadership to another member (leader only)
    Transfer {
        #[arg(long)]
        char_id: u64,
    },
    /// Disband the entire party (leader only)
    Disband,
    /// Step away ("暂离"): stop following leader while keeping slot
    Away,
    /// Return to following the leader ("归队", auto-transfers across maps if needed)
    Return,
    /// Move a member to any cell `(col 0..5, row 0..3)` (auto-swaps if occupied; leader only)
    SetPos {
        #[arg(long)]
        char_id: u64,
        #[arg(long)]
        col: u8,
        #[arg(long)]
        row: u8,
    },
    /// Assign one of the 5 balanced party effects to a hero member (leader only)
    SetEffect {
        #[arg(long)]
        char_id: u64,
        #[arg(long)]
        effect: String,
    },
    /// Apply the same party effect to all current party members (leader only)
    ApplyAllEffect {
        #[arg(long)]
        effect: String,
    },
    /// Apply a named `5×3` coordinate preset from `party_formation.toml` (leader only)
    ApplyPreset {
        #[arg(long)]
        preset: String,
    },
}

pub fn parse_chat_channel(s: &str) -> Result<ChatChannelKind, String> {
    match s.trim().to_lowercase().as_str() {
        "world" | "w" | "世界" => Ok(ChatChannelKind::World),
        "party" | "p" | "team" | "队伍" | "队" => Ok(ChatChannelKind::Party),
        "guild" | "g" | "帮派" | "帮" => Ok(ChatChannelKind::Guild),
        "map" | "m" | "local" | "地图" | "当前" => Ok(ChatChannelKind::Map),
        other => Err(format!(
            "unknown chat channel '{other}' (use world|party|guild|map)"
        )),
    }
}

pub fn parse_csv_strings(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn parse_class_csv(s: &str) -> Result<Vec<ClassId>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cls = parse_class_id(trimmed)?;
        if !out.contains(&cls) {
            out.push(cls);
        }
    }
    Ok(out)
}

pub fn parse_party_effect(s: &str) -> Result<PartyEffectKind, String> {
    match s.trim().to_lowercase().as_str() {
        "balanced" | "balance" | "均衡" => Ok(PartyEffectKind::Balanced),
        "offense" | "atk" | "输出" => Ok(PartyEffectKind::Offense),
        "damage_reduction" | "dr" | "def" | "减伤" => Ok(PartyEffectKind::DamageReduction),
        "speed" | "spd" | "速度" => Ok(PartyEffectKind::Speed),
        "vitality" | "vit" | "hp" | "血牛" => Ok(PartyEffectKind::Vitality),
        other => Err(format!(
            "unknown party effect '{other}' (use balanced|offense|damage_reduction|speed|vitality)"
        )),
    }
}

pub fn parse_party_goal(s: &str) -> Result<PartyGoalTag, String> {
    match s.trim().to_lowercase().as_str() {
        "free_roam" | "roam" => Ok(PartyGoalTag::FreeRoam),
        "daily_activities" | "daily" => Ok(PartyGoalTag::DailyActivities),
        "five_peaks" => Ok(PartyGoalTag::FivePeaks),
        "star_mansion" => Ok(PartyGoalTag::StarMansion),
        "hexagram_trial" | "hexagram" => Ok(PartyGoalTag::HexagramTrial),
        "guild_war" | "war" => Ok(PartyGoalTag::GuildWar),
        "wild_pvp" | "pvp" => Ok(PartyGoalTag::WildPvp),
        other => Err(format!(
            "unknown party goal '{other}' (use free_roam|daily_activities|five_peaks|star_mansion|hexagram_trial|guild_war|wild_pvp)"
        )),
    }
}
