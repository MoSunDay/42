//! Immutable cross-boundary Port / DTO value types shared by `game-core`, `game-ai`,
//! `game-server`, `game-client` (Native + WASM), `xianmeng-cli`, and `sim-bench`.

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, EnlightenmentSchool, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{EquipSnapshot, EquippedAppearanceEntry, PetRatingBreakdown};

/// Subjective combat-readiness hint comparing a player's live loadout against a target `ChallengeStar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyReadinessHint {
    Easy,
    Matched,
    Challenging,
    Extreme,
}

impl PartyReadinessHint {
    /// Localized Guofeng hint label for NPC dialogue preview panels.
    pub const fn zh_label(self) -> &'static str {
        match self {
            Self::Easy => "稳操胜券",
            Self::Matched => "势均力敌",
            Self::Challenging => "背水一战",
            Self::Extreme => "极险·建议组队全燃",
        }
    }
}

/// Pure UI/CLI preview card describing one star option inside a dialogue challenge modal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierPreviewCard {
    pub star: ChallengeStar,
    pub tiangan_badge: String,
    pub label: String,
    pub subtitle: String,
    pub equip_grade: Grade,
    pub equip_summary: String,
    pub gem_level: u8,
    pub gem_summary: String,
    pub burn_active: bool,
    pub potential_active: bool,
    pub pet_grade: Grade,
    pub pet_summary: String,
    pub artifact_slots: u8,
    pub silver_mult_bps: u32,
    pub material_qty_mult_bps: u32,
    pub extra_roll_summary: String,
    pub rare_treasure_mult_bps: u32,
    pub vigor_mult_bps: u32,
    pub readiness: PartyReadinessHint,
}

/// Pure synthesized 6-slot real equipment loadout + paper-doll appearances for one tiered NPC hero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcGearBlueprint {
    pub class_id: ClassId,
    pub star: ChallengeStar,
    pub equip_grade: Grade,
    pub base_stat_scale_bps: u32,
    pub gem_level: u8,
    pub potential_active: bool,
    pub burn_active: bool,
    pub enlightenment_school: Option<EnlightenmentSchool>,
    pub enlightenment_pieces: u8,
    pub equipped_items: Vec<EquipSnapshot>,
    pub appearances: Vec<EquippedAppearanceEntry>,
}

/// Pure synthesized summon pet blueprint strictly aligned with the 3-factor Tiangan rating formula.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcPetBlueprint {
    pub pet_id: u64,
    pub archetype_id: String,
    pub name: String,
    pub star: ChallengeStar,
    pub grade: Grade,
    pub aptitude: u16,
    pub skills: Vec<String>,
    pub rating_score: u16,
    pub rating_breakdown: PetRatingBreakdown,
    pub burn_active: bool,
}

/// Pure tactical artifact & AI behavior preset resolved from a `ChallengeStar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierAiPreset {
    pub star: ChallengeStar,
    pub artifact_slots: u8,
    pub artifact_grade_cap: Grade,
    pub initial_rage: u16,
    pub aggressiveness_bps: u32,
    pub enable_counter_telemetry: bool,
}

/// Complete immutable combatant loadout synthesized for one dialogue-challenge NPC unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcTierLoadout {
    pub gear: NpcGearBlueprint,
    pub pets: Vec<NpcPetBlueprint>,
    pub ai_preset: TierAiPreset,
}

/// Four-channel deterministic reward scaling vector (+ mild XianLife vigor multiplier).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewardScaleSpec {
    pub kind: DialogueChallengeKind,
    pub star: ChallengeStar,
    pub silver_mult_bps: u32,
    pub material_qty_mult_bps: u32,
    pub extra_roll_guaranteed: u8,
    pub extra_roll_chance_bps: u32,
    pub high_grade_weight_shift_bps: u32,
    pub rare_treasure_mult_bps: u32,
    pub vigor_mult_bps: u32,
}

/// Compact summary of a character's live combat progression used for readiness & star recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharLoadoutScore {
    pub equipped_count: u8,
    pub avg_equip_rank_x100: u32,
    pub avg_gem_level_x10: u32,
    pub has_burn_gear: bool,
    pub has_potential_gear: bool,
    pub best_pet_grade: Option<Grade>,
    pub has_burn_pet: bool,
    pub composite_score: u32,
}
