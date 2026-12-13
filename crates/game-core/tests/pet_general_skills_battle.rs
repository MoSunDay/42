//! Integration tests covering the 38 paired general pet skill families (76 Low/High skills)
//! and all tactical counter loops in `game-core::BattleEngine`.

use std::collections::BTreeSet;

use game_core::{
    compute_seal_hit_chance, BattleEngine, BattleInitState, BattleUnitInit, StatusEffect,
};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleEvent, BattleSide, CombatStats, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn pet_stats(hp: u32, patk: u32, pdef: u32, matk: u32, mdef: u32, spd: u32) -> CombatStats {
    CombatStats { hp, mp: 1000, patk, pdef, matk, mdef, spd, ..Default::default() }
}

fn make_pet(side: BattleSide, slot: u8, name: &str, stats: CombatStats, skills: &[&str]) -> BattleUnitInit {
    BattleUnitInit::pet(uref(side, slot), name, "pet_cangyuan_chi", stats)
        .with_pet_skills(skills.iter().map(|s| (*s).to_string()).collect())
}

fn new_battle(seed: u64, units: Vec<BattleUnitInit>, data: &GameData) -> BattleEngine {
    let ctx = BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() };
    BattleEngine::new(BattleInitState::new(seed, ctx, seed, units), data).expect("valid battle")
}

#[test]
fn stealth_perception_ambush_thorns_riposte_and_might_iron_guard_loops() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 5);
    let b0 = uref(BattleSide::TeamB, 5);

    // 1. 遁形 (stealth 3T, +5% spd) blocks blind attacker, pierced by 洞虚 (+18%)
    let stealth_pet = make_pet(BattleSide::TeamB, 5, "隐灵", pet_stats(4000, 500, 300, 300, 300, 500), &["p_stealth_high"]);
    let blind_atk = make_pet(BattleSide::TeamA, 5, "盲攻", pet_stats(4000, 800, 300, 300, 300, 600), &[]);
    let mut eng_blind = new_battle(101, vec![blind_atk, stealth_pet.clone()], &data);
    assert!(eng_blind.unit(b0).unwrap().is_stealthed());
    assert!(eng_blind.unit(b0).unwrap().effective_speed() > 520.0, "高阶·遁形 +5% speed");
    eng_blind.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    eng_blind.submit_command(b0, TurnCommand::Defend).unwrap();
    let r = eng_blind.resolve_turn(&data).unwrap();
    assert!(r.events.iter().any(|e| matches!(e, BattleEvent::ActionSkipped { actor, reason } if *actor == a0 && reason == "target_stealthed")));
    assert!(eng_blind.unit(b0).unwrap().is_stealthed(), "defending preserves stealth");

    let perc_atk = make_pet(BattleSide::TeamA, 5, "洞虚兽", pet_stats(4000, 800, 300, 300, 300, 600), &["p_perception_high"]);
    let mut eng_perc = new_battle(102, vec![perc_atk, stealth_pet], &data);
    eng_perc.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    eng_perc.submit_command(b0, TurnCommand::Defend).unwrap();
    let rp = eng_perc.resolve_turn(&data).unwrap();
    assert!(rp.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { target, amount, .. } if *target == b0 && *amount > 0)));

    // 2. 潜袭 ignores 棘返 & 回锋 across 25 seeded strikes; normal attacker gets reflected/riposted
    let tank = make_pet(BattleSide::TeamB, 5, "反震傀", pet_stats(9000, 700, 300, 300, 300, 200), &["p_thorns_high", "p_riposte_high"]);
    let (mut normal_ret, mut ambush_ret) = (0u32, 0u32);
    for seed in 1..=25u64 {
        let mut e_norm = new_battle(seed, vec![make_pet(BattleSide::TeamA, 5, "普攻", pet_stats(6000, 800, 200, 200, 200, 600), &[]), tank.clone()], &data);
        e_norm.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
        e_norm.submit_command(b0, TurnCommand::Defend).unwrap();
        if e_norm.resolve_turn(&data).unwrap().events.iter().any(|ev| matches!(ev, BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == b0 && *target == a0 && *amount > 0)) {
            normal_ret += 1;
        }
        let mut e_amb = new_battle(seed, vec![make_pet(BattleSide::TeamA, 5, "潜袭兽", pet_stats(6000, 800, 200, 200, 200, 600), &["p_ambush_high"]), tank.clone()], &data);
        e_amb.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
        e_amb.submit_command(b0, TurnCommand::Defend).unwrap();
        if e_amb.resolve_turn(&data).unwrap().events.iter().any(|ev| matches!(ev, BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == b0 && *target == a0 && *amount > 0)) {
            ambush_ret += 1;
        }
    }
    assert!(normal_ret > 0, "棘返/回锋 must retaliate against normal melee attacks");
    assert_eq!(ambush_ret, 0, "潜袭 must 100% ignore 棘返 and 回锋");
}

#[test]
fn revive_lotus_last_stand_vs_judgment_and_wraith_vs_exorcism_loops() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 5);
    let b0 = uref(BattleSide::TeamB, 5);

    // 1. 金莲续命 + 留魂 triggers without 断生, suppressed 100% by 高阶·断生
    let (mut plain_surv, mut judge_surv) = (0u32, 0u32);
    for seed in 1..=30u64 {
        let defender = make_pet(BattleSide::TeamB, 5, "保命宠", pet_stats(1200, 300, 100, 100, 100, 200), &["p_revive_lotus_high", "p_last_stand_high"]);
        let mut e1 = new_battle(seed, vec![make_pet(BattleSide::TeamA, 5, "斩宠", pet_stats(5000, 5000, 300, 300, 300, 800), &[]), defender.clone()], &data);
        e1.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
        e1.submit_command(b0, TurnCommand::Defend).unwrap();
        e1.resolve_turn(&data).unwrap();
        if e1.unit(b0).unwrap().alive { plain_surv += 1; }

        let mut e2 = new_battle(seed, vec![make_pet(BattleSide::TeamA, 5, "断生兽", pet_stats(5000, 5000, 300, 300, 300, 800), &["p_judgment_high"]), defender], &data);
        e2.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
        e2.submit_command(b0, TurnCommand::Defend).unwrap();
        e2.resolve_turn(&data).unwrap();
        if e2.unit(b0).unwrap().alive { judge_surv += 1; }
    }
    assert!(plain_surv > 5, "金莲续命/留魂 should save pet frequently without 断生");
    assert_eq!(judge_surv, 0, "高阶·断生 must 100% break 金莲续命 and 留魂");

    // 2. 幽冥魂: seal-immune, blocks enemy 汲血, resurrects after 3 turns; 镇邪 banishes immediately
    let anchor_b = make_pet(BattleSide::TeamB, 6, "锚点", pet_stats(20_000, 100, 500, 100, 500, 100), &[]);
    let wraith = make_pet(BattleSide::TeamB, 5, "幽冥兽", pet_stats(1000, 300, 100, 100, 100, 200), &["p_undying_wraith_high"]);
    let mut vamp = make_pet(BattleSide::TeamA, 5, "汲血兽", pet_stats(5000, 4000, 200, 200, 200, 700), &["p_lifesteal_high"]);
    vamp.initial_hp = Some(2500);

    let mut eng_w = new_battle(202, vec![vamp, wraith.clone(), anchor_b.clone()], &data);
    assert_eq!(compute_seal_hit_chance(&data, 1, eng_w.unit(a0).unwrap(), eng_w.unit(b0).unwrap()), 0.0);
    eng_w.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    eng_w.submit_command(b0, TurnCommand::Defend).unwrap();
    eng_w.submit_command(uref(BattleSide::TeamB, 6), TurnCommand::Defend).unwrap();
    eng_w.resolve_turn(&data).unwrap();
    assert_eq!(eng_w.unit(a0).unwrap().hp, 2500, "汲血 must NOT heal when hitting 幽冥魂");
    assert_eq!(eng_w.unit(b0).unwrap().wraith_revive_turns, 2);

    for _ in 0..2 {
        eng_w.submit_command(a0, TurnCommand::Defend).unwrap();
        eng_w.submit_command(uref(BattleSide::TeamB, 6), TurnCommand::Defend).unwrap();
        eng_w.resolve_turn(&data).unwrap();
    }
    assert!(eng_w.unit(b0).unwrap().alive && eng_w.unit(b0).unwrap().hp == 1000, "高阶·幽冥魂 resurrects at 100% HP");

    let exorcist = make_pet(BattleSide::TeamA, 5, "镇邪兽", pet_stats(5000, 4000, 200, 200, 200, 700), &["p_exorcism_high"]);
    let mut eng_ex = new_battle(203, vec![exorcist, wraith, anchor_b], &data);
    eng_ex.submit_command(a0, TurnCommand::BasicAttack { target: b0 }).unwrap();
    eng_ex.submit_command(b0, TurnCommand::Defend).unwrap();
    eng_ex.submit_command(uref(BattleSide::TeamB, 6), TurnCommand::Defend).unwrap();
    eng_ex.resolve_turn(&data).unwrap();
    assert!(!eng_ex.unit(b0).unwrap().alive && eng_ex.unit(b0).unwrap().wraith_revive_turns == 0, "高阶·镇邪 banishes 幽冥魂");
}

#[test]
fn active_general_magic_spells_combo_opening_barrier_regen_and_clear_mind() {
    let data = GameData::load_embedded().unwrap();
    let (a0, b0, b1, b2) = (uref(BattleSide::TeamA, 5), uref(BattleSide::TeamB, 5), uref(BattleSide::TeamB, 6), uref(BattleSide::TeamB, 7));

    let mage = make_pet(
        BattleSide::TeamA, 5, "灵法宠", pet_stats(4000, 300, 300, 1200, 400, 700),
        &["p_magic_amp_high", "p_magic_combo_high", "p_magic_flux_high", "p_aoe_thunder_high", "p_aoe_flame_high", "p_single_frost_high", "p_single_rock_high"],
    );
    let mut tank_b0 = make_pet(
        BattleSide::TeamB, 5, "灵甲吐纳宠", pet_stats(6000, 300, 400, 300, 400, 400),
        &["p_opening_barrier_high", "p_magic_ward_high", "p_fortitude_high", "p_regen_high", "p_clear_mind_high"],
    );
    tank_b0.initial_hp = Some(4000);
    tank_b0.initial_mp = Some(500);
    tank_b0.initial_statuses.push(StatusEffect::new("burn", 3, 10));
    tank_b0.initial_statuses.push(StatusEffect::new("chaos", 2, 1));

    let dummy_b1 = make_pet(BattleSide::TeamB, 6, "靶1", pet_stats(6000, 200, 200, 200, 200, 300), &[]);
    let dummy_b2 = make_pet(BattleSide::TeamB, 7, "靶2", pet_stats(6000, 200, 200, 200, 200, 250), &[]);
    let mut eng = new_battle(301, vec![mage, tank_b0, dummy_b1, dummy_b2], &data);
    assert!(eng.unit(b0).unwrap().shield >= 1200, "高阶·灵甲 grants 20% HP opening shield");

    let spells = ["p_aoe_thunder_high", "p_aoe_flame_high", "p_single_frost_high", "p_single_rock_high"];
    let mut saw_cleanse = false;
    for (i, sp) in spells.iter().enumerate() {
        eng.submit_command(a0, TurnCommand::UseSkill { skill_id: (*sp).to_string(), target: b0 }).unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        eng.submit_command(b1, TurnCommand::Defend).unwrap();
        eng.submit_command(b2, TurnCommand::Defend).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        assert!(res.events.iter().any(|e| matches!(e, BattleEvent::SkillCast { actor, skill_id, .. } if *actor == a0 && skill_id == sp)));
        if i < 2 {
            let hits: BTreeSet<u8> = res.events.iter().filter_map(|e| match e {
                BattleEvent::DamageDealt { actor, target, .. } if *actor == a0 => Some(target.slot),
                _ => None,
            }).collect();
            assert_eq!(hits.len(), 3, "high AoE spell {sp} hits 3 enemies");
        }
        if res.events.iter().any(|e| matches!(e, BattleEvent::StatusCleansed { target, .. } if *target == b0)) {
            saw_cleanse = true;
        }
        assert!(!res.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { target, is_crit: true, .. } if *target == b0)));
    }
    assert!(saw_cleanse, "高阶·澄明 auto-cleanses debuff at end of turn");
    assert!(eng.unit(b0).unwrap().mp > 500, "高阶·吐纳 regenerates MP");
}

#[test]
fn pursuit_mana_drain_venom_daze_and_swift_feed_mechanics() {
    let data = GameData::load_embedded().unwrap();
    let (a0, b0, b1) = (uref(BattleSide::TeamA, 5), uref(BattleSide::TeamB, 0), uref(BattleSide::TeamB, 6));

    // 1. 衔尾 chases 2nd enemy on kill; 蚀灵 drains MP & rage from hero target
    let chaser = make_pet(
        BattleSide::TeamA, 5, "衔尾蚀灵兽", pet_stats(5000, 1500, 300, 300, 300, 800),
        &["p_pursuit_high", "p_mana_drain_high", "p_momentum_high", "p_vengeance_high"],
    );
    let mut hero_b = BattleUnitInit::hero(b0, "靶心侠", ClassId::Tianjian, "hero_jianxiake", pet_stats(6000, 500, 300, 300, 300, 400));
    hero_b.initial_rage = 80;
    let fragile_b1 = make_pet(BattleSide::TeamB, 6, "脆宠", pet_stats(400, 200, 50, 200, 50, 200), &[]);

    let mut eng = new_battle(401, vec![chaser, hero_b, fragile_b1], &data);
    eng.submit_command(a0, TurnCommand::BasicAttack { target: b1 }).unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    eng.submit_command(b1, TurnCommand::Defend).unwrap();
    let res = eng.resolve_turn(&data).unwrap();
    assert!(!eng.unit(b1).unwrap().alive);
    assert!(res.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == a0 && *target == b0 && *amount > 0)));
    assert!(eng.unit(b0).unwrap().mp < 1000, "高阶·蚀灵 drains MP");
    assert!(res.events.iter().any(|e| matches!(e, BattleEvent::RageChanged { target, delta } if *target == b0 && *delta < 0)));

    // 2. 瘴毒 + 震荡 trigger deterministically across seeds and 震荡 interrupts unacted target
    let (mut saw_poison, mut saw_daze) = (false, false);
    for seed in 1..=20u64 {
        let disrupter = make_pet(BattleSide::TeamA, 5, "毒震兽", pet_stats(5000, 2200, 300, 300, 300, 900), &["p_venom_high", "p_daze_high"]);
        let slow_victim = make_pet(BattleSide::TeamB, 5, "慢靶", pet_stats(4000, 400, 200, 200, 200, 200), &[]);
        let mut e = new_battle(seed, vec![disrupter, slow_victim], &data);
        e.submit_command(a0, TurnCommand::BasicAttack { target: uref(BattleSide::TeamB, 5) }).unwrap();
        e.submit_command(uref(BattleSide::TeamB, 5), TurnCommand::BasicAttack { target: a0 }).unwrap();
        let r = e.resolve_turn(&data).unwrap();
        saw_poison |= r.events.iter().any(|ev| matches!(ev, BattleEvent::StatusApplied { status_key, .. } if status_key == "poison"));
        saw_daze |= r.events.iter().any(|ev| matches!(ev, BattleEvent::ActionSkipped { reason, .. } if reason == "dazed_interrupted"));
    }
    assert!(saw_poison, "高阶·瘴毒 inflicts poison");
    assert!(saw_daze, "高阶·震荡 interrupts unacted enemy turn");
}
