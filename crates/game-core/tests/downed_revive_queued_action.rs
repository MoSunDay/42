//! Pure-functional integration tests verifying downed revivable (`StayCorpse`) characters
//! can pre-queue spells/actions and execute them in the same turn if revived before their speed slot.

use game_core::battle::{BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, CombatStats, DeathExitPolicy, TurnCommand, UnitRef,
};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn stats(hp: u32, spd: u32) -> CombatStats {
    CombatStats {
        hp,
        mp: 1200,
        patk: 520,
        pdef: 260,
        matk: 560,
        mdef: 260,
        spd,
        crit_pct: 5,
        seal_hit_pct: 0,
        seal_resist_pct: 0,
        heal_pct: 10,
    }
}

fn make_battle(downed_spd: u32, healer_spd: u32) -> (GameData, BattleEngine) {
    let data = GameData::load_embedded().expect("embedded GameData");
    let mut downed = BattleUnitInit::hero(
        uref(BattleSide::TeamA, 0),
        "倒地法师",
        ClassId::Xuanlei,
        "hero_xuanlei",
        stats(2400, downed_spd),
    );
    downed.initial_hp = Some(0);

    let healer = BattleUnitInit::hero(
        uref(BattleSide::TeamA, 1),
        "高速济世",
        ClassId::Jishi,
        "hero_xuancaie",
        stats(2600, healer_spd),
    );

    let enemy = BattleUnitInit::hero(
        uref(BattleSide::TeamB, 0),
        "演武敌将",
        ClassId::Tianjian,
        "hero_jianxiake",
        stats(5000, 120),
    );

    let mut dead_pet = BattleUnitInit::hero(
        uref(BattleSide::TeamA, 5),
        "阵亡灵兽",
        ClassId::Tianjian,
        "pet_paopao",
        stats(1200, 200),
    );
    dead_pet.is_pet = true;
    dead_pet.death_policy = DeathExitPolicy::ExitOnDeath;
    dead_pet.initial_hp = Some(0);

    let init = BattleInitState {
        battle_id: 9042,
        context: BattleContext::PveActivity {
            activity_id: "dao_sparring".into(),
            stage: 1,
        },
        seed: 4242,
        turn_deadline_secs: 99,
        max_turns: 20,
        units: vec![downed, healer, dead_pet, enemy],
        encounter_rules: Vec::new(),
        encounter_summary: None,
    };
    let eng = BattleEngine::new(init, &data).expect("create battle engine");
    (data, eng)
}

#[test]
fn downed_hero_executes_queued_spell_when_faster_ally_revives_same_turn() {
    let (data, mut eng) = make_battle(200, 500);
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    assert!(!eng.unit(a0).unwrap().alive, "a0 starts downed");
    eng.submit_command(
        a0,
        TurnCommand::UseSkill {
            skill_id: "xuanlei_sky_thunder".into(),
            target: b0,
        },
    )
    .expect("downed StayCorpse hero must be allowed to queue a spell");
    eng.submit_command(
        a1,
        TurnCommand::UseSkill {
            skill_id: "jishi_revive_dew".into(),
            target: a0,
        },
    )
    .unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();

    let res = eng.resolve_turn(&data).expect("resolve turn");
    let revive_pos = res
        .events
        .iter()
        .position(|e| matches!(e, BattleEvent::Revived { target, .. } if *target == a0))
        .expect("a0 must be revived by faster healer");
    let cast_pos = res
        .events
        .iter()
        .position(|e| matches!(e, BattleEvent::SkillCast { actor, skill_id, .. } if *actor == a0 && skill_id == "xuanlei_sky_thunder"))
        .expect("revived a0 must execute its pre-queued spell in the same turn");
    assert!(cast_pos > revive_pos, "queued spell must fire after revival");
    assert!(eng.unit(a0).unwrap().alive);
    assert!(eng.unit(b0).unwrap().hp < 5000, "enemy must take damage from revived hero's spell");
}

#[test]
fn downed_hero_skips_queued_spell_silently_if_not_revived() {
    let (data, mut eng) = make_battle(200, 500);
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    eng.submit_command(
        a0,
        TurnCommand::UseSkill {
            skill_id: "xuanlei_sky_thunder".into(),
            target: b0,
        },
    )
    .expect("downed hero queues spell");
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();

    let res = eng.resolve_turn(&data).expect("resolve turn");
    assert!(
        !res.events.iter().any(|e| matches!(e, BattleEvent::SkillCast { actor, .. } if *actor == a0)),
        "unrevived downed hero must not cast"
    );
    assert!(!eng.unit(a0).unwrap().alive);
    assert_eq!(eng.unit(b0).unwrap().hp, 5000);
}

#[test]
fn downed_hero_faster_than_reviver_misses_turn_then_stands_up() {
    let (data, mut eng) = make_battle(600, 200);
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    eng.submit_command(
        a0,
        TurnCommand::UseSkill {
            skill_id: "xuanlei_sky_thunder".into(),
            target: b0,
        },
    )
    .unwrap();
    eng.submit_command(
        a1,
        TurnCommand::UseSkill {
            skill_id: "jishi_revive_dew".into(),
            target: a0,
        },
    )
    .unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();

    let res = eng.resolve_turn(&data).expect("resolve turn");
    assert!(
        !res.events.iter().any(|e| matches!(e, BattleEvent::SkillCast { actor, .. } if *actor == a0)),
        "faster downed hero's slot passed before revival"
    );
    assert!(eng.unit(a0).unwrap().alive, "hero should be alive after slower healer revives");
}

#[test]
fn defeated_pet_still_cannot_submit_commands() {
    let (_data, mut eng) = make_battle(200, 500);
    let dead_pet = uref(BattleSide::TeamA, 5);
    assert!(
        eng.submit_command(dead_pet, TurnCommand::Defend).is_err(),
        "defeated ExitOnDeath pet must still be rejected"
    );
}
