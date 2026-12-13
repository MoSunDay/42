//! Integration tests for pure-functional `compile_turn_choreography` (XianUI TODO #1).

use game_client::battle_scene::{
    compile_turn_choreography, flatten_sequence_events, ActionSequenceKind, ReactionKind,
};
use game_data::{GameData, MedicineCategory};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn load_data() -> GameData {
    GameData::load_embedded().expect("embedded game data must load")
}

fn assert_zero_event_loss(raw: &[BattleEvent], compiled: &[game_client::battle_scene::ActionSequence]) {
    let flat = flatten_sequence_events(compiled);
    assert_eq!(
        flat.len(),
        raw.len(),
        "compiled sequences must preserve every single BattleEvent without loss or duplication"
    );
    // Multiset parity check: every raw event occurs the exact same number of times in flat output.
    let mut remaining: Vec<&BattleEvent> = flat;
    for ev in raw {
        let pos = remaining
            .iter()
            .position(|x| *x == ev)
            .unwrap_or_else(|| panic!("missing compiled event: {ev:?}"));
        remaining.swap_remove(pos);
    }
    assert!(remaining.is_empty());
}

#[test]
fn compiles_triple_slash_with_trailing_rest_and_single_melee() {
    let data = load_data();
    let actor = u(BattleSide::TeamA, 0);
    let target = u(BattleSide::TeamB, 1);

    let events = vec![
        BattleEvent::TurnStarted { turn: 1 },
        BattleEvent::SkillCast {
            actor,
            skill_id: "tianjian_triple_slash".into(),
            mp_spent: 45,
        },
        BattleEvent::MpChanged { target: actor, delta: -45 },
        BattleEvent::DamageDealt {
            actor,
            target,
            amount: 420,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::RageChanged { target, delta: 10 },
        BattleEvent::DamageDealt {
            actor,
            target,
            amount: 490,
            shield_absorbed: 0,
            is_crit: true,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::DamageDealt {
            actor,
            target,
            amount: 610,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::UnitDefeated { unit: target },
        BattleEvent::StatusApplied {
            actor,
            target: actor,
            status_key: "rest".into(),
            turns: 1,
            resisted: false,
        },
        BattleEvent::DamageDealt {
            actor: u(BattleSide::TeamB, 0),
            target: actor,
            amount: 195,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
    ];

    let seqs = compile_turn_choreography(&events, &data);
    assert_zero_event_loss(&events, &seqs);
    assert_eq!(seqs.len(), 3);
    assert_eq!(seqs[0].kind, ActionSequenceKind::TurnBanner { turn: 1 });
    assert_eq!(
        seqs[1].kind,
        ActionSequenceKind::MeleeMultiHit {
            actor,
            target,
            skill_id: Some("tianjian_triple_slash".into()),
            hit_count: 3,
        }
    );
    assert_eq!(
        seqs[2].kind,
        ActionSequenceKind::MeleeSingle {
            actor: u(BattleSide::TeamB, 0),
            target: actor,
            is_basic_attack: true,
            skill_id: None,
        }
    );
    assert_eq!(seqs[1].impact_beats.len(), 3);
    assert_eq!(seqs[1].impact_beats[0].strike_index, 0);
    assert_eq!(seqs[1].impact_beats[1].strike_index, 1);
    assert_eq!(seqs[1].impact_beats[2].strike_index, 2);
    assert!(seqs[1].impact_beats[2]
        .reactions
        .iter()
        .any(|r| r.kind == ReactionKind::Defeated && r.subject == target));
    assert_eq!(seqs[1].trailing_events.len(), 1);
}

#[test]
fn compiles_five_target_aoe_with_magic_combo_second_wave() {
    let data = load_data();
    let mage = u(BattleSide::TeamA, 2);
    let mut events = vec![
        BattleEvent::SkillCast {
            actor: mage,
            skill_id: "xuanlei_sky_thunder".into(),
            mp_spent: 60,
        },
        BattleEvent::MpChanged { target: mage, delta: -60 },
    ];
    for slot in 0..5 {
        events.push(BattleEvent::DamageDealt {
            actor: mage,
            target: u(BattleSide::TeamB, slot),
            amount: 310 + slot as u32 * 10,
            shield_absorbed: 0,
            is_crit: slot == 2,
            is_magic_combo: false,
            protected_by: None,
        });
    }
    for slot in 0..3 {
        events.push(BattleEvent::DamageDealt {
            actor: mage,
            target: u(BattleSide::TeamB, slot),
            amount: 165,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: true,
            protected_by: None,
        });
    }

    let seqs = compile_turn_choreography(&events, &data);
    assert_zero_event_loss(&events, &seqs);
    assert_eq!(seqs.len(), 1);
    assert_eq!(
        seqs[0].kind,
        ActionSequenceKind::AoeWaveSpell {
            actor: mage,
            skill_id: "xuanlei_sky_thunder".into(),
            is_support: false,
            has_magic_combo: true,
        }
    );
    let wave0 = seqs[0].impact_beats.iter().filter(|b| b.wave_index == 0).count();
    let wave1 = seqs[0].impact_beats.iter().filter(|b| b.wave_index == 1).count();
    assert_eq!(wave0, 5);
    assert_eq!(wave1, 3);
}

#[test]
fn compiles_basic_attack_with_protection_lifesteal_thorns_counter_and_double_strike() {
    let data = load_data();
    let pet_atk = u(BattleSide::TeamA, 5);
    let target = u(BattleSide::TeamB, 0);
    let protector = u(BattleSide::TeamB, 5);

    let events = vec![
        // Strike 1: protected by enemy pet, triggers lifesteal + thorns + counter-attack
        BattleEvent::DamageDealt {
            actor: pet_atk,
            target: protector,
            amount: 180,
            shield_absorbed: 40,
            is_crit: false,
            is_magic_combo: false,
            protected_by: Some(protector),
        },
        BattleEvent::RageChanged { target: protector, delta: 6 },
        BattleEvent::DamageDealt {
            actor: pet_atk,
            target,
            amount: 170,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: Some(protector),
        },
        BattleEvent::SurvivedFatalOneHp { unit: target },
        BattleEvent::Healed {
            actor: pet_atk,
            target: pet_atk,
            amount: 34,
        },
        BattleEvent::DamageDealt {
            actor: target,
            target: pet_atk,
            amount: 35,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::DamageDealt {
            actor: target,
            target: pet_atk,
            amount: 140,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::Revived {
            actor: pet_atk,
            target: pet_atk,
            hp_restored: 420,
        },
        // Strike 2: double_strike follow-up
        BattleEvent::DamageDealt {
            actor: pet_atk,
            target,
            amount: 210,
            shield_absorbed: 0,
            is_crit: true,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::UnitDefeated { unit: target },
    ];

    let seqs = compile_turn_choreography(&events, &data);
    assert_zero_event_loss(&events, &seqs);
    assert_eq!(seqs.len(), 1);
    assert_eq!(
        seqs[0].kind,
        ActionSequenceKind::MeleeMultiHit {
            actor: pet_atk,
            target,
            skill_id: None,
            hit_count: 2,
        }
    );
    let beat0 = &seqs[0].impact_beats[0];
    assert_eq!(beat0.protector, Some(protector));
    assert!(beat0.reactions.iter().any(|r| r.kind == ReactionKind::ProtectorShare));
    assert!(beat0.reactions.iter().any(|r| r.kind == ReactionKind::SurvivedFatal));
    assert!(beat0.reactions.iter().any(|r| r.kind == ReactionKind::LifestealHeal));
    let retals: Vec<_> = beat0
        .reactions
        .iter()
        .filter(|r| r.kind == ReactionKind::ThornsOrCounter)
        .collect();
    assert_eq!(retals.len(), 2);
    assert_eq!(retals[1].events.len(), 2, "counter attack + blessed self-revive stay grouped");
}

#[test]
fn compiles_seal_artifact_summon_medicine_blocked_and_grouped_end_of_turn_dots() {
    let data = load_data();
    let sealer = u(BattleSide::TeamA, 0);
    let healer = u(BattleSide::TeamA, 3);
    let pet_a = u(BattleSide::TeamA, 5);
    let enemy0 = u(BattleSide::TeamB, 0);
    let enemy1 = u(BattleSide::TeamB, 1);

    let events = vec![
        BattleEvent::TurnStarted { turn: 4 },
        // 1. Single seal
        BattleEvent::SkillCast {
            actor: sealer,
            skill_id: "lingxu_fengshen_seal".into(),
            mp_spent: 40,
        },
        BattleEvent::StatusApplied {
            actor: sealer,
            target: enemy0,
            status_key: "seal_magic".into(),
            turns: 2,
            resisted: false,
        },
        // 2. Tactical artifact with PVP charge consumption
        BattleEvent::ArtifactCast {
            actor: healer,
            artifact_id: "art_xuanhuang_bell".into(),
            rage_spent: 80,
            pvp_charge_consumed: true,
            remaining_charges: 4,
        },
        BattleEvent::RageChanged { target: healer, delta: -80 },
        BattleEvent::StatusApplied {
            actor: healer,
            target: sealer,
            status_key: "shield".into(),
            turns: 2,
            resisted: false,
        },
        // 3. Summon pet + medicine resistance + action skipped
        BattleEvent::PetSummoned {
            owner: sealer,
            pet_unit: pet_a,
            pet_name: "九尾灵狐".into(),
            summons_used: 2,
        },
        BattleEvent::MedicineApplied {
            actor: pet_a,
            target: sealer,
            medicine_id: "med_hp_large".into(),
            category: MedicineCategory::HealHp,
            battle_count: 3,
            turn_count: 3,
            reduction_pct: 25,
            effective_value: 600,
            succeeded: true,
        },
        BattleEvent::ActionSkipped {
            actor: enemy0,
            reason: "sealed_magic".into(),
        },
        // 4. Grouped end-of-turn burns on two units + TurnEnded + BattleFinished
        BattleEvent::DamageDealt {
            actor: enemy0,
            target: enemy0,
            amount: 120,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::UnitDefeated { unit: enemy0 },
        BattleEvent::DamageDealt {
            actor: enemy1,
            target: enemy1,
            amount: 95,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
        BattleEvent::TurnEnded { turn: 4 },
        BattleEvent::BattleFinished {
            winner: Some(BattleSide::TeamA),
            total_turns: 4,
        },
    ];

    let seqs = compile_turn_choreography(&events, &data);
    assert_zero_event_loss(&events, &seqs);
    assert_eq!(seqs.len(), 7);
    assert!(matches!(seqs[0].kind, ActionSequenceKind::TurnBanner { turn: 4 }));
    assert!(matches!(
        seqs[1].kind,
        ActionSequenceKind::SingleSpellOrSeal { is_seal: true, .. }
    ));
    assert!(matches!(
        seqs[2].kind,
        ActionSequenceKind::TacticalArtifact { pvp_charge_consumed: true, .. }
    ));
    assert!(matches!(
        seqs[3].kind,
        ActionSequenceKind::SummonOrMedicine { is_summon: true, .. }
    ));
    assert!(matches!(
        seqs[4].kind,
        ActionSequenceKind::SummonOrMedicine { is_summon: false, .. }
    ));
    assert!(matches!(seqs[5].kind, ActionSequenceKind::ActionBlocked { .. }));
    assert_eq!(
        seqs[6].kind,
        ActionSequenceKind::EndOfTurnGroup {
            turn: Some(4),
            battle_finished: true,
        }
    );
    assert_eq!(seqs[6].impact_beats.len(), 2, "both end-of-turn burn ticks grouped together");
}
