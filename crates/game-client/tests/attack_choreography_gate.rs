//! Verification Gate for TODO 3.4:
//! - 10 distinct weapon attack choreographies (14f @ 24fps, exact 0.250s HitFrame, Smear stretch, zero hair snap)
//! - 7 specialized physical moves (`attack_combo_1..3`, `attack_aoe`, `attack_pierce`, `charge_iaido`, `counter_attack`)
//! - Escalating Triple Slash combo (`1 -> 2 -> 3` + ground crack) & clean single-slash Basic Attack (zero `vfx_triple_slash` misuse)
//! - Leap-dash Approach (anticipation dip + parabolic vault + landing dust) & 180° agile turn Recovery (zero moonwalk!).

use game_client::{
    evaluate_blended_bone_palette, resolve_melee_attack_clip, AssetCatalog, BattleClientState,
    Camera25D, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};
use xianforge_core::builders::anims::attack_anims::{
    build_attack_clip, build_martial_attack_clips, ALL_SPECIAL_ATTACK_CLIPS,
    ALL_WEAPON_ATTACK_ARCHETYPES,
};
use xianforge_core::builders::anims::poses::humanoid_stance_for_weapon;
use xianforge_core::builders::face::expression_bone_for_anim;
use xianforge_core::core::anim_events::{first_hit_frame_delay_secs, AnimEventKind};
use xianforge_core::core::math3d::Vec3;

fn mk_unit(side: BattleSide, slot: u8, asset_id: &str, hp: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet: slot >= 5,
        name: format!("{asset_id}#{slot}"),
        class_id: if slot < 5 { Some(ClassId::Tianjian) } else { None },
        asset_id: asset_id.to_string(),
        hp,
        max_hp: 1200,
        mp: 200,
        max_mp: 200,
        rage: 80,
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

fn max_secondary_delta_deg(clip: &xianforge_core::core::ir::AnimationClip) -> f32 {
    let mut max_d = 0.0f32;
    for bone in ["hair_tail", "ribbon_l", "ribbon_r"] {
        for win in clip.frame_poses.windows(2) {
            let a = win[0].get(bone).map(|p| p.rot).unwrap_or([0.0; 3]);
            let b = win[1].get(bone).map(|p| p.rot).unwrap_or([0.0; 3]);
            for k in 0..3 {
                max_d = max_d.max((b[k] - a[k]).abs());
            }
        }
    }
    max_d
}

#[test]
fn all_10_weapons_and_7_special_moves_have_hit_events_smear_smooth_hair_and_no_floor_clip() {
    let mut weapon_sigs: Vec<(&str, Vec<f32>)> = Vec::new();

    for wtype in ALL_WEAPON_ATTACK_ARCHETYPES {
        let stance = humanoid_stance_for_weapon(wtype);
        let clip = build_attack_clip(wtype, &stance, false);
        assert!(
            (12..=16).contains(&clip.frames),
            "{wtype} frames={} not in 12..=16",
            clip.frames
        );
        assert_eq!(clip.fps, 24);
        let hit_delay = first_hit_frame_delay_secs(&clip.events, clip.frames, clip.fps)
            .expect("HitFrame required");
        assert!(
            (hit_delay - 0.250).abs() < 0.002,
            "{wtype} HitFrame delay={hit_delay:.4}s != 0.250s"
        );
        let has_trail_start = clip.events.iter().any(|e| matches!(e.kind, AnimEventKind::WeaponTrailStart));
        let has_trail_end = clip.events.iter().any(|e| matches!(e.kind, AnimEventKind::WeaponTrailEnd));
        assert!(has_trail_start && has_trail_end, "{wtype} missing WeaponTrailStart/End");

        // Local Smear stretch active near impact and restored to [1,1,1] at frame 0 & final frame
        let peak_smear = clip.frame_poses[5..=6]
            .iter()
            .filter_map(|p| p.get("weapon_r"))
            .map(|bp| bp.scale[0].max(bp.scale[1]).max(bp.scale[2]))
            .fold(1.0f32, f32::max);
        assert!(peak_smear > 1.15, "{wtype} peak weapon smear {peak_smear:.2} too weak");
        assert_eq!(clip.frame_poses[0]["weapon_r"].scale, [1.0, 1.0, 1.0]);
        assert_eq!(clip.frame_poses[clip.frames - 1]["weapon_r"].scale, [1.0, 1.0, 1.0]);

        // Smooth secondary hair/ribbon wave (zero 1-frame snap!)
        let max_snap = max_secondary_delta_deg(&clip);
        assert!(max_snap < 12.0, "{wtype} secondary hair/ribbon snap={max_snap:.2}° >= 12°");

        // Zero floor clipping
        for (fi, fp) in clip.frame_poses.iter().enumerate() {
            let py = fp.get("pelvis").map(|p| p.pos[1]).unwrap_or(0.0);
            assert!(py >= -0.09, "{wtype} frame {fi} pelvis dipped below floor: {py}");
        }

        // Collect arm+weapon trajectory signature for pairwise distinctness proof
        let mut sig = Vec::new();
        for fi in [3usize, 6] {
            for b in ["arm_r", "forearm_r", "weapon_r", "torso"] {
                let r = clip.frame_poses[fi].get(b).map(|p| p.rot).unwrap_or([0.0; 3]);
                sig.extend_from_slice(&r);
            }
        }
        weapon_sigs.push((wtype, sig));
    }

    // All 10 weapon archetypes MUST be pairwise distinct (zero fallback collisions!)
    for i in 0..weapon_sigs.len() {
        for j in (i + 1)..weapon_sigs.len() {
            let dist: f32 = weapon_sigs[i]
                .1
                .iter()
                .zip(&weapon_sigs[j].1)
                .map(|(a, b)| (a - b).abs())
                .sum();
            assert!(
                dist > 35.0,
                "Weapons '{}' and '{}' collided in trajectory (L1 diff={dist:.1}°)",
                weapon_sigs[i].0,
                weapon_sigs[j].0
            );
        }
    }

    // Verify all 7 specialized physical move clips
    let sword_stance = humanoid_stance_for_weapon("sword");
    let specials = build_martial_attack_clips("sword", &sword_stance, false);
    for name in ALL_SPECIAL_ATTACK_CLIPS {
        let clip = specials.get(name).unwrap_or_else(|| panic!("missing special clip {name}"));
        assert!((12..=16).contains(&clip.frames), "{name} frames={}", clip.frames);
        let hit_t = first_hit_frame_delay_secs(&clip.events, clip.frames, clip.fps);
        assert!(hit_t.is_some(), "{name} must carry HitFrame event");
        let max_snap = max_secondary_delta_deg(clip);
        assert!(max_snap < 12.0, "{name} secondary hair/ribbon snap={max_snap:.2}°");
        for fp in &clip.frame_poses {
            let py = fp.get("pelvis").map(|p| p.pos[1]).unwrap_or(0.0);
            assert!(py >= -0.09, "{name} clipped underground: {py}");
        }
        assert_eq!(expression_bone_for_anim(name), "face_fierce");
    }

    // Escalating combo_1 -> combo_2 -> combo_3 (aerial leap + 360° spin + biggest vfx_scale)
    let c1_scale = specials["attack_combo_1"].frame_poses[6]["vfx_root"].scale[0];
    let c2_scale = specials["attack_combo_2"].frame_poses[6]["vfx_root"].scale[0];
    let c3 = &specials["attack_combo_3"];
    let c3_scale = c3.frame_poses[6]["vfx_root"].scale[0];
    assert!(c3_scale > c2_scale && c2_scale > c1_scale, "combo scales must escalate: {c1_scale} < {c2_scale} < {c3_scale}");
    let c3_max_y = c3.frame_poses.iter().map(|f| f["pelvis"].pos[1]).fold(0.0f32, f32::max);
    let c3_max_yaw = c3.frame_poses.iter().map(|f| f["pelvis"].rot[1]).fold(0.0f32, f32::max);
    assert!(c3_max_y > 0.22 && c3_max_yaw >= 359.0, "combo_3 must leap ({c3_max_y}) & 360° spin ({c3_max_yaw})");

    let aoe_max_yaw = specials["attack_aoe"].frame_poses.iter().map(|f| f["pelvis"].rot[1]).fold(0.0f32, f32::max);
    assert!(aoe_max_yaw >= 359.0, "attack_aoe must perform 360° whirl, got {aoe_max_yaw}");
    let pierce_min_y = specials["attack_pierce"].frame_poses.iter().map(|f| f["pelvis"].pos[1]).fold(0.0f32, f32::min);
    let pierce_max_z = specials["attack_pierce"].frame_poses.iter().map(|f| f["pelvis"].pos[2]).fold(0.0f32, f32::max);
    assert!(pierce_min_y < -0.055 && pierce_max_z > 0.22, "attack_pierce must crouch ({pierce_min_y}) & lance ({pierce_max_z})");
}

#[test]
fn triple_slash_combo_basic_single_slash_vault_approach_and_180_turn_recovery() {
    let data = GameData::load_embedded().expect("data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };

    // Pure clip router checks
    assert_eq!(resolve_melee_attack_clip(Some("tianjian_triple_slash"), 0, true), "attack_combo_1");
    assert_eq!(resolve_melee_attack_clip(Some("tianjian_triple_slash"), 1, true), "attack_combo_2");
    assert_eq!(resolve_melee_attack_clip(Some("tianjian_triple_slash"), 2, true), "attack_combo_3");
    assert_eq!(resolve_melee_attack_clip(Some("tianjian_pierce_star"), 0, false), "attack_pierce");
    assert_eq!(resolve_melee_attack_clip(Some("tianjian_frost_blades"), 0, false), "attack_aoe");
    assert_eq!(resolve_melee_attack_clip(Some("tianjian_cangfeng"), 0, false), "charge_iaido");
    assert_eq!(resolve_melee_attack_clip(None, 0, false), "attack");

    // 1. Standalone Basic Attack: crisp single slash (ZERO vfx_triple_slash!), vault Approach, 180° Recovery!
    let mut client = BattleClientState::new(data.clone(), catalog.clone(), a0, ClassId::Tianjian);
    let snap = BattleSnapshot {
        battle_id: 304,
        context: BattleContext::PveActivity { activity_id: "test".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 34,
        units: vec![
            mk_unit(BattleSide::TeamA, 0, "hero_jianxiake", 1200),
            mk_unit(BattleSide::TeamB, 0, "hero_longtaizi", 1200),
        ],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    let basic_events = vec![BattleEvent::DamageDealt {
        actor: a0,
        target: b0,
        amount: 160,
        shield_absorbed: 0,
        is_crit: false,
        is_magic_combo: false,
        protected_by: None,
    }];
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 304,
        turn: 1,
        events: basic_events,
        snapshot: snap.clone(),
    });

    let (_, base_yaw_a) = client.unit_world_pos(a0);
    let mut saw_anticipation_dip = false;
    let mut saw_approach_vault = false;
    let mut saw_landing_dust = false;
    let mut saw_basic_attack_clip = false;
    let mut saw_180_turn_recovery = false;
    let mut saw_recovery_vault = false;
    let mut saw_basic_slash_vfx = false;

    for step in 0..240 {
        client.tick(1.0 / 60.0);
        let (_, draws) = client.build_25d_battle_draws(step as f32 / 60.0);
        if draws.iter().any(|d| d.asset_id == "__vfx_fx__:slash:sword") {
            saw_basic_slash_vfx = true;
        }
        if let Some(ov) = client.unit_overrides.get(&a0) {
            let dot_peak = ov.world_offset[0] * ov.peak_offset[0] + ov.world_offset[2] * ov.peak_offset[2];
            if ov.anim_name == "dash" {
                if dot_peak < -0.02 {
                    saw_anticipation_dip = true;
                }
                if ov.world_offset[1] > 0.16 {
                    saw_approach_vault = true;
                }
                assert!(ov.world_offset[1] >= 0.0, "Approach vault must never sink underground");
            } else if ov.anim_name == "attack" {
                saw_basic_attack_clip = true;
                if client.particle_pool.active_count() > 0 {
                    saw_landing_dust = true;
                }
            } else if ov.anim_name == "walk" {
                if (ov.yaw_offset_deg - 180.0).abs() < 5.0 {
                    saw_180_turn_recovery = true;
                    // Verify rendered draw request carries the 180° rotated yaw!
                    if let Some(hd) = draws.iter().find(|d| d.asset_id == "hero_jianxiake") {
                        assert!((hd.yaw_deg - (base_yaw_a + 180.0)).abs() < 6.0);
                    }
                }
                if ov.world_offset[1] > 0.10 {
                    saw_recovery_vault = true;
                }
            }
        }
        if !client.is_playing_events() {
            break;
        }
    }
    assert!(!client.vfx_history.iter().any(|v| v == "vfx_triple_slash"), "Basic attack MUST NOT misuse vfx_triple_slash!");
    assert!(saw_anticipation_dip, "Approach dash must exhibit backward anticipation dip before leap");
    assert!(saw_approach_vault, "Approach dash must perform parabolic airborne vault");
    assert!(saw_landing_dust, "Approach touchdown must emit landing dust burst");
    assert!(saw_basic_attack_clip, "Basic attack must play weapon-authentic 'attack' clip");
    assert!(saw_basic_slash_vfx, "Basic attack must spawn crisp single-blade slash VFX");
    assert!(saw_180_turn_recovery && saw_recovery_vault, "Recovery must turn 180° and vault forward (zero moonwalk!)");

    // 2. Triple Slash: escalates attack_combo_1 -> attack_combo_2 -> attack_combo_3 + ground crack decal!
    let triple_events = vec![
        BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_triple_slash".into(), mp_spent: 35 },
        BattleEvent::DamageDealt { actor: a0, target: b0, amount: 150, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a0, target: b0, amount: 210, shield_absorbed: 0, is_crit: false, is_magic_combo: false, protected_by: None },
        BattleEvent::DamageDealt { actor: a0, target: b0, amount: 340, shield_absorbed: 0, is_crit: true, is_magic_combo: false, protected_by: None },
    ];
    client.apply_server_msg(ServerMsg::TurnResolution { battle_id: 304, turn: 2, events: triple_events, snapshot: snap });
    let mut combo_order = Vec::new();
    let mut saw_crack_decal = false;
    for step in 0..320 {
        client.tick(1.0 / 60.0);
        if let Some(ov) = client.unit_overrides.get(&a0) {
            if ov.anim_name.starts_with("attack_combo_") && combo_order.last() != Some(&ov.anim_name) {
                combo_order.push(ov.anim_name.clone());
            }
        }
        let (_, draws) = client.build_25d_battle_draws(step as f32 / 60.0);
        if draws.iter().any(|d| d.asset_id == "__vfx_fx__:circle:crack_phys") {
            saw_crack_decal = true;
        }
        if !client.is_playing_events() {
            break;
        }
    }
    assert_eq!(combo_order, vec!["attack_combo_1", "attack_combo_2", "attack_combo_3"]);
    assert!(saw_crack_decal, "Combo finisher (#3) must spawn ground crack decal");

    // 3. Pet fallback safety + headless GPU render of attack_combo_3 peak smear frame
    let pet = catalog.compile_visual("pet_paopao").expect("pet");
    let pet_mesh = game_client::compile_model_to_gpu_mesh(&pet);
    for clip in ALL_SPECIAL_ATTACK_CLIPS {
        let pal = evaluate_blended_bone_palette(&pet, &pet_mesh.bone_names, Some(clip), 0.25, None);
        assert!(pal.bones[0][0][0].is_finite());
    }
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut req = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    req.anim_name = Some("attack_combo_3".into());
    req.time_sec = 0.25;
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.80, 0.0), half_height: 1.25, yaw_deg: 20.0, pitch_deg: 25.0,
        roll_deg: 0.0, distance: 14.0, outline_px: 1.2, vignette_strength: 0.0,
    };
    let frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 160, 160, &cam, 0.25, [0.04, 0.06, 0.10, 1.0], &[req])
        .expect("render combo 3");
    assert!(frame.non_bg_pixels > 900);
}
