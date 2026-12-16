//! 4-category medicine system (`HealHp`, `RestoreMp`, `CleanseSeal`, `CleanseDebuff`),
//! A/S tradability redline, hard 10-uses-per-battle cap, and same-turn step resistance decay
//! (`0% / 0% / -25% / -50% / -75% / -100%`).

use std::collections::BTreeMap;

use game_data::{GameData, MedicineCategory, MedicineSpec, MedicinesConfig};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, GameErrorCode, MedicineStack, StatusEffectView, UnitRef};

use crate::battle::status::{ANTI_HEAL_HEAL_MULT, ANTI_HEAL_REDUCTION_PCT, REVIVE_ANTI_HEAL_TURNS};
use crate::{CoreError, DeterministicRng};

/// Returns whether a medicine template satisfies the global A+ tradability redline.
pub fn is_medicine_tradable(data: &GameData, medicine_id: &str) -> Result<bool, CoreError> {
    let spec = data
        .medicine(medicine_id)
        .ok_or_else(|| CoreError::UnknownMedicine(medicine_id.to_string()))?;
    Ok(spec.grade.is_tradable())
}

/// Enforces that only Grade A / Grade S medicines may enter player trading or market listings.
pub fn assert_medicine_tradable(data: &GameData, medicine_id: &str) -> Result<(), CoreError> {
    let spec = data
        .medicine(medicine_id)
        .ok_or_else(|| CoreError::UnknownMedicine(medicine_id.to_string()))?;
    if !spec.grade.is_tradable() {
        return Err(CoreError::rejected(
            GameErrorCode::GradeBelowATradeForbidden,
            format!(
                "medicine '{}' ({}) is {}; only 丙/乙/甲 medicines are tradable",
                spec.id,
                spec.name,
                spec.grade.zh_title()
            ),
        ));
    }
    Ok(())
}

/// Canonical seal status classifier (`CleanseSeal` removes ONLY these statuses).
pub fn is_seal_status(status_key: &str) -> bool {
    match status_key {
        "seal_immune" => false,
        "seal_magic_artifact_and_shred" | "seal_both" | "chaos" => true,
        other => other.starts_with("seal_"),
    }
}

/// Canonical non-seal negative debuff classifier (`CleanseDebuff` removes ONLY these statuses).
pub fn is_debuff_status(status_key: &str) -> bool {
    if is_seal_status(status_key) {
        return false;
    }
    matches!(
        status_key,
        "def_down_major"
            | "anti_heal"
            | "burn"
            | "mdef_down"
            | "pdef_down"
            | "patk_down"
            | "matk_down"
            | "spd_down"
            | "dmg_down"
            | "enemy_all_patk_down"
            | "enemy_spd_down"
            | "enemy_dmg_down"
            | "enemy_pdef_down"
            | "poison"
            | "venom_anti_heal"
            | "dazed"
            | "bleed"
    )
}

/// Lookup exact resistance reduction percentage (`0..=100`) for the N-th medicine taken
/// in the same turn (1-based).
///
/// Canonical curve from `medicines.toml`: `[0, 0, 25, 50, 75, 100]` (6th+ = `100%`).
pub fn reduction_pct_for_turn_use(cfg: &MedicinesConfig, turn_use_1_based: u8) -> u8 {
    if turn_use_1_based == 0 {
        return 0;
    }
    let idx = (turn_use_1_based - 1) as usize;
    cfg.same_turn_reduction_pct
        .get(idx)
        .copied()
        .unwrap_or(100)
        .min(100)
}

/// Effective potency / cleanse probability multiplier (`1.00`, `1.00`, `0.75`, `0.50`, `0.25`, `0.00`).
pub fn effectiveness_multiplier(cfg: &MedicinesConfig, turn_use_1_based: u8) -> f32 {
    let reduction = reduction_pct_for_turn_use(cfg, turn_use_1_based);
    (100u8.saturating_sub(reduction)) as f32 / 100.0
}

/// Scaled healing / MP restoration amount under resistance reduction percentage (`0..=100`).
pub fn effective_scaled_value(base_value: u32, reduction_pct: u8) -> u32 {
    if reduction_pct >= 100 {
        return 0;
    }
    let mult = (100u8 - reduction_pct) as f32 / 100.0;
    (base_value as f32 * mult).round() as u32
}

/// Player medicine pouch keyed by canonical `medicine_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicineInventory {
    stacks: BTreeMap<String, u32>,
}

impl MedicineInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(
        &mut self,
        data: &GameData,
        medicine_id: &str,
        count: u32,
    ) -> Result<u32, CoreError> {
        if data.medicine(medicine_id).is_none() {
            return Err(CoreError::UnknownMedicine(medicine_id.to_string()));
        }
        let entry = self.stacks.entry(medicine_id.to_string()).or_insert(0);
        *entry = entry.saturating_add(count);
        Ok(*entry)
    }

    pub fn count(&self, medicine_id: &str) -> u32 {
        self.stacks.get(medicine_id).copied().unwrap_or(0)
    }

    pub fn consume(
        &mut self,
        data: &GameData,
        medicine_id: &str,
        count: u32,
    ) -> Result<u32, CoreError> {
        if data.medicine(medicine_id).is_none() {
            return Err(CoreError::UnknownMedicine(medicine_id.to_string()));
        }
        let current = self.count(medicine_id);
        if current < count {
            return Err(CoreError::rejected(
                GameErrorCode::InsufficientMedicines,
                format!(
                    "medicine '{}' requires {}, only {} available",
                    medicine_id, count, current
                ),
            ));
        }
        let remaining = current - count;
        if remaining == 0 {
            self.stacks.remove(medicine_id);
        } else {
            self.stacks.insert(medicine_id.to_string(), remaining);
        }
        Ok(remaining)
    }

    /// Remove A/S medicines for P2P trading or market listing (rejects C/B medicines).
    pub fn take_for_trade(
        &mut self,
        data: &GameData,
        medicine_id: &str,
        count: u32,
    ) -> Result<u32, CoreError> {
        assert_medicine_tradable(data, medicine_id)?;
        self.consume(data, medicine_id, count)
    }

    pub fn to_stacks(&self, data: &GameData) -> Vec<MedicineStack> {
        self.stacks
            .iter()
            .filter_map(|(id, &count)| {
                let spec = data.medicine(id)?;
                Some(MedicineStack {
                    medicine_id: spec.id.clone(),
                    category: spec.category,
                    grade: spec.grade,
                    count,
                    tradable: spec.grade.is_tradable(),
                })
            })
            .collect()
    }
}

/// Per-unit / per-character battle medicine counter enforcing both:
/// 1. Hard `max_per_battle` cap (10 uses across all turns — never resets mid-battle).
/// 2. Same-turn resistance counter (`turn_used` resets to 0 at end of each turn).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleMedicineTracker {
    pub battle_used: u8,
    pub turn_used: u8,
}

impl BattleMedicineTracker {
    pub const fn new() -> Self {
        Self {
            battle_used: 0,
            turn_used: 0,
        }
    }

    pub const fn is_battle_capped(&self, cfg: &MedicinesConfig) -> bool {
        self.battle_used >= cfg.max_per_battle
    }

    pub const fn remaining_battle_uses(&self, cfg: &MedicinesConfig) -> u8 {
        cfg.max_per_battle.saturating_sub(self.battle_used)
    }

    /// Preview the resistance reduction percentage if another medicine is taken this turn.
    pub fn next_turn_reduction_pct(&self, cfg: &MedicinesConfig) -> u8 {
        reduction_pct_for_turn_use(cfg, self.turn_used.saturating_add(1))
    }

    /// Preview the effectiveness multiplier (`1.00..=0.00`) if another medicine is taken this turn.
    pub fn next_turn_multiplier(&self, cfg: &MedicinesConfig) -> f32 {
        effectiveness_multiplier(cfg, self.turn_used.saturating_add(1))
    }

    /// Called at the end of every turn: clears same-turn resistance while keeping battle total.
    pub fn on_turn_end(&mut self) {
        self.turn_used = 0;
    }
}

/// Lightweight combatant state view required for medicine resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicineTargetState {
    pub unit_ref: UnitRef,
    pub hp: u32,
    pub max_hp: u32,
    pub mp: u32,
    pub max_mp: u32,
    pub alive: bool,
    pub statuses: Vec<StatusEffectView>,
    pub tracker: BattleMedicineTracker,
}

impl MedicineTargetState {
    pub fn new(unit_ref: UnitRef, max_hp: u32, max_mp: u32) -> Self {
        Self {
            unit_ref,
            hp: max_hp,
            max_hp,
            mp: max_mp,
            max_mp,
            alive: true,
            statuses: Vec::new(),
            tracker: BattleMedicineTracker::new(),
        }
    }
}

/// Complete deterministic resolution result of administering one medicine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MedicineOutcome {
    pub medicine_id: String,
    pub category: MedicineCategory,
    pub battle_count: u8,
    pub turn_count: u8,
    pub reduction_pct: u8,
    pub multiplier: f32,
    pub effective_value: u32,
    pub actual_delta: u32,
    pub revived: bool,
    pub removed_statuses: Vec<String>,
    pub succeeded: bool,
    pub events: Vec<BattleEvent>,
}

/// Validate target & cap rules before mutating inventory or tracker state.
fn validate_medicine_use<'a>(
    data: &'a GameData,
    medicine_id: &str,
    target: &MedicineTargetState,
) -> Result<&'a MedicineSpec, CoreError> {
    let spec = data
        .medicine(medicine_id)
        .ok_or_else(|| CoreError::UnknownMedicine(medicine_id.to_string()))?;

    if target.tracker.is_battle_capped(&data.medicines) {
        return Err(CoreError::rejected(
            GameErrorCode::BattleMedicineLimitReached,
            format!(
                "battle medicine cap {}/{} reached for unit {:?}",
                target.tracker.battle_used, data.medicines.max_per_battle, target.unit_ref
            ),
        ));
    }

    if !target.alive && !(spec.category == MedicineCategory::HealHp && spec.can_revive) {
        return Err(CoreError::rejected(
            GameErrorCode::InvalidTarget,
            format!(
                "medicine '{}' ({}) cannot be used on defeated unit {:?}",
                spec.id, spec.name, target.unit_ref
            ),
        ));
    }

    Ok(spec)
}

/// Administer a medicine after atomically consuming 1 unit from `inventory`.
/// If validation fails (battle cap reached, invalid target, or insufficient stock),
/// neither inventory nor target tracker is mutated.
pub fn apply_medicine_from_inventory(
    data: &GameData,
    inventory: &mut MedicineInventory,
    actor: UnitRef,
    target: &mut MedicineTargetState,
    medicine_id: &str,
    rng: &mut DeterministicRng,
) -> Result<MedicineOutcome, CoreError> {
    let _spec = validate_medicine_use(data, medicine_id, target)?;
    inventory.consume(data, medicine_id, 1)?;
    apply_medicine(data, actor, target, medicine_id, rng)
}

/// Resolve a medicine directly against `target` (used by both unit tests and `game-core::battle`).
pub fn apply_medicine(
    data: &GameData,
    actor: UnitRef,
    target: &mut MedicineTargetState,
    medicine_id: &str,
    rng: &mut DeterministicRng,
) -> Result<MedicineOutcome, CoreError> {
    let spec = validate_medicine_use(data, medicine_id, target)?;

    target.tracker.battle_used = target.tracker.battle_used.saturating_add(1);
    target.tracker.turn_used = target.tracker.turn_used.saturating_add(1);

    let battle_count = target.tracker.battle_used;
    let turn_count = target.tracker.turn_used;
    let reduction_pct = reduction_pct_for_turn_use(&data.medicines, turn_count);
    let multiplier = effectiveness_multiplier(&data.medicines, turn_count);

    let mut events = Vec::new();
    let mut effective_value = 0u32;
    let mut actual_delta = 0u32;
    let mut revived = false;
    let mut removed_statuses = Vec::new();
    let succeeded: bool;

    match spec.category {
        MedicineCategory::HealHp => {
            let scaled = effective_scaled_value(spec.base_value, reduction_pct);
            let has_anti_heal = has_anti_heal_view(&target.statuses);
            effective_value = if has_anti_heal && scaled > 0 {
                ((scaled as f32) * ANTI_HEAL_HEAL_MULT).round().max(1.0) as u32
            } else {
                scaled
            };
            if !target.alive {
                if effective_value > 0 {
                    target.alive = true;
                    target.hp = effective_value.min(target.max_hp).max(1);
                    actual_delta = target.hp;
                    revived = true;
                    succeeded = true;
                    apply_revive_anti_heal_view(&mut target.statuses);
                    events.push(BattleEvent::Revived {
                        actor,
                        target: target.unit_ref,
                        hp_restored: actual_delta,
                    });
                    events.push(BattleEvent::StatusApplied {
                        actor,
                        target: target.unit_ref,
                        status_key: "anti_heal".into(),
                        turns: REVIVE_ANTI_HEAL_TURNS,
                        resisted: false,
                    });
                } else {
                    succeeded = false;
                }
            } else if effective_value > 0 {
                let before = target.hp;
                target.hp = target.hp.saturating_add(effective_value).min(target.max_hp);
                actual_delta = target.hp.saturating_sub(before);
                succeeded = true;
                events.push(BattleEvent::Healed {
                    actor,
                    target: target.unit_ref,
                    amount: actual_delta,
                });
            } else {
                succeeded = false;
            }
        }
        MedicineCategory::RestoreMp => {
            effective_value = effective_scaled_value(spec.base_value, reduction_pct);
            if effective_value > 0 {
                let before = target.mp;
                target.mp = target.mp.saturating_add(effective_value).min(target.max_mp);
                actual_delta = target.mp.saturating_sub(before);
                succeeded = true;
                events.push(BattleEvent::MpChanged {
                    target: target.unit_ref,
                    delta: actual_delta as i32,
                });
            } else {
                succeeded = false;
            }
        }
        MedicineCategory::CleanseSeal => {
            let pass = roll_cleanse_success(reduction_pct, multiplier, rng);
            succeeded = pass;
            if pass {
                let mut kept = Vec::with_capacity(target.statuses.len());
                for st in target.statuses.drain(..) {
                    if is_seal_status(&st.key) {
                        removed_statuses.push(st.key);
                    } else {
                        kept.push(st);
                    }
                }
                target.statuses = kept;
                if !removed_statuses.is_empty() {
                    events.push(BattleEvent::StatusCleansed {
                        actor,
                        target: target.unit_ref,
                        removed_keys: removed_statuses.clone(),
                    });
                }
                let scaled = effective_scaled_value(spec.base_value, reduction_pct);
                effective_value = if scaled > 0 && has_anti_heal_view(&target.statuses) {
                    ((scaled as f32) * ANTI_HEAL_HEAL_MULT).round().max(1.0) as u32
                } else {
                    scaled
                };
                if effective_value > 0 {
                    let before = target.hp;
                    target.hp = target.hp.saturating_add(effective_value).min(target.max_hp);
                    actual_delta = target.hp.saturating_sub(before);
                    if actual_delta > 0 {
                        events.push(BattleEvent::Healed {
                            actor,
                            target: target.unit_ref,
                            amount: actual_delta,
                        });
                    }
                }
            }
        }
        MedicineCategory::CleanseDebuff => {
            let pass = roll_cleanse_success(reduction_pct, multiplier, rng);
            succeeded = pass;
            if pass {
                let mut kept = Vec::with_capacity(target.statuses.len());
                for st in target.statuses.drain(..) {
                    if is_debuff_status(&st.key) {
                        removed_statuses.push(st.key);
                    } else {
                        kept.push(st);
                    }
                }
                target.statuses = kept;
                if !removed_statuses.is_empty() {
                    events.push(BattleEvent::StatusCleansed {
                        actor,
                        target: target.unit_ref,
                        removed_keys: removed_statuses.clone(),
                    });
                }
                let scaled = effective_scaled_value(spec.base_value, reduction_pct);
                effective_value = if scaled > 0 && has_anti_heal_view(&target.statuses) {
                    ((scaled as f32) * ANTI_HEAL_HEAL_MULT).round().max(1.0) as u32
                } else {
                    scaled
                };
                if effective_value > 0 {
                    let before = target.hp;
                    target.hp = target.hp.saturating_add(effective_value).min(target.max_hp);
                    actual_delta = target.hp.saturating_sub(before);
                    if actual_delta > 0 {
                        events.push(BattleEvent::Healed {
                            actor,
                            target: target.unit_ref,
                            amount: actual_delta,
                        });
                    }
                }
            }
        }
    }

    // Emit canonical telemetry event first, plus explicit resistance notification whenever decayed.
    let mut final_events = Vec::with_capacity(events.len() + 2);
    final_events.push(BattleEvent::MedicineApplied {
        actor,
        target: target.unit_ref,
        medicine_id: spec.id.clone(),
        category: spec.category,
        battle_count,
        turn_count,
        reduction_pct,
        effective_value,
        succeeded,
    });
    if reduction_pct > 0 {
        final_events.push(BattleEvent::MedicineResisted {
            actor,
            target: target.unit_ref,
            medicine_id: spec.id.clone(),
            turn_count,
            reduction_pct,
            fully_negated: !succeeded || reduction_pct >= 100,
        });
    }
    final_events.extend(events);

    Ok(MedicineOutcome {
        medicine_id: spec.id.clone(),
        category: spec.category,
        battle_count,
        turn_count,
        reduction_pct,
        multiplier,
        effective_value,
        actual_delta,
        revived,
        removed_statuses,
        succeeded,
        events: final_events,
    })
}

fn roll_cleanse_success(reduction_pct: u8, multiplier: f32, rng: &mut DeterministicRng) -> bool {
    if reduction_pct == 0 {
        true
    } else if reduction_pct >= 100 {
        false
    } else {
        rng.gen_f32() < multiplier
    }
}

fn has_anti_heal_view(statuses: &[StatusEffectView]) -> bool {
    statuses.iter().any(|s| s.key == "anti_heal" && s.remaining_turns > 0)
}

fn apply_revive_anti_heal_view(statuses: &mut Vec<StatusEffectView>) {
    if let Some(existing) = statuses.iter_mut().find(|s| s.key == "anti_heal") {
        existing.remaining_turns = existing.remaining_turns.max(REVIVE_ANTI_HEAL_TURNS);
        existing.value = ANTI_HEAL_REDUCTION_PCT;
    } else {
        statuses.push(StatusEffectView {
            key: "anti_heal".into(),
            remaining_turns: REVIVE_ANTI_HEAL_TURNS,
            value: ANTI_HEAL_REDUCTION_PCT,
        });
    }
}
