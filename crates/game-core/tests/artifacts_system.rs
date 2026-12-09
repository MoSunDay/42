use game_core::{
    compute_character_base_stats, ArtifactInstance, ArtifactLoadout, BattleEngine,
    BattleInitState, BattleUnitInit, StatusEffect,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, GameErrorCode, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn hero(data: &GameData, side: BattleSide, slot: u8, cid: ClassId, name: &str) -> BattleUnitInit {
    let stats = compute_character_base_stats(data, cid).unwrap();
    let cls = data.class(cid).unwrap();
    BattleUnitInit::hero(uref(side, slot), name, cid, cls.hero_asset_id.clone(), stats)
}

#[test]
fn loadout_enforces_10_slots_dedup_same_artifact_recharge_and_a_plus_tradable() {
    let data = GameData::load_embedded().unwrap();
    let mut loadout = ArtifactLoadout::new();

    // Equip 10 distinct artifacts into slots 0..10
    for (idx, spec) in data.artifacts.artifacts.iter().take(10).enumerate() {
        let inst =
            ArtifactInstance::new(&data, 100 + idx as u64, &spec.id, spec.max_grade, 5).unwrap();
        let slot = loadout.equip_next_free(&data, inst).unwrap();
        assert_eq!(slot, idx);
    }
    assert_eq!(loadout.equipped_count(), 10);

    // 11th slot strictly rejected (both equip_next_free and explicit slot=10)
    let eleventh =
        ArtifactInstance::new(&data, 200, &data.artifacts.artifacts[10].id, Grade::A, 5).unwrap();
    assert_eq!(
        loadout
            .equip_next_free(&data, eleventh.clone())
            .unwrap_err()
            .error_code(),
        GameErrorCode::ArtifactSlotLimitReached
    );
    assert_eq!(
        loadout
            .equip(&data, eleventh, 10)
            .unwrap_err()
            .error_code(),
        GameErrorCode::ArtifactSlotLimitReached
    );

    // Duplicate artifact template in another slot rejected
    let dup = ArtifactInstance::new(&data, 201, &data.artifacts.artifacts[0].id, Grade::A, 3).unwrap();
    assert_eq!(
        loadout.equip(&data, dup, 1).unwrap_err().error_code(),
        GameErrorCode::DuplicateArtifactEquipped
    );

    // Same-artifact recharge: mismatch rejected, same-template adds grade charges up to 30, then full rejected
    let mismatch =
        ArtifactInstance::new(&data, 202, &data.artifacts.artifacts[1].id, Grade::A, 1).unwrap();
    assert_eq!(
        loadout
            .recharge_slot(&data, 0, mismatch)
            .unwrap_err()
            .error_code(),
        GameErrorCode::ArtifactMismatchForRecharge
    );

    let same_s =
        ArtifactInstance::new(&data, 203, &data.artifacts.artifacts[0].id, Grade::S, 1).unwrap();
    // 5 + 8 (S grade) = 13
    assert_eq!(loadout.recharge_slot(&data, 0, same_s).unwrap(), 13);
    // Push to max 30
    for i in 0..3 {
        let f =
            ArtifactInstance::new(&data, 210 + i, &data.artifacts.artifacts[0].id, Grade::S, 1)
                .unwrap();
        let _ = loadout.recharge_slot(&data, 0, f).unwrap();
    }
    assert_eq!(loadout.get(0).unwrap().charges, 30);
    let overfull =
        ArtifactInstance::new(&data, 220, &data.artifacts.artifacts[0].id, Grade::A, 1).unwrap();
    assert_eq!(
        loadout
            .recharge_slot(&data, 0, overfull)
            .unwrap_err()
            .error_code(),
        GameErrorCode::ArtifactChargeFull
    );

    // A/S tradable redline: C/B rejected, A/S permitted
    let c_art = ArtifactInstance::new(&data, 300, "art_chengfeng_seal", Grade::C, 2).unwrap();
    let b_art = ArtifactInstance::new(&data, 301, "art_pojun_sword", Grade::B, 3).unwrap();
    let a_art = ArtifactInstance::new(&data, 302, "art_pojun_sword", Grade::A, 5).unwrap();
    let s_art = ArtifactInstance::new(&data, 303, "art_taiqing_vase", Grade::S, 8).unwrap();
    assert!(!c_art.is_tradable());
    assert!(!b_art.is_tradable());
    assert_eq!(
        c_art.assert_tradable().unwrap_err().error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert_eq!(
        b_art.assert_tradable().unwrap_err().error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert!(a_art.assert_tradable().is_ok());
    assert!(s_art.assert_tradable().is_ok());
}

#[test]
fn pvp_consumes_charge_and_blocks_at_zero_while_pve_consumes_zero() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);

    let make_loadout = |charges: u16| {
        let mut l = ArtifactLoadout::new();
        let inst = ArtifactInstance::new(&data, 1, "art_chengfeng_seal", Grade::A, charges).unwrap();
        l.equip(&data, inst, 0).unwrap();
        l
    };

    // 1. PVP (GuildWar): 1 charge -> cast succeeds (charges -> 0), 2nd cast blocked with 0 rage spent!
    let mut a_pvp = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "帮战甲").with_artifacts(make_loadout(1));
    a_pvp.initial_rage = 150;
    let b_pvp = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "帮战乙");
    let mut eng_pvp = BattleEngine::new(
        BattleInitState::new(
            1,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            42,
            vec![a_pvp, b_pvp],
        ),
        &data,
    )
    .unwrap();

    eng_pvp
        .submit_command(a0, TurnCommand::UseArtifact { artifact_slot: 0, target: a0 })
        .unwrap();
    eng_pvp.submit_command(b0, TurnCommand::Defend).unwrap();
    let t1 = eng_pvp.resolve_turn(&data).unwrap();
    assert!(t1.events.iter().any(|e| matches!(
        e,
        BattleEvent::ArtifactCast {
            pvp_charge_consumed: true,
            remaining_charges: 0,
            ..
        }
    )));
    assert_eq!(eng_pvp.unit(a0).unwrap().artifacts.get(0).unwrap().charges, 0);

    // 2nd cast at 0 charges MUST be blocked without spending rage
    let rage_before = eng_pvp.unit(a0).unwrap().rage;
    eng_pvp
        .submit_command(a0, TurnCommand::UseArtifact { artifact_slot: 0, target: a0 })
        .unwrap();
    eng_pvp.submit_command(b0, TurnCommand::Defend).unwrap();
    let t2 = eng_pvp.resolve_turn(&data).unwrap();
    assert!(t2.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason } if *actor == a0 && reason == "artifact_out_of_charges"
    )));
    // Rage only got natural +5 turn transition (no -40 rage spent!)
    assert_eq!(eng_pvp.unit(a0).unwrap().rage, rage_before + 5);

    // 2. PVE (PveActivity): consumes 0 charges and stays usable across consecutive turns!
    let mut a_pve = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "秘境甲").with_artifacts(make_loadout(1));
    a_pve.initial_rage = 150;
    let b_pve = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "秘境怪");
    let mut eng_pve = BattleEngine::new(
        BattleInitState::new(
            2,
            BattleContext::PveActivity {
                activity_id: "hexagram_trials".into(),
                stage: 1,
            },
            43,
            vec![a_pve, b_pve],
        ),
        &data,
    )
    .unwrap();

    for _ in 0..2 {
        eng_pve
            .submit_command(a0, TurnCommand::UseArtifact { artifact_slot: 0, target: a0 })
            .unwrap();
        eng_pve.submit_command(b0, TurnCommand::Defend).unwrap();
        let res = eng_pve.resolve_turn(&data).unwrap();
        assert!(res.events.iter().any(|e| matches!(
            e,
            BattleEvent::ArtifactCast {
                pvp_charge_consumed: false,
                remaining_charges: 1,
                ..
            }
        )));
    }
    assert_eq!(eng_pve.unit(a0).unwrap().artifacts.get(0).unwrap().charges, 1);
}

#[test]
fn suohun_bell_ultra_fast_rage_drain_cancels_enemy_major_artifact_without_wasting_charge() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);

    let mut l_a = ArtifactLoadout::new();
    l_a.equip(&data, ArtifactInstance::new(&data, 1, "art_suohun_bell", Grade::A, 5).unwrap(), 0)
        .unwrap();
    let mut l_b = ArtifactLoadout::new();
    l_b.equip(&data, ArtifactInstance::new(&data, 2, "art_taiqing_vase", Grade::S, 5).unwrap(), 0)
        .unwrap();

    let mut a = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "控怒甲").with_artifacts(l_a);
    a.stats.spd = 500;
    a.initial_rage = 80;
    let mut b = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "太清乙").with_artifacts(l_b);
    b.stats.spd = 500; // Same base speed, but 锁魂镇岳铃 has 1.45x speed_factor vs 1.05x!
    b.initial_rage = 150;

    let mut eng = BattleEngine::new(
        BattleInitState::new(3, BattleContext::PvpWild { map_id: "M10".into() }, 99, vec![a, b]),
        &data,
    )
    .unwrap();

    eng.submit_command(a0, TurnCommand::UseArtifact { artifact_slot: 0, target: b0 }).unwrap();
    eng.submit_command(b0, TurnCommand::UseArtifact { artifact_slot: 0, target: b0 }).unwrap();
    let res = eng.resolve_turn(&data).unwrap();

    assert_eq!(res.action_order[0], a0);
    assert!(res.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason } if *actor == b0 && reason == "insufficient_rage"
    )));
    // B's 5 PVP charges were NOT wasted because cast was denied before execution!
    assert_eq!(eng.unit(b0).unwrap().artifacts.get(0).unwrap().charges, 5);
    // A consumed 1 PVP charge (5 -> 4)
    assert_eq!(eng.unit(a0).unwrap().artifacts.get(0).unwrap().charges, 4);
}

#[test]
fn all_24_original_tactic_artifacts_resolve_cleanly_with_concrete_effects() {
    let data = GameData::load_embedded().unwrap();
    assert_eq!(data.artifacts.artifacts.len(), 24);

    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    for (idx, spec) in data.artifacts.artifacts.iter().enumerate() {
        let mut loadout = ArtifactLoadout::new();
        let inst = ArtifactInstance::new(&data, 1000 + idx as u64, &spec.id, spec.max_grade, 10)
            .unwrap();
        loadout.equip(&data, inst, 0).unwrap();

        let mut caster =
            hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "法器手").with_artifacts(loadout);
        caster.stats.hp = 10_000;
        caster.initial_hp = Some(4_000);
        caster.initial_rage = 150;
        caster.stats.spd = 800;

        let mut ally = hero(&data, BattleSide::TeamA, 1, ClassId::Jishi, "友军");
        ally.stats.hp = 10_000;
        if matches!(
            spec.effect_key.as_str(),
            "mass_revive_sacrifice" | "single_revive_pct"
        ) {
            ally.initial_hp = Some(0); // dead ally to revive!
        } else {
            ally.initial_hp = Some(4_000);
            ally.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));
            ally.initial_statuses.push(StatusEffect::new("burn", 2, 100));
        }

        let mut enemy = hero(&data, BattleSide::TeamB, 0, ClassId::Xuanlei, "敌军");
        enemy.stats.hp = 15_000;
        enemy.initial_rage = 120;
        enemy.stats.spd = 400;

        let mut eng = BattleEngine::new(
            BattleInitState::new(
                500 + idx as u64,
                BattleContext::PvpWild { map_id: "M06".into() },
                700 + idx as u64,
                vec![caster, ally, enemy],
            ),
            &data,
        )
        .unwrap();

        let target = match spec.effect_key.as_str() {
            "double_phys_strike"
            | "armor_pierce_phys"
            | "double_magic_strike"
            | "drain_rage"
            | "enemy_all_patk_down"
            | "enemy_spd_down"
            | "enemy_dmg_down"
            | "enemy_pdef_down" => b0,
            "lifesteal_chase_buff" => a0,
            _ => a1,
        };

        eng.submit_command(a0, TurnCommand::UseArtifact { artifact_slot: 0, target }).unwrap();
        if eng.unit(a1).unwrap().alive {
            eng.submit_command(a1, TurnCommand::Defend).unwrap();
        }
        eng.submit_command(b0, TurnCommand::Defend).unwrap();

        let res = eng.resolve_turn(&data).unwrap();
        assert!(
            res.events.iter().any(|e| matches!(
                e,
                BattleEvent::ArtifactCast { artifact_id, pvp_charge_consumed: true, remaining_charges: 9, .. }
                if artifact_id == &spec.id
            )),
            "artifact {} failed to emit ArtifactCast",
            spec.id
        );

        // Verify exact effect for each of the 24 artifacts
        match spec.effect_key.as_str() {
            "cleanse_all_and_heal_pct" => {
                assert!(eng.unit(a1).unwrap().statuses.is_empty());
                assert!(eng.unit(a1).unwrap().hp > 4_000);
            }
            "cleanse_all" => {
                assert!(eng.unit(a1).unwrap().statuses.is_empty());
            }
            "magic_dmg_reduce" => {
                assert!(eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == "magic_dmg_reduce"));
            }
            "phys_dmg_reduce_and_shield" => {
                assert!(eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == "phys_dmg_reduce_and_shield"));
                // 12% of 10_000 = 1200 shield granted, minus 100 end-of-turn burn DoT absorbed -> 1100
                assert_eq!(eng.unit(a1).unwrap().shield, 1100);
            }
            "mass_revive_sacrifice" => {
                assert!(eng.unit(a1).unwrap().alive);
                assert_eq!(eng.unit(a1).unwrap().hp, 8_000);
                assert_eq!(eng.unit(a0).unwrap().hp, 1_000); // sacrificed to 10% HP
                assert_eq!(eng.unit(a0).unwrap().mp, 0);
            }
            "group_heal_pct" => {
                assert_eq!(eng.unit(a0).unwrap().hp, 6_500);
                // a1 started with 100 burn DoT -> 4000 + 2500 - 100 = 6400
                assert_eq!(eng.unit(a1).unwrap().hp, 6_400);
            }
            "single_heal_pct" => {
                // a1 started with 100 burn DoT -> 4000 + 5000 - 100 = 8900
                assert_eq!(eng.unit(a1).unwrap().hp, 8_900);
            }
            "single_revive_pct" => {
                assert!(eng.unit(a1).unwrap().alive);
                assert_eq!(eng.unit(a1).unwrap().hp, 5_000);
            }
            "double_phys_strike" | "double_magic_strike" => {
                let hits = res.events.iter().filter(|e| matches!(e, BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == a0 && *target == b0 && *amount > 0)).count();
                assert_eq!(hits, 2, "{} must deal 2 strikes", spec.id);
            }
            "armor_pierce_phys" => {
                assert!(eng.unit(b0).unwrap().hp < 15_000);
            }
            "lifesteal_chase_buff" => {
                assert!(eng.unit(a0).unwrap().statuses.iter().any(|s| s.key == "lifesteal_chase_buff"));
                // Next turn basic attack MUST trigger lifesteal healing on caster!
                let hp_pre = eng.unit(a0).unwrap().hp;
                eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
                eng.submit_command(a1, TurnCommand::Defend).unwrap();
                eng.submit_command(b0, TurnCommand::Defend).unwrap();
                let t2 = eng.resolve_turn(&data).unwrap();
                assert!(t2.events.iter().any(|e| matches!(e, BattleEvent::Healed { actor, target, amount } if *actor == a0 && *target == a0 && *amount > 0)));
                assert!(eng.unit(a0).unwrap().hp > hp_pre);
            }
            "drain_rage" => {
                assert!(res.events.iter().any(|e| matches!(e, BattleEvent::RageChanged { target, delta: -70 } if *target == b0)));
            }
            "single_cleanse_seal_immune" => {
                assert!(eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == "seal_immune"));
                assert!(!eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == "seal_both"));
            }
            "single_cleanse_and_heal_pct" => {
                assert!(eng.unit(a1).unwrap().statuses.is_empty());
                assert_eq!(eng.unit(a1).unwrap().hp, 6_000);
            }
            "enemy_all_patk_down" | "enemy_spd_down" | "enemy_dmg_down" | "enemy_pdef_down" => {
                assert!(eng.unit(b0).unwrap().statuses.iter().any(|s| s.key == spec.effect_key));
            }
            "ally_spd_up" | "ally_patk_up" | "ally_pdef_up" => {
                assert!(eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == spec.effect_key));
            }
            "ally_all_spd_up" | "ally_all_pdef_up" => {
                assert!(eng.unit(a0).unwrap().statuses.iter().any(|s| s.key == spec.effect_key));
                assert!(eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == spec.effect_key));
            }
            other => panic!("untested artifact effect_key: {other}"),
        }
    }
}
