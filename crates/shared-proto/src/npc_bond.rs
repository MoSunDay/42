//! Shared binary wire protocol for XianBond (humanized NPC bonds, daily 10-NPC social dialogue,
//! random dialogue events including PK duels, and affinity-driven NPC party recruitment).
//!
//! Included in `PROTOCOL_SCHEMA_HASH` by `build.rs` so server, clients, and CLI remain in lockstep.

use game_data::{ChallengeStar, ClassId, NpcPersonality};
use serde::{Deserialize, Serialize};

use crate::appearance::HeroAppearance;
use crate::party::PartySnapshot;
use crate::types::EquippedAppearanceEntry;

/// Per-NPC relationship & live aligned rating summary returned inside `RosterSync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcBondSummaryView {
    pub npc_id: String,
    pub name: String,
    pub title: String,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub class_id: ClassId,
    pub personality: NpcPersonality,
    pub affinity: u16,
    pub stage_label: String,
    pub invite_probability_pct: u8,
    pub talked_today: bool,
    pub gifted_today: bool,
    pub in_player_party: bool,
    pub rating_label: String,
    pub pet_archetype_id: String,
    pub pet_name: String,
    pub pet_rating_label: String,
    pub pk_wins: u32,
    pub pk_losses: u32,
    pub party_battles: u32,
}

/// Interactive choice button attached to a dialogue random event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcEventChoiceView {
    pub choice_idx: u8,
    pub label: String,
}

/// Active dialogue random event awaiting player response (e.g. PK challenge / Dao riddle / gift).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcRandomEventView {
    pub event_id: u64,
    pub npc_id: String,
    /// `"pk_challenge" | "dao_riddle" | "gift_exchange" | "secret_rumor" | "quiet_chat"`.
    pub event_kind: String,
    pub title: String,
    pub prompt: String,
    pub choices: Vec<NpcEventChoiceView>,
    pub resolved: bool,
}

/// Complete profile & live bond detail for one humanized NPC modal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcDetailView {
    pub summary: NpcBondSummaryView,
    pub bio: String,
    pub greeting: String,
    pub appearance: HeroAppearance,
    pub equipped_appearances: Vec<EquippedAppearanceEntry>,
    pub aligned_star: ChallengeStar,
    pub talked_today_count: u8,
    pub daily_talk_limit: u8,
    pub pending_event: Option<NpcRandomEventView>,
}

/// Client-to-server humanized NPC bond, daily dialogue, random event & party recruitment commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NpcBondClientMsg {
    /// Query full humanized NPC roster, daily talk counter (`X/10`), and aligned rating.
    QueryRoster,
    /// Inspect one NPC's detailed profile, fixed appearance/pet, affinity, and pending event.
    InspectNpc { npc_id: String },
    /// Engage in social dialogue with `npc_id` (counts toward 10 distinct NPCs/day, rolls random event).
    TalkNpc { npc_id: String },
    /// Respond to a rolled dialogue random event (accept/decline PK, answer riddle, claim gift).
    RespondDialogueEvent { event_id: u64, choice_idx: u8 },
    /// Invite `npc_id` to join the player's party (accepted/declined based on affinity).
    InviteNpcToParty { npc_id: String },
    /// Dismiss `npc_id` from the player's current party.
    DismissNpcFromParty { npc_id: String },
    /// Offer a friendly spirit-tea gift (100 silver, once per NPC per day) to raise affinity.
    GiftNpc { npc_id: String },
}

/// Server-to-client authoritative XianBond state sync & event outcomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NpcBondServerMsg {
    RosterSync {
        day_key: u32,
        talked_today_count: u8,
        daily_talk_limit: u8,
        talked_npc_ids: Vec<String>,
        player_aligned_star: ChallengeStar,
        player_rating_label: String,
        player_pet_rating_label: String,
        bonds: Vec<NpcBondSummaryView>,
    },
    NpcDetail(Box<NpcDetailView>),
    TalkOutcome {
        npc_id: String,
        dialogue_line: String,
        affinity_delta: i16,
        new_affinity: u16,
        stage_label: String,
        talked_today_count: u8,
        daily_talk_limit: u8,
        already_talked_today: bool,
        limit_reached: bool,
        event: Option<NpcRandomEventView>,
    },
    EventResolved {
        event_id: u64,
        npc_id: String,
        outcome_text: String,
        affinity_delta: i16,
        new_affinity: u16,
        stage_label: String,
        rewards_summary: Vec<String>,
        battle_started: bool,
    },
    InviteOutcome {
        npc_id: String,
        accepted: bool,
        probability_pct: u8,
        reply_line: String,
        hint_text: String,
        party_snapshot: Option<PartySnapshot>,
    },
}
