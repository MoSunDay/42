//! Comprehensive verification suite for player auto-combat & Agent AI capture policy:
//! 1. Optimal tool selection across Bing/Yi/Jia/Wu/Ding grades & inventory edge cases
//! 2. Explicit anti-overkill lock blocking lethal burst & AOE on low-HP capturable summons
//! 3. Full 20-pet roster (`roster_slots_free == 0`) disables CapturePet cleanly
//! 4. 100 simulated hourly Bing+ boss auto-battles (all 4 guardian formations vs geared 3-player squad):
//!    accidental kill rate on Bing+ summons strictly < 2% AND effective capture attempt rate > 90%!

use game_ai::{
    build_pet_realm_hourly_team_b, decide_pet_realm_guardian_turn, decide_player_pet_realm_turn,
    select_optimal_capture_tool, CaptureToolInventory, CombatProfile, PetRealmCapturePolicyConfig,
    PetRealmCaptureTelemetry, PetRealmGuardianFormation,
};
use game_core::{
    compute_character_stats, generate_equipment, roll_guaranteed_bing_plus_pet, socket_gem,
    BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng, GemInventory, SkillBuild,
};
use game_data::{ClassId, EquipSlot, GameData, GemKind, Grade};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, TalentAllocation, TurnCommand, UnitRef,
};

struct PlayerSpec<'a> {
    cid: ClassId,
    name: &'a str,
    talents: &'a [(&'a str, u8)],
    arts: &'a [&'a str],
}

fn build_geared_player_squad(data: &GameData, seed: u64) -> Vec<BattleUnitInit> {
    let specs = [
        PlayerSpec { cid: ClassId::Tianjian, name: "自动剑修", talents: &[("tj_single_focus", 3), ("tj_execute_fury", 2)], arts: &["art_pojun_sword", "art_guanri_cone"] },
        PlayerSpec { cid: ClassId::Xuanlei, name: "自动雷法", talents: &[("xl_single_burst", 3), ("xl_aoe_focus", 2)], arts: &["art_lihuo_lamp", "art_liangyi_mirror"] },
        PlayerSpec { cid: ClassId::Jishi, name: "自动济世", talents: &[("js_group_heal", 3), ("js_single_heal", 2)], arts: &["art_taiqing_vase", "art_ganlin_chalice", "art_xuanhuang_bell"] },
    ];
    let mut rng = DeterministicRng::new(seed ^ 0x7777_8888);
    let mut out = Vec::new();
    for (slot, sp) in specs.into_iter().enumerate() {
        let mut equipped = Vec::with_capacity(6);
        for (i, eq_slot) in EquipSlot::all().into_iter().enumerate() {
            let mut eq = generate_equipment(
                data,
                (slot as u64 + 1) * 100 + i as u64,
                eq_slot,
                Grade::Yi,
                &mut rng,
            )
            .unwrap();
            eq.equipped = true;
            let gk = match eq_slot {
                EquipSlot::Weapon => if sp.cid == ClassId::Tianjian { GemKind::Chiyang } else { GemKind::Xuanling },
                EquipSlot::Boots => GemKind::Liufeng,
                EquipSlot::Belt => GemKind::Changsheng,
                _ => GemKind::Xuantie,
            };
            let mut ginv = GemInventory::new();
            for lv in 1..=6u8 {
                ginv.add(gk, lv, 1);
                let _ = socket_gem(data, &mut eq, &mut ginv, gk, lv);
            }
            equipped.push(eq.to_snapshot());
        }
        let stats = compute_character_stats(data, sp.cid, &equipped).unwrap();
        let cls = data.class(sp.cid).unwrap();
        let allocs: Vec<TalentAllocation> = sp.talents.iter().map(|(id, r)| TalentAllocation { talent_id: (*id).into(), rank: *r }).collect();
        let build = SkillBuild::validate_and_create(data, sp.cid, &allocs).unwrap();
        let mut arts = game_core::ArtifactLoadout::new();
        for (i, &aid) in sp.arts.iter().enumerate() {
            if let Ok(inst) = game_core::ArtifactInstance::new(data, 40_000 + (slot as u64) * 10 + i as u64, aid, Grade::Yi, 8) {
                let _ = arts.equip_next_free(data, inst);
            }
        }
        let starter_pet = roll_guaranteed_bing_plus_pet(data, 50_000 + slot as u64, &mut rng).unwrap();
        let mut h = BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamA, slot: slot as u8 }, sp.name, sp.cid, cls.hero_asset_id.clone(), stats,
        )
        .with_build(build)
        .with_artifacts(arts)
        .with_pet_roster(vec![starter_pet]);
        h.initial_rage = 45;
        out.push(h);
    }
    out
}

#[test]
fn optimal_capture_tool_selection_respects_grade_and_inventory() {
    let stocked = CaptureToolInventory::new(5, 3, 4);
    assert_eq!(
        select_optimal_capture_tool(Some(Grade::Jia), true, &stocked).as_deref(),
        Some("item_pet_capture_jade_net")
    );
    assert_eq!(
        select_optimal_capture_tool(Some(Grade::Yi), false, &stocked).as_deref(),
        Some("item_pet_capture_jade_net")
    );
    assert_eq!(
        select_optimal_capture_tool(Some(Grade::Bing), true, &stocked).as_deref(),
        Some("item_pet_capture_jade_net")
    );
    // Normal hidden wild (unrevealed grade / Wu / Ding): preserve precious jade nets, use rope!
    assert_eq!(
        select_optimal_capture_tool(None, false, &stocked).as_deref(),
        Some("item_pet_capture_rope")
    );
    assert_eq!(
        select_optimal_capture_tool(Some(Grade::Ding), false, &stocked).as_deref(),
        Some("item_pet_capture_rope")
    );
    // Out of jade nets -> gracefully fall back to rope, then bare-handed
    let ropes_only = CaptureToolInventory::new(2, 0, 4);
    assert_eq!(
        select_optimal_capture_tool(Some(Grade::Jia), true, &ropes_only).as_deref(),
        Some("item_pet_capture_rope")
    );
    let empty = CaptureToolInventory::new(0, 0, 4);
    assert_eq!(select_optimal_capture_tool(Some(Grade::Jia), true, &empty), None);
}

#[test]
fn anti_overkill_blocks_lethal_hits_on_low_hp_wild_and_respects_full_roster() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let mut rng = DeterministicRng::new(0x4242_1111);
    let boss_pet = roll_guaranteed_bing_plus_pet(&data, 600_001, &mut rng).unwrap();

    let mut units = build_geared_player_squad(&data, 0xAAAA);
    let team_b = build_pet_realm_hourly_team_b(
        &data,
        PetRealmGuardianFormation::BladeVanguardGuardians,
        3,
        boss_pet,
        0xBBBB,
    )
    .unwrap();
    units.extend(team_b.units);

    let mut engine = BattleEngine::new(
        BattleInitState::new(
            7001,
            BattleContext::PetRealm { map_id: "L01".into(), is_hourly_boss: true, spawn_id: Some(1) },
            0xCCCC,
            units,
        ),
        &data,
    )
    .unwrap();

    // Chip Bing+ wild summon to 25% HP and KO 2 guardians -> auto AI must NOT attack wild & must throw CapturePet
    let wild_ref = UnitRef { side: BattleSide::TeamB, slot: 5 };
    {
        let w = engine.unit_mut(wild_ref).unwrap();
        w.hp = (w.stats.hp * 25 / 100).max(1);
    }
    for s in 0..2u8 {
        let g = engine.unit_mut(UnitRef { side: BattleSide::TeamB, slot: s }).unwrap();
        g.hp = 0;
        g.alive = false;
    }

    let inv = CaptureToolInventory::new(5, 5, 3);
    let cfg = PetRealmCapturePolicyConfig::default();
    let plan = decide_player_pet_realm_turn(
        &engine, &data, BattleSide::TeamA, CombatProfile::Balanced, &inv, &cfg,
    );
    let mut saw_capture_with_net = false;
    for (_, dec) in &plan.decisions {
        match &dec.command {
            TurnCommand::CapturePet { target, tool_item_def_id } => {
                assert_eq!(*target, wild_ref);
                assert_eq!(tool_item_def_id.as_deref(), Some("item_pet_capture_jade_net"));
                saw_capture_with_net = true;
            }
            TurnCommand::BasicAttack { target } | TurnCommand::UseSkill { target, .. } => {
                assert_ne!(
                    *target, wild_ref,
                    "auto-combat must NEVER attack 25%-HP Bing+ wild summon: {:?} ({})",
                    dec.command, dec.reason
                );
            }
            _ => {}
        }
    }
    assert!(saw_capture_with_net, "auto-combat must trigger CapturePet with jade net at 25% HP");

    // Full roster (0 free slots) -> never emits CapturePet!
    let full_inv = CaptureToolInventory::new(5, 5, 0);
    let full_plan = decide_player_pet_realm_turn(
        &engine, &data, BattleSide::TeamA, CombatProfile::Balanced, &full_inv, &cfg,
    );
    assert!(
        !full_plan.decisions.iter().any(|(_, d)| matches!(d.command, TurnCommand::CapturePet { .. })),
        "full 20/20 roster must never emit CapturePet"
    );
}

#[test]
fn hundred_hourly_auto_battles_achieve_under_2pct_accidental_kill_and_over_90pct_capture_attempt() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let cfg = PetRealmCapturePolicyConfig::default();
    let total_battles = 100usize;
    let mut accidental_kills = 0usize;
    let mut battles_with_capture_attempt = 0usize;
    let mut captured_and_won = 0usize;

    for idx in 0..total_battles {
        let seed = 0x51A0_0000u64 + (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut rng = DeterministicRng::new(seed);
        let boss_pet = roll_guaranteed_bing_plus_pet(&data, 800_000 + idx as u64, &mut rng).unwrap();
        let formation = PetRealmGuardianFormation::ALL[idx % PetRealmGuardianFormation::ALL.len()];

        let mut units = build_geared_player_squad(&data, seed ^ 0x1111);
        let team_b = build_pet_realm_hourly_team_b(&data, formation, 3, boss_pet, seed ^ 0x2222).unwrap();
        let wild_ref = team_b.wild_pet_slot;
        units.extend(team_b.units);

        let mut engine = BattleEngine::new(
            BattleInitState::new(
                90_000 + idx as u64,
                BattleContext::PetRealm {
                    map_id: "L01".into(),
                    is_hourly_boss: true,
                    spawn_id: Some(idx as u64 + 1),
                },
                seed ^ 0x3333,
                units,
            ),
            &data,
        )
        .unwrap();

        let mut inv = CaptureToolInventory::new(10, 10, 5);
        let mut telemetry = PetRealmCaptureTelemetry::new();
        let mut tried_capture = false;
        let mut wild_captured = false;
        let mut wild_killed = false;

        for _turn in 0..35 {
            if engine.is_finished() {
                break;
            }
            let plan_a = decide_player_pet_realm_turn(
                &engine, &data, BattleSide::TeamA, CombatProfile::Balanced, &inv, &cfg,
            );
            for (uref, dec) in plan_a.decisions {
                let _ = engine.submit_command(uref, dec.command);
            }
            let plan_b = decide_pet_realm_guardian_turn(&engine, &data, BattleSide::TeamB, &telemetry);
            for (uref, dec) in plan_b.decisions {
                let _ = engine.submit_command(uref, dec.command);
            }
            let prev_tools = engine.capture_tools_consumed().len();
            let res = engine.resolve_turn(&data).unwrap();
            telemetry.observe_turn(BattleSide::TeamB, res.turn, &res.events);

            for spent in &engine.capture_tools_consumed()[prev_tools..] {
                if spent.item_def_id == "item_pet_capture_jade_net" {
                    inv.jade_net_count = inv.jade_net_count.saturating_sub(1);
                } else if spent.item_def_id == "item_pet_capture_rope" {
                    inv.rope_count = inv.rope_count.saturating_sub(1);
                }
            }
            for ev in &res.events {
                if let BattleEvent::CaptureAttempted { target, success, .. } = ev {
                    if *target == wild_ref {
                        tried_capture = true;
                        if *success {
                            wild_captured = true;
                        }
                    }
                }
            }
            if !wild_captured && engine.unit(wild_ref).is_some_and(|u| !u.alive) {
                wild_killed = true;
            }
        }

        if wild_killed {
            accidental_kills += 1;
        }
        if tried_capture {
            battles_with_capture_attempt += 1;
        }
        if !engine.effective_captured_pets().is_empty() {
            captured_and_won += 1;
        }
    }

    let kill_rate = accidental_kills as f64 / total_battles as f64;
    let attempt_rate = battles_with_capture_attempt as f64 / total_battles as f64;
    assert!(
        kill_rate < 0.02,
        "accidental kill rate on hourly Bing+ must be < 2%, got {accidental_kills}/{total_battles} ({:.2}%)",
        kill_rate * 100.0
    );
    assert!(
        attempt_rate > 0.90,
        "effective capture attempt rate must be > 90%, got {battles_with_capture_attempt}/{total_battles} ({:.2}%)",
        attempt_rate * 100.0
    );
    assert!(
        captured_and_won >= 50,
        "geared auto squad must win & claim captured Bing+ consistently, got {captured_and_won}/100"
    );
}
