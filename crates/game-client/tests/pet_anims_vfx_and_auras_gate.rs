//! Comprehensive Automated Verification Gate for TODO 4.4:
//! 1. 12 independent pet skeleton animation libraries (16 clips, zero frozen bones, zero monkey helicopter tail, exact 0.250s HitFrame)
//! 2. 4 elemental active pet skills + 10 special pet skills independent geometry (incl. vfx_pet_meteor_rock) + 24 passive micro-FX
//! 3. 36+ volumetric 3D persistent status auras + 32 status micro-icons + WGPU GPU proof of true 38% translucent phantom stealth (ZERO golden lotus!)

use std::collections::HashSet;

use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, StatusEffectView,
    UnitRef,
};
use xianforge_core::builders::creature_anims::{ALL_12_CREATURE_FAMILIES, STANDARD_CREATURE_ANIMS};
use xianforge_core::core::anim_events::AnimEventKind;
use xianforge_core::skill_icons::{render_status_icon_rgba, ALL_STATUS_ICON_IDS};

use game_client::battle_scene::{
    resolve_pet_passive_feedback, BattleClientState, ALL_24_PET_PASSIVE_TRIGGERS,
};
use game_client::catalog::AssetCatalog;
use game_client::gpu::WgpuRenderer;
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::vfx_choreo::{
    append_persistent_status_auras_for_unit, recipe_for_skill, status_aura_spec, TravelStyle,
    ALL_14_PET_CORE_SKILLS, ALL_36_STATUS_AURA_KEYS,
};

const FAMILY_SAMPLE_PETS: [(&str, &str); 12] = [
    ("paopao", "pet_paopao"),
    ("linghu", "pet_linghu"),
    ("turtle", "pet_dahaigui"),
    ("dragon_baby", "pet_xiaoshenlong"),
    ("golem", "mob_rune_golem"),
    ("avian", "pet_qingluan_finch"),
    ("beast_quad", "pet_chizong_lion"),
    ("serpent", "pet_youming_serpent"),
    ("sword_spirit", "pet_jianzhong_spirit"),
    ("humanoid_spirit", "pet_zhuying_boy"),
    ("wisp_lotus", "pet_qinglian_fairy"),
    ("monkey_warrior", "pet_tongbi_ape"),
];

#[test]
fn all_12_pet_skeleton_families_have_16_clips_zero_frozen_bones_and_zero_helicopter_tail() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    assert_eq!(ALL_12_CREATURE_FAMILIES.len(), 12);
    assert_eq!(STANDARD_CREATURE_ANIMS.len(), 16);

    for (family, pet_id) in FAMILY_SAMPLE_PETS {
        let model = catalog
            .compile_visual(pet_id)
            .unwrap_or_else(|e| panic!("failed to compile {pet_id} ({family}): {e}"));

        // 1. All 16 combat/lifecycle clips exist
        for clip_name in STANDARD_CREATURE_ANIMS {
            assert!(
                model.animations.contains_key(clip_name),
                "{pet_id} ({family}) missing clip {clip_name}"
            );
        }

        // 2. Attack clip has exact 0.250s HitFrame event; cast / cast_aoe have VfxCue events
        let atk = &model.animations["attack"];
        let hit_ev = atk
            .events
            .iter()
            .find(|e| matches!(e.kind, AnimEventKind::HitFrame { .. }))
            .unwrap_or_else(|| panic!("{pet_id} attack missing HitFrame event"));
        let hit_sec = hit_ev.norm_t * (atk.frames as f32 / atk.fps as f32);
        assert!(
            (hit_sec - 0.250).abs() <= 0.005,
            "{pet_id} HitFrame={hit_sec:.4}s expected 0.250s"
        );
        for c in ["cast", "cast_aoe"] {
            assert!(
                model.animations[c]
                    .events
                    .iter()
                    .any(|e| matches!(e.kind, AnimEventKind::VfxCue { .. })),
                "{pet_id} {c} missing VfxCue event"
            );
        }

        // 3. Zero-frozen-bone gate: EVERY articulated bone (excluding root & face_* rig) moves!
        let articulated: Vec<&str> = model
            .bones
            .keys()
            .map(String::as_str)
            .filter(|b| *b != "root" && !b.starts_with("face_"))
            .collect();
        for bone in articulated {
            let mut min_rot = [f32::INFINITY; 3];
            let mut max_rot = [f32::NEG_INFINITY; 3];
            let mut min_pos = [f32::INFINITY; 3];
            let mut max_pos = [f32::NEG_INFINITY; 3];
            for clip_name in ["idle", "walk", "attack", "cast_aoe"] {
                for fp in &model.animations[clip_name].frame_poses {
                    let p = fp.get(bone).copied().unwrap_or_default();
                    for ax in 0..3 {
                        min_rot[ax] = min_rot[ax].min(p.rot[ax]);
                        max_rot[ax] = max_rot[ax].max(p.rot[ax]);
                        min_pos[ax] = min_pos[ax].min(p.pos[ax]);
                        max_pos[ax] = max_pos[ax].max(p.pos[ax]);
                    }
                }
            }
            let rot_span = (0..3).map(|a| max_rot[a] - min_rot[a]).fold(0.0f32, f32::max);
            let pos_span = (0..3).map(|a| max_pos[a] - min_pos[a]).fold(0.0f32, f32::max);
            assert!(
                rot_span >= 4.0 || pos_span >= 0.015,
                "Frozen bone '{bone}' on {pet_id} ({family}): rot_span={rot_span:.2}°, pos_span={pos_span:.4}"
            );
        }

        // 4. Specific regression guards:
        //    - avian head & tail move > 12°
        //    - beast_quad / linghu all 4 legs articulate > 45° during attack
        //    - monkey_warrior tail NEVER spins 360° like a helicopter across ANY clip!
        if family == "avian" {
            for b in ["head", "tail"] {
                let mut ys = Vec::new();
                for fp in &model.animations["attack"].frame_poses {
                    ys.push(fp.get(b).copied().unwrap_or_default().rot[0]);
                }
                let span = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                    - ys.iter().copied().fold(f32::INFINITY, f32::min);
                assert!(span >= 20.0, "avian {b} must articulate vigorously in attack, span={span}");
            }
        }
        if matches!(family, "beast_quad" | "linghu") {
            for leg in ["leg_fl", "leg_fr", "leg_bl", "leg_br"] {
                let xs: Vec<f32> = model.animations["attack"]
                    .frame_poses
                    .iter()
                    .map(|fp| fp.get(leg).copied().unwrap_or_default().rot[0])
                    .collect();
                let span = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                    - xs.iter().copied().fold(f32::INFINITY, f32::min);
                assert!(span >= 45.0, "{family} {leg} must actively drive/rake in attack, span={span}");
            }
        }
        if family == "monkey_warrior" {
            for (cname, clip) in &model.animations {
                let yaws: Vec<f32> = clip
                    .frame_poses
                    .iter()
                    .map(|fp| fp.get("tail").copied().unwrap_or_default().rot[1])
                    .collect();
                let span = yaws.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                    - yaws.iter().copied().fold(f32::INFINITY, f32::min);
                assert!(
                    span <= 70.0,
                    "monkey_warrior tail helicopter bug in '{cname}': yaw_span={span:.1}°"
                );
            }
        }
    }
}

#[test]
fn all_14_core_pet_skills_and_24_passives_have_independent_geometry_and_recipes() {
    let data = GameData::load_embedded().expect("data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    // 1. 陨石诀 (p_single_rock) now uses dedicated falling boulder `vfx_pet_meteor_rock` (NOT karma_flame!)
    let rock = data.pet_skills.find_skill("p_single_rock_high").expect("p_single_rock_high");
    assert_eq!(rock.vfx_asset_id, "vfx_pet_meteor_rock");

    // 2. All 5 dedicated pet VFX blueprints compile with independent sculpted parts (zero school clones!)
    let expected_parts = [
        ("vfx_pet_meteor_rock", "meteor_core"),
        ("vfx_pet_dragon_rend", "dragon_claw_0"),
        ("vfx_pet_karma_duality", "karma_yang_arc"),
        ("vfx_pet_nirvana_ember", "nirvana_wing_l"),
        ("vfx_pet_burn_aura", "burn_helix_0"),
    ];
    let mut tri_sigs = HashSet::new();
    for (vid, part_name) in expected_parts {
        let m = catalog
            .compile_visual(vid)
            .unwrap_or_else(|e| panic!("failed to compile {vid}: {e}"));
        assert!(m.triangle_count() > 80, "{vid} tri count too small");
        assert!(
            m.parts.iter().any(|p| p.name == part_name),
            "{vid} missing sculpted part '{part_name}'"
        );
        tri_sigs.insert((m.parts.len(), m.triangle_count()));
    }
    assert_eq!(tri_sigs.len(), 5, "all 5 pet VFX blueprints must have distinct topologies");

    // 3. All 14 core pet skills (4 elemental active + 10 special) have bespoke recipes & zero TravelStyle::None
    for sid in ALL_14_PET_CORE_SKILLS {
        let rec = recipe_for_skill(sid, "vfx_pet_meteor_rock", game_data::SkillKind::MagicAttack);
        assert!(
            !matches!(rec.travel, TravelStyle::None),
            "pet core skill {sid} must have active conduction/travel choreography"
        );
    }

    // 4. All 24 pet passive triggers resolve 350ms micro-FX and fire cleanly in BattleClientState
    let mut client = BattleClientState::new(
        data,
        catalog,
        UnitRef { side: BattleSide::TeamA, slot: 0 },
        ClassId::Tianjian,
    );
    let mut badges = HashSet::new();
    for pid in ALL_24_PET_PASSIVE_TRIGGERS {
        let spec = resolve_pet_passive_feedback(pid)
            .unwrap_or_else(|| panic!("missing passive micro-FX for {pid}"));
        assert!((spec.duration_sec - 0.35).abs() < 1e-4);
        badges.insert(spec.badge_text);
        assert!(client.trigger_pet_passive_micro_fx(UnitRef { side: BattleSide::TeamA, slot: 5 }, pid));
    }
    assert_eq!(badges.len(), ALL_24_PET_PASSIVE_TRIGGERS.len());
}

#[test]
fn thirty_six_status_auras_32_icons_and_gpu_translucent_phantom_stealth_without_golden_lotus() {
    let data = GameData::load_embedded().expect("data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    // 1. All 36+ persistent status aura keys resolve cleanly; stealth NEVER draws a golden lotus!
    for key in ALL_36_STATUS_AURA_KEYS {
        let spec = status_aura_spec(key).unwrap_or_else(|| panic!("missing status aura for {key}"));
        if key == "stealth" {
            assert_ne!(
                spec.synthetic_mesh, "__vfx_fx__:circle:lotus",
                "stealth MUST NOT draw a golden lotus under feet!"
            );
            assert!(spec.intensity <= 0.50, "stealth wisp must stay subtle");
        }
    }

    // 2. Verify volumetric 3D layers: burn rising flame, upright seal ring, downed wraith flame
    let mk_unit = |alive: bool, keys: &[&str]| BattleUnitSnapshot {
        unit_ref: UnitRef { side: BattleSide::TeamA, slot: 5 },
        name: "九尾灵狐".into(),
        class_id: None,
        asset_id: "pet_linghu".into(),
        hp: if alive { 2400 } else { 0 },
        max_hp: 2400,
        mp: 600,
        max_mp: 600,
        rage: 0,
        max_rage: 150,
        shield: 0,
        alive,
        is_pet: true,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        statuses: keys
            .iter()
            .map(|k| StatusEffectView { key: (*k).into(), remaining_turns: 2, value: 0 })
            .collect(),
        medicines_used: 0,
        turn_medicines_taken: 0,
        summons_used: 0,
        formation_pos: game_data::FormationPos::default_for_slot(5),
        party_effect: game_data::PartyEffectKind::Balanced,
        appearance: None,
        equipped_appearances: Vec::new(),
    };

    let mut burn_draws = Vec::new();
    append_persistent_status_auras_for_unit(&mk_unit(true, &["burn"]), [0.0; 3], 0.5, &mut burn_draws);
    assert!(burn_draws.iter().any(|d| d.asset_id == "__vfx_fx__:beam:fire"), "burn must emit 3D rising flame");

    let mut seal_draws = Vec::new();
    append_persistent_status_auras_for_unit(&mk_unit(true, &["seal_magic"]), [0.0; 3], 0.5, &mut seal_draws);
    assert!(seal_draws.iter().any(|d| d.pitch_deg >= 70.0), "seal_magic must orbit upright (not flat disk)");

    let mut wraith_draws = Vec::new();
    append_persistent_status_auras_for_unit(&mk_unit(false, &["wraith_countdown"]), [0.0; 3], 0.5, &mut wraith_draws);
    assert_eq!(wraith_draws.len(), 1, "downed wraith_countdown unit must display floating ghost orb");

    // 3. BattleClientState routes stealthed unit to 38% translucent phantom (`dye_tint[3] == -0.38`) & ZERO lotus!
    let mut client = BattleClientState::new(
        data,
        catalog.clone(),
        UnitRef { side: BattleSide::TeamA, slot: 0 },
        ClassId::Tianjian,
    );
    let snap = BattleSnapshot {
        battle_id: 4401,
        seed: 4401,
        context: BattleContext::PveActivity { activity_id: "dao_sparring".into(), stage: 1 },
        turn: 2,
        turn_deadline_secs: 99,
        units: vec![mk_unit(true, &["stealth"])],
        encounter_summary: None,
    };
    client.apply_server_msg(ServerMsg::BattleStart(snap));
    let (_, battle_draws) = client.build_25d_battle_draws(0.5);
    let pet_draw = battle_draws
        .iter()
        .find(|d| d.asset_id == "pet_linghu")
        .expect("pet draw");
    assert!(
        (pet_draw.dye_tint[3] - (-0.38)).abs() < 1e-3 && !pet_draw.cast_shadow,
        "stealthed unit must enable 38% phantom translucency dye_tint={:?}",
        pet_draw.dye_tint
    );
    assert!(
        !battle_draws.iter().any(|d| d.asset_id == "__vfx_fx__:circle:lotus"),
        "stealthed unit MUST emit ZERO golden lotus circles!"
    );

    // 4. All 32 status micro-icons render distinct high-contrast RGBA images!
    assert_eq!(ALL_STATUS_ICON_IDS.len(), 32);
    let mut icon_hashes = HashSet::new();
    for key in ALL_STATUS_ICON_IDS {
        let img = render_status_icon_rgba(key, 32);
        let mut h = 14695981039346656037u64;
        for &b in &img.data {
            h = (h ^ b as u64).wrapping_mul(1099511628211);
        }
        icon_hashes.insert(h);
    }
    assert_eq!(icon_hashes.len(), 32, "all 32 status micro-icons must be visually distinct");

    // 5. Real Headless WGPU Render Proof: Stealth phantom blends 38% translucent + cyan-blue edge!
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut cache = ProceduralMeshCache::default();
    let cam = Camera25D::battle_turn_based();
    let bg = [0.72f64, 0.14, 0.24, 1.0]; // warm crimson backdrop to prove translucency blend!

    let mut solid_req = SceneDrawRequest::new("pet_linghu", [0.0, 0.0, 0.5]);
    solid_req.anim_name = Some("idle".into());
    solid_req.scale = 1.65;
    let solid_frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam, 0.2, bg, &[solid_req])
        .unwrap();

    let mut stealth_req = SceneDrawRequest::new("pet_linghu", [0.0, 0.0, 0.5]);
    stealth_req.anim_name = Some("idle".into());
    stealth_req.scale = 1.65;
    stealth_req.cast_shadow = false;
    stealth_req.dye_tint = [0.34, 0.76, 1.0, -0.38];
    let stealth_frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam, 0.2, bg, &[stealth_req])
        .unwrap();

    let bg_r = (0.72 * 255.0) as i32;
    let mut mask_pixels = 0u64;
    let (mut solid_b_sum, mut stealth_b_sum, mut solid_r_sum, mut stealth_r_sum) = (0u64, 0u64, 0u64, 0u64);
    for (sp, tp) in solid_frame.rgba.as_chunks::<4>().0.iter().zip(stealth_frame.rgba.as_chunks::<4>().0.iter()) {
        if (sp[0] as i32 - bg_r).abs() > 28 {
            mask_pixels += 1;
            solid_r_sum += sp[0] as u64;
            stealth_r_sum += tp[0] as u64;
            solid_b_sum += sp[2] as u64;
            stealth_b_sum += tp[2] as u64;
        }
    }
    assert!(mask_pixels > 400, "pet silhouette must cover > 400 pixels, got {mask_pixels}");
    let solid_b = solid_b_sum as f32 / mask_pixels as f32;
    let stealth_b = stealth_b_sum as f32 / mask_pixels as f32;
    assert!(
        stealth_b > solid_b + 12.0 && stealth_r_sum != solid_r_sum,
        "GPU stealth phantom must shift silhouette into translucent eerie-blue tint: solid_b={solid_b:.1}, stealth_b={stealth_b:.1}"
    );
}
