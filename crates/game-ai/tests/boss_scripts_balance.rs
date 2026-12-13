use game_ai::{
    build_five_peaks_encounter, build_tower_guardian_encounter, BossScriptRuntime, CombatProfile,
    TeamDecisionPlanner, TOWER_GUARDIAN_FLOORS,
};
use game_core::{
    compute_character_stats, generate_equipment, generate_pet, socket_gem, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng,
    GemInventory, SkillBuild,
};
use game_data::{ClassId, EquipSlot, GameData, GemKind, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TalentAllocation, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

/// Construct a standard A-grade + Lv6 safe-gem geared 5-hero + 5-pet player party.
fn build_geared_player_party(data: &GameData, seed: u64) -> Vec<BattleUnitInit> {
    let mut rng = DeterministicRng::new(seed ^ 0xA6A6_2026);
    #[allow(clippy::type_complexity)]
    let lineup: [(ClassId, &str, &[(&str, u8)], &[&str], &str); 5] = [
        (
            ClassId::Lingxu,
            "青云·灵虚",
            &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
            &["art_suohun_bell", "art_hanyu_pendant", "art_taiqing_vase"],
            "pet_yunling",
        ),
        (
            ClassId::Tianjian,
            "青云·天剑甲",
            &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
            &["art_pojun_sword", "art_guanri_cone"],
            "pet_cangyuan_chi",
        ),
        (
            ClassId::Tianjian,
            "青云·天剑乙",
            &[("tj_aoe_focus", 3), ("tj_aoe_shred", 2)],
            &["art_pojun_sword"],
            "pet_cangyuan_chi",
        ),
        (
            ClassId::Xuanlei,
            "青云·玄雷",
            &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)],
            &["art_lihuo_lamp", "art_liangyi_mirror"],
            "pet_jiuwei_fox",
        ),
        (
            ClassId::Jishi,
            "青云·济世",
            &[("js_group_heal", 3), ("js_phys_immune_ward", 2)],
            &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"],
            "pet_xuanjia_turtle",
        ),
    ];

    lineup
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, arts, pet_id))| {
            // Equip 6 A-grade slots socketed with Lv6 safe gems
            let mut equipped = Vec::new();
            for (s_idx, eq_slot) in EquipSlot::all().into_iter().enumerate() {
                let mut item = generate_equipment(
                    data,
                    1_000 + (slot as u64) * 10 + s_idx as u64,
                    eq_slot,
                    Grade::Yi,
                    &mut rng,
                )
                .unwrap();
                item.equipped = true;
                let gem_kind = match (cid, eq_slot) {
                    (ClassId::Tianjian, EquipSlot::Weapon) => GemKind::Chiyang,
                    (_, EquipSlot::Weapon | EquipSlot::Necklace) => GemKind::Xuanling,
                    (_, EquipSlot::Boots) => GemKind::Liufeng,
                    (_, EquipSlot::Belt) => GemKind::Changsheng,
                    (_, EquipSlot::Armor) => GemKind::Xuantie,
                    (_, EquipSlot::Helmet) => GemKind::Biyu,
                };
                // Pick an allowed gem kind for this slot
                let allowed_kind = data
                    .gems
                    .gems
                    .iter()
                    .find(|g| g.kind == gem_kind && g.allowed_slots.contains(&eq_slot))
                    .or_else(|| data.gems.gems.iter().find(|g| g.allowed_slots.contains(&eq_slot)))
                    .unwrap()
                    .kind;
                let mut inv = GemInventory::new();
                for lvl in 1..=6u8 {
                    inv.add(allowed_kind, lvl, 1);
                    socket_gem(data, &mut item, &mut inv, allowed_kind, lvl).unwrap();
                }
                equipped.push(item.to_snapshot());
            }
            let stats = compute_character_stats(data, cid, &equipped).unwrap();
            let cls = data.class(cid).unwrap();
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let build = SkillBuild::validate_and_create(data, cid, &allocs).unwrap();
            let mut loadout = ArtifactLoadout::new();
            for (a_idx, &aid) in arts.iter().enumerate() {
                let spec = data.artifact(aid).unwrap();
                let inst = ArtifactInstance::new(
                    data,
                    2_000 + (slot as u64) * 20 + a_idx as u64,
                    aid,
                    spec.max_grade,
                    10,
                )
                .unwrap();
                loadout.equip(data, inst, a_idx).unwrap();
            }
            let pet = generate_pet(data, 3_000 + slot as u64, pet_id, Grade::Yi, &mut rng).unwrap();
            let mut u = BattleUnitInit::hero(
                uref(BattleSide::TeamA, slot as u8),
                name,
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
            .with_build(build)
            .with_artifacts(loadout)
            .with_pet_roster(vec![pet]);
            u.initial_rage = 65;
            u
        })
        .collect()
}

fn run_boss_battle(
    data: &GameData,
    battle_id: u64,
    activity_id: &str,
    stage: u8,
    seed: u64,
    boss_units: Vec<BattleUnitInit>,
    script: &game_ai::BossScript,
) -> (Option<BattleSide>, u16, BossScriptRuntime) {
    let mut units = build_geared_player_party(data, seed);
    units.extend(boss_units);

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            battle_id,
            BattleContext::PveActivity {
                activity_id: activity_id.into(),
                stage,
            },
            seed,
            units,
        ),
        data,
    )
    .unwrap();
    let mut runtime = BossScriptRuntime::new();

    while !eng.is_finished() {
        let player_plan = TeamDecisionPlanner::decide_team_turn(
            &eng,
            data,
            BattleSide::TeamA,
            CombatProfile::GuildWarAllIn,
        );
        for (u, act) in player_plan.decisions {
            let _ = eng.submit_command(u, act.command);
        }

        let boss_plan = runtime.decide_boss_turn(&mut eng, data, BattleSide::TeamB, script);
        for (u, act) in boss_plan.decisions {
            let _ = eng.submit_command(u, act.command);
        }

        let res = eng.resolve_turn(data).unwrap();
        if res.finished {
            return (res.winner, res.turn, runtime);
        }
    }
    (None, eng.turn(), runtime)
}

#[test]
fn boss_script_triggers_twin_revive_parity_switch_rage_interrupt_and_phase_summon() {
    let data = GameData::load_embedded().unwrap();

    // 1. Stage 1 Twin Revive: when Twin A dies while Twin B lives, Twin B executes twin revive!
    let (mut s1_boss, s1_script) = build_five_peaks_encounter(&data, 1, BattleSide::TeamB, 101);
    s1_boss[0].initial_hp = Some(0); // Twin A down
    s1_boss[1].initial_rage = 130;   // Twin B ready to cast 返魂招灵篆
    let mut u1 = build_geared_player_party(&data, 101);
    u1.extend(s1_boss);
    let mut eng1 = BattleEngine::new(
        BattleInitState::new(
            2001,
            BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 1 },
            101,
            u1,
        ),
        &data,
    )
    .unwrap();
    let mut rt1 = BossScriptRuntime::new();
    let plan1 = rt1.decide_boss_turn(&mut eng1, &data, BattleSide::TeamB, &s1_script);
    assert!(plan1.decisions.iter().any(|(u, a)| *u == uref(BattleSide::TeamB, 1) && a.reason == "boss_script_twin_revive"));

    // 2. Stage 2 Odd/Even Parity Switch: Turn 1 applies counter_stance, Turn 2 applies magic_dmg_reduce!
    let (s2_boss, s2_script) = build_five_peaks_encounter(&data, 2, BattleSide::TeamB, 102);
    let mut u2 = build_geared_player_party(&data, 102);
    u2.extend(s2_boss);
    let mut eng2 = BattleEngine::new(
        BattleInitState::new(
            2002,
            BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 2 },
            102,
            u2,
        ),
        &data,
    )
    .unwrap();
    let mut rt2 = BossScriptRuntime::new();
    let _ = rt2.decide_boss_turn(&mut eng2, &data, BattleSide::TeamB, &s2_script);
    assert!(eng2.unit(uref(BattleSide::TeamB, 0)).unwrap().statuses.iter().any(|s| s.key == "counter_stance"));
    // Defend everyone so Turn 1 finishes cleanly with Boss alive
    for u in eng2.alive_units_on_side(BattleSide::TeamA) {
        let _ = eng2.submit_command(u, TurnCommand::Defend);
    }
    for u in eng2.alive_units_on_side(BattleSide::TeamB) {
        let _ = eng2.submit_command(u, TurnCommand::Defend);
    }
    eng2.resolve_turn(&data).unwrap();
    let _ = rt2.decide_boss_turn(&mut eng2, &data, BattleSide::TeamB, &s2_script);
    assert!(eng2.unit(uref(BattleSide::TeamB, 0)).unwrap().statuses.iter().any(|s| s.key == "magic_dmg_reduce"));

    // 3. Stage 3 Altar Rage Burst interrupted cleanly by player 锁魂镇岳铃!
    let (mut s3_boss, s3_script) = build_five_peaks_encounter(&data, 3, BattleSide::TeamB, 103);
    s3_boss[0].initial_rage = 65; // Turn 1 altar charge (+45) lifts Boss to 110 >= 100 threshold!
    let mut u3 = build_geared_player_party(&data, 103);
    u3[0].stats.spd = 950; // Player Lingxu ultra-fast
    u3[0].initial_rage = 80;
    u3.extend(s3_boss);
    let mut eng3 = BattleEngine::new(
        BattleInitState::new(
            2003,
            BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 3 },
            103,
            u3,
        ),
        &data,
    )
    .unwrap();
    let mut rt3 = BossScriptRuntime::new();
    let plan3 = rt3.decide_boss_turn(&mut eng3, &data, BattleSide::TeamB, &s3_script);
    // Boss scripted to cast artifact_slot 0 (离火双曜灯)
    for (u, act) in plan3.decisions {
        let _ = eng3.submit_command(u, act.command);
    }
    // Player Lingxu interrupts with 锁魂镇岳铃 (slot 0); teammates defend so Boss gains no hit-rage
    for u in eng3.alive_units_on_side(BattleSide::TeamA) {
        if u == uref(BattleSide::TeamA, 0) {
            eng3.submit_command(
                u,
                TurnCommand::UseArtifact {
                    artifact_slot: 0,
                    target: uref(BattleSide::TeamB, 0),
                },
            )
            .unwrap();
        } else {
            let _ = eng3.submit_command(u, TurnCommand::Defend);
        }
    }
    let res3 = eng3.resolve_turn(&data).unwrap();
    assert!(res3.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason }
        if *actor == uref(BattleSide::TeamB, 0) && reason == "insufficient_rage"
    )));

    // 4. Stage 4 OnHpBelow(70%) fires SummonGuardian exactly once (one_shot)!
    let (mut s4_boss, s4_script) = build_five_peaks_encounter(&data, 4, BattleSide::TeamB, 104);
    s4_boss[0].initial_hp = Some((s4_boss[0].stats.hp as f32 * 0.65).round() as u32);
    let mut u4 = build_geared_player_party(&data, 104);
    u4.extend(s4_boss);
    let mut eng4 = BattleEngine::new(
        BattleInitState::new(
            2004,
            BattleContext::PveActivity { activity_id: "five_peaks_purge".into(), stage: 4 },
            104,
            u4,
        ),
        &data,
    )
    .unwrap();
    let mut rt4 = BossScriptRuntime::new();
    let plan4 = rt4.decide_boss_turn(&mut eng4, &data, BattleSide::TeamB, &s4_script);
    assert!(plan4.decisions.iter().any(|(u, a)| *u == uref(BattleSide::TeamB, 0) && a.command == TurnCommand::SummonPet { loadout_slot: 1 }));
    // Second check on same state MUST NOT re-fire one_shot rule
    let plan4_repeat = rt4.decide_boss_turn(&mut eng4, &data, BattleSide::TeamB, &s4_script);
    assert!(!plan4_repeat.decisions.iter().any(|(u, a)| *u == uref(BattleSide::TeamB, 0) && a.reason == "boss_script_summon_guardian"));
}

#[test]
fn all_five_peaks_purge_stages_clear_without_deadlock() {
    let data = GameData::load_embedded().unwrap();

    for stage in 1..=5u8 {
        let (boss_units, script) =
            build_five_peaks_encounter(&data, stage, BattleSide::TeamB, 2026_2000 + stage as u64);
        let (winner, turns, runtime) = run_boss_battle(
            &data,
            2100 + stage as u64,
            "five_peaks_purge",
            stage,
            2026_2000 + stage as u64,
            boss_units,
            &script,
        );
        assert_eq!(
            winner,
            Some(BattleSide::TeamA),
            "Five Peaks Stage {stage} ({}) failed to clear in {turns} turns (triggers={:?})",
            script.title,
            runtime.triggered_rule_ids
        );
        assert!(turns <= 35, "Stage {stage} took too many turns: {turns}");
    }
}

#[test]
fn all_ten_nine_heavens_tower_guardian_floors_clear_without_deadlock() {
    let data = GameData::load_embedded().unwrap();

    for &floor in &TOWER_GUARDIAN_FLOORS {
        let (boss_units, script) = build_tower_guardian_encounter(
            &data,
            floor,
            BattleSide::TeamB,
            2026_3000 + floor as u64,
        );
        let (winner, turns, runtime) = run_boss_battle(
            &data,
            2200 + floor as u64,
            "nine_heavens_tower",
            floor,
            2026_3000 + floor as u64,
            boss_units,
            &script,
        );
        assert_eq!(
            winner,
            Some(BattleSide::TeamA),
            "Nine Heavens Tower Floor {floor} ({}) failed to clear in {turns} turns (triggers={:?})",
            script.title,
            runtime.triggered_rule_ids
        );
        assert!(turns <= 35, "Tower Floor {floor} took too many turns: {turns}");
    }
}
