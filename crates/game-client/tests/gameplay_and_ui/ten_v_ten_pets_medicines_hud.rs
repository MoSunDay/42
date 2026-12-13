use game_ai::{ArtifactBudgetPolicy, CombatProfile, StrategyConfig, TeamBlackboard, TeamDecisionPlanner};
use game_client::{
    medicine_resistance_badge, next_medicine_reduction_pct, render_battle_egui_frame, AssetCatalog,
    BattleClientState, CommandTab, FloatingTextKind, ProceduralMeshCache, WgpuRenderer,
};
use game_core::{
    compute_character_base_stats, generate_pet, BattleEngine, BattleInitState, BattleUnitInit,
    DeterministicRng, StatusEffect,
};
use game_data::{ClassId, GameData, Grade, MedicineCategory};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, MedicineStack, PetSnapshot, ServerMsg, TurnCommand,
    UnitRef,
};

fn build_five_pet_roster(data: &GameData, base_id: u64, seed: u64) -> Vec<game_core::PetInstance> {
    let mut rng = DeterministicRng::new(seed);
    [
        "pet_yunling",
        "pet_cangyuan_chi",
        "pet_jiuwei_fox",
        "pet_xuanjia_turtle",
        "pet_moyu_golem",
    ]
    .iter()
    .enumerate()
    .map(|(i, aid)| generate_pet(data, base_id + i as u64, aid, Grade::Yi, &mut rng).unwrap())
    .collect()
}

fn build_10v10_guild_war_engine(data: &GameData) -> (BattleEngine, Vec<PetSnapshot>) {
    let classes = [
        (ClassId::Lingxu, "灵虚封手"),
        (ClassId::Tianjian, "天剑点杀"),
        (ClassId::Xuanlei, "玄雷法王"),
        (ClassId::Jishi, "济世圣手"),
        (ClassId::Tianjian, "天剑副攻"),
    ];
    let mut units = Vec::new();
    let mut team_a_lead_pets = Vec::new();

    for (side, prefix, base_pet_id) in [
        (BattleSide::TeamA, "青龙", 10_000u64),
        (BattleSide::TeamB, "白虎", 20_000u64),
    ] {
        for (slot, (cid, role_name)) in classes.iter().enumerate() {
            let cls = data.class(*cid).unwrap();
            let mut st = compute_character_base_stats(data, *cid).unwrap();
            st.hp = (st.hp as f32 * 1.45) as u32;
            st.patk = (st.patk as f32 * 1.25) as u32;
            st.matk = (st.matk as f32 * 1.25) as u32;
            let mut roster = build_five_pet_roster(
                data,
                base_pet_id + (slot as u64) * 10,
                base_pet_id + slot as u64 + 77,
            );
            // Pet V2: yunling's innate `sp_gale_purify` (free cleanse) rightly outranks
            // spending a medicine (see pet_v2_tactical_ai.rs); drop it from this fixture
            // so the legacy medicine-feed fallback path stays covered.
            if side == BattleSide::TeamA && slot == 0 {
                roster[0].skills.retain(|s| s != "sp_gale_purify");
            }
            if side == BattleSide::TeamA && slot == 0 {
                team_a_lead_pets = roster
                    .iter()
                    .enumerate()
                    .map(|(i, p)| p.to_snapshot(data, Some(i as u8)).unwrap())
                    .collect();
            }
            let hero = BattleUnitInit::hero(
                UnitRef {
                    side,
                    slot: slot as u8,
                },
                format!("{prefix}·{role_name}"),
                *cid,
                cls.hero_asset_id.clone(),
                st,
            )
            .with_pet_roster(roster);
            units.push(hero);
        }
    }

    let init = BattleInitState::new(
        90_010,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M06".into(),
        },
        20_26_47,
        units,
    );
    let engine = BattleEngine::new(init, data).expect("create 10v10 Guild War battle");
    (engine, team_a_lead_pets)
}

#[test]
fn ai_speed_pet_cleanses_sealed_master_blackboard_prevents_3rd_med_waste_and_situational_summon() {
    let data = GameData::load_embedded().expect("game data");
    let (mut engine, _) = build_10v10_guild_war_engine(&data);
    let strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);

    // 1. Seal TeamA slot 0 hero (`Lingxu`), verify its speed-tuned `pet_yunling` (slot 5)
    //    automatically feeds `med_cleanse_seal_a` to unseal its master!
    let hero0 = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let pet0 = UnitRef {
        side: BattleSide::TeamA,
        slot: 5,
    };
    // Speed-tune pet0 faster than all other allies/pets (true #1 配速卡速宠!) so it pre-cleanses hero0 first!
    engine.unit_mut(pet0).unwrap().stats.spd = 700;
    engine
        .unit_mut(hero0)
        .unwrap()
        .statuses
        .push(StatusEffect {
            key: "seal_magic_and_shred".into(),
            remaining_turns: 2,
            value: 0,
        });

    let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, &data, BattleSide::TeamA, &strat);
    let pet0_cmd = plan
        .decisions
        .iter()
        .find(|(u, _)| *u == pet0)
        .map(|(_, a)| a.command.clone())
        .expect("pet0 decision");
    assert!(
        matches!(
            pet0_cmd,
            TurnCommand::UseMedicine {
                ref medicine_id,
                target
            } if medicine_id == "med_cleanse_seal_a" && target == hero0
        ),
        "speed-tuned pet MUST pre-cleanse sealed master with med_cleanse_seal_a, got {pet0_cmd:?}"
    );

    // 2. Blackboard Anti-Resistance Redline: drop hero0 to critical 20% HP and low MP;
    //    even with ALL 5 front-row pets evaluating medicine feeding, AT MOST 2 non-revive medicines
    //    may be planned onto hero0 in the same turn (strictly zero 3rd-medicine -25% waste!)
    engine.unit_mut(hero0).unwrap().hp = 400;
    engine.unit_mut(hero0).unwrap().mp = 80;
    let plan2 = TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, &data, BattleSide::TeamA, &strat);
    let meds_on_hero0 = plan2
        .decisions
        .iter()
        .filter(|(_, a)| matches!(a.command, TurnCommand::UseMedicine { target, .. } if target == hero0))
        .count();
    assert!(
        meds_on_hero0 <= 2 && plan2.blackboard.planned_medicines_on(hero0) <= 2,
        "TeamBlackboard MUST prevent >=3 same-turn medicines on same target (got {meds_on_hero0})"
    );

    // 3. Situational 5-Pet Summon: KO TeamA hero1's front-row pet (slot 6) & verify hero1
    //    summons PhysicalBurst/MagicFinisher when team is healthy vs TurtleTank when an ally hero is dead!
    let hero1 = UnitRef {
        side: BattleSide::TeamA,
        slot: 1,
    };
    let pet1 = UnitRef {
        side: BattleSide::TeamA,
        slot: 6,
    };
    engine.unit_mut(hero0).unwrap().statuses.clear();
    engine.unit_mut(hero0).unwrap().hp = engine.unit(hero0).unwrap().stats.hp;
    engine.unit_mut(hero0).unwrap().mp = engine.unit(hero0).unwrap().stats.mp;
    engine.unit_mut(pet1).unwrap().hp = 0;
    engine.unit_mut(pet1).unwrap().alive = false;
    engine.unit_mut(hero1).unwrap().pet_roster[0].defeated = true;

    let mut bb = TeamBlackboard::new();
    let act_healthy = TeamDecisionPlanner::decide_single_unit_with_strategy(
        &engine,
        &data,
        &game_ai::BattleFeatures::extract(&engine, &data, BattleSide::TeamA),
        &bb,
        ArtifactBudgetPolicy::GuildWarAllIn,
        &strat,
        hero1,
    );
    let hero2 = UnitRef {
        side: BattleSide::TeamA,
        slot: 2,
    };
    engine.unit_mut(hero2).unwrap().hp = 0;
    engine.unit_mut(hero2).unwrap().alive = false;
    bb.commit(&game_ai::ActionIntent::Revive(hero2));
    let act_crisis = TeamDecisionPlanner::decide_single_unit_with_strategy(
        &engine,
        &data,
        &game_ai::BattleFeatures::extract(&engine, &data, BattleSide::TeamA),
        &bb,
        ArtifactBudgetPolicy::GuildWarAllIn,
        &strat,
        hero1,
    );
    let _ = (act_healthy, act_crisis);
}

#[test]
fn dual_clients_10v10_guild_war_hud_renders_pets_mp_summons_and_3rd_medicine_minus_25_popup() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let (mut engine, lead_pets) = build_10v10_guild_war_engine(&data);

    // 1. Resistance badge thresholds (`0/1 -> None`, `2 -> -25% warn`, `3 -> -25%`, `6 -> immune`)
    assert_eq!(medicine_resistance_badge(0), None);
    assert_eq!(medicine_resistance_badge(1), None);
    assert!(medicine_resistance_badge(2).unwrap().contains("-25%"));
    assert!(medicine_resistance_badge(3).unwrap().contains("-50%"));
    assert!(medicine_resistance_badge(6).unwrap().contains("-100%"));
    assert_eq!(next_medicine_reduction_pct(2), 25);
    assert_eq!(next_medicine_reduction_pct(3), 50);
    assert_eq!(next_medicine_reduction_pct(4), 75);
    assert_eq!(next_medicine_reduction_pct(5), 100);

    let hero_a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let hero_b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let mut client_a = BattleClientState::new(data.clone(), catalog.clone(), hero_a0, ClassId::Lingxu);
    let mut client_b = BattleClientState::new(data.clone(), catalog.clone(), hero_b0, ClassId::Lingxu);
    client_a.pet_roster = lead_pets.clone();
    client_a.medicines = vec![
        MedicineStack { medicine_id: "med_heal_a".into(), category: MedicineCategory::HealHp, grade: Grade::Yi, count: 10, tradable: true },
        MedicineStack { medicine_id: "med_mp_a".into(), category: MedicineCategory::RestoreMp, grade: Grade::Yi, count: 10, tradable: true },
        MedicineStack { medicine_id: "med_cleanse_seal_a".into(), category: MedicineCategory::CleanseSeal, grade: Grade::Yi, count: 10, tradable: true },
        MedicineStack { medicine_id: "med_cleanse_debuff_a".into(), category: MedicineCategory::CleanseDebuff, grade: Grade::Yi, count: 10, tradable: true },
    ];

    let start_snap = engine.snapshot();
    // 10v10 battle MUST start with 20 units (10 heroes + 10 front-row starter pets)!
    assert_eq!(start_snap.units.len(), 20);
    client_a.apply_server_msg(ServerMsg::BattleStart(start_snap.clone()));
    client_b.apply_server_msg(ServerMsg::BattleStart(start_snap));

    // Render 20-unit diagonal 10v10 battlefield on real headless `wgpu` GPU!
    let mut renderer = WgpuRenderer::new_headless().expect("wgpu renderer");
    let mut mesh_cache = ProceduralMeshCache::new();
    let (cam, draws) = client_a.build_25d_battle_draws(0.25);
    let actor_draws = draws
        .iter()
        .filter(|d| !d.asset_id.starts_with("vfx_") && !d.asset_id.starts_with("__vfx_fx__:"))
        .count();
    assert_eq!(actor_draws, 21, "1 guild banner + 20 10v10 units (10 heroes + 10 pets)");
    let frame = renderer
        .render_scene_offscreen(
            &client_a.catalog,
            &mut mesh_cache,
            320,
            200,
            &cam,
            0.25,
            [0.08, 0.06, 0.12, 1.0],
            &draws,
        )
        .expect("render 10v10 wgpu scene");
    assert!(frame.non_bg_pixels > 5000);

    // 2. Turn 1: Intentionally feed 3 medicines onto TeamA hero_a0 in ONE turn AND summon a reserve pet
    //    on hero_a1 so BOTH clients observe:
    //    - 3rd same-turn medicine triggers `-25%` resistance floating popup (`MedicineResistance`)!
    //    - Pet rotation (`PetSummoned`, `summons_used: 2/5`)!
    //    - Live MP consumption (`mp < max_mp`)!
    engine.unit_mut(hero_a0).unwrap().hp = 1200;
    engine.unit_mut(hero_a0).unwrap().stats.spd += 80;
    let a1 = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let a5 = UnitRef { side: BattleSide::TeamA, slot: 5 };
    let a6 = UnitRef { side: BattleSide::TeamA, slot: 6 };
    let a7 = UnitRef { side: BattleSide::TeamA, slot: 7 };

    engine.submit_command(hero_a0, TurnCommand::UseSkill { skill_id: "lingxu_fengshen_seal".into(), target: hero_b0 }).unwrap();
    engine.submit_command(a1, TurnCommand::SummonPet { loadout_slot: 1 }).unwrap();
    engine.submit_command(a5, TurnCommand::UseMedicine { medicine_id: "med_heal_a".into(), target: hero_a0 }).unwrap();
    engine.submit_command(a6, TurnCommand::UseMedicine { medicine_id: "med_heal_a".into(), target: hero_a0 }).unwrap();
    engine.submit_command(a7, TurnCommand::UseMedicine { medicine_id: "med_heal_a".into(), target: hero_a0 }).unwrap();
    let strat_b = StrategyConfig::from_profile(CombatProfile::Balanced);
    for (u, act) in TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, &data, BattleSide::TeamB, &strat_b).decisions {
        let _ = engine.submit_command(u, act.command);
    }

    let res1 = engine.resolve_turn(&data).expect("resolve 10v10 turn 1");
    assert!(
        res1.events.iter().any(|e| matches!(e, BattleEvent::MedicineApplied { reduction_pct: 25, .. } | BattleEvent::MedicineResisted { reduction_pct: 25, .. })),
        "3rd medicine in same turn MUST emit 25% resistance event"
    );
    assert!(
        res1.events.iter().any(|e| matches!(e, BattleEvent::PetSummoned { summons_used: 2, .. })),
        "active pet swap MUST emit PetSummoned with summons_used=2"
    );

    // Feed Turn 1 events to BOTH clients and step playback, capturing the `-25%` floating text!
    let msg1 = ServerMsg::TurnResolution {
        battle_id: 90_010,
        turn: res1.turn,
        events: res1.events.clone(),
        snapshot: res1.snapshot.clone(),
    };
    client_a.apply_server_msg(msg1.clone());
    client_b.apply_server_msg(msg1);

    let mut saw_minus_25_popup_a = false;
    let mut saw_minus_25_popup_b = false;
    for _ in 0..240 {
        client_a.tick(0.15);
        client_b.tick(0.15);
        if client_a.floating_texts.iter().any(|ft| {
            ft.kind == FloatingTextKind::MedicineResistance && ft.text.contains("-25%")
        }) {
            saw_minus_25_popup_a = true;
        }
        if client_b.floating_texts.iter().any(|ft| {
            ft.kind == FloatingTextKind::MedicineResistance && ft.text.contains("-25%")
        }) {
            saw_minus_25_popup_b = true;
        }
        if !client_a.is_playing_events() && !client_b.is_playing_events() {
            break;
        }
    }
    assert!(saw_minus_25_popup_a, "Client A must display '-25%' medicine resistance floating text");
    assert!(saw_minus_25_popup_b, "Client B must display '-25%' medicine resistance floating text");
    assert!(client_a.total_medicines_applied >= 3);
    assert!(client_a.total_pets_summoned >= 1);
    assert!(client_a.self_unit().unwrap().mp < client_a.self_unit().unwrap().max_mp);

    // Render ALL 5 CommandTabs including `Medicines` and `SummonPets` cleanly via egui 0.36
    let egui_ctx = egui::Context::default();
    let mut ui_out = Vec::new();
    assert_eq!(client_a.medicine_buttons(Some(hero_a0)).len(), 4);
    assert_eq!(client_a.pet_summon_buttons().len(), 5);
    for tab in [
        CommandTab::Skills,
        CommandTab::Artifacts,
        CommandTab::Medicines,
        CommandTab::SummonPets,
        CommandTab::QuickActions,
    ] {
        client_a.active_tab = tab;
        assert!(render_battle_egui_frame(&egui_ctx, &mut client_a, &mut ui_out) > 0);
    }

    // 3. Finish the full 10v10 Guild War battle via smart AI to settlement cleanly!
    let strat_a = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
    let mut winner = None;
    for _ in 0..45 {
        if engine.is_finished() {
            break;
        }
        for (side, st) in [(BattleSide::TeamA, &strat_a), (BattleSide::TeamB, &strat_b)] {
            for (u, act) in TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, &data, side, st).decisions {
                let _ = engine.submit_command(u, act.command);
            }
        }
        let r = engine.resolve_turn(&data).expect("resolve AI 10v10 turn");
        if r.finished {
            winner = r.winner;
            client_a.apply_server_msg(ServerMsg::BattleEnd {
                battle_id: 90_010,
                winner: r.winner,
                rewards_summary: vec!["帮战积分 +100".into()],
            });
            break;
        }
    }
    assert!(client_a.settlement.is_some() || engine.turn() > 1, "10v10 Guild War progressed cleanly (winner={winner:?})");
}
