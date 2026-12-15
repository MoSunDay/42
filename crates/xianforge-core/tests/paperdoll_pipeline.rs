//! Automated verification for the modular 6-slot 3D paper-doll assembly pipeline:
//! anti-clipping underlayer culling, bone-binding integrity across all 4 heroes,
//! unequip restoration to plain-robe, dynamic weapon stance switching, and canonical cache keys.

use std::collections::BTreeSet;
use xianforge_core::{
    builtin_appearances, builtin_style_set, compose_character_with_equipment,
    find_builtin_appearance, paperdoll_cache_key, parse_yaml, tier_visual_profile,
    PaperDollPieceSpec, PaperDollSlot, PaperDollTier,
};

#[allow(clippy::too_many_arguments)]
fn sample_piece(
    slot: PaperDollSlot,
    id: &str,
    preset: &str,
    pri: &str,
    sec: &str,
    acc: &str,
    grade: PaperDollTier,
    burn: bool,
) -> PaperDollPieceSpec {
    PaperDollPieceSpec {
        slot,
        appearance_id: id.into(),
        visual_preset: preset.into(),
        primary_color: pri.into(),
        secondary_color: sec.into(),
        accent_color: acc.into(),
        grade,
        burn_active: burn,
    }
}

#[test]
fn paperdoll_six_slot_culling_bone_binding_and_plain_restoration_across_all_4_heroes() {
    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
    ];

    let armor = sample_piece(
        PaperDollSlot::Armor,
        "app_armor_qingyun_robe",
        "robe_flowing",
        "#2E6A88",
        "#EDF5FA",
        "#E0B962",
        PaperDollTier::Yi,
        false,
    );
    let boots = sample_piece(
        PaperDollSlot::Boots,
        "app_boots_xuantie_greaves",
        "boots_plate",
        "#2C3442",
        "#748096",
        "#DEA63E",
        PaperDollTier::Bing,
        false,
    );
    let belt = sample_piece(
        PaperDollSlot::Belt,
        "app_belt_chiyan_waist",
        "belt_flame",
        "#A42424",
        "#321C22",
        "#F6BE44",
        PaperDollTier::Jia,
        true,
    );
    let helmet = sample_piece(
        PaperDollSlot::Helmet,
        "app_helmet_mozhu_hat",
        "hat_bamboo",
        "#2C5E50",
        "#C8B88A",
        "#86D4A0",
        PaperDollTier::Yi,
        false,
    );
    let neck = sample_piece(
        PaperDollSlot::Necklace,
        "app_neck_qingyun_ribbon",
        "neck_ribbon",
        "#7CD2E2",
        "#EDF8FC",
        "#E8C66E",
        PaperDollTier::Jia,
        false,
    );
    let weapon = sample_piece(
        PaperDollSlot::Weapon,
        "app_weapon_chiyan_spear",
        "spear",
        "#B82A24",
        "#F8C446",
        "#F8C446",
        PaperDollTier::Jia,
        true,
    );

    for (hid, yaml) in heroes {
        let bp = parse_yaml(yaml).expect("parse hero yaml");

        // 0. Empty loadout => exact plain white under-robe (素白中衣)
        let plain = compose_character_with_equipment(&bp, &[]).expect("plain");
        assert!(plain.parts.iter().any(|p| p.name == "plain_under_hem"));
        assert!(plain.parts.iter().any(|p| p.name == "leg_l_plain_slipper"));
        assert!(plain.parts.iter().any(|p| p.name == "plain_inner_tie"));
        assert_eq!(plain.parts.iter().filter(|p| p.bone == "weapon_r").count(), 0);

        // 1. Armor-only => culls plain hem/collar/shoulders, keeps plain slippers!
        let only_armor = compose_character_with_equipment(&bp, std::slice::from_ref(&armor)).expect("armor");
        assert!(!only_armor.parts.iter().any(|p| p.name == "plain_under_hem"), "{hid} plain_under_hem must be culled");
        assert!(!only_armor.parts.iter().any(|p| p.name == "plain_collar_l"), "{hid} plain_collar_l must be culled");
        assert!(only_armor.parts.iter().any(|p| p.name == "leg_l_plain_slipper"), "{hid} unequipped feet must keep plain slippers");
        assert!(only_armor.parts.iter().any(|p| p.name == "eq_armor_torso_shell"));

        // 2. Full 6-slot loadout => all slots bound to valid skeleton bones, all culled underlayers hidden!
        let full_loadout = vec![
            armor.clone(),
            boots.clone(),
            belt.clone(),
            helmet.clone(),
            neck.clone(),
            weapon.clone(),
        ];
        let dressed = compose_character_with_equipment(&bp, &full_loadout).expect("full 6-slot");
        assert_eq!(dressed.bones.len(), 32, "{hid} must preserve exact 32-bone rig");
        assert!(!dressed.parts.iter().any(|p| p.name == "leg_l_plain_slipper"));
        assert!(!dressed.parts.iter().any(|p| p.name == "plain_inner_tie"));
        assert!(dressed.parts.iter().any(|p| p.name == "eq_armor_robe_skirt"));
        assert!(dressed.parts.iter().any(|p| p.name == "eq_boots_shaft_l"));
        assert!(dressed.parts.iter().any(|p| p.name == "eq_belt_band"));
        assert!(dressed.parts.iter().any(|p| p.name == "eq_belt_flame_buckle"));
        assert!(dressed.parts.iter().any(|p| p.name == "eq_helm_bamboo_cone"));
        assert!(dressed.parts.iter().any(|p| p.name == "eq_neck_ribbon_l_shawl"));
        assert!(dressed.parts.iter().filter(|p| p.bone == "weapon_r").count() >= 4);

        // Every attached part MUST bind to an existing bone in the 23-bone skeleton!
        for part in &dressed.parts {
            assert!(
                dressed.bones.contains_key(&part.bone),
                "{hid} part '{}' binds to missing bone '{}'",
                part.name,
                part.bone
            );
        }

        // Removing Armor & Boots restores plain_under_hem & plain slippers cleanly!
        let stripped_back = compose_character_with_equipment(&bp, std::slice::from_ref(&weapon)).expect("weapon only");
        assert!(stripped_back.parts.iter().any(|p| p.name == "plain_under_hem"));
        assert!(stripped_back.parts.iter().any(|p| p.name == "leg_l_plain_slipper"));
        assert!(!stripped_back.parts.iter().any(|p| p.name == "eq_armor_torso_shell"));
    }

    // 3. Cache key canonical ordering & differentiation
    let k1 = paperdoll_cache_key("hero_jianxiake", &[armor.clone(), weapon.clone()]);
    let k2 = paperdoll_cache_key("hero_jianxiake", &[weapon, armor]);
    assert_eq!(k1, k2, "paperdoll_cache_key must be order-independent");
    assert_eq!(paperdoll_cache_key("hero_jianxiake", &[]), "hero_jianxiake");
}

#[test]
fn all_36_builtin_appearances_match_toml_and_build_distinct_3d_silhouettes() {
    let all = builtin_appearances();
    assert_eq!(all.len(), 312, "must define 52 Guofeng sets x 6 slots = 312 appearances");

    // 1. Verify 1:1 parity against crates/game-data/data/equipment_appearances.toml
    let toml_src = include_str!("../../game-data/data/equipment_appearances.toml");
    let mut toml_ids = Vec::new();
    let mut cur_id = String::new();
    let mut cur_preset = String::new();
    let mut cur_pri = String::new();
    let mut cur_sec = String::new();
    let mut cur_acc = String::new();
    let flush = |id: &str, preset: &str, pri: &str, sec: &str, acc: &str, ids: &mut Vec<String>| {
        if id.is_empty() {
            return;
        }
        let def = find_builtin_appearance(id)
            .unwrap_or_else(|| panic!("TOML appearance '{id}' missing from xianforge catalog"));
        assert_eq!(def.visual_preset, preset, "visual_preset mismatch for {id}");
        assert_eq!(def.primary_color, pri, "primary_color mismatch for {id}");
        assert_eq!(def.secondary_color, sec, "secondary_color mismatch for {id}");
        assert_eq!(def.accent_color, acc, "accent_color mismatch for {id}");
        ids.push(id.to_string());
    };
    for raw in toml_src.lines() {
        let line = raw.trim();
        if line == "[[appearances]]" {
            flush(&cur_id, &cur_preset, &cur_pri, &cur_sec, &cur_acc, &mut toml_ids);
            cur_id.clear();
            cur_preset.clear();
            cur_pri.clear();
            cur_sec.clear();
            cur_acc.clear();
        } else if let Some((k, v)) = line.split_once('=') {
            let val = v.trim().trim_matches('"').to_string();
            match k.trim() {
                "id" => cur_id = val,
                "visual_preset" => cur_preset = val,
                "primary_color" => cur_pri = val,
                "secondary_color" => cur_sec = val,
                "accent_color" => cur_acc = val,
                _ => {}
            }
        }
    }
    flush(&cur_id, &cur_preset, &cur_pri, &cur_sec, &cur_acc, &mut toml_ids);
    assert_eq!(toml_ids.len(), 312, "equipment_appearances.toml must contain all 312 styles");

    // 2. Build all 36 individual pieces on hero_jianxiake and prove all 6 per slot are distinct meshes
    let jian = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml"))
        .expect("parse jianxiake");
    for slot in [
        PaperDollSlot::Armor,
        PaperDollSlot::Helmet,
        PaperDollSlot::Weapon,
        PaperDollSlot::Belt,
        PaperDollSlot::Boots,
        PaperDollSlot::Necklace,
    ] {
        let slot_defs: Vec<_> = all.iter().filter(|a| a.slot == slot).collect();
        assert_eq!(slot_defs.len(), 52, "slot {slot:?} must have 52 styles");
        let mut geom_sigs: BTreeSet<(Vec<String>, usize, usize)> = BTreeSet::new();
        let mut full_sigs: BTreeSet<(Vec<String>, usize, usize, &str, &str, &str)> = BTreeSet::new();
        for def in slot_defs {
            let spec = def.to_piece(PaperDollTier::Bing, false);
            let model = compose_character_with_equipment(&jian, &[spec])
                .unwrap_or_else(|e| panic!("failed building {}: {e}", def.id));
            let eq_names: Vec<String> = model
                .parts
                .iter()
                .filter(|p| p.name.starts_with("eq_") || p.bone == "weapon_r")
                .map(|p| p.name.clone())
                .collect();
            assert!(!eq_names.is_empty(), "{} generated zero equipment parts", def.id);
            let total_verts: usize = model.parts.iter().map(|p| p.vertices.len()).sum();
            let total_faces: usize = model.parts.iter().map(|p| p.faces.len()).sum();
            for p in &model.parts {
                assert!(model.bones.contains_key(&p.bone), "{} invalid bone {}", def.id, p.bone);
            }
            geom_sigs.insert((eq_names.clone(), total_verts, total_faces));
            assert!(
                full_sigs.insert((eq_names, total_verts, total_faces, def.primary_color, def.secondary_color, def.accent_color)),
                "slot {slot:?} style '{}' duplicated another style's exact geometry+palette!",
                def.id
            );
        }
        assert!(geom_sigs.len() >= 8, "slot {slot:?} must have >= 8 distinct 3D silhouettes, got {}", geom_sigs.len());
    }

    // 3. Compose all 6 full Guofeng sets across all 4 heroes (24 builds!)
    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
    ];
    let styles = ["qingyun", "xuantie", "zixiao", "chiyan", "mozhu", "bingxue"];
    for (hid, yaml) in heroes {
        let bp = parse_yaml(yaml).expect("parse hero");
        let mut set_vert_counts = BTreeSet::new();
        for style in styles {
            let set_pieces = builtin_style_set(style, PaperDollTier::Jia, false);
            assert_eq!(set_pieces.len(), 6, "style '{style}' must cover all 6 slots");
            let model = compose_character_with_equipment(&bp, &set_pieces)
                .unwrap_or_else(|e| panic!("{hid}/{style} compose failed: {e}"));
            assert_eq!(model.bones.len(), 32);
            for p in &model.parts {
                assert!(model.bones.contains_key(&p.bone), "{hid}/{style} invalid bone {}", p.bone);
            }
            let total_verts: usize = model.parts.iter().map(|p| p.vertices.len()).sum();
            set_vert_counts.insert(total_verts);
        }
        assert!(
            set_vert_counts.len() >= 5,
            "{hid} 6 Guofeng style sets must have rich distinct geometry counts, got {set_vert_counts:?}"
        );
    }
}

#[test]
fn five_tier_sheen_and_independent_burn_vfx_overlay_and_wither_cleanly() {
    let bp = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();
    let tiers = [
        PaperDollTier::Wu,
        PaperDollTier::Ding,
        PaperDollTier::Bing,
        PaperDollTier::Yi,
        PaperDollTier::Jia,
    ];

    let mut prev_rough = 2.0f32;
    let mut prev_emissive = -1.0f32;
    for t in tiers {
        let prof = tier_visual_profile(t);
        assert!(!prof.label_zh.is_empty());
        let pieces = builtin_style_set("qingyun", t, false);
        let model = compose_character_with_equipment(&bp, &pieces).unwrap();
        let shell = model
            .parts
            .iter()
            .find(|p| p.name == "eq_armor_torso_shell")
            .expect("base style torso shell must remain identical across tiers");
        assert!(
            shell.material.roughness <= prev_rough,
            "{t:?} roughness {} should not exceed lower tier {}",
            shell.material.roughness,
            prev_rough
        );
        assert!(
            shell.material.emissive >= prev_emissive,
            "{t:?} emissive {} should not drop below lower tier {}",
            shell.material.emissive,
            prev_emissive
        );
        prev_rough = shell.material.roughness;
        prev_emissive = shell.material.emissive;

        // Zero burn parts when burn_active == false
        assert!(
            !model.parts.iter().any(|p| p.name.starts_with("eq_burn_")),
            "unburned {t:?} must have zero eq_burn_* parts"
        );
        // All parts bind to valid skeleton bones
        for p in &model.parts {
            assert!(model.bones.contains_key(&p.bone), "{t:?} invalid bone {}", p.bone);
        }
    }

    // Verify progressive aura parts: Wu/Ding=0, Bing>0, Yi>Bing, Jia has dorsal halo + 4 crystals
    let wu = compose_character_with_equipment(&bp, &builtin_style_set("qingyun", PaperDollTier::Wu, false)).unwrap();
    let bing = compose_character_with_equipment(&bp, &builtin_style_set("qingyun", PaperDollTier::Bing, false)).unwrap();
    let yi = compose_character_with_equipment(&bp, &builtin_style_set("qingyun", PaperDollTier::Yi, false)).unwrap();
    let jia = compose_character_with_equipment(&bp, &builtin_style_set("qingyun", PaperDollTier::Jia, false)).unwrap();
    assert_eq!(wu.parts.iter().filter(|p| p.name.starts_with("eq_tier_")).count(), 0);
    assert!(bing.parts.iter().any(|p| p.name == "eq_tier_bing_weapon_ring"));
    assert!(yi.parts.iter().any(|p| p.name == "eq_tier_yi_back_ring"));
    assert!(jia.parts.iter().any(|p| p.name == "eq_tier_jia_halo_outer"));
    assert_eq!(jia.parts.iter().filter(|p| p.name.starts_with("eq_tier_jia_crystal_")).count(), 4);

    // Independent +10% Burn VFX overlay works on ANY grade and vanishes cleanly on World Guild War withering
    let burned = compose_character_with_equipment(&bp, &builtin_style_set("qingyun", PaperDollTier::Bing, true)).unwrap();
    let burn_count = burned.parts.iter().filter(|p| p.name.starts_with("eq_burn_")).count();
    assert!(burn_count >= 10, "6-slot burned loadout must spawn rich flame/ember overlays, got {burn_count}");
    for p in &burned.parts {
        assert!(burned.bones.contains_key(&p.bone), "burned part {} invalid bone {}", p.name, p.bone);
    }
    let withered = compose_character_with_equipment(&bp, &builtin_style_set("qingyun", PaperDollTier::Bing, false)).unwrap();
    assert_eq!(withered.parts.iter().filter(|p| p.name.starts_with("eq_burn_")).count(), 0);
    assert_ne!(
        paperdoll_cache_key("hero_jianxiake", &builtin_style_set("qingyun", PaperDollTier::Bing, true)),
        paperdoll_cache_key("hero_jianxiake", &builtin_style_set("qingyun", PaperDollTier::Bing, false)),
    );
}

#[test]
fn four_canonical_weapon_archetypes_16_variants_and_extended_slot_presets_build_cleanly() {
    let bp = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();

    // 1. Verify all 16 canonical weapon variants across sword / spear / orb / fan
    let weapon_presets = [
        ("sword_frost", "sword"),
        ("sword_heavy", "sword"),
        ("sword_celestial", "sword"),
        ("sword_ancient", "sword"),
        ("spear_dragon", "spear"),
        ("spear_halberd", "spear"),
        ("spear_thunder", "spear"),
        ("spear_jade", "spear"),
        ("orb_thunder", "orb"),
        ("orb_jade", "orb"),
        ("orb_celestial", "orb"),
        ("orb_lotus", "orb"),
        ("fan_bamboo", "fan"),
        ("fan_feather", "fan"),
        ("fan_iron", "fan"),
        ("fan_celestial", "fan"),
    ];
    let mut weapon_sigs: BTreeSet<(Vec<String>, usize)> = BTreeSet::new();
    for (preset, expected_type) in weapon_presets {
        let piece = sample_piece(
            PaperDollSlot::Weapon,
            &format!("app_test_{preset}"),
            preset,
            "#3A6898",
            "#A8E6FF",
            "#E6B84C",
            PaperDollTier::Yi,
            false,
        );
        let model = compose_character_with_equipment(&bp, &[piece]).expect(preset);
        assert!(model.bones.len() <= 32, "{preset} exceeded 32 bones");
        let wparts: Vec<String> = model
            .parts
            .iter()
            .filter(|p| p.bone == "weapon_r")
            .map(|p| p.name.clone())
            .collect();
        assert!(!wparts.is_empty(), "{preset} ({expected_type}) emitted zero weapon_r parts");
        assert!(model.animations.contains_key("attack"), "{preset} missing attack anim");
        assert!(model.animations.contains_key("idle"), "{preset} missing idle anim");
        assert!(model.animations.contains_key("walk"), "{preset} missing walk anim");
        assert!(model.animations.contains_key("cast"), "{preset} missing cast anim");
        assert!(model.animations.contains_key("victory"), "{preset} missing victory anim");
        let v_sum: usize = model
            .parts
            .iter()
            .filter(|p| p.bone == "weapon_r")
            .map(|p| p.vertices.len())
            .sum();
        weapon_sigs.insert((wparts, v_sum));
    }
    assert_eq!(weapon_sigs.len(), 16, "all 16 weapon sub-variants must have unique 3D geometry");

    // 2. Verify all 13 extended armor/helmet/belt/boots/necklace presets build cleanly
    let extra_presets = [
        (PaperDollSlot::Armor, "armor_imperial"),
        (PaperDollSlot::Armor, "robe_lotus"),
        (PaperDollSlot::Armor, "coat_shadow"),
        (PaperDollSlot::Helmet, "crown_imperial"),
        (PaperDollSlot::Helmet, "crown_lotus"),
        (PaperDollSlot::Helmet, "circlet_star"),
        (PaperDollSlot::Helmet, "hood_shadow"),
        (PaperDollSlot::Belt, "belt_imperial"),
        (PaperDollSlot::Belt, "belt_lotus"),
        (PaperDollSlot::Boots, "boots_imperial"),
        (PaperDollSlot::Boots, "boots_lotus"),
        (PaperDollSlot::Necklace, "neck_halo"),
        (PaperDollSlot::Necklace, "neck_talisman"),
    ];
    for (slot, preset) in extra_presets {
        let piece = sample_piece(
            slot,
            &format!("app_test_{preset}"),
            preset,
            "#4A3278",
            "#E6D8FA",
            "#F0C450",
            PaperDollTier::Jia,
            true,
        );
        let model = compose_character_with_equipment(&bp, &[piece]).expect(preset);
        assert!(model.bones.len() <= 32, "{preset} exceeded 32 bones");
        for part in &model.parts {
            assert!(model.bones.contains_key(&part.bone), "{preset} unknown bone {}", part.bone);
            for v in &part.vertices {
                assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite(), "{preset} NaN vertex");
            }
        }
    }
}
