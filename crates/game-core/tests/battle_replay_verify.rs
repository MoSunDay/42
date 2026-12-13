use game_core::{
    compute_character_base_stats, generate_pet, replay_and_verify, sha256, ArtifactInstance,
    ArtifactLoadout, BattleInitState, BattleRecorder, BattleReplay, BattleUnitInit,
    DeterministicRng, InMemoryReplayStore, ReplayStore, SkillBuild,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, TalentAllocation, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn build_guild_war_5v5_with_pets(
    data: &GameData,
    battle_id: u64,
    war_epoch: u32,
    seed: u64,
) -> BattleInitState {
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];
    let mut pet_rng = DeterministicRng::new(seed ^ 0x55AA_55AA);
    let mut units = Vec::new();

    for (slot, &cid) in classes.iter().enumerate() {
        let stats = compute_character_base_stats(data, cid).unwrap();
        let cls = data.class(cid).unwrap();
        let build = match cid {
            ClassId::Tianjian => SkillBuild::validate_and_create(
                data,
                cid,
                &[TalentAllocation { talent_id: "tj_single_focus".into(), rank: 3 }],
            )
            .unwrap(),
            ClassId::Jishi => SkillBuild::validate_and_create(
                data,
                cid,
                &[TalentAllocation { talent_id: "js_group_heal".into(), rank: 3 }],
            )
            .unwrap(),
            _ => SkillBuild::base_only(cid),
        };

        let mut art_a = ArtifactLoadout::new();
        art_a
            .equip(
                data,
                ArtifactInstance::new(data, 100 + slot as u64, "art_chengfeng_seal", Grade::Yi, 5)
                    .unwrap(),
                0,
            )
            .unwrap();
        let pet_a = generate_pet(data, 200 + slot as u64, "pet_yunling", Grade::Yi, &mut pet_rng).unwrap();
        let mut ua = BattleUnitInit::hero(
            uref(BattleSide::TeamA, slot as u8),
            format!("甲队{}", cls.name),
            cid,
            cls.hero_asset_id.clone(),
            stats,
        )
        .with_build(build.clone())
        .with_artifacts(art_a)
        .with_pet_roster(vec![pet_a]);
        ua.initial_rage = 60;
        units.push(ua);

        let pet_b =
            generate_pet(data, 300 + slot as u64, "pet_cangyuan_chi", Grade::Yi, &mut pet_rng)
                .unwrap();
        let mut ub = BattleUnitInit::hero(
            uref(BattleSide::TeamB, slot as u8),
            format!("乙队{}", cls.name),
            cid,
            cls.hero_asset_id.clone(),
            stats,
        )
        .with_build(build)
        .with_pet_roster(vec![pet_b]);
        ub.initial_rage = 60;
        units.push(ub);
    }

    BattleInitState::new(
        battle_id,
        BattleContext::GuildWar {
            war_epoch,
            map_id: "M06".into(),
        },
        seed,
        units,
    )
}

fn record_random_match(
    data: &GameData,
    battle_id: u64,
    war_epoch: u32,
    seed: u64,
    max_turns_to_play: u16,
) -> BattleReplay {
    let init = build_guild_war_5v5_with_pets(data, battle_id, war_epoch, seed);
    let mut rec = BattleRecorder::new(init, data).unwrap();
    let mut cmd_rng = DeterministicRng::new(seed.wrapping_mul(31) ^ 0xCAFE);

    for _ in 0..max_turns_to_play {
        if rec.engine().is_finished() {
            break;
        }
        let alive_a = rec.engine().alive_units_on_side(BattleSide::TeamA);
        let alive_b = rec.engine().alive_units_on_side(BattleSide::TeamB);
        if alive_a.is_empty() || alive_b.is_empty() {
            break;
        }

        for &actor in &alive_a {
            let target = alive_b[cmd_rng.gen_index(alive_b.len())];
            let ally = alive_a[cmd_rng.gen_index(alive_a.len())];
            let cmd = match rec.engine().unit(actor).and_then(|u| u.class_id) {
                Some(ClassId::Lingxu) => TurnCommand::UseSkill {
                    skill_id: "lingxu_fengshen_seal".into(),
                    target,
                },
                Some(ClassId::Tianjian) => {
                    if cmd_rng.gen_index(3) == 0 {
                        TurnCommand::UseArtifact {
                            artifact_slot: 0,
                            target: ally,
                        }
                    } else {
                        TurnCommand::UseSkill {
                            skill_id: "tianjian_pierce_star".into(),
                            target,
                        }
                    }
                }
                Some(ClassId::Xuanlei) => TurnCommand::UseSkill {
                    skill_id: "xuanlei_sky_thunder".into(),
                    target,
                },
                Some(ClassId::Jishi) => TurnCommand::UseSkill {
                    skill_id: "jishi_spring_rain".into(),
                    target: ally,
                },
                None => {
                    if cmd_rng.gen_index(4) == 0 {
                        TurnCommand::UseMedicine {
                            medicine_id: "med_heal_c".into(),
                            target: ally,
                        }
                    } else {
                        TurnCommand::BasicAttack { target }
                    }
                }
            };
            let _ = rec.submit_command(actor, cmd);
        }

        for &actor in &alive_b {
            let target = alive_a[cmd_rng.gen_index(alive_a.len())];
            let cmd = match rec.engine().unit(actor).and_then(|u| u.class_id) {
                Some(ClassId::Tianjian) => TurnCommand::UseSkill {
                    skill_id: "tianjian_frost_blades".into(),
                    target,
                },
                Some(ClassId::Xuanlei) => TurnCommand::UseSkill {
                    skill_id: "xuanlei_chiyang_lotus".into(),
                    target,
                },
                _ => TurnCommand::BasicAttack { target },
            };
            let _ = rec.submit_command(actor, cmd);
        }

        rec.resolve_turn(data).unwrap();
    }

    rec.finalize()
}

#[test]
fn sha256_matches_nist_fips_180_4_vectors() {
    let empty = sha256(b"");
    assert_eq!(
        game_core::battle::replay::bytes_to_hex(&empty),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let abc = sha256(b"abc");
    assert_eq!(
        game_core::battle::replay::bytes_to_hex(&abc),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn ten_random_10v10_guild_war_replays_roundtrip_and_verify_100_percent() {
    let data = GameData::load_embedded().unwrap();

    for i in 1..=10u64 {
        let replay = record_random_match(&data, 5000 + i, 1, 2026_1600 + i * 97, 8);
        let bytes = replay.to_bytes().unwrap();
        assert!(!bytes.is_empty());

        let decoded = BattleReplay::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, replay);

        let summary = replay_and_verify(&decoded, &data).unwrap();
        assert_eq!(summary.final_digest, replay.final_digest);
        assert_eq!(summary.battle_id, 5000 + i);
        assert_eq!(summary.turn_results.len(), replay.turn_commands.len());
        assert!(summary.total_damage_dealt > 0);
    }
}

#[test]
fn tampering_any_command_seed_stat_version_or_digest_fails_verification() {
    let data = GameData::load_embedded().unwrap();
    let replay = record_random_match(&data, 7001, 1, 0xABCD_1234, 6);
    assert!(replay_and_verify(&replay, &data).is_ok());

    // 1. Tamper ONE single command in Turn 1 -> digest mismatch!
    let mut bad_cmd = replay.clone();
    bad_cmd.turn_commands[0].commands[0].1 = TurnCommand::Defend;
    assert!(replay_and_verify(&bad_cmd, &data).is_err());

    // 2. Tamper seed header -> mismatch rejected!
    let mut bad_seed = replay.clone();
    bad_seed.seed ^= 1;
    assert!(replay_and_verify(&bad_seed, &data).is_err());

    // 3. Tamper BOTH seed header and init_state.seed -> digest mismatch!
    let mut bad_both_seeds = replay.clone();
    bad_both_seeds.seed ^= 1;
    bad_both_seeds.init_state.seed ^= 1;
    assert!(replay_and_verify(&bad_both_seeds, &data).is_err());

    // 4. Cheat by adding +1 PATK to a hero in init_state -> digest mismatch!
    let mut bad_stat = replay.clone();
    bad_stat.init_state.units[1].stats.patk += 1;
    assert!(replay_and_verify(&bad_stat, &data).is_err());

    // 5. Flip 1 bit in final_digest -> digest mismatch!
    let mut bad_digest = replay.clone();
    bad_digest.final_digest[0] ^= 0x01;
    assert!(replay_and_verify(&bad_digest, &data).is_err());

    // 6. Tamper protocol version -> rejected!
    let mut bad_ver = replay.clone();
    bad_ver.proto_version += 1;
    assert!(replay_and_verify(&bad_ver, &data).is_err());
}

#[test]
fn guild_war_highlight_store_archives_and_ranks_top_replays_by_excitement() {
    let data = GameData::load_embedded().unwrap();
    let mut store = InMemoryReplayStore::new();

    // Archive 3 epoch-1 Guild War matches (different lengths -> different excitement scores) + 1 epoch-2 match
    for (bid, epoch, seed, turns) in [
        (8001u64, 1u32, 111u64, 3u16),
        (8002, 1, 222, 10),
        (8003, 1, 333, 6),
        (8004, 2, 444, 8),
    ] {
        let rep = record_random_match(&data, bid, epoch, seed, turns);
        let summary = replay_and_verify(&rep, &data).unwrap();
        store.save_verified_replay(rep, &summary).unwrap();
    }

    assert_eq!(store.len(), 4);
    let top2_epoch1 = store.query_guild_war_highlights(1, 2);
    assert_eq!(top2_epoch1.len(), 2);
    assert!(top2_epoch1[0].excitement_score >= top2_epoch1[1].excitement_score);
    assert!(top2_epoch1.iter().all(|m| m.war_epoch == Some(1)));

    // Fetch archived replay bytes and re-verify offline!
    let archived = store.get_replay(top2_epoch1[0].battle_id).unwrap();
    let offline_summary = replay_and_verify(archived, &data).unwrap();
    assert_eq!(offline_summary.battle_id, top2_epoch1[0].battle_id);
}
