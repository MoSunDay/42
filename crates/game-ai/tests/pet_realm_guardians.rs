//! Unit verification for the 4 themed 「秘境护灵使团」 guardian NPC formations across
//! 1 / 3 / 5 player party scales and Bing / Yi / Jia hourly wild summon tiers.

use game_ai::{
    build_pet_realm_hourly_team_b, CombatProfile, PetRealmGuardianFormation, TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, roll_guaranteed_bing_plus_pet, BattleEngine, BattleInitState,
    BattleUnitInit, DeterministicRng, PetInstance,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, UnitRef};

fn roll_pet_with_grade(data: &GameData, target: Grade) -> PetInstance {
    let mut rng = DeterministicRng::new(0x55AA_1234_9876_FEDC);
    for idx in 0..5_000u64 {
        let p = roll_guaranteed_bing_plus_pet(data, 700_000 + idx, &mut rng).unwrap();
        if p.grade == target {
            return p;
        }
    }
    panic!("failed to roll Bing+ pet of target grade {target:?}");
}

#[test]
fn all_four_formations_scale_cleanly_across_party_sizes_and_bing_yi_jia_tiers() {
    let data = GameData::load_embedded().expect("embedded GameData");

    // Verify pet_realm.toml formation IDs map 1-to-1 with PetRealmGuardianFormation
    assert_eq!(data.pet_realm.hourly_spawn.guardian_formations.len(), 4);
    for id in &data.pet_realm.hourly_spawn.guardian_formations {
        let parsed = PetRealmGuardianFormation::from_id(id)
            .unwrap_or_else(|| panic!("unrecognized formation id '{id}'"));
        assert_eq!(parsed.id(), id);
        assert!(!parsed.display_name().is_empty());
    }

    let bing_pet = roll_pet_with_grade(&data, Grade::Bing);
    let yi_pet = roll_pet_with_grade(&data, Grade::Yi);
    let jia_pet = roll_pet_with_grade(&data, Grade::Jia);

    for formation in PetRealmGuardianFormation::ALL {
        for &(party_size, exp_guards, exp_escorts) in &[(1usize, 3usize, 0usize), (3, 4, 0), (5, 4, 1)] {
            let mut tier_avg_hp = Vec::new();
            for (grade, pet) in [
                (Grade::Bing, &bing_pet),
                (Grade::Yi, &yi_pet),
                (Grade::Jia, &jia_pet),
            ] {
                let spec = build_pet_realm_hourly_team_b(
                    &data,
                    formation,
                    party_size,
                    pet.clone(),
                    0x9E37_79B9 ^ (party_size as u64),
                )
                .expect("hourly guardian squad must construct cleanly");

                assert_eq!(spec.formation, formation);
                assert_eq!(spec.guardian_count, exp_guards);
                assert_eq!(spec.escort_pet_count, exp_escorts);
                assert_eq!(spec.units.len(), exp_guards + exp_escorts + 1);
                assert_eq!(spec.wild_pet_slot, UnitRef { side: BattleSide::TeamB, slot: 5 });

                // Exactly 1 capturable Bing+ wild summon at slot 5
                let capturables: Vec<_> = spec
                    .units
                    .iter()
                    .filter(|u| u.wild_capture_meta.as_ref().is_some_and(|m| m.capturable))
                    .collect();
                assert_eq!(capturables.len(), 1);
                let wmeta = capturables[0].wild_capture_meta.as_ref().unwrap();
                assert_eq!(capturables[0].unit_ref, spec.wild_pet_slot);
                assert!(wmeta.is_hourly_boss && wmeta.escrow_locked);
                assert_eq!(wmeta.revealed_grade, Some(grade));
                assert!(wmeta.revealed_rating_score.unwrap() >= 120);

                // Every guardian NPC has complete non-empty talents, 3-5 artifacts, and 6-slot appearances
                let guardians: Vec<_> = spec.units.iter().filter(|u| !u.is_pet).collect();
                assert_eq!(guardians.len(), exp_guards);
                let mut hp_sum = 0u64;
                for g in &guardians {
                    assert!(g.wild_capture_meta.is_none());
                    assert!(
                        g.skill_build.as_ref().is_some_and(|b| !b.allocations.is_empty()),
                        "{formation:?} guardian {} missing SkillBuild",
                        g.name
                    );
                    let art_cnt = g.artifacts.equipped_count();
                    assert!(
                        (3..=5).contains(&art_cnt),
                        "{formation:?} guardian {} expected 3..=5 artifacts, got {art_cnt}",
                        g.name
                    );
                    assert_eq!(
                        g.equipped_appearances.len(),
                        6,
                        "{formation:?} guardian {} must wear full 6-slot paper-doll equipment",
                        g.name
                    );
                    hp_sum += u64::from(g.stats.hp);
                }
                tier_avg_hp.push(hp_sum / guardians.len() as u64);

                // Escort spirit beast (party_size == 5) is explicitly non-capturable
                if exp_escorts == 1 {
                    let escort = spec
                        .units
                        .iter()
                        .find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamB, slot: 6 })
                        .expect("5-player party must spawn escort beast at slot 6");
                    assert!(escort.is_pet && escort.wild_capture_meta.is_none());
                }
            }
            // Challenging scaling: Bing < Yi < Jia average guardian vitality
            assert!(
                tier_avg_hp[0] < tier_avg_hp[1] && tier_avg_hp[1] < tier_avg_hp[2],
                "{formation:?} party={party_size} HP tiers not strictly ascending: {tier_avg_hp:?}"
            );
        }
    }
}

#[test]
fn all_four_guardian_formations_initialize_and_resolve_in_battle_engine() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let yi_pet = roll_pet_with_grade(&data, Grade::Yi);

    for (idx, formation) in PetRealmGuardianFormation::ALL.into_iter().enumerate() {
        let mut units = Vec::new();
        for (slot, cid) in [ClassId::Tianjian, ClassId::Lingxu, ClassId::Jishi].into_iter().enumerate() {
            let stats = compute_character_base_stats(&data, cid).unwrap();
            let cls = data.class(cid).unwrap();
            units.push(BattleUnitInit::hero(
                UnitRef { side: BattleSide::TeamA, slot: slot as u8 },
                format!("测者{slot}"),
                cid,
                cls.hero_asset_id.clone(),
                stats,
            ));
        }
        let spec = build_pet_realm_hourly_team_b(
            &data,
            formation,
            3,
            yi_pet.clone(),
            0xCAFE_0000 + idx as u64,
        )
        .unwrap();
        units.extend(spec.units);

        let init = BattleInitState::new(
            9000 + idx as u64,
            BattleContext::PetRealm {
                map_id: "L01".into(),
                is_hourly_boss: true,
                spawn_id: Some(100 + idx as u64),
            },
            0xBEEF_0000 + idx as u64,
            units,
        );
        let mut engine = BattleEngine::new(init, &data).expect("engine must initialize cleanly");
        assert_eq!(engine.alive_units_on_side(BattleSide::TeamB).len(), 5);

        // Execute 2 deterministic turns using TeamDecisionPlanner for both sides
        for _ in 0..2 {
            if engine.is_finished() {
                break;
            }
            for side in [BattleSide::TeamA, BattleSide::TeamB] {
                let plan = TeamDecisionPlanner::decide_team_turn(
                    &engine,
                    &data,
                    side,
                    CombatProfile::Balanced,
                );
                for (uref, dec) in plan.decisions {
                    let _ = engine.submit_command(uref, dec.command);
                }
            }
            let res = engine.resolve_turn(&data).expect("turn must resolve cleanly");
            assert!(!res.events.is_empty());
        }
    }
}
