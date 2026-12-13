use std::time::Instant;

use game_ai::{
    ActionIntent, ArtifactBudgetPolicy, BattleFeatures, CombatProfile, LethalEstimator,
    TeamBlackboard, TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, generate_pet, ArtifactInstance, ArtifactLoadout, BattleEngine,
    BattleInitState, BattleUnitInit, DeterministicRng,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn hero(data: &GameData, side: BattleSide, slot: u8, cid: ClassId, name: &str) -> BattleUnitInit {
    let stats = compute_character_base_stats(data, cid).unwrap();
    let cls = data.class(cid).unwrap();
    BattleUnitInit::hero(uref(side, slot), name, cid, cls.hero_asset_id.clone(), stats)
}

#[test]
fn dual_sealer_team_has_zero_double_seal_conflict() {
    let data = GameData::load_embedded().unwrap();
    let mut lx0 = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "一速封");
    lx0.stats.spd = 700;
    let mut lx1 = hero(&data, BattleSide::TeamA, 1, ClassId::Lingxu, "二速封");
    lx1.stats.spd = 620;

    let en0 = hero(&data, BattleSide::TeamB, 0, ClassId::Lingxu, "敌封");
    let en1 = hero(&data, BattleSide::TeamB, 1, ClassId::Jishi, "敌医");
    let en2 = hero(&data, BattleSide::TeamB, 2, ClassId::Tianjian, "敌剑");

    let eng = BattleEngine::new(
        BattleInitState::new(
            1701,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            42,
            vec![lx0, lx1, en0, en1, en2],
        ),
        &data,
    )
    .unwrap();

    let plan = TeamDecisionPlanner::decide_team_turn(
        &eng,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );

    let seal_targets: Vec<UnitRef> = plan
        .decisions
        .iter()
        .filter_map(|(_, act)| match act.intent {
            ActionIntent::Seal(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(seal_targets.len(), 2, "both sealers should seal");
    assert_ne!(
        seal_targets[0], seal_targets[1],
        "TeamBlackboard must guarantee zero double-seal collision: {:?}",
        seal_targets
    );
}

#[test]
fn dual_healer_team_has_zero_duplicate_revive_group_heal_or_major_ward_conflict() {
    let data = GameData::load_embedded().unwrap();

    // 1. Single fallen ally: ONLY ONE Jishi revives; the second does NOT double-revive!
    let mut js0 = hero(&data, BattleSide::TeamA, 0, ClassId::Jishi, "高速医");
    js0.stats.spd = 520;
    let mut js1 = hero(&data, BattleSide::TeamA, 1, ClassId::Jishi, "慢速医");
    js1.stats.spd = 440;
    let mut dead_ally = hero(&data, BattleSide::TeamA, 2, ClassId::Tianjian, "倒地剑");
    dead_ally.initial_hp = Some(0);
    let en0 = hero(&data, BattleSide::TeamB, 0, ClassId::Xuanlei, "敌法甲");
    let en1 = hero(&data, BattleSide::TeamB, 1, ClassId::Xuanlei, "敌法乙");

    let eng_rev = BattleEngine::new(
        BattleInitState::new(
            1702,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M07".into(),
            },
            43,
            vec![js0.clone(), js1.clone(), dead_ally, en0.clone(), en1.clone()],
        ),
        &data,
    )
    .unwrap();

    let rev_plan = TeamDecisionPlanner::decide_team_turn(
        &eng_rev,
        &data,
        BattleSide::TeamA,
        CombatProfile::Balanced,
    );
    let revive_count = rev_plan
        .decisions
        .iter()
        .filter(|(_, act)| matches!(act.intent, ActionIntent::Revive(_)))
        .count();
    assert_eq!(
        revive_count, 1,
        "exactly 1 healer should revive the single dead ally, got {revive_count}"
    );

    // 2. Both healers carry 两仪玄光镜 (rage 150) vs 2 enemy mages -> ONLY ONE casts magic ward!
    let make_mirror = |id: u64| {
        let mut l = ArtifactLoadout::new();
        l.equip(
            &data,
            ArtifactInstance::new(&data, id, "art_liangyi_mirror", Grade::Jia, 8).unwrap(),
            0,
        )
        .unwrap();
        l
    };
    let mut w0 = js0.with_artifacts(make_mirror(1));
    w0.initial_rage = 150;
    let mut w1 = js1.with_artifacts(make_mirror(2));
    w1.initial_rage = 150;

    let eng_ward = BattleEngine::new(
        BattleInitState::new(
            1703,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M07".into(),
            },
            44,
            vec![w0, w1, en0, en1],
        ),
        &data,
    )
    .unwrap();
    let ward_plan = TeamDecisionPlanner::decide_team_turn(
        &eng_ward,
        &data,
        BattleSide::TeamA,
        CombatProfile::GuildWarAllIn,
    );
    let ward_casts = ward_plan
        .decisions
        .iter()
        .filter(|(_, act)| matches!(act.intent, ActionIntent::MagicWard))
        .count();
    assert_eq!(
        ward_casts, 1,
        "TeamBlackboard must prevent duplicate 两仪玄光镜 casts (got {ward_casts})"
    );
}

#[test]
fn lethal_estimator_prioritizes_kill_and_prevents_overkill_waste_across_two_dps() {
    let data = GameData::load_embedded().unwrap();
    let mut tj0 = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "一速剑");
    tj0.stats.spd = 650;
    let mut tj1 = hero(&data, BattleSide::TeamA, 1, ClassId::Tianjian, "二速剑");
    tj1.stats.spd = 520;

    let mut fragile = hero(&data, BattleSide::TeamB, 0, ClassId::Xuanlei, "残血法");
    fragile.initial_hp = Some(180); // guaranteed 1-shot by tj0!
    let mut healthy = hero(&data, BattleSide::TeamB, 1, ClassId::Jishi, "满血医");
    healthy.stats.hp = 6_000;

    let eng = BattleEngine::new(
        BattleInitState::new(
            1704,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            45,
            vec![tj0, tj1, fragile, healthy],
        ),
        &data,
    )
    .unwrap();

    // Direct LethalEstimator verification
    let feats = BattleFeatures::extract(&eng, &data, BattleSide::TeamA);
    let bb = TeamBlackboard::new();
    let pierce = data.skill("tianjian_pierce_star").unwrap();
    let est_fragile = LethalEstimator::estimate_skill(
        &eng,
        &data,
        &feats,
        &bb,
        uref(BattleSide::TeamA, 0),
        uref(BattleSide::TeamB, 0),
        pierce,
    );
    assert!(est_fragile.guaranteed_kill);
    assert_eq!(est_fragile.lethal_probability, 1.0);

    // Team planner: tj0 finishes fragile (slot 0), tj1 switches to healthy (slot 1) avoiding overkill!
    let plan = TeamDecisionPlanner::decide_team_turn(
        &eng,
        &data,
        BattleSide::TeamA,
        CombatProfile::Balanced,
    );
    assert_eq!(plan.decisions.len(), 2);
    let target_of = |cmd: &TurnCommand| match cmd {
        TurnCommand::BasicAttack { target }
        | TurnCommand::UseSkill { target, .. }
        | TurnCommand::UseArtifact { target, .. } => Some(*target),
        _ => None,
    };
    let t0 = target_of(&plan.decisions[0].1.command);
    let t1 = target_of(&plan.decisions[1].1.command);
    assert_eq!(t0, Some(uref(BattleSide::TeamB, 0)));
    assert_eq!(t1, Some(uref(BattleSide::TeamB, 1)));
}

#[test]
fn artifact_budget_policy_distinguishes_pve_wild_pvp_and_guild_war() {
    let pve = ArtifactBudgetPolicy::for_context(
        &BattleContext::PveActivity {
            activity_id: "hexagram_trials".into(),
            stage: 1,
        },
        CombatProfile::Conservative,
    );
    let wild_conserve = ArtifactBudgetPolicy::for_context(
        &BattleContext::PvpWild {
            map_id: "M06".into(),
        },
        CombatProfile::Conservative,
    );
    let war_all_in = ArtifactBudgetPolicy::for_context(
        &BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M06".into(),
        },
        CombatProfile::GuildWarAllIn,
    );

    assert_eq!(pve, ArtifactBudgetPolicy::PveFree);
    assert_eq!(wild_conserve, ArtifactBudgetPolicy::PvpConserve);
    assert_eq!(war_all_in, ArtifactBudgetPolicy::GuildWarAllIn);

    assert_eq!(pve.charge_penalty(1, false), 0.0);
    assert!(wild_conserve.charge_penalty(2, false) > war_all_in.charge_penalty(2, false));
    assert!(wild_conserve.min_utility_threshold() > war_all_in.min_utility_threshold());
}

#[test]
fn ten_unit_team_evaluation_runs_well_under_5ms_budget() {
    let data = GameData::load_embedded().unwrap();
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];
    let mut pet_rng = DeterministicRng::new(2026_1705);
    let mut units = Vec::new();
    for (slot, &cid) in classes.iter().enumerate() {
        let mut art = ArtifactLoadout::new();
        art.equip(
            &data,
            ArtifactInstance::new(&data, 10 + slot as u64, "art_taiqing_vase", Grade::Jia, 8).unwrap(),
            0,
        )
        .unwrap();
        art.equip(
            &data,
            ArtifactInstance::new(&data, 20 + slot as u64, "art_suohun_bell", Grade::Yi, 6).unwrap(),
            1,
        )
        .unwrap();
        let pet_a = generate_pet(&data, 100 + slot as u64, "pet_yunling", Grade::Yi, &mut pet_rng).unwrap();
        let mut a = hero(&data, BattleSide::TeamA, slot as u8, cid, "甲")
            .with_artifacts(art)
            .with_pet_roster(vec![pet_a]);
        a.initial_rage = 150;
        units.push(a);

        let pet_b = generate_pet(&data, 200 + slot as u64, "pet_cangyuan_chi", Grade::Yi, &mut pet_rng).unwrap();
        let mut b = hero(&data, BattleSide::TeamB, slot as u8, cid, "乙")
            .with_pet_roster(vec![pet_b]);
        b.initial_rage = 130;
        units.push(b);
    }

    let eng = BattleEngine::new(
        BattleInitState::new(
            1705,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M10".into(),
            },
            777,
            units,
        ),
        &data,
    )
    .unwrap();
    assert_eq!(eng.snapshot().units.len(), 20);

    // Warmup + benchmark 50 full 10-unit team evaluations (5 heroes + 5 pets vs 10 enemies!)
    let _ = TeamDecisionPlanner::decide_team_turn(&eng, &data, BattleSide::TeamA, CombatProfile::GuildWarAllIn);
    let iters = 50u32;
    let t0 = Instant::now();
    for _ in 0..iters {
        let plan = TeamDecisionPlanner::decide_team_turn(
            &eng,
            &data,
            BattleSide::TeamA,
            CombatProfile::GuildWarAllIn,
        );
        assert_eq!(plan.decisions.len(), 10);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / iters as f64;
    assert!(
        avg_ms < 5.0,
        "10-unit AI evaluation exceeded 5ms budget: avg={avg_ms:.3}ms"
    );
}
