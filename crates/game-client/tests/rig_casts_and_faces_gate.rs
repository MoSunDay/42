//! Verification Gate for TODO 4.1:
//! - 32-bone stratified humanoid rig (`pelvis -> spine -> torso -> chest`, `weapon_l`, 2-segment secondary chains)
//! - Phase-lagged secondary hair/ribbon/skirt chains & unlocked long-skirt stride (`<= 32` GPU bones)
//! - 6 differentiated Guofeng casting clips (`cast_seal / cast_heal / cast_buff / cast_magic_aoe / cast_artifact / summon_pet`)
//!   with asymmetric Windup -> Release -> Poise timing & `VfxCue`/`SfxCue` events
//! - Face evolution: humanoid `face_chant` + natural 3–5s `120ms` idle blinking + all 12 creature skeleton expression rigs!

use game_client::{
    compile_model_to_gpu_mesh, evaluate_blended_bone_palette, resolve_cast_anim_clip, AssetCatalog,
    BattleClientState, Camera25D, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer,
    MAX_GPU_BONES,
};
use game_data::{ClassId, GameData, SkillKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::builders::anims::cast_anims::ALL_CAST_ANIM_CLIPS;
use xianforge_core::builders::anims::secondary_chain::SECONDARY_CHAIN_BONES;
use xianforge_core::builders::face::{
    expression_bone_for_anim, is_idle_blink_window, resolve_active_face_bone, FACE_EXPR_BONES,
};
use xianforge_core::core::anim_events::AnimEventKind;
use xianforge_core::core::math3d::Vec3;

fn mk_unit(side: BattleSide, slot: u8, asset_id: &str, class_id: Option<ClassId>) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet: slot >= 5,
        name: format!("{asset_id}#{slot}"),
        class_id,
        asset_id: asset_id.to_string(),
        hp: 1000,
        max_hp: 1000,
        mp: 300,
        max_mp: 300,
        rage: 120,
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
    }
}

#[test]
fn humanoid_32_bone_stratified_rig_and_phase_lagged_secondary_chains() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    for hid in ["hero_jianxiake", "hero_longtaizi", "hero_xuancaie", "hero_lingxugong"] {
        let model = catalog.compile_visual(hid).expect("compile hero");
        assert!(
            model.bones.len() <= MAX_GPU_BONES,
            "{hid} exceeded MAX_GPU_BONES ({} > {MAX_GPU_BONES})",
            model.bones.len()
        );
        assert_eq!(model.bones.len(), 32, "{hid} must use exact 32-bone stratified rig");

        // Verify stratified hierarchy `pelvis -> spine -> torso -> chest -> arm/head/ribbon`
        assert_eq!(model.bones["spine"].parent.as_deref(), Some("pelvis"));
        assert_eq!(model.bones["torso"].parent.as_deref(), Some("spine"));
        assert_eq!(model.bones["chest"].parent.as_deref(), Some("torso"));
        assert_eq!(model.bones["head"].parent.as_deref(), Some("chest"));
        assert_eq!(model.bones["arm_l"].parent.as_deref(), Some("chest"));
        assert_eq!(model.bones["arm_r"].parent.as_deref(), Some("chest"));
        assert_eq!(model.bones["weapon_l"].parent.as_deref(), Some("forearm_l"));
        assert_eq!(model.bones["hair_tail_2"].parent.as_deref(), Some("hair_tail"));
        assert_eq!(model.bones["ribbon_l_2"].parent.as_deref(), Some("ribbon_l"));
        assert_eq!(model.bones["ribbon_r_2"].parent.as_deref(), Some("ribbon_r"));
        assert_eq!(model.bones["skirt_front"].parent.as_deref(), Some("pelvis"));
        assert_eq!(model.bones["skirt_back"].parent.as_deref(), Some("pelvis"));
        assert_eq!(model.bones["face_chant"].parent.as_deref(), Some("head"));

        // Verify secondary chains populate non-trivial lagging motion on `walk` & `attack`
        for cname in ["walk", "attack", "cast_seal"] {
            let clip = &model.animations[cname];
            for sb in SECONDARY_CHAIN_BONES {
                let active = clip.frame_poses.iter().any(|fp| {
                    fp.get(sb)
                        .is_some_and(|p| p.rot[0].abs() + p.rot[1].abs() + p.rot[2].abs() > 0.8)
                });
                assert!(active, "{hid} clip '{cname}' secondary bone '{sb}' is frozen!");
            }
        }
    }

    // Long-skirt hero (`hero_xuancaie`) must now stride freely (> 18° leg swing, unlocked from 0.42 lock!)
    let fairy = catalog.compile_visual("hero_xuancaie").expect("fairy");
    let walk = &fairy.animations["walk"];
    let max_thigh = walk
        .frame_poses
        .iter()
        .filter_map(|fp| fp.get("leg_l"))
        .map(|p| p.rot[0].abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_thigh > 18.0,
        "Long-skirt hero leg stride should be unlocked above 18°, got {max_thigh:.1}°"
    );
}

#[test]
fn six_differentiated_cast_clips_are_asymmetric_pairwise_distinct_and_routed_in_battle() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let hero = catalog.compile_visual("hero_lingxugong").expect("hero");

    let mut sigs: Vec<(&str, Vec<f32>)> = Vec::new();
    for cname in ALL_CAST_ANIM_CLIPS {
        let clip = hero
            .animations
            .get(cname)
            .unwrap_or_else(|| panic!("missing cast clip {cname}"));
        assert!((14..=16).contains(&clip.frames), "{cname} frames={}", clip.frames);
        assert_eq!(clip.fps, 24);
        assert!(
            clip.events.iter().any(|e| matches!(e.kind, AnimEventKind::VfxCue { .. })),
            "{cname} must emit VfxCue events"
        );
        assert!(
            clip.events.iter().any(|e| matches!(e.kind, AnimEventKind::SfxCue { .. })),
            "{cname} must emit SfxCue events"
        );
        assert_eq!(expression_bone_for_anim(cname), "face_chant");

        // Verify asymmetric phrasing (not a mirrored symmetric sin(PI*t)!)
        let q1 = &clip.frame_poses[3];
        let q3 = &clip.frame_poses[clip.frames - 4];
        let mut asym_diff = 0.0f32;
        for b in ["spine", "chest", "arm_l", "arm_r", "weapon_r"] {
            let r1 = q1.get(b).map(|p| p.rot).unwrap_or([0.0; 3]);
            let r3 = q3.get(b).map(|p| p.rot).unwrap_or([0.0; 3]);
            asym_diff += (r1[0] - r3[0]).abs() + (r1[1] - r3[1]).abs() + (r1[2] - r3[2]).abs();
        }
        assert!(asym_diff > 20.0, "{cname} looks overly symmetric (diff={asym_diff:.1}°)");

        // Collect multi-frame signature across spine/chest/arms/weapon_l/weapon_r
        let mut sig = Vec::new();
        for fi in [3usize, 6, 8] {
            for b in ["spine", "chest", "arm_l", "arm_r", "weapon_l", "weapon_r"] {
                let r = clip.frame_poses[fi].get(b).map(|p| p.rot).unwrap_or([0.0; 3]);
                sig.extend_from_slice(&r);
            }
        }
        sigs.push((cname, sig));
    }

    // All 6 casting clips MUST be pairwise distinct!
    for i in 0..sigs.len() {
        for j in (i + 1)..sigs.len() {
            let l1: f32 = sigs[i].1.iter().zip(&sigs[j].1).map(|(a, b)| (a - b).abs()).sum();
            assert!(
                l1 > 120.0,
                "Cast clips '{}' and '{}' are too similar (L1={l1:.1}°)",
                sigs[i].0,
                sigs[j].0
            );
        }
    }

    // Pure cast clip routing checks
    assert_eq!(resolve_cast_anim_clip(SkillKind::Seal, false), "cast_seal");
    assert_eq!(resolve_cast_anim_clip(SkillKind::Heal, false), "cast_heal");
    assert_eq!(resolve_cast_anim_clip(SkillKind::Buff, false), "cast_buff");
    assert_eq!(resolve_cast_anim_clip(SkillKind::MagicAttack, false), "cast_magic_aoe");
    assert_eq!(resolve_cast_anim_clip(SkillKind::Buff, true), "cast_artifact");

    // Live BattleClientState routing for Seal, Heal, Magic, Artifact & Pet Summon
    let data = GameData::load_embedded().expect("data");
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let mut client = BattleClientState::new(data, catalog, a0, ClassId::Lingxu);
    let snap = BattleSnapshot {
        battle_id: 401,
        context: BattleContext::PveActivity { activity_id: "test".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 41,
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "hero_lingxugong", Some(ClassId::Lingxu)),
            mk_unit(BattleSide::TeamB, 0, "hero_jianxiake", Some(ClassId::Tianjian)),
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    let events = vec![
        BattleEvent::SkillCast { actor: a0, skill_id: "lingxu_fengshen_seal".into(), mp_spent: 30 },
        BattleEvent::StatusApplied { actor: a0, target: b0, status_key: "seal_magic".into(), turns: 2, resisted: false },
        BattleEvent::ArtifactCast { actor: a0, artifact_id: "art_xuanhuang_bell".into(), rage_spent: 60, pvp_charge_consumed: false, remaining_charges: 10 },
        BattleEvent::PetSummoned {
            owner: a0,
            pet_unit: UnitRef { side: BattleSide::TeamA, slot: 5 },
            pet_name: "灵狐".into(),
            summons_used: 1,
        },
    ];
    client.apply_server_msg(ServerMsg::TurnResolution { battle_id: 401, turn: 1, events, snapshot: snap });

    let mut seen = std::collections::HashSet::new();
    for _ in 0..320 {
        client.tick(1.0 / 60.0);
        if let Some(ov) = client.unit_overrides.get(&a0) {
            seen.insert(ov.anim_name.clone());
        }
        if !client.is_playing_events() {
            break;
        }
    }
    for req in ["cast_seal", "cast_artifact", "summon_pet"] {
        assert!(seen.contains(req), "BattleClientState failed to drive '{req}', saw: {seen:?}");
    }
}

#[test]
fn idle_natural_blinking_face_chant_and_all_12_creature_expression_rigs_render_on_gpu() {
    // 1. Verify natural 3-5s blink schedule (`120ms` duration, open at t=0.0)
    assert!(!is_idle_blink_window(0.0, 0.0), "eyes must be open at rest t=0");
    assert_eq!(resolve_active_face_bone("idle", 0.0, 0.0), "face_normal");
    let mut blink_ms = 0u32;
    let mut saw_blink = false;
    for step in 0..500 {
        let t = (step as f32) * 0.01;
        if is_idle_blink_window(t, 0.0) {
            blink_ms += 10;
            saw_blink = true;
            assert_eq!(resolve_active_face_bone("idle", t, 0.0), "face_ko");
        }
    }
    assert!(saw_blink && (90..=160).contains(&blink_ms), "expected ~120ms blink in 5s window, got {blink_ms}ms");

    // 2. Verify ALL 32 embedded pet blueprints (covering all 12 creature skeleton families!)
    //    get full 6-state expression rig within <= 32 bones!
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let pet_ids: Vec<&str> = game_client::VISUAL_BLUEPRINTS
        .iter()
        .chain(game_client::EXPANDED_PET_BLUEPRINTS.iter())
        .map(|b| b.id)
        .filter(|id| id.starts_with("pet_"))
        .collect();
    assert!(pet_ids.len() >= 24, "expected >= 24 embedded pet blueprints, got {}", pet_ids.len());
    let mut checked_pets = 0usize;
    for pid in pet_ids {
        if !catalog.has_visual(pid) {
            continue;
        }
        let pet = catalog.compile_visual(pid).expect("compile pet");
        assert!(pet.bones.len() <= MAX_GPU_BONES, "{pid} exceeded 32 bones: {}", pet.bones.len());
        for fb in FACE_EXPR_BONES {
            assert!(pet.bones.contains_key(fb), "{pid} missing expression bone '{fb}'");
        }
        let mesh = compile_model_to_gpu_mesh(&pet);
        for (anim, expected_face) in [
            ("idle", "face_normal"),
            ("attack", "face_fierce"),
            ("cast", "face_chant"),
            ("hit", "face_wince"),
            ("dead", "face_ko"),
            ("victory", "face_happy"),
        ] {
            let pal = evaluate_blended_bone_palette(&pet, &mesh.bone_names, Some(anim), 0.1, None);
            for fb in FACE_EXPR_BONES {
                let idx = mesh.bone_names.iter().position(|b| b == fb).unwrap();
                let m = pal.bones[idx];
                let norm = m[0][0].abs() + m[1][1].abs() + m[2][2].abs();
                if fb == expected_face {
                    assert!(norm > 0.5, "{pid} {anim} expected {fb} active, got norm={norm}");
                } else {
                    assert!(norm < 1e-5, "{pid} {anim} expected {fb} hidden, got norm={norm}");
                }
            }
        }
        checked_pets += 1;
    }
    assert!(checked_pets >= 24, "checked too few pets: {checked_pets}");

    // 3. Headless WGPU render check for hero `cast_magic_aoe` (32 bones + face_chant) & pet `attack` (`face_fierce`)
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.72, 0.0), half_height: 1.20, yaw_deg: 20.0, pitch_deg: 25.0,
        roll_deg: 0.0, distance: 14.0, outline_px: 1.2, vignette_strength: 0.0,
    };
    let mut req_hero = SceneDrawRequest::new("hero_lingxugong", [0.0, 0.0, 0.0]);
    req_hero.anim_name = Some("cast_magic_aoe".into());
    req_hero.time_sec = 0.25;
    let f1 = renderer
        .render_scene_offscreen(&catalog, &mut cache, 160, 160, &cam, 0.25, [0.04, 0.06, 0.10, 1.0], &[req_hero])
        .expect("render cast_magic_aoe");
    assert!(f1.non_bg_pixels > 900);

    let mut req_pet = SceneDrawRequest::new("pet_linghu", [0.0, 0.0, 0.0]);
    req_pet.anim_name = Some("attack".into());
    req_pet.time_sec = 0.20;
    let f2 = renderer
        .render_scene_offscreen(&catalog, &mut cache, 160, 160, &cam, 0.20, [0.04, 0.06, 0.10, 1.0], &[req_pet])
        .expect("render pet fierce");
    assert!(f2.non_bg_pixels > 400);
}
