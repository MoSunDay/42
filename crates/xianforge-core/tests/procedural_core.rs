use xianforge_core::{
    analyze_map_connectivity, compile_procedural_blueprint, find_walkable_path,
    generate_xianmeng_ui_components, parse_yaml, synthesize_audio_blueprint,
};
use xianforge_core::maps_core::scaffold_map;

#[test]
fn core_compiles_hero_and_ui_and_map_without_fs() {
    let yaml = include_str!("../../../assets/characters/hero_jianxiake.yaml");
    let bp = parse_yaml(yaml).expect("parse hero yaml");
    let model = compile_procedural_blueprint(&bp).expect("compile hero IR");
    assert!(model.triangle_count() > 5000);
    assert!(model.bones.len() >= 10);

    let ui = generate_xianmeng_ui_components();
    assert_eq!(ui.len(), 51);
    for g in ["frame_grade_wu.png", "frame_grade_ding.png", "frame_grade_bing.png", "frame_grade_yi.png", "frame_grade_jia.png"] {
        assert!(ui.iter().any(|c| c.filename == g), "missing five-tier procedural frame {g}");
    }
    assert!(ui.iter().all(|c| c.image.non_transparent_pixels() > 32));

    let bgm_yaml = include_str!("../../../assets/audio/bgm/bgm_guild_war_battle.yaml");
    let bgm_bp = parse_yaml(bgm_yaml).expect("parse bgm yaml");
    let audio = synthesize_audio_blueprint(&bgm_bp, 0).expect("synth bgm");
    assert!(audio.duration_sec() > 10.0);

    let map = scaffold_map("mem_test", "内存测试图", 10, 10, "pvp", 5, "bgm_guild_war_battle");
    let conn = analyze_map_connectivity(&map);
    assert!(conn.errors.is_empty());
    assert!(find_walkable_path(&map, (2, 2), (7, 7)).is_some());
}

#[test]
fn map_v2_elevation_footprints_astar_and_portal_graph() {
    use xianforge_core::{
        find_walkable_path_nearest, parse_json, validate_world_portal_graph, MapDecal, MapMarker,
        MapProp, TERRAIN_PALETTE,
    };

    assert_eq!(TERRAIN_PALETTE.len(), 16);

    // 1. v1 JSON backward compatibility
    let v1_json = include_str!("../../../assets/maps/map_changan_city.json");
    let v1_val = parse_json(v1_json).expect("parse map json");
    let v1_map = xianforge_core::MapData::from_value(&v1_val).expect("load v1 map");
    assert_eq!(v1_map.elevation.len(), v1_map.height);
    assert!(analyze_map_connectivity(&v1_map).errors.is_empty());

    // 2. v2 schema round-trip, multi-cell footprints, elevation step guard & 8-dir A*
    let mut m = scaffold_map("v2_arena", "测试仙域", 16, 14, "safe", 2, "bgm_changan_city");
    // Build a river across x=8 with a wooden bridge at y=7
    for y in 1..13 {
        m.tiles[y][8] = 6;
        m.elevation[y][8] = 0;
        m.walkable[y][8] = 0;
    }
    m.tiles[7][8] = 15; // wood_bridge
    m.elevation[7][8] = 1;
    m.walkable[7][8] = 1;

    // Sheer cliff pedestal at (12, 5) with elev=3 surrounded by elev=1 (delta 2 -> unscalable)
    m.elevation[5][12] = 3;
    // Stepped ramp at (11, 5) with elev=2 -> now (10,5)->(11,5)->(12,5) is climbable!
    m.elevation[5][11] = 2;

    // Multi-cell prop 3x3 at (4, 4)
    let mut prop = MapProp::simple(4, 4, "scene_changan_pavilion", true, 1.4, "亭台");
    prop.footprint = [3, 3];
    prop.yaw_deg = 45.0;
    m.props.push(prop);
    m.sync_prop_footprints();
    assert!(!m.is_walkable(3, 3));
    assert!(!m.is_walkable(5, 5));

    m.decals.push(MapDecal {
        x: 8.0,
        y: 7.0,
        kind: "bagua_plaza".into(),
        radius: 2.5,
        yaw_deg: 0.0,
        color: "#E8BC58".into(),
        alpha: 0.8,
    });

    // Path from west (2, 7) to east (12, 5) must cross bridge (8,7) and climb ramp (11,5)!
    let path = find_walkable_path(&m, (2, 7), (12, 5)).expect("bridge + ramp path");
    assert!(path.contains(&(8, 7)), "path must cross wooden bridge");
    assert!(path.contains(&(11, 5)), "path must climb stepped ramp");
    for w in path.windows(2) {
        assert!(m.can_step_between(w[0].0, w[0].1, w[1].0, w[1].1));
    }

    // Clicking blocked river cell snaps to nearest walkable shore
    let nearest_path = find_walkable_path_nearest(&m, (2, 7), (8, 3)).expect("nearest shore");
    assert!(m.is_walkable(nearest_path.last().unwrap().0, nearest_path.last().unwrap().1));

    // Round-trip v2 JSON serialization
    let serialized = m.to_pretty_compact_json();
    let rt_val = parse_json(&serialized).expect("parse v2 json");
    let rt = xianforge_core::MapData::from_value(&rt_val).expect("decode v2 json");
    assert_eq!(rt.schema_version, 2);
    assert_eq!(rt.elevation[5][12], 3);
    assert_eq!(rt.props[0].footprint, [3, 3]);
    assert_eq!(rt.decals.len(), 1);
    assert!(rt.sample_surface_height(12.0, 5.0) > rt.sample_surface_height(2.0, 7.0));

    // Bidirectional portal graph validation
    let mut m_a = scaffold_map("map_a", "甲", 12, 12, "safe", 1, "bgm_changan_city");
    m_a.markers = vec![
        MapMarker::simple(3, 6, "spawn", "出生", ""),
        MapMarker::simple(9, 6, "portal", "去乙", "map_b"),
    ];
    let mut m_b = scaffold_map("map_b", "乙", 12, 12, "pvp", 5, "bgm_jianzhong_leize");
    m_b.markers = vec![
        MapMarker::simple(3, 6, "spawn", "出生", ""),
        MapMarker::simple(9, 6, "portal", "回甲", "map_a"),
    ];
    let g_errs = validate_world_portal_graph(&[&m_a, &m_b], "map_a");
    assert!(g_errs.is_empty(), "portal graph errors: {g_errs:?}");
}

#[test]
fn humanoid_articulated_weapon_stances_actions_and_grounded_dead_hold_pose() {
    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
    ];

    let mut attack_weapon_sigs = Vec::new();

    for (id, yaml) in heroes {
        let bp = parse_yaml(yaml).expect("parse hero yaml");
        let model = compile_procedural_blueprint(&bp).expect("compile hero");

        // 1. Articulated 18-bone body skeleton + 5 facial expression bones = 23 bones (<= 32 GPU limit)
        assert_eq!(model.bones.len(), 32, "{id} should have 32 bones (26 body + 6 face expr <= MAX_GPU_BONES)");
        assert_eq!(
            model.bones.get("weapon_r").and_then(|b| b.parent.as_deref()),
            Some("forearm_r"),
            "{id} weapon_r must attach to forearm_r"
        );
        for req_bone in ["forearm_l", "forearm_r", "shin_l", "shin_r"] {
            assert!(model.bones.contains_key(req_bone), "{id} missing bone {req_bone}");
        }
        let fore_r = model.bones.get("forearm_r").expect("forearm_r");
        assert!(fore_r.rest_rot[0] < -35.0, "{id} forearm_r should bend naturally forward, got {:?}", fore_r.rest_rot);

        // 2. Weapon-distinct attack choreography
        let atk = model.animations.get("attack").expect("attack clip");
        assert!(!atk.loop_anim);
        assert!(atk.frames >= 8);
        let peak_wpn = atk.frame_poses[3].get("weapon_r").map(|p| p.rot).unwrap_or([0.0; 3]);
        attack_weapon_sigs.push((id, peak_wpn));

        // 3. Grounded, centered knocked-down held pose (`dead` final frame)
        let dead = model.animations.get("dead").expect("dead clip");
        assert!(!dead.loop_anim, "{id} dead animation must NOT loop");
        assert!(dead.frames >= 6, "{id} dead animation should have >= 6 frames");

        let final_parts = model.posed_parts(Some("dead"), dead.frames - 1);
        let mut min_y = f32::INFINITY;
        let mut min_y_part = String::new();
        let mut max_y = f32::NEG_INFINITY;
        let mut max_y_part = String::new();
        let mut min_z = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;
        let mut wpn_max_y = f32::NEG_INFINITY;
        let mut wpn_min_y = f32::INFINITY;

        for p in &final_parts {
            let is_wpn = p.bone == "weapon_r";
            let is_vfx = p.bone.starts_with("vfx_");
            if is_vfx {
                continue;
            }
            for v in &p.vertices {
                if v.y < min_y {
                    min_y = v.y;
                    min_y_part = format!("{}:{}", p.bone, p.name);
                }
                if v.y > max_y {
                    max_y = v.y;
                    max_y_part = format!("{}:{}", p.bone, p.name);
                }
                min_z = min_z.min(v.z);
                max_z = max_z.max(v.z);
                if is_wpn {
                    wpn_min_y = wpn_min_y.min(v.y);
                    wpn_max_y = wpn_max_y.max(v.y);
                }
            }
        }

        let z_center = (min_z + max_z) * 0.5;
        assert!(
            min_y >= -0.05,
            "{id} fallen pose sinks underground: min_y={min_y:.3} ({min_y_part}), max_y={max_y:.3} ({max_y_part}), z=[{min_z:.3},{max_z:.3}], wpn_y=[{wpn_min_y:.3},{wpn_max_y:.3}]"
        );
        assert!(
            max_y <= 0.72,
            "{id} fallen pose should rest low on ground: max_y={max_y:.3} ({max_y_part}), min_y={min_y:.3} ({min_y_part}), z=[{min_z:.3},{max_z:.3}], wpn_y=[{wpn_min_y:.3},{wpn_max_y:.3}]"
        );
        assert!(
            z_center.abs() <= 0.25,
            "{id} fallen pose drifted off origin shadow: z_range=[{min_z:.3}, {max_z:.3}]"
        );
        if wpn_max_y.is_finite() {
            assert!(
                wpn_max_y <= 0.45 && wpn_min_y >= -0.05,
                "{id} fallen weapon should rest flat on ground, got y=[{wpn_min_y:.3}, {wpn_max_y:.3}]"
            );
        }
    }

    // Sword attack vs Spear thrust vs Fan sweep must produce distinct weapon trajectories
    assert!(
        (attack_weapon_sigs[0].1[0] - attack_weapon_sigs[1].1[0]).abs() > 25.0,
        "sword and spear attacks should have distinct weapon trajectories: {attack_weapon_sigs:?}"
    );
}

#[test]
fn humanoid_modern_turn_based_combat_state_clips_and_revive_continuity() {
    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
    ];
    let required = [
        ("guard", true),
        ("revive", false),
        ("dodge", false),
        ("sealed", true),
        ("weak_idle", true),
        ("use_item", false),
        ("dash", true),
        ("victory", false),
    ];

    for (id, yaml) in heroes {
        let bp = parse_yaml(yaml).expect("parse hero yaml");
        let model = compile_procedural_blueprint(&bp).expect("compile hero");
        assert!(
            model.animations.len() >= 14,
            "{id} expected >= 14 modern combat clips, got {}",
            model.animations.len()
        );
        for (name, expected_loop) in required {
            let clip = model
                .animations
                .get(name)
                .unwrap_or_else(|| panic!("{id} missing modern combat clip '{name}'"));
            assert_eq!(clip.loop_anim, expected_loop, "{id} clip '{name}' loop mismatch");
            assert!(clip.frames >= 6, "{id} clip '{name}' needs >= 6 frames");
        }

        // Verify seamless continuity: `revive` frame 0 must match `dead` final frame root pose!
        let dead = model.animations.get("dead").unwrap();
        let revive = model.animations.get("revive").unwrap();
        let dead_root = dead.frame_poses.last().unwrap().get("root").unwrap();
        let rev_start = revive.frame_poses.first().unwrap().get("root").unwrap();
        let rev_end = revive.frame_poses.last().unwrap().get("root").unwrap();
        for axis in 0..3 {
            assert!(
                (dead_root.pos[axis] - rev_start.pos[axis]).abs() < 1e-4
                    && (dead_root.rot[axis] - rev_start.rot[axis]).abs() < 1e-3,
                "{id} revive frame 0 must start seamlessly from dead final pose"
            );
            assert!(
                rev_end.pos[axis].abs() < 1e-4 && rev_end.rot[axis].abs() < 1e-3,
                "{id} revive final frame must return cleanly to upright root"
            );
        }
    }
}

#[test]
fn humanoid_procedural_facial_expressions_switch_cleanly_by_combat_state() {
    use xianforge_core::builders::face::{is_face_expression_bone, FACE_EXPR_BONES};

    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
    ];

    let checks: &[(Option<&str>, usize, &str)] = &[
        (None, 0, "face_normal"),
        (Some("idle"), 0, "face_normal"),
        (Some("cast"), 3, "face_chant"),
        (Some("attack"), 3, "face_fierce"),
        (Some("dash"), 2, "face_fierce"),
        (Some("hit"), 1, "face_wince"),
        (Some("sealed"), 2, "face_wince"),
        (Some("weak_idle"), 2, "face_wince"),
        (Some("dead"), 5, "face_ko"),
        (Some("victory"), 5, "face_happy"),
    ];

    for (id, yaml) in heroes {
        let bp = parse_yaml(yaml).expect("parse hero yaml");
        let model = compile_procedural_blueprint(&bp).expect("compile hero");
        for b in FACE_EXPR_BONES {
            assert_eq!(
                model.bones.get(b).and_then(|x| x.parent.as_deref()),
                Some("head"),
                "{id} expression bone '{b}' must be parented to head"
            );
        }

        for &(anim, frame, expected_bone) in checks {
            let parts = model.posed_parts(anim, frame);
            let expr_bones: Vec<&str> = parts
                .iter()
                .filter(|p| is_face_expression_bone(&p.bone))
                .map(|p| p.bone.as_str())
                .collect();
            assert!(
                !expr_bones.is_empty(),
                "{id} anim {anim:?} frame {frame} missing facial expression geometry"
            );
            assert!(
                expr_bones.iter().all(|&b| b == expected_bone),
                "{id} anim {anim:?} expected exclusive '{expected_bone}', got {expr_bones:?}"
            );
        }
    }

    // NPC keeps lightweight 27-bone stratified rig with face_normal visible across rest/idle/talk
    let npc_bp = parse_yaml(include_str!("../../../assets/npcs/npc_merchant.yaml")).expect("parse npc");
    let npc = compile_procedural_blueprint(&npc_bp).expect("compile npc");
    assert_eq!(npc.bones.len(), 27);
    let talk_parts = npc.posed_parts(Some("talk"), 2);
    assert!(talk_parts.iter().any(|p| p.bone == "face_normal"));
}

#[test]
fn creatures_have_10_modern_combat_clips_grounded_dead_and_revive_continuity() {
    use xianforge_core::builders::creature_anims::STANDARD_CREATURE_ANIMS;

    let creatures = [
        ("pet_paopao", include_str!("../../../assets/creatures/pet_paopao.yaml")),
        ("pet_dahaigui", include_str!("../../../assets/creatures/pet_dahaigui.yaml")),
        ("pet_linghu", include_str!("../../../assets/creatures/pet_linghu.yaml")),
        ("pet_xiaoshenlong", include_str!("../../../assets/creatures/pet_xiaoshenlong.yaml")),
        ("mob_rune_golem", include_str!("../../../assets/creatures/mob_rune_golem.yaml")),
    ];

    let mut models = Vec::new();
    for (id, yaml) in creatures {
        let bp = parse_yaml(yaml).expect("parse creature yaml");
        models.push((id, compile_procedural_blueprint(&bp).expect("compile creature")));
    }
    // Also test boss_five_peaks_demon (extends mob_rune_golem with 1.26x root scale!)
    let base_bp = parse_yaml(include_str!("../../../assets/creatures/mob_rune_golem.yaml")).unwrap();
    let boss_override = parse_yaml(include_str!("../../../assets/creatures/boss_five_peaks_demon.yaml")).unwrap();
    let boss_bp = base_bp.deep_merge(&boss_override);
    models.push(("boss_five_peaks_demon", compile_procedural_blueprint(&boss_bp).expect("compile demon boss")));

    for (id, model) in models {
        assert_eq!(
            model.animations.len(),
            STANDARD_CREATURE_ANIMS.len(),
            "{id} should expose all 10 modern combat clips"
        );
        for anim in STANDARD_CREATURE_ANIMS {
            assert!(model.animations.contains_key(anim), "{id} missing clip '{anim}'");
        }

        let dead = model.animations.get("dead").unwrap();
        let revive = model.animations.get("revive").unwrap();
        assert!(!dead.loop_anim && !revive.loop_anim);

        // Revive frame 0 must seamlessly match dead final frame root pose!
        let d_root = dead.frame_poses.last().unwrap().get("root").unwrap();
        let r_start = revive.frame_poses.first().unwrap().get("root").unwrap();
        let r_end = revive.frame_poses.last().unwrap().get("root").unwrap();
        for axis in 0..3 {
            assert!(
                (d_root.pos[axis] - r_start.pos[axis]).abs() < 1e-4
                    && (d_root.rot[axis] - r_start.rot[axis]).abs() < 1e-3,
                "{id} revive frame 0 must match dead final pose"
            );
            assert!(
                r_end.pos[axis].abs() < 1e-4 && r_end.rot[axis].abs() < 1e-3,
                "{id} revive final frame must return upright"
            );
        }

        // Grounded & origin-centered knocked-down resting pose
        let parts = model.posed_parts(Some("dead"), dead.frames - 1);
        let mut min_y = f32::INFINITY;
        let mut min_part = String::new();
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_z = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;
        for p in &parts {
            for v in &p.vertices {
                if v.y < min_y {
                    min_y = v.y;
                    min_part = format!("{}:{}", p.bone, p.name);
                }
                min_x = min_x.min(v.x);
                max_x = max_x.max(v.x);
                min_z = min_z.min(v.z);
                max_z = max_z.max(v.z);
            }
        }
        let x_center = 0.5 * (min_x + max_x);
        let z_center = 0.5 * (min_z + max_z);
        assert!(
            min_y >= -0.06,
            "{id} dead pose sinks underground: min_y={min_y:.3} ({min_part}), x=[{min_x:.3},{max_x:.3}], z=[{min_z:.3},{max_z:.3}]"
        );
        assert!(
            x_center.abs() <= 0.25 && z_center.abs() <= 0.35,
            "{id} dead pose drifted off center: x=[{min_x:.3},{max_x:.3}], z=[{min_z:.3},{max_z:.3}]"
        );
    }
}

#[test]
fn weapon_tiers_c_b_a_s_and_ignited_progressively_evolve_3d_geometry_across_all_weapon_types() {
    use xianforge_core::builders::weapon_tiers::{parse_weapon_tier, tier_grade_label};
    use xianforge_core::core::data::Value;

    let weapon_types = ["sword", "saber", "spear", "staff", "fan", "whisk", "hammer", "bow", "chakram"];
    let base_hero = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();

    for wtype in weapon_types {
        let mut prev_parts = 0usize;
        let mut prev_tris = 0usize;
        for (tier_val, expected_tier, expected_lbl) in [
            (Value::Str("C".into()), 1u8, "C"),
            (Value::Str("B".into()), 2u8, "B"),
            (Value::Str("A".into()), 3u8, "A"),
            (Value::Str("S".into()), 4u8, "S"),
        ] {
            let mut bp = base_hero.clone();
            bp.set_path("weapon.type", Value::Str(wtype.into())).unwrap();
            bp.set_path("weapon.tier", tier_val).unwrap();
            bp.set_path("weapon.ignited", Value::Bool(false)).unwrap();
            assert_eq!(parse_weapon_tier(bp.get("weapon").unwrap()), expected_tier);
            assert_eq!(tier_grade_label(expected_tier), expected_lbl);

            let model = compile_procedural_blueprint(&bp).expect("compile tiered weapon");
            let wpn_parts: Vec<_> = model.parts.iter().filter(|p| p.bone == "weapon_r").collect();
            let wpn_tris: usize = wpn_parts.iter().map(|p| p.faces.len()).sum();
            assert!(
                wpn_parts.len() > prev_parts && wpn_tris > prev_tris,
                "{wtype} tier {expected_lbl} must strictly enrich weapon parts/tris: parts {} vs {prev_parts}, tris {} vs {prev_tris}",
                wpn_parts.len(),
                wpn_tris
            );
            prev_parts = wpn_parts.len();
            prev_tris = wpn_tris;
        }

        // Lv7+ Potential Ignited adds crimson-gold flame ribbons, corona & ember crystals on top of S tier!
        let mut ignited_bp = base_hero.clone();
        ignited_bp.set_path("weapon.type", Value::Str(wtype.into())).unwrap();
        ignited_bp.set_path("weapon.tier", Value::Int(4)).unwrap();
        ignited_bp.set_path("weapon.ignited", Value::Bool(true)).unwrap();
        let ignited = compile_procedural_blueprint(&ignited_bp).expect("compile ignited weapon");
        let ig_parts: Vec<_> = ignited.parts.iter().filter(|p| p.bone == "weapon_r").collect();
        let ig_tris: usize = ig_parts.iter().map(|p| p.faces.len()).sum();
        assert!(ig_parts.len() >= prev_parts + 6, "{wtype} ignited must add flame ribbons, corona & embers");
        assert!(ig_tris > prev_tris, "{wtype} ignited tris must exceed base S tier");
        assert!(
            ig_parts.iter().any(|p| p.name.contains("ignited_flame") && p.material.emissive >= 0.95),
            "{wtype} missing emissive ignited flame ribbon"
        );
    }
}

#[test]
fn xianxia_mounts_compile_with_saddle_bone_3_clips_and_hero_riding_poses() {
    let mounts = [
        ("mount_flying_sword", include_str!("../../../assets/mounts/mount_flying_sword.yaml")),
        ("mount_spirit_gourd", include_str!("../../../assets/mounts/mount_spirit_gourd.yaml")),
        ("mount_cloud_crane", include_str!("../../../assets/mounts/mount_cloud_crane.yaml")),
        ("mount_jade_qilin", include_str!("../../../assets/mounts/mount_jade_qilin.yaml")),
    ];

    for (id, yaml) in mounts {
        let bp = parse_yaml(yaml).expect("parse mount yaml");
        let model = compile_procedural_blueprint(&bp).expect("compile mount");
        assert_eq!(model.category, "mount");
        assert!(model.triangle_count() > 200, "{id} too few triangles: {}", model.triangle_count());
        assert!(model.bones.contains_key("saddle"), "{id} must expose saddle attachment bone");
        assert!(model.bones.contains_key("mount_body"), "{id} must expose mount_body bone");
        for clip_name in ["idle", "walk", "sprint"] {
            let clip = model.animations.get(clip_name).unwrap_or_else(|| panic!("{id} missing '{clip_name}'"));
            assert!(clip.loop_anim && clip.frames >= 6);
        }
        // Saddle world height must sit cleanly above ground for rider attachment
        let mats = model.evaluate_bone_matrices(None);
        let saddle_y = mats.get("saddle").unwrap().m[1][3];
        assert!(saddle_y > 0.25 && saddle_y < 1.0, "{id} unexpected saddle height y={saddle_y:.3}");
    }

    // All playable heroes expose `ride_idle` & `ride_walk` clips (16 total!)
    let hero_bp = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();
    let hero = compile_procedural_blueprint(&hero_bp).expect("compile hero");
    assert!(hero.animations.len() >= 16);
    for ride_anim in ["ride_idle", "ride_walk"] {
        let clip = hero.animations.get(ride_anim).expect("missing ride clip");
        assert!(clip.loop_anim && clip.frames >= 6);
    }
}

#[test]
fn four_default_heroes_compile_as_clean_plain_underrobe_base_bodies() {
    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
    ];
    let forbidden_outer = [
        "torso_outer_robe",
        "pauldron_l",
        "pauldron_r",
        "waist_belt",
        "belt_buckle",
        "robe_skirt",
        "hero_cape",
        "immortal_halo",
        "hair_crown",
        "dragon_crown",
        "taoist_crown",
    ];
    for (id, yaml) in heroes {
        let bp = parse_yaml(yaml).expect("parse hero yaml");
        let model = compile_procedural_blueprint(&bp).expect("compile plain hero");
        assert_eq!(model.bones.len(), 32, "{id} must preserve all 32 articulated bones");
        assert!(
            model.triangle_count() > 5000,
            "{id} plain-robe body must retain high-detail sculpted geometry (> 5000 tris), got {}",
            model.triangle_count()
        );
        assert!(model.parts.iter().any(|p| p.name == "plain_underrobe_torso"), "{id} missing plain_underrobe_torso");
        assert!(model.parts.iter().any(|p| p.name == "plain_under_hem"), "{id} missing plain_under_hem");
        assert!(model.parts.iter().any(|p| p.name == "head_base"), "{id} missing sculpted head_base");
        assert_eq!(
            model.parts.iter().filter(|p| p.bone == "weapon_r").count(),
            0,
            "{id} default plain-robe hero must start bare-handed (0 weapon_r parts)"
        );
        for bad in forbidden_outer {
            assert!(
                !model.parts.iter().any(|p| p.name == bad),
                "{id} default plain-robe hero must not include outer piece '{bad}'"
            );
        }
    }
}
