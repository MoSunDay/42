use game_core::{
    compute_character_base_stats, compute_seal_hit_chance, unlocked_class_skills, BattleEngine,
    BattleInitState, BattleUnitInit, StatusEffect, SEAL_HIT_MAX_PCT, SEAL_HIT_MIN_PCT,
};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn hero(data: &GameData, side: BattleSide, slot: u8, cid: ClassId, name: &str) -> BattleUnitInit {
    let stats = compute_character_base_stats(data, cid).unwrap();
    let cls = data.class(cid).unwrap();
    BattleUnitInit::hero(uref(side, slot), name, cid, cls.hero_asset_id.clone(), stats)
}

#[test]
fn all_four_classes_unlock_all_six_core_skills_at_rank_1_with_bonus_points() {
    let data = GameData::load_embedded().unwrap();
    assert_eq!(data.classes.default_skill_rank, 1);
    assert_eq!(data.classes.bonus_skill_points, 6);

    let mut total = 0usize;
    for cid in [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ] {
        let skills = unlocked_class_skills(&data, cid).unwrap();
        assert_eq!(skills.len(), 6);
        total += skills.len();
    }
    assert_eq!(total, 24);

    // Cross-class cast rejected & insufficient MP rejected atomically
    let mut a = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "剑客");
    a.initial_mp = Some(50); // lower than tianjian_triple_slash (120)
    let b = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "医仙");
    let mut engine = BattleEngine::new(
        BattleInitState::new(1, BattleContext::PvpWild { map_id: "M06".into() }, 11, vec![a, b]),
        &data,
    )
    .unwrap();

    // Cross-class cast
    engine
        .submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::UseSkill {
                skill_id: "xuanlei_sky_thunder".into(),
                target: uref(BattleSide::TeamB, 0),
            },
        )
        .unwrap();
    let t1 = engine.resolve_turn(&data).unwrap();
    assert!(t1.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { reason, .. } if reason.starts_with("skill_not_owned")
    )));
    assert_eq!(engine.unit(uref(BattleSide::TeamA, 0)).unwrap().mp, 50);

    // Insufficient MP
    engine
        .submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::UseSkill {
                skill_id: "tianjian_triple_slash".into(),
                target: uref(BattleSide::TeamB, 0),
            },
        )
        .unwrap();
    let t2 = engine.resolve_turn(&data).unwrap();
    assert!(t2.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { reason, .. } if reason == "insufficient_mp"
    )));
    assert_eq!(engine.unit(uref(BattleSide::TeamA, 0)).unwrap().mp, 50);
}

#[test]
fn lingxu_all_six_skills_passive_seal_bounds_and_diminishing_returns() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. Seal hit rate bounds [15%, 85%], Turn-1 Lingxu +5% passive, and DR stacks
    let mut lx = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚");
    let ally = hero(&data, BattleSide::TeamA, 1, ClassId::Tianjian, "队友");
    let mut enemy = hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "敌剑");
    enemy.stats.hp = 10_000;
    lx.stats.spd = 900;
    let mut eng = BattleEngine::new(
        BattleInitState::new(
            2,
            BattleContext::PvpWild { map_id: "M06".into() },
            2026,
            vec![lx, ally, enemy],
        ),
        &data,
    )
    .unwrap();

    // Base Turn 1 chance: 65 + 5 (Lingxu passive) = 70%
    let c_t1 = compute_seal_hit_chance(&data, 1, eng.unit(a0).unwrap(), eng.unit(b0).unwrap());
    let c_t2 = compute_seal_hit_chance(&data, 2, eng.unit(a0).unwrap(), eng.unit(b0).unwrap());
    assert!((c_t1 - 70.0).abs() < 1e-4);
    assert!((c_t2 - 65.0).abs() < 1e-4);

    // Max clamp 85% even with +90% seal_hit_pct
    eng.unit_mut(a0).unwrap().stats.seal_hit_pct = 90;
    assert_eq!(
        compute_seal_hit_chance(&data, 1, eng.unit(a0).unwrap(), eng.unit(b0).unwrap()),
        SEAL_HIT_MAX_PCT
    );
    // Min clamp 15% even with huge resist + 3 DR stacks
    eng.unit_mut(a0).unwrap().stats.seal_hit_pct = 0;
    eng.unit_mut(b0).unwrap().stats.seal_resist_pct = 95;
    eng.unit_mut(b0).unwrap().seal_dr_stacks = 3;
    assert_eq!(
        compute_seal_hit_chance(&data, 2, eng.unit(a0).unwrap(), eng.unit(b0).unwrap()),
        SEAL_HIT_MIN_PCT
    );
    // Reset resist & verify DR steps (-18 each)
    eng.unit_mut(b0).unwrap().stats.seal_resist_pct = 0;
    eng.unit_mut(b0).unwrap().seal_dr_stacks = 1;
    assert!((compute_seal_hit_chance(&data, 2, eng.unit(a0).unwrap(), eng.unit(b0).unwrap()) - 47.0).abs() < 1e-4);
    eng.unit_mut(b0).unwrap().seal_dr_stacks = 2;
    assert!((compute_seal_hit_chance(&data, 2, eng.unit(a0).unwrap(), eng.unit(b0).unwrap()) - 29.0).abs() < 1e-4);
    eng.unit_mut(b0).unwrap().seal_dr_stacks = 0;

    // 2. Execute all 6 Lingxu active skills cleanly
    // Skill 1: 封神玄篆 (seal_magic_artifact_and_shred) — find a seed where it lands & verify it blocks enemy skill
    eng.unit_mut(a0).unwrap().stats.seal_hit_pct = 40; // 85% clamped
    let mut landed_fengshen = false;
    for seed in 1..=20u64 {
        let mut lx_s = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚");
        lx_s.stats.spd = 900;
        lx_s.stats.seal_hit_pct = 40;
        let en_s = hero(&data, BattleSide::TeamB, 0, ClassId::Xuanlei, "敌法");
        let mut e = BattleEngine::new(
            BattleInitState::new(seed, BattleContext::PvpWild { map_id: "M06".into() }, seed, vec![lx_s, en_s]),
            &data,
        )
        .unwrap();
        e.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_fengshen_seal".into(), target: b0 }).unwrap();
        e.submit_command(b0, TurnCommand::UseSkill { skill_id: "xuanlei_sky_thunder".into(), target: a0 }).unwrap();
        let res = e.resolve_turn(&data).unwrap();
        if res.events.iter().any(|ev| matches!(ev, BattleEvent::StatusApplied { status_key, resisted: false, .. } if status_key == "seal_magic_and_shred")) {
            assert!(res.events.iter().any(|ev| matches!(ev, BattleEvent::ActionSkipped { actor, reason } if *actor == b0 && reason == "sealed_magic")));
            landed_fengshen = true;
            break;
        }
    }
    assert!(landed_fengshen);

    // Skill 2: 锁脉天符 (seal_both) blocks basic attack too
    let mut landed_suomai = false;
    for seed in 1..=20u64 {
        let mut lx_s = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚");
        lx_s.stats.spd = 900;
        lx_s.stats.seal_hit_pct = 40;
        let en_s = hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "敌剑");
        let mut e = BattleEngine::new(
            BattleInitState::new(seed, BattleContext::PvpWild { map_id: "M06".into() }, seed + 100, vec![lx_s, en_s]),
            &data,
        )
        .unwrap();
        e.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_suomai_seal".into(), target: b0 }).unwrap();
        e.submit_command(b0, TurnCommand::BasicAttack { target: a0 }).unwrap();
        let res = e.resolve_turn(&data).unwrap();
        if res.events.iter().any(|ev| matches!(ev, BattleEvent::StatusApplied { status_key, resisted: false, .. } if status_key == "seal_both")) {
            assert!(res.events.iter().any(|ev| matches!(ev, BattleEvent::ActionSkipped { actor, reason } if *actor == b0 && reason == "sealed_both")));
            landed_suomai = true;
            break;
        }
    }
    assert!(landed_suomai);

    // Skill 3: 迷神幻阵 (chaos) forces basic attack instead of skill
    let mut landed_chaos = false;
    for seed in 1..=20u64 {
        let mut lx_s = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚");
        lx_s.stats.spd = 900;
        lx_s.stats.seal_hit_pct = 40;
        let en_s = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "敌医");
        let mut e = BattleEngine::new(
            BattleInitState::new(seed, BattleContext::PvpWild { map_id: "M06".into() }, seed + 200, vec![lx_s, en_s]),
            &data,
        )
        .unwrap();
        e.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_mishen_chaos".into(), target: b0 }).unwrap();
        e.submit_command(b0, TurnCommand::UseSkill { skill_id: "jishi_spring_rain".into(), target: b0 }).unwrap();
        let res = e.resolve_turn(&data).unwrap();
        if res.events.iter().any(|ev| matches!(ev, BattleEvent::StatusApplied { status_key, resisted: false, .. } if status_key == "chaos")) {
            // Enemy Jishi did NOT cast jishi_spring_rain; dealt BasicAttack damage instead!
            assert!(!res.events.iter().any(|ev| matches!(ev, BattleEvent::SkillCast { actor, .. } if *actor == b0)));
            assert!(res.events.iter().any(|ev| matches!(ev, BattleEvent::DamageDealt { actor, .. } if *actor == b0)));
            landed_chaos = true;
            break;
        }
    }
    assert!(landed_chaos);

    // Skill 4: 蚀骨玄印 (def_down_major) reduces effective PDEF/MDEF by 25%
    let pdef_before = eng.unit(b0).unwrap().effective_pdef();
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_shigu_mark".into(), target: b0 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(b0).unwrap().effective_pdef() < pdef_before * 0.80);

    // Skill 5: 澄心道诀 removes seals on ally + grants seal_immune (0% seal chance!)
    eng.unit_mut(a1).unwrap().statuses.push(StatusEffect::new("seal_both", 2, 0));
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_chengxin_cleanse".into(), target: a1 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let cleanse_res = eng.resolve_turn(&data).unwrap();
    assert!(cleanse_res.events.iter().any(|e| matches!(e, BattleEvent::StatusCleansed { target, removed_keys, .. } if *target == a1 && removed_keys.contains(&"seal_both".to_string()))));
    assert_eq!(
        compute_seal_hit_chance(&data, 3, eng.unit(b0).unwrap(), eng.unit(a1).unwrap()),
        0.0
    );

    // Skill 6: 太乙惊雷 deals +35% bonus damage vs sealed target
    let measure_taiyi = |sealed: bool| -> u32 {
        let mut lx_t = hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "灵虚");
        lx_t.stats.crit_pct = 0;
        let mut en_t = hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "靶子");
        en_t.stats.hp = 10_000;
        if sealed {
            en_t.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));
        }
        let mut e = BattleEngine::new(
            BattleInitState::new(33, BattleContext::PvpWild { map_id: "M06".into() }, 999, vec![lx_t, en_t]),
            &data,
        )
        .unwrap();
        e.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_taiyi_thunder".into(), target: b0 }).unwrap();
        e.submit_command(b0, TurnCommand::Defend).unwrap();
        let res = e.resolve_turn(&data).unwrap();
        res.events
            .iter()
            .find_map(|ev| match ev {
                BattleEvent::DamageDealt { actor, amount, .. } if *actor == a0 => Some(*amount),
                _ => None,
            })
            .unwrap()
    };
    let dmg_normal = measure_taiyi(false);
    let dmg_sealed = measure_taiyi(true);
    assert!(
        dmg_sealed as f32 > dmg_normal as f32 * 1.25,
        "expected sealed bonus: normal={dmg_normal}, sealed={dmg_sealed}"
    );
}

#[test]
fn tianjian_all_six_skills_passive_rest_and_delayed_strike() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. 剑气三叠: 3 escalating hits + forces rest on Turn 2 + recovers on Turn 3
    let mut tj = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "天剑");
    tj.stats.crit_pct = 0; // disable crit randomness so escalation is monotonic
    let mut dummy = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "木桩");
    dummy.stats.hp = 20_000;
    let mut eng = BattleEngine::new(
        BattleInitState::new(10, BattleContext::PvpWild { map_id: "M06".into() }, 101, vec![tj, dummy]),
        &data,
    )
    .unwrap();
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_triple_slash".into(), target: b0 }).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let t1 = eng.resolve_turn(&data).unwrap();
    let hits: Vec<u32> = t1
        .events
        .iter()
        .filter_map(|e| match e {
            BattleEvent::DamageDealt { actor, amount, .. } if *actor == a0 => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(hits.len(), 3);
    assert!(hits[2] > hits[0], "triple slash must escalate: {hits:?}");

    // Turn 2: actor MUST be resting
    eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let t2 = eng.resolve_turn(&data).unwrap();
    assert!(t2.events.iter().any(|e| matches!(e, BattleEvent::ActionSkipped { actor, reason } if *actor == a0 && reason == "resting")));

    // Turn 3: rest expired -> 破空孤星 executes cleanly with NO rest afterward
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_pierce_star".into(), target: b0 }).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let t3 = eng.resolve_turn(&data).unwrap();
    assert!(t3.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, .. } if *actor == a0)));
    assert!(!eng.unit(a0).unwrap().statuses.iter().any(|s| s.key == "rest"));

    // 2. 千刃飞霜: hits 4 enemy targets + applies rest
    let mut units = vec![hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "剑侠")];
    for slot in 0..5u8 {
        let mut en = hero(&data, BattleSide::TeamB, slot, ClassId::Xuanlei, "敌众");
        en.stats.hp = 10_000;
        units.push(en);
    }
    let mut eng4 = BattleEngine::new(
        BattleInitState::new(11, BattleContext::PvpWild { map_id: "M06".into() }, 202, units),
        &data,
    )
    .unwrap();
    eng4.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_frost_blades".into(), target: b0 }).unwrap();
    let r4 = eng4.resolve_turn(&data).unwrap();
    let hit_count = r4.events.iter().filter(|e| matches!(e, BattleEvent::DamageDealt { actor, .. } if *actor == a0)).count();
    assert_eq!(hit_count, 4);
    assert!(eng4.unit(a0).unwrap().statuses.iter().any(|s| s.key == "rest"));

    // 3. 藏锋蓄势: Turn 1 guards (+35% PDEF), Turn 2 releases ultra-fast 1.60x strike BEFORE faster enemy!
    let mut tj_cf = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "藏锋");
    tj_cf.stats.spd = 500;
    let mut fast_en = hero(&data, BattleSide::TeamB, 0, ClassId::Lingxu, "快敌");
    fast_en.stats.spd = 650; // faster than 500, slower than 500 * 1.60 = 800!
    fast_en.stats.hp = 10_000;
    let mut eng_cf = BattleEngine::new(
        BattleInitState::new(12, BattleContext::PvpWild { map_id: "M06".into() }, 303, vec![tj_cf, fast_en]),
        &data,
    )
    .unwrap();
    eng_cf.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_cangfeng_strike".into(), target: b0 }).unwrap();
    eng_cf.submit_command(b0, TurnCommand::Defend).unwrap();
    eng_cf.resolve_turn(&data).unwrap();
    assert!(eng_cf.unit(a0).unwrap().pending_delayed_strike.is_some());

    // Turn 2: A0 MUST act first due to 1.60 speed_factor and deal heavy damage!
    eng_cf.submit_command(a0, TurnCommand::Defend).unwrap();
    eng_cf.submit_command(b0, TurnCommand::BasicAttack { target: a0 }).unwrap();
    let cf_t2 = eng_cf.resolve_turn(&data).unwrap();
    assert_eq!(cf_t2.action_order[0], a0);
    assert!(cf_t2.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, .. } if *actor == a0 && *target == b0)));
    assert!(eng_cf.unit(a0).unwrap().pending_delayed_strike.is_none());

    // 4. 斩魂绝刃 (anti_heal) + 剑意凌霄 (+20 rage on knockdown) + 剑心护体 (counter_stance)
    let mut tj_k = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "斩魂");
    tj_k.initial_rage = 30;
    let mut low_en = hero(&data, BattleSide::TeamB, 0, ClassId::Xuanlei, "残敌");
    low_en.initial_hp = Some(100);
    let mut eng_k = BattleEngine::new(
        BattleInitState::new(13, BattleContext::PvpWild { map_id: "M06".into() }, 404, vec![tj_k, low_en]),
        &data,
    )
    .unwrap();
    eng_k.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_antiheal_blade".into(), target: b0 }).unwrap();
    eng_k.submit_command(b0, TurnCommand::Defend).unwrap();
    let rk = eng_k.resolve_turn(&data).unwrap();
    assert!(rk.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { status_key, .. } if status_key == "anti_heal")));
    assert!(rk.events.iter().any(|e| matches!(e, BattleEvent::RageChanged { target, delta: 20 } if *target == a0)));
    assert_eq!(eng_k.unit(a0).unwrap().rage, 50);

    // 剑心护体 counter-stance retaliation
    let mut tj_c = hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "护体");
    tj_c.stats.spd = 500;
    let mut en_c = hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "莽敌");
    en_c.stats.spd = 500;
    let mut eng_c = BattleEngine::new(
        BattleInitState::new(14, BattleContext::PvpWild { map_id: "M06".into() }, 505, vec![tj_c, en_c]),
        &data,
    )
    .unwrap();
    eng_c.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_counter_guard".into(), target: a0 }).unwrap();
    eng_c.submit_command(b0, TurnCommand::BasicAttack { target: a0 }).unwrap();
    let rc = eng_c.resolve_turn(&data).unwrap();
    assert!(rc.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, .. } if *actor == a0 && *target == b0)));
}

#[test]
fn xuanlei_all_six_skills_and_magic_combo_passive() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. 九天玄雷 hits 5 enemies + 雷火交感 15% magic combo verified across 200 seeds
    let mut combo_triggers = 0usize;
    for seed in 1..=200u64 {
        let mut units = vec![hero(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "玄雷")];
        for slot in 0..5u8 {
            let mut en = hero(&data, BattleSide::TeamB, slot, ClassId::Jishi, "敌众");
            en.stats.hp = 10_000;
            units.push(en);
        }
        let mut eng = BattleEngine::new(
            BattleInitState::new(seed, BattleContext::PvpWild { map_id: "M07".into() }, seed * 131, units),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_sky_thunder".into(), target: b0 }).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        let non_combo = res.events.iter().filter(|e| matches!(e, BattleEvent::DamageDealt { actor, is_magic_combo: false, .. } if *actor == a0)).count();
        assert_eq!(non_combo, 5);
        if res.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, is_magic_combo: true, .. } if *actor == a0)) {
            combo_triggers += 1;
        }
    }
    assert!(
        (14..=52).contains(&combo_triggers),
        "expected ~30/200 (15%) magic combos, got {combo_triggers}"
    );

    // 2. 风雷破盾 deals 2x damage to shielded targets
    let measure_breaker = |shield: u32| -> u32 {
        let mut xl = hero(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "玄雷");
        xl.stats.crit_pct = 0;
        let mut en = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "护盾靶");
        en.stats.hp = 10_000;
        en.initial_shield = shield;
        let mut e = BattleEngine::new(
            BattleInitState::new(77, BattleContext::PvpWild { map_id: "M07".into() }, 8888, vec![xl, en]),
            &data,
        )
        .unwrap();
        e.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_shield_breaker".into(), target: b0 }).unwrap();
        e.submit_command(b0, TurnCommand::Defend).unwrap();
        let res = e.resolve_turn(&data).unwrap();
        res.events
            .iter()
            .find_map(|ev| match ev {
                BattleEvent::DamageDealt { actor, amount, shield_absorbed, .. } if *actor == a0 => {
                    Some(*amount + *shield_absorbed)
                }
                _ => None,
            })
            .unwrap()
    };
    let no_shield_dmg = measure_breaker(0);
    let with_shield_dmg = measure_breaker(300);
    assert!(
        with_shield_dmg as f32 > no_shield_dmg as f32 * 1.85,
        "shield breaker must double dmg: no_shield={no_shield_dmg}, with_shield={with_shield_dmg}"
    );

    // 3. 赤阳业莲 (burn + EndOfTurn DoT), 雷霆震魂 (3 targets + MP/rage drain),
    //    焚天业火 (3 targets + mdef_down), 聚灵归元 (matk_crit_up 2 future turns)
    let mut units = vec![hero(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "玄雷")];
    for slot in 0..3u8 {
        let mut en = hero(&data, BattleSide::TeamB, slot, ClassId::Jishi, "敌方");
        en.stats.hp = 20_000;
        en.initial_rage = 80;
        units.push(en);
    }
    let mut eng = BattleEngine::new(
        BattleInitState::new(88, BattleContext::PvpWild { map_id: "M07".into() }, 777, units),
        &data,
    )
    .unwrap();

    // 赤阳业莲
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_chiyang_lotus".into(), target: b0 }).unwrap();
    let r_burn = eng.resolve_turn(&data).unwrap();
    assert!(r_burn.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { status_key, .. } if status_key == "burn")));
    // EndOfTurn burn DoT also ticked as self-attributed DamageDealt on B0
    assert!(r_burn.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, .. } if *actor == b0 && *target == b0)));

    // 雷霆震魂
    let mp_before = eng.unit(b0).unwrap().mp;
    let rage_before = eng.unit(b0).unwrap().rage;
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_mana_drain_bolt".into(), target: b0 }).unwrap();
    let r_drain = eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(b0).unwrap().mp < mp_before);
    assert!(r_drain.events.iter().any(|e| matches!(e, BattleEvent::RageChanged { target, delta } if *target == b0 && *delta < 0)));
    let _ = rage_before;

    // 焚天业火
    let mdef_before = eng.unit(b0).unwrap().effective_mdef();
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_karma_flame".into(), target: b0 }).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(b0).unwrap().effective_mdef() < mdef_before * 0.90);

    // 聚灵归元
    let matk_before = eng.unit(a0).unwrap().effective_matk();
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_spirit_focus".into(), target: a0 }).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(a0).unwrap().effective_matk() > matk_before * 1.20);
}

#[test]
fn jishi_all_six_skills_passive_antiheal_and_revive_interaction() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let a2 = uref(BattleSide::TeamA, 2);
    let a3 = uref(BattleSide::TeamA, 3);
    let b0 = uref(BattleSide::TeamB, 0);

    let js = hero(&data, BattleSide::TeamA, 0, ClassId::Jishi, "济世");
    let mut ally1 = hero(&data, BattleSide::TeamA, 1, ClassId::Tianjian, "伤员甲");
    ally1.stats.hp = 10_000;
    ally1.initial_hp = Some(1_000);
    let mut ally2 = hero(&data, BattleSide::TeamA, 2, ClassId::Xuanlei, "重伤乙");
    ally2.stats.hp = 10_000;
    ally2.initial_hp = Some(1_000);
    ally2.initial_statuses.push(StatusEffect::new("anti_heal", 2, 0));
    let mut ally3 = hero(&data, BattleSide::TeamA, 3, ClassId::Lingxu, "倒地丙");
    ally3.initial_hp = Some(0);
    ally3.initial_statuses.push(StatusEffect::new("anti_heal", 2, 0));

    let en = hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "木桩");
    let mut eng = BattleEngine::new(
        BattleInitState::new(
            99,
            BattleContext::PvpWild { map_id: "M08".into() },
            909,
            vec![js, ally1, ally2, ally3, en],
        ),
        &data,
    )
    .unwrap();

    // 1. 春风化雨: heals allies; anti_heal target receives strictly ~30% (-70%) of healthy target's heal!
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_spring_rain".into(), target: a1 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let r_heal = eng.resolve_turn(&data).unwrap();
    let h1 = r_heal.events.iter().find_map(|e| match e {
        BattleEvent::Healed { target, amount, .. } if *target == a1 => Some(*amount),
        _ => None,
    }).unwrap();
    let h2 = r_heal.events.iter().find_map(|e| match e {
        BattleEvent::Healed { target, amount, .. } if *target == a2 => Some(*amount),
        _ => None,
    }).unwrap();
    assert!(h1 > 700, "jishi +10% passive spring rain heal should be substantial: {h1}");
    assert!(
        (h2 as f32 / h1 as f32 - 0.30).abs() < 0.03,
        "anti_heal must cut direct heal by 70%: h1={h1}, h2={h2}"
    );

    // 2. 玄元甘露: revives fallen ally3 (with anti_heal cutting revive HP by 70% and resetting 3-turn anti_heal!)
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_revive_dew".into(), target: a3 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let r_rev = eng.resolve_turn(&data).unwrap();
    let rev_hp_wounded = r_rev.events.iter().find_map(|e| match e {
        BattleEvent::Revived { target, hp_restored, .. } if *target == a3 => Some(*hp_restored),
        _ => None,
    }).unwrap();
    assert!(eng.unit(a3).unwrap().alive);
    // Revive applies/resets 3-turn anti_heal (ticks 3 -> 2 at EOT of revive turn), non-stacking!
    let ah_entries: Vec<_> = eng.unit(a3).unwrap().statuses.iter().filter(|s| s.key == "anti_heal").collect();
    assert_eq!(ah_entries.len(), 1, "revive anti_heal must not stack");
    assert_eq!(ah_entries[0].remaining_turns, 2, "3-turn revive anti_heal ticks to 2 at EOT");
    // Compare against clean revive (wounded corpse gets 30% of clean revive HP)
    eng.unit_mut(a3).unwrap().alive = false;
    eng.unit_mut(a3).unwrap().hp = 0;
    eng.unit_mut(a3).unwrap().statuses.clear();
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_revive_dew".into(), target: a3 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let r_rev_clean = eng.resolve_turn(&data).unwrap();
    let rev_hp_clean = r_rev_clean.events.iter().find_map(|e| match e {
        BattleEvent::Revived { target, hp_restored, .. } if *target == a3 => Some(*hp_restored),
        _ => None,
    }).unwrap();
    assert!(
        (rev_hp_wounded as f32 / rev_hp_clean as f32 - 0.30).abs() < 0.03,
        "anti_heal corpse penalty must cut revive HP by 70%: wounded={rev_hp_wounded}, clean={rev_hp_clean}"
    );
    assert!(
        eng.unit(a3).unwrap().statuses.iter().any(|s| s.key == "anti_heal" && s.remaining_turns == 2),
        "clean revive must also apply 3-turn anti_heal"
    );

    // 3. 圣手护心: big heal + absorbing shield
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_shield_heal".into(), target: a1 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(a3, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(a1).unwrap().shield > 500);

    // 4. 青莲净世: cleanses BOTH seals and debuffs on 2 allies + preserves positive buffs + micro-heal
    eng.unit_mut(a1).unwrap().statuses.push(StatusEffect::new("seal_both", 2, 0));
    eng.unit_mut(a1).unwrap().statuses.push(StatusEffect::new("burn", 2, 100));
    eng.unit_mut(a1).unwrap().statuses.push(StatusEffect::new("patk_pdef_up", 4, 15));
    eng.unit_mut(a2).unwrap().statuses.push(StatusEffect::new("chaos", 2, 0));
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_lotus_cleanse".into(), target: a1 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(a3, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(!eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == "seal_both" || s.key == "burn"));
    assert!(eng.unit(a1).unwrap().statuses.iter().any(|s| s.key == "patk_pdef_up"));
    assert!(!eng.unit(a2).unwrap().statuses.iter().any(|s| s.key == "chaos"));

    // 5. 磐石护道印 & 玄灵启明阵: 4-ally buffs raise PATK/PDEF and MATK/MDEF
    let patk_before = eng.unit(a2).unwrap().effective_patk();
    let matk_before = eng.unit(a2).unwrap().effective_matk();
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_panshi_buff".into(), target: a0 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(a3, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(a2).unwrap().effective_patk() > patk_before * 1.12);

    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_qiming_buff".into(), target: a0 }).unwrap();
    eng.submit_command(a1, TurnCommand::Defend).unwrap();
    eng.submit_command(a2, TurnCommand::Defend).unwrap();
    eng.submit_command(a3, TurnCommand::Defend).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert!(eng.unit(a2).unwrap().effective_matk() > matk_before * 1.12);
}
