//! Combatant runtime state (`BattleUnit`) and serializable `BattleUnitInit`.

use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleUnitSnapshot, CombatStats, UnitRef};

use crate::artifacts::ArtifactLoadout;
use crate::battle::status::{
    matk_modifier_pct, mdef_modifier_pct, patk_modifier_pct, pdef_modifier_pct,
    speed_modifier_pct, StatusEffect,
};
use crate::battle::summons::BattlePetEntry;
use crate::battle::talents::SkillBuild;
use crate::medicines::{BattleMedicineTracker, MedicineTargetState};
use crate::pets::PetInstance;

pub const DEFAULT_MAX_RAGE: u16 = 150;

/// Serializable initialization record for a single combatant (slot `0..5` character, `5..10` pet).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleUnitInit {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub asset_id: String,
    pub stats: CombatStats,
    pub initial_hp: Option<u32>,
    pub initial_mp: Option<u32>,
    pub initial_rage: u16,
    pub initial_shield: u32,
    pub initial_statuses: Vec<StatusEffect>,
    pub skill_build: Option<SkillBuild>,
    pub artifacts: ArtifactLoadout,
    pub pet_roster: Vec<BattlePetEntry>,
}

impl BattleUnitInit {
    pub fn hero(
        unit_ref: UnitRef,
        name: impl Into<String>,
        class_id: ClassId,
        asset_id: impl Into<String>,
        stats: CombatStats,
    ) -> Self {
        Self {
            unit_ref,
            is_pet: false,
            name: name.into(),
            class_id: Some(class_id),
            asset_id: asset_id.into(),
            stats,
            initial_hp: None,
            initial_mp: None,
            initial_rage: 30,
            initial_shield: 0,
            initial_statuses: Vec::new(),
            skill_build: Some(SkillBuild::base_only(class_id)),
            artifacts: ArtifactLoadout::new(),
            pet_roster: Vec::new(),
        }
    }

    pub fn with_build(mut self, build: SkillBuild) -> Self {
        self.skill_build = Some(build);
        self
    }

    pub fn with_artifacts(mut self, artifacts: ArtifactLoadout) -> Self {
        self.artifacts = artifacts;
        self
    }

    /// Attach up to 5 pre-battle pets (assigned to loadout slots `0..len`, slot 0 auto-deploys at start).
    pub fn with_pet_roster(mut self, pets: Vec<PetInstance>) -> Self {
        self.pet_roster = pets
            .into_iter()
            .take(5)
            .enumerate()
            .map(|(idx, p)| BattlePetEntry::new(idx as u8, p))
            .collect();
        self
    }

    pub fn pet(
        unit_ref: UnitRef,
        name: impl Into<String>,
        asset_id: impl Into<String>,
        stats: CombatStats,
    ) -> Self {
        Self {
            unit_ref,
            is_pet: true,
            name: name.into(),
            class_id: None,
            asset_id: asset_id.into(),
            stats,
            initial_hp: None,
            initial_mp: None,
            initial_rage: 0,
            initial_shield: 0,
            initial_statuses: Vec::new(),
            skill_build: None,
            artifacts: ArtifactLoadout::new(),
            pet_roster: Vec::new(),
        }
    }
}

/// Outcome of applying incoming damage to a `BattleUnit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageResolution {
    pub hp_lost: u32,
    pub shield_absorbed: u32,
    pub survived_fatal_one_hp: bool,
    pub defeated: bool,
    pub rage_gained: i16,
}

/// Live deterministic combatant inside `BattleEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleUnit {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub asset_id: String,
    pub stats: CombatStats,
    pub hp: u32,
    pub mp: u32,
    pub rage: u16,
    pub max_rage: u16,
    pub shield: u32,
    pub alive: bool,
    pub survive_fatal_available: bool,
    pub defending: bool,
    pub protecting: Option<UnitRef>,
    pub summons_used: u8,
    pub active_pet_loadout_slot: Option<u8>,
    pub pet_roster: Vec<BattlePetEntry>,
    pub pet_traits: Vec<String>,
    pub summoned_on_turn: u16,
    pub seal_dr_stacks: u8,
    pub pending_delayed_strike: Option<UnitRef>,
    pub skill_build: Option<SkillBuild>,
    pub artifacts: ArtifactLoadout,
    pub medicine_tracker: BattleMedicineTracker,
    pub statuses: Vec<StatusEffect>,
}

impl BattleUnit {
    pub fn from_init(init: BattleUnitInit, data: &GameData) -> Self {
        let survive_fatal_available = init
            .class_id
            .and_then(|cid| data.class(cid))
            .map(|c| c.passive.survive_fatal_once)
            .unwrap_or(false);

        let mut stats = init.stats;
        let skill_build = init
            .skill_build
            .or_else(|| init.class_id.map(SkillBuild::base_only));

        // Apply passive stat talents (e.g., 灵虚「御风先机」: +3%/rank SPD, +2%/rank seal hit)
        if let Some(build) = &skill_build {
            let spd_rank = build.rank("lx_speed_mastery");
            if spd_rank > 0 {
                stats.spd =
                    (stats.spd as f32 * (1.0 + 0.03 * spd_rank as f32)).round() as u32;
                stats.seal_hit_pct = stats
                    .seal_hit_pct
                    .saturating_add((spd_rank as u16) * 2);
            }
            if build.rank("lx_seal_artifact") >= 2 || build.rank("lx_seal_medicine") >= 2 {
                stats.seal_hit_pct = stats.seal_hit_pct.saturating_add(5);
            }
        }

        let hp = init.initial_hp.unwrap_or(stats.hp).min(stats.hp);
        let mp = init.initial_mp.unwrap_or(stats.mp).min(stats.mp);

        Self {
            unit_ref: init.unit_ref,
            is_pet: init.is_pet,
            name: init.name,
            class_id: init.class_id,
            asset_id: init.asset_id,
            stats,
            hp,
            mp,
            rage: init.initial_rage.min(DEFAULT_MAX_RAGE),
            max_rage: DEFAULT_MAX_RAGE,
            shield: init.initial_shield,
            alive: hp > 0,
            survive_fatal_available,
            defending: false,
            protecting: None,
            summons_used: 0,
            active_pet_loadout_slot: None,
            pet_roster: init.pet_roster,
            pet_traits: Vec::new(),
            summoned_on_turn: 0,
            seal_dr_stacks: 0,
            pending_delayed_strike: None,
            skill_build,
            artifacts: init.artifacts,
            medicine_tracker: BattleMedicineTracker::new(),
            statuses: init.initial_statuses,
        }
    }

    pub fn talent_rank(&self, talent_id: &str) -> u8 {
        self.skill_build
            .as_ref()
            .map(|b| b.rank(talent_id))
            .unwrap_or(0)
    }

    pub fn has_pet_trait(&self, trait_key: &str) -> bool {
        self.pet_traits.iter().any(|t| t == trait_key)
    }

    pub fn effective_magic_crit_pct(&self) -> f32 {
        self.stats.crit_pct as f32 + crate::battle::status::magic_crit_bonus_pct(&self.statuses)
    }

    pub fn effective_speed(&self) -> f32 {
        let m = 1.0 + speed_modifier_pct(&self.statuses) / 100.0;
        (self.stats.spd as f32 * m).max(1.0)
    }

    pub fn effective_patk(&self) -> f32 {
        let m = 1.0 + patk_modifier_pct(&self.statuses) / 100.0;
        (self.stats.patk as f32 * m).max(1.0)
    }

    pub fn effective_pdef(&self) -> f32 {
        let m = 1.0 + pdef_modifier_pct(&self.statuses) / 100.0;
        (self.stats.pdef as f32 * m).max(1.0)
    }

    pub fn effective_matk(&self) -> f32 {
        let m = 1.0 + matk_modifier_pct(&self.statuses) / 100.0;
        (self.stats.matk as f32 * m).max(1.0)
    }

    pub fn effective_mdef(&self) -> f32 {
        let m = 1.0 + mdef_modifier_pct(&self.statuses) / 100.0;
        (self.stats.mdef as f32 * m).max(1.0)
    }

    /// Add or subtract rage clamped to `[0, max_rage]`, returning the actual signed delta.
    pub fn change_rage(&mut self, delta: i16) -> i16 {
        let before = self.rage as i32;
        let after = (before + delta as i32).clamp(0, self.max_rage as i32);
        self.rage = after as u16;
        (after - before) as i16
    }

    /// Apply raw post-mitigation damage with shield absorption + overflow to HP + fatal 1-HP hook.
    pub fn apply_damage(&mut self, raw_damage: u32, grant_rage: bool) -> DamageResolution {
        if !self.alive || raw_damage == 0 {
            return DamageResolution {
                hp_lost: 0,
                shield_absorbed: 0,
                survived_fatal_one_hp: false,
                defeated: false,
                rage_gained: 0,
            };
        }

        let shield_absorbed = raw_damage.min(self.shield);
        self.shield = self.shield.saturating_sub(shield_absorbed);
        let overflow = raw_damage.saturating_sub(shield_absorbed);

        let mut hp_lost = 0u32;
        let mut survived_fatal_one_hp = false;
        let mut defeated = false;

        if overflow > 0 {
            if overflow >= self.hp {
                if self.survive_fatal_available && self.hp > 0 {
                    self.survive_fatal_available = false;
                    hp_lost = self.hp.saturating_sub(1);
                    self.hp = 1;
                    survived_fatal_one_hp = true;
                } else {
                    hp_lost = self.hp;
                    self.hp = 0;
                    self.alive = false;
                    self.shield = 0;
                    defeated = true;
                }
            } else {
                self.hp -= overflow;
                hp_lost = overflow;
            }
        }

        let rage_gained = if grant_rage && self.alive && !self.is_pet && hp_lost > 0 {
            let ratio = hp_lost as f32 / self.stats.hp.max(1) as f32;
            let gain = (ratio * 55.0).round().clamp(2.0, 45.0) as i16;
            self.change_rage(gain)
        } else {
            0
        };

        DamageResolution {
            hp_lost,
            shield_absorbed,
            survived_fatal_one_hp,
            defeated,
            rage_gained,
        }
    }

    pub fn to_medicine_target(&self) -> MedicineTargetState {
        MedicineTargetState {
            unit_ref: self.unit_ref,
            hp: self.hp,
            max_hp: self.stats.hp,
            mp: self.mp,
            max_mp: self.stats.mp,
            alive: self.alive,
            statuses: self.statuses.iter().map(StatusEffect::to_view).collect(),
            tracker: self.medicine_tracker.clone(),
        }
    }

    pub fn sync_from_medicine_target(&mut self, state: &MedicineTargetState) {
        self.hp = state.hp.min(self.stats.hp);
        self.mp = state.mp.min(self.stats.mp);
        self.alive = state.alive;
        self.statuses = state
            .statuses
            .iter()
            .cloned()
            .map(StatusEffect::from_view)
            .collect();
        self.medicine_tracker = state.tracker.clone();
    }

    pub fn to_snapshot(&self) -> BattleUnitSnapshot {
        BattleUnitSnapshot {
            unit_ref: self.unit_ref,
            is_pet: self.is_pet,
            name: self.name.clone(),
            class_id: self.class_id,
            asset_id: self.asset_id.clone(),
            hp: self.hp,
            max_hp: self.stats.hp,
            mp: self.mp,
            max_mp: self.stats.mp,
            rage: self.rage,
            max_rage: self.max_rage,
            shield: self.shield,
            alive: self.alive,
            summons_used: self.summons_used,
            medicines_used: self.medicine_tracker.battle_used,
            turn_medicines_taken: self.medicine_tracker.turn_used,
            statuses: self.statuses.iter().map(StatusEffect::to_view).collect(),
        }
    }
}
