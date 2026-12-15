use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use game_client::{
    AssetCatalog, BattleClientState, ProceduralMeshCache, WgpuRenderer, MAX_ACTIVE_STAGES,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, UnitRef,
};

#[test]
fn ten_v_ten_heavy_aoe_stress_test_enforces_pool_bounds_frame_budget_and_zero_leaks() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");

    // 1. Construct full 20-unit (10v10) Guild War battlefield with 18+ persistent Buffs/Debuffs!
    let classes_a = [
        (ClassId::Lingxu, "hero_lingxugong", "青龙·灵虚"),
        (ClassId::Tianjian, "hero_jianxiake", "青龙·剑尊"),
        (ClassId::Xuanlei, "hero_longtaizi", "青龙·玄雷"),
        (ClassId::Jishi, "hero_xuancaie", "青龙·济世"),
        (ClassId::Tianjian, "hero_jianxiake", "青龙·破军"),
    ];
    let classes_b = [
        (ClassId::Lingxu, "hero_lingxugong", "白虎·灵虚"),
        (ClassId::Tianjian, "hero_jianxiake", "白虎·狂剑"),
        (ClassId::Xuanlei, "hero_longtaizi", "白虎·雷神"),
        (ClassId::Jishi, "hero_xuancaie", "白虎·妙手"),
        (ClassId::Xuanlei, "hero_longtaizi", "白虎·业火"),
    ];
    let status_sets: &[&[&str]] = &[
        &["shield", "spd_up"],
        &["phys_immune", "patk_pdef_up"],
        &["matk_crit_up", "counter_stance"],
        &["seal_immune", "magic_dmg_reduce"],
        &["delayed_strike", "phys_dmg_reduce"],
        &["seal_magic", "def_down_major"],
        &["seal_both", "burn"],
        &["chaos", "anti_heal"],
        &["seal_artifact", "mdef_down"],
        &["seal_medicine", "spd_down"],
    ];

    let mut units = Vec::with_capacity(20);
    for (slot, (cid, aid, name)) in classes_a.iter().enumerate() {
        let sts = status_sets[slot]
            .iter()
            .map(|k| StatusEffectView { key: (*k).into(), remaining_turns: 2, value: 0 })
            .collect();
        units.push(BattleUnitSnapshot {
            unit_ref: UnitRef { side: BattleSide::TeamA, slot: slot as u8 },
            name: (*name).into(),
            class_id: Some(*cid),
            is_pet: false,
            asset_id: (*aid).into(),
            hp: 2600, max_hp: 2600, mp: 1800, max_mp: 1800, rage: 140, max_rage: 150,
            shield: if slot == 0 { 420 } else { 0 },
            alive: true, summons_used: 1, medicines_used: 0, turn_medicines_taken: 0,
            statuses: sts,
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        });
        units.push(BattleUnitSnapshot {
            unit_ref: UnitRef { side: BattleSide::TeamA, slot: (slot + 5) as u8 },
            name: format!("灵兽A{}", slot + 1),
            class_id: None,
            is_pet: true,
            asset_id: if slot % 2 == 0 { "pet_paopao" } else { "pet_jiao_long" }.into(),
            hp: 1500, max_hp: 1500, mp: 400, max_mp: 400, rage: 0, max_rage: 100,
            shield: 0, alive: true, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
            statuses: vec![],
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        });
    }
    for (slot, (cid, aid, name)) in classes_b.iter().enumerate() {
        let sts = status_sets[5 + slot]
            .iter()
            .map(|k| StatusEffectView { key: (*k).into(), remaining_turns: 2, value: 0 })
            .collect();
        units.push(BattleUnitSnapshot {
            unit_ref: UnitRef { side: BattleSide::TeamB, slot: slot as u8 },
            name: (*name).into(),
            class_id: Some(*cid),
            is_pet: false,
            asset_id: (*aid).into(),
            hp: 2600, max_hp: 2600, mp: 1800, max_mp: 1800, rage: 130, max_rage: 150,
            shield: if slot == 0 { 300 } else { 0 },
            alive: true, summons_used: 1, medicines_used: 0, turn_medicines_taken: 0,
            statuses: sts,
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        });
        units.push(BattleUnitSnapshot {
            unit_ref: UnitRef { side: BattleSide::TeamB, slot: (slot + 5) as u8 },
            name: format!("灵兽B{}", slot + 1),
            class_id: None,
            is_pet: true,
            asset_id: if slot % 2 == 0 { "pet_xixuegui" } else { "pet_dahaigui" }.into(),
            hp: 1500, max_hp: 1500, mp: 400, max_mp: 400, rage: 0, max_rage: 100,
            shield: 0, alive: true, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
            statuses: vec![],
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        });
    }

    let snap = BattleSnapshot {
        battle_id: 99_901,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 2026,
        units,
        encounter_summary: None,
    };

    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let mut client = BattleClientState::new(data.clone(), catalog.clone(), self_ref, ClassId::Tianjian);
    client.talent_ranks.insert("tj_aoe_focus".into(), 2);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    // 2. Heavy 10v10 AOE Stress Turn: back-to-back multi-target skills + S-grade Artifacts!
    let mut events = Vec::new();
    // Xuanlei 5-target 九天玄雷
    events.push(BattleEvent::SkillCast {
        actor: UnitRef { side: BattleSide::TeamA, slot: 2 },
        skill_id: "xuanlei_sky_thunder".into(),
        mp_spent: 125,
    });
    for s in 0..5u8 {
        events.push(BattleEvent::DamageDealt {
            actor: UnitRef { side: BattleSide::TeamA, slot: 2 },
            target: UnitRef { side: BattleSide::TeamB, slot: s },
            amount: 480 + (s as u32) * 35,
            shield_absorbed: if s == 0 { 300 } else { 0 },
            is_crit: s == 0,
            is_magic_combo: s == 2,
            protected_by: None,
        });
    }
    // Tianjian 5-target 千刃飞霜
    events.push(BattleEvent::SkillCast {
        actor: UnitRef { side: BattleSide::TeamA, slot: 1 },
        skill_id: "tianjian_frost_blades".into(),
        mp_spent: 130,
    });
    for s in 0..5u8 {
        events.push(BattleEvent::DamageDealt {
            actor: UnitRef { side: BattleSide::TeamA, slot: 1 },
            target: UnitRef { side: BattleSide::TeamB, slot: s },
            amount: 420,
            shield_absorbed: 0,
            is_crit: s == 1,
            is_magic_combo: false,
            protected_by: None,
        });
    }
    // S-grade Artifact 太清玉净瓶 + 破军剑
    events.push(BattleEvent::ArtifactCast {
        actor: UnitRef { side: BattleSide::TeamA, slot: 3 },
        artifact_id: "art_taiqing_vase".into(),
        rage_spent: 100,
        pvp_charge_consumed: true,
        remaining_charges: 4,
    });
    for s in 0..5u8 {
        events.push(BattleEvent::Healed {
            actor: UnitRef { side: BattleSide::TeamA, slot: 3 },
            target: UnitRef { side: BattleSide::TeamA, slot: s },
            amount: 520,
        });
    }
    events.push(BattleEvent::ArtifactCast {
        actor: UnitRef { side: BattleSide::TeamA, slot: 4 },
        artifact_id: "art_pojun_sword".into(),
        rage_spent: 80,
        pvp_charge_consumed: true,
        remaining_charges: 3,
    });
    events.push(BattleEvent::DamageDealt {
        actor: UnitRef { side: BattleSide::TeamA, slot: 4 },
        target: UnitRef { side: BattleSide::TeamB, slot: 2 },
        amount: 920,
        shield_absorbed: 0,
        is_crit: true,
        is_magic_combo: false,
        protected_by: None,
    });

    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 99_901,
        turn: 1,
        events,
        snapshot: snap,
    });

    let mut peak_stages = 0usize;
    let mut peak_draws = 0usize;
    let mut peak_floats = 0usize;
    let mut cpu_tick_total_ms = 0.0f64;

    // Simulate 160 ticks across the entire heavy AOE turn + capture peak wgpu frame
    let mut captured_peak = None;
    for step in 0..160u32 {
        let t0 = Instant::now();
        client.tick(0.032);
        let (cam, draws) = client.build_25d_battle_draws(step as f32 * 0.032);
        cpu_tick_total_ms += t0.elapsed().as_secs_f64() * 1000.0;

        let sc = client.choreographer.active_stage_count();
        assert!(
            sc <= MAX_ACTIVE_STAGES,
            "Choreographer breached MAX_ACTIVE_STAGES cap ({sc} > {MAX_ACTIVE_STAGES})"
        );
        assert!(
            draws.len() <= 240,
            "10v10 draw calls breached budget ({} > 240)",
            draws.len()
        );
        peak_stages = peak_stages.max(sc);
        peak_draws = peak_draws.max(draws.len());
        peak_floats = peak_floats.max(client.floating_texts.len());

        if step == 12 || step == 48 || step == 84 {
            let f = renderer
                .render_scene_offscreen(
                    &catalog,
                    &mut mesh_cache,
                    320,
                    200,
                    &cam,
                    step as f32 * 0.032,
                    [0.05, 0.07, 0.13, 1.0],
                    &draws,
                )
                .expect("render 10v10 stress frame");
            assert!(f.non_bg_pixels > 5000);
            if step == 84 {
                captured_peak = Some((cam, draws));
            }
        }
    }

    let avg_cpu_ms = cpu_tick_total_ms / 160.0;
    assert!(
        avg_cpu_ms < 8.0,
        "10v10 CPU tick + draw build must stay well below 16.6ms 60FPS budget, got {avg_cpu_ms:.2}ms"
    );
    assert!(peak_stages >= 4, "stress turn must spawn rich multi-stage VFX");
    assert!(peak_floats >= 2, "stress turn must emit concurrent combat floats");

    // 3. Finish remaining MengHuan/ShenWu turn playback + 4.0s cooldown and verify ALL transient pools drain to 0!
    for _ in 0..600 {
        if !client.is_playing_events() {
            break;
        }
        client.tick(0.05);
    }
    assert!(!client.is_playing_events(), "stress 10v10 playback must finish cleanly");
    for _ in 0..80 {
        client.tick(0.05);
    }
    assert_eq!(client.choreographer.active_stage_count(), 0, "choreographer leaked stages");
    assert!(client.active_vfx.is_empty(), "active_vfx leaked");
    assert!(client.active_artifact_manifestations.is_empty(), "artifact manifestations leaked");
    assert!(client.floating_texts.is_empty(), "floating_texts leaked");
    assert!(client.unit_hit_flashes.is_empty(), "unit_hit_flashes leaked");
    assert!(client.active_cutin.is_none(), "active_cutin leaked");

    // 4. Optional high-res 640x400 visual acceptance screenshot capture!
    if let Ok(out_dir) = std::env::var("XIANFORGE_CAPTURE_ACCEPTANCE_DIR") {
        let dir = Path::new(&out_dir);
        let _ = std::fs::create_dir_all(dir);

        let save_ppm = |name: &str, rgba: &[u8], w: u32, h: u32| {
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            ppm.reserve((w * h * 3) as usize);
            for px in rgba.as_chunks::<4>().0 {
                ppm.extend_from_slice(&px[0..3]);
            }
            std::fs::write(dir.join(name), ppm).expect("write acceptance ppm");
        };

        // Shot 1-4: 4 Schools' signature skills in live 3D Dojo
        let shots = [
            ("01_lingxu_fengshen.ppm", ClassId::Lingxu, "lingxu_fengshen_seal", 0.30f32),
            ("02_tianjian_frost_5t.ppm", ClassId::Tianjian, "tianjian_frost_blades", 0.34f32),
            ("03_xuanlei_fire_lotus.ppm", ClassId::Xuanlei, "xuanlei_chiyang_lotus", 0.32f32),
            ("04_jishi_revive_lotus.ppm", ClassId::Jishi, "jishi_revive_dew", 0.32f32),
        ];
        for (fname, cid, sk, advance_s) in shots {
            let mut tr = BTreeMap::new();
            tr.insert("tj_aoe_focus".into(), 2u8);
            let (mut dojo, _, _, _, _) =
                BattleClientState::build_skill_dojo_preview(data.clone(), catalog.clone(), cid, sk, tr)
                    .expect("dojo shot");
            let ticks = (advance_s / 0.02) as usize;
            for _ in 0..ticks {
                dojo.tick(0.02);
            }
            let (cam, mut draws) = dojo.build_25d_battle_draws(advance_s);
            let mut full = Vec::new();
            game_client::append_battle_arena_draws(&mut full, &catalog, "M01", advance_s);
            if !draws.is_empty() && draws[0].asset_id == "scene_guild_banner" {
                draws.remove(0);
            }
            full.extend(draws);
            let frame = renderer
                .render_scene_offscreen(&catalog, &mut mesh_cache, 640, 400, &cam, advance_s, [0.06, 0.08, 0.14, 1.0], &full)
                .expect("render dojo acceptance shot");
            save_ppm(fname, &frame.rgba, frame.width, frame.height);
        }

        // Shot 5: 10v10 Guild War peak AOE + S-artifact 3D manifestation + 18+ persistent Buffs!
        if let Some((cam, mut draws)) = captured_peak {
            let mut full = Vec::new();
            game_client::append_battle_arena_draws(&mut full, &catalog, "M06", 2.68);
            if !draws.is_empty() && draws[0].asset_id == "scene_guild_banner" {
                draws.remove(0);
            }
            full.extend(draws);
            let frame = renderer
                .render_scene_offscreen(&catalog, &mut mesh_cache, 640, 400, &cam, 2.68, [0.07, 0.06, 0.12, 1.0], &full)
                .expect("render 10v10 acceptance shot");
            save_ppm("05_guildwar_10v10_artifact_buffs.ppm", &frame.rgba, frame.width, frame.height);
        }

        // Shot 6: 3D Pre-Aim 5-target ground circles + marching parabolic trajectory arc!
        client.set_hovered_skill(Some("tianjian_frost_blades".into()));
        let (cam_aim, mut draws_aim) = client.build_25d_battle_draws(0.42);
        let mut full_aim = Vec::new();
        game_client::append_battle_arena_draws(&mut full_aim, &catalog, "M06", 0.42);
        if !draws_aim.is_empty() && draws_aim[0].asset_id == "scene_guild_banner" {
            draws_aim.remove(0);
        }
        full_aim.extend(draws_aim);
        let frame_aim = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, 640, 400, &cam_aim, 0.42, [0.07, 0.06, 0.12, 1.0], &full_aim)
            .expect("render pre-aim acceptance shot");
        save_ppm("06_preaim_5target_arc.ppm", &frame_aim.rgba, frame_aim.width, frame_aim.height);
    }
}
