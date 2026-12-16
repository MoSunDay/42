//! Schema definitions for the 32-species Pet Catalog expansion (`pets_catalog.toml`)
//! and the 3-factor Pet Composite Rating Formula (`天资 + 技能个数 + 技能等级 = 甲/乙/丙/丁/戊`).

use serde::{Deserialize, Serialize};

use crate::schema::PetArchetypeSpec;

/// Declarative 3-factor Pet Composite Rating Formula (`pets.toml::[rating_formula]`).
///
/// Computes `total_score = aptitude_score (0..100) + skill_count_score (0..90) + skill_tier_score (0..110)`
/// and maps `total_score` onto the 5 Tiangan grades (`Wu < Ding < Bing < Yi < Jia`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetRatingFormulaConfig {
    pub aptitude_min: u16,
    pub aptitude_max: u16,
    pub aptitude_max_score: u16,
    /// Lookup table indexed by skill count `0..=9`.
    pub skill_count_scores: Vec<u16>,
    pub low_skill_score: u16,
    pub high_skill_score: u16,
    pub special_skill_score: u16,
    pub threshold_wu: u16,
    pub threshold_ding: u16,
    pub threshold_bing: u16,
    pub threshold_yi: u16,
    pub threshold_jia: u16,
}

impl Default for PetRatingFormulaConfig {
    fn default() -> Self {
        Self {
            aptitude_min: 100,
            aptitude_max: 220,
            aptitude_max_score: 100,
            skill_count_scores: vec![0, 8, 16, 24, 32, 42, 52, 64, 76, 90],
            low_skill_score: 3,
            high_skill_score: 10,
            special_skill_score: 20,
            threshold_wu: 0,
            threshold_ding: 75,
            threshold_bing: 120,
            threshold_yi: 165,
            threshold_jia: 235,
        }
    }
}

impl PetRatingFormulaConfig {
    /// Theoretical ceiling score for a max-aptitude 9-skill pet (2 specials + 7 high general skills).
    pub fn max_possible_score(&self, max_skills: usize, max_specials: usize) -> u16 {
        let count_score = self
            .skill_count_scores
            .get(max_skills)
            .copied()
            .unwrap_or(0);
        let high_slots = max_skills.saturating_sub(max_specials) as u16;
        let tier_score = (max_specials as u16)
            .saturating_mul(self.special_skill_score)
            .saturating_add(high_slots.saturating_mul(self.high_skill_score));
        self.aptitude_max_score
            .saturating_add(count_score)
            .saturating_add(tier_score)
    }
}

/// Raw TOML container for `crates/game-data/data/pets_catalog.toml` (27 expanded archetypes).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PetCatalogExpansionFile {
    pub archetypes: Vec<PetArchetypeSpec>,
}
