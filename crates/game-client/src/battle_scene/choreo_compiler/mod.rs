//! Pure-functional semantic battle choreography compiler (`BattleEvent` stream -> `ActionSequence`).
//!
//! Transforms flat authoritative `BattleEvent`s from `game-core::BattleEngine` into causally grouped
//! `ActionSequence` packets with a strict zero-loss event preservation invariant.

mod beats;
mod special;
mod types;

pub use types::*;

use game_data::{GameData, SkillKind};
use shared_proto::{BattleEvent, UnitRef};

use beats::consume_cast_consequences;
use special::{
    compile_basic_attack, compile_end_of_turn_group, compile_stance_or_retreat,
    compile_summon_or_medicine,
};

/// Compile a flat turn `BattleEvent` slice into semantic `ActionSequence` packets.
/// Guarantees zero event loss: every input `BattleEvent` appears exactly once in the output.
pub fn compile_turn_choreography(events: &[BattleEvent], data: &GameData) -> Vec<ActionSequence> {
    let mut out = Vec::new();
    let mut idx = 0;

    while idx < events.len() {
        let seq_index = out.len();
        let seq = match &events[idx] {
            BattleEvent::TurnStarted { turn } => {
                let ev = events[idx].clone();
                idx += 1;
                ActionSequence {
                    seq_index,
                    kind: ActionSequenceKind::TurnBanner { turn: *turn },
                    actor: None,
                    preamble_events: vec![ev],
                    impact_beats: Vec::new(),
                    trailing_events: Vec::new(),
                }
            }
            BattleEvent::SkillCast { .. } => compile_skill_cast(events, &mut idx, data, seq_index),
            BattleEvent::ArtifactCast { .. } => compile_artifact_cast(events, &mut idx, seq_index),
            BattleEvent::PetRecalled { .. }
            | BattleEvent::PetSummoned { .. }
            | BattleEvent::MedicineApplied { .. }
            | BattleEvent::MedicineResisted { .. }
            | BattleEvent::CaptureAttempted { .. } => {
                compile_summon_or_medicine(events, &mut idx, seq_index)
            }
            BattleEvent::UnitDefended { .. } | BattleEvent::UnitRetreated { .. } => {
                compile_stance_or_retreat(events, &mut idx, seq_index)
            }
            BattleEvent::ActionSkipped { actor, reason } => {
                let ev = events[idx].clone();
                let (a, r) = (*actor, reason.clone());
                idx += 1;
                ActionSequence {
                    seq_index,
                    kind: ActionSequenceKind::ActionBlocked {
                        actor: a,
                        reason: r,
                    },
                    actor: Some(a),
                    preamble_events: vec![ev],
                    impact_beats: Vec::new(),
                    trailing_events: Vec::new(),
                }
            }
            BattleEvent::DamageDealt { actor, target, .. }
            | BattleEvent::UnitDodged { actor, target }
                if actor != target =>
            {
                compile_basic_attack(events, &mut idx, seq_index)
            }
            BattleEvent::DamageDealt { actor, target, .. } if actor == target => {
                compile_end_of_turn_group(events, &mut idx, seq_index)
            }
            BattleEvent::TurnEnded { .. } | BattleEvent::BattleFinished { .. } => {
                compile_end_of_turn_group(events, &mut idx, seq_index)
            }
            _ => {
                let ev = events[idx].clone();
                idx += 1;
                ActionSequence {
                    seq_index,
                    kind: ActionSequenceKind::EndOfTurnGroup {
                        turn: None,
                        battle_finished: false,
                    },
                    actor: None,
                    preamble_events: Vec::new(),
                    impact_beats: Vec::new(),
                    trailing_events: vec![ev],
                }
            }
        };
        out.push(seq);
    }

    out
}

fn resolve_skill_kind(data: &GameData, skill_id: &str) -> Option<SkillKind> {
    super::pet_skill_lookup::resolve_any_skill_kind(data, skill_id)
}

fn consume_actor_preamble(
    events: &[BattleEvent],
    idx: &mut usize,
    actor: UnitRef,
    out: &mut Vec<BattleEvent>,
) {
    while let Some(BattleEvent::MpChanged { target, .. } | BattleEvent::RageChanged { target, .. }) =
        events.get(*idx)
    {
        if *target == actor {
            out.push(events[*idx].clone());
            *idx += 1;
        } else {
            break;
        }
    }
}

fn compile_skill_cast(
    events: &[BattleEvent],
    idx: &mut usize,
    data: &GameData,
    seq_index: usize,
) -> ActionSequence {
    let BattleEvent::SkillCast {
        actor, skill_id, ..
    } = &events[*idx]
    else {
        unreachable!()
    };
    let (actor, skill_id) = (*actor, skill_id.clone());
    let mut preamble_events = vec![events[*idx].clone()];
    *idx += 1;
    consume_actor_preamble(events, idx, actor, &mut preamble_events);

    let mut impact_beats = Vec::new();
    let mut trailing_events = Vec::new();
    consume_cast_consequences(events, idx, actor, &mut impact_beats, &mut trailing_events);

    let mut unique_targets = Vec::new();
    for beat in &impact_beats {
        if !unique_targets.contains(&beat.target) {
            unique_targets.push(beat.target);
        }
    }
    let has_magic_combo = impact_beats.iter().any(|b| b.is_magic_combo_wave);
    let skill_kind = resolve_skill_kind(data, &skill_id);
    let is_melee = matches!(skill_kind, Some(SkillKind::PhysicalAttack));
    let is_seal = matches!(skill_kind, Some(SkillKind::Seal | SkillKind::Debuff));
    let is_support = matches!(
        skill_kind,
        Some(SkillKind::Heal | SkillKind::Revive | SkillKind::Buff | SkillKind::Cleanse)
    );

    let kind = if unique_targets.len() > 1 || has_magic_combo {
        ActionSequenceKind::AoeWaveSpell {
            actor,
            skill_id,
            is_support,
            has_magic_combo,
        }
    } else if is_melee {
        let target = unique_targets.first().copied().unwrap_or(actor);
        if impact_beats.len() >= 2 {
            ActionSequenceKind::MeleeMultiHit {
                actor,
                target,
                skill_id: Some(skill_id),
                hit_count: impact_beats.len().min(u8::MAX as usize) as u8,
            }
        } else {
            ActionSequenceKind::MeleeSingle {
                actor,
                target,
                is_basic_attack: false,
                skill_id: Some(skill_id),
            }
        }
    } else {
        ActionSequenceKind::SingleSpellOrSeal {
            actor,
            target: unique_targets.first().copied(),
            skill_id,
            is_seal,
        }
    };

    ActionSequence {
        seq_index,
        kind,
        actor: Some(actor),
        preamble_events,
        impact_beats,
        trailing_events,
    }
}

fn compile_artifact_cast(
    events: &[BattleEvent],
    idx: &mut usize,
    seq_index: usize,
) -> ActionSequence {
    let BattleEvent::ArtifactCast {
        actor,
        artifact_id,
        pvp_charge_consumed,
        ..
    } = &events[*idx]
    else {
        unreachable!()
    };
    let (actor, artifact_id, pvp_charge_consumed) =
        (*actor, artifact_id.clone(), *pvp_charge_consumed);
    let mut preamble_events = vec![events[*idx].clone()];
    *idx += 1;
    consume_actor_preamble(events, idx, actor, &mut preamble_events);

    let mut impact_beats = Vec::new();
    let mut trailing_events = Vec::new();
    consume_cast_consequences(events, idx, actor, &mut impact_beats, &mut trailing_events);

    ActionSequence {
        seq_index,
        kind: ActionSequenceKind::TacticalArtifact {
            actor,
            artifact_id,
            pvp_charge_consumed,
        },
        actor: Some(actor),
        preamble_events,
        impact_beats,
        trailing_events,
    }
}
