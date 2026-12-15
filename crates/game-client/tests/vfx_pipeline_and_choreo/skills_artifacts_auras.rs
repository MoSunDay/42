use std::collections::BTreeSet;

use game_client::{
    append_persistent_status_auras_for_unit, compile_model_to_gpu_mesh, status_aura_spec,
    AssetCatalog, BattleClientState, Camera25D, ProceduralMeshCache, SceneDrawRequest,
    StatusAuraTier, WgpuRenderer,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

#[test]
fn all_26_class_skills_and_4_passives_have_unique_high_fps_vfx_and_render_on_wgpu() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    let mut unique_skill_vfx = BTreeSet::new();
    let mut total_skills = 0usize;
    for cls in &data.classes.classes {
        for sk in &cls.skills {
            total_skills += 1;
            assert!(
                unique_skill_vfx.insert(sk.vfx_asset_id.clone()),
                "Skill '{}' reuses duplicate vfx_asset_id '{}'",
                sk.id,
                sk.vfx_asset_id
            );
            if sk.id == "jishi_lotus_wrath" {
                assert_eq!(sk.vfx_asset_id, "vfx_jishi_lotus_wrath");
            }
        }
    }
    assert_eq!(total_skills, 26, "Expected 24 core + 2 talent branch skills = 26");
    assert_eq!(unique_skill_vfx.len(), 26, "All 26 active skills must have 100% unique VFX");

    let passive_ids = [
        "vfx_passive_lingxu",
        "vfx_passive_tianjian",
        "vfx_passive_xuanlei",
        "vfx_passive_jishi",
    ];
    let buff_ids = [
        "vfx_buff_shield",
        "vfx_buff_burn",
        "vfx_buff_antiheal",
        "vfx_buff_atk_def",
    ];

    let all_vfx: Vec<String> = unique_skill_vfx
        .into_iter()
        .chain(passive_ids.into_iter().map(str::to_string))
        .chain(buff_ids.into_iter().map(str::to_string))
        .collect();
    assert_eq!(all_vfx.len(), 34);

    for vid in &all_vfx {
        let model = catalog
            .compile_visual(vid)
            .unwrap_or_else(|e| panic!("VFX '{vid}' failed to compile: {e}"));
        let clip = model
            .animations
            .get("play")
            .unwrap_or_else(|| panic!("VFX '{vid}' missing 'play' clip"));
        assert!(
            clip.frames >= 16,
            "VFX '{vid}' expected >= 16 smooth frames, got {}",
            clip.frames
        );
        assert!(
            model.vertex_count() > 50 && model.triangle_count() > 50,
            "VFX '{vid}' mesh too sparse: {} verts / {} tris",
            model.vertex_count(),
            model.triangle_count()
        );
        let compiled = compile_model_to_gpu_mesh(&model);
        assert!(
            !compiled.additive_vertices.is_empty(),
            "VFX '{vid}' must populate Pass 5 additive glow buffers"
        );
    }

    // Render a 4-school new signature VFX showcase on headless wgpu
    let showcase_ids = [
        ("vfx_lingxu_taiyi", [-3.0, 0.25, 0.0]),
        ("vfx_tianjian_pierce_star", [-1.5, 0.25, 0.0]),
        ("vfx_xuanlei_shield_break", [0.0, 0.25, 0.0]),
        ("vfx_jishi_lotus_wrath", [1.5, 0.25, 0.0]),
        ("vfx_jishi_phys_ward", [3.0, 0.25, 0.0]),
        ("vfx_passive_lingxu", [-2.2, 0.30, 1.5]),
        ("vfx_passive_tianjian", [-0.7, 0.30, 1.5]),
        ("vfx_passive_xuanlei", [0.8, 0.30, 1.5]),
        ("vfx_passive_jishi", [2.3, 0.30, 1.5]),
    ];
    let draws: Vec<SceneDrawRequest> = showcase_ids
        .into_iter()
        .map(|(id, pos)| {
            let mut r = SceneDrawRequest::new(id, pos);
            r.anim_name = Some("play".into());
            r.time_sec = 0.42;
            r.cast_shadow = false;
            r.vfx_progress = 0.48;
            r
        })
        .collect();
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.5, 0.5),
        half_height: 3.1,
        yaw_deg: 0.0,
        pitch_deg: 28.0, roll_deg: 0.0,
        distance: 22.0,
        outline_px: 1.0,
        vignette_strength: 0.0,
    };
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 384, 224, &cam, 0.42, [0.04, 0.06, 0.11, 1.0], &draws)
        .expect("render 4-school signature VFX showcase");
    assert!(
        frame.non_bg_pixels > 6000,
        "Expected rich 4-school VFX showcase coverage (>6000 px), got {}",
        frame.non_bg_pixels
    );
}

#[test]
fn all_24_artifacts_manifest_3d_models_and_18_plus_persistent_buffs_layer_cleanly_on_wgpu() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    assert_eq!(data.artifacts.artifacts.len(), 24);

    // 1. Verify ALL 24 tactical artifacts manifest their real distinct 3D model + PVP charge-burn sparks
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let enemy_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
    for art in &data.artifacts.artifacts {
        assert!(catalog.has_visual(&art.asset_id), "Artifact '{}' missing 3D model '{}'", art.id, art.asset_id);
        let mut client = BattleClientState::new(data.clone(), catalog.clone(), self_ref, ClassId::Tianjian);
        let snap = BattleSnapshot {
            battle_id: 7700,
            context: BattleContext::PvpWild { map_id: "M06".into() },
            turn: 1,
            turn_deadline_secs: 99,
            seed: 99,
            units: vec![
                BattleUnitSnapshot {
                    unit_ref: self_ref,
                    name: "法器试演".into(),
                    class_id: Some(ClassId::Tianjian),
                    is_pet: false,
                    asset_id: "hero_jianxiake".into(),
                    hp: 2000, max_hp: 2000, mp: 1000, max_mp: 1000,
                    rage: 150, max_rage: 150, shield: 0, alive: true,
                    summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                    statuses: Vec::new(),
                    formation_pos: Default::default(),
                    party_effect: Default::default(),
                    equipped_appearances: Vec::new(),
                    appearance: None,
                    pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                },
                BattleUnitSnapshot {
                    unit_ref: enemy_ref,
                    name: "靶位".into(),
                    class_id: Some(ClassId::Xuanlei),
                    is_pet: false,
                    asset_id: "hero_longtaizi".into(),
                    hp: 2000, max_hp: 2000, mp: 1000, max_mp: 1000,
                    rage: 80, max_rage: 150, shield: 0, alive: true,
                    summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                    statuses: Vec::new(),
                    formation_pos: Default::default(),
                    party_effect: Default::default(),
                    equipped_appearances: Vec::new(),
                    appearance: None,
                    pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
                },
            ],
        encounter_summary: None,
    };
        client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
        client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 7700,
            turn: 1,
            events: vec![BattleEvent::ArtifactCast {
                actor: self_ref,
                artifact_id: art.id.clone(),
                rage_spent: art.rage_cost,
                pvp_charge_consumed: true,
                remaining_charges: 4,
            }],
            snapshot: snap,
        });
        client.tick(0.15);
        assert_eq!(client.active_artifact_manifestations.len(), 1, "Artifact '{}' must summon 3D model", art.id);
        let (_, draws) = client.build_25d_battle_draws(0.15);
        assert!(
            draws.iter().any(|d| d.asset_id == art.asset_id),
            "Artifact '{}' must emit real 3D draw for '{}'",
            art.id,
            art.asset_id
        );
        // Advance past 70% lifetime -> PVP charge burn sparks must emit!
        client.tick(0.55);
        assert!(
            client.active_artifact_manifestations.is_empty()
                || client.active_artifact_manifestations[0].burn_sparks_emitted,
            "PVP artifact '{}' must emit charge-burn dissipation sparks",
            art.id
        );
    }

    // 2. Verify 22+ canonical status keys resolve across Overhead / Body / Ground tiers
    let status_keys = [
        "seal_both", "seal_magic", "seal_magic_and_shred", "seal_magic_artifact_and_shred",
        "seal_artifact", "seal_medicine", "chaos", "rest",
        "phys_immune", "magic_immune", "magic_dmg_reduce", "phys_dmg_reduce",
        "shield", "counter_stance", "seal_immune", "delayed_strike", "matk_crit_up",
        "burn", "anti_heal", "def_down_major", "spd_down", "spd_up",
        "patk_pdef_up", "matk_mdef_up",
    ];
    let mut overhead_n = 0;
    let mut body_n = 0;
    let mut ground_n = 0;
    for k in status_keys {
        let spec = status_aura_spec(k).unwrap_or_else(|| panic!("Missing persistent aura spec for '{k}'"));
        match spec.tier {
            StatusAuraTier::OverheadControl => overhead_n += 1,
            StatusAuraTier::BodyProtection => body_n += 1,
            StatusAuraTier::GroundFoot => ground_n += 1,
        }
    }
    assert!(overhead_n >= 6 && body_n >= 8 && ground_n >= 6);

    // 3. Verify 3-tier spatial cap: unit with 7 stacked statuses emits at most 3 non-overlapping auras
    let stacked_unit = BattleUnitSnapshot {
        unit_ref: self_ref,
        name: "满状态修士".into(),
        class_id: Some(ClassId::Jishi),
        is_pet: false,
        asset_id: "hero_xuancaie".into(),
        hp: 1600, max_hp: 2000, mp: 900, max_mp: 1200,
        rage: 120, max_rage: 150, shield: 450, alive: true,
        summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
        statuses: vec![
            StatusEffectView { key: "seal_both".into(), remaining_turns: 2, value: 0 },
            StatusEffectView { key: "chaos".into(), remaining_turns: 1, value: 0 },
            StatusEffectView { key: "phys_immune".into(), remaining_turns: 1, value: 100 },
            StatusEffectView { key: "counter_stance".into(), remaining_turns: 1, value: 0 },
            StatusEffectView { key: "burn".into(), remaining_turns: 2, value: 120 },
            StatusEffectView { key: "anti_heal".into(), remaining_turns: 2, value: 0 },
            StatusEffectView { key: "spd_up".into(), remaining_turns: 3, value: 10 },
        ],
        formation_pos: Default::default(),
        party_effect: Default::default(),
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    };
    let mut tier_draws = Vec::new();
    let emitted = append_persistent_status_auras_for_unit(&stacked_unit, [0.0, 0.0, 0.0], 1.2, &mut tier_draws);
    assert_eq!(emitted, 3, "Unit with 7 statuses must emit strictly 3 spatially separated tier draws");
    // Dead unit must emit 0 persistent auras!
    let mut dead_unit = stacked_unit.clone();
    dead_unit.alive = false;
    let mut dead_draws = Vec::new();
    assert_eq!(append_persistent_status_auras_for_unit(&dead_unit, [0.0, 0.0, 0.0], 1.2, &mut dead_draws), 0);

    // 4. Render live S-grade 归墟造化葫 manifestation + multi-buff units on headless wgpu!
    let mut showcase = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Jishi);
    let snap = BattleSnapshot {
        battle_id: 8800,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M10".into() },
        turn: 2,
        turn_deadline_secs: 99,
        seed: 42,
        units: vec![
            stacked_unit,
            BattleUnitSnapshot {
                unit_ref: enemy_ref,
                name: "被封强敌".into(),
                class_id: Some(ClassId::Lingxu),
                is_pet: false,
                asset_id: "hero_lingxugong".into(),
                hp: 1400, max_hp: 2000, mp: 800, max_mp: 1000,
                rage: 60, max_rage: 150, shield: 300, alive: true,
                summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
                statuses: vec![
                    StatusEffectView { key: "seal_magic_and_shred".into(), remaining_turns: 3, value: 0 },
                    StatusEffectView { key: "anti_heal".into(), remaining_turns: 2, value: 0 },
                ],
                formation_pos: Default::default(),
                party_effect: Default::default(),
                equipped_appearances: Vec::new(),
                appearance: None,
                pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
            },
        ],
        encounter_summary: None,
    };
    showcase.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    showcase.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 8800,
        turn: 2,
        events: vec![
            BattleEvent::ArtifactCast {
                actor: self_ref,
                artifact_id: "art_guixu_gourd".into(),
                rage_spent: 150,
                pvp_charge_consumed: true,
                remaining_charges: 5,
            },
            BattleEvent::StatusCleansed {
                actor: self_ref,
                target: enemy_ref,
                removed_keys: vec!["anti_heal".into()],
            },
        ],
        snapshot: snap,
    });
    showcase.tick(0.22);
    let (cam, draws) = showcase.build_25d_battle_draws(0.22);
    assert!(draws.iter().any(|d| d.asset_id == "item_huanhun_gourd"));
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 320, 200, &cam, 0.22, [0.05, 0.07, 0.13, 1.0], &draws)
        .expect("render artifact 3D manifestation + persistent status auras");
    assert!(frame.non_bg_pixels > 4500);
}
