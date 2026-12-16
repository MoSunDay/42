//! Verification for TODO #16 (`game-ai`): Pet System v2 counter-loop targeting & active special AI.

use game_ai::{pet_counter_targeting_bonus, BattleFeatures, CombatProfile, TeamDecisionPlanner};
use game_core::{build_rated_pet, BattleEngine, BattleInitState, BattleUnitInit, StatusEffect};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleSide, CombatStats, TurnCommand, UnitRef};

fn make_hero(side: BattleSide, slot: u8, name: &str) -> BattleUnitInit {
    BattleUnitInit::hero(
        UnitRef { side, slot },
        name,
        ClassId::Tianjian,
        "hero_jianxiake",
        CombatStats {
            hp: 3000,
            mp: 1200,
            patk: 720,
            pdef: 460,
            matk: 400,
            mdef: 420,
            spd: 310,
            ..CombatStats::default()
        },
    )
}

#[test]
fn ai_pet_counter_targeting_recognizes_all_four_tactical_counter_loops() {
    let data = GameData::load_embedded().expect("GameData");
    let pet_counter = build_rated_pet(
        &data,
        1,
        "pet_cangyuan_chi",
        116,
        vec![
            "p_perception_high".into(),
            "p_judgment_high".into(),
            "p_exorcism_high".into(),
            "p_ambush_high".into(),
        ],
        1,
    )
    .unwrap();
    let pet_target = build_rated_pet(
        &data,
        2,
        "pet_xuanjia_turtle",
        110,
        vec![
            "p_stealth_high".into(),
            "p_revive_lotus_high".into(),
            "p_undying_wraith_high".into(),
            "p_thorns_high".into(),
        ],
        1,
    )
    .unwrap();
    let pet_plain = build_rated_pet(&data, 3, "pet_cangyuan_chi", 100, vec!["p_might_low".into()], 1).unwrap();

    let h_a = make_hero(BattleSide::TeamA, 0, "甲将").with_pet_roster(vec![pet_counter]);
    let h_b0 = make_hero(BattleSide::TeamB, 0, "乙将").with_pet_roster(vec![pet_target]);
    let h_b1 = make_hero(BattleSide::TeamB, 1, "丙将").with_pet_roster(vec![pet_plain]);

    let engine = BattleEngine::new(
        BattleInitState {
            battle_id: 601,
            context: BattleContext::PveActivity {
                activity_id: "dao_sparring".into(),
                stage: 1,
            },
            seed: 7,
            turn_deadline_secs: 30,
            max_turns: 20,
            encounter_rules: Vec::new(),
            encounter_summary: None,
            units: vec![h_a, h_b0, h_b1],
        },
        &data,
    )
    .unwrap();
    let feats = BattleFeatures::extract(&engine, &data, BattleSide::TeamA);
    let actor = feats.unit(UnitRef { side: BattleSide::TeamA, slot: 5 }).unwrap();
    let countered = feats.unit(UnitRef { side: BattleSide::TeamB, slot: 5 }).unwrap();
    let plain = feats.unit(UnitRef { side: BattleSide::TeamB, slot: 6 }).unwrap();

    let bonus_countered = pet_counter_targeting_bonus(actor, countered);
    let bonus_plain = pet_counter_targeting_bonus(actor, plain);
    assert!(
        bonus_countered >= 130.0 && bonus_countered > bonus_plain + 100.0,
        "counter pet should strongly prioritize multi-countered target: {bonus_countered} vs {bonus_plain}"
    );
}

#[test]
fn ai_casts_pet_v2_special_gale_purify_on_sealed_ally_and_dragon_rend_on_enemy() {
    let data = GameData::load_embedded().expect("GameData");
    let support_pet = build_rated_pet(
        &data,
        10,
        "pet_yunling",
        115,
        vec!["sp_gale_purify".into(), "p_swift_high".into()],
        1,
    )
    .unwrap();
    let mut sealed_hero = make_hero(BattleSide::TeamA, 0, "被封主将").with_pet_roster(vec![support_pet]);
    sealed_hero.initial_statuses.push(StatusEffect {
        key: "seal_both".into(),
        remaining_turns: 2,
        value: 0,
    });
    let enemy = make_hero(BattleSide::TeamB, 0, "敌方剑客");

    let engine = BattleEngine::new(
        BattleInitState {
            battle_id: 602,
            context: BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            seed: 19,
            turn_deadline_secs: 30,
            max_turns: 20,
            encounter_rules: Vec::new(),
            encounter_summary: None,
            units: vec![sealed_hero, enemy],
        },
        &data,
    )
    .unwrap();

    let plan = TeamDecisionPlanner::decide_team_turn(
        &engine,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    let pet_cmd = plan
        .decisions
        .iter()
        .find(|(u, _)| *u == UnitRef { side: BattleSide::TeamA, slot: 5 })
        .map(|(_, a)| a.command.clone())
        .expect("pet command planned");
    assert!(
        matches!(
            pet_cmd,
            TurnCommand::UseSkill { ref skill_id, target }
            if skill_id == "sp_gale_purify" && target == UnitRef { side: BattleSide::TeamA, slot: 0 }
        ),
        "support pet with sp_gale_purify should cleanse sealed ally hero, got {pet_cmd:?}"
    );

    // Offensive pet with sp_dragon_rend
    let dps_pet = build_rated_pet(
        &data,
        11,
        "pet_cangyuan_chi",
        118,
        vec!["sp_dragon_rend".into(), "p_phys_crit_high".into()],
        1,
    )
    .unwrap();
    let h_a = make_hero(BattleSide::TeamA, 0, "攻宠主人").with_pet_roster(vec![dps_pet]);
    let mut tank_enemy = make_hero(BattleSide::TeamB, 0, "高防敌将");
    tank_enemy.stats.pdef = 680;
    let engine2 = BattleEngine::new(
        BattleInitState {
            battle_id: 603,
            context: BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            seed: 23,
            turn_deadline_secs: 30,
            max_turns: 20,
            encounter_rules: Vec::new(),
            encounter_summary: None,
            units: vec![h_a, tank_enemy],
        },
        &data,
    )
    .unwrap();
    let plan2 = TeamDecisionPlanner::decide_team_turn(
        &engine2,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    let dps_cmd = plan2
        .decisions
        .iter()
        .find(|(u, _)| *u == UnitRef { side: BattleSide::TeamA, slot: 5 })
        .map(|(_, a)| a.command.clone())
        .expect("dps pet command");
    assert!(
        matches!(dps_cmd, TurnCommand::UseSkill { ref skill_id, .. } if skill_id == "sp_dragon_rend"),
        "offensive pet with sp_dragon_rend should cast it against high-pdef enemy, got {dps_cmd:?}"
    );
}

#[test]
fn ai_cleanses_revive_anti_heal_before_blind_healing() {
    let data = GameData::load_embedded().unwrap();
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let a1 = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let a5 = UnitRef { side: BattleSide::TeamA, slot: 5 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };

    let mut js = BattleUnitInit::hero(
        a0,
        "济世医者",
        ClassId::Jishi,
        "hero_xuancaie",
        game_core::compute_character_base_stats(&data, ClassId::Jishi).unwrap(),
    );
    js.stats.hp = 8000;
    js.stats.mp = 4000;
    js.stats.spd = 650;

    // Freshly revived DPS at 30% HP carrying 3-turn revive anti_heal (-70% heal!)
    let mut revived_dps = BattleUnitInit::hero(
        a1,
        "刚起剑客",
        ClassId::Tianjian,
        "hero_jianxiake",
        game_core::compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    revived_dps.stats.hp = 6000;
    revived_dps.initial_hp = Some(1800);
    revived_dps.initial_statuses.push(game_core::StatusEffect::new("anti_heal", 3, 70));

    // Speed-support pet capable of feeding CleanseDebuff vs HealHp medicine
    let pet_stats = game_core::compute_pet_stats(&data, "pet_yunling", 220).unwrap();
    let speed_pet = BattleUnitInit::pet(a5, "云灵团", "pet_yunling", pet_stats);

    let enemy = BattleUnitInit::hero(
        b0,
        "敌方剑客",
        ClassId::Tianjian,
        "hero_jianxiake",
        game_core::compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );

    let engine = BattleEngine::new(
        BattleInitState::new(
            707,
            BattleContext::PvpWild { map_id: "M08".into() },
            2026_1216,
            vec![js, revived_dps, speed_pet, enemy],
        ),
        &data,
    )
    .unwrap();

    let plan = game_ai::TeamDecisionPlanner::decide_team_turn(
        &engine,
        &data,
        BattleSide::TeamA,
        game_ai::CombatProfile::GuildWarAllIn,
    );

    // Either the speed pet or Jishi must cleanse anti_heal (or shield) rather than blindly feeding a HealHp pill into -70% anti_heal!
    let pet_decision = plan.decisions.iter().find(|(u, _)| *u == a5).expect("pet decision");
    let pet_wasted_hp_med = matches!(
        &pet_decision.1.command,
        TurnCommand::UseMedicine { medicine_id, target }
            if *target == a1 && data.medicine(medicine_id).is_some_and(|m| m.category == game_data::MedicineCategory::HealHp)
    );
    assert!(
        !pet_wasted_hp_med,
        "speed pet must NOT blindly waste HealHp medicine into -70% revive anti_heal; chose {:?}",
        pet_decision.1
    );
    let team_cleansed = plan.decisions.iter().any(|(_, d)| match &d.command {
        TurnCommand::UseSkill { skill_id, .. } => skill_id.contains("cleanse"),
        TurnCommand::UseMedicine { medicine_id, .. } => {
            data.medicine(medicine_id).is_some_and(|m| m.category == game_data::MedicineCategory::CleanseDebuff)
        }
        _ => false,
    });
    assert!(
        team_cleansed,
        "team AI should prioritize cleansing 3T revive anti_heal on low-HP revived ally: {:?}",
        plan.decisions
    );
}
