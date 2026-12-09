use game_core::{
    compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit, SkillBuild,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, GameErrorCode, TalentAllocation, TurnCommand, UnitRef,
};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn alloc(id: &str, rank: u8) -> TalentAllocation {
    TalentAllocation {
        talent_id: id.into(),
        rank,
    }
}

fn hero_with_build(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    cid: ClassId,
    name: &str,
    build: SkillBuild,
) -> BattleUnitInit {
    let stats = compute_character_base_stats(data, cid).unwrap();
    let cls = data.class(cid).unwrap();
    BattleUnitInit::hero(uref(side, slot), name, cid, cls.hero_asset_id.clone(), stats)
        .with_build(build)
}

#[test]
fn skill_build_enforces_budget_max_rank_class_ownership_and_mutual_exclusion() {
    let data = GameData::load_embedded().unwrap();

    // Exceeding 6-point budget rejected
    let err = SkillBuild::validate_and_create(
        &data,
        ClassId::Tianjian,
        &[alloc("tj_single_focus", 3), alloc("tj_aoe_focus", 3), alloc("tj_guard_mastery", 1)],
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::InvalidTalentAllocation);

    // Exceeding node max_rank rejected
    let err = SkillBuild::validate_and_create(
        &data,
        ClassId::Tianjian,
        &[alloc("tj_execute_fury", 3)],
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::InvalidTalentAllocation);

    // Cross-class talent rejected
    let err = SkillBuild::validate_and_create(
        &data,
        ClassId::Jishi,
        &[alloc("lx_seal_medicine", 1)],
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::InvalidTalentAllocation);

    // Mutually exclusive forks MUST be rejected (医生物理免伤 vs 法术面伤; 封系禁器 vs 断药)
    let err = SkillBuild::validate_and_create(
        &data,
        ClassId::Jishi,
        &[alloc("js_phys_immune_ward", 1), alloc("js_magic_aoe_wrath", 1)],
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::InvalidTalentAllocation);

    let err = SkillBuild::validate_and_create(
        &data,
        ClassId::Lingxu,
        &[alloc("lx_seal_artifact", 1), alloc("lx_seal_medicine", 1)],
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::InvalidTalentAllocation);

    // Base build has 6 core skills only; branch skills locked until talent invested
    let base_js = SkillBuild::base_only(ClassId::Jishi);
    let base_skills = base_js.unlocked_skills(&data).unwrap();
    assert_eq!(base_skills.len(), 6);
    assert!(!base_skills.contains(&"jishi_phys_ward".to_string()));
    assert!(!base_skills.contains(&"jishi_lotus_wrath".to_string()));

    let ward_js = SkillBuild::validate_and_create(
        &data,
        ClassId::Jishi,
        &[alloc("js_phys_immune_ward", 2), alloc("js_single_heal", 3)],
    )
    .unwrap();
    assert_eq!(ward_js.points_spent(), 5);
    assert_eq!(ward_js.points_remaining(&data), 1);
    let ward_skills = ward_js.unlocked_skills(&data).unwrap();
    assert!(ward_skills.contains(&"jishi_phys_ward".to_string()));
    assert!(!ward_skills.contains(&"jishi_lotus_wrath".to_string()));
}

#[test]
fn tianjian_routes_differentiate_single_target_vs_aoe_vs_phys_immune_guard() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. Single-target route vs base rank 1 on 破空孤星
    let measure_pierce = |build: SkillBuild| -> u32 {
        let mut tj = hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "剑", build);
        tj.stats.crit_pct = 0;
        let mut tgt = hero_with_build(
            &data,
            BattleSide::TeamB,
            0,
            ClassId::Jishi,
            "靶",
            SkillBuild::base_only(ClassId::Jishi),
        );
        tgt.stats.hp = 10_000;
        tgt.initial_hp = Some(3_000); // 30% HP -> triggers 孤剑摄魂 execute bonus too!
        let mut eng = BattleEngine::new(
            BattleInitState::new(1, BattleContext::PvpWild { map_id: "M06".into() }, 77, vec![tj, tgt]),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_pierce_star".into(), target: b0 }).unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        res.events
            .iter()
            .find_map(|e| match e {
                BattleEvent::DamageDealt { actor, amount, .. } if *actor == a0 => Some(*amount),
                _ => None,
            })
            .unwrap()
    };

    let base_dmg = measure_pierce(SkillBuild::base_only(ClassId::Tianjian));
    let single_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Tianjian,
        &[alloc("tj_single_focus", 3), alloc("tj_execute_fury", 2)],
    )
    .unwrap();
    let single_dmg = measure_pierce(single_build);
    assert!(
        single_dmg as f32 > base_dmg as f32 * 1.45,
        "single-target build must dramatically out-damage base: base={base_dmg}, single={single_dmg}"
    );

    // 2. AoE route: 万剑归霜 (rank 3) + 寒锋裂甲 (rank 2) hits 5 targets (vs 4) & applies pdef_down!
    let aoe_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Tianjian,
        &[alloc("tj_aoe_focus", 3), alloc("tj_aoe_shred", 2)],
    )
    .unwrap();
    let mut units = vec![hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "面伤剑", aoe_build)];
    for slot in 0..5u8 {
        let mut en = hero_with_build(
            &data,
            BattleSide::TeamB,
            slot,
            ClassId::Xuanlei,
            "敌众",
            SkillBuild::base_only(ClassId::Xuanlei),
        );
        en.stats.hp = 10_000;
        units.push(en);
    }
    let mut eng_aoe = BattleEngine::new(
        BattleInitState::new(2, BattleContext::PvpWild { map_id: "M06".into() }, 88, units),
        &data,
    )
    .unwrap();
    eng_aoe.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_frost_blades".into(), target: b0 }).unwrap();
    let r_aoe = eng_aoe.resolve_turn(&data).unwrap();
    let hits = r_aoe.events.iter().filter(|e| matches!(e, BattleEvent::DamageDealt { actor, .. } if *actor == a0)).count();
    assert_eq!(hits, 5, "tj_aoe_focus >= 2 must expand 千刃飞霜 to 5 targets");
    assert!(eng_aoe.unit(b0).unwrap().statuses.iter().any(|s| s.key == "pdef_down" && s.value == 16));

    // 3. Guard route (tj_guard_mastery = 2): 剑心护体 grants 1-turn phys_immune (0 dmg taken + retaliates!)
    let guard_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Tianjian,
        &[alloc("tj_guard_mastery", 2)],
    )
    .unwrap();
    let mut tj_g = hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "御剑", guard_build);
    tj_g.stats.spd = 600;
    let mut attacker = hero_with_build(
        &data,
        BattleSide::TeamB,
        0,
        ClassId::Tianjian,
        "攻敌",
        SkillBuild::base_only(ClassId::Tianjian),
    );
    attacker.stats.spd = 400;
    let mut eng_g = BattleEngine::new(
        BattleInitState::new(3, BattleContext::PvpWild { map_id: "M06".into() }, 99, vec![tj_g, attacker]),
        &data,
    )
    .unwrap();
    let hp_before = eng_g.unit(a0).unwrap().hp;
    eng_g.submit_command(a0, TurnCommand::UseSkill { skill_id: "tianjian_counter_guard".into(), target: a0 }).unwrap();
    eng_g.submit_command(b0, TurnCommand::UseSkill { skill_id: "tianjian_triple_slash".into(), target: a0 }).unwrap();
    let rg = eng_g.resolve_turn(&data).unwrap();
    assert_eq!(eng_g.unit(a0).unwrap().hp, hp_before, "phys_immune must negate all physical damage");
    assert!(rg.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == a0 && *target == b0 && *amount > 0)));
}

#[test]
fn jishi_routes_choose_single_vs_group_heal_and_phys_immune_buff_vs_magic_aoe() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a1 = uref(BattleSide::TeamA, 1);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. Base Jishi CANNOT cast branch-unlocked skills without investing points
    let mut eng_locked = BattleEngine::new(
        BattleInitState::new(
            10,
            BattleContext::PvpWild { map_id: "M08".into() },
            10,
            vec![
                hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Jishi, "白板医", SkillBuild::base_only(ClassId::Jishi)),
                hero_with_build(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "敌剑", SkillBuild::base_only(ClassId::Tianjian)),
            ],
        ),
        &data,
    )
    .unwrap();
    eng_locked.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_phys_ward".into(), target: a0 }).unwrap();
    let r_lock = eng_locked.resolve_turn(&data).unwrap();
    assert!(r_lock.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { reason, .. } if reason == "talent_not_unlocked:js_phys_immune_ward"
    )));

    // 2. Route A: 1-turn Physical Immunity Buff (磐岳御兵盾, rank 2 protects 2 allies!) + Single Heal
    let ward_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Jishi,
        &[alloc("js_phys_immune_ward", 2), alloc("js_single_heal", 3)],
    )
    .unwrap();
    let mut js_ward = hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Jishi, "免伤医", ward_build);
    js_ward.stats.spd = 700;
    let mut ally = hero_with_build(&data, BattleSide::TeamA, 1, ClassId::Xuanlei, "脆皮法", SkillBuild::base_only(ClassId::Xuanlei));
    ally.initial_hp = Some(1500);
    let mut enemy_tj = hero_with_build(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "点杀剑", SkillBuild::base_only(ClassId::Tianjian));
    enemy_tj.stats.spd = 400;
    enemy_tj.stats.patk = 1800;

    let mut eng_w = BattleEngine::new(
        BattleInitState::new(11, BattleContext::PvpWild { map_id: "M08".into() }, 11, vec![js_ward, ally, enemy_tj]),
        &data,
    )
    .unwrap();
    eng_w.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_phys_ward".into(), target: a1 }).unwrap();
    eng_w.submit_command(a1, TurnCommand::Defend).unwrap();
    eng_w.submit_command(b0, TurnCommand::UseSkill { skill_id: "tianjian_triple_slash".into(), target: a1 }).unwrap();
    eng_w.resolve_turn(&data).unwrap();
    // Ally took ZERO damage from 1800-PATK triple slash, and phys_immune expired at end of turn!
    assert_eq!(eng_w.unit(a1).unwrap().hp, 1500);
    assert!(!eng_w.unit(a1).unwrap().statuses.iter().any(|s| s.key == "phys_immune"));

    // 3. Route B: Magic AoE Wrath (青莲业浪, rank 2 hits 4 enemies!) + Group Heal (5 allies on 春风化雨!)
    let wrath_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Jishi,
        &[alloc("js_magic_aoe_wrath", 2), alloc("js_group_heal", 3)],
    )
    .unwrap();
    let mut units = vec![hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Jishi, "法伤医", wrath_build)];
    units[0].stats.hp = 20_000;
    for slot in 1..5u8 {
        let mut al = hero_with_build(&data, BattleSide::TeamA, slot, ClassId::Tianjian, "队友", SkillBuild::base_only(ClassId::Tianjian));
        al.stats.hp = 10_000;
        al.initial_hp = Some(3_000);
        units.push(al);
    }
    for slot in 0..5u8 {
        let mut en = hero_with_build(&data, BattleSide::TeamB, slot, ClassId::Jishi, "敌方", SkillBuild::base_only(ClassId::Jishi));
        en.stats.hp = 10_000;
        units.push(en);
    }
    let mut eng_m = BattleEngine::new(
        BattleInitState::new(12, BattleContext::PvpWild { map_id: "M08".into() }, 12, units),
        &data,
    )
    .unwrap();
    // Cast 青莲业浪 -> hits 4 enemies with magic AoE!
    eng_m.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_lotus_wrath".into(), target: b0 }).unwrap();
    let rm = eng_m.resolve_turn(&data).unwrap();
    let magic_hits = rm.events.iter().filter(|e| matches!(e, BattleEvent::DamageDealt { actor, amount, .. } if *actor == a0 && *amount > 0)).count();
    assert_eq!(magic_hits, 4, "js_magic_aoe_wrath rank 2 must hit 4 enemies");

    // Cast 春风化雨 -> js_group_heal >= 2 expands heal targets to all 5 allies!
    eng_m.submit_command(a0, TurnCommand::UseSkill { skill_id: "jishi_spring_rain".into(), target: a0 }).unwrap();
    let rh = eng_m.resolve_turn(&data).unwrap();
    let healed_allies = rh.events.iter().filter(|e| matches!(e, BattleEvent::Healed { actor, .. } if *actor == a0)).count();
    assert_eq!(healed_allies, 5, "js_group_heal >= 2 must expand 春风化雨 to 5 allies");
}

#[test]
fn lingxu_routes_choose_seal_artifact_vs_seal_medicine() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);
    let b1 = uref(BattleSide::TeamB, 1);

    // 1. Artifact-seal route (禁器玄篆 rank 2): blocks enemy UseArtifact with "sealed_artifact"
    let art_seal_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Lingxu,
        &[alloc("lx_seal_artifact", 2), alloc("lx_speed_mastery", 3)],
    )
    .unwrap();
    let mut blocked_artifact = false;
    for seed in 1..=20u64 {
        let mut lx = hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "禁器灵虚", art_seal_build.clone());
        lx.stats.spd = 900;
        lx.stats.seal_hit_pct = 30;
        let en = hero_with_build(&data, BattleSide::TeamB, 0, ClassId::Jishi, "法器敌", SkillBuild::base_only(ClassId::Jishi));
        let mut eng = BattleEngine::new(
            BattleInitState::new(seed, BattleContext::PvpWild { map_id: "M09".into() }, seed, vec![lx, en]),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_fengshen_seal".into(), target: b0 }).unwrap();
        eng.submit_command(b0, TurnCommand::UseArtifact { artifact_slot: 0, target: b0 }).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        if res.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { status_key, resisted: false, .. } if status_key == "seal_artifact")) {
            assert!(res.events.iter().any(|e| matches!(e, BattleEvent::ActionSkipped { actor, reason } if *actor == b0 && reason == "sealed_artifact")));
            blocked_artifact = true;
            break;
        }
    }
    assert!(blocked_artifact);

    // 2. Medicine-seal route (断药玄篆 rank 2): blocks ANY medicine fed to sealed target (even by teammate!)
    let med_seal_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Lingxu,
        &[alloc("lx_seal_medicine", 2), alloc("lx_speed_mastery", 3)],
    )
    .unwrap();
    let mut blocked_medicine = false;
    for seed in 1..=20u64 {
        let mut lx = hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "断药灵虚", med_seal_build.clone());
        lx.stats.spd = 900;
        lx.stats.seal_hit_pct = 30;
        let mut en0 = hero_with_build(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "断药靶", SkillBuild::base_only(ClassId::Tianjian));
        en0.initial_hp = Some(1000);
        let en1 = hero_with_build(&data, BattleSide::TeamB, 1, ClassId::Jishi, "喂药队友", SkillBuild::base_only(ClassId::Jishi));
        let mut eng = BattleEngine::new(
            BattleInitState::new(100 + seed, BattleContext::PvpWild { map_id: "M09".into() }, seed + 500, vec![lx, en0, en1]),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "lingxu_fengshen_seal".into(), target: b0 }).unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        eng.submit_command(b1, TurnCommand::UseMedicine { medicine_id: "med_heal_a".into(), target: b0 }).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        if res.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { status_key, resisted: false, .. } if status_key == "seal_medicine")) {
            assert!(res.events.iter().any(|e| matches!(e, BattleEvent::ActionSkipped { actor, reason } if *actor == b1 && reason == "sealed_medicine")));
            assert_eq!(eng.unit(b0).unwrap().hp, 1000); // Medicine completely blocked!
            blocked_medicine = true;
            break;
        }
    }
    assert!(blocked_medicine);
}

#[test]
fn xuanlei_routes_differentiate_aoe_mana_burn_vs_single_burst_and_magic_immune() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);

    // 1. Magic ward route (xl_magic_ward = 2): 聚灵归元 grants 1-turn magic_immune (0 magic damage taken!)
    let ward_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Xuanlei,
        &[alloc("xl_single_burst", 3), alloc("xl_magic_ward", 2)],
    )
    .unwrap();
    let mut xl = hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "玄雷护身", ward_build);
    xl.stats.spd = 700;
    let mut enemy_xl = hero_with_build(&data, BattleSide::TeamB, 0, ClassId::Xuanlei, "敌法", SkillBuild::base_only(ClassId::Xuanlei));
    enemy_xl.stats.spd = 300;
    let mut eng = BattleEngine::new(
        BattleInitState::new(30, BattleContext::PvpWild { map_id: "M07".into() }, 30, vec![xl, enemy_xl]),
        &data,
    )
    .unwrap();
    let hp_before = eng.unit(a0).unwrap().hp;
    eng.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_spirit_focus".into(), target: a0 }).unwrap();
    eng.submit_command(b0, TurnCommand::UseSkill { skill_id: "xuanlei_chiyang_lotus".into(), target: a0 }).unwrap();
    eng.resolve_turn(&data).unwrap();
    assert_eq!(eng.unit(a0).unwrap().hp, hp_before, "xl_magic_ward rank 2 must negate magic damage on charge turn");

    // 2. AoE route (xl_aoe_focus = 3): 焚天业火 hits 4 enemies (up from 3)!
    let aoe_build = SkillBuild::validate_and_create(
        &data,
        ClassId::Xuanlei,
        &[alloc("xl_aoe_focus", 3), alloc("xl_mana_burn", 2)],
    )
    .unwrap();
    let mut units = vec![hero_with_build(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "雷海法", aoe_build)];
    for slot in 0..5u8 {
        let mut en = hero_with_build(&data, BattleSide::TeamB, slot, ClassId::Jishi, "敌众", SkillBuild::base_only(ClassId::Jishi));
        en.stats.hp = 10_000;
        units.push(en);
    }
    let mut eng_aoe = BattleEngine::new(
        BattleInitState::new(31, BattleContext::PvpWild { map_id: "M07".into() }, 31, units),
        &data,
    )
    .unwrap();
    eng_aoe.submit_command(a0, TurnCommand::UseSkill { skill_id: "xuanlei_karma_flame".into(), target: b0 }).unwrap();
    let res = eng_aoe.resolve_turn(&data).unwrap();
    let non_combo_hits = res.events.iter().filter(|e| matches!(e, BattleEvent::DamageDealt { actor, is_magic_combo: false, .. } if *actor == a0)).count();
    assert_eq!(non_combo_hits, 4, "xl_aoe_focus >= 2 must expand 焚天业火 to 4 targets");
}
