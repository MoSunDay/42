//! Verification gate for XianMotion TODO 2.3:
//! - Live skeletal Catmull-Rom weapon-tip ribbon trails (`WeaponTrailManager`) with Guofeng dry-brush ("飞白") Shader 9
//! - Branched dynamic lightning arcs with 45ms seed jitter (`beam:lightning_s0..7`, `beam:chain_s0..7`)
//! - Volumetric Fresnel-softened spiral spirit light pillars (`beam:holy`, `beam:revive`, `beam:pillar`)
//! - Ground impact crack & elemental residue decals (`circle:crack_phys`, `circle:crack_thunder`, `circle:crack_frost`)

use game_client::{
    build_world_branched_lightning_mesh, compile_synthetic_vfx_mesh, recipe_for_skill,
    sample_weapon_guard_tip_world, AssetCatalog, BattleClientState, Camera25D, ProceduralMeshCache,
    SceneDrawRequest, SkillVfxChoreographer, WeaponRibbonTrail, WgpuRenderer, DYNAMIC_TRAIL_PREFIX,
    LIGHTNING_JITTER_INTERVAL_SEC, MAX_TRAIL_SAMPLES,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind, SkillKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use std::sync::Arc;
use xianforge_core::core::math3d::Vec3;

fn vfx_camera() -> Camera25D {
    Camera25D {
        target: Vec3::new(0.0, 0.55, 0.0),
        half_height: 2.2,
        yaw_deg: 0.0,
        pitch_deg: 32.0, roll_deg: 0.0,
        distance: 20.0,
        outline_px: 1.0,
        vignette_strength: 0.0,
    }
}

fn count_lit_pixels(rgba: &[u8], threshold_sum: u32) -> usize {
    rgba.as_chunks::<4>().0.iter()
        .filter(|p| (p[0] as u32 + p[1] as u32 + p[2] as u32) > threshold_sum)
        .count()
}

#[test]
fn weapon_ribbon_trail_tracks_real_skeleton_and_renders_feibai_ink_ribbon() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let hero_model = catalog
        .compile_visual("hero_jianxiake")
        .expect("compile hero_jianxiake");

    let mut trail = WeaponRibbonTrail::new([0.26, 0.90, 1.0], [1.0, 0.90, 0.44], 0.35);
    let mut tip_arc_len = 0.0f32;
    let mut prev_tip: Option<Vec3> = None;

    for step in 0..20 {
        let t = step as f32 * 0.022;
        let (guard_w, tip_w) = sample_weapon_guard_tip_world(
            &hero_model,
            Some("attack"),
            t,
            None,
            [0.0, 0.0, 0.0],
            45.0,
            1.15,
        );
        let blade_len = (tip_w - guard_w).len();
        assert!(
            blade_len >= 0.35,
            "Sampled weapon_r guard-to-tip span must reflect real sword blade ({blade_len:.3})"
        );
        if let Some(pt) = prev_tip {
            tip_arc_len += (tip_w - pt).len();
        }
        prev_tip = Some(tip_w);
        trail.push_sample(guard_w, tip_w);
        trail.tick(0.012);
    }

    assert!(
        trail.samples.len() <= MAX_TRAIL_SAMPLES && trail.samples.len() >= 4,
        "Trail sample pool must stay bounded <= {MAX_TRAIL_SAMPLES} (got {})",
        trail.samples.len()
    );
    assert!(
        tip_arc_len > 0.55,
        "Sword tip must sweep a genuine 3D combat arc during attack ({tip_arc_len:.3}u)"
    );

    let mesh = trail
        .build_ribbon_mesh("__dyn_trail__:A0")
        .expect("build Catmull-Rom ribbon mesh");
    assert!(!mesh.additive_vertices.is_empty() && !mesh.translucent_vertices.is_empty());

    // Render live dynamic ribbon mesh on headless wgpu via SceneDrawRequest.dynamic_mesh
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();
    let cam = vfx_camera();
    let clear = [0.03, 0.04, 0.08, 1.0];

    let mut req = SceneDrawRequest::new("__dyn_trail__:A0", [0.0, 0.0, 0.0]);
    req.anim_name = None;
    req.cast_shadow = false;
    req.vfx_intensity = 1.65;
    req.dye_tint = [0.26, 0.90, 1.0, 0.92];
    req.vfx_secondary_color = [1.0, 0.90, 0.44, 1.0];
    req.dynamic_mesh = Some(Arc::new(mesh));

    let frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.20, clear, &[req])
        .expect("render live skeletal weapon ribbon trail");
    let lit = count_lit_pixels(&frame.rgba, 75);
    assert!(
        lit >= 180,
        "Guofeng dry-brush weapon ribbon trail must render luminous blade sweep ({lit} lit px)"
    );

    // Live BattleClientState triple-slash emits `__dyn_trail__:*` automatically during attack swing
    let data = GameData::load_embedded().expect("game data");
    let hero_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let foe_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let make_u = |unit_ref: UnitRef, name: &str| BattleUnitSnapshot {
        unit_ref,
        is_pet: false,
        name: name.into(),
        class_id: Some(ClassId::Tianjian),
        asset_id: "hero_jianxiake".into(),
        hp: 2500,
        max_hp: 2500,
        mp: 400,
        max_mp: 400,
        rage: 40,
        max_rage: 100,
        shield: 0,
        alive: true,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: FormationPos::default_for_slot(unit_ref.slot),
        party_effect: PartyEffectKind::Balanced,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    };
    let snap = BattleSnapshot {
        battle_id: 2301,
        context: BattleContext::PveActivity { activity_id: "trail".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 23,
        units: vec![make_u(hero_ref, "青霜剑客"), make_u(foe_ref, "魔剑影")],
        encounter_summary: None,
    };
    let mut battle = BattleClientState::new(data, catalog, hero_ref, ClassId::Tianjian);
    battle.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    battle.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 2301,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast { actor: hero_ref, skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
            BattleEvent::DamageDealt { actor: hero_ref, target: foe_ref, amount: 300, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        ],
        snapshot: snap,
    });
    let mut saw_dynamic_trail_draw = false;
    for _ in 0..110 {
        battle.tick(0.016);
        let (_, draws) = battle.build_25d_battle_draws(battle.battle_clock_sec());
        if draws
            .iter()
            .any(|d| d.asset_id.starts_with(DYNAMIC_TRAIL_PREFIX) && d.dynamic_mesh.is_some())
        {
            saw_dynamic_trail_draw = true;
            break;
        }
    }
    assert!(
        saw_dynamic_trail_draw,
        "Live melee triple-slash must automatically emit skeletal __dyn_trail__ ribbon draw"
    );
}

#[test]
fn branched_lightning_jitters_every_45ms_and_volumetric_pillar_renders_smoothly() {
    let bolt_s0 = compile_synthetic_vfx_mesh("beam:lightning_s0").expect("bolt s0");
    let bolt_s1 = compile_synthetic_vfx_mesh("beam:lightning_s1").expect("bolt s1");
    assert!(
        bolt_s0.additive_indices.len() >= 180,
        "Branched lightning must contain main trunk + forked secondary arcs"
    );
    let pos_diff: f32 = bolt_s0
        .additive_vertices
        .iter()
        .zip(bolt_s1.additive_vertices.iter())
        .map(|(a, b)| (a.pos[0] - b.pos[0]).abs() + (a.pos[2] - b.pos[2]).abs())
        .sum();
    assert!(
        pos_diff > 1.0,
        "Different jitter seeds must generate distinct branched bolt geometry (diff={pos_diff:.3})"
    );

    // Custom 3D world-space multi-target chain lightning builder
    let chain = build_world_branched_lightning_mesh(
        "__dyn_chain__:0",
        Vec3::new(-1.8, 0.8, -0.5),
        Vec3::new(1.8, 0.8, 0.5),
        3,
        0.07,
        3,
    );
    assert!(chain.additive_indices.len() >= 160);

    // Choreographer must cycle lightning jitter seed every 45ms
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut choreo = SkillVfxChoreographer::new();
    let recipe = recipe_for_skill("xuanlei_sky_thunder", "vfx_thunder_strike", SkillKind::MagicAttack);
    choreo.spawn_phase_travel(
        &recipe,
        "vfx_thunder_strike",
        [1.5, 0.0, 1.5],
        &[[-1.0, 0.0, -1.0]],
        &[0.0],
        0.24,
        &catalog,
    );
    choreo.tick(0.010);
    let mut d0 = Vec::new();
    choreo.append_draws(&catalog, &mut d0);
    let id0 = d0
        .iter()
        .find(|d| d.asset_id.contains("beam:lightning_s"))
        .map(|d| d.asset_id.clone())
        .expect("lightning_s0 draw at t=10ms");

    choreo.tick(LIGHTNING_JITTER_INTERVAL_SEC + 0.005);
    let mut d1 = Vec::new();
    choreo.append_draws(&catalog, &mut d1);
    let id1 = d1
        .iter()
        .find(|d| d.asset_id.contains("beam:lightning_s"))
        .map(|d| d.asset_id.clone())
        .expect("lightning_s1 draw after 45ms");
    assert_ne!(id0, id1, "Lightning seed must re-roll every 45ms ({id0} vs {id1})");

    // Render branched lightning & volumetric Fresnel spirit light pillar on headless wgpu
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();
    let cam = vfx_camera();
    let clear = [0.03, 0.04, 0.08, 1.0];

    let mut bolt_req = SceneDrawRequest::new("__vfx_fx__:beam:lightning_s2", [-0.9, 1.0, 0.0]);
    bolt_req.anim_name = None;
    bolt_req.cast_shadow = false;
    bolt_req.vfx_progress = 0.45;
    bolt_req.vfx_intensity = 1.65;
    bolt_req.dye_tint = [0.64, 0.42, 1.0, 0.90];

    let mut pillar_req = SceneDrawRequest::new("__vfx_fx__:beam:revive", [0.9, 1.1, 0.0]);
    pillar_req.anim_name = None;
    pillar_req.cast_shadow = false;
    pillar_req.vfx_progress = 0.42;
    pillar_req.vfx_intensity = 1.55;
    pillar_req.dye_tint = [0.24, 0.94, 0.68, 0.88];
    pillar_req.vfx_secondary_color = [1.0, 0.88, 0.36, 1.0];

    let frame = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            320,
            224,
            &cam,
            0.35,
            clear,
            &[bolt_req, pillar_req],
        )
        .expect("render branched lightning + volumetric spirit pillar");
    let lit = count_lit_pixels(&frame.rgba, 95);
    assert!(
        lit >= 600,
        "Branched lightning & volumetric spirit pillar must emit rich HDR glow ({lit} lit px)"
    );
}

#[test]
fn ground_impact_crack_decals_render_phys_thunder_and_frost_distinctly() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();
    let cam = vfx_camera();
    let clear = [0.03, 0.04, 0.08, 1.0];

    let mut frames = Vec::new();
    for (spec, col) in [
        ("__vfx_fx__:circle:crack_phys", [1.0, 0.80, 0.40]),
        ("__vfx_fx__:circle:crack_thunder", [0.68, 0.36, 1.0]),
        ("__vfx_fx__:circle:crack_frost", [0.36, 0.90, 1.0]),
    ] {
        let mut req = SceneDrawRequest::new(spec, [0.0, 0.04, 0.0]);
        req.anim_name = None;
        req.cast_shadow = false;
        req.scale = 1.45;
        req.vfx_progress = 0.36;
        req.vfx_intensity = 1.50;
        req.dye_tint = [col[0], col[1], col[2], 0.90];
        req.vfx_secondary_color = [1.0, 0.96, 0.86, 1.0];
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, 256, 192, &cam, 0.32, clear, &[req])
            .expect("render ground crack decal");
        let lit = count_lit_pixels(&frame.rgba, 80);
        assert!(
            lit >= 250,
            "Ground impact crack decal '{spec}' must render clearly ({lit} lit px)"
        );
        frames.push((spec, frame.rgba));
    }

    for i in 0..frames.len() {
        for j in (i + 1)..frames.len() {
            let diff_px: usize = frames[i]
                .1
                .as_chunks::<4>().0.iter()
                .zip(frames[j].1.as_chunks::<4>().0.iter())
                .filter(|(a, b)| {
                    (a[0] as i32 - b[0] as i32).abs()
                        + (a[1] as i32 - b[1] as i32).abs()
                        + (a[2] as i32 - b[2] as i32).abs()
                        >= 18
                })
                .count();
            assert!(
                diff_px >= 200,
                "Crack decals '{}' vs '{}' must look visually distinct ({diff_px} diff px)",
                frames[i].0,
                frames[j].0
            );
        }
    }
}
