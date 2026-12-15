//! Verification gate for XianMotion TODO 2.2:
//! - Up to 4 concurrent aspect-corrected radial shockwave distortion rings
//! - Damped RGB chromatic aberration + focal radial micro-blur (60..110ms)
//! - 1-2 frame Guofeng InkPaper / DarkGold impact frames with zero residual ghosting
//! - Smooth local time dilation (`1.0 -> 0.25 -> 1.0`) synchronized with `battle_clock_sec`
//! - Strict `CameraMotionPreset` accessibility policy (`Standard` / `Reduced` / `Static`)

use game_client::{
    AssetCatalog, BattleCameraRig, BattleClientState, Camera25D, CameraMotionPreset,
    ImpactFrameStyle, ProceduralMeshCache, SceneDrawRequest, ScreenPostFxFrame, WgpuRenderer,
    MAX_SHOCKWAVES,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

fn test_camera() -> Camera25D {
    Camera25D {
        target: Vec3::new(0.0, 0.55, 0.0),
        half_height: 2.8,
        yaw_deg: 0.0,
        pitch_deg: 32.0, roll_deg: 0.0,
        distance: 22.0,
        outline_px: 1.1,
        vignette_strength: 0.0,
    }
}

#[test]
fn accessibility_presets_enforce_standard_reduced_static_policies_and_zero_ghosting() {
    let cam = test_camera();

    // 1. Standard: all 4 shockwaves, chromatic, impact frame, and smooth time dilation active
    let mut rig = BattleCameraRig::new();
    rig.preset = CameraMotionPreset::Standard;
    for i in 0..6 {
        rig.trigger_shockwave([i as f32 * 0.4, 0.0, 0.0], 0.35, 0.06, 0.025, 0.28);
    }
    assert_eq!(
        rig.screen_fx.active_shockwave_count(),
        MAX_SHOCKWAVES,
        "Concurrent shockwave queue must cap cleanly at MAX_SHOCKWAVES=4"
    );
    rig.trigger_chromatic_pulse(5.0, 0.014, [0.0, 0.4, 0.0], 0.095);
    rig.trigger_impact_frame(ImpactFrameStyle::InkPaper, 0.030);
    rig.trigger_time_dilation(0.25, 0.22);

    rig.tick(0.012);
    let snap = rig.sample_screen_post_fx(&cam, 640, 360);
    assert!(snap.shockwaves.iter().all(|w| w[3] > 0.015), "All 4 shockwaves active");
    assert!(snap.chromatic_px > 2.5, "Chromatic pulse active: {}", snap.chromatic_px);
    assert!(snap.radial_blur > 0.005, "Radial micro-blur active: {}", snap.radial_blur);
    assert!(snap.impact_flash_alpha > 0.9, "1-2 frame InkPaper impact flash active");

    // Time dilation hits ~0.25x during hold phase (~50ms) and recovers smoothly to 1.0x after 220ms
    rig.tick(0.045);
    assert!(
        (rig.current_time_scale() - 0.25).abs() < 0.03,
        "Time dilation should reach 0.25x hold, got {}",
        rig.current_time_scale()
    );
    // Impact flash must already be 0.0 at 57ms (> 30ms) with zero ghosting!
    let snap_mid = rig.sample_screen_post_fx(&cam, 640, 360);
    assert_eq!(
        snap_mid.impact_flash_alpha, 0.0,
        "Impact frame must snap to exact 0.0 after 1-2 frames"
    );

    // After 0.40s all pulses expire back to clean zero / 1.0
    rig.tick(0.40);
    let snap_end = rig.sample_screen_post_fx(&cam, 640, 360);
    assert_eq!(snap_end, ScreenPostFxFrame::default(), "Zero residual FX after expiry");
    assert!((rig.current_time_scale() - 1.0).abs() < 1e-6);

    // 2. Reduced: soft zoom still works, but ZERO flash, ZERO shockwave distortion, ZERO chromatic, time_scale == 1.0
    let mut reduced = BattleCameraRig::new();
    reduced.preset = CameraMotionPreset::Reduced;
    reduced.trigger_zoom_punch(0.07, [0.0, 0.0, 0.0], 0.40, 0.30);
    reduced.trigger_shockwave([0.0, 0.0, 0.0], 0.40, 0.07, 0.03, 0.30);
    reduced.trigger_chromatic_pulse(5.5, 0.016, [0.0, 0.0, 0.0], 0.10);
    reduced.trigger_impact_frame(ImpactFrameStyle::DarkGold, 0.032);
    reduced.trigger_time_dilation(0.25, 0.22);
    reduced.tick(0.016);
    let reduced_cam = reduced.apply_to_camera(cam);
    assert!(
        reduced_cam.half_height < cam.half_height,
        "Reduced preset preserves gentle zoom"
    );
    assert_eq!(
        reduced.sample_screen_post_fx(&cam, 640, 360),
        ScreenPostFxFrame::default(),
        "Reduced preset must disable all flash/distortion/chromatic FX"
    );
    assert_eq!(reduced.current_time_scale(), 1.0);

    // 3. Static: completely frozen camera, zero vignette, zero screen FX, time_scale == 1.0
    let mut stat = BattleCameraRig::new();
    stat.preset = CameraMotionPreset::Static;
    stat.trigger_zoom_punch(0.07, [0.0, 0.0, 0.0], 0.40, 0.30);
    stat.trigger_shockwave([0.0, 0.0, 0.0], 0.40, 0.07, 0.03, 0.30);
    stat.trigger_chromatic_pulse(5.5, 0.016, [0.0, 0.0, 0.0], 0.10);
    stat.trigger_impact_frame(ImpactFrameStyle::InkPaper, 0.032);
    stat.trigger_time_dilation(0.25, 0.22);
    stat.tick(0.016);
    let stat_cam = stat.apply_to_camera(cam);
    assert_eq!(stat_cam.half_height, cam.half_height);
    assert_eq!(stat_cam.vignette_strength, 0.0);
    assert_eq!(
        stat.sample_screen_post_fx(&cam, 640, 360),
        ScreenPostFxFrame::default()
    );
    assert_eq!(stat.current_time_scale(), 1.0);
}

#[test]
fn gpu_composite_renders_shockwave_chromatic_ink_gold_flash_and_zero_ghosting() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu renderer");
    let cam = test_camera();
    let clear = [0.05, 0.07, 0.13, 1.0];
    let draws = vec![
        {
            let mut r = SceneDrawRequest::new("__arena__:M06", [0.0, 0.0, 0.0]);
            r.anim_name = None;
            r.cast_shadow = false;
            r
        },
        SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]),
        {
            let mut r = SceneDrawRequest::new("__vfx_fx__:slash:crescent", [0.0, 0.6, 0.0]);
            r.anim_name = None;
            r.cast_shadow = false;
            r.vfx_progress = 0.42;
            r.vfx_intensity = 1.6;
            r.dye_tint = [0.25, 0.88, 1.0, 0.90];
            r
        },
    ];

    // Frame 0: Clean baseline
    renderer.set_screen_post_fx(ScreenPostFxFrame::default());
    let f_base = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("baseline frame");

    // Frame 1: Radial shockwave distortion ring centered at UV (0.5, 0.5)
    let mut sw_fx = ScreenPostFxFrame::default();
    sw_fx.shockwaves[0] = [0.5, 0.5, 0.20, 0.032];
    sw_fx.shockwave_widths[0] = 0.075;
    renderer.set_screen_post_fx(sw_fx);
    let f_shock = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("shockwave frame");

    let ring_diff_px: usize = f_base
        .rgba
        .as_chunks::<4>().0.iter()
        .zip(f_shock.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| {
            ((a[0] as i32 - b[0] as i32).abs()
                + (a[1] as i32 - b[1] as i32).abs()
                + (a[2] as i32 - b[2] as i32).abs())
                >= 8
        })
        .count();
    assert!(
        ring_diff_px >= 200,
        "Shockwave refraction ring must visibly distort pixels inside ring band (diff_px={ring_diff_px})"
    );
    // Far corner outside radius+width must remain untouched (zero global distortion bleed)
    assert_eq!(
        &f_base.rgba[0..4],
        &f_shock.rgba[0..4],
        "Pixels outside shockwave ring must remain completely unaltered"
    );

    // Frame 2: Damped RGB chromatic aberration (5.5px) + focal radial micro-blur
    let ch_fx = ScreenPostFxFrame {
        chromatic_px: 5.5,
        radial_blur: 0.015,
        focus_uv: [0.5, 0.5],
        ..ScreenPostFxFrame::default()
    };
    renderer.set_screen_post_fx(ch_fx);
    let f_chroma = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("chromatic aberration frame");

    let rb_shift_sum: i64 = f_base
        .rgba
        .as_chunks::<4>().0.iter()
        .zip(f_chroma.rgba.as_chunks::<4>().0.iter())
        .map(|(a, b)| {
            let da = (a[0] as i64 - a[2] as i64).abs();
            let db = (b[0] as i64 - b[2] as i64).abs();
            (db - da).abs()
        })
        .sum();
    assert!(
        rb_shift_sum > 4_000,
        "RGB chromatic aberration must measurably separate R vs B channels (rb_shift={rb_shift_sum})"
    );

    // Frame 3: 1-frame Guofeng InkPaper impact flash
    let ink_fx = ScreenPostFxFrame {
        impact_flash_alpha: 1.0,
        impact_flash_style: ImpactFrameStyle::InkPaper.as_shader_flag(),
        ..ScreenPostFxFrame::default()
    };
    renderer.set_screen_post_fx(ink_fx);
    let f_ink = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("InkPaper impact frame");
    let ink_high_contrast: usize = f_ink
        .rgba
        .as_chunks::<4>().0.iter()
        .filter(|p| {
            let l = p[0] as u32 + p[1] as u32 + p[2] as u32;
            !(85..=560).contains(&l)
        })
        .count();
    assert!(
        ink_high_contrast > (320 * 224 * 60) / 100,
        "InkPaper impact frame must drive crisp high-contrast ink/paper separation ({ink_high_contrast} px)"
    );

    // Frame 4: 1-frame DarkGold impact flash
    let gold_fx = ScreenPostFxFrame {
        impact_flash_alpha: 1.0,
        impact_flash_style: ImpactFrameStyle::DarkGold.as_shader_flag(),
        ..ScreenPostFxFrame::default()
    };
    renderer.set_screen_post_fx(gold_fx);
    let f_gold = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("DarkGold impact frame");
    let gold_px: usize = f_gold
        .rgba
        .as_chunks::<4>().0.iter()
        .filter(|p| p[0] > 180 && p[1] > 140 && p[0] > p[2].saturating_add(75))
        .count();
    assert!(
        gold_px > 200,
        "DarkGold impact frame must illuminate molten gold highlights ({gold_px} px)"
    );

    // Frame 5: Post-expiry return to default -> exact pixel match with Frame 0 (zero ghosting!)
    renderer.set_screen_post_fx(ScreenPostFxFrame::default());
    let f_clean = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("post-expiry clean frame");
    assert_eq!(
        f_base.rgba, f_clean.rgba,
        "After FX expiry frame must match clean baseline identically with zero ghosting"
    );
}

#[test]
fn battle_ko_triggers_impact_frame_shockwave_and_smooth_time_dilation() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let hero = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let foe = UnitRef {
        side: BattleSide::TeamB,
        slot: 0,
    };
    let mut state = BattleClientState::new(data, catalog, hero, ClassId::Tianjian);
    let make_unit = |unit_ref: UnitRef, name: &str, hp: u32| BattleUnitSnapshot {
        unit_ref,
        name: name.into(),
        is_pet: false,
        class_id: Some(ClassId::Tianjian),
        asset_id: "hero_jianxiake".into(),
        hp,
        max_hp: 1000,
        mp: 300,
        max_mp: 300,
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
        battle_id: 1,
        turn: 1,
        seed: 7,
        context: BattleContext::PveActivity {
            activity_id: "enc_demo".into(),
            stage: 1,
        },
        turn_deadline_secs: 99,
        units: vec![make_unit(hero, "剑客", 1000), make_unit(foe, "妖将", 120)],
        encounter_summary: None,
    };
    state.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    state.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 1,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast {
                actor: hero,
                skill_id: "tianjian_triple_slash".into(),
                mp_spent: 45,
            },
            BattleEvent::DamageDealt {
                actor: hero,
                target: foe,
                amount: 180,
                shield_absorbed: 0,
                is_crit: true,
                is_magic_combo: false,
                protected_by: None,
            },
            BattleEvent::UnitDefeated { unit: foe },
        ],
        snapshot: snap,
    });

    let mut saw_time_dilation = false;
    let mut saw_impact_flash = false;
    let mut saw_shockwave = false;
    let mut slowed_clock_delta = 0.0f32;
    let mut slowed_real_delta = 0.0f32;
    let cam = test_camera();

    for _ in 0..160 {
        let prev_clock = state.battle_clock_sec();
        state.tick(0.016);
        let ts = state.camera_rig.current_time_scale();
        let fx = state.camera_rig.sample_screen_post_fx(&cam, 640, 360);
        if ts < 0.40 {
            saw_time_dilation = true;
            slowed_clock_delta += state.battle_clock_sec() - prev_clock;
            slowed_real_delta += 0.016;
        }
        if fx.impact_flash_alpha > 0.5 {
            saw_impact_flash = true;
        }
        if fx.shockwaves[0][3] > 0.005 {
            saw_shockwave = true;
        }
    }

    assert!(saw_shockwave, "Crit/KO must emit radial shockwave distortion");
    assert!(saw_impact_flash, "Crit/KO must emit 1-2 frame Guofeng impact flash");
    assert!(saw_time_dilation, "Crit/KO must trigger local time dilation (<=0.40x)");
    assert!(
        slowed_clock_delta < slowed_real_delta * 0.50,
        "battle_clock_sec must slow down proportionally during time dilation ({slowed_clock_delta:.4}s vs {slowed_real_delta:.4}s)"
    );
    assert!(
        (state.camera_rig.current_time_scale() - 1.0).abs() < 1e-5,
        "Time dilation must cleanly recover to 1.0x"
    );
}
