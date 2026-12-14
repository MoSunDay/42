//! Sequence builders for basic attacks (including double-strike), summons/medicines & end-of-turn DoTs.

use shared_proto::BattleEvent;

use super::beats::{consume_damage_beat, consume_unit_reactions};
use super::types::{ActionSequence, ActionSequenceKind, ImpactBeat};

pub(super) fn compile_summon_or_medicine(
    events: &[BattleEvent],
    idx: &mut usize,
    seq_index: usize,
) -> ActionSequence {
    let mut preamble_events = Vec::new();
    // Group a pet recall (`PetRecalled`) with its immediately following `PetSummoned` by the same owner
    // so the recalled pet dissolves during Windup right before the new pet pops in at ImpactBeats!
    if let BattleEvent::PetRecalled {
        owner,
        pet_name,
        ..
    } = &events[*idx]
    {
        let recall_owner = *owner;
        let recall_name = pet_name.clone();
        preamble_events.push(events[*idx].clone());
        *idx += 1;
        let followed_by_summon = matches!(
            events.get(*idx),
            Some(BattleEvent::PetSummoned { owner: o2, .. }) if *o2 == recall_owner
        );
        if !followed_by_summon {
            return ActionSequence {
                seq_index,
                kind: ActionSequenceKind::SummonOrMedicine {
                    actor: recall_owner,
                    is_summon: true,
                    item_id: recall_name,
                },
                actor: Some(recall_owner),
                preamble_events,
                impact_beats: Vec::new(),
                trailing_events: Vec::new(),
            };
        }
    }

    let (actor, target, is_summon, item_id) = match &events[*idx] {
        BattleEvent::PetSummoned {
            owner,
            pet_unit,
            pet_name,
            ..
        } => (*owner, *pet_unit, true, pet_name.clone()),
        BattleEvent::MedicineApplied {
            actor,
            target,
            medicine_id,
            ..
        }
        | BattleEvent::MedicineResisted {
            actor,
            target,
            medicine_id,
            ..
        } => (*actor, *target, false, medicine_id.clone()),
        BattleEvent::CaptureAttempted {
            actor,
            target,
            tool_item_def_id,
            ..
        } => (
            *actor,
            *target,
            false,
            tool_item_def_id.clone().unwrap_or_else(|| "barehand".to_string()),
        ),
        _ => unreachable!(),
    };
    let ev = events[*idx].clone();
    *idx += 1;
    let mut reactions = Vec::new();
    consume_unit_reactions(events, idx, target, Some(actor), &mut reactions);
    let beat = ImpactBeat {
        target,
        strike_index: 0,
        wave_index: 0,
        is_magic_combo_wave: false,
        protector: None,
        primary_events: vec![ev],
        reactions,
    };

    ActionSequence {
        seq_index,
        kind: ActionSequenceKind::SummonOrMedicine {
            actor,
            is_summon,
            item_id,
        },
        actor: Some(actor),
        preamble_events,
        impact_beats: vec![beat],
        trailing_events: Vec::new(),
    }
}

pub(super) fn compile_stance_or_retreat(
    events: &[BattleEvent],
    idx: &mut usize,
    seq_index: usize,
) -> ActionSequence {
    match &events[*idx] {
        BattleEvent::UnitDefended { unit } => {
            let first = *unit;
            let mut preamble_events = Vec::new();
            // Coalesce consecutive `UnitDefended` raises into one crisp simultaneous guard-up beat!
            while matches!(events.get(*idx), Some(BattleEvent::UnitDefended { .. })) {
                preamble_events.push(events[*idx].clone());
                *idx += 1;
            }
            ActionSequence {
                seq_index,
                kind: ActionSequenceKind::StanceOrRetreat {
                    actor: first,
                    is_retreat: false,
                },
                actor: Some(first),
                preamble_events,
                impact_beats: Vec::new(),
                trailing_events: Vec::new(),
            }
        }
        BattleEvent::UnitRetreated { actor, .. } => {
            let a = *actor;
            let ev = events[*idx].clone();
            *idx += 1;
            ActionSequence {
                seq_index,
                kind: ActionSequenceKind::StanceOrRetreat {
                    actor: a,
                    is_retreat: true,
                },
                actor: Some(a),
                preamble_events: vec![ev],
                impact_beats: Vec::new(),
                trailing_events: Vec::new(),
            }
        }
        _ => unreachable!(),
    }
}

pub(super) fn compile_basic_attack(
    events: &[BattleEvent],
    idx: &mut usize,
    seq_index: usize,
) -> ActionSequence {
    let actor = match &events[*idx] {
        BattleEvent::DamageDealt { actor, .. } | BattleEvent::UnitDodged { actor, .. } => *actor,
        _ => unreachable!(),
    };
    let first_beat = if let BattleEvent::UnitDodged { target, .. } = &events[*idx] {
        let t = *target;
        let ev = events[*idx].clone();
        *idx += 1;
        ImpactBeat {
            target: t,
            strike_index: 0,
            wave_index: 0,
            is_magic_combo_wave: false,
            protector: None,
            primary_events: vec![ev],
            reactions: Vec::new(),
        }
    } else if let Some(b) = consume_damage_beat(events, idx, actor, 0, 0) {
        b
    } else {
        let ev = events[*idx].clone();
        *idx += 1;
        return ActionSequence {
            seq_index,
            kind: ActionSequenceKind::EndOfTurnGroup {
                turn: None,
                battle_finished: false,
            },
            actor: Some(actor),
            preamble_events: Vec::new(),
            impact_beats: Vec::new(),
            trailing_events: vec![ev],
        };
    };
    let primary_target = first_beat.target;
    let mut impact_beats = vec![first_beat];

    while let Some(next_ev) = events.get(*idx) {
        match next_ev {
            BattleEvent::UnitDodged { actor: da, target: dt }
                if *da == actor && *dt == primary_target =>
            {
                let next_strike = impact_beats.len().min(u8::MAX as usize) as u8;
                let ev = next_ev.clone();
                *idx += 1;
                impact_beats.push(ImpactBeat {
                    target: primary_target,
                    strike_index: next_strike,
                    wave_index: 0,
                    is_magic_combo_wave: false,
                    protector: None,
                    primary_events: vec![ev],
                    reactions: Vec::new(),
                });
            }
            BattleEvent::DamageDealt {
                actor: da,
                target: dt,
                protected_by,
                ..
            } => {
                let same_target_or_prot = *da == actor
                    && (*dt == primary_target
                        || (*protected_by == Some(*dt)
                            && matches!(
                                events.get(*idx + 1),
                                Some(BattleEvent::DamageDealt {
                                    actor: da2,
                                    target: dt2,
                                    ..
                                }) if *da2 == actor && *dt2 == primary_target
                            )));
                if !same_target_or_prot {
                    break;
                }
                let next_strike = impact_beats.len().min(u8::MAX as usize) as u8;
                if let Some(beat) = consume_damage_beat(events, idx, actor, next_strike, 0) {
                    impact_beats.push(beat);
                } else {
                    break;
                }
            }
            _ => break,
        }
    }

    let kind = if impact_beats.len() >= 2 {
        ActionSequenceKind::MeleeMultiHit {
            actor,
            target: primary_target,
            skill_id: None,
            hit_count: impact_beats.len().min(u8::MAX as usize) as u8,
        }
    } else {
        ActionSequenceKind::MeleeSingle {
            actor,
            target: primary_target,
            is_basic_attack: true,
            skill_id: None,
        }
    };

    ActionSequence {
        seq_index,
        kind,
        actor: Some(actor),
        preamble_events: Vec::new(),
        impact_beats,
        trailing_events: Vec::new(),
    }
}

pub(super) fn compile_end_of_turn_group(
    events: &[BattleEvent],
    idx: &mut usize,
    seq_index: usize,
) -> ActionSequence {
    let mut impact_beats = Vec::new();
    let mut trailing_events = Vec::new();
    let mut turn_num = None;
    let mut battle_finished = false;

    while let Some(BattleEvent::DamageDealt { actor, target, .. }) = events.get(*idx) {
        if actor != target {
            break;
        }
        let unit = *target;
        let ev = events[*idx].clone();
        *idx += 1;
        let mut reactions = Vec::new();
        consume_unit_reactions(events, idx, unit, Some(unit), &mut reactions);
        impact_beats.push(ImpactBeat {
            target: unit,
            strike_index: 0,
            wave_index: 0,
            is_magic_combo_wave: false,
            protector: None,
            primary_events: vec![ev],
            reactions,
        });
    }

    while *idx < events.len() {
        match &events[*idx] {
            BattleEvent::TurnEnded { turn } => {
                turn_num = Some(*turn);
                trailing_events.push(events[*idx].clone());
                *idx += 1;
            }
            BattleEvent::BattleFinished { .. } => {
                battle_finished = true;
                trailing_events.push(events[*idx].clone());
                *idx += 1;
            }
            _ => break,
        }
    }

    ActionSequence {
        seq_index,
        kind: ActionSequenceKind::EndOfTurnGroup {
            turn: turn_num,
            battle_finished,
        },
        actor: None,
        preamble_events: Vec::new(),
        impact_beats,
        trailing_events,
    }
}
