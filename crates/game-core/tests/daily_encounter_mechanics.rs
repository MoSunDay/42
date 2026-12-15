//! Deterministic gate tests for global exit-on-death & all 7 daily encounter mechanics.

use game_core::battle::{
    replay_and_verify, BattleEngine, BattleInitState, BattleRecorder, BattleUnitInit,
    EncounterRule,
};
use game_core::{ArtifactInstance, ArtifactLoadout};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, CombatStats, DeathExitPolicy, TurnCommand,
    UnitExitReason, UnitRef,
};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn stats(hp: u32, patk: u32, pdef: u32, matk: u32, mdef: u32, spd: u32) -> CombatStats {
    CombatStats {
        hp, mp: 2000, patk, pdef, matk, mdef, spd,
        crit_pct: 0, seal_hit_pct: 20, seal_resist_pct: 10, heal_pct: 10,
    }
}

fn hero(
    side: BattleSide, slot: u8, cid: ClassId, name: &str, st: CombatStats, policy: DeathExitPolicy,
) -> BattleUnitInit {
    BattleUnitInit::hero(uref(side, slot), name, cid, "char_hero", st).with_death_policy(policy)
}

#[test]
fn all_summons_and_exit_on_death_minions_exit_immediately_and_cannot_be_revived() {
    let data = GameData::load_embedded().expect("embedded data");
    let (a0, b0, b1, b_pet) = (
        uref(BattleSide::TeamA, 0), uref(BattleSide::TeamB, 0),
        uref(BattleSide::TeamB, 1), uref(BattleSide::TeamB, 5),
    );
    let killer = hero(BattleSide::TeamA, 0, ClassId::Tianjian, "剑修", stats(8000, 6000, 500, 500, 500, 900), DeathExitPolicy::StayCorpse);
    let mut b_healer = hero(BattleSide::TeamB, 0, ClassId::Jishi, "敌医", stats(20_000, 200, 400, 800, 400, 200), DeathExitPolicy::StayCorpse);
    let mut art_load = ArtifactLoadout::new();
    art_load.equip(&data, ArtifactInstance::new(&data, 1, "art_fanhun_talisman", Grade::Jia, 5).unwrap(), 0).unwrap();
    b_healer = b_healer.with_artifacts(art_load);
    b_healer.initial_rage = 150;
    let minion = hero(BattleSide::TeamB, 1, ClassId::Tianjian, "星兵", stats(500, 100, 50, 100, 50, 100), DeathExitPolicy::ExitOnDeath);
    let pet = BattleUnitInit::pet(b_pet, "普通灵兽", "pet_yunling", stats(500, 100, 50, 100, 50, 100));

    let init = BattleInitState::new(
        1, BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 }, 42,
        vec![killer, b_healer, minion, pet],
    );
    let mut eng = BattleEngine::new(init, &data).unwrap();

    // Turn 1: Kill pet -> immediate exit + removed from BattleSnapshot
    eng.submit_command(a0, TurnCommand::BasicAttack { target: b_pet }).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.submit_command(b1, TurnCommand::Defend).unwrap();
    eng.submit_command(b_pet, TurnCommand::Defend).unwrap();
    let r1 = eng.resolve_turn(&data).unwrap();
    assert!(r1.events.iter().any(|e| matches!(e, BattleEvent::UnitExitedField { unit, reason: UnitExitReason::Defeated } if *unit == b_pet)));
    assert!(!r1.snapshot.units.iter().any(|u| u.unit_ref == b_pet));

    // Turn 2: Kill ExitOnDeath minion while b_healer attempts jishi_revive on departed pet -> fails
    eng.submit_command(a0, TurnCommand::BasicAttack { target: b1 }).unwrap();
    eng.submit_command(b0, TurnCommand::UseSkill { skill_id: "jishi_revive".into(), target: b_pet }).unwrap();
    eng.submit_command(b1, TurnCommand::Defend).unwrap();
    let r2 = eng.resolve_turn(&data).unwrap();
    assert!(r2.events.iter().any(|e| matches!(e, BattleEvent::UnitExitedField { unit, reason: UnitExitReason::Defeated } if *unit == b1)));
    assert!(!r2.snapshot.units.iter().any(|u| u.unit_ref == b1 || u.unit_ref == b_pet));

    // Turn 3: Medicine & artifact revive on departed minion -> rejected
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::UseMedicine { medicine_id: "med_hp_low".into(), target: b1 }).unwrap();
    let r3 = eng.resolve_turn(&data).unwrap();
    assert!(!r3.events.iter().any(|e| matches!(e, BattleEvent::Revived { .. })));
    eng.submit_command(a0, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::UseArtifact { artifact_slot: 0, target: b1 }).unwrap();
    let r4 = eng.resolve_turn(&data).unwrap();
    assert!(!r4.events.iter().any(|e| matches!(e, BattleEvent::Revived { .. })));
    assert!(eng.unit(b1).unwrap().departed);
}

#[test]
fn star_mansion_triad_mutual_revive_and_simultaneous_death_shatter_plus_replay() {
    let data = GameData::load_embedded().expect("embedded data");
    let (a0, a1, a2) = (uref(BattleSide::TeamA, 0), uref(BattleSide::TeamA, 1), uref(BattleSide::TeamA, 2));
    let (boss, g1, g2, minion) = (
        uref(BattleSide::TeamB, 0), uref(BattleSide::TeamB, 1),
        uref(BattleSide::TeamB, 2), uref(BattleSide::TeamB, 3),
    );
    let init = BattleInitState::new(
        101, BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 }, 2026,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Tianjian, "甲剑", stats(15_000, 6000, 600, 400, 600, 950), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamA, 1, ClassId::Tianjian, "乙剑", stats(15_000, 6000, 600, 400, 600, 940), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamA, 2, ClassId::Tianjian, "丙剑", stats(15_000, 6000, 600, 400, 600, 930), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Xuanlei, "角木星君·主", stats(1000, 100, 50, 100, 50, 200), DeathExitPolicy::StayCorpse)
                .with_role_tag("主怪").with_linked_group("star_triad"),
            hero(BattleSide::TeamB, 1, ClassId::Lingxu, "左护法", stats(1000, 100, 50, 100, 50, 190), DeathExitPolicy::StayCorpse)
                .with_role_tag("护法").with_linked_group("star_triad"),
            hero(BattleSide::TeamB, 2, ClassId::Tianjian, "右护法", stats(1000, 100, 50, 100, 50, 180), DeathExitPolicy::StayCorpse)
                .with_role_tag("护法").with_linked_group("star_triad"),
            hero(BattleSide::TeamB, 3, ClassId::Tianjian, "星兵", stats(800, 100, 50, 100, 50, 150), DeathExitPolicy::ExitOnDeath)
                .with_role_tag("随从"),
        ],
    )
    .with_encounter_rules(vec![EncounterRule::StarMansionTriadRevive {
        side: BattleSide::TeamB, boss_slot: 0, guardian_slots: [1, 2], revive_hp_pct: 50,
    }])
    .with_encounter_summary("星宿三元同陨");

    let mut rec = BattleRecorder::new(init, &data).unwrap();

    // Turn 1: Kill ONLY boss + minion -> minion exits permanently, surviving guardian revives boss at 50% HP!
    for (u, c) in [
        (a0, TurnCommand::BasicAttack { target: boss }), (a1, TurnCommand::BasicAttack { target: minion }),
        (a2, TurnCommand::Defend), (boss, TurnCommand::Defend), (g1, TurnCommand::Defend),
        (g2, TurnCommand::Defend), (minion, TurnCommand::Defend),
    ] { rec.submit_command(u, c).unwrap(); }
    let r1 = rec.resolve_turn(&data).unwrap();
    assert!(rec.engine().unit(boss).unwrap().alive && rec.engine().unit(boss).unwrap().hp == 500);
    assert!(rec.engine().unit(minion).unwrap().departed);
    assert!(r1.events.iter().any(|e| matches!(e, BattleEvent::Revived { actor, target, .. } if *actor == g1 && *target == boss)));

    // Turn 2: Kill BOTH guardians while boss lives -> boss revives BOTH dead guardians!
    for (u, c) in [
        (a0, TurnCommand::BasicAttack { target: g1 }), (a1, TurnCommand::BasicAttack { target: g2 }),
        (a2, TurnCommand::Defend), (boss, TurnCommand::Defend), (g1, TurnCommand::Defend), (g2, TurnCommand::Defend),
    ] { rec.submit_command(u, c).unwrap(); }
    let r2 = rec.resolve_turn(&data).unwrap();
    assert!(rec.engine().unit(g1).unwrap().alive && rec.engine().unit(g2).unwrap().alive);
    assert_eq!(r2.events.iter().filter(|e| matches!(e, BattleEvent::Revived { actor, .. } if *actor == boss)).count(), 2);

    // Turn 3: Kill boss + g1 + g2 in the SAME round -> triad shatters, NO revives, all 3 exit, TeamA wins!
    for (u, c) in [
        (a0, TurnCommand::BasicAttack { target: boss }), (a1, TurnCommand::BasicAttack { target: g1 }),
        (a2, TurnCommand::BasicAttack { target: g2 }), (boss, TurnCommand::Defend), (g1, TurnCommand::Defend), (g2, TurnCommand::Defend),
    ] { rec.submit_command(u, c).unwrap(); }
    let r3 = rec.resolve_turn(&data).unwrap();
    assert!(r3.finished && r3.winner == Some(BattleSide::TeamA));
    assert!(!r3.events.iter().any(|e| matches!(e, BattleEvent::Revived { .. })));
    assert_eq!(r3.events.iter().filter(|e| matches!(e, BattleEvent::UnitExitedField { reason: UnitExitReason::LinkedGroupWiped, .. })).count(), 3);

    let replay = rec.finalize();
    replay_and_verify(&replay, &data).expect("SHA-256 replay must stay 100% deterministic");
}

#[test]
fn hexagram_taixu_tower_convoy_and_sparring_mechanics_all_behave_distinctly() {
    let data = GameData::load_embedded().expect("embedded data");
    let (a0, a1, b0, b1) = (
        uref(BattleSide::TeamA, 0), uref(BattleSide::TeamA, 1),
        uref(BattleSide::TeamB, 0), uref(BattleSide::TeamB, 1),
    );

    // 1. Hexagram: odd turn phys immune -> break yang node -> expose sovereign -> turn 3 recasts node
    let hex_init = BattleInitState::new(
        201, BattleContext::PveActivity { activity_id: "hexagram_trials".into(), stage: 1 }, 77,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Tianjian, "破卦剑", stats(20_000, 4000, 600, 400, 600, 900), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamA, 1, ClassId::Tianjian, "补刀剑", stats(20_000, 4000, 600, 400, 600, 800), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Xuanlei, "卦主", stats(50_000, 100, 200, 100, 200, 200), DeathExitPolicy::ExitOnDeath),
            hero(BattleSide::TeamB, 1, ClassId::Lingxu, "阳阵眼", stats(600, 100, 50, 100, 50, 150), DeathExitPolicy::ExitOnDeath),
            hero(BattleSide::TeamB, 2, ClassId::Jishi, "阴阵眼", stats(600, 100, 50, 100, 50, 140), DeathExitPolicy::ExitOnDeath),
        ],
    ).with_encounter_rules(vec![EncounterRule::HexagramPolarityCycle {
        side: BattleSide::TeamB, sovereign_slot: 0, yang_node_slot: 1, yin_node_slot: 2,
        vulnerability_pct: 35, recast_interval: 3,
    }]);
    let mut hex_eng = BattleEngine::new(hex_init, &data).unwrap();
    hex_eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    hex_eng.submit_command(a1, TurnCommand::BasicAttack { target: b1 }).unwrap();
    let hr1 = hex_eng.resolve_turn(&data).unwrap();
    assert!(hr1.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, amount: 0, .. } if *actor == a0 && *target == b0)));
    assert!(hex_eng.unit(b0).unwrap().statuses.iter().any(|s| s.key == "hexagram_exposed"));
    let _ = hex_eng.resolve_turn(&data).unwrap();
    let hr3 = hex_eng.resolve_turn(&data).unwrap();
    assert!(hr3.events.iter().any(|e| matches!(e, BattleEvent::UnitSpawned { reason, .. } if reason == "hexagram_recast")));
    assert!(hex_eng.unit(b1).unwrap().alive && !hex_eng.unit(b1).unwrap().departed);

    // 2. Taixu: blessings applied + slaying true body collapses all phantoms immediately!
    let tx_init = BattleInitState::new(
        202, BattleContext::PveActivity { activity_id: "taixu_labyrinth".into(), stage: 1 }, 88,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Tianjian, "探境者", stats(15_000, 6000, 500, 500, 500, 900), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Xuanlei, "秘境真身", stats(600, 100, 50, 100, 50, 200), DeathExitPolicy::ExitOnDeath),
            hero(BattleSide::TeamB, 1, ClassId::Tianjian, "幻影左", stats(9000, 100, 50, 100, 50, 180), DeathExitPolicy::ExitOnDeath),
            hero(BattleSide::TeamB, 2, ClassId::Tianjian, "幻影右", stats(9000, 100, 50, 100, 50, 170), DeathExitPolicy::ExitOnDeath),
        ],
    ).with_encounter_rules(vec![EncounterRule::TaixuPhantomLink {
        side: BattleSide::TeamB, true_body_slot: 0, phantom_slots: vec![1, 2],
        player_side: BattleSide::TeamA, blessings: vec!["full_start_rage".into(), "damage_plus_20".into()],
    }]);
    let mut tx_eng = BattleEngine::new(tx_init, &data).unwrap();
    tx_eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    let tr1 = tx_eng.resolve_turn(&data).unwrap();
    assert!(tr1.finished && tr1.winner == Some(BattleSide::TeamA));
    assert_eq!(tx_eng.unit(a0).unwrap().rage, 150);
    assert_eq!(tr1.events.iter().filter(|e| matches!(e, BattleEvent::UnitExitedField { reason: UnitExitReason::PhantomCollapsed, .. })).count(), 2);

    // 3. Tower: floor affix on turn 1 + timed sword-intent ramp starting turn 2
    let tw_init = BattleInitState::new(
        203, BattleContext::PveActivity { activity_id: "nine_heavens_tower".into(), stage: 3 }, 99,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Jishi, "登塔者", stats(30_000, 100, 800, 100, 800, 500), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Tianjian, "塔卫", stats(30_000, 100, 800, 100, 800, 400), DeathExitPolicy::ExitOnDeath),
        ],
    ).with_encounter_rules(vec![EncounterRule::TowerSwordIntentRamp {
        side: BattleSide::TeamB, floor: 3, ramp_start_turn: 2, atk_pct_per_turn: 15, floor_affix: "疾风".into(),
    }]);
    let mut tw_eng = BattleEngine::new(tw_init, &data).unwrap();
    tw_eng.submit_command(a0, TurnCommand::Defend).unwrap();
    tw_eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let tw1 = tw_eng.resolve_turn(&data).unwrap();
    assert!(tw1.events.iter().any(|e| matches!(e, BattleEvent::MechanicTriggered { rule_id, .. } if rule_id == "tower_floor_affix")));
    tw_eng.submit_command(a0, TurnCommand::Defend).unwrap();
    tw_eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let tw2 = tw_eng.resolve_turn(&data).unwrap();
    assert!(tw2.events.iter().any(|e| matches!(e, BattleEvent::MechanicTriggered { rule_id, .. } if rule_id == "tower_sword_intent")));

    // 4. Convoy: survive N turns wins immediately; escort killed loses immediately!
    let cv_win_init = BattleInitState::new(
        204, BattleContext::PveActivity { activity_id: "spirit_convoy".into(), stage: 1 }, 111,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Jishi, "护航者", stats(20_000, 100, 800, 100, 800, 600), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamA, 1, ClassId::Jishi, "聚灵宝舟", stats(20_000, 100, 800, 100, 800, 100), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Tianjian, "劫匪", stats(20_000, 200, 500, 100, 500, 500), DeathExitPolicy::ExitOnDeath),
        ],
    ).with_encounter_rules(vec![EncounterRule::ConvoyEscortSurvival { protect_side: BattleSide::TeamA, escort_slot: 1, survive_turns: 2 }]);
    let mut cv_win = BattleEngine::new(cv_win_init, &data).unwrap();
    assert!(!cv_win.resolve_turn(&data).unwrap().finished);
    let cr2 = cv_win.resolve_turn(&data).unwrap();
    assert!(cr2.finished && cr2.winner == Some(BattleSide::TeamA));

    let cv_lose_init = BattleInitState::new(
        205, BattleContext::PveActivity { activity_id: "spirit_convoy".into(), stage: 1 }, 112,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Jishi, "护航者", stats(20_000, 100, 800, 100, 800, 600), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamA, 1, ClassId::Lingxu, "聚灵宝舟", stats(400, 100, 50, 100, 50, 100), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Tianjian, "劫匪", stats(20_000, 6000, 500, 100, 500, 900), DeathExitPolicy::ExitOnDeath),
        ],
    ).with_encounter_rules(vec![EncounterRule::ConvoyEscortSurvival { protect_side: BattleSide::TeamA, escort_slot: 1, survive_turns: 4 }]);
    let mut cv_lose = BattleEngine::new(cv_lose_init, &data).unwrap();
    cv_lose.submit_command(b0, TurnCommand::BasicAttack { target: a1 }).unwrap();
    let cl1 = cv_lose.resolve_turn(&data).unwrap();
    assert!(cl1.finished && cl1.winner == Some(BattleSide::TeamB), "escort core destroyed must lose immediately");

    // 5. Dao Sparring: completing tactical trial action unlocks sparring_enlightened!
    let sp_init = BattleInitState::new(
        206, BattleContext::PveActivity { activity_id: "dao_sparring".into(), stage: 1 }, 122,
        vec![
            hero(BattleSide::TeamA, 0, ClassId::Jishi, "演武弟子", stats(20_000, 200, 600, 200, 600, 600), DeathExitPolicy::StayCorpse),
            hero(BattleSide::TeamB, 0, ClassId::Tianjian, "演武傀", stats(20_000, 200, 600, 200, 600, 400), DeathExitPolicy::ExitOnDeath),
        ],
    ).with_encounter_rules(vec![EncounterRule::DaoSparringTrial { player_side: BattleSide::TeamA, trial_kind: "protect_guard".into(), target_score: 1 }]);
    let mut sp_eng = BattleEngine::new(sp_init, &data).unwrap();
    sp_eng.submit_command(a0, TurnCommand::Defend).unwrap();
    sp_eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let sr1 = sp_eng.resolve_turn(&data).unwrap();
    assert!(sr1.events.iter().any(|e| matches!(e, BattleEvent::MechanicTriggered { rule_id, .. } if rule_id == "dao_sparring_enlightened")));
    assert!(sp_eng.unit(a0).unwrap().statuses.iter().any(|s| s.key == "sparring_enlightened"));
}
