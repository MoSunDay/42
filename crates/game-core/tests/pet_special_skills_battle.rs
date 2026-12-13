//! Integration tests for all 10 Original Special Pet Skills (5 innate + 5 rare)
//! plus SHA-256 deterministic replay verification in `game-core::BattleEngine`.

use std::collections::BTreeSet;

use game_core::{
    replay_and_verify, BattleEngine, BattleInitState, BattleRecorder, BattleUnitInit, StatusEffect,
};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleEvent, BattleSide, CombatStats, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn stats(hp: u32, patk: u32, pdef: u32, matk: u32, mdef: u32, spd: u32, crit_pct: u16) -> CombatStats {
    CombatStats { hp, mp: 1200, patk, pdef, matk, mdef, spd, crit_pct, ..Default::default() }
}

fn pet(side: BattleSide, slot: u8, name: &str, st: CombatStats, skills: &[&str]) -> BattleUnitInit {
    BattleUnitInit::pet(uref(side, slot), name, "pet_cangyuan_chi", st)
        .with_pet_skills(skills.iter().map(|s| (*s).to_string()).collect())
}

fn new_battle(seed: u64, units: Vec<BattleUnitInit>, data: &GameData) -> BattleEngine {
    let ctx = BattleContext::GuildWar { war_epoch: 2, map_id: "M08".into() };
    BattleEngine::new(BattleInitState::new(seed, ctx, seed, units), data).expect("valid battle")
}

#[test]
fn five_innate_special_skills_resolve_with_exact_mechanics() {
    let data = GameData::load_embedded().unwrap();
    let (a0, a5, b0, b5, b6) = (
        uref(BattleSide::TeamA, 0), uref(BattleSide::TeamA, 5),
        uref(BattleSide::TeamB, 0), uref(BattleSide::TeamB, 5), uref(BattleSide::TeamB, 6),
    );

    // 1. 御风净灵 (`sp_gale_purify`): cleanses seals + debuffs, grants +10% spd 2T, preserves stealth!
    let mut hero_a = BattleUnitInit::hero(a0, "被封侠", ClassId::Tianjian, "hero_jianxiake", stats(5000, 800, 400, 300, 400, 500, 10));
    hero_a.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));
    hero_a.initial_statuses.push(StatusEffect::new("poison", 2, 100));
    let gale_pet = pet(BattleSide::TeamA, 5, "云灵", stats(3500, 300, 300, 300, 300, 700, 0), &["p_stealth_high", "sp_gale_purify"]);
    let dummy_b = pet(BattleSide::TeamB, 5, "敌靶", stats(6000, 300, 300, 300, 300, 200, 0), &[]);
    let mut eng1 = new_battle(501, vec![hero_a, gale_pet, dummy_b], &data);
    eng1.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_gale_purify".into(), target: a0 }).unwrap();
    eng1.submit_command(a0, TurnCommand::Defend).unwrap();
    eng1.submit_command(b5, TurnCommand::Defend).unwrap();
    let r1 = eng1.resolve_turn(&data).unwrap();
    assert!(eng1.unit(a5).unwrap().is_stealthed(), "御风净灵 must preserve stealth");
    assert!(r1.events.iter().any(|e| matches!(e, BattleEvent::StatusCleansed { target, removed_keys, .. } if *target == a0 && removed_keys.len() == 2)));
    assert!(r1.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { target, status_key, .. } if *target == a0 && status_key == "ally_spd_up")));

    // 2. 玄甲誓守 (`sp_bastion_oath`) + 墨玉共振 (`sp_jade_aegis`): shield + intercept -25% + 30% shield reflect
    let hero_fragile = BattleUnitInit::hero(a0, "脆皮法", ClassId::Xuanlei, "hero_leizhenzi", stats(4000, 300, 200, 900, 300, 400, 0));
    let guard_pet = pet(BattleSide::TeamA, 5, "玄甲龟", stats(6000, 400, 600, 300, 500, 800, 0), &["sp_bastion_oath", "sp_jade_aegis"]);
    let striker = pet(BattleSide::TeamB, 5, "猛攻兽", stats(5000, 1400, 300, 300, 300, 500, 0), &[]);
    let mut eng2 = new_battle(502, vec![hero_fragile, guard_pet, striker], &data);
    eng2.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_bastion_oath".into(), target: a0 }).unwrap();
    eng2.submit_command(a0, TurnCommand::Defend).unwrap();
    eng2.submit_command(b5, TurnCommand::BasicAttack { target: a0 }).unwrap();
    let r2 = eng2.resolve_turn(&data).unwrap();
    assert!(r2.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { target, protected_by: Some(p), .. } if *target == a0 && *p == a5)), "玄甲誓守 must auto-protect ally");

    // Next turn cast 墨玉共振 -> shield absorbs enemy strike, reflects 30% and debuffs attacker -10% dmg!
    eng2.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_jade_aegis".into(), target: a0 }).unwrap();
    eng2.submit_command(a0, TurnCommand::Defend).unwrap();
    eng2.submit_command(b5, TurnCommand::BasicAttack { target: a0 }).unwrap();
    let r2b = eng2.resolve_turn(&data).unwrap();
    assert!(r2b.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == a0 && *target == b5 && *amount > 0)), "墨玉共振 must reflect shield dmg");
    assert!(r2b.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { target, status_key, .. } if *target == b5 && status_key == "enemy_dmg_down")));

    // 3. 九尾灵焰 (`sp_ninefold_flare`): hits 3 enemies including stealthed unit
    let fox = pet(BattleSide::TeamA, 5, "九尾狐", stats(4000, 300, 300, 1300, 400, 700, 0), &["sp_ninefold_flare"]);
    let e0 = BattleUnitInit::hero(b0, "敌侠", ClassId::Lingxu, "hero_lingxuzi", stats(5000, 500, 300, 500, 300, 400, 0));
    let e5 = pet(BattleSide::TeamB, 5, "隐宠", stats(4000, 300, 300, 300, 300, 350, 0), &["p_stealth_high"]);
    let e6 = pet(BattleSide::TeamB, 6, "靶宠", stats(4000, 300, 300, 300, 300, 300, 0), &[]);
    let mut eng3 = new_battle(503, vec![fox, e0, e5, e6], &data);
    eng3.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_ninefold_flare".into(), target: b5 }).unwrap();
    for t in [b0, b5, b6] { eng3.submit_command(t, TurnCommand::Defend).unwrap(); }
    let r3 = eng3.resolve_turn(&data).unwrap();
    let hit_slots: BTreeSet<u8> = r3.events.iter().filter_map(|e| match e {
        BattleEvent::DamageDealt { actor, target, amount, .. } if *actor == a5 && *amount > 0 => Some(target.slot),
        _ => None,
    }).collect();
    assert_eq!(hit_slots.len(), 3, "九尾灵焰 must hit all 3 targets including stealthed unit");

    // 4. 裂空龙噬 (`sp_dragon_rend`): armor-shred true dmg against high-pdef + 20% max-HP heal on kill
    let mut chi = pet(BattleSide::TeamA, 5, "苍渊螭", stats(5000, 1100, 300, 300, 300, 700, 0), &["sp_dragon_rend"]);
    chi.initial_hp = Some(3000);
    let mut armored = pet(BattleSide::TeamB, 5, "重甲靶", stats(5000, 300, 1200, 300, 300, 200, 0), &[]);
    armored.initial_hp = Some(500);
    let anchor = pet(BattleSide::TeamB, 6, "锚", stats(9000, 100, 400, 100, 400, 100, 0), &[]);
    let mut eng4 = new_battle(504, vec![chi, armored, anchor], &data);
    eng4.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_dragon_rend".into(), target: b5 }).unwrap();
    eng4.submit_command(b5, TurnCommand::Defend).unwrap();
    eng4.submit_command(b6, TurnCommand::Defend).unwrap();
    let r4 = eng4.resolve_turn(&data).unwrap();
    assert!(!eng4.unit(b5).unwrap().alive, "裂空龙噬 finishes target");
    assert!(r4.events.iter().any(|e| matches!(e, BattleEvent::Healed { actor, target, amount } if *actor == a5 && *target == a5 && *amount >= 990)), "裂空龙噬 heals 20% max HP on kill");
}

#[test]
fn five_rare_special_skills_and_sha256_replay_verify_100_percent() {
    let data = GameData::load_embedded().unwrap();
    let (a0, a5, a6, b0, b5, b6) = (
        uref(BattleSide::TeamA, 0), uref(BattleSide::TeamA, 5), uref(BattleSide::TeamA, 6),
        uref(BattleSide::TeamB, 0), uref(BattleSide::TeamB, 5), uref(BattleSide::TeamB, 6),
    );

    // 5. 剑雨扫苍穹 (`sp_blade_tempest`): 3-target phys AoE, ZERO counter/thorns, crit -> pdef_down!
    let sword = pet(BattleSide::TeamA, 5, "剑灵", stats(5000, 1200, 300, 300, 300, 800, 100), &["sp_blade_tempest"]);
    let thorny = pet(BattleSide::TeamB, 5, "反震傀", stats(6000, 600, 400, 300, 300, 300, 0), &["p_thorns_high", "p_riposte_high"]);
    let t2 = pet(BattleSide::TeamB, 6, "靶2", stats(6000, 300, 400, 300, 300, 250, 0), &[]);
    let t3 = BattleUnitInit::hero(b0, "敌主", ClassId::Tianjian, "hero_jianxiake", stats(6000, 500, 400, 300, 300, 200, 0));
    let mut eng5 = new_battle(601, vec![sword, thorny, t2, t3], &data);
    eng5.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_blade_tempest".into(), target: b5 }).unwrap();
    for t in [b0, b5, b6] { eng5.submit_command(t, TurnCommand::Defend).unwrap(); }
    let r5 = eng5.resolve_turn(&data).unwrap();
    assert!(!r5.events.iter().any(|e| matches!(e, BattleEvent::DamageDealt { target, .. } if *target == a5)), "剑雨扫苍穹 never triggers thorns/riposte");
    assert!(r5.events.iter().any(|e| matches!(e, BattleEvent::StatusApplied { status_key, .. } if status_key == "pdef_down")), "剑雨扫苍穹 crits inflict pdef_down");

    // 6. 阴阳判生 (`sp_karma_duality`): produces both Yang 185% burst & Yin heal across seeded trials
    let (mut saw_yang, mut saw_yin) = (false, false);
    for seed in 1..=25u64 {
        let dual = pet(BattleSide::TeamA, 5, "判生兽", stats(5000, 1100, 300, 300, 300, 700, 0), &["sp_karma_duality"]);
        let mut tgt = pet(BattleSide::TeamB, 5, "靶", stats(6000, 300, 300, 300, 300, 200, 0), &[]);
        tgt.initial_hp = Some(3000);
        let mut e = new_battle(seed, vec![dual, tgt], &data);
        e.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_karma_duality".into(), target: b5 }).unwrap();
        e.submit_command(b5, TurnCommand::Defend).unwrap();
        let r = e.resolve_turn(&data).unwrap();
        saw_yang |= r.events.iter().any(|ev| matches!(ev, BattleEvent::DamageDealt { target, amount, .. } if *target == b5 && *amount > 1000));
        saw_yin |= r.events.iter().any(|ev| matches!(ev, BattleEvent::Healed { target, amount, .. } if *target == b5 && *amount > 0));
    }
    assert!(saw_yang && saw_yin, "阴阳判生 must roll both Yang burst and Yin heal");

    // 7. 噬意破法 (`sp_soul_siphon_strike`): adaptive magic/phys + drains 25 rage & 18% current MP
    let siphon = pet(BattleSide::TeamA, 5, "噬意兽", stats(4500, 400, 300, 1300, 300, 700, 0), &["sp_soul_siphon_strike"]);
    let mut hero_b = BattleUnitInit::hero(b0, "满怒侠", ClassId::Lingxu, "hero_lingxuzi", stats(6000, 500, 400, 500, 400, 400, 0));
    hero_b.initial_rage = 90;
    let mut eng7 = new_battle(602, vec![siphon, hero_b], &data);
    eng7.submit_command(a5, TurnCommand::UseSkill { skill_id: "sp_soul_siphon_strike".into(), target: b0 }).unwrap();
    eng7.submit_command(b0, TurnCommand::Defend).unwrap();
    let r7 = eng7.resolve_turn(&data).unwrap();
    assert!(eng7.unit(b0).unwrap().mp <= 1000, "噬意破法 drains 18% current MP");
    assert!(r7.events.iter().any(|e| matches!(e, BattleEvent::RageChanged { target, delta } if *target == b0 && *delta == -25)));

    // 8. 青囊济灵 (`sp_elixir_echo`): 3rd same-turn medicine skips 1 step -> 0% reduction instead of 25%!
    let mut hurt_hero = BattleUnitInit::hero(a0, "残血侠", ClassId::Jishi, "hero_xuancaie", stats(10_000, 400, 400, 400, 400, 300, 0));
    hurt_hero.initial_hp = Some(1000);
    let helper1 = pet(BattleSide::TeamA, 5, "喂药1", stats(4000, 300, 300, 300, 300, 900, 0), &[]);
    let helper2 = pet(BattleSide::TeamA, 6, "青囊宠", stats(4000, 300, 300, 300, 300, 700, 0), &["sp_elixir_echo"]);
    let dummy = pet(BattleSide::TeamB, 5, "靶", stats(8000, 200, 300, 200, 300, 100, 0), &[]);
    let mut eng8 = new_battle(603, vec![hurt_hero, helper1, helper2, dummy], &data);
    // Hero (spd 300) eats med #3? No: helper1(900) med #1, a0(300) med #2? Give helper2 slower spd 200 so it's the 3rd feed!
    eng8.submit_command(a5, TurnCommand::UseMedicine { medicine_id: "med_heal_c".into(), target: a0 }).unwrap();
    eng8.submit_command(a0, TurnCommand::UseMedicine { medicine_id: "med_heal_c".into(), target: a0 }).unwrap();
    eng8.submit_command(a6, TurnCommand::UseMedicine { medicine_id: "med_heal_c".into(), target: a0 }).unwrap();
    eng8.submit_command(b5, TurnCommand::Defend).unwrap();
    // Order: helper1 (900, #1), helper2 (700, #2 -> not >=2 yet), a0 (300, #3)
    // Verify with a dedicated 3rd-feed ordering where 青囊宠 acts 3rd!
    let mut h_a = BattleUnitInit::hero(a0, "残血侠", ClassId::Jishi, "hero_xuancaie", stats(10_000, 400, 400, 400, 400, 800, 0));
    h_a.initial_hp = Some(1000);
    let p_fast = pet(BattleSide::TeamA, 5, "快喂", stats(4000, 300, 300, 300, 300, 950, 0), &[]);
    let p_echo = pet(BattleSide::TeamA, 6, "青囊", stats(4000, 300, 300, 300, 300, 500, 0), &["sp_elixir_echo"]);
    let d_b = pet(BattleSide::TeamB, 5, "靶", stats(8000, 200, 300, 200, 300, 100, 0), &[]);
    let mut eng8b = new_battle(604, vec![h_a, p_fast, p_echo, d_b], &data);
    eng8b.submit_command(a5, TurnCommand::UseMedicine { medicine_id: "med_heal_c".into(), target: a0 }).unwrap();
    eng8b.submit_command(a0, TurnCommand::UseMedicine { medicine_id: "med_heal_c".into(), target: a0 }).unwrap();
    eng8b.submit_command(a6, TurnCommand::UseMedicine { medicine_id: "med_heal_c".into(), target: a0 }).unwrap();
    eng8b.submit_command(b5, TurnCommand::Defend).unwrap();
    let r8 = eng8b.resolve_turn(&data).unwrap();
    let echo_med = r8.events.iter().find_map(|e| match e {
        BattleEvent::MedicineApplied { actor, reduction_pct, .. } if *actor == a6 => Some(*reduction_pct),
        _ => None,
    });
    assert_eq!(echo_med, Some(0), "青囊济灵 3rd same-turn medicine skips 1 resistance step -> 0% reduction!");

    // 9. 烬火同归 (`sp_nirvana_ember`) + Full SHA-256 Deterministic Replay Verification!
    let mut injured_owner = BattleUnitInit::hero(a0, "主将", ClassId::Tianjian, "hero_jianxiake", stats(5000, 800, 400, 300, 400, 500, 0));
    injured_owner.initial_hp = Some(2000);
    injured_owner.initial_rage = 30;
    let mut ember_pet = pet(BattleSide::TeamA, 5, "赤熔鳌", stats(5000, 300, 200, 300, 200, 300, 0), &["sp_nirvana_ember"]);
    ember_pet.initial_hp = Some(300);
    let killer = pet(BattleSide::TeamB, 5, "斩宠", stats(6000, 2500, 400, 300, 400, 900, 0), &["sp_dragon_rend"]);

    let init = BattleInitState::new(
        777,
        BattleContext::GuildWar { war_epoch: 2, map_id: "M09".into() },
        777,
        vec![injured_owner, ember_pet, killer],
    );
    let mut rec = BattleRecorder::new(init, &data).unwrap();
    rec.submit_command(b5, TurnCommand::UseSkill { skill_id: "sp_dragon_rend".into(), target: a5 }).unwrap();
    rec.submit_command(a0, TurnCommand::BasicAttack { target: b5 }).unwrap();
    rec.submit_command(a5, TurnCommand::Defend).unwrap();
    let t1 = rec.resolve_turn(&data).unwrap();
    // Verify 烬火同归 dealt 16% of 5000 = 800 ember dmg to killer & healed injured_owner 12% (600) + 15 rage!
    assert!(t1.events.iter().any(|e| matches!(*e, BattleEvent::DamageDealt { actor, target, amount, .. } if actor == a5 && target == b5 && amount == 800)), "烬火同归 deals 16% max HP ember dmg");
    assert!(t1.events.iter().any(|e| matches!(*e, BattleEvent::Healed { actor, target, amount } if actor == a5 && target == a0 && amount == 600)), "烬火同归 heals ally hero 12% HP");
    assert!(t1.events.iter().any(|e| matches!(*e, BattleEvent::RageChanged { target, delta } if target == a0 && delta == 15)), "烬火同归 grants ally hero +15 rage");

    // Finalize & verify byte-identical SHA-256 deterministic replay!
    let replay = rec.finalize();
    let bytes = replay.to_bytes().unwrap();
    let decoded = game_core::BattleReplay::from_bytes(&bytes).unwrap();
    replay_and_verify(&decoded, &data).expect("special pet skills battle replay MUST match SHA-256 byte-identically");
}
