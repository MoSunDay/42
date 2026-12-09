//! 10v10 Turn-Based Battle protocol types (5 characters + 5 active summon pets per side).

use game_data::{ClassId, MedicineCategory};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BattleContext {
    PvpWild { map_id: String },
    GuildWar { war_epoch: u32, map_id: String },
    PveActivity { activity_id: String, stage: u8 },
}

impl BattleContext {
    /// Artifacts consume 1 charge per cast strictly in PVP contexts.
    pub const fn is_pvp(&self) -> bool {
        matches!(self, Self::PvpWild { .. } | Self::GuildWar { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BattleSide {
    TeamA,
    TeamB,
}

/// Slot index within a side: 0..5 = characters, 5..10 = their active front-row summon pets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UnitRef {
    pub side: BattleSide,
    pub slot: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnCommand {
    BasicAttack { target: UnitRef },
    UseSkill { skill_id: String, target: UnitRef },
    UseArtifact { artifact_slot: u8, target: UnitRef },
    UseMedicine { medicine_id: String, target: UnitRef },
    SummonPet { loadout_slot: u8 },
    Defend,
    Protect { ally: UnitRef },
    Retreat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoCombatPreset {
    Manual,
    Conservative,
    Balanced,
    GuildWarAllIn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusEffectView {
    pub key: String,
    pub remaining_turns: u8,
    pub value: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleUnitSnapshot {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub asset_id: String,
    pub hp: u32,
    pub max_hp: u32,
    pub mp: u32,
    pub max_mp: u32,
    pub rage: u16,
    pub max_rage: u16,
    pub shield: u32,
    pub alive: bool,
    pub summons_used: u8,      // out of 5 max summons
    pub medicines_used: u8,    // out of 10 max medicines per battle
    pub turn_medicines_taken: u8, // resets each turn; >=2 triggers 25/50/75/100% decay
    pub statuses: Vec<StatusEffectView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleSnapshot {
    pub battle_id: u64,
    pub context: BattleContext,
    pub turn: u16,
    pub turn_deadline_secs: u16,
    pub seed: u64,
    pub units: Vec<BattleUnitSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BattleEvent {
    TurnStarted {
        turn: u16,
    },
    SkillCast {
        actor: UnitRef,
        skill_id: String,
        mp_spent: u32,
    },
    ArtifactCast {
        actor: UnitRef,
        artifact_id: String,
        rage_spent: u16,
        pvp_charge_consumed: bool,
        remaining_charges: u16,
    },
    DamageDealt {
        actor: UnitRef,
        target: UnitRef,
        amount: u32,
        shield_absorbed: u32,
        is_crit: bool,
        is_magic_combo: bool,
        protected_by: Option<UnitRef>,
    },
    Healed {
        actor: UnitRef,
        target: UnitRef,
        amount: u32,
    },
    MpChanged {
        target: UnitRef,
        delta: i32,
    },
    RageChanged {
        target: UnitRef,
        delta: i16,
    },
    StatusApplied {
        actor: UnitRef,
        target: UnitRef,
        status_key: String,
        turns: u8,
        resisted: bool,
    },
    StatusCleansed {
        actor: UnitRef,
        target: UnitRef,
        removed_keys: Vec<String>,
    },
    Revived {
        actor: UnitRef,
        target: UnitRef,
        hp_restored: u32,
    },
    SurvivedFatalOneHp {
        unit: UnitRef,
    },
    MedicineApplied {
        actor: UnitRef,
        target: UnitRef,
        medicine_id: String,
        category: MedicineCategory,
        battle_count: u8,
        turn_count: u8,
        reduction_pct: u8,
        effective_value: u32,
        succeeded: bool,
    },
    MedicineResisted {
        actor: UnitRef,
        target: UnitRef,
        medicine_id: String,
        turn_count: u8,
        reduction_pct: u8,
        fully_negated: bool,
    },
    PetSummoned {
        owner: UnitRef,
        pet_unit: UnitRef,
        pet_name: String,
        summons_used: u8,
    },
    UnitDefeated {
        unit: UnitRef,
    },
    ActionSkipped {
        actor: UnitRef,
        reason: String,
    },
    TurnEnded {
        turn: u16,
    },
    BattleFinished {
        winner: Option<BattleSide>,
        total_turns: u16,
    },
}
