//! 10v10 Turn-Based Battle protocol types (5 characters + 5 active summon pets per side).

use game_data::{ClassId, FormationPos, Grade, MedicineCategory, PartyEffectKind};
use serde::{Deserialize, Serialize};

use crate::appearance::HeroAppearance;
use crate::pet_realm::WildCaptureMeta;
use crate::types::EquippedAppearanceEntry;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BattleContext {
    PvpWild { map_id: String },
    GuildWar { war_epoch: u32, map_id: String },
    PveActivity { activity_id: String, stage: u8 },
    PetRealm {
        map_id: String,
        is_hourly_boss: bool,
        spawn_id: Option<u64>,
    },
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

/// Authoritative battlefield persistence policy when a unit is truly defeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DeathExitPolicy {
    /// Unit remains down on field (`alive = false`) and may be revived (heroes, linked boss cores).
    #[default]
    StayCorpse,
    /// Unit immediately leaves the battlefield upon defeat and can never be revived
    /// (mandatory for all summons/pets and regular PVE monsters).
    ExitOnDeath,
}

/// Cause emitted with `BattleEvent::UnitExitedField` for client VFX & telemetry clarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitExitReason {
    Defeated,
    LinkedGroupWiped,
    PhantomCollapsed,
    Exorcised,
    Captured,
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
    CapturePet {
        target: UnitRef,
        tool_item_def_id: Option<String>,
    },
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

/// Public & Fog-of-War-ready Pet System v2 metadata carried on pet `BattleUnitSnapshot`s.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BattlePetMeta {
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub grade: Option<Grade>,
    #[serde(default)]
    pub rating_score: u16,
    #[serde(default)]
    pub burn_active: bool,
    #[serde(default)]
    pub wild_capture: Option<WildCaptureMeta>,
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
    #[serde(default)]
    pub formation_pos: FormationPos,
    #[serde(default)]
    pub party_effect: PartyEffectKind,
    #[serde(default)]
    pub equipped_appearances: Vec<EquippedAppearanceEntry>,
    #[serde(default)]
    pub appearance: Option<HeroAppearance>,
    #[serde(default)]
    pub pet_meta: Option<BattlePetMeta>,
    #[serde(default)]
    pub role_tag: Option<String>,
    #[serde(default)]
    pub linked_group: Option<String>,
    #[serde(default)]
    pub death_policy: DeathExitPolicy,
}

impl BattleUnitSnapshot {
    /// Borrow optional wild-pet capture metadata if this unit is a capturable wild summon.
    pub fn wild_capture_meta(&self) -> Option<&WildCaptureMeta> {
        self.pet_meta.as_ref().and_then(|m| m.wild_capture.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleCommandMarkEntry {
    pub target: UnitRef,
    pub mark_id: String,
    pub custom_label: String,
    pub set_by_char_id: u64,
    pub set_by_name: String,
    pub persist_on_down: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleSnapshot {
    pub battle_id: u64,
    pub context: BattleContext,
    pub turn: u16,
    pub turn_deadline_secs: u16,
    pub seed: u64,
    pub units: Vec<BattleUnitSnapshot>,
    #[serde(default)]
    pub encounter_summary: Option<String>,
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
    /// Lightweight presentation event emitted when a unit raises its active `Defend` stance.
    UnitDefended {
        unit: UnitRef,
    },
    /// Lightweight presentation event emitted when a target physically evades an attack (`轻身`).
    UnitDodged {
        actor: UnitRef,
        target: UnitRef,
    },
    /// Lightweight presentation event emitted when a unit succeeds in retreating from a PVE battle.
    UnitRetreated {
        actor: UnitRef,
        side: BattleSide,
    },
    /// Lightweight presentation event emitted when an alive pet is recalled to make room for a new summon.
    PetRecalled {
        owner: UnitRef,
        pet_unit: UnitRef,
        pet_name: String,
    },
    /// Emitted when a hero attempts to capture a wild summon in a Pet Realm battle.
    CaptureAttempted {
        actor: UnitRef,
        target: UnitRef,
        tool_item_def_id: Option<String>,
        rate_bps: u16,
        success: bool,
        escrowed_until_victory: bool,
        pet_name: String,
        grade: Option<Grade>,
    },
    /// Emitted when a defeated summon/pet, non-core monster, shattered triad, collapsed phantom,
    /// or captured wild creature immediately leaves the battlefield (`退场`).
    UnitExitedField {
        unit: UnitRef,
        reason: UnitExitReason,
    },
    /// Emitted when a daily encounter rule fires (e.g. 星宿护法互拉, 六十四卦破阵眼, 问道剑意).
    MechanicTriggered {
        rule_id: String,
        banner: String,
        affected_units: Vec<UnitRef>,
    },
    /// Emitted when an encounter mechanic dynamically reinforces/recasts a battlefield unit.
    UnitSpawned {
        unit: Box<BattleUnitSnapshot>,
        reason: String,
    },
}
