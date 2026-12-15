//! Pure causal beat & reaction sub-chain parsers for `choreo_compiler`.

use shared_proto::{BattleEvent, UnitRef};

use super::types::{ImpactBeat, ReactionKind, ReactionSubBeat};

pub(super) fn is_action_boundary(ev: &BattleEvent) -> bool {
    matches!(
        ev,
        BattleEvent::TurnStarted { .. }
            | BattleEvent::SkillCast { .. }
            | BattleEvent::ArtifactCast { .. }
            | BattleEvent::PetSummoned { .. }
            | BattleEvent::PetRecalled { .. }
            | BattleEvent::MedicineApplied { .. }
            | BattleEvent::MedicineResisted { .. }
            | BattleEvent::ActionSkipped { .. }
            | BattleEvent::UnitDefended { .. }
            | BattleEvent::UnitRetreated { .. }
            | BattleEvent::TurnEnded { .. }
            | BattleEvent::BattleFinished { .. }
    )
}

pub(super) fn consume_unit_reactions(
    events: &[BattleEvent],
    idx: &mut usize,
    subject: UnitRef,
    actor_opt: Option<UnitRef>,
    out: &mut Vec<ReactionSubBeat>,
) {
    while *idx < events.len() {
        let kind_opt = match &events[*idx] {
            BattleEvent::RageChanged { target, .. } | BattleEvent::MpChanged { target, .. }
                if *target == subject =>
            {
                Some(ReactionKind::ShieldOrResource)
            }
            BattleEvent::SurvivedFatalOneHp { unit } if *unit == subject => {
                Some(ReactionKind::SurvivedFatal)
            }
            BattleEvent::Revived { actor, target, .. }
                if *actor == subject && *target == subject =>
            {
                Some(ReactionKind::BlessedRevive)
            }
            BattleEvent::UnitDefeated { unit } | BattleEvent::UnitExitedField { unit, .. } if *unit == subject => Some(ReactionKind::Defeated),
            BattleEvent::StatusApplied { actor, target, .. }
                if actor_opt == Some(*actor) && *target == subject =>
            {
                Some(ReactionKind::StatusChange)
            }
            BattleEvent::StatusCleansed { actor, target, .. }
                if actor_opt == Some(*actor) && *target == subject =>
            {
                Some(ReactionKind::StatusChange)
            }
            _ => None,
        };
        let Some(kind) = kind_opt else {
            break;
        };
        out.push(ReactionSubBeat {
            kind,
            subject,
            events: vec![events[*idx].clone()],
        });
        *idx += 1;
    }
}

pub(super) fn consume_damage_beat(
    events: &[BattleEvent],
    idx: &mut usize,
    actor: UnitRef,
    strike_index: u8,
    wave_index: u8,
) -> Option<ImpactBeat> {
    let BattleEvent::DamageDealt {
        actor: first_actor,
        target: first_target,
        is_magic_combo: first_combo,
        protected_by: first_prot,
        ..
    } = events.get(*idx)?
    else {
        return None;
    };
    if *first_actor != actor || *first_target == actor {
        return None;
    }

    let mut primary_events = Vec::new();
    let mut reactions = Vec::new();
    let primary_target: UnitRef;
    let protector: Option<UnitRef>;
    let is_magic_combo_wave: bool;

    // Protector-share damage (`protected_by == Some(first_target)`) is emitted immediately
    // before the protected primary target's damage share; merge both into one causal beat.
    if *first_prot == Some(*first_target) {
        let prot_ref = *first_target;
        let mut prot_ev_list = vec![events[*idx].clone()];
        *idx += 1;
        let mut prot_sub = Vec::new();
        consume_unit_reactions(events, idx, prot_ref, Some(actor), &mut prot_sub);
        for sub in prot_sub {
            prot_ev_list.extend(sub.events);
        }

        let follows_primary = matches!(
            events.get(*idx),
            Some(BattleEvent::DamageDealt {
                actor: da2,
                target: dt2,
                protected_by: pb2,
                ..
            }) if *da2 == actor && *pb2 == Some(prot_ref) && *dt2 != prot_ref
        );
        if follows_primary {
            let BattleEvent::DamageDealt {
                target: dt2,
                is_magic_combo: mc2,
                ..
            } = &events[*idx]
            else {
                unreachable!()
            };
            primary_target = *dt2;
            protector = Some(prot_ref);
            is_magic_combo_wave = *mc2;
            primary_events.push(events[*idx].clone());
            *idx += 1;
            reactions.push(ReactionSubBeat {
                kind: ReactionKind::ProtectorShare,
                subject: prot_ref,
                events: prot_ev_list,
            });
            consume_unit_reactions(events, idx, primary_target, Some(actor), &mut reactions);
        } else {
            primary_target = prot_ref;
            protector = Some(prot_ref);
            is_magic_combo_wave = *first_combo;
            primary_events.extend(prot_ev_list);
        }
    } else {
        primary_target = *first_target;
        protector = *first_prot;
        is_magic_combo_wave = *first_combo;
        primary_events.push(events[*idx].clone());
        *idx += 1;
        consume_unit_reactions(events, idx, primary_target, Some(actor), &mut reactions);
    }

    // Consume attacker-side immediate consequences: lifesteal, rage, thorns/counter retaliation.
    while *idx < events.len() {
        match &events[*idx] {
            BattleEvent::Healed { actor: ha, target: ht, .. } if *ha == actor && *ht == actor => {
                reactions.push(ReactionSubBeat {
                    kind: ReactionKind::LifestealHeal,
                    subject: actor,
                    events: vec![events[*idx].clone()],
                });
                *idx += 1;
            }
            BattleEvent::RageChanged { target: rt, .. } if *rt == actor => {
                reactions.push(ReactionSubBeat {
                    kind: ReactionKind::ShieldOrResource,
                    subject: actor,
                    events: vec![events[*idx].clone()],
                });
                *idx += 1;
            }
            BattleEvent::DamageDealt {
                actor: ra,
                target: rt,
                ..
            } if *ra == primary_target && *rt == actor => {
                let mut retal_events = vec![events[*idx].clone()];
                *idx += 1;
                let mut actor_subs = Vec::new();
                consume_unit_reactions(events, idx, actor, Some(primary_target), &mut actor_subs);
                for sub in actor_subs {
                    retal_events.extend(sub.events);
                }
                reactions.push(ReactionSubBeat {
                    kind: ReactionKind::ThornsOrCounter,
                    subject: actor,
                    events: retal_events,
                });
            }
            _ => break,
        }
    }

    Some(ImpactBeat {
        target: primary_target,
        strike_index,
        wave_index,
        is_magic_combo_wave,
        protector,
        primary_events,
        reactions,
    })
}

pub(super) fn consume_cast_consequences(
    events: &[BattleEvent],
    idx: &mut usize,
    actor: UnitRef,
    impact_beats: &mut Vec<ImpactBeat>,
    trailing_events: &mut Vec<BattleEvent>,
) {
    while *idx < events.len() && !is_action_boundary(&events[*idx]) {
        match &events[*idx] {
            BattleEvent::DamageDealt {
                actor: da,
                target: dt,
                is_magic_combo,
                ..
            } if *da == actor && *dt != actor => {
                let wave = u8::from(*is_magic_combo);
                let strike_index = impact_beats
                    .iter()
                    .filter(|b| b.target == *dt && b.wave_index == wave)
                    .count() as u8;
                if let Some(beat) = consume_damage_beat(events, idx, actor, strike_index, wave) {
                    impact_beats.push(beat);
                } else {
                    break;
                }
            }
            BattleEvent::UnitDodged {
                actor: da,
                target: dt,
            } if *da == actor && *dt != actor => {
                let target = *dt;
                let strike_index = impact_beats
                    .iter()
                    .filter(|b| b.target == target && b.wave_index == 0)
                    .count() as u8;
                let ev = events[*idx].clone();
                *idx += 1;
                impact_beats.push(ImpactBeat {
                    target,
                    strike_index,
                    wave_index: 0,
                    is_magic_combo_wave: false,
                    protector: None,
                    primary_events: vec![ev],
                    reactions: Vec::new(),
                });
            }
            BattleEvent::Healed { actor: ha, target: ht, .. } if *ha == actor => {
                push_single_event_beat(events, idx, *ht, actor, impact_beats);
            }
            BattleEvent::Revived { actor: ra, target: rt, .. } if *ra == actor => {
                push_single_event_beat(events, idx, *rt, actor, impact_beats);
            }
            BattleEvent::StatusApplied {
                actor: sa,
                target: st,
                status_key,
                ..
            } if *sa == actor => {
                if *st == actor && status_key == "rest" {
                    trailing_events.push(events[*idx].clone());
                    *idx += 1;
                } else {
                    push_single_event_beat(events, idx, *st, actor, impact_beats);
                }
            }
            BattleEvent::StatusCleansed { actor: sa, target: st, .. } if *sa == actor => {
                push_single_event_beat(events, idx, *st, actor, impact_beats);
            }
            BattleEvent::MpChanged { target, .. } | BattleEvent::RageChanged { target, .. } => {
                let t = *target;
                let ev = events[*idx].clone();
                *idx += 1;
                if let Some(beat) = impact_beats.iter_mut().rev().find(|b| b.target == t) {
                    beat.reactions.push(ReactionSubBeat {
                        kind: ReactionKind::ShieldOrResource,
                        subject: t,
                        events: vec![ev],
                    });
                } else {
                    trailing_events.push(ev);
                }
            }
            _ => break,
        }
    }
}

fn push_single_event_beat(
    events: &[BattleEvent],
    idx: &mut usize,
    target: UnitRef,
    actor: UnitRef,
    impact_beats: &mut Vec<ImpactBeat>,
) {
    let ev = events[*idx].clone();
    *idx += 1;
    let mut reactions = Vec::new();
    consume_unit_reactions(events, idx, target, Some(actor), &mut reactions);
    impact_beats.push(ImpactBeat {
        target,
        strike_index: 0,
        wave_index: 0,
        is_magic_combo_wave: false,
        protector: None,
        primary_events: vec![ev],
        reactions,
    });
}
