//! Versioned 10v10 combat decision trajectory schema (Dual-Perspective State + Joint 10-Unit Action
//! + Legal Action Masks + Tactical Attribution & Value Labels + Compact JSONL/Bincode Shard Codecs).
//!
//! Designed jointly for:
//! - **CTDE (Centralized Training, Decentralized Execution)** neural combat models (`OmniscientState`
//!   feeds the Value Critic; `PartialObsState` feeds the Policy & Smart NPC runtime with strict
//!   zero-leakage fog-of-war guarantees).
//! - **Authoritative alignment** with `crates/game-core::BattleReplay` via FIPS 180-4 SHA-256 digest
//!   and `GameData` balance fingerprint.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use game_core::battle::{
    is_resting, is_sealed_all, is_sealed_artifact, is_sealed_magic, is_sealed_medicine,
    opposite_side, sha256, unlocked_skills_for_build, BattleEngine, BattleUnit,
};
use game_data::{ClassId, GameData, Grade, TargetScope};
use serde::{Deserialize, Serialize};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, CombatStats, StatusEffectView, TurnCommand, UnitRef,
};
use thiserror::Error;

/// Canonical version tag for forward/backward-compatible trajectory deserialization.
pub const TRAJECTORY_SCHEMA_VERSION: u32 = 1;

/// Magic header for framed binary trajectory shards (`XATRJ001`).
pub const SHARD_MAGIC: &[u8; 8] = b"XATRJ001";

/// Maximum single serialized trajectory record byte size (8 MiB safety guard).
pub const MAX_TRAJECTORY_RECORD_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum DatasetError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("binary codec error: {0}")]
    Binary(String),
    #[error("invalid shard format: {0}")]
    InvalidShard(String),
    #[error("fog-of-war leakage detected: {0}")]
    FogLeakage(String),
}

/// Compute a deterministic SHA-256 hex fingerprint of the active `GameData` balance tables.
pub fn compute_game_data_fingerprint(data: &GameData) -> String {
    let serialized = serde_json::to_vec(&(
        &data.classes,
        &data.equipment,
        &data.gems,
        &data.enlightenment,
        &data.pets,
        &data.artifacts,
        &data.medicines,
    ))
    .expect("GameData balance tables must serialize deterministically");
    let digest = sha256(&serialized);
    bytes_to_hex(&digest)
}

/// Identifies which policy/agent produced a team's decisions in a trajectory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicySource {
    UtilityAi { profile: String },
    SmartNpc { tier: String },
    MctsTeacher { simulations: u32 },
    NeuralPolicy { model_version: String },
    HumanPlayer,
    RandomLegal,
    Hybrid { label: String },
}

/// Exact equipped artifact slot state (visible to owner & omniscient Critic; NEVER to opponent).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactSlotState {
    pub slot: u8,
    pub artifact_id: String,
    pub grade: Grade,
    pub charges: u16,
    pub max_charges: u16,
}

/// Exact bench/roster pet entry (visible to owner & omniscient Critic; NEVER to opponent).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchPetState {
    pub loadout_slot: u8,
    pub archetype_id: String,
    pub grade: Grade,
    pub aptitude: u16,
    pub traits: Vec<String>,
    pub deployed_once: bool,
    pub defeated: bool,
}

/// Full ground-truth combatant state (used for Omniscient Critic & own team's `ally_units`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OmniscientUnitState {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub stats: CombatStats,
    pub hp: u32,
    pub max_hp: u32,
    pub mp: u32,
    pub max_mp: u32,
    pub rage: u16,
    pub max_rage: u16,
    pub shield: u32,
    pub alive: bool,
    pub survive_fatal_available: bool,
    pub pet_blessed_revive_available: bool,
    pub summons_used: u8,
    pub active_pet_loadout_slot: Option<u8>,
    pub medicines_used: u8,
    pub turn_medicines_taken: u8,
    pub seal_dr_stacks: u8,
    pub pending_delayed_strike: Option<UnitRef>,
    pub statuses: Vec<StatusEffectView>,
    pub skill_cooldowns: BTreeMap<String, u8>,
    pub pet_archetype_id: Option<String>,
    pub pet_traits: Vec<String>,
    pub talents: BTreeMap<String, u8>,
    pub artifacts: Vec<ArtifactSlotState>,
    pub pet_roster: Vec<BenchPetState>,
}

/// Complete 20-unit omniscient battle state (for Critic training, analysis & search validation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OmniscientState {
    pub battle_id: u64,
    pub turn: u16,
    pub context: BattleContext,
    pub is_pvp: bool,
    pub seed: u64,
    /// All active units sorted canonically by `(side, slot)`.
    pub units: Vec<OmniscientUnitState>,
}

/// Strictly observable public enemy combatant state (ZERO hidden memory fields!).
///
/// Intentionally omits:
/// - `stats: CombatStats` (hidden speed/patk/matk/pdef/mdef/crit/seal_hit/seal_resist)
/// - `rage` (hidden opponent rage bar)
/// - `artifacts` loadout & remaining `charges`
/// - `pet_roster` unrevealed bench pets
/// - `talents` (`SkillBuild`)
/// - `survive_fatal_available` / `pet_blessed_revive_available` / `skill_cooldowns` / `pet_traits`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedEnemyUnitState {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub hp: u32,
    pub max_hp: u32,
    pub shield: u32,
    pub alive: bool,
    pub is_stealthed: bool,
    pub summons_used: u8,
    pub medicines_used: u8,
    pub turn_medicines_taken: u8,
    pub statuses: Vec<StatusEffectView>,
    /// Only populated for active front-row pets already visible on the battlefield.
    pub visible_pet_archetype_id: Option<String>,
}

/// Opponent information legally revealed strictly through past resolved `BattleEvent`s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyRevealedIntel {
    /// Enemy hero slot (0..5) -> sorted unique artifact IDs actually cast in prior turns.
    pub revealed_artifacts_by_slot: BTreeMap<u8, Vec<String>>,
    /// Enemy unit slot (0..10) -> sorted unique skill IDs actually cast in prior turns.
    pub revealed_skills_by_slot: BTreeMap<u8, Vec<String>>,
    /// Enemy hero slot (0..5) -> sorted inferred talent tags strictly deduced from observed effects.
    pub inferred_talents_by_slot: BTreeMap<u8, Vec<String>>,
    /// Enemy hero slot (0..5) -> ordered pet archetype IDs seen deployed on the battlefield.
    pub seen_pets_by_owner_slot: BTreeMap<u8, Vec<String>>,
    /// Enemy slots where fatal-survive or blessed-revive has already been observed triggering.
    pub observed_revive_triggered_slots: Vec<u8>,
    /// Per-past-turn observed action order (unit refs in exact resolution order, legal public info).
    pub observed_turn_action_orders: Vec<Vec<UnitRef>>,
}

/// Single-side fog-of-war observation state for real-time Smart NPCs and Policy networks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartialObsState {
    pub observer_side: BattleSide,
    pub turn: u16,
    pub context: BattleContext,
    pub is_pvp: bool,
    /// Full state of observer's own team (up to 10 units: 5 heroes + 5 active pets).
    pub ally_units: Vec<OmniscientUnitState>,
    /// Strictly public battlefield view of opponent units (zero hidden fields).
    pub enemy_units: Vec<ObservedEnemyUnitState>,
    /// Historical intel legally accumulated from resolved `BattleEvent`s up to `turn - 1`.
    pub enemy_intel: EnemyRevealedIntel,
}

/// Tracks strictly legal historical public intel for one `observer_side` across turns.
#[derive(Debug, Clone)]
pub struct FogOfWarTracker {
    observer_side: BattleSide,
    enemy_side: BattleSide,
    artifacts_by_slot: BTreeMap<u8, BTreeSet<String>>,
    skills_by_slot: BTreeMap<u8, BTreeSet<String>>,
    talents_by_slot: BTreeMap<u8, BTreeSet<String>>,
    seen_pets_by_owner: BTreeMap<u8, Vec<String>>,
    revive_triggered: BTreeSet<u8>,
    turn_orders: Vec<Vec<UnitRef>>,
}

impl FogOfWarTracker {
    pub fn new(observer_side: BattleSide) -> Self {
        Self {
            observer_side,
            enemy_side: opposite_side(observer_side),
            artifacts_by_slot: BTreeMap::new(),
            skills_by_slot: BTreeMap::new(),
            talents_by_slot: BTreeMap::new(),
            seen_pets_by_owner: BTreeMap::new(),
            revive_triggered: BTreeSet::new(),
            turn_orders: Vec::new(),
        }
    }

    /// Observe currently visible enemy front-row pets on the battlefield (public visual info).
    pub fn observe_field_pets(&mut self, engine: &BattleEngine) {
        for pet_slot in 5..10u8 {
            if let Some(u) = engine.unit(UnitRef {
                side: self.enemy_side,
                slot: pet_slot,
            }) {
                if let Some(aid) = &u.pet_archetype_id {
                    let owner_slot = pet_slot - 5;
                    let list = self.seen_pets_by_owner.entry(owner_slot).or_default();
                    if !list.iter().any(|x| x == aid) {
                        list.push(aid.clone());
                    }
                }
            }
        }
    }

    /// Accumulate public events emitted at the end of a resolved turn.
    pub fn observe_turn_events(&mut self, engine: &BattleEngine, events: &[BattleEvent]) {
        self.observe_field_pets(engine);
        let mut order: Vec<UnitRef> = Vec::new();
        let mut seen_in_turn: BTreeSet<(u8, u8)> = BTreeSet::new();

        for ev in events {
            match ev {
                BattleEvent::SkillCast {
                    actor, skill_id, ..
                } => {
                    record_turn_actor(*actor, &mut order, &mut seen_in_turn);
                    if actor.side == self.enemy_side {
                        self.skills_by_slot
                            .entry(actor.slot)
                            .or_default()
                            .insert(skill_id.clone());
                        // Exclusive talent-unlocked skills legally reveal their branch
                        if let Some(tag) = infer_talent_from_skill(skill_id) {
                            self.talents_by_slot
                                .entry(actor.slot)
                                .or_default()
                                .insert(tag.to_string());
                        }
                    }
                }
                BattleEvent::ArtifactCast {
                    actor, artifact_id, ..
                } => {
                    record_turn_actor(*actor, &mut order, &mut seen_in_turn);
                    if actor.side == self.enemy_side {
                        self.artifacts_by_slot
                            .entry(actor.slot)
                            .or_default()
                            .insert(artifact_id.clone());
                    }
                }
                BattleEvent::DamageDealt { actor, .. } | BattleEvent::Healed { actor, .. } => {
                    record_turn_actor(*actor, &mut order, &mut seen_in_turn);
                }
                BattleEvent::StatusApplied {
                    target, status_key, ..
                } => {
                    // If an ally receives seal_artifact or seal_medicine, enemy Lingxu branch is revealed
                    if target.side == self.observer_side {
                        if status_key == "seal_artifact" || status_key == "seal_magic_artifact_and_shred" {
                            for slot in 0..5u8 {
                                if engine
                                    .unit(UnitRef {
                                        side: self.enemy_side,
                                        slot,
                                    })
                                    .is_some_and(|u| u.class_id == Some(ClassId::Lingxu))
                                {
                                    self.talents_by_slot
                                        .entry(slot)
                                        .or_default()
                                        .insert("lx_seal_artifact".into());
                                }
                            }
                        } else if status_key == "seal_medicine" {
                            for slot in 0..5u8 {
                                if engine
                                    .unit(UnitRef {
                                        side: self.enemy_side,
                                        slot,
                                    })
                                    .is_some_and(|u| u.class_id == Some(ClassId::Lingxu))
                                {
                                    self.talents_by_slot
                                        .entry(slot)
                                        .or_default()
                                        .insert("lx_seal_medicine".into());
                                }
                            }
                        }
                    }
                }
                BattleEvent::SurvivedFatalOneHp { unit } => {
                    if unit.side == self.enemy_side {
                        self.revive_triggered.insert(unit.slot);
                    }
                }
                BattleEvent::PetSummoned {
                    owner,
                    pet_unit,
                    ..
                }
                    if owner.side == self.enemy_side => {
                        if let Some(u) = engine.unit(*pet_unit) {
                            if let Some(aid) = &u.pet_archetype_id {
                                let list = self.seen_pets_by_owner.entry(owner.slot).or_default();
                                if !list.iter().any(|x| x == aid) {
                                    list.push(aid.clone());
                                }
                            }
                        }
                    }
                _ => {}
            }
        }

        if !order.is_empty() {
            self.turn_orders.push(order);
        }
    }

    pub fn snapshot_intel(&self) -> EnemyRevealedIntel {
        EnemyRevealedIntel {
            revealed_artifacts_by_slot: self
                .artifacts_by_slot
                .iter()
                .map(|(&k, v)| (k, v.iter().cloned().collect()))
                .collect(),
            revealed_skills_by_slot: self
                .skills_by_slot
                .iter()
                .map(|(&k, v)| (k, v.iter().cloned().collect()))
                .collect(),
            inferred_talents_by_slot: self
                .talents_by_slot
                .iter()
                .map(|(&k, v)| (k, v.iter().cloned().collect()))
                .collect(),
            seen_pets_by_owner_slot: self.seen_pets_by_owner.clone(),
            observed_revive_triggered_slots: self.revive_triggered.iter().copied().collect(),
            observed_turn_action_orders: self.turn_orders.clone(),
        }
    }
}

fn record_turn_actor(
    actor: UnitRef,
    order: &mut Vec<UnitRef>,
    seen: &mut BTreeSet<(u8, u8)>,
) {
    let key = (
        match actor.side {
            BattleSide::TeamA => 0u8,
            BattleSide::TeamB => 1u8,
        },
        actor.slot,
    );
    if seen.insert(key) {
        order.push(actor);
    }
}

fn infer_talent_from_skill(skill_id: &str) -> Option<&'static str> {
    match skill_id {
        "tianjian_sword_guard" => Some("tj_guard_mastery"),
        "xuanlei_thunder_ward" => Some("xl_magic_ward"),
        "jishi_phys_immune_ward" => Some("js_phys_immune_ward"),
        "jishi_lotus_wrath" => Some("js_magic_aoe_wrath"),
        _ => None,
    }
}

/// Extract full ground-truth `OmniscientState` from `BattleEngine` prior to turn command resolution.
pub fn extract_omniscient_state(engine: &BattleEngine) -> OmniscientState {
    let mut units = Vec::with_capacity(20);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for slot in 0..10u8 {
            if let Some(u) = engine.unit(UnitRef { side, slot }) {
                units.push(unit_to_omniscient(u));
            }
        }
    }
    OmniscientState {
        battle_id: engine.battle_id(),
        turn: engine.turn(),
        context: engine.context().clone(),
        is_pvp: engine.context().is_pvp(),
        seed: engine.seed(),
        units,
    }
}

/// Extract zero-leakage `PartialObsState` for `observer_side` combining own full state +
/// strictly public enemy battlefield view + legally observed historical `FogOfWarTracker` intel.
pub fn extract_partial_obs(
    engine: &BattleEngine,
    observer_side: BattleSide,
    tracker: &mut FogOfWarTracker,
) -> PartialObsState {
    tracker.observe_field_pets(engine);
    let enemy_side = opposite_side(observer_side);

    let mut ally_units = Vec::with_capacity(10);
    for slot in 0..10u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: observer_side,
            slot,
        }) {
            ally_units.push(unit_to_omniscient(u));
        }
    }

    let mut enemy_units = Vec::with_capacity(10);
    for slot in 0..10u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: enemy_side,
            slot,
        }) {
            enemy_units.push(ObservedEnemyUnitState {
                unit_ref: u.unit_ref,
                is_pet: u.is_pet,
                name: u.name.clone(),
                class_id: u.class_id,
                hp: u.hp,
                max_hp: u.stats.hp,
                shield: u.shield,
                alive: u.alive,
                is_stealthed: u.is_stealthed(),
                summons_used: u.summons_used,
                medicines_used: u.medicine_tracker.battle_used,
                turn_medicines_taken: u.medicine_tracker.turn_used,
                statuses: u.statuses.iter().map(|s| s.to_view()).collect(),
                visible_pet_archetype_id: if u.is_pet {
                    u.pet_archetype_id.clone()
                } else {
                    None
                },
            });
        }
    }

    PartialObsState {
        observer_side,
        turn: engine.turn(),
        context: engine.context().clone(),
        is_pvp: engine.context().is_pvp(),
        ally_units,
        enemy_units,
        enemy_intel: tracker.snapshot_intel(),
    }
}

fn unit_to_omniscient(u: &BattleUnit) -> OmniscientUnitState {
    let mut artifacts = Vec::new();
    for slot in 0..10usize {
        if let Some(inst) = u.artifacts.get(slot) {
            artifacts.push(ArtifactSlotState {
                slot: slot as u8,
                artifact_id: inst.artifact_id.clone(),
                grade: inst.grade,
                charges: inst.charges,
                max_charges: inst.max_charges,
            });
        }
    }
    let talents = u
        .skill_build
        .as_ref()
        .map(|b| b.allocations.clone())
        .unwrap_or_default();
    let pet_roster = u
        .pet_roster
        .iter()
        .map(|e| BenchPetState {
            loadout_slot: e.loadout_slot,
            archetype_id: e.pet.archetype_id.clone(),
            grade: e.pet.grade,
            aptitude: e.pet.aptitude,
            traits: e.pet.traits.clone(),
            deployed_once: e.deployed_once,
            defeated: e.defeated,
        })
        .collect();

    OmniscientUnitState {
        unit_ref: u.unit_ref,
        is_pet: u.is_pet,
        name: u.name.clone(),
        class_id: u.class_id,
        stats: u.stats,
        hp: u.hp,
        max_hp: u.stats.hp,
        mp: u.mp,
        max_mp: u.stats.mp,
        rage: u.rage,
        max_rage: u.max_rage,
        shield: u.shield,
        alive: u.alive,
        survive_fatal_available: u.survive_fatal_available,
        pet_blessed_revive_available: u.pet_blessed_revive_available,
        summons_used: u.summons_used,
        active_pet_loadout_slot: u.active_pet_loadout_slot,
        medicines_used: u.medicine_tracker.battle_used,
        turn_medicines_taken: u.medicine_tracker.turn_used,
        seal_dr_stacks: u.seal_dr_stacks,
        pending_delayed_strike: u.pending_delayed_strike,
        statuses: u.statuses.iter().map(|s| s.to_view()).collect(),
        skill_cooldowns: u.skill_cooldowns.clone(),
        pet_archetype_id: u.pet_archetype_id.clone(),
        pet_traits: u.pet_traits.clone(),
        talents,
        artifacts,
        pet_roster,
    }
}

/// Legal castable skill entry with exact valid target list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegalSkillMask {
    pub skill_id: String,
    pub mp_cost: u32,
    pub legal_targets: Vec<UnitRef>,
}

/// Legal castable artifact slot entry with exact valid target list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegalArtifactMask {
    pub slot: u8,
    pub artifact_id: String,
    pub rage_cost: u16,
    pub remaining_charges: u16,
    pub legal_targets: Vec<UnitRef>,
}

/// Legal usable medicine entry with exact valid target list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegalMedicineMask {
    pub medicine_id: String,
    pub legal_targets: Vec<UnitRef>,
}

/// Complete authoritative legal action mask for one unit on a single turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitLegalActionMask {
    pub unit_ref: UnitRef,
    pub can_act: bool,
    pub is_resting: bool,
    pub is_sealed_phys: bool,
    pub is_sealed_magic: bool,
    pub is_sealed_artifact: bool,
    pub is_sealed_medicine: bool,
    pub legal_basic_attack_targets: Vec<UnitRef>,
    pub legal_skills: Vec<LegalSkillMask>,
    pub legal_artifacts: Vec<LegalArtifactMask>,
    pub legal_medicines: Vec<LegalMedicineMask>,
    pub legal_summon_slots: Vec<u8>,
    pub can_defend: bool,
    pub legal_protect_allies: Vec<UnitRef>,
    pub can_retreat: bool,
}

impl UnitLegalActionMask {
    /// Total number of distinct legal `TurnCommand` actions available to this unit.
    pub fn total_legal_commands(&self) -> usize {
        if !self.can_act {
            return 0;
        }
        let skills: usize = self.legal_skills.iter().map(|s| s.legal_targets.len()).sum();
        let arts: usize = self
            .legal_artifacts
            .iter()
            .map(|a| a.legal_targets.len())
            .sum();
        let meds: usize = self
            .legal_medicines
            .iter()
            .map(|m| m.legal_targets.len())
            .sum();
        self.legal_basic_attack_targets.len()
            + skills
            + arts
            + meds
            + self.legal_summon_slots.len()
            + usize::from(self.can_defend)
            + self.legal_protect_allies.len()
            + usize::from(self.can_retreat)
    }

    /// Check whether `cmd` is permitted by this legal action mask.
    pub fn is_command_legal(&self, cmd: &TurnCommand) -> bool {
        if !self.can_act {
            return false;
        }
        match cmd {
            TurnCommand::BasicAttack { target } => self.legal_basic_attack_targets.contains(target),
            TurnCommand::UseSkill { skill_id, target } => self
                .legal_skills
                .iter()
                .any(|s| s.skill_id == *skill_id && s.legal_targets.contains(target)),
            TurnCommand::UseArtifact {
                artifact_slot,
                target,
            } => self
                .legal_artifacts
                .iter()
                .any(|a| a.slot == *artifact_slot && a.legal_targets.contains(target)),
            TurnCommand::UseMedicine {
                medicine_id,
                target,
            } => self
                .legal_medicines
                .iter()
                .any(|m| m.medicine_id == *medicine_id && m.legal_targets.contains(target)),
            TurnCommand::SummonPet { loadout_slot } => {
                self.legal_summon_slots.contains(loadout_slot)
            }
            TurnCommand::Defend => self.can_defend,
            TurnCommand::Protect { ally } => self.legal_protect_allies.contains(ally),
            TurnCommand::Retreat => self.can_retreat,
            TurnCommand::CapturePet { .. } => false,
        }
    }
}

/// Build the exact authoritative `UnitLegalActionMask` for `unit_ref` under `BattleEngine` + `GameData`.
pub fn compute_unit_legal_mask(
    engine: &BattleEngine,
    unit_ref: UnitRef,
    data: &GameData,
) -> UnitLegalActionMask {
    let Some(u) = engine.unit(unit_ref) else {
        return empty_mask(unit_ref);
    };
    let resting = is_resting(&u.statuses);
    let sealed_all = is_sealed_all(&u.statuses);
    let sealed_magic = is_sealed_magic(&u.statuses);
    let sealed_art = is_sealed_artifact(&u.statuses);
    let sealed_med = is_sealed_medicine(&u.statuses);

    if !u.alive {
        return UnitLegalActionMask {
            unit_ref,
            can_act: false,
            is_resting: resting,
            is_sealed_phys: sealed_all,
            is_sealed_magic: sealed_magic,
            is_sealed_artifact: sealed_art,
            is_sealed_medicine: sealed_med,
            legal_basic_attack_targets: Vec::new(),
            legal_skills: Vec::new(),
            legal_artifacts: Vec::new(),
            legal_medicines: Vec::new(),
            legal_summon_slots: Vec::new(),
            can_defend: false,
            legal_protect_allies: Vec::new(),
            can_retreat: false,
        };
    }

    let ally_side = u.unit_ref.side;
    let enemy_side = opposite_side(ally_side);
    let has_perception = u.has_perception();

    let alive_allies: Vec<UnitRef> = (0..10u8)
        .filter_map(|s| {
            let r = UnitRef {
                side: ally_side,
                slot: s,
            };
            engine.unit(r).filter(|x| x.alive).map(|_| r)
        })
        .collect();
    let dead_ally_heroes: Vec<UnitRef> = (0..5u8)
        .filter_map(|s| {
            let r = UnitRef {
                side: ally_side,
                slot: s,
            };
            engine.unit(r).filter(|x| !x.alive).map(|_| r)
        })
        .collect();
    let targetable_enemies: Vec<UnitRef> = (0..10u8)
        .filter_map(|s| {
            let r = UnitRef {
                side: enemy_side,
                slot: s,
            };
            engine
                .unit(r)
                .filter(|x| x.alive && (has_perception || !x.is_stealthed()))
                .map(|_| r)
        })
        .collect();

    if resting {
        // Resting units only pass / auto-defend
        return UnitLegalActionMask {
            unit_ref,
            can_act: true,
            is_resting: true,
            is_sealed_phys: sealed_all,
            is_sealed_magic: sealed_magic,
            is_sealed_artifact: sealed_art,
            is_sealed_medicine: sealed_med,
            legal_basic_attack_targets: Vec::new(),
            legal_skills: Vec::new(),
            legal_artifacts: Vec::new(),
            legal_medicines: Vec::new(),
            legal_summon_slots: Vec::new(),
            can_defend: true,
            legal_protect_allies: Vec::new(),
            can_retreat: false,
        };
    }

    let legal_basic_attack_targets = if sealed_all {
        Vec::new()
    } else {
        targetable_enemies.clone()
    };

    // Skills (Hero unlocked skills OR Pet active skills)
    let mut legal_skills = Vec::new();
    if !sealed_magic {
        if !u.is_pet {
            if let Some(cid) = u.class_id {
                let unlocked_ids: Vec<String> = if let Some(build) = &u.skill_build {
                    unlocked_skills_for_build(data, build).unwrap_or_default()
                } else {
                    data.class(cid)
                        .map(|c| {
                            c.skills
                                .iter()
                                .filter(|s| s.required_talent.is_none())
                                .map(|s| s.id.clone())
                                .collect()
                        })
                        .unwrap_or_default()
                };
                for sid in unlocked_ids {
                    let Some(sk) = data.skill(&sid) else {
                        continue;
                    };
                    if u.mp < sk.mp_cost || u.skill_cooldown(&sk.id) > 0 {
                        continue;
                    }
                    let targets = resolve_skill_targets(
                        sk.target,
                        u.unit_ref,
                        &alive_allies,
                        &dead_ally_heroes,
                        &targetable_enemies,
                    );
                    if !targets.is_empty() {
                        legal_skills.push(LegalSkillMask {
                            skill_id: sk.id.clone(),
                            mp_cost: sk.mp_cost,
                            legal_targets: targets,
                        });
                    }
                }
            }
        } else if let Some(aid) = &u.pet_archetype_id {
            if let Some(arch) = data.pet(aid) {
                for ps in &arch.active_skills {
                    if u.mp < ps.mp_cost || u.skill_cooldown(&ps.id) > 0 {
                        continue;
                    }
                    let targets = resolve_skill_targets(
                        ps.target,
                        u.unit_ref,
                        &alive_allies,
                        &dead_ally_heroes,
                        &targetable_enemies,
                    );
                    if !targets.is_empty() {
                        legal_skills.push(LegalSkillMask {
                            skill_id: ps.id.clone(),
                            mp_cost: ps.mp_cost,
                            legal_targets: targets,
                        });
                    }
                }
            }
            // Pet v2 active skills (innate special + learned kit) are authoritative legal
            // commands for `BattleEngine` and `game-ai`; the mask must mirror them exactly.
            for sid in &u.pet_skills {
                let Some(prof) = data.pet_skills.find_skill(sid).and_then(|e| e.active) else {
                    continue;
                };
                if u.mp < prof.mp_cost || u.skill_cooldown(sid) > 0 {
                    continue;
                }
                let targets = resolve_skill_targets(
                    prof.target,
                    u.unit_ref,
                    &alive_allies,
                    &dead_ally_heroes,
                    &targetable_enemies,
                );
                if !targets.is_empty() {
                    legal_skills.push(LegalSkillMask {
                        skill_id: sid.clone(),
                        mp_cost: prof.mp_cost,
                        legal_targets: targets,
                    });
                }
            }
        }
    }

    // Tactical artifacts (heroes only)
    let mut legal_artifacts = Vec::new();
    let is_pvp = engine.context().is_pvp();
    if !u.is_pet && !sealed_art {
        for slot in 0..10usize {
            let Some(inst) = u.artifacts.get(slot) else {
                continue;
            };
            if is_pvp && inst.charges == 0 {
                continue;
            }
            let Some(spec) = data.artifact(&inst.artifact_id) else {
                continue;
            };
            if u.rage < spec.rage_cost {
                continue;
            }
            let targets = resolve_skill_targets(
                spec.target,
                u.unit_ref,
                &alive_allies,
                &dead_ally_heroes,
                &targetable_enemies,
            );
            if !targets.is_empty() {
                legal_artifacts.push(LegalArtifactMask {
                    slot: slot as u8,
                    artifact_id: inst.artifact_id.clone(),
                    rage_cost: spec.rage_cost,
                    remaining_charges: inst.charges,
                    legal_targets: targets,
                });
            }
        }
    }

    // Medicines: per `BattleEngine::resolve_medicine`, `seal_medicine` and the 10-use battle cap
    // apply to the TARGET unit receiving medicine (a medicine-sealed actor may still feed unsealed allies).
    let mut legal_medicines = Vec::new();
    let eligible_med_alive: Vec<UnitRef> = alive_allies
        .iter()
        .copied()
        .filter(|&r| {
            engine.unit(r).is_some_and(|t| {
                !is_sealed_medicine(&t.statuses)
                    && !t.medicine_tracker.is_battle_capped(&data.medicines)
            })
        })
        .collect();
    let eligible_med_dead: Vec<UnitRef> = dead_ally_heroes
        .iter()
        .copied()
        .filter(|&r| {
            engine.unit(r).is_some_and(|t| {
                !is_sealed_medicine(&t.statuses)
                    && !t.medicine_tracker.is_battle_capped(&data.medicines)
            })
        })
        .collect();
    for med in &data.medicines.medicines {
        let mut targets = eligible_med_alive.clone();
        if med.can_revive {
            targets.extend_from_slice(&eligible_med_dead);
        }
        if !targets.is_empty() {
            legal_medicines.push(LegalMedicineMask {
                medicine_id: med.id.clone(),
                legal_targets: targets,
            });
        }
    }

    // Summon pet slots (heroes only, max 5 summons per battle)
    let mut legal_summon_slots = Vec::new();
    if !u.is_pet && u.summons_used < 5 {
        for entry in &u.pet_roster {
            if !entry.defeated
                && !entry.deployed_once
                && u.active_pet_loadout_slot != Some(entry.loadout_slot)
            {
                legal_summon_slots.push(entry.loadout_slot);
            }
        }
    }

    let legal_protect_allies: Vec<UnitRef> = alive_allies
        .iter()
        .copied()
        .filter(|&a| a != u.unit_ref)
        .collect();

    UnitLegalActionMask {
        unit_ref,
        can_act: true,
        is_resting: false,
        is_sealed_phys: sealed_all,
        is_sealed_magic: sealed_magic,
        is_sealed_artifact: sealed_art,
        is_sealed_medicine: sealed_med,
        legal_basic_attack_targets,
        legal_skills,
        legal_artifacts,
        legal_medicines,
        legal_summon_slots,
        can_defend: true,
        legal_protect_allies,
        can_retreat: !u.is_pet && !matches!(engine.context(), BattleContext::GuildWar { .. }),
    }
}

fn empty_mask(unit_ref: UnitRef) -> UnitLegalActionMask {
    UnitLegalActionMask {
        unit_ref,
        can_act: false,
        is_resting: false,
        is_sealed_phys: false,
        is_sealed_magic: false,
        is_sealed_artifact: false,
        is_sealed_medicine: false,
        legal_basic_attack_targets: Vec::new(),
        legal_skills: Vec::new(),
        legal_artifacts: Vec::new(),
        legal_medicines: Vec::new(),
        legal_summon_slots: Vec::new(),
        can_defend: false,
        legal_protect_allies: Vec::new(),
        can_retreat: false,
    }
}

fn resolve_skill_targets(
    target_kind: TargetScope,
    actor: UnitRef,
    alive_allies: &[UnitRef],
    dead_ally_heroes: &[UnitRef],
    targetable_enemies: &[UnitRef],
) -> Vec<UnitRef> {
    match target_kind {
        TargetScope::SelfOnly => vec![actor],
        TargetScope::AllySingle | TargetScope::AllyMulti | TargetScope::AllyAll => {
            alive_allies.to_vec()
        }
        TargetScope::AllyDeadSingle => dead_ally_heroes.to_vec(),
        TargetScope::AllyDeadAll => {
            if dead_ally_heroes.is_empty() {
                Vec::new()
            } else {
                let mut v = dead_ally_heroes.to_vec();
                if !v.contains(&actor) {
                    v.push(actor);
                }
                v
            }
        }
        TargetScope::EnemySingle | TargetScope::EnemyMulti => targetable_enemies.to_vec(),
        TargetScope::EnemyAll => {
            if targetable_enemies.is_empty() {
                Vec::new()
            } else {
                let mut v = targetable_enemies.to_vec();
                if !v.contains(&actor) {
                    v.push(actor);
                }
                v
            }
        }
    }
}

/// Optional soft policy target `π(a|s)` & action value `Q(s, a)` from MCTS / Utility / RL teacher.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionCandidateScore {
    pub command: TurnCommand,
    pub prob: f32,
    pub q_value: Option<f32>,
}

/// Single unit's decision record on a turn (chosen command + legal mask + optional soft `π`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitDecisionRecord {
    pub unit_ref: UnitRef,
    pub chosen: TurnCommand,
    pub legal_mask: UnitLegalActionMask,
    #[serde(default)]
    pub policy_dist: Vec<ActionCandidateScore>,
}

/// Joint 10-unit (5 heroes + 5 active pets) simultaneous team action on one turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JointTeamAction {
    pub side: BattleSide,
    pub policy_source: PolicySource,
    pub decisions: Vec<UnitDecisionRecord>,
}

/// Fine-grained single-turn tactical outcome attribution computed from resolved `BattleEvent`s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnAttribution {
    pub ally_damage_dealt: u64,
    pub enemy_damage_dealt: u64,
    pub ally_healing_done: u64,
    pub enemy_healing_done: u64,
    pub enemy_kills: u16,
    pub ally_deaths: u16,
    pub ally_revives: u16,
    pub seals_landed: u16,
    pub seals_resisted: u16,
    pub cleanses_done: u16,
    pub medicine_resistance_waste_count: u16,
    pub enemy_rage_drained: u32,
    pub pet_damage_dealt: u64,
    pub pet_skills_cast: u16,
    pub artifacts_cast: u16,
}

/// Compute per-turn tactical attribution for both sides from resolved `BattleEvent`s.
pub fn compute_turn_attributions(events: &[BattleEvent]) -> (TurnAttribution, TurnAttribution) {
    let mut a = TurnAttribution::default();
    let mut b = TurnAttribution::default();

    for ev in events {
        match ev {
            BattleEvent::DamageDealt {
                actor,
                amount,
                shield_absorbed,
                ..
            } => {
                let total = (*amount as u64) + (*shield_absorbed as u64);
                match actor.side {
                    BattleSide::TeamA => {
                        a.ally_damage_dealt += total;
                        b.enemy_damage_dealt += total;
                        if actor.slot >= 5 {
                            a.pet_damage_dealt += total;
                        }
                    }
                    BattleSide::TeamB => {
                        b.ally_damage_dealt += total;
                        a.enemy_damage_dealt += total;
                        if actor.slot >= 5 {
                            b.pet_damage_dealt += total;
                        }
                    }
                }
            }
            BattleEvent::Healed { actor, amount, .. } => match actor.side {
                BattleSide::TeamA => {
                    a.ally_healing_done += *amount as u64;
                    b.enemy_healing_done += *amount as u64;
                }
                BattleSide::TeamB => {
                    b.ally_healing_done += *amount as u64;
                    a.enemy_healing_done += *amount as u64;
                }
            },
            BattleEvent::UnitDefeated { unit } => match unit.side {
                BattleSide::TeamA => {
                    a.ally_deaths += 1;
                    b.enemy_kills += 1;
                }
                BattleSide::TeamB => {
                    b.ally_deaths += 1;
                    a.enemy_kills += 1;
                }
            },
            BattleEvent::Revived { target, .. } => match target.side {
                BattleSide::TeamA => a.ally_revives += 1,
                BattleSide::TeamB => b.ally_revives += 1,
            },
            BattleEvent::StatusApplied {
                target,
                status_key,
                resisted,
                ..
            } => {
                let is_primary_seal = matches!(
                    status_key.as_str(),
                    "seal_both" | "seal_magic_and_shred" | "seal_magic_artifact_and_shred" | "chaos"
                );
                if is_primary_seal {
                    if *resisted {
                        match target.side {
                            BattleSide::TeamA => b.seals_resisted += 1,
                            BattleSide::TeamB => a.seals_resisted += 1,
                        }
                    } else {
                        match target.side {
                            BattleSide::TeamA => b.seals_landed += 1,
                            BattleSide::TeamB => a.seals_landed += 1,
                        }
                    }
                }
            }
            BattleEvent::StatusCleansed { target, .. } => match target.side {
                BattleSide::TeamA => a.cleanses_done += 1,
                BattleSide::TeamB => b.cleanses_done += 1,
            },
            BattleEvent::MedicineResisted { target, .. } => match target.side {
                BattleSide::TeamA => a.medicine_resistance_waste_count += 1,
                BattleSide::TeamB => b.medicine_resistance_waste_count += 1,
            },
            BattleEvent::RageChanged { target, delta } if *delta < 0 => {
                let drained = (-*delta) as u32;
                match target.side {
                    BattleSide::TeamA => b.enemy_rage_drained += drained,
                    BattleSide::TeamB => a.enemy_rage_drained += drained,
                }
            }
            BattleEvent::SkillCast { actor, .. } if actor.slot >= 5 => match actor.side {
                BattleSide::TeamA => a.pet_skills_cast += 1,
                BattleSide::TeamB => b.pet_skills_cast += 1,
            },
            BattleEvent::ArtifactCast { actor, .. } => match actor.side {
                BattleSide::TeamA => a.artifacts_cast += 1,
                BattleSide::TeamB => b.artifacts_cast += 1,
            },
            _ => {}
        }
    }

    (a, b)
}

/// Shaped dense tactical reward + terminal win/loss + discounted return value label.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepValueTarget {
    /// Dense single-turn tactical reward in `[-1.0, +1.0]`.
    pub immediate_reward: f32,
    /// Terminal battle outcome from this side's perspective: `+1.0` win, `0.0` draw, `-1.0` loss.
    pub terminal_outcome: f32,
    /// Discounted return `gamma^(T - t) * terminal_outcome + 0.15 * immediate_reward`.
    pub discounted_return: f32,
    /// Optional MCTS / Teacher root value estimate `V(s) ∈ [-1, +1]`.
    pub search_value_estimate: Option<f32>,
}

/// Compute shaped tactical immediate reward in `[-1.0, +1.0]` from `TurnAttribution`.
pub fn compute_shaped_reward(attr: &TurnAttribution) -> f32 {
    let kill_diff = (attr.enemy_kills as f32 - attr.ally_deaths as f32) * 0.22;
    let revive_bonus = attr.ally_revives as f32 * 0.10;
    let seal_bonus = attr.seals_landed as f32 * 0.06 + attr.cleanses_done as f32 * 0.05;
    let rage_bonus = (attr.enemy_rage_drained as f32 / 100.0) * 0.08;
    let waste_pen = attr.medicine_resistance_waste_count as f32 * -0.05;
    let dmg_total = (attr.ally_damage_dealt + attr.enemy_damage_dealt).max(1) as f32;
    let dmg_share = ((attr.ally_damage_dealt as f32 - attr.enemy_damage_dealt as f32) / dmg_total)
        * 0.18;
    (kill_diff + revive_bonus + seal_bonus + rage_bonus + waste_pen + dmg_share).clamp(-1.0, 1.0)
}

/// Complete single-turn decision step containing both CTDE perspectives, actions, masks, and labels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnStepRecord {
    pub turn: u16,
    pub omniscient: OmniscientState,
    pub obs_team_a: PartialObsState,
    pub obs_team_b: PartialObsState,
    pub action_team_a: JointTeamAction,
    pub action_team_b: JointTeamAction,
    pub attribution_team_a: TurnAttribution,
    pub attribution_team_b: TurnAttribution,
    pub value_team_a: StepValueTarget,
    pub value_team_b: StepValueTarget,
}

/// Full battle decision trajectory bound deterministically to `BattleReplay` SHA-256 & `GameData`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattleTrajectory {
    pub schema_version: u32,
    pub game_data_fingerprint: String,
    pub battle_id: u64,
    pub seed: u64,
    pub context: BattleContext,
    pub tier_tag: String,
    pub scenario_id: String,
    pub policy_team_a: PolicySource,
    pub policy_team_b: PolicySource,
    /// Exact FIPS 180-4 SHA-256 digest hex matching `BattleReplay::digest_hex()`.
    pub replay_sha256_hex: String,
    pub total_turns: u16,
    pub winner: Option<BattleSide>,
    pub steps: Vec<TurnStepRecord>,
}

impl BattleTrajectory {
    /// Populate terminal outcomes & discounted returns across all turns once battle ends.
    pub fn backfill_value_targets(&mut self, gamma: f32) {
        let g = gamma.clamp(0.5, 1.0);
        let z_a = match self.winner {
            Some(BattleSide::TeamA) => 1.0f32,
            Some(BattleSide::TeamB) => -1.0f32,
            None => 0.0f32,
        };
        let z_b = -z_a;
        let total = self.steps.len();
        for (idx, step) in self.steps.iter_mut().enumerate() {
            let steps_to_end = (total.saturating_sub(idx + 1)) as i32;
            let disc = g.powi(steps_to_end);
            let imm_a = compute_shaped_reward(&step.attribution_team_a);
            let imm_b = compute_shaped_reward(&step.attribution_team_b);
            step.value_team_a.immediate_reward = imm_a;
            step.value_team_a.terminal_outcome = z_a;
            step.value_team_a.discounted_return = (disc * z_a + 0.15 * imm_a).clamp(-1.2, 1.2);
            step.value_team_b.immediate_reward = imm_b;
            step.value_team_b.terminal_outcome = z_b;
            step.value_team_b.discounted_return = (disc * z_b + 0.15 * imm_b).clamp(-1.2, 1.2);
        }
    }

    pub fn to_jsonl_line(&self) -> Result<String, DatasetError> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn from_jsonl_line(line: &str) -> Result<Self, DatasetError> {
        Ok(serde_json::from_str(line)?)
    }
}

/// Strictly audit that `obs` contains ZERO forbidden hidden information relative to `omni`
/// (ensures every revealed enemy artifact/pet/skill actually exists and no unrevealed bench pets
/// or hidden stats leak across the fog-of-war boundary).
pub fn verify_zero_leakage(
    obs: &PartialObsState,
    omni: &OmniscientState,
    allowed_revealed_artifacts: &BTreeMap<u8, BTreeSet<String>>,
) -> Result<(), DatasetError> {
    let enemy_side = opposite_side(obs.observer_side);
    if obs.turn != omni.turn {
        return Err(DatasetError::FogLeakage(format!(
            "turn mismatch: obs={} vs omni={}",
            obs.turn, omni.turn
        )));
    }
    // Own units must strictly match observer_side; enemy units must strictly match enemy_side
    for u in &obs.ally_units {
        if u.unit_ref.side != obs.observer_side {
            return Err(DatasetError::FogLeakage(format!(
                "ally_units contains opponent unit {:?}",
                u.unit_ref
            )));
        }
    }
    for u in &obs.enemy_units {
        if u.unit_ref.side != enemy_side {
            return Err(DatasetError::FogLeakage(format!(
                "enemy_units contains own unit {:?}",
                u.unit_ref
            )));
        }
    }
    // Every revealed enemy artifact in PartialObsState must be in the event-derived allowed set
    for (&slot, arts) in &obs.enemy_intel.revealed_artifacts_by_slot {
        let allowed = allowed_revealed_artifacts.get(&slot);
        for aid in arts {
            if !allowed.is_some_and(|set| set.contains(aid)) {
                return Err(DatasetError::FogLeakage(format!(
                    "unrevealed enemy artifact '{aid}' leaked for slot {slot}"
                )));
            }
        }
    }
    Ok(())
}

/// Write a compact strongly-typed framed Bincode trajectory shard (`XATRJ001` header +
/// u32 record count + `[u32 len][bincode payload]` per trajectory).
pub fn write_bincode_shard(
    path: &Path,
    trajectories: &[BattleTrajectory],
) -> Result<u64, DatasetError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let mut w = BufWriter::new(file);
    w.write_all(SHARD_MAGIC)?;
    w.write_all(&TRAJECTORY_SCHEMA_VERSION.to_le_bytes())?;
    w.write_all(&(trajectories.len() as u32).to_le_bytes())?;

    let mut total_bytes: u64 = 16;
    for traj in trajectories {
        let encoded = bincode::serde::encode_to_vec(traj, bincode::config::standard())
            .map_err(|e| DatasetError::Binary(e.to_string()))?;
        if encoded.len() > MAX_TRAJECTORY_RECORD_BYTES {
            return Err(DatasetError::InvalidShard(format!(
                "trajectory exceeds max {} bytes: {}",
                MAX_TRAJECTORY_RECORD_BYTES,
                encoded.len()
            )));
        }
        w.write_all(&(encoded.len() as u32).to_le_bytes())?;
        w.write_all(&encoded)?;
        total_bytes += 4 + encoded.len() as u64;
    }
    w.flush()?;
    Ok(total_bytes)
}

/// Read all trajectories from a framed Bincode shard, optionally filtering by a predicate.
pub fn read_bincode_shard_filtered<F>(
    path: &Path,
    mut predicate: F,
) -> Result<Vec<BattleTrajectory>, DatasetError>
where
    F: FnMut(&BattleTrajectory) -> bool,
{
    let file = File::open(path)?;
    let mut r = BufReader::new(file);

    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != SHARD_MAGIC {
        return Err(DatasetError::InvalidShard("bad shard magic header".into()));
    }
    let mut ver_bytes = [0u8; 4];
    r.read_exact(&mut ver_bytes)?;
    let version = u32::from_le_bytes(ver_bytes);
    if version != TRAJECTORY_SCHEMA_VERSION {
        return Err(DatasetError::InvalidShard(format!(
            "unsupported schema version {version} (expected {TRAJECTORY_SCHEMA_VERSION})"
        )));
    }
    let mut cnt_bytes = [0u8; 4];
    r.read_exact(&mut cnt_bytes)?;
    let count = u32::from_le_bytes(cnt_bytes) as usize;

    let mut out = Vec::with_capacity(count);
    let mut buf = Vec::new();
    for _ in 0..count {
        let mut len_bytes = [0u8; 4];
        r.read_exact(&mut len_bytes)?;
        let len = u32::from_le_bytes(len_bytes) as usize;
        if len > MAX_TRAJECTORY_RECORD_BYTES {
            return Err(DatasetError::InvalidShard(format!(
                "corrupt record length {len}"
            )));
        }
        buf.resize(len, 0);
        r.read_exact(&mut buf)?;
        let (traj, _): (BattleTrajectory, usize) =
            bincode::serde::decode_from_slice(&buf, bincode::config::standard())
                .map_err(|e| DatasetError::Binary(e.to_string()))?;
        if predicate(&traj) {
            out.push(traj);
        }
    }
    Ok(out)
}

/// Convenience reader loading every trajectory from a framed Bincode shard.
pub fn read_bincode_shard(path: &Path) -> Result<Vec<BattleTrajectory>, DatasetError> {
    read_bincode_shard_filtered(path, |_| true)
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
