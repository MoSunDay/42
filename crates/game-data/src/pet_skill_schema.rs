//! Strongly-typed schema for the Pet Skill Catalog (`pet_skills_general.toml` + `pet_skills_special.toml`).
//!
//! Models 38 paired general pet skill families (76 skills: Low / High, zero overlap with Shenwu or
//! existing class/artifact names) + 10 special pet skills (5 archetype-innate + 5 rare cross-build),
//! with pure functional query helpers for fusion deduplication, upgrade pills, and legacy migration.

use serde::{Deserialize, Serialize};

use crate::schema::{SkillKind, TargetScope};

/// Quality tier of a pet skill (`Low` can be upgraded by 化灵丹 to `High`; `Special` is innate/fusion-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetSkillTier {
    Low,
    High,
    Special,
}

impl PetSkillTier {
    pub const fn display_cn(self) -> &'static str {
        match self {
            Self::Low => "低级",
            Self::High => "高阶",
            Self::Special => "特殊",
        }
    }

    pub const fn is_upgradable_by_pill(self) -> bool {
        matches!(self, Self::Low)
    }
}

/// Tactical family category for UI filtering, AI scoring, and semantic encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetSkillCategory {
    PhysOffense,
    MagicOffense,
    Survival,
    DefenseCounter,
    SpeedSupport,
    TacticalControl,
    SpecialInnate,
    SpecialRare,
}

/// Execution trigger mode for `game-core::battle` hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetSkillTrigger {
    Passive,
    Active,
    OnMedicine,
    OnDeath,
}

/// Optional active-cast execution parameters for active general spells & active special skills.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PetSkillActiveProfile {
    pub kind: SkillKind,
    pub target: TargetScope,
    pub max_targets: u8,
    pub mp_cost: u32,
    #[serde(default)]
    pub cooldown_turns: u8,
    pub power_pct: f32,
    #[serde(default = "default_one_hit")]
    pub hits: u8,
    #[serde(default = "default_speed_factor")]
    pub speed_factor: f32,
    #[serde(default)]
    pub ignore_def_pct: f32,
    #[serde(default)]
    pub status_effect: Option<String>,
    #[serde(default)]
    pub status_turns: u8,
}

const fn default_one_hit() -> u8 {
    1
}

const fn default_speed_factor() -> f32 {
    1.0
}

/// Numeric parameters and metadata for one tier (`Low` or `High`) of a general skill family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PetGeneralTierSpec {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub primary_pct: f32,
    #[serde(default)]
    pub secondary_pct: f32,
    #[serde(default)]
    pub chance_pct: f32,
    #[serde(default)]
    pub turns: u8,
    #[serde(default)]
    pub active: Option<PetSkillActiveProfile>,
    pub description: String,
}

/// One paired general pet skill family (`Low` <-> `High` mutually exclusive on the same pet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PetGeneralSkillFamily {
    pub family_id: String,
    pub category: PetSkillCategory,
    pub trigger: PetSkillTrigger,
    #[serde(default)]
    pub legacy_traits: Vec<String>,
    #[serde(default)]
    pub semantic_tags: Vec<String>,
    pub vfx_asset_id: String,
    pub low: PetGeneralTierSpec,
    pub high: PetGeneralTierSpec,
}

/// One special pet skill (innate to archetypes / cross-inherited via fusion, immune to upgrade pills).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PetSpecialSkillSpec {
    pub id: String,
    pub name: String,
    pub category: PetSkillCategory,
    pub trigger: PetSkillTrigger,
    #[serde(default)]
    pub native_archetypes: Vec<String>,
    #[serde(default)]
    pub primary_pct: f32,
    #[serde(default)]
    pub secondary_pct: f32,
    #[serde(default)]
    pub chance_pct: f32,
    #[serde(default)]
    pub turns: u8,
    #[serde(default)]
    pub active: Option<PetSkillActiveProfile>,
    #[serde(default)]
    pub semantic_tags: Vec<String>,
    pub vfx_asset_id: String,
    pub description: String,
}

/// Raw TOML table wrapper for `pet_skills_general.toml`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PetGeneralSkillsFile {
    pub max_skills_per_pet: usize,
    pub max_special_skills_per_pet: usize,
    pub general_families: Vec<PetGeneralSkillFamily>,
}

/// Raw TOML table wrapper for `pet_skills_special.toml`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PetSpecialSkillsFile {
    pub special_skills: Vec<PetSpecialSkillSpec>,
}

/// Unified, immutable pet skill catalog loaded into `GameData`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetSkillBookConfig {
    pub max_skills_per_pet: usize,
    pub max_special_skills_per_pet: usize,
    pub general_families: Vec<PetGeneralSkillFamily>,
    pub special_skills: Vec<PetSpecialSkillSpec>,
}

/// Flattened read-only view of any general (Low/High) or special pet skill.
#[derive(Debug, Clone, PartialEq)]
pub struct PetSkillCatalogEntry<'a> {
    pub id: &'a str,
    pub family_id: &'a str,
    pub name: &'a str,
    pub tier: PetSkillTier,
    pub category: PetSkillCategory,
    pub trigger: PetSkillTrigger,
    pub primary_pct: f32,
    pub secondary_pct: f32,
    pub chance_pct: f32,
    pub turns: u8,
    pub active: Option<&'a PetSkillActiveProfile>,
    pub semantic_tags: &'a [String],
    pub vfx_asset_id: &'a str,
    pub description: &'a str,
}

impl PetSkillBookConfig {
    /// Assemble unified skill book from the two embedded declarative TOML tables.
    pub fn from_parts(general: PetGeneralSkillsFile, special: PetSpecialSkillsFile) -> Self {
        Self {
            max_skills_per_pet: general.max_skills_per_pet,
            max_special_skills_per_pet: general.max_special_skills_per_pet,
            general_families: general.general_families,
            special_skills: special.special_skills,
        }
    }

    /// Total distinct concrete skills (`general_families * 2 + special_skills`, canonical = 86).
    pub fn total_skill_count(&self) -> usize {
        self.general_families.len() * 2 + self.special_skills.len()
    }

    /// Look up any Low, High, or Special pet skill by concrete `skill_id`.
    pub fn find_skill(&self, skill_id: &str) -> Option<PetSkillCatalogEntry<'_>> {
        for fam in &self.general_families {
            if fam.low.id == skill_id {
                return Some(entry_from_general(fam, &fam.low, PetSkillTier::Low));
            }
            if fam.high.id == skill_id {
                return Some(entry_from_general(fam, &fam.high, PetSkillTier::High));
            }
        }
        for sp in &self.special_skills {
            if sp.id == skill_id {
                return Some(entry_from_special(sp));
            }
        }
        None
    }

    /// Return the tier (`Low` / `High` / `Special`) for a skill ID.
    pub fn tier_of(&self, skill_id: &str) -> Option<PetSkillTier> {
        self.find_skill(skill_id).map(|e| e.tier)
    }

    /// Return the mutually-exclusive family key for a skill ID (special skills use their own ID).
    pub fn family_of(&self, skill_id: &str) -> Option<&str> {
        self.find_skill(skill_id).map(|e| e.family_id)
    }

    /// Map a `Low` general skill ID to its paired `High` skill ID (for 化灵丹 upgrades).
    pub fn upgrade_low_to_high(&self, low_skill_id: &str) -> Option<&str> {
        self.general_families
            .iter()
            .find(|f| f.low.id == low_skill_id)
            .map(|f| f.high.id.as_str())
    }

    /// Check whether two skill IDs belong to the same mutually exclusive family.
    pub fn is_same_family(&self, a: &str, b: &str) -> bool {
        match (self.family_of(a), self.family_of(b)) {
            (Some(fa), Some(fb)) => fa == fb,
            _ => false,
        }
    }

    /// Migrate a legacy MVP trait key (from v2.2 `pets.toml`) into the canonical new skill ID.
    pub fn migrate_legacy_trait(&self, legacy_trait: &str) -> Option<&str> {
        for fam in &self.general_families {
            if fam.legacy_traits.iter().any(|t| t == legacy_trait) {
                return if legacy_trait == "blessed_revive_med" {
                    Some(fam.high.id.as_str())
                } else {
                    Some(fam.low.id.as_str())
                };
            }
        }
        None
    }

    /// Enumerate all 86 flattened skill entries in deterministic order.
    pub fn all_entries(&self) -> Vec<PetSkillCatalogEntry<'_>> {
        let mut out = Vec::with_capacity(self.total_skill_count());
        for fam in &self.general_families {
            out.push(entry_from_general(fam, &fam.low, PetSkillTier::Low));
            out.push(entry_from_general(fam, &fam.high, PetSkillTier::High));
        }
        for sp in &self.special_skills {
            out.push(entry_from_special(sp));
        }
        out
    }
}

fn entry_from_general<'a>(
    fam: &'a PetGeneralSkillFamily,
    tier_spec: &'a PetGeneralTierSpec,
    tier: PetSkillTier,
) -> PetSkillCatalogEntry<'a> {
    PetSkillCatalogEntry {
        id: tier_spec.id.as_str(),
        family_id: fam.family_id.as_str(),
        name: tier_spec.name.as_str(),
        tier,
        category: fam.category,
        trigger: fam.trigger,
        primary_pct: tier_spec.primary_pct,
        secondary_pct: tier_spec.secondary_pct,
        chance_pct: tier_spec.chance_pct,
        turns: tier_spec.turns,
        active: tier_spec.active.as_ref(),
        semantic_tags: fam.semantic_tags.as_slice(),
        vfx_asset_id: fam.vfx_asset_id.as_str(),
        description: tier_spec.description.as_str(),
    }
}

fn entry_from_special(sp: &PetSpecialSkillSpec) -> PetSkillCatalogEntry<'_> {
    PetSkillCatalogEntry {
        id: sp.id.as_str(),
        family_id: sp.id.as_str(),
        name: sp.name.as_str(),
        tier: PetSkillTier::Special,
        category: sp.category,
        trigger: sp.trigger,
        primary_pct: sp.primary_pct,
        secondary_pct: sp.secondary_pct,
        chance_pct: sp.chance_pct,
        turns: sp.turns,
        active: sp.active.as_ref(),
        semantic_tags: sp.semantic_tags.as_slice(),
        vfx_asset_id: sp.vfx_asset_id.as_str(),
        description: sp.description.as_str(),
    }
}
