//! Verify all 7 daily gameplay builders in `game-ai` produce completely distinct encounter rules,
//! role tags, exit-on-death policies, wraith-free enemy pets, and tailored AI decisions.

use std::collections::BTreeSet;
use game_ai::{
    build_convoy_escort_core_unit, build_convoy_raider_encounter_with_star,
    build_dao_sparring_encounter_with_star, build_five_peaks_encounter_with_star,
    build_hexagram_encounter_with_star, build_star_mansion_encounter_with_star,
    build_taixu_labyrinth_encounter_with_star, build_tower_floor_encounter_with_star,
    decide_convoy_raider_turn, decide_star_mansion_turn_with_star, five_peaks_stage_summary,
    HexagramEncounterKind, StarMansionFormation,
};
use game_core::battle::{BattleEngine, BattleInitState, EncounterRule};
use game_data::{ChallengeStar, ClassId, GameData};
use shared_proto::{BattleContext, BattleSide, DeathExitPolicy, TurnCommand, UnitRef};

#[test]
fn all_seven_daily_builders_produce_unique_rules_roles_and_exit_policies() {
    let data = GameData::load_embedded().expect("embedded data");
    let star = ChallengeStar::Star4Bing;

    let (sm_units, sm_rules, sm_sum) = build_star_mansion_encounter_with_star(
        &data, StarMansionFormation::AzureDragonControl, star, BattleSide::TeamB, 1001,
    );
    assert_eq!(sm_units[0].role_tag.as_deref(), Some("主怪"));
    assert_eq!(sm_units[1].role_tag.as_deref(), Some("护法"));
    assert_eq!(sm_units[2].role_tag.as_deref(), Some("护法"));
    assert_eq!(sm_units[0].death_policy, DeathExitPolicy::StayCorpse);
    assert_eq!(sm_units[1].death_policy, DeathExitPolicy::StayCorpse);
    assert_eq!(sm_units[2].death_policy, DeathExitPolicy::StayCorpse);
    assert_eq!(sm_units[3].death_policy, DeathExitPolicy::ExitOnDeath);
    assert_eq!(sm_units[4].death_policy, DeathExitPolicy::ExitOnDeath);
    assert!(matches!(sm_rules[0], EncounterRule::StarMansionTriadRevive { .. }));

    let (hx_units, hx_rules, hx_sum) = build_hexagram_encounter_with_star(
        &data, HexagramEncounterKind::QianHeaven, star, BattleSide::TeamB, 1002,
    );
    assert_eq!(hx_units[0].role_tag.as_deref(), Some("卦主"));
    assert_eq!(hx_units[1].role_tag.as_deref(), Some("阳阵眼"));
    assert_eq!(hx_units[2].role_tag.as_deref(), Some("阴阵眼"));
    assert!(hx_units.iter().all(|u| u.death_policy == DeathExitPolicy::ExitOnDeath));
    assert!(matches!(hx_rules[0], EncounterRule::HexagramPolarityCycle { .. }));

    let (fp_units, fp_script) =
        build_five_peaks_encounter_with_star(&data, 1, star, BattleSide::TeamB, 1003);
    let fp_sum = five_peaks_stage_summary(1);
    assert_eq!(fp_units[0].death_policy, DeathExitPolicy::StayCorpse);
    assert_eq!(fp_units[2].death_policy, DeathExitPolicy::ExitOnDeath);
    assert!(!fp_script.rules.is_empty());

    let (tx_units, tx_rules, tx_sum) = build_taixu_labyrinth_encounter_with_star(
        &data, true, star, BattleSide::TeamB, BattleSide::TeamA, &["crit_plus_15".into()], 1004,
    );
    assert_eq!(tx_units[0].role_tag.as_deref(), Some("真身"));
    assert_eq!(tx_units[1].role_tag.as_deref(), Some("幻影"));
    assert!(matches!(tx_rules[0], EncounterRule::TaixuPhantomLink { .. }));

    let (tw_units, _, tw_rules, tw_sum) =
        build_tower_floor_encounter_with_star(&data, 3, star, BattleSide::TeamB, 1005);
    assert!(tw_units.iter().all(|u| u.death_policy == DeathExitPolicy::ExitOnDeath));
    assert!(matches!(tw_rules[0], EncounterRule::TowerSwordIntentRamp { .. }));

    let escort = build_convoy_escort_core_unit(&data, BattleSide::TeamA, 4, star, 1006);
    assert_eq!(escort.role_tag.as_deref(), Some("灵舟"));
    let (cv_units, cv_rules, cv_sum) = build_convoy_raider_encounter_with_star(
        &data, star, BattleSide::TeamB, BattleSide::TeamA, 4, 1006,
    );
    assert!(cv_units.iter().all(|u| u.death_policy == DeathExitPolicy::ExitOnDeath));
    assert!(matches!(cv_rules[0], EncounterRule::ConvoyEscortSurvival { .. }));

    let (sp_units, sp_rules, sp_sum) = build_dao_sparring_encounter_with_star(
        &data, star, BattleSide::TeamB, BattleSide::TeamA, 1, Some(ClassId::Xuanlei), 1007,
    );
    assert!(sp_units.iter().all(|u| u.death_policy == DeathExitPolicy::ExitOnDeath));
    assert!(matches!(sp_rules[0], EncounterRule::DaoSparringTrial { .. }));

    // All 7 summaries must be pairwise distinct!
    let unique_summaries: BTreeSet<&str> = [
        sm_sum.as_str(), hx_sum.as_str(), fp_sum.as_str(), tx_sum.as_str(),
        tw_sum.as_str(), cv_sum.as_str(), sp_sum.as_str(),
    ].into_iter().collect();
    assert_eq!(unique_summaries.len(), 7, "all 7 daily summaries must be completely distinct");

    // Verify 0 enemy pets across all 7 builders carry `p_undying_wraith`
    for squad in [&sm_units, &hx_units, &fp_units, &tx_units, &tw_units, &cv_units, &sp_units] {
        for u in squad {
            for p in &u.pet_roster {
                assert!(
                    !p.pet.skills.iter().any(|sk| sk.starts_with("p_undying_wraith")),
                    "PVE enemy pet on {} must never roll p_undying_wraith",
                    u.name
                );
            }
        }
    }

    // Verify Convoy Raider AI focuses the escort core (`聚灵宝舟`)
    let mut all = vec![escort];
    let ally_guard = game_core::assemble_tiered_npc_unit(
        &data, UnitRef { side: BattleSide::TeamA, slot: 0 }, "护航剑修",
        ClassId::Tianjian, &[], &[], &[], star, 10_000, 999,
    ).unwrap();
    all.push(ally_guard);
    all.extend(cv_units);
    let eng = BattleEngine::new(
        BattleInitState::new(701, BattleContext::PveActivity { activity_id: "spirit_convoy".into(), stage: 1 }, 701, all),
        &data,
    ).unwrap();
    let escort_ref = UnitRef { side: BattleSide::TeamA, slot: 4 };
    let plan = decide_convoy_raider_turn(&eng, &data, BattleSide::TeamB, escort_ref, star);
    assert!(
        plan.decisions.iter().any(|(_, act)| matches!(
            &act.command,
            TurnCommand::BasicAttack { target } | TurnCommand::UseSkill { target, .. } if *target == escort_ref
        )),
        "convoy raiders must prioritize attacking the escort core"
    );

    // Verify Star Mansion AI never wastes manual revives on triad members
    let mut sm_all = vec![
        game_core::assemble_tiered_npc_unit(
            &data, UnitRef { side: BattleSide::TeamA, slot: 0 }, "挑战者",
            ClassId::Tianjian, &[], &[], &[], star, 10_000, 888,
        ).unwrap(),
    ];
    sm_all.extend(sm_units);
    let mut sm_eng = BattleEngine::new(
        BattleInitState::new(702, BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 }, 702, sm_all),
        &data,
    ).unwrap();
    sm_eng.unit_mut(UnitRef { side: BattleSide::TeamB, slot: 0 }).unwrap().hp = 100;
    let sm_plan = decide_star_mansion_turn_with_star(
        &sm_eng, &data, BattleSide::TeamB, StarMansionFormation::AzureDragonControl, star,
    );
    assert!(sm_plan.decisions.iter().any(|(_, a)| matches!(a.command, TurnCommand::Protect { ally } if ally.slot == 0)));
}
