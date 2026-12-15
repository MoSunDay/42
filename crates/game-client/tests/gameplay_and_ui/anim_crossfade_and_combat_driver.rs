use game_client::{
    compile_model_to_gpu_mesh, evaluate_blended_bone_palette, evaluate_bone_palette,
    AnimBlendRequest, AssetCatalog, BattleClientState, Camera25D, ProceduralMeshCache,
    SceneDrawRequest, WgpuRenderer,
};
use game_data::{ClassId, GameData, MedicineCategory};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, TurnCommand, UnitRef,
};
use xianforge_core::builders::face::FACE_EXPR_BONES;
use xianforge_core::core::math3d::Vec3;

fn mk_unit(side: BattleSide, slot: u8, asset_id: &str, hp: u32, max_hp: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet: slot >= 5,
        name: format!("{asset_id}#{slot}"),
        class_id: if slot < 5 { Some(ClassId::Tianjian) } else { None },
        asset_id: asset_id.to_string(),
        hp,
        max_hp,
        mp: 200,
        max_mp: 200,
        rage: 40,
        max_rage: 150,
        shield: 0,
        alive: hp > 0,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: Default::default(),
        party_effect: Default::default(),
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
}

#[test]
fn crossfade_blends_skeleton_smoothly_without_shrinking_facial_expressions() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let hero = catalog.compile_visual("hero_jianxiake").expect("compile hero");
    let mesh = compile_model_to_gpu_mesh(&hero);

    let p_attack = evaluate_bone_palette(&hero, &mesh.bone_names, Some("attack"), 0.25);
    let p_idle = evaluate_bone_palette(&hero, &mesh.bone_names, Some("idle"), 0.0);

    let b0 = AnimBlendRequest { from_anim: "attack".into(), from_time_sec: 0.25, weight: 0.0, additive: None };
    let b50 = AnimBlendRequest { from_anim: "attack".into(), from_time_sec: 0.25, weight: 0.5, additive: None };
    let b100 = AnimBlendRequest { from_anim: "attack".into(), from_time_sec: 0.25, weight: 1.0, additive: None };

    let p0 = evaluate_blended_bone_palette(&hero, &mesh.bone_names, Some("idle"), 0.0, Some(&b0));
    let p50 = evaluate_blended_bone_palette(&hero, &mesh.bone_names, Some("idle"), 0.0, Some(&b50));
    let p100 = evaluate_blended_bone_palette(&hero, &mesh.bone_names, Some("idle"), 0.0, Some(&b100));

    let arm_r_idx = mesh.bone_names.iter().position(|b| b == "arm_r").unwrap();
    assert_eq!(p0.bones[arm_r_idx], p_attack.bones[arm_r_idx], "weight=0 must match from_anim");
    assert_eq!(p100.bones[arm_r_idx], p_idle.bones[arm_r_idx], "weight=1 must match to_anim");
    assert_ne!(p50.bones[arm_r_idx], p_attack.bones[arm_r_idx], "weight=0.5 must blend away from source");
    assert_ne!(p50.bones[arm_r_idx], p_idle.bones[arm_r_idx], "weight=0.5 must not snap straight to target");

    // Verify facial expressions stay strictly binary-gated (1 active at full scale, 4 zeroed) across all weights!
    for w in [0.0f32, 0.20, 0.34, 0.36, 0.50, 0.85, 1.0] {
        let br = AnimBlendRequest { from_anim: "attack".into(), from_time_sec: 0.25, weight: w, additive: None };
        let pal = evaluate_blended_bone_palette(&hero, &mesh.bone_names, Some("idle"), 0.0, Some(&br));
        let mut active_count = 0usize;
        for fb in FACE_EXPR_BONES {
            let idx = mesh.bone_names.iter().position(|b| b == fb).unwrap();
            let m = pal.bones[idx];
            let norm = m[0][0].abs() + m[1][1].abs() + m[2][2].abs();
            if norm > 0.5 {
                active_count += 1;
            } else {
                assert!(norm < 1e-5, "face bone {fb} partially scaled at w={w}: norm={norm}");
            }
        }
        assert_eq!(active_count, 1, "exactly 1 facial expression must be visible at w={w}");
    }

    // Creature without extended clips must gracefully fall back without panicking
    let pet = catalog.compile_visual("pet_paopao").expect("compile pet");
    let pet_mesh = compile_model_to_gpu_mesh(&pet);
    for req in ["dash", "guard", "sealed", "weak_idle", "revive", "victory", "dodge", "use_item"] {
        let pal = evaluate_blended_bone_palette(&pet, &pet_mesh.bone_names, Some(req), 0.2, None);
        assert!(pal.bones[0][0][0].is_finite());
    }

    // Render a live cross-fading hero through headless WGPU to verify end-to-end GPU pipeline
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut req = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    req.anim_name = Some("idle".into());
    req.anim_blend = Some(b50);
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.72, 0.0),
        half_height: 1.15,
        yaw_deg: 20.0,
        pitch_deg: 25.0, roll_deg: 0.0,
        distance: 14.0,
        outline_px: 1.2,
        vignette_strength: 0.0,
    };
    let frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 160, 160, &cam, 0.2, [0.05, 0.07, 0.12, 1.0], &[req])
        .expect("render crossfade frame");
    assert!(frame.non_bg_pixels > 800, "cross-fade hero must render cleanly on GPU");
}

#[test]
fn battle_client_auto_drives_all_modern_combat_states_with_crossfade() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let ally = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let ally_guard = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let enemy = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let enemy_weak = UnitRef { side: BattleSide::TeamB, slot: 1 };

    let mut client = BattleClientState::new(data, catalog, ally, ClassId::Tianjian);
    let mut sealed_enemy = mk_unit(BattleSide::TeamB, 1, "hero_longtaizi", 180, 1000);
    sealed_enemy.statuses.push(StatusEffectView {
        key: "seal_magic".into(),
        remaining_turns: 2,
        value: 0,
    });
    let snap = BattleSnapshot {
        battle_id: 901,
        context: BattleContext::PveActivity { activity_id: "test".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 42,
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "hero_jianxiake", 1000, 1000),
            mk_unit(BattleSide::TeamA, 1, "hero_xuancaie", 200, 1000), // 20% HP -> weak_idle
            mk_unit(BattleSide::TeamB, 0, "hero_lingxugong", 1000, 1000),
            sealed_enemy,
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    // 1. Base states: healthy -> idle, <=25% HP -> weak_idle, sealed -> sealed
    assert_eq!(client.desired_unit_anim(client.unit_snapshot(ally).unwrap(), 0.0).0, "idle");
    assert_eq!(client.desired_unit_anim(client.unit_snapshot(ally_guard).unwrap(), 0.0).0, "weak_idle");
    assert_eq!(client.desired_unit_anim(client.unit_snapshot(enemy_weak).unwrap(), 0.0).0, "sealed");

    // 2. Defend command -> ally switches to `guard` with smooth cross-fade!
    client.tick(0.05);
    client.submit_command(TurnCommand::Defend, None).expect("submit defend");
    client.tick(0.04);
    assert_eq!(client.desired_unit_anim(client.unit_snapshot(ally).unwrap(), 0.1).0, "guard");
    let (_, draws) = client.build_25d_battle_draws(0.1);
    let ally_draw = draws.iter().find(|d| d.asset_id == "hero_jianxiake").unwrap();
    assert_eq!(ally_draw.anim_name.as_deref(), Some("guard"));
    assert!(ally_draw.anim_blend.is_some(), "transition idle -> guard must emit active AnimBlendRequest");

    // 3. Playback sequence covering melee dash->attack->walk, dodge, hit, dead, revive, use_item, victory!
    let mut end_snap = snap.clone();
    end_snap.turn = 2;
    end_snap.units[2].hp = 0;
    end_snap.units[2].alive = false;
    let events = vec![
        BattleEvent::TurnEnded { turn: 1 },
        BattleEvent::SkillCast { actor: ally, skill_id: "tianjian_triple_slash".into(), mp_spent: 20 },
        BattleEvent::DamageDealt {
            actor: ally,
            target: enemy,
            amount: 450,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: Some(ally_guard),
        },
        BattleEvent::StatusApplied {
            actor: enemy,
            target: ally,
            status_key: "seal_magic".into(),
            turns: 2,
            resisted: true,
        },
        BattleEvent::UnitDefeated { unit: enemy },
        BattleEvent::Revived { actor: ally_guard, target: enemy, hp_restored: 300 },
        BattleEvent::MedicineApplied {
            actor: ally_guard,
            target: ally,
            medicine_id: "med_heal_basic".into(),
            category: MedicineCategory::HealHp,
            battle_count: 1,
            turn_count: 1,
            reduction_pct: 0,
            effective_value: 200,
            succeeded: true,
        },
        BattleEvent::UnitDefeated { unit: enemy },
        BattleEvent::BattleFinished { winner: Some(BattleSide::TeamA), total_turns: 2 },
    ];
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 901,
        turn: 1,
        events,
        snapshot: end_snap,
    });

    let mut seen_anims = std::collections::HashSet::new();
    let mut saw_crossfade = false;
    for step in 0..220 {
        client.tick(0.04);
        let (_, draws) = client.build_25d_battle_draws(step as f32 * 0.04);
        for d in &draws {
            if let Some(a) = &d.anim_name {
                seen_anims.insert(a.clone());
            }
            if d.anim_blend.is_some() {
                saw_crossfade = true;
            }
        }
    }

    for expected in ["dash", "attack_combo_1", "walk", "guard", "hit_heavy", "dodge", "dead", "revive", "use_item", "victory"] {
        assert!(
            seen_anims.contains(expected),
            "Expected battle driver to play '{expected}', saw: {seen_anims:?}"
        );
    }
    assert!(saw_crossfade, "Expected active cross-fade blending during battle state transitions");

    // Post-battle: winning hero holds `victory`, defeated enemy holds `dead` at t=999
    assert_eq!(client.desired_unit_anim(client.unit_snapshot(ally).unwrap(), 10.0).0, "victory");
    let (enemy_anim, enemy_t) = client.desired_unit_anim(client.unit_snapshot(enemy).unwrap(), 10.0);
    assert_eq!(enemy_anim, "dead");
    assert!(enemy_t > 100.0);
}
