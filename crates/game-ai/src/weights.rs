//! Serializable, `wasm32`-compatible tactical scoring weights (`UtilityWeights`) for `game-ai`.
//!
//! Enables offline data-driven calibration (evolutionary / CMA-ES / coordinate search) via
//! `crates/xianarena` while keeping `crates/game-ai` 100% pure Rust with zero ML dependencies.

use serde::{Deserialize, Serialize};

/// Tunable tactical scoring weights governing `TeamDecisionPlanner` & smart NPCs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UtilityWeights {
    /// Multiplier on lethal kill completion bonuses (`1.0` = legacy baseline).
    pub lethal_kill_scale: f32,
    /// Multiplier on blackboard focus-fire follow-up bonus.
    pub focus_fire_scale: f32,
    /// Multiplier on overkill-waste penalty.
    pub overkill_penalty_scale: f32,
    /// Multiplier on sealing utility scores (Lingxu control pressure).
    pub seal_priority_scale: f32,
    /// Multiplier on single & group heal urgency scores.
    pub heal_urgency_scale: f32,
    /// Multiplier on ally revive skill/medicine priority.
    pub revive_priority_scale: f32,
    /// Multiplier on ally cleanse skill/pet/medicine priority.
    pub cleanse_priority_scale: f32,
    /// Additive bonus to situational reserve pet resummoning when front-row pet has fallen.
    pub pet_resummon_bonus: f32,
    /// Maximum teammates allowed to resummon pets in the same turn (prevents full-team tempo loss).
    pub max_same_turn_pet_summons: u8,
    /// Multiplier on active pet skill scores vs pet basic attack.
    pub pet_skill_scale: f32,
    /// Bonus utility for permanent speed-mod artifacts (`art_chengfeng_seal`, `art_fuyao_flag`, `art_xuanshuang_seal`).
    /// `0.0` disables them (matching legacy baseline).
    pub speed_artifact_score: f32,
    /// Bonus utility for permanent stat-mod & combat buff artifacts (`art_cangqiong_drum`,
    /// `art_suiyue_hammer`, `art_zhenyue_seal`, `art_jinglei_drum`, `art_xuanjia_shield`,
    /// `art_zhoutian_banner`, `art_chixiao_banner`). `0.0` disables them (matching legacy baseline).
    pub stat_artifact_score: f32,
    /// Bonus utility for single emergency heal/revive artifacts (`art_qingdi_lotus`, `art_fanhun_talisman`).
    /// `0.0` disables them (matching legacy baseline).
    pub emergency_artifact_score: f32,
    /// Multiplier on rage-drain snipe priority (`art_suohun_bell`).
    pub rage_snipe_scale: f32,
    /// Multiplier on tactical medicine feeding scores.
    pub medicine_feed_scale: f32,
    /// Bonus when a fast pet acts to pre-cleanse a sealed hero before they act.
    pub speed_pet_combo_bonus: f32,
    /// Additive priority bonus when damaging enemy heroes instead of enemy pets (`0.0` = legacy).
    #[serde(default)]
    pub hero_target_bonus: f32,
    /// Additive priority bonus when focusing enemy Jishi healers or burst DPS (`0.0` = legacy).
    #[serde(default)]
    pub healer_focus_bonus: f32,
    /// Minimum enemy rage before Lingxu casts `art_suohun_bell` (`70` = legacy; higher avoids Turn-1 seal waste).
    #[serde(default = "default_legacy_rage_min")]
    pub rage_snipe_min_rage: u16,
    /// Multiplier on multi-target AoE attack scores (`1.0` = legacy).
    #[serde(default = "default_one_f32")]
    pub aoe_damage_scale: f32,
    /// Pre-turn coordinated team focus-kill bonus locking combined DPS + pet burst onto one
    /// executable enemy hero until lethal threshold is reached (`0.0` = legacy disabled).
    #[serde(default)]
    pub coordinated_focus_bonus: f32,
    /// Turn 1-3 proactive support buff bonus so idle Jishi/support casts team speed/defense buffs
    /// instead of low-value basic attacks (`0.0` = legacy disabled).
    #[serde(default)]
    pub proactive_support_buff_bonus: f32,
    /// Penalty applied to `rest_after_use` skills when non-lethal (`10.0` = legacy baseline).
    #[serde(default = "default_legacy_rest_penalty")]
    pub rest_skill_penalty: f32,
}

fn default_legacy_rage_min() -> u16 {
    70
}

fn default_one_f32() -> f32 {
    1.0
}

fn default_legacy_rest_penalty() -> f32 {
    10.0
}

impl UtilityWeights {
    /// Exact legacy hardcoded behavior prior to data-driven calibration (A/B control baseline).
    pub const fn legacy_baseline() -> Self {
        Self {
            lethal_kill_scale: 1.0,
            focus_fire_scale: 1.0,
            overkill_penalty_scale: 1.0,
            seal_priority_scale: 1.0,
            heal_urgency_scale: 1.0,
            revive_priority_scale: 1.0,
            cleanse_priority_scale: 1.0,
            pet_resummon_bonus: 0.0,
            max_same_turn_pet_summons: 5,
            pet_skill_scale: 1.0,
            speed_artifact_score: 0.0,
            stat_artifact_score: 0.0,
            emergency_artifact_score: 0.0,
            rage_snipe_scale: 1.0,
            medicine_feed_scale: 1.0,
            speed_pet_combo_bonus: 0.0,
            hero_target_bonus: 0.0,
            healer_focus_bonus: 0.0,
            rage_snipe_min_rage: 70,
            aoe_damage_scale: 1.0,
            coordinated_focus_bonus: 0.0,
            proactive_support_buff_bonus: 0.0,
            rest_skill_penalty: 10.0,
        }
    }

    /// Data-calibrated tactical weights discovered via XianArena offline evolutionary calibration
    /// (63.67% held-out CRN winrate over 256 mirror-swapped battles vs legacy baseline, Δ+13.67%,
    /// p < 0.0001, 95% CI [+7.81%, +19.14%]): Turn-1 Jishi buffs, Yunling speed-boost & Turtle
    /// proactive taunt, role-gated DPS coordinated focus-kill, and smart 5-pet reserve rotation.
    pub const fn calibrated_v1() -> Self {
        Self {
            lethal_kill_scale: 1.36,
            focus_fire_scale: 1.55,
            overkill_penalty_scale: 1.55,
            seal_priority_scale: 1.52,
            heal_urgency_scale: 1.26,
            revive_priority_scale: 1.26,
            cleanse_priority_scale: 1.50,
            pet_resummon_bonus: 60.0,
            max_same_turn_pet_summons: 2,
            pet_skill_scale: 1.40,
            speed_artifact_score: 175.0,
            stat_artifact_score: 115.0,
            emergency_artifact_score: 115.8,
            rage_snipe_scale: 1.15,
            medicine_feed_scale: 1.13,
            speed_pet_combo_bonus: 24.0,
            hero_target_bonus: -10.4,
            healer_focus_bonus: 18.0,
            rage_snipe_min_rage: 110,
            aoe_damage_scale: 1.28,
            coordinated_focus_bonus: 102.8,
            proactive_support_buff_bonus: 106.1,
            rest_skill_penalty: 8.1,
        }
    }

    /// Clamp all weights to safe finite numerical bounds during evolutionary search.
    pub fn clamp_safe(&mut self) {
        self.lethal_kill_scale = self.lethal_kill_scale.clamp(0.4, 2.5);
        self.focus_fire_scale = self.focus_fire_scale.clamp(0.4, 2.5);
        self.overkill_penalty_scale = self.overkill_penalty_scale.clamp(0.4, 2.5);
        self.seal_priority_scale = self.seal_priority_scale.clamp(0.4, 2.2);
        self.heal_urgency_scale = self.heal_urgency_scale.clamp(0.4, 2.2);
        self.revive_priority_scale = self.revive_priority_scale.clamp(0.4, 2.2);
        self.cleanse_priority_scale = self.cleanse_priority_scale.clamp(0.4, 2.2);
        self.pet_resummon_bonus = self.pet_resummon_bonus.clamp(-10.0, 95.0);
        self.max_same_turn_pet_summons = self.max_same_turn_pet_summons.clamp(1, 5);
        self.pet_skill_scale = self.pet_skill_scale.clamp(0.5, 2.2);
        self.speed_artifact_score = self.speed_artifact_score.clamp(0.0, 260.0);
        self.stat_artifact_score = self.stat_artifact_score.clamp(0.0, 220.0);
        self.emergency_artifact_score = self.emergency_artifact_score.clamp(0.0, 200.0);
        self.rage_snipe_scale = self.rage_snipe_scale.clamp(0.4, 2.2);
        self.medicine_feed_scale = self.medicine_feed_scale.clamp(0.4, 2.0);
        self.speed_pet_combo_bonus = self.speed_pet_combo_bonus.clamp(0.0, 60.0);
        self.hero_target_bonus = self.hero_target_bonus.clamp(-85.0, 85.0);
        self.healer_focus_bonus = self.healer_focus_bonus.clamp(-40.0, 80.0);
        self.rage_snipe_min_rage = self.rage_snipe_min_rage.clamp(60, 145);
        self.aoe_damage_scale = self.aoe_damage_scale.clamp(0.5, 2.0);
        self.coordinated_focus_bonus = self.coordinated_focus_bonus.clamp(0.0, 150.0);
        self.proactive_support_buff_bonus = self.proactive_support_buff_bonus.clamp(0.0, 160.0);
        self.rest_skill_penalty = self.rest_skill_penalty.clamp(0.0, 120.0);
    }
}

impl Default for UtilityWeights {
    fn default() -> Self {
        Self::legacy_baseline()
    }
}
