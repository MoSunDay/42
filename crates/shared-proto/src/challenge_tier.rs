//! Wire protocol types for the XianTier unified dialogue-challenge star difficulty & reward system.
//!
//! Covers NPC dialogue star-offer previews (`1★ 戊-` .. `7★ 甲+`), unified challenge launch with
//! explicit `ChallengeStar`, persisted per-challenge star clear records, in-battle star metadata,
//! and first-clear high-star milestone notifications.

use game_data::{ChallengeStar, DialogueChallengeKind};
use serde::{Deserialize, Serialize};

/// Single selectable star tier preview inside an NPC challenge dialogue modal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeStarOptionView {
    pub star: ChallengeStar,
    pub tiangan_label: String,
    pub label: String,
    pub equip_summary: String,
    pub gem_level: u8,
    pub gem_summary: String,
    pub burn_active: bool,
    pub potential_active: bool,
    pub pet_summary: String,
    pub artifact_slots: u8,
    pub silver_mult_bps: u32,
    pub material_qty_mult_bps: u32,
    pub extra_roll_summary: String,
    pub rare_treasure_mult_bps: u32,
    pub vigor_mult_bps: u32,
    pub recommended_power_hint: String,
    pub unlocked: bool,
    pub cleared_before: bool,
}

/// Authoritative server-generated dialogue quote returned when a player opens any challenge NPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeDialogueOfferView {
    pub kind: DialogueChallengeKind,
    pub npc_name: String,
    pub dialogue_greeting: String,
    pub map_id: String,
    #[serde(default)]
    pub spawn_id: Option<u64>,
    #[serde(default)]
    pub floor: Option<u8>,
    pub default_star: ChallengeStar,
    pub recommended_star: ChallengeStar,
    #[serde(default)]
    pub highest_cleared_star: Option<ChallengeStar>,
    pub first_clear_stars_mask: u8,
    pub remaining_daily_quota: u16,
    pub daily_limit: u16,
    pub multi_stage_lock: bool,
    pub options: Vec<ChallengeStarOptionView>,
}

/// Character's persisted star progression record for one dialogue challenge kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeStarRecordView {
    pub kind: DialogueChallengeKind,
    #[serde(default)]
    pub highest_cleared_star: Option<ChallengeStar>,
    pub first_clear_stars_mask: u8,
    pub total_clears: u32,
    #[serde(default)]
    pub fastest_turns_highest: Option<u16>,
}

/// Client -> Server commands for unified NPC dialogue star selection & challenge launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChallengeTierCommand {
    /// Open any challenge NPC dialogue and request authoritative `1★ 戊-` .. `7★ 甲+` offer & preview.
    OpenDialogue {
        kind: DialogueChallengeKind,
        map_id: String,
        #[serde(default)]
        spawn_id: Option<u64>,
        #[serde(default)]
        floor: Option<u8>,
    },
    /// Launch any registered dialogue challenge with an explicit selected `ChallengeStar`.
    StartChallenge {
        kind: DialogueChallengeKind,
        #[serde(default)]
        star: Option<ChallengeStar>,
        map_id: String,
        #[serde(default)]
        spawn_id: Option<u64>,
        #[serde(default)]
        floor: Option<u8>,
        /// `true` launches real-time interactive turn-based battle; `false` runs instant/instance flow.
        #[serde(default)]
        interactive: bool,
    },
    /// Query character's persisted highest cleared star & first-clear milestone masks across all challenges.
    QueryStarRecords,
}

/// Server -> Client events for unified dialogue star selection, active battle badges & milestones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChallengeTierServerEvent {
    /// Full authoritative NPC dialogue offer with all selectable star options & reward multipliers.
    DialogueOffer(Box<ChallengeDialogueOfferView>),
    /// Persisted star progression records across all 7 dialogue challenges.
    StarRecords {
        records: Vec<ChallengeStarRecordView>,
    },
    /// Sent alongside `BattleStart` / `BattleReconnect` to bind a live battle HUD to its star tier.
    BattleTierAssigned {
        battle_id: u64,
        kind: DialogueChallengeKind,
        star: ChallengeStar,
        tiangan_label: String,
        equip_summary: String,
        gem_level: u8,
        burn_active: bool,
        pet_summary: String,
        silver_mult_bps: u32,
        material_qty_mult_bps: u32,
        extra_roll_summary: String,
    },
    /// Emitted once when a character achieves their first clear of a high star (`6★ 甲` / `7★ 甲+`).
    FirstClearMilestone {
        kind: DialogueChallengeKind,
        star: ChallengeStar,
        title_banner: String,
        bonus_summary: Vec<String>,
    },
}
