//! Pure-functional in-battle wild summon capture engine & hourly-boss victory escrow.
//!
//! Guarantees:
//! - Deterministic `compute_capture_rate_bps` (low-HP curve, control status bonus, grade difficulty, tool bonus)
//! - Fair same-turn multi-player capture race (`already_captured` skips without consuming tools)
//! - Clean removal of captured wild unit without triggering death/wraith passives
//! - Strict anti-cheese escrow (`escrowed_until_victory`) for hourly Bing+ visible spawns

use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, UnitRef, WildCaptureMeta,
};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::status::{is_any_sealed, is_confused, is_dazed, StatusEffect};
use crate::battle::unit::BattleUnitInit;
use crate::error::CoreError;
use crate::pets::PetInstance;

const BPS_TOTAL: u32 = 10_000;

/// Audit record of a wild summon successfully captured inside `BattleEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapturedBattlePet {
    pub capturer_unit: UnitRef,
    pub target_unit: UnitRef,
    pub turn: u16,
    pub pet: PetInstance,
    pub escrowed_until_victory: bool,
    pub tool_item_def_id: Option<String>,
    pub rate_bps: u16,
}

/// Audit record of a capture tool actually spent on an executed capture attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureToolConsumption {
    pub actor: UnitRef,
    pub turn: u16,
    pub item_def_id: String,
}

/// Pure deterministic capture probability in basis points (`[min_rate_bps, max_rate_bps]`).
pub fn compute_capture_rate_bps(
    data: &GameData,
    target_hp: u32,
    target_max_hp: u32,
    target_grade: Grade,
    target_statuses: &[StatusEffect],
    tool_item_def_id: Option<&str>,
) -> u16 {
    let rules = &data.pet_realm.capture_rules;
    let hp_pct = if target_max_hp == 0 {
        0.0
    } else {
        (target_hp as f32 / target_max_hp as f32 * 100.0).clamp(0.0, 100.0)
    };
    let floor = f32::from(rules.low_hp_floor_pct);
    let low_hp_progress = if hp_pct <= floor {
        1.0
    } else {
        ((100.0 - hp_pct) / (100.0 - floor)).clamp(0.0, 1.0)
    };
    let hp_bonus = (f32::from(rules.max_low_hp_bonus_bps) * low_hp_progress).round() as i32;

    let control_bonus = if is_any_sealed(target_statuses)
        || is_dazed(target_statuses)
        || is_confused(target_statuses)
    {
        i32::from(rules.control_status_bonus_bps)
    } else {
        0
    };

    let grade_mod = rules.grade_modifier_bps(target_grade);

    let tool_bonus = tool_item_def_id
        .and_then(|tid| rules.find_tool(tid))
        .map(|spec| {
            let extra = if target_grade >= Grade::Bing {
                i32::from(spec.bing_plus_bonus_bps)
            } else {
                0
            };
            i32::from(spec.bonus_bps) + extra
        })
        .unwrap_or(0);

    let raw = i32::from(rules.base_rate_full_hp_bps)
        + hp_bonus
        + control_bonus
        + grade_mod
        + tool_bonus;
    raw.clamp(i32::from(rules.min_rate_bps), i32::from(rules.max_rate_bps)) as u16
}

/// Filter battle captures according to final outcome & hourly-boss victory escrow redline:
/// - `escrowed_until_victory == true` (hourly Bing+ boss): ONLY claimed on full victory by capturer's side.
/// - `escrowed_until_victory == false` (hidden encounter): claimed on victory or retreat, forfeited on wipe.
pub fn resolve_effective_captures(
    captured: &[CapturedBattlePet],
    winner: Option<BattleSide>,
    retreated_side: Option<BattleSide>,
) -> Vec<&CapturedBattlePet> {
    captured
        .iter()
        .filter(|entry| {
            let side = entry.capturer_unit.side;
            if entry.escrowed_until_victory {
                winner == Some(side) && retreated_side != Some(side)
            } else {
                winner == Some(side) || retreated_side == Some(side)
            }
        })
        .collect()
}

/// Construct a capturable wild summon `BattleUnitInit` from a rolled `PetInstance`.
///
/// Hourly Bing+ bosses reveal their Tiangan grade and 3-factor rating score immediately;
/// hidden-encounter wild summons keep grade veiled until captured.
pub fn build_wild_pet_unit_init(
    data: &GameData,
    unit_ref: UnitRef,
    pet: PetInstance,
    is_hourly_boss: bool,
) -> Result<BattleUnitInit, CoreError> {
    let arch = data
        .pet(&pet.archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(pet.archetype_id.clone()))?;
    let stats = pet.compute_stats(data)?;
    let escrow_locked = is_hourly_boss && data.pet_realm.hourly_spawn.require_victory_for_capture;
    let meta = WildCaptureMeta {
        capturable: true,
        is_hourly_boss,
        archetype_id: pet.archetype_id.clone(),
        revealed_grade: if is_hourly_boss { Some(pet.grade) } else { None },
        revealed_rating_score: if is_hourly_boss {
            Some(pet.rating_score)
        } else {
            None
        },
        skill_count: pet.skills.len() as u8,
        escrow_locked,
    };

    let init = BattleUnitInit::pet(unit_ref, pet.name.clone(), arch.asset_id.clone(), stats)
        .with_pet_meta(pet.archetype_id.clone(), pet.traits.clone())
        .with_pet_skills(pet.skills.clone())
        .with_pet_rating(pet.grade, pet.rating_score, pet.burn_active)
        .with_wild_capture(pet, meta);
    Ok(init)
}

impl BattleEngine {
    /// Resolve `TurnCommand::CapturePet` deterministically inside `ActionExecution`.
    pub(in crate::battle) fn resolve_capture_pet(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        target: UnitRef,
        tool_item_def_id: Option<&str>,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(actor_u) = self.units.get(&unit_key(actor)) else {
            return;
        };
        if !actor_u.alive || actor_u.is_pet {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "only_alive_hero_can_capture".into(),
            });
            return;
        }
        if target.side == actor.side {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_not_capturable".into(),
            });
            return;
        }

        let (already_captured, target_info) = match self.units.get(&unit_key(target)) {
            None => (false, None),
            Some(tu) if tu.captured_by.is_some() => (true, None),
            Some(tu) => {
                let capturable = tu.alive
                    && tu
                        .wild_capture_meta
                        .as_ref()
                        .is_some_and(|m| m.capturable)
                    && tu.wild_pet_instance.is_some();
                if capturable {
                    (
                        false,
                        Some((
                            tu.hp,
                            tu.stats.hp,
                            tu.statuses.clone(),
                            tu.wild_pet_instance.clone().unwrap(),
                            tu.wild_capture_meta.clone().unwrap(),
                        )),
                    )
                } else {
                    (false, None)
                }
            }
        };

        if already_captured {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "already_captured".into(),
            });
            return;
        }
        let Some((hp, max_hp, statuses, wild_pet, meta)) = target_info else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_not_capturable".into(),
            });
            return;
        };

        let validated_tool = match tool_item_def_id {
            Some(tid) => {
                if data.pet_realm.capture_rules.find_tool(tid).is_some() {
                    Some(tid.to_string())
                } else {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "invalid_capture_tool".into(),
                    });
                    return;
                }
            }
            None => None,
        };

        if let Some(ref tid) = validated_tool {
            self.capture_tools_consumed.push(CaptureToolConsumption {
                actor,
                turn: self.turn,
                item_def_id: tid.clone(),
            });
        }

        let rate_bps = compute_capture_rate_bps(
            data,
            hp,
            max_hp,
            wild_pet.grade,
            &statuses,
            validated_tool.as_deref(),
        );
        let success = self.rng.gen_range_u32(0, BPS_TOTAL - 1) < u32::from(rate_bps);
        let escrowed = meta.escrow_locked
            || (matches!(
                self.context(),
                BattleContext::PetRealm {
                    is_hourly_boss: true,
                    ..
                }
            ) && data.pet_realm.hourly_spawn.require_victory_for_capture);

        let revealed_grade = if success || meta.is_hourly_boss {
            Some(wild_pet.grade)
        } else {
            None
        };

        events.push(BattleEvent::CaptureAttempted {
            actor,
            target,
            tool_item_def_id: validated_tool.clone(),
            rate_bps,
            success,
            escrowed_until_victory: escrowed,
            pet_name: wild_pet.name.clone(),
            grade: revealed_grade,
        });

        if success {
            if let Some(tu) = self.units.get_mut(&unit_key(target)) {
                tu.alive = false;
                tu.hp = 0;
                tu.wraith_revive_turns = 0;
                tu.pet_blessed_revive_available = false;
                tu.captured_by = Some(actor);
                tu.departed = true;
                tu.statuses.clear();
                if let Some(ref mut cm) = tu.wild_capture_meta {
                    cm.capturable = false;
                }
            }
            self.captured_pets.push(CapturedBattlePet {
                capturer_unit: actor,
                target_unit: target,
                turn: self.turn,
                pet: wild_pet,
                escrowed_until_victory: escrowed,
                tool_item_def_id: validated_tool,
                rate_bps,
            });
            events.push(BattleEvent::UnitExitedField {
                unit: target,
                reason: shared_proto::UnitExitReason::Captured,
            });
        }
    }
}
