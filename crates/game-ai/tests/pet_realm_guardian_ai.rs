//! Verification suite for fair, no-cheat 「秘境护灵使团」 guardian tactical AI:
//! 1. Strict zero-peeking isolation (decisions bit-identical regardless of unrevealed opponent commands)
//! 2. Low-HP & controlled Bing+ summon rescue/cleanse priority by Jishi / Lingxu guardians
//! 3. Public `BattleEvent::CaptureAttempted` telemetry drives Lingxu priority seal against capturer
//! 4. Wild Bing+ summon autonomously casts rolled pet v2 active skills via `pet_tactics.rs`
//! 5. Deterministic latency gate (`< 2.0 ms/turn` across 100 full guardian turns)

use std::time::Instant;

use game_ai::{
    build_pet_realm_hourly_team_b, decide_pet_realm_guardian_turn, PetRealmCaptureTelemetry,
    PetRealmGuardianFormation,
};
use game_core::{
    compute_character_base_stats, roll_guaranteed_bing_plus_pet, BattleEngine, BattleInitState,
    BattleUnitInit, DeterministicRng, StatusEffect,
};
use game_data::{ClassId, GameData, Grade, SkillKind};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};

fn build_hourly_engine(
    data: &GameData,
    formation: PetRealmGuardianFormation,
    wild_skills_override: Option<Vec<String>>,
) -> BattleEngine {
    let mut rng = DeterministicRng::new(0x1357_2468_ABCD_EF01);
    let mut pet = roll_guaranteed_bing_plus_pet(data, 880_001, &mut rng).unwrap();
    if let Some(skills) = wild_skills_override {
        pet.skills = skills;
    }
    let mut units = Vec::new();
    for (slot, cid) in [ClassId::Tianjian, ClassId::Xuanlei, ClassId::Lingxu]
        .into_iter()
        .enumerate()
    {
        let stats = compute_character_base_stats(data, cid).unwrap();
        let cls = data.class(cid).unwrap();
        units.push(BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamA, slot: slot as u8 },
            format!("道友{slot}"),
            cid,
            cls.hero_asset_id.clone(),
            stats,
        ));
    }
    let spec = build_pet_realm_hourly_team_b(data, formation, 3, pet, 0xFACE_B00C).unwrap();
    units.extend(spec.units);

    let init = BattleInitState::new(
        77_001,
        BattleContext::PetRealm {
            map_id: "L01".into(),
            is_hourly_boss: true,
            spawn_id: Some(901),
        },
        0xCAFE_BABE,
        units,
    );
    BattleEngine::new(init, data).unwrap()
}

#[test]
fn guardian_ai_never_peeks_unrevealed_opponent_pending_commands() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let telemetry = PetRealmCaptureTelemetry::new();

    let probe_cmds = [
        TurnCommand::Defend,
        TurnCommand::BasicAttack {
            target: UnitRef { side: BattleSide::TeamB, slot: 0 },
        },
        TurnCommand::CapturePet {
            target: UnitRef { side: BattleSide::TeamB, slot: 5 },
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        },
        TurnCommand::UseSkill {
            skill_id: "tianjian_triple_slash".into(),
            target: UnitRef { side: BattleSide::TeamB, slot: 1 },
        },
    ];

    let mut baseline: Option<Vec<(UnitRef, TurnCommand)>> = None;
    for cmd in probe_cmds {
        let mut engine = build_hourly_engine(&data, PetRealmGuardianFormation::AzureWardGuardians, None);
        engine
            .submit_command(UnitRef { side: BattleSide::TeamA, slot: 0 }, cmd)
            .unwrap();
        let plan = decide_pet_realm_guardian_turn(&engine, &data, BattleSide::TeamB, &telemetry);
        let cmds: Vec<(UnitRef, TurnCommand)> =
            plan.decisions.into_iter().map(|(u, d)| (u, d.command)).collect();
        if let Some(ref expected) = baseline {
            assert_eq!(
                &cmds, expected,
                "guardian AI must be 100% invariant to unrevealed opponent pending_commands"
            );
        } else {
            baseline = Some(cmds);
        }
    }
}

#[test]
fn jishi_rescues_low_hp_and_cleanses_sealed_bing_plus_wild_summon() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let telemetry = PetRealmCaptureTelemetry::new();
    let wild_ref = UnitRef { side: BattleSide::TeamB, slot: 5 };
    let jishi_ref = UnitRef { side: BattleSide::TeamB, slot: 1 }; // 青莲护灵医 in AzureWard

    // 1. Chip Bing+ wild summon to 28% HP -> Jishi must prioritize healing or shielding it!
    let mut engine_low = build_hourly_engine(&data, PetRealmGuardianFormation::AzureWardGuardians, None);
    {
        let u = engine_low.unit_mut(wild_ref).unwrap();
        u.hp = (u.stats.hp * 28 / 100).max(1);
    }
    let plan_low = decide_pet_realm_guardian_turn(&engine_low, &data, BattleSide::TeamB, &telemetry);
    let jishi_dec = plan_low
        .decisions
        .iter()
        .find(|(u, _)| *u == jishi_ref)
        .expect("jishi decision")
        .1
        .clone();
    let rescued_wild = match &jishi_dec.command {
        TurnCommand::UseSkill { skill_id, target } => {
            let k = data.skill(skill_id).map(|s| s.kind);
            matches!(k, Some(SkillKind::Heal | SkillKind::Buff))
                && (*target == wild_ref || target.side == BattleSide::TeamB)
        }
        TurnCommand::UseArtifact { .. } => {
            jishi_dec.reason.contains("wild_boss")
        }
        _ => false,
    };
    assert!(
        rescued_wild,
        "Jishi must rescue 28%-HP Bing+ wild summon, got {:?} ({})",
        jishi_dec.command, jishi_dec.reason
    );

    // 2. Seal Bing+ wild summon (`seal_both`) -> Jishi or Lingxu must cleanse it!
    let mut engine_seal = build_hourly_engine(&data, PetRealmGuardianFormation::AzureWardGuardians, None);
    {
        let u = engine_seal.unit_mut(wild_ref).unwrap();
        u.statuses.push(StatusEffect::new("seal_both", 2, 0));
    }
    let plan_seal = decide_pet_realm_guardian_turn(&engine_seal, &data, BattleSide::TeamB, &telemetry);
    let any_cleanse = plan_seal.decisions.iter().any(|(_, d)| match &d.command {
        TurnCommand::UseSkill { skill_id, target } => {
            data.skill(skill_id).is_some_and(|s| s.kind == SkillKind::Cleanse)
                && (*target == wild_ref || target.side == BattleSide::TeamB)
        }
        TurnCommand::UseArtifact { .. } => d.reason.contains("cleanse"),
        _ => false,
    });
    assert!(
        any_cleanse,
        "guardians must cleanse sealed Bing+ wild summon, got {:?}",
        plan_seal
            .decisions
            .iter()
            .map(|(u, d)| (*u, &d.command, d.reason))
            .collect::<Vec<_>>()
    );
}

#[test]
fn lingxu_disrupts_publicly_observed_repeating_capturer_and_wild_pet_uses_v2_skills() {
    let data = GameData::load_embedded().expect("embedded GameData");

    // 1. Feed public CaptureAttempted history for TeamA slot 1 -> Lingxu sealer prioritizes sealing slot 1
    let mut telemetry = PetRealmCaptureTelemetry::new();
    let capturer = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let events = vec![
        BattleEvent::CaptureAttempted {
            actor: capturer,
            target: UnitRef { side: BattleSide::TeamB, slot: 5 },
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
            rate_bps: 4200,
            success: false,
            escrowed_until_victory: false,
            pet_name: "玉麒麟".into(),
            grade: Some(Grade::Yi),
        },
        BattleEvent::CaptureAttempted {
            actor: capturer,
            target: UnitRef { side: BattleSide::TeamB, slot: 5 },
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
            rate_bps: 4200,
            success: false,
            escrowed_until_victory: false,
            pet_name: "玉麒麟".into(),
            grade: Some(Grade::Yi),
        },
    ];
    telemetry.observe_turn(BattleSide::TeamB, 1, &events);
    assert_eq!(telemetry.top_capturer_threat(&build_hourly_engine(&data, PetRealmGuardianFormation::AzureWardGuardians, None), BattleSide::TeamB), Some((capturer, 2)));

    // Give Bing+ wild summon an active pet v2 skill so we also verify pet_tactics execution!
    let engine = build_hourly_engine(
        &data,
        PetRealmGuardianFormation::AzureWardGuardians,
        Some(vec!["p_aoe_thunder_high".into(), "p_aoe_flame_high".into()]),
    );
    let plan = decide_pet_realm_guardian_turn(&engine, &data, BattleSide::TeamB, &telemetry);

    let lingxu_sealed_capturer = plan.decisions.iter().any(|(u, d)| {
        *u == UnitRef { side: BattleSide::TeamB, slot: 0 }
            && matches!(&d.command, TurnCommand::UseSkill { skill_id, target }
                if *target == capturer && data.skill(skill_id).is_some_and(|s| s.kind == SkillKind::Seal))
    });
    assert!(
        lingxu_sealed_capturer,
        "Lingxu sealer must disrupt repeating capturer slot 1, got {:?}",
        plan.decisions
            .iter()
            .map(|(u, d)| (*u, &d.command, d.reason))
            .collect::<Vec<_>>()
    );

    // 2. Wild Bing+ summon actively casts its rolled v2 pet skill via pet_tactics.rs
    let wild_dec = plan
        .decisions
        .iter()
        .find(|(u, _)| *u == UnitRef { side: BattleSide::TeamB, slot: 5 })
        .expect("wild summon decision");
    assert!(
        matches!(&wild_dec.1.command, TurnCommand::UseSkill { skill_id, .. } if skill_id.starts_with("p_")),
        "wild Bing+ summon must actively cast its rolled v2 skill, got {:?}",
        wild_dec.1.command
    );

    // 3. Latency gate: 100 full guardian turn decisions average strictly < 2.0 ms/turn
    let start = Instant::now();
    for _ in 0..100 {
        let p = decide_pet_realm_guardian_turn(&engine, &data, BattleSide::TeamB, &telemetry);
        assert_eq!(p.decisions.len(), 5);
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / 100.0;
    assert!(
        avg_ms < 2.0,
        "guardian AI latency must be < 2.0 ms/turn, measured {avg_ms:.3} ms/turn"
    );
}
