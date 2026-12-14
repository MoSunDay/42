//! Strongly-typed schema for the unified dialogue-challenge star difficulty & reward scaling system
//! (`challenge_tiers.toml`).
//!
//! Maps `1★ (戊-)` through `7★ (甲+)` onto the game's canonical Tiangan 5-grade equipment, gem,
//! potential, burn, enlightenment, and 3-factor summon pet rating benchmarks.

use serde::{Deserialize, Serialize};

use crate::Grade;

/// Architectural hard cap for ultra-rare S/Jia treasure drop multiplier (`22_000 bps = 2.20x`).
pub const MAX_CHALLENGE_RARE_TREASURE_MULT_BPS: u32 = 22_000;

/// Canonical 7-step challenge star ladder (`1★ 戊-` < `2★ 戊` < `3★ 丁` < `4★ 丙` < `5★ 乙` < `6★ 甲` < `7★ 甲+`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ChallengeStar {
    #[serde(alias = "1", alias = "wu-", alias = "wu_minus", alias = "戊-")]
    Star1WuMinus = 1,
    #[serde(alias = "2", alias = "wu", alias = "戊")]
    Star2Wu = 2,
    #[serde(alias = "3", alias = "ding", alias = "丁")]
    Star3Ding = 3,
    #[serde(alias = "4", alias = "bing", alias = "丙")]
    Star4Bing = 4,
    #[serde(alias = "5", alias = "yi", alias = "乙")]
    Star5Yi = 5,
    #[serde(alias = "6", alias = "jia", alias = "甲")]
    Star6Jia = 6,
    #[serde(alias = "7", alias = "jia+", alias = "jia_plus", alias = "甲+")]
    Star7JiaPlus = 7,
}

impl ChallengeStar {
    /// All 7 challenge stars in strictly ascending difficulty order.
    pub const fn all() -> [Self; 7] {
        [
            Self::Star1WuMinus,
            Self::Star2Wu,
            Self::Star3Ding,
            Self::Star4Bing,
            Self::Star5Yi,
            Self::Star6Jia,
            Self::Star7JiaPlus,
        ]
    }

    /// 1-based star integer (`1..=7`).
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Zero-based rank index (`0..=6`).
    pub const fn rank_index(self) -> usize {
        (self as u8 - 1) as usize
    }

    /// Single-bit persistence mask (`bit 0..6`) for first-clear star milestones.
    pub const fn bit_mask(self) -> u8 {
        1u8 << (self as u8 - 1)
    }

    /// Parse a 1-based integer (`1..=7`) into a canonical `ChallengeStar`.
    pub const fn from_u8(star: u8) -> Option<Self> {
        match star {
            1 => Some(Self::Star1WuMinus),
            2 => Some(Self::Star2Wu),
            3 => Some(Self::Star3Ding),
            4 => Some(Self::Star4Bing),
            5 => Some(Self::Star5Yi),
            6 => Some(Self::Star6Jia),
            7 => Some(Self::Star7JiaPlus),
            _ => None,
        }
    }

    /// Parse CLI / user token (`1..7`, `1★..7★`, `wu-`, `wu`, `ding`, `bing`, `yi`, `jia`, `jia+`, `戊-`..`甲+`).
    pub fn parse_token(raw: &str) -> Option<Self> {
        let norm = raw.trim().trim_end_matches('★').to_ascii_lowercase();
        match norm.as_str() {
            "1" | "wu-" | "wu_minus" | "star1wuminus" | "戊-" => Some(Self::Star1WuMinus),
            "2" | "wu" | "star2wu" | "戊" => Some(Self::Star2Wu),
            "3" | "ding" | "star3ding" | "丁" => Some(Self::Star3Ding),
            "4" | "bing" | "star4bing" | "丙" => Some(Self::Star4Bing),
            "5" | "yi" | "star5yi" | "乙" => Some(Self::Star5Yi),
            "6" | "jia" | "star6jia" | "甲" => Some(Self::Star6Jia),
            "7" | "jia+" | "jia_plus" | "star7jiaplus" | "甲+" => Some(Self::Star7JiaPlus),
            _ => None,
        }
    }

    /// Short Tiangan display badge (`戊-`, `戊`, `丁`, `丙`, `乙`, `甲`, `甲+`).
    pub const fn zh_badge(self) -> &'static str {
        match self {
            Self::Star1WuMinus => "戊-",
            Self::Star2Wu => "戊",
            Self::Star3Ding => "丁",
            Self::Star4Bing => "丙",
            Self::Star5Yi => "乙",
            Self::Star6Jia => "甲",
            Self::Star7JiaPlus => "甲+",
        }
    }

    /// Stable ASCII identifier (`wu_minus`, `wu`, `ding`, `bing`, `yi`, `jia`, `jia_plus`).
    pub const fn code(self) -> &'static str {
        match self {
            Self::Star1WuMinus => "wu_minus",
            Self::Star2Wu => "wu",
            Self::Star3Ding => "ding",
            Self::Star4Bing => "bing",
            Self::Star5Yi => "yi",
            Self::Star6Jia => "jia",
            Self::Star7JiaPlus => "jia_plus",
        }
    }

    /// Canonical underlying Tiangan `Grade` corresponding to this star tier.
    pub const fn base_grade(self) -> Grade {
        match self {
            Self::Star1WuMinus | Self::Star2Wu => Grade::Wu,
            Self::Star3Ding => Grade::Ding,
            Self::Star4Bing => Grade::Bing,
            Self::Star5Yi => Grade::Yi,
            Self::Star6Jia | Self::Star7JiaPlus => Grade::Jia,
        }
    }

    /// True strictly for `7★ 甲+` (full burn + max Lv10 potential gem peak tier).
    pub const fn is_burn_tier(self) -> bool {
        matches!(self, Self::Star7JiaPlus)
    }
}

/// Canonical catalog of all NPC dialogue-initiated PVE challenges governed by the XianTier star ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogueChallengeKind {
    StarMansion,
    HexagramTrial,
    FivePeaksPurge,
    TaixuLabyrinth,
    NineHeavensTower,
    DaoSparring,
    PetRealmHourlyBoss,
}

impl DialogueChallengeKind {
    /// All 7 canonical dialogue challenges registered in `challenge_tiers.toml`.
    pub const fn all() -> [Self; 7] {
        [
            Self::StarMansion,
            Self::HexagramTrial,
            Self::FivePeaksPurge,
            Self::TaixuLabyrinth,
            Self::NineHeavensTower,
            Self::DaoSparring,
            Self::PetRealmHourlyBoss,
        ]
    }

    /// Stable activity identifier matching `activities.toml` or `pet_realm.toml`.
    pub const fn activity_id(self) -> &'static str {
        match self {
            Self::StarMansion => "star_mansions",
            Self::HexagramTrial => "hexagram_trials",
            Self::FivePeaksPurge => "five_peaks_purge",
            Self::TaixuLabyrinth => "taixu_labyrinth",
            Self::NineHeavensTower => "nine_heavens_tower",
            Self::DaoSparring => "dao_sparring",
            Self::PetRealmHourlyBoss => "pet_realm_hourly_boss",
        }
    }

    /// Canonical snake_case persistence key for Turso tables and audit logs.
    pub const fn code(self) -> &'static str {
        match self {
            Self::StarMansion => "star_mansion",
            Self::HexagramTrial => "hexagram_trial",
            Self::FivePeaksPurge => "five_peaks_purge",
            Self::TaixuLabyrinth => "taixu_labyrinth",
            Self::NineHeavensTower => "nine_heavens_tower",
            Self::DaoSparring => "dao_sparring",
            Self::PetRealmHourlyBoss => "pet_realm_hourly_boss",
        }
    }

    /// Localized Guofeng title for dialogue headers and combat summaries.
    pub const fn zh_title(self) -> &'static str {
        match self {
            Self::StarMansion => "二十八宿",
            Self::HexagramTrial => "六十四卦",
            Self::FivePeaksPurge => "五岳诛邪",
            Self::TaixuLabyrinth => "太虚秘境",
            Self::NineHeavensTower => "九重问道塔",
            Self::DaoSparring => "论道演武",
            Self::PetRealmHourlyBoss => "万灵栖境·整点明雷",
        }
    }

    /// Map legacy or interactive encounter identifiers into a typed `DialogueChallengeKind`.
    pub fn from_encounter_key(key: &str) -> Option<Self> {
        match key.trim() {
            "star_mansion" | "star_mansions" => Some(Self::StarMansion),
            "hexagram_boss" | "hexagram_trial" | "hexagram_trials" => Some(Self::HexagramTrial),
            "five_peaks" | "five_peaks_purge" => Some(Self::FivePeaksPurge),
            "taixu" | "taixu_labyrinth" => Some(Self::TaixuLabyrinth),
            "tower_trial" | "nine_heavens_tower" => Some(Self::NineHeavensTower),
            "dao_sparring" => Some(Self::DaoSparring),
            "pet_realm_hourly_boss" | "pet_realm_boss" => Some(Self::PetRealmHourlyBoss),
            _ => None,
        }
    }
}

/// Top-level declarative rulebook loaded from `crates/game-data/data/challenge_tiers.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeTiersConfig {
    pub schema_version: u32,
    pub rare_treasure_mult_cap_bps: u32,
    pub allow_direct_equip_drop: bool,
    pub tiers: Vec<StarTierRuleSpec>,
    pub bindings: Vec<DialogueChallengeBindingSpec>,
}

/// Complete declarative difficulty & reward specification for one star tier (`1★..=7★`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarTierRuleSpec {
    pub star: ChallengeStar,
    pub label: String,
    pub subtitle: String,
    pub equip_grade: Grade,
    pub equip_scale_bps: u32,
    pub base_stat_scale_bps: u32,
    pub gem_level: u8,
    pub potential_active: bool,
    pub equip_burn_active: bool,
    pub enlightenment_pieces: u8,
    pub enlightenment_max_roll: bool,
    pub pet_grade: Grade,
    pub pet_aptitude_scale_bps: u32,
    pub pet_min_skills: u8,
    pub pet_max_skills: u8,
    pub pet_high_skills: u8,
    pub pet_special_skills: u8,
    pub pet_burn_active: bool,
    pub artifact_slots: u8,
    pub artifact_grade_cap: Grade,
    pub initial_rage: u16,
    pub ai_aggressiveness_bps: u32,
    pub enable_counter_telemetry: bool,
    pub silver_mult_bps: u32,
    pub material_qty_mult_bps: u32,
    pub extra_roll_guaranteed: u8,
    pub extra_roll_chance_bps: u32,
    pub high_grade_weight_shift_bps: u32,
    pub rare_treasure_mult_bps: u32,
    pub vigor_mult_bps: u32,
}

/// Per-challenge star range, default selection, and multi-stage locking policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogueChallengeBindingSpec {
    pub kind: DialogueChallengeKind,
    pub activity_id: String,
    pub display_name: String,
    pub npc_greeting: String,
    pub npc_roles: Vec<String>,
    pub min_star: ChallengeStar,
    pub max_star: ChallengeStar,
    pub default_star: ChallengeStar,
    pub multi_stage_lock: bool,
    pub stage_scale_step_bps: u32,
    #[serde(default)]
    pub preserve_pet_min_grade: Option<Grade>,
}

impl ChallengeTiersConfig {
    /// Lookup the canonical rule spec for a given `ChallengeStar`.
    pub fn tier(&self, star: ChallengeStar) -> Option<&StarTierRuleSpec> {
        self.tiers.iter().find(|t| t.star == star)
    }

    /// Lookup the declarative binding rule for a given `DialogueChallengeKind`.
    pub fn binding(&self, kind: DialogueChallengeKind) -> Option<&DialogueChallengeBindingSpec> {
        self.bindings.iter().find(|b| b.kind == kind)
    }

    /// Lookup a binding rule by canonical `activity_id`.
    pub fn binding_by_activity(&self, activity_id: &str) -> Option<&DialogueChallengeBindingSpec> {
        self.bindings.iter().find(|b| b.activity_id == activity_id)
    }
}
