use game_ai::{
    build_hexagram_sovereign_squad, build_star_mansion_squad, decide_hexagram_sovereign_turn,
    decide_star_mansion_turn, ActionIntent, HexagramEncounterKind, PlayerTelemetryTracker,
    StarMansionFormation,
};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn player_5_team(data: &GameData) -> Vec<BattleUnitInit> {
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];
    classes
        .iter()
        .enumerate()
        .map(|(slot, &cid)| {
            let stats = compute_character_base_stats(data, cid).unwrap();
            let cls = data.class(cid).unwrap();
            BattleUnitInit::hero(
                uref(BattleSide::TeamA, slot as u8),
                format!("玩家{}", cls.name),
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
        })
        .collect()
}

#[test]
fn all_four_star_mansion_formations_deploy_and_coordinate_without_conflict() {
    let data = GameData::load_embedded().unwrap();

    for (idx, formation) in [
        StarMansionFormation::AzureDragonControl,
        StarMansionFormation::WhiteTigerBurst,
        StarMansionFormation::VermilionBirdMagic,
        StarMansionFormation::BlackTortoiseCounter,
    ]
    .into_iter()
    .enumerate()
    {
        let mut units = player_5_team(&data);
        units.extend(build_star_mansion_squad(
            &data,
            formation,
            BattleSide::TeamB,
            1900 + idx as u64,
        ));
        let eng = BattleEngine::new(
            BattleInitState::new(
                1900 + idx as u64,
                BattleContext::PveActivity {
                    activity_id: "star_mansions".into(),
                    stage: 1,
                },
                77 + idx as u64,
                units,
            ),
            &data,
        )
        .unwrap();

        // 5 NPC heroes + 5 auto-deployed NPC pets = 10 NPC units on TeamB
        let npc_count = eng
            .snapshot()
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB)
            .count();
        assert_eq!(npc_count, 10, "{} must deploy 5 heroes + 5 pets", formation.title());

        let plan = decide_star_mansion_turn(&eng, &data, BattleSide::TeamB, formation);
        assert_eq!(plan.decisions.len(), 10);

        // Zero double-seal collision in AzureDragonControl (dual Lingxu!)
        if formation == StarMansionFormation::AzureDragonControl {
            let seals: Vec<UnitRef> = plan
                .decisions
                .iter()
                .filter_map(|(_, a)| match a.intent {
                    ActionIntent::Seal(t) => Some(t),
                    _ => None,
                })
                .collect();
            if seals.len() >= 2 {
                assert_ne!(seals[0], seals[1], "dual-sealer Star Mansion must never double-seal");
            }
        }
    }
}

#[test]
fn hexagram_sovereign_equips_10_artifacts_each_and_never_peeks_unrevealed_player_commands() {
    let data = GameData::load_embedded().unwrap();

    for kind in [
        HexagramEncounterKind::QianHeaven,
        HexagramEncounterKind::KunEarth,
        HexagramEncounterKind::JiJiHarmony,
        HexagramEncounterKind::DaYouBlaze,
    ] {
        let squad = build_hexagram_sovereign_squad(&data, kind, BattleSide::TeamB, 1964);
        assert_eq!(squad.len(), 5);
        for hero in &squad {
            assert_eq!(
                hero.artifacts.equipped_count(),
                10,
                "{} hero {} must carry full 10-slot artifact loadout",
                kind.title(),
                hero.name
            );
        }
    }

    // Mathematical fairness check: mutating unrevealed player pending_commands MUST NOT change NPC plan!
    let mut units = player_5_team(&data);
    units[4].initial_rage = 140; // Publicly observable high rage on player Jishi
    units.extend(build_hexagram_sovereign_squad(
        &data,
        HexagramEncounterKind::JiJiHarmony,
        BattleSide::TeamB,
        6401,
    ));
    let init = BattleInitState::new(
        6401,
        BattleContext::PveActivity {
            activity_id: "hexagram_trials".into(),
            stage: 1,
        },
        6401,
        units,
    );

    let mut eng_a = BattleEngine::new(init.clone(), &data).unwrap();
    let mut eng_b = BattleEngine::new(init, &data).unwrap();

    // Submit totally different unrevealed player commands to eng_a vs eng_b
    for slot in 0..5u8 {
        eng_a
            .submit_command(uref(BattleSide::TeamA, slot), TurnCommand::Defend)
            .unwrap();
        eng_b
            .submit_command(
                uref(BattleSide::TeamA, slot),
                TurnCommand::BasicAttack {
                    target: uref(BattleSide::TeamB, slot),
                },
            )
            .unwrap();
    }

    let tracker = PlayerTelemetryTracker::new();
    let plan_a = decide_hexagram_sovereign_turn(&eng_a, &data, BattleSide::TeamB, &tracker);
    let plan_b = decide_hexagram_sovereign_turn(&eng_b, &data, BattleSide::TeamB, &tracker);

    let cmds_a: Vec<(UnitRef, TurnCommand)> = plan_a
        .decisions
        .into_iter()
        .map(|(u, a)| (u, a.command))
        .collect();
    let cmds_b: Vec<(UnitRef, TurnCommand)> = plan_b
        .decisions
        .into_iter()
        .map(|(u, a)| (u, a.command))
        .collect();
    assert_eq!(
        cmds_a, cmds_b,
        "HexagramSovereign AI must be 100% fair and never peek unrevealed pending_commands"
    );
}

#[test]
fn hexagram_sovereign_exceeds_65pct_rage_snipe_70pct_corpse_camp_and_preemptive_defense() {
    let data = GameData::load_embedded().unwrap();

    // 1. Measure 锁魂镇岳铃 high-rage snipe rate across 30 encounters (must be > 65%)
    let mut snipe_hits = 0usize;
    let total_snipe_trials = 30usize;
    for trial in 0..total_snipe_trials {
        let mut units = player_5_team(&data);
        let high_rage_slot = (trial % 2) as u8 * 4; // alternates Lingxu (0) and Jishi (4)
        units[high_rage_slot as usize].initial_rage = 135;
        units.extend(build_hexagram_sovereign_squad(
            &data,
            HexagramEncounterKind::JiJiHarmony,
            BattleSide::TeamB,
            7000 + trial as u64,
        ));
        let mut eng = BattleEngine::new(
            BattleInitState::new(
                7000 + trial as u64,
                BattleContext::PveActivity {
                    activity_id: "hexagram_trials".into(),
                    stage: 1,
                },
                7000 + trial as u64,
                units,
            ),
            &data,
        )
        .unwrap();

        let tracker = PlayerTelemetryTracker::new();
        let plan = decide_hexagram_sovereign_turn(&eng, &data, BattleSide::TeamB, &tracker);
        for (u, act) in plan.decisions {
            let _ = eng.submit_command(u, act.command);
        }
        let res = eng.resolve_turn(&data).unwrap();
        let sniped = res.events.iter().any(|e| {
            matches!(
                e,
                BattleEvent::RageChanged { target, delta }
                if *target == uref(BattleSide::TeamA, high_rage_slot) && *delta <= -60
            )
        });
        if sniped {
            snipe_hits += 1;
        }
    }
    let snipe_rate = snipe_hits as f32 / total_snipe_trials as f32;
    assert!(
        snipe_rate > 0.65,
        "HexagramSovereign high-rage 锁魂镇岳铃 hit rate must exceed 65%, got {:.1}% ({}/{})",
        snipe_rate * 100.0,
        snipe_hits,
        total_snipe_trials
    );

    // 2. Measure coordinated corpse-camp (合火守尸) effectiveness after player revive across 30 trials (must be > 70%)
    let mut corpse_camp_success = 0usize;
    let total_camp_trials = 30usize;
    for trial in 0..total_camp_trials {
        let mut units = player_5_team(&data);
        // Simulate player slot 3 (Xuanlei) just revived at ~35% HP!
        units[3].initial_hp = Some((units[3].stats.hp as f32 * 0.35).round() as u32);
        units.extend(build_hexagram_sovereign_squad(
            &data,
            HexagramEncounterKind::QianHeaven,
            BattleSide::TeamB,
            8000 + trial as u64,
        ));
        let mut eng = BattleEngine::new(
            BattleInitState::new(
                8000 + trial as u64,
                BattleContext::PveActivity {
                    activity_id: "hexagram_trials".into(),
                    stage: 1,
                },
                8000 + trial as u64,
                units,
            ),
            &data,
        )
        .unwrap();

        let mut tracker = PlayerTelemetryTracker::new();
        // Feed public Revived event from previous turn
        tracker.observe_turn(
            BattleSide::TeamB,
            1,
            &[BattleEvent::Revived {
                actor: uref(BattleSide::TeamA, 4),
                target: uref(BattleSide::TeamA, 3),
                hp_restored: 700,
            }],
        );

        let plan = decide_hexagram_sovereign_turn(&eng, &data, BattleSide::TeamB, &tracker);
        for (u, act) in plan.decisions {
            let _ = eng.submit_command(u, act.command);
        }
        // Player side tries defending to survive
        for slot in 0..5u8 {
            let _ = eng.submit_command(uref(BattleSide::TeamA, slot), TurnCommand::Defend);
        }
        let _ = eng.resolve_turn(&data).unwrap();
        if !eng.unit(uref(BattleSide::TeamA, 3)).unwrap().alive {
            corpse_camp_success += 1;
        }
    }
    let camp_rate = corpse_camp_success as f32 / total_camp_trials as f32;
    assert!(
        camp_rate > 0.70,
        "HexagramSovereign corpse-camp effectiveness must exceed 70%, got {:.1}% ({}/{})",
        camp_rate * 100.0,
        corpse_camp_success,
        total_camp_trials
    );

    // 3. Verify pre-emptive shield / phys-immune / pet Protect when player focuses an NPC unit!
    let mut units = player_5_team(&data);
    let mut kun = build_hexagram_sovereign_squad(
        &data,
        HexagramEncounterKind::KunEarth,
        BattleSide::TeamB,
        9001,
    );
    // NPC slot 2 (Xuanlei) dropped to 55% HP after player focus fire last turn
    kun[2].initial_hp = Some((kun[2].stats.hp as f32 * 0.55).round() as u32);
    units.extend(kun);
    let eng = BattleEngine::new(
        BattleInitState::new(
            9001,
            BattleContext::PveActivity {
                activity_id: "hexagram_trials".into(),
                stage: 1,
            },
            9001,
            units,
        ),
        &data,
    )
    .unwrap();

    let mut tracker = PlayerTelemetryTracker::new();
    tracker.observe_turn(
        BattleSide::TeamB,
        1,
        &[BattleEvent::DamageDealt {
            actor: uref(BattleSide::TeamA, 1),
            target: uref(BattleSide::TeamB, 2),
            amount: 1400,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        }],
    );
    assert_eq!(
        tracker.predicted_player_focus_on_me,
        Some(uref(BattleSide::TeamB, 2))
    );

    let plan = decide_hexagram_sovereign_turn(&eng, &data, BattleSide::TeamB, &tracker);
    let protected_or_warded = plan.decisions.iter().any(|(_, act)| {
        matches!(
            &act.command,
            TurnCommand::Protect { ally } if *ally == uref(BattleSide::TeamB, 2)
        ) || matches!(
            &act.command,
            TurnCommand::UseSkill { skill_id, target }
            if (skill_id == "jishi_phys_ward" || skill_id == "jishi_shield_heal")
                && *target == uref(BattleSide::TeamB, 2)
        )
    });
    assert!(
        protected_or_warded,
        "HexagramSovereign must respond to focus-fire telemetry with pre-emptive shield/ward/protect"
    );
}
