//! Immutable host-adapter Port/DTO contracts for `crates/xianguide`.
//!
//! Host crates (`game-server`, `game-client`, `xianmeng-cli`, `agent-fleet`) exchange
//! plain immutable values with `xianguide` pure functions, keeping all guide rules
//! decoupled from persistence, transport, and rendering.

use serde::{Deserialize, Serialize};

pub use game_data::GuideItemGrant;

use crate::state::GuideProgressState;

/// Lifecycle mode of a character's newbie guide journey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideMode {
    /// Active step-by-step onboarding for newly created wanderers (`sect_chosen == false`).
    Active,
    /// Non-intrusive corner handbook entry for legacy characters who already picked a sect.
    OptionalBanner,
    /// Veteran explicitly opted out; handbook & per-chapter replay remain available anytime.
    Skipped,
    /// Completed all 8 chapters including the 5v5 graduation trial & AI coach replay.
    Graduated,
}

/// Computed status of a single step within the DAG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Locked,
    Unlocked,
    CompletedUnclaimed,
    Claimed,
}

/// Normalized authoritative gameplay events fed from `game-server` domain adapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GuideDomainEvent {
    WorldHudExplored,
    SectSelected { class_id: String },
    TalentsAllocated { points_spent: u8 },
    EnteredMap { map_id: String },
    BattleCompleted { battle_kind: String, drill_id: Option<String>, won: bool },
    VigorEarned { delta: u32, total_vigor: u32 },
    LifeSkillLearned { profession: String },
    LifeCraftCompleted { profession: String, recipe_id: String },
    CommissionInteracted { action: String },
    EquipCrafted { appearance_id: String },
    EquipIdentified { slot: String, grade: String },
    EquipEquipped { slot: String },
    BoundItemSalvaged,
    GemSynthed { gem_kind: String, target_level: u8 },
    GemSocketed { gem_kind: String, level: u8 },
    EquipEnlightened { school: String },
    EquipBurnReviewed,
    MarketTryOnInspected,
    WildPetCaptured { map_id: String, grade: String },
    PetWashed,
    PetBookLearned { skill_id: String },
    PetFused { result_skill_count: u8 },
    PetLoadoutSet { slot_idx: u8 },
    ArtifactEquipped { artifact_id: String, slot_idx: u8 },
    ArtifactRecharged { slot_idx: u8, added_charges: u32 },
    BattleArtifactCast { artifact_id: String },
    BattleMedicineUsed { category: String, same_turn_count: u8 },
    PartyFormationAdjusted { effect_id: String },
    BattleMarkSet { mark_id: String },
    NpcTalked { npc_id: String, talked_today_count: u8 },
    NpcDialogueEventResolved { npc_id: String, event_kind: String, pk_duel: bool },
    NpcGifted { npc_id: String, new_affinity: u16 },
    NpcPartyInvited { npc_id: String, accepted: bool, affinity: u16 },
    ActivityProgressed { activity_id: String, progress_steps: u32, won: bool },
    GuildJoinedOrCreated { guild_id: u64 },
    GraduationBattleWon { battle_id: u64 },
    TipAcknowledged { step_id: String, dwell_ms: u64, hint_opened: bool },
    QuizPassed { quiz_id: String },
}

/// Structured audit log record emitted during a pure state transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideAuditEvent {
    pub step_id: String,
    pub event_kind: String,
    pub timestamp_ms: i64,
}

/// Pure output returned by [`crate::state::evaluate_domain_event`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideTransitionOutcome {
    pub next_state: GuideProgressState,
    pub pre_satisfied_steps: Vec<String>,
    pub newly_completed_steps: Vec<String>,
    pub unlocked_steps: Vec<String>,
    pub active_step_id: Option<String>,
    pub graduated_now: bool,
    pub audit_events: Vec<GuideAuditEvent>,
}

/// Pure output returned by [`crate::state::claim_step_reward`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideRewardOutcome {
    pub next_state: GuideProgressState,
    pub step_id: String,
    pub granted_items: Vec<GuideItemGrant>,
    pub granted_silver: u64,
    pub audit_event: GuideAuditEvent,
}

/// Pure output returned by [`crate::starter_kit::request_starter_kit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarterKitGrant {
    pub next_state: GuideProgressState,
    pub step_id: String,
    pub kit_id: String,
    pub items: Vec<GuideItemGrant>,
    pub silver: u64,
    pub is_recovery_replacement: bool,
}

/// Pure output returned by [`crate::quiz::submit_quiz_answer`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizEvalOutcome {
    pub next_state: GuideProgressState,
    pub step_id: String,
    pub quiz_id: String,
    pub correct: bool,
    pub explanation_zh: String,
    pub transition: Option<GuideTransitionOutcome>,
}
