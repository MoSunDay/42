//! Pure-functional, zero-IO compilers turning `GameData` + `GuideSpec` + `XianLife` TOMLs
//! into DynaReason `TypedRuleCard`s, 1,000+ grounded CoT/CLI SFT samples, and Hard-Example subsets.

pub mod hard_mining;
pub mod kb_combat_world;
pub mod kb_core;
pub mod kb_sft_npc_bond;
pub mod sft_combat_world;
pub mod sft_counterfactuals;
pub mod sft_growth;

pub use hard_mining::{mine_hard_examples, HardExampleSample, QuizErrorStat};

use game_data::GameData;
use serde::Deserialize;

use crate::spec::GuideSpec;
use crate::telemetry::rule_kb_export::{
    compile_quiz_samples_from_spec, compile_rule_cards_from_spec, GuideReasoningSample,
    TypedRuleCard,
};

const EMBEDDED_LIFE_SKILLS_TOML: &str =
    include_str!("../../../../game-data/data/life_skills.toml");
const EMBEDDED_LIFE_RECIPES_TOML: &str =
    include_str!("../../../../game-data/data/life_skill_recipes.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct LifeVigorTalisman {
    pub item_def_id: String,
    pub craft_vigor_cost: u32,
    pub craft_silver_cost: u64,
    pub restore_vigor: u32,
    pub daily_use_limit: u32,
    pub grants_life_score: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeBattleVigorRule {
    pub battle_kind: String,
    pub win_gain: u32,
    pub loss_penalty: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeVigorSection {
    pub min: u32,
    pub max: u32,
    pub starter: u32,
    pub offline_regen_per_hour: u32,
    pub talisman: LifeVigorTalisman,
    pub battle_rules: Vec<LifeBattleVigorRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeProfessionSection {
    pub max_active_professions: u8,
    pub respec_cooldown_days: u32,
    pub respec_silver_cost: u64,
    pub clear_season_score_on_respec: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeRankingSection {
    pub hard_cap_bps: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeSkillsToml {
    pub vigor: LifeVigorSection,
    pub profession: LifeProfessionSection,
    pub ranking: LifeRankingSection,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeRecipeEntry {
    pub id: String,
    pub name: String,
    pub profession: String,
    pub action: String,
    pub vigor_cost: u32,
    pub silver_cost: u64,
    #[serde(default)]
    pub allow_double_yield: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LifeRecipesToml {
    pub recipes: Vec<LifeRecipeEntry>,
}

/// Pure parser for embedded `life_skills.toml` and `life_skill_recipes.toml`.
pub fn parse_embedded_life_data() -> (LifeSkillsToml, LifeRecipesToml) {
    let life: LifeSkillsToml =
        toml::from_str(EMBEDDED_LIFE_SKILLS_TOML).expect("valid embedded life_skills.toml");
    let recipes: LifeRecipesToml =
        toml::from_str(EMBEDDED_LIFE_RECIPES_TOML).expect("valid embedded life_skill_recipes.toml");
    (life, recipes)
}

/// Deterministically compile every domain of `GameData` + `GuideSpec` + `XianLife` into
/// sorted, deduplicated DynaReason [`TypedRuleCard`]s.
pub fn compile_full_rule_kb(
    data: &GameData,
    spec: &GuideSpec,
    game_data_sha256: &str,
) -> Vec<TypedRuleCard> {
    let mut cards = compile_rule_cards_from_spec(spec, game_data_sha256);
    let (life, recipes) = parse_embedded_life_data();
    kb_core::emit_class_rules(data, game_data_sha256, &mut cards);
    kb_core::emit_life_rules(&life, &recipes, game_data_sha256, &mut cards);
    kb_core::emit_equip_gem_enlighten_rules(data, game_data_sha256, &mut cards);
    kb_combat_world::emit_pet_and_realm_rules(data, game_data_sha256, &mut cards);
    kb_combat_world::emit_artifact_and_medicine_rules(data, game_data_sha256, &mut cards);
    kb_combat_world::emit_formation_daily_map_rules(data, game_data_sha256, &mut cards);
    kb_sft_npc_bond::emit_npc_bond_and_daily_nav_rules(data, game_data_sha256, &mut cards);
    cards.sort_by(|a, b| a.rule_id.cmp(&b.rule_id));
    cards.dedup_by(|a, b| a.rule_id == b.rule_id);
    cards
}

/// Deterministically compile 1,000+ zero-hallucination CoT + counterfactual + `xianmeng-cli`
/// JSON tool-call SFT samples grounded directly in `GameData` + `GuideSpec` + `XianLife`.
pub fn compile_full_sft_corpus(
    data: &GameData,
    spec: &GuideSpec,
    game_data_sha256: &str,
) -> Vec<GuideReasoningSample> {
    let mut out = compile_quiz_samples_from_spec(spec, game_data_sha256);
    let (life, recipes) = parse_embedded_life_data();
    sft_growth::emit_step_walkthrough_samples(spec, game_data_sha256, &mut out);
    sft_growth::emit_class_and_life_samples(data, &life, &recipes, game_data_sha256, &mut out);
    sft_growth::emit_equip_gem_enlighten_samples(data, game_data_sha256, &mut out);
    sft_combat_world::emit_pet_and_capture_samples(data, game_data_sha256, &mut out);
    sft_combat_world::emit_artifact_and_medicine_samples(data, game_data_sha256, &mut out);
    sft_combat_world::emit_formation_daily_map_samples(data, game_data_sha256, &mut out);
    sft_counterfactuals::emit_cross_system_counterfactuals(data, game_data_sha256, &mut out);
    kb_sft_npc_bond::emit_npc_bond_and_daily_nav_sft(data, game_data_sha256, &mut out);
    out.sort_by(|a, b| a.sample_id.cmp(&b.sample_id));
    out.dedup_by(|a, b| a.sample_id == b.sample_id);
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_card(
    rule_id: String,
    fp: &str,
    chapter_id: &str,
    step_id: &str,
    domain: &str,
    subject: String,
    relation: &str,
    object: String,
    condition_expr: Option<String>,
    numeric_bound: Option<String>,
) -> TypedRuleCard {
    TypedRuleCard {
        rule_id,
        game_data_sha256: fp.to_string(),
        chapter_id: chapter_id.to_string(),
        step_id: step_id.to_string(),
        domain: domain.to_string(),
        subject,
        relation: relation.to_string(),
        object,
        condition_expr,
        numeric_bound,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_sample(
    id: String,
    fp: &str,
    ch: &str,
    step: &str,
    ctx: String,
    q: String,
    cf: String,
    cot: String,
    ans: String,
    cli: Option<String>,
) -> GuideReasoningSample {
    GuideReasoningSample {
        sample_id: id,
        game_data_sha256: fp.to_string(),
        chapter_id: ch.to_string(),
        step_id: step.to_string(),
        system_context_zh: ctx,
        question_zh: q,
        counterfactual_prompt_zh: cf,
        reasoning_chain_zh: cot,
        canonical_answer_zh: ans,
        canonical_cli_action: cli,
    }
}
