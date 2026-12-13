use std::collections::{BTreeMap, BTreeSet};

use game_core::battle::{replay_and_verify, BattleEngine, BattleInitState, BattleRecorder};
use game_data::GameData;
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};
use xianarena::dataset::schema::{
    compute_game_data_fingerprint, compute_turn_attributions, compute_unit_legal_mask,
    extract_omniscient_state, extract_partial_obs, read_bincode_shard,
    read_bincode_shard_filtered, verify_zero_leakage, write_bincode_shard, BattleTrajectory,
    FogOfWarTracker, JointTeamAction, PolicySource, StepValueTarget, TurnStepRecord,
    UnitDecisionRecord, TRAJECTORY_SCHEMA_VERSION,
};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, PetRosterSpec, TeamCompPreset};
use xianarena::opponents::{ArenaController, PolicySpec};

#[test]
fn dual_perspective_trajectory_aligns_turn_by_turn_with_battle_replay_and_roundtrips_jsonl_and_bincode() {
    let data = GameData::load_embedded().unwrap();
    let fp = compute_game_data_fingerprint(&data);
    assert_eq!(fp.len(), 64);

    let seed = 2026_9001u64;
    let specs_a = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::SafeLv6);
    let specs_b = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::SafeLv6);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(&data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64)
                .unwrap()
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        units.push(
            build_hero_loadout(
                &data,
                BattleSide::TeamB,
                slot as u8,
                spec,
                seed + 100 + slot as u64,
            )
            .unwrap()
            .unit_init,
        );
    }

    let mut init = BattleInitState::new(
        9001,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = 20;

    let mut recorder = BattleRecorder::new(init, &data).unwrap();
    let mut ctrl_a = ArenaController::new(PolicySpec::UtilityGuildWar, BattleSide::TeamA, seed ^ 1);
    let mut ctrl_b = ArenaController::new(PolicySpec::UtilityGuildWar, BattleSide::TeamB, seed ^ 2);
    let mut fog_a = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog_b = FogOfWarTracker::new(BattleSide::TeamB);
    let mut allowed_arts_for_a: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();
    let mut allowed_arts_for_b: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();

    let mut steps = Vec::new();
    let mut winner = None;

    for _ in 0..20 {
        if recorder.engine().is_finished() {
            break;
        }
        let turn = recorder.engine().turn();
        let omni = extract_omniscient_state(recorder.engine());
        let obs_a = extract_partial_obs(recorder.engine(), BattleSide::TeamA, &mut fog_a);
        let obs_b = extract_partial_obs(recorder.engine(), BattleSide::TeamB, &mut fog_b);

        // Zero-leakage check every turn before commands resolve
        verify_zero_leakage(&obs_a, &omni, &allowed_arts_for_a).unwrap();
        verify_zero_leakage(&obs_b, &omni, &allowed_arts_for_b).unwrap();

        let cmds_a = ctrl_a.decide_turn(recorder.engine(), &data);
        let cmds_b = ctrl_b.decide_turn(recorder.engine(), &data);

        let mut dec_a = Vec::new();
        for (u, cmd) in &cmds_a {
            let mask = compute_unit_legal_mask(recorder.engine(), *u, &data);
            assert!(
                mask.is_command_legal(cmd),
                "TeamA {:?} command {:?} must satisfy authoritative legal action mask on turn {}",
                u,
                cmd,
                turn
            );
            dec_a.push(UnitDecisionRecord {
                unit_ref: *u,
                chosen: cmd.clone(),
                legal_mask: mask,
                policy_dist: Vec::new(),
            });
            recorder.submit_command(*u, cmd.clone()).unwrap();
        }
        let mut dec_b = Vec::new();
        for (u, cmd) in &cmds_b {
            let mask = compute_unit_legal_mask(recorder.engine(), *u, &data);
            assert!(
                mask.is_command_legal(cmd),
                "TeamB {:?} command {:?} must satisfy authoritative legal action mask on turn {}",
                u,
                cmd,
                turn
            );
            dec_b.push(UnitDecisionRecord {
                unit_ref: *u,
                chosen: cmd.clone(),
                legal_mask: mask,
                policy_dist: Vec::new(),
            });
            recorder.submit_command(*u, cmd.clone()).unwrap();
        }

        let res = recorder.resolve_turn(&data).unwrap();
        ctrl_a.observe_turn(res.turn, &res.events);
        ctrl_b.observe_turn(res.turn, &res.events);
        fog_a.observe_turn_events(recorder.engine(), &res.events);
        fog_b.observe_turn_events(recorder.engine(), &res.events);
        for ev in &res.events {
            if let shared_proto::BattleEvent::ArtifactCast {
                actor, artifact_id, ..
            } = ev
            {
                match actor.side {
                    BattleSide::TeamB => {
                        allowed_arts_for_a
                            .entry(actor.slot)
                            .or_default()
                            .insert(artifact_id.clone());
                    }
                    BattleSide::TeamA => {
                        allowed_arts_for_b
                            .entry(actor.slot)
                            .or_default()
                            .insert(artifact_id.clone());
                    }
                }
            }
        }

        let (attr_a, attr_b) = compute_turn_attributions(&res.events);
        steps.push(TurnStepRecord {
            turn,
            omniscient: omni,
            obs_team_a: obs_a,
            obs_team_b: obs_b,
            action_team_a: JointTeamAction {
                side: BattleSide::TeamA,
                policy_source: PolicySource::UtilityAi {
                    profile: "guild_war".into(),
                },
                decisions: dec_a,
            },
            action_team_b: JointTeamAction {
                side: BattleSide::TeamB,
                policy_source: PolicySource::UtilityAi {
                    profile: "guild_war".into(),
                },
                decisions: dec_b,
            },
            attribution_team_a: attr_a,
            attribution_team_b: attr_b,
            value_team_a: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: None,
            },
            value_team_b: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: None,
            },
        });

        if res.finished {
            winner = res.winner;
            break;
        }
    }

    let replay = recorder.finalize();
    let verified = replay_and_verify(&replay, &data).unwrap();
    assert_eq!(verified.total_turns as usize, steps.len());

    let mut traj = BattleTrajectory {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint: fp,
        battle_id: 9001,
        seed,
        context: recorder.engine().context().clone(),
        tier_tag: "safe_lv6".into(),
        scenario_id: "schema_test".into(),
        policy_team_a: PolicySource::UtilityAi {
            profile: "guild_war".into(),
        },
        policy_team_b: PolicySource::UtilityAi {
            profile: "guild_war".into(),
        },
        replay_sha256_hex: replay.digest_hex(),
        total_turns: verified.total_turns,
        winner,
        steps,
    };
    traj.backfill_value_targets(0.96);

    // Exact turn-by-turn command alignment with authoritative BattleReplay
    assert_eq!(traj.steps.len(), replay.turn_commands.len());
    for (step, rc) in traj.steps.iter().zip(replay.turn_commands.iter()) {
        assert_eq!(step.turn, rc.turn);
        let step_cmd_count = step.action_team_a.decisions.len() + step.action_team_b.decisions.len();
        assert_eq!(step_cmd_count, rc.commands.len());
    }

    // JSONL roundtrip
    let line = traj.to_jsonl_line().unwrap();
    let decoded_json = BattleTrajectory::from_jsonl_line(&line).unwrap();
    assert_eq!(decoded_json, traj);

    // Compact framed Bincode shard roundtrip & filtered read
    let shard_path = std::env::temp_dir().join("xianarena_test_schema_shard.xatrj");
    let bytes = write_bincode_shard(&shard_path, &[traj.clone()]).unwrap();
    assert!(bytes > 32 && bytes < line.len() as u64, "bincode shard should be smaller than raw JSONL");

    let loaded = read_bincode_shard(&shard_path).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0], traj);

    let filtered_none = read_bincode_shard_filtered(&shard_path, |t| t.battle_id == 99999).unwrap();
    assert!(filtered_none.is_empty());
    let _ = std::fs::remove_file(&shard_path);
}

#[test]
fn partial_obs_has_strict_zero_leakage_when_enemy_hidden_bench_and_artifacts_change() {
    let data = GameData::load_embedded().unwrap();
    let seed = 2026_9100u64;

    let specs_a = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::SafeLv6);
    let specs_b1 = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::SafeLv6);
    let mut specs_b2 = specs_b1.clone();
    // Mutate TeamB's unrevealed artifacts, bench pets (slots 1..4), and initial rage!
    for s in &mut specs_b2 {
        s.initial_rage = 150;
        s.artifact_charges = 1;
        s.artifact_ids = vec!["art_guixu_gourd".into(), "art_taiqing_vase".into()];
        let starter = s.pet_roster.archetype_ids[0].clone();
        s.pet_roster = PetRosterSpec {
            archetype_ids: vec![
                starter,
                "pet_xuanjia_turtle".into(),
                "pet_xuanjia_turtle".into(),
                "pet_xuanjia_turtle".into(),
                "pet_xuanjia_turtle".into(),
            ],
            pet_grade: s.pet_roster.pet_grade,
            speed_tune_support: true,
        };
    }

    let build_engine = |b_specs: &[xianarena::loadout::HeroLoadoutSpec]| {
        let mut units = Vec::with_capacity(10);
        for (slot, spec) in specs_a.iter().enumerate() {
            units.push(
                build_hero_loadout(&data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64)
                    .unwrap()
                    .unit_init,
            );
        }
        for (slot, spec) in b_specs.iter().enumerate() {
            units.push(
                build_hero_loadout(
                    &data,
                    BattleSide::TeamB,
                    slot as u8,
                    spec,
                    seed + 50 + slot as u64,
                )
                .unwrap()
                .unit_init,
            );
        }
        let init = BattleInitState::new(
            1,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M08".into(),
            },
            seed,
            units,
        );
        BattleEngine::new(init, &data).unwrap()
    };

    let eng1 = build_engine(&specs_b1);
    let eng2 = build_engine(&specs_b2);

    // Omniscient state MUST differ (hidden rage, artifacts, bench pets)
    let omni1 = extract_omniscient_state(&eng1);
    let omni2 = extract_omniscient_state(&eng2);
    assert_ne!(omni1, omni2);

    // TeamA's Turn-1 PartialObsState MUST be 100% IDENTICAL (zero leakage!)
    let mut fog1 = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog2 = FogOfWarTracker::new(BattleSide::TeamA);
    let obs1 = extract_partial_obs(&eng1, BattleSide::TeamA, &mut fog1);
    let obs2 = extract_partial_obs(&eng2, BattleSide::TeamA, &mut fog2);
    assert_eq!(
        obs1, obs2,
        "TeamA PartialObsState leaked hidden enemy bench pets, artifacts, or rage!"
    );

    // Stealth legal mask check: TeamB's Lingxu starts with stealthed pet_yunling at slot 5!
    let stealthed_pet = UnitRef {
        side: BattleSide::TeamB,
        slot: 5,
    };
    assert!(eng1.unit(stealthed_pet).unwrap().is_stealthed());

    // TeamA Tianjian (slot 1, no perception) cannot basic-attack stealthed pet_yunling
    let tj_mask = compute_unit_legal_mask(
        &eng1,
        UnitRef {
            side: BattleSide::TeamA,
            slot: 1,
        },
        &data,
    );
    assert!(
        !tj_mask.is_command_legal(&TurnCommand::BasicAttack {
            target: stealthed_pet
        }),
        "non-perception hero must not legally target stealthed enemy pet"
    );

    // TeamA Xuanlei's starter pet (slot 7 = pet_jiuwei_fox with perception) CAN target stealthed pet!
    let fox_mask = compute_unit_legal_mask(
        &eng1,
        UnitRef {
            side: BattleSide::TeamA,
            slot: 7,
        },
        &data,
    );
    assert!(
        fox_mask.is_command_legal(&TurnCommand::BasicAttack {
            target: stealthed_pet
        }),
        "perception pet_jiuwei_fox must legally target stealthed enemy pet"
    );
}
