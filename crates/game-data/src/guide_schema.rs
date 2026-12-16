//! Declarative schema for `newbie_guide.toml` and modular chapter files (`newbie_guide/*.toml`).
//!
//! Pure immutable data definitions shared as a single source of truth across `game-data`,
//! `xianguide`, `game-server`, `game-client`, and `xianmeng-cli`.

use serde::{Deserialize, Serialize};

/// Item grant emitted by guide step rewards or bound anti-soft-lock starter kits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideItemGrant {
    pub item_def_id: String,
    pub count: u32,
    /// Hard anti-arbitrage flag: all starter-kit items MUST be `bound == true`.
    pub bound: bool,
}

/// Root declarative configuration loaded from `newbie_guide.toml` + `newbie_guide/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewbieGuideConfig {
    pub schema_version: u32,
    pub chapters: Vec<GuideChapterSpec>,
    #[serde(default)]
    pub steps: Vec<GuideStepSpec>,
    #[serde(default)]
    pub starter_kits: Vec<StarterKitSpec>,
}

/// Modular chapter steps fragment (`data/newbie_guide/ch*.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideStepsFile {
    pub steps: Vec<GuideStepSpec>,
}

/// One of the 8 onboarding chapters grouping related gameplay systems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideChapterSpec {
    pub id: String,
    pub order: u32,
    pub title: String,
    pub summary_zh: String,
}

/// One atomic interactive step within the newbie guide DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideStepSpec {
    pub id: String,
    pub chapter_id: String,
    pub order: u32,
    #[serde(default)]
    pub prereq_step_ids: Vec<String>,
    pub title: String,
    pub objective_zh: String,
    pub why_it_matters_zh: String,
    pub ui_anchor_id: String,
    #[serde(default)]
    pub quick_jump_target: Option<String>,
    /// All predicates in this list must be satisfied (AND semantics) to complete the step.
    pub predicates: Vec<CompletionPredicate>,
    #[serde(default)]
    pub starter_kit_id: Option<String>,
    #[serde(default)]
    pub reward_silver: u64,
    #[serde(default)]
    pub reward_items: Vec<GuideItemGrant>,
    #[serde(default)]
    pub quiz_card: Option<QuizCardSpec>,
    #[serde(default)]
    pub ai_knowledge_triples: Vec<KnowledgeTripleSpec>,
    #[serde(default)]
    pub referenced_map_ids: Vec<String>,
    #[serde(default)]
    pub referenced_class_ids: Vec<String>,
    #[serde(default)]
    pub referenced_activity_ids: Vec<String>,
    #[serde(default)]
    pub referenced_artifact_ids: Vec<String>,
    #[serde(default)]
    pub referenced_enlightenment_schools: Vec<String>,
    #[serde(default)]
    pub referenced_formation_effects: Vec<String>,
    #[serde(default)]
    pub referenced_npc_ids: Vec<String>,
}

/// Declarative predicate matching authoritative gameplay events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompletionPredicate {
    WorldHudExplored,
    SectSelected,
    TalentsAllocated { min_points: u8 },
    EnteredMap { map_id: String },
    BattleWon { battle_kind: Option<String>, drill_id: Option<String> },
    VigorEarned { min_delta: u32 },
    LifeSkillLearned,
    LifeCraftCompleted,
    CommissionInteracted,
    EquipCrafted,
    EquipIdentified,
    EquipEquipped,
    BoundItemSalvaged,
    GemSynthed,
    GemSocketed,
    EquipEnlightened,
    EquipBurnReviewed,
    MarketTryOnInspected,
    WildPetCaptured { map_id: Option<String> },
    PetWashed,
    PetBookLearned,
    PetFused,
    PetLoadoutSet,
    ArtifactEquipped,
    ArtifactRecharged,
    BattleArtifactCast,
    BattleMedicineUsed { min_same_turn: u8 },
    PartyFormationAdjusted,
    BattleMarkSet,
    NpcTalked,
    NpcDialogueEventResolved,
    NpcGifted,
    NpcPartyInvited { #[serde(default)] require_accepted: bool },
    ActivityProgressed { activity_id: String, min_steps: u32, require_win: bool },
    GuildJoinedOrCreated,
    GraduationBattleWon,
    TipAcknowledged { step_id: String },
    QuizPassed { quiz_id: String },
}

/// Counterfactual comprehension quiz embedded in high-stakes or conceptual steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizCardSpec {
    pub quiz_id: String,
    pub question_zh: String,
    pub counterfactual_prompt_zh: String,
    pub options_zh: Vec<String>,
    pub correct_option_idx: usize,
    pub explanation_zh: String,
    #[serde(default)]
    pub canonical_cli_action: Option<String>,
}

/// Anti-soft-lock bound starter supplies granted for a specific tutorial step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarterKitSpec {
    pub id: String,
    pub label_zh: String,
    pub silver: u64,
    pub items: Vec<GuideItemGrant>,
    #[serde(default)]
    pub recovery_items: Vec<GuideItemGrant>,
}

/// Structured subject-relation-object rule triple compiled into DynaReason Typed Rule-KB.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeTripleSpec {
    pub rule_id: String,
    pub domain: String,
    pub subject: String,
    pub relation: String,
    pub object: String,
    #[serde(default)]
    pub condition_expr: Option<String>,
    #[serde(default)]
    pub numeric_bound: Option<String>,
}
