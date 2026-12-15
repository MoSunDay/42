use game_client::{
    compile_synthetic_vfx_mesh, diagonal_formation_pos, recipe_for_skill, AssetCatalog,
    BattleClientState, Camera25D, ProceduralMeshCache, SceneDrawRequest, SkillVfxChoreographer,
    WgpuRenderer, MAX_ACTIVE_STAGES,
};
use game_data::{ClassId, GameData, SkillKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

#[test]
fn wgpu_five_pipelines_render_all_five_skill_vfx_shaders_with_additive_luminance() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("initialize wgpu 5-pipeline renderer");

    // Verify all synthetic VFX mesh families compile cleanly with expected additive / translucent buffers
    for spec in [
        "circle:bagua",
        "circle:lotus",
        "circle:thunder",
        "circle:sword",
        "circle:afterglow",
        "slash:crescent",
        "slash:cross",
        "slash:thrust",
        "slash:wave",
        "barrier:dome",
        "barrier:prism",
        "barrier:ring",
        "burst:sparks",
        "burst:petals",
        "burst:thunder",
        "burst:shards",
        "burst:feathers",
        "burst:heal",
        "orb:fire",
        "orb:thunder",
        "beam:lightning",
        "beam:holy",
    ] {
        let compiled = compile_synthetic_vfx_mesh(spec).expect("compile synthetic VFX mesh");
        assert!(
            !compiled.additive_vertices.is_empty() && !compiled.additive_indices.is_empty(),
            "Synthetic VFX '{spec}' must populate Pass 5 additive buffers"
        );
    }

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.55, 0.0),
        half_height: 2.8,
        yaw_deg: 0.0,
        pitch_deg: 32.0, roll_deg: 0.0,
        distance: 22.0,
        outline_px: 1.1,
        vignette_strength: 0.0,
    };
    let clear = [0.05, 0.07, 0.13, 1.0];

    // Baseline: hero + arena floor only (no VFX)
    let base_draws = vec![
        {
            let mut r = SceneDrawRequest::new("__arena__:M06", [0.0, 0.0, 0.0]);
            r.anim_name = None;
            r.cast_shadow = false;
            r
        },
        SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]),
    ];
    let frame_base = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &camera, 0.20, clear, &base_draws)
        .expect("render baseline frame");

    // Full 5-shader VFX stack: Shader 5 (vfx_fire_lotus), Shader 9 (slash:crescent),
    // Shader 12 (barrier:dome), Shader 13 (circle:bagua), Shader 14 (burst:sparks)
    let mut vfx_draws = base_draws.clone();
    let specs = [
        ("vfx_fire_lotus", [0.0, 0.32, 0.0], Some("play"), 0.42f32, 1.25f32, [1.0, 0.45, 0.15]),
        ("__vfx_fx__:circle:bagua", [0.0, 0.025, 0.0], None, 0.35, 1.45, [0.68, 0.38, 1.0]),
        ("__vfx_fx__:slash:crescent", [0.0, 0.65, 0.0], None, 0.45, 1.35, [0.30, 0.90, 1.0]),
        ("__vfx_fx__:barrier:dome", [1.5, 0.55, 0.0], None, 0.40, 1.10, [0.24, 0.94, 0.72]),
        ("__vfx_fx__:burst:sparks", [-1.4, 0.45, 0.0], None, 0.38, 1.25, [1.0, 0.82, 0.25]),
    ];
    for (id, pos, anim, progress, scale, col) in specs {
        let mut r = SceneDrawRequest::new(id, pos);
        r.anim_name = anim.map(str::to_string);
        r.time_sec = progress * 0.6;
        r.scale = scale;
        r.cast_shadow = false;
        r.vfx_progress = progress;
        r.vfx_intensity = 1.35;
        r.vfx_param = 0.6;
        r.dye_tint = [col[0], col[1], col[2], 0.85];
        r.vfx_secondary_color = [1.0, 0.96, 0.82, 1.0];
        vfx_draws.push(r);
    }

    let frame_vfx_t1 = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &camera, 0.25, clear, &vfx_draws)
        .expect("render 5-shader VFX frame t1");

    // Advance VFX progress and confirm animated motion
    for d in vfx_draws.iter_mut().skip(2) {
        d.vfx_progress = (d.vfx_progress + 0.24).min(0.95);
        d.time_sec += 0.16;
    }
    let frame_vfx_t2 = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &camera, 0.41, clear, &vfx_draws)
        .expect("render 5-shader VFX frame t2");

    // Additive VFX must significantly lift peak/high-intensity luminous pixels vs baseline
    let bright_px = |rgba: &[u8]| -> usize {
        rgba.as_chunks::<4>().0.iter()
            .filter(|p| (p[0] as u32 + p[1] as u32 + p[2] as u32) > 480)
            .count()
    };
    let base_bright = bright_px(&frame_base.rgba);
    let vfx_bright = bright_px(&frame_vfx_t1.rgba);
    assert!(
        vfx_bright > base_bright + 400,
        "Additive Pass 5 VFX must dramatically elevate luminous pixels (base={base_bright}, vfx={vfx_bright})"
    );

    let animated_bytes = frame_vfx_t1
        .rgba
        .iter()
        .zip(frame_vfx_t2.rgba.iter())
        .filter(|(a, b)| a.abs_diff(**b) > 6)
        .count();
    assert!(
        animated_bytes > 1200,
        "Advancing VFX progress must animate ribbons/decals/particles cleanly (delta={animated_bytes})"
    );
}

#[test]
fn four_stage_choreographer_advances_phases_staggers_aoe_and_enforces_pool_cap() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut choreo = SkillVfxChoreographer::new();

    // 1. Parabolic projectile skill (赤阳业莲): must traverse Anticipation -> Travel -> Impact -> Afterglow
    let caster = [2.4, 0.0, 2.0];
    let target = [-2.4, 0.0, -2.0];
    choreo.spawn_skill_choreography(
        "xuanlei_chiyang_lotus",
        "vfx_fire_lotus",
        SkillKind::MagicAttack,
        caster,
        &[target],
        &catalog,
    );

    let mut saw_anticipation = false;
    let mut saw_travel = false;
    let mut saw_impact = false;
    let mut saw_afterglow = false;
    for _ in 0..80 {
        let counts = choreo.active_phase_counts();
        saw_anticipation |= counts.anticipation > 0;
        saw_travel |= counts.travel > 0;
        saw_impact |= counts.impact > 0;
        saw_afterglow |= counts.afterglow > 0;
        choreo.tick(0.03);
    }
    assert!(saw_anticipation, "Phase 1 Anticipation must activate");
    assert!(saw_travel, "Phase 2 Travel projectile must activate");
    assert!(saw_impact, "Phase 3 Impact core + GPU burst must activate");
    assert!(saw_afterglow, "Phase 4 Afterglow ground decal must activate");
    assert_eq!(choreo.active_stage_count(), 0, "All stages must reap cleanly after completion");

    // 2. 5-target staggered AOE (九天玄雷): targets should stagger rather than all popping at t=0
    let aoe_targets = [
        [-2.0, 0.0, -2.0],
        [-1.0, 0.0, -1.2],
        [0.0, 0.0, -0.4],
        [1.0, 0.0, 0.4],
        [2.0, 0.0, 1.2],
    ];
    let sky_recipe = recipe_for_skill("xuanlei_sky_thunder", "vfx_lightning_strike", SkillKind::MagicAttack);
    assert!(sky_recipe.aoe_stagger_sec > 0.04);
    choreo.spawn_skill_choreography(
        "xuanlei_sky_thunder",
        "vfx_lightning_strike",
        SkillKind::MagicAttack,
        caster,
        &aoe_targets,
        &catalog,
    );
    // At t = 0.08s: Anticipation + first target travel active, later targets still queued!
    choreo.tick(0.08);
    let early = choreo.active_phase_counts();
    assert!(early.anticipation >= 1 && early.travel >= 1 && early.travel < 5);

    // 3. 3-hit combo skill (剑气三叠): recipe schedules 3 staggered hits
    let triple_recipe = recipe_for_skill("tianjian_triple_slash", "vfx_triple_slash", SkillKind::PhysicalAttack);
    assert_eq!(triple_recipe.hit_count, 3);
    assert!(triple_recipe.hit_stagger_sec > 0.05);

    // 4. Pool cap stress test: spamming 20 massive AOE casts must NEVER exceed MAX_ACTIVE_STAGES
    for _ in 0..20 {
        choreo.spawn_skill_choreography(
            "xuanlei_sky_thunder",
            "vfx_lightning_strike",
            SkillKind::MagicAttack,
            caster,
            &aoe_targets,
            &catalog,
        );
        assert!(
            choreo.active_stage_count() <= MAX_ACTIVE_STAGES,
            "Active stages {} exceeded cap {}",
            choreo.active_stage_count(),
            MAX_ACTIVE_STAGES
        );
    }
    assert!(choreo.dropped_due_to_cap() > 0, "Cap reclamation must engage under extreme spam");

    // Drain completely to zero
    for _ in 0..100 {
        choreo.tick(0.05);
    }
    assert_eq!(choreo.active_stage_count(), 0);
}

#[test]
fn battle_client_dispatches_multi_target_choreography_and_renders_cleanly() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut client = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Xuanlei);

    let make_unit = |side: BattleSide, slot: u8, name: &str, asset: &str| BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        name: name.into(),
        class_id: Some(ClassId::Xuanlei),
        is_pet: false,
        asset_id: asset.into(),
        hp: 2000,
        max_hp: 2000,
        mp: 1200,
        max_mp: 1200,
        rage: 80,
        max_rage: 150,
        shield: 0,
        alive: true,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: Default::default(),
        party_effect: Default::default(),
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    };
    let snap = BattleSnapshot {
        battle_id: 9001,
        context: BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 2026042,
        units: vec![
            make_unit(BattleSide::TeamA, 0, "玄雷真君", "hero_longtaizi"),
            make_unit(BattleSide::TeamB, 0, "妖将甲", "hero_jianxiake"),
            make_unit(BattleSide::TeamB, 1, "妖将乙", "hero_lingxugong"),
            make_unit(BattleSide::TeamB, 2, "妖将丙", "hero_xuancaie"),
            make_unit(BattleSide::TeamB, 3, "妖将丁", "hero_longtaizi"),
            make_unit(BattleSide::TeamB, 4, "妖将戊", "hero_jianxiake"),
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    let mut events = vec![BattleEvent::SkillCast {
        actor: self_ref,
        skill_id: "xuanlei_sky_thunder".into(),
        mp_spent: 125,
    }];
    for slot in 0..5u8 {
        events.push(BattleEvent::DamageDealt {
            actor: self_ref,
            target: UnitRef { side: BattleSide::TeamB, slot },
            amount: 420 + slot as u32 * 35,
            shield_absorbed: if slot == 0 { 120 } else { 0 },
            is_crit: slot == 2,
            is_magic_combo: slot == 4,
            protected_by: None,
        });
    }
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9001,
        turn: 1,
        events,
        snapshot: snap,
    });

    // Step partway through the turn and render live GPU battle draws
    for _ in 0..10 {
        client.tick(0.05);
    }
    assert!(client.choreographer.is_active(), "4-stage choreographer must drive live battle VFX");
    let (cam, draws) = client.build_25d_battle_draws(0.5);
    assert!(
        draws.iter().any(|d| d.asset_id.starts_with("__vfx_fx__:")),
        "Battle draw list must emit synthetic shader VFX draws"
    );

    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 200, &cam, 0.5, [0.06, 0.08, 0.14, 1.0], &draws)
        .expect("render live 4-stage battle frame");
    assert!(frame.non_bg_pixels > 4000);
    let _ = diagonal_formation_pos(self_ref);
}
