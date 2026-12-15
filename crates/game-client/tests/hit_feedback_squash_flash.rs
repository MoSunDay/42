//! Verification Gate for TODO 3.3:
//! - Non-uniform volume-preserving Squash & Stretch (`scale_xyz` + `UnitSquashMap`)
//! - Two-stage incandescent Hit-Flash (`Stage 1: 1-2 frame silhouette + outline -> Stage 2: elemental Fresnel`)
//! - Vector-weighted tiered knockback & layered hit clips (`Dodge / Guard / Light / Medium / HeavyCrit`)
//! - Headless WGPU pixel verification of non-uniform squash deformation & 2-stage silhouette flash.

use game_client::{
    compile_model_to_gpu_mesh, evaluate_blended_bone_palette, evaluate_bone_palette,
    resolve_hit_reaction, AssetCatalog, BattleClientState, Camera25D, CameraMotionPreset,
    HitFeedbackTier, ProceduralMeshCache, SceneDrawRequest, UnitHitFlash, UnitSquashMap,
    UnitSquashSpring, WgpuRenderer,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    TurnCommand, UnitRef,
};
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
        rage: 60,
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

fn len_xz(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[2] * v[2]).sqrt()
}

#[test]
fn five_hit_tiers_are_distinct_and_vector_weighted_with_hop_and_dash_stretch() {
    let att_pos = [2.0, 0.0, 1.0];
    let tgt_pos = [-1.0, 0.0, -3.0]; // True direction = (-0.6, 0, -0.8)

    let dodge = resolve_hit_reaction(att_pos, tgt_pos, BattleSide::TeamB, 0, 0, 1000, false, false, false);
    let guard = resolve_hit_reaction(att_pos, tgt_pos, BattleSide::TeamB, 140, 0, 1000, false, true, false);
    let light = resolve_hit_reaction(att_pos, tgt_pos, BattleSide::TeamB, 50, 0, 1000, false, false, false);
    let med = resolve_hit_reaction(att_pos, tgt_pos, BattleSide::TeamB, 140, 0, 1000, false, false, false);
    let crit = resolve_hit_reaction(att_pos, tgt_pos, BattleSide::TeamB, 320, 0, 1000, true, false, false);

    assert_eq!(dodge.tier, HitFeedbackTier::Dodge);
    assert_eq!(guard.tier, HitFeedbackTier::Guard);
    assert_eq!(light.tier, HitFeedbackTier::Light);
    assert_eq!(med.tier, HitFeedbackTier::Medium);
    assert_eq!(crit.tier, HitFeedbackTier::HeavyCrit);

    // Distinct clip names across all 5 tiers
    let clips = [dodge.clip_name, guard.clip_name, light.clip_name, med.clip_name, crit.clip_name];
    assert_eq!(clips, ["dodge", "guard_hit", "hit_light", "hit", "hit_heavy"]);

    // Knockback magnitudes strictly graded: Light (0.16) < Guard (0.18) < Medium (0.32) < HeavyCrit (0.55)
    assert!((len_xz(light.recoil_offset) - 0.16).abs() < 1e-3);
    assert!((len_xz(guard.recoil_offset) - 0.18).abs() < 1e-3);
    assert!((len_xz(med.recoil_offset) - 0.32).abs() < 1e-3);
    assert!((len_xz(crit.recoil_offset) - 0.55).abs() < 1e-3);
    assert!((crit.recoil_offset[1] - 0.22).abs() < 1e-3, "HeavyCrit must include 0.22u airborne hop");
    assert_eq!(light.recoil_offset[1], 0.0);

    // True attacker->target vector alignment (dot with (-0.6, -0.8) == +1.0); dodge is perpendicular (dot == 0)
    let dot_crit = (crit.recoil_offset[0] * -0.6 + crit.recoil_offset[2] * -0.8) / len_xz(crit.recoil_offset);
    assert!(dot_crit > 0.999, "Knockback must track true attacker->target vector, dot={dot_crit}");
    let dot_dodge = dodge.recoil_offset[0] * -0.6 + dodge.recoil_offset[2] * -0.8;
    assert!(dot_dodge.abs() < 1e-4, "Dodge sidestep must be perpendicular to strike vector, dot={dot_dodge}");

    // Flash presence & stage durations strictly graded
    assert!(dodge.flash.is_none(), "Dodge must emit zero hit-flash");
    let f_light = light.flash.unwrap();
    let f_guard = guard.flash.unwrap();
    let f_med = med.flash.unwrap();
    let f_crit = crit.flash.unwrap();
    assert!(f_crit.peak_intensity > f_med.peak_intensity && f_med.peak_intensity > f_light.peak_intensity);
    assert!(f_crit.silhouette_duration_sec > f_light.silhouette_duration_sec);
    assert!(f_guard.color[2] > 0.9 && f_crit.color[0] > 0.95);

    // End-to-end live BattleClientState verification: dash stretch + HeavyCrit hop + Guard brace + Dodge
    let data = GameData::load_embedded().expect("data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let a1 = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let b1 = UnitRef { side: BattleSide::TeamB, slot: 1 };
    let mut client = BattleClientState::new(data, catalog, a0, ClassId::Tianjian);
    let snap = BattleSnapshot {
        battle_id: 77,
        context: BattleContext::PveActivity { activity_id: "test".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 7,
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "hero_jianxiake", 1000, 1000),
            mk_unit(BattleSide::TeamA, 1, "hero_lingxugong", 1000, 1000),
            mk_unit(BattleSide::TeamB, 0, "hero_longtaizi", 1000, 1000),
            mk_unit(BattleSide::TeamB, 1, "hero_xuancaie", 1000, 1000),
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.submit_command(TurnCommand::Defend, None).ok();
    client.defending_units.insert(b1);

    let events = vec![
        BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_pierce_star".into(), mp_spent: 25 },
        BattleEvent::DamageDealt {
            actor: a0, target: b0, amount: 350, shield_absorbed: 0,
            is_crit: true, is_magic_combo: false, protected_by: None,
        },
        BattleEvent::DamageDealt {
            actor: a1, target: b1, amount: 120, shield_absorbed: 0,
            is_crit: false, is_magic_combo: false, protected_by: None,
        },
    ];
    client.apply_server_msg(ServerMsg::TurnResolution { battle_id: 77, turn: 1, events, snapshot: snap });

    let mut saw_dash_stretch = false;
    let mut saw_crit_squash = false;
    let mut saw_crit_hop = false;
    let mut saw_guard_hit_clip = false;
    for _ in 0..280 {
        client.tick(1.0 / 60.0);
        let s_a = client.unit_squash.scale_for(a0);
        if s_a[1] > 1.08 && s_a[0] < 0.94 {
            saw_dash_stretch = true;
        }
        let s_b0 = client.unit_squash.scale_for(b0);
        if s_b0[0] > 1.18 && s_b0[1] < 0.82 {
            saw_crit_squash = true;
        }
        if let Some(ov) = client.unit_overrides.get(&b0) {
            if ov.anim_name == "hit_heavy" && ov.world_offset[1] > 0.14 {
                saw_crit_hop = true;
            }
        }
        if let Some(ov) = client.unit_overrides.get(&b1) {
            if ov.anim_name == "guard_hit" {
                saw_guard_hit_clip = true;
            }
        }
    }
    assert!(saw_dash_stretch, "Melee Approach must trigger vertical dash stretch");
    assert!(saw_crit_squash, "HeavyCrit hit must trigger wide squash deformation");
    assert!(saw_crit_hop, "HeavyCrit knockback must visibly hop off the ground");
    assert!(saw_guard_hit_clip, "Defending target must play layered guard_hit clip");
}

#[test]
fn squash_spring_preserves_volume_rebounds_settles_and_honors_presets() {
    let mut sp = UnitSquashSpring::default();
    sp.apply_impulse([1.30, 0.72, 1.16], 3.2, 1.0);
    let init_vol = sp.volume_product();
    assert!((0.88..=1.18).contains(&init_vol), "initial squash volume={init_vol}");

    let mut saw_overshoot = false;
    for _ in 0..60 {
        sp.tick(1.0 / 60.0);
        let vol = sp.volume_product();
        assert!((0.75..=1.30).contains(&vol), "spring volume drifted out of bounds: {vol}");
        if sp.scale_xyz[1] > 1.015 {
            saw_overshoot = true;
        }
    }
    assert!(saw_overshoot, "Underdamped squash spring must overshoot cleanly on vertical rebound");
    assert_eq!(sp.scale_xyz, [1.0, 1.0, 1.0], "Spring must settle to exact [1,1,1] within 1.0s");

    // Accessibility presets: Reduced (40%) and Static (disabled)
    let u = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut map = UnitSquashMap::default();
    map.trigger_dash_stretch(CameraMotionPreset::Reduced, u);
    let red = map.scale_for(u);
    assert!((red[1] - (1.0 + 0.18 * 0.40)).abs() < 1e-3, "Reduced scale mismatch: {red:?}");

    map.clear();
    map.trigger_dash_stretch(CameraMotionPreset::Static, u);
    assert_eq!(map.scale_for(u), [1.0, 1.0, 1.0], "Static preset must forbid squash deformation");
}

#[test]
fn layered_hit_clips_exist_with_distinct_poses_and_gpu_verifies_squash_and_two_stage_flash() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let hero = catalog.compile_visual("hero_jianxiake").expect("compile hero");
    for clip in ["hit_light", "hit", "hit_heavy", "guard_hit"] {
        assert!(hero.animations.contains_key(clip), "hero missing layered clip '{clip}'");
    }
    let mesh = compile_model_to_gpu_mesh(&hero);
    let torso_i = mesh.bone_names.iter().position(|b| b == "torso").unwrap();
    let p_light = evaluate_bone_palette(&hero, &mesh.bone_names, Some("hit_light"), 0.08);
    let p_heavy = evaluate_bone_palette(&hero, &mesh.bone_names, Some("hit_heavy"), 0.16);
    let p_guard = evaluate_bone_palette(&hero, &mesh.bone_names, Some("guard_hit"), 0.09);
    assert_ne!(p_light.bones[torso_i], p_heavy.bones[torso_i], "hit_light vs hit_heavy torso must differ");
    assert_ne!(p_guard.bones[torso_i], p_heavy.bones[torso_i], "guard_hit vs hit_heavy torso must differ");

    // Pet fallback safety
    let pet = catalog.compile_visual("pet_paopao").expect("compile pet");
    let pet_mesh = compile_model_to_gpu_mesh(&pet);
    for clip in ["hit_light", "hit_heavy", "guard_hit"] {
        let pal = evaluate_blended_bone_palette(&pet, &pet_mesh.bone_names, Some(clip), 0.1, None);
        assert!(pal.bones[0][0][0].is_finite());
    }

    // Headless WGPU visual proof: (1) non-uniform scale_xyz changes silhouette aspect ratio,
    // (2) Stage-1 pure-white/gold silhouette flash >> Stage-2 Fresnel rim > normal un-flashed hero!
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.72, 0.0),
        half_height: 1.15,
        yaw_deg: 20.0,
        pitch_deg: 25.0,
        roll_deg: 0.0,
        distance: 14.0,
        outline_px: 1.4,
        vignette_strength: 0.0,
    };
    let bg = [0.02, 0.03, 0.06, 1.0];
    let render_rgba = |renderer: &mut WgpuRenderer, cache: &mut ProceduralMeshCache, req: SceneDrawRequest| {
        renderer
            .render_scene_offscreen(&catalog, cache, 180, 180, &cam, 0.1, bg, &[req])
            .expect("render")
    };
    let bbox = |f: &game_client::RenderedFrame| {
        let (mut min_x, mut max_x, mut min_y, mut max_y, mut count) = (180u32, 0u32, 180u32, 0u32, 0u64);
        let mut mask = Vec::new();
        for y in 0..f.height {
            for x in 0..f.width {
                let o = ((y * f.width + x) * 4) as usize;
                let (r, g, b) = (f.rgba[o] as f64, f.rgba[o + 1] as f64, f.rgba[o + 2] as f64);
                if (r - 5.0).abs() + (g - 8.0).abs() + (b - 15.0).abs() > 18.0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                    count += 1;
                    mask.push(o);
                }
            }
        }
        (max_x.saturating_sub(min_x), max_y.saturating_sub(min_y), count, mask)
    };
    let core_luma = |f: &game_client::RenderedFrame, mask: &[usize]| -> (f64, usize) {
        let mut sum = 0.0f64;
        let mut bright = 0usize;
        for &o in mask {
            let l = 0.299 * f.rgba[o] as f64 + 0.587 * f.rgba[o + 1] as f64 + 0.114 * f.rgba[o + 2] as f64;
            sum += l;
            if l > 205.0 {
                bright += 1;
            }
        }
        (sum / mask.len().max(1) as f64, bright)
    };

    let base_req = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    let base_frame = render_rgba(&mut renderer, &mut cache, base_req.clone());
    let (base_w, base_h, base_px, base_mask) = bbox(&base_frame);
    let (base_luma, base_bright) = core_luma(&base_frame, &base_mask);
    assert!(base_px > 900);

    let mut squash_req = base_req.clone();
    squash_req.scale_xyz = [1.32, 0.70, 1.18];
    let squash_frame = render_rgba(&mut renderer, &mut cache, squash_req);
    let (sq_w, sq_h, _, _) = bbox(&squash_frame);
    assert!(
        sq_w > base_w + 6 && sq_h + 6 < base_h,
        "Non-uniform squash must widen and flatten hero silhouette: base=({base_w}x{base_h}), squash=({sq_w}x{sq_h})"
    );

    let mut stage1_req = base_req.clone();
    let mut fl = UnitHitFlash::crit_hit();
    assert!(fl.is_silhouette_stage());
    stage1_req.dye_tint = fl.to_flash_dye_tint();
    assert!(stage1_req.dye_tint[3] > 2.5);
    let stage1_frame = render_rgba(&mut renderer, &mut cache, stage1_req);
    let (stage1_luma, stage1_bright) = core_luma(&stage1_frame, &base_mask);
    let (_, _, stage1_px, _) = bbox(&stage1_frame);

    fl.elapsed_sec = 0.065; // Stage 2 elemental Fresnel rim decay
    assert!(!fl.is_silhouette_stage());
    let mut stage2_req = base_req;
    stage2_req.dye_tint = fl.to_flash_dye_tint();
    assert!(stage2_req.dye_tint[3] > 1.0 && stage2_req.dye_tint[3] <= 2.0);
    let stage2_frame = render_rgba(&mut renderer, &mut cache, stage2_req);
    let (stage2_luma, stage2_bright) = core_luma(&stage2_frame, &base_mask);

    assert!(
        stage1_luma > stage2_luma + 45.0
            && stage2_luma > base_luma + 20.0
            && stage1_bright > stage2_bright + 200
            && stage1_bright > base_bright + 400
            && stage1_px > base_px,
        "Two-stage flash core luminance must step clearly: base={base_luma:.1}({base_bright}), stage2={stage2_luma:.1}({stage2_bright}), stage1={stage1_luma:.1}({stage1_bright}), px={base_px}->{stage1_px}"
    );
}
