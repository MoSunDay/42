//! Strongly-typed schema for the dedicated Pet Progression Realm (`pet_realm.toml`).
//!
//! Covers hidden walking encounters (暗雷), hourly guaranteed Bing+ visible spawns (明雷),
//! deterministic in-battle capture formulas, and anti-inflation daily pacing.

use serde::{Deserialize, Serialize};

use crate::Grade;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetRealmConfig {
    pub map_id: String,
    pub safe_region_kinds: Vec<String>,
    pub encounter_region_kinds: Vec<String>,
    pub hidden_loot_table_id: String,
    pub hourly_boss_loot_table_id: String,
    pub lure_incense_item_id: String,
    pub lure_incense_duration_secs: u64,
    pub hidden_encounter: HiddenEncounterConfig,
    pub hourly_spawn: HourlySpawnConfig,
    pub capture_rules: CaptureRulesConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HiddenEncounterConfig {
    pub grace_steps: u16,
    pub pity_steps: u16,
    pub base_step_trigger_bps: u16,
    pub step_escalation_bps: u16,
    pub wild_pet_chance_bps: u16,
    pub lure_bonus_bps: u16,
    pub double_wild_chance_bps: u16,
    pub min_random_skills: usize,
    pub max_random_skills: usize,
    pub skill_count_weights_bps: Vec<u16>,
    pub low_skill_weight_bps: u16,
    pub high_skill_weight_bps: u16,
    pub special_skill_weight_bps: u16,
    pub full_yield_daily_encounters: u32,
    pub reduced_yield_daily_encounters: u32,
    pub reduced_yield_bps: u16,
    pub floor_yield_bps: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlySpawnAnchor {
    pub x: u16,
    pub y: u16,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlySpawnConfig {
    pub interval_secs: u64,
    pub lifetime_secs: u64,
    pub spawns_per_wave: u8,
    pub min_grade: Grade,
    pub require_victory_for_capture: bool,
    pub grade_weight_bing_bps: u16,
    pub grade_weight_yi_bps: u16,
    pub grade_weight_jia_bps: u16,
    pub guardian_formations: Vec<String>,
    pub spawn_anchors: Vec<HourlySpawnAnchor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureToolBonusSpec {
    pub item_def_id: String,
    pub bonus_bps: u16,
    pub bing_plus_bonus_bps: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureRulesConfig {
    pub speed_factor: f32,
    pub min_rate_bps: u16,
    pub max_rate_bps: u16,
    pub base_rate_full_hp_bps: u16,
    pub max_low_hp_bonus_bps: u16,
    pub low_hp_floor_pct: u8,
    pub control_status_bonus_bps: u16,
    pub grade_mod_wu_bps: i32,
    pub grade_mod_ding_bps: i32,
    pub grade_mod_bing_bps: i32,
    pub grade_mod_yi_bps: i32,
    pub grade_mod_jia_bps: i32,
    pub tools: Vec<CaptureToolBonusSpec>,
}

impl CaptureRulesConfig {
    /// Lookup grade capture modifier in basis points (`Wu > Ding > Bing > Yi > Jia`).
    pub const fn grade_modifier_bps(&self, grade: Grade) -> i32 {
        match grade {
            Grade::Wu => self.grade_mod_wu_bps,
            Grade::Ding => self.grade_mod_ding_bps,
            Grade::Bing => self.grade_mod_bing_bps,
            Grade::Yi => self.grade_mod_yi_bps,
            Grade::Jia => self.grade_mod_jia_bps,
        }
    }

    /// Lookup optional capture tool bonus specification by canonical `item_def_id`.
    pub fn find_tool(&self, item_def_id: &str) -> Option<&CaptureToolBonusSpec> {
        self.tools.iter().find(|t| t.item_def_id == item_def_id)
    }
}

impl PetRealmConfig {
    /// Compute daily bonus loot yield multiplier in basis points for the `encounter_index`-th
    /// hidden encounter of the day (1-indexed). Never blocks wild pet capture itself.
    pub const fn daily_loot_yield_bps(&self, encounter_index: u32) -> u16 {
        let h = &self.hidden_encounter;
        if encounter_index <= h.full_yield_daily_encounters {
            10_000
        } else if encounter_index <= h.reduced_yield_daily_encounters {
            h.reduced_yield_bps
        } else {
            h.floor_yield_bps
        }
    }
}
