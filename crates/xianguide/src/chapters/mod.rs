//! Structured chapter-by-chapter teaching principle cards and interactive comparison tables
//! shared by the pure-Rust client UI (`game-client`) and DynaReason / SFT dataset compilers.

pub mod ch01_sect;
pub mod ch02_life;
pub mod ch03_equip;
pub mod ch03_gems_enlighten;
pub mod ch04_pets;
pub mod ch05_artifacts;
pub mod ch06_formation;
pub mod ch06_npc_bond;
pub mod ch07_08_daily_guild;

pub use ch01_sect::{
    build_ch1_principle_cards, build_four_sect_comparison, sect_map_id, SectRadarProfile,
    TalentRouteHint,
};
pub use ch02_life::{
    build_ch2_principle_cards, build_four_life_professions_guide, LifeProfessionGuideCard,
};
pub use ch03_equip::{
    build_ch3_first_half_principle_cards, build_equip_slot_guide, build_equip_tier_rules,
    EquipGradeRuleCard, EquipSlotGuideRow,
};
pub use ch03_gems_enlighten::{
    build_burn_counterfactual_check, build_ch3_second_half_principle_cards,
    build_four_enlightenment_schools_guide, build_potential_safety_table, build_six_gems_guide,
    BurnCounterfactualCard, EnlightenmentResonanceHint, EnlightenmentSchoolGuideRow, GemGuideRow,
    PotentialTierRow,
};
pub use ch04_pets::{
    build_ch4_principle_cards, build_pet_capture_curve_summary, build_pet_catalog_role_summary,
    build_pet_skill_counter_chains, PetCaptureCurveSummary, PetCatalogSummaryRow,
    PetSkillCounterChainCard,
};
pub use ch05_artifacts::{
    build_artifact_category_summary, build_artifact_recharge_rules, build_ch5_principle_cards,
    build_medicine_resistance_guide, ArtifactCategoryGuideRow, ArtifactRechargeRuleSummary,
    MedicineCategoryGuideRow, MedicineResistanceStep,
};
pub use ch06_formation::{
    build_battle_command_marks_guide, build_ch6_principle_cards, build_formation_effects_guide,
    build_formation_presets_guide, BattleMarkGuideRow, FormationEffectGuideRow,
    FormationPresetGuideRow,
};
pub use ch06_npc_bond::{
    build_ch6_npc_bond_principle_cards, build_ch7_daily_auto_nav_principle_card,
    build_npc_bond_stages_guide, build_npc_dialogue_events_guide, NpcBondStageGuideRow,
    NpcDialogueEventGuideRow,
};
pub use ch07_08_daily_guild::{
    build_ch7_ch8_principle_cards, build_seven_dailies_guide, build_seven_day_war_cycle_rules,
    build_territory_map_atlas, DailyActivityGuideRow, TerritoryMapSummaryRow, WarCycleRuleRow,
};

use serde::{Deserialize, Serialize};

/// One structured key-value row rendered inside a chapter's Guofeng principle drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideFactRow {
    pub label_zh: String,
    pub value_zh: String,
    pub highlight: bool,
}

/// Pure structured Chinese teaching card attached to a specific newbie-guide step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuidePrincipleCard {
    pub step_id: String,
    pub headline_zh: String,
    pub rows: Vec<GuideFactRow>,
    pub takeaway_zh: String,
}
