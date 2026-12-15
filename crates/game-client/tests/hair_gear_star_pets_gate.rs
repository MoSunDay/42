//! Verification gate for TODO #12:
//! 1. Feathered hair ribbons, directional hair UVs & Guofeng jade/gilt hair ornaments.
//! 2. 6 Guofeng style sets × 5 tiers procedural `material_graph` binding, physical craftsmanship
//!    ladder (`玉扣银边` -> `蜀锦流苏` -> `鎏金雕龙披帛`), and refined silk-gold aura VFX.
//! 3. 10 flagship star pets & 28-Mansion Star Boss sculpted polish, Gongbi spirit eyes, and
//!    headless wgpu HDR + WebGL2/LDR visual showcase verification.

use game_client::{AssetCatalog, Camera25D, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{
    builtin_style_set, compile_procedural_blueprint, compose_character_with_equipment,
    parse_yaml, PaperDollTier,
};

#[test]
fn feathered_hair_ribbons_uvs_and_guofeng_hair_jewels_compile_cleanly() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");

    // 1. Plain hero keeps delicate jade pin + directional hair UVs on bangs/sidelocks
    let plain_xc = catalog.compile_visual("hero_xuancaie").expect("compile xuancaie");
    let bangs = plain_xc.parts.iter().find(|p| p.name == "hair_bangs").expect("hair_bangs");
    assert_eq!(bangs.uvs.len(), bangs.vertices.len(), "hair_bangs must populate directional UVs");
    assert!(
        bangs.vertices.len() > 260,
        "feathered multi-layer criss-cross bangs should have rich ribbon geometry, got {}",
        bangs.vertices.len()
    );
    assert!(
        plain_xc.parts.iter().any(|p| p.name == "hair_orn_jade_pin" && p.material.texture_slot == 7),
        "plain hero should wear sculpted jade hairpin bound to mutton_fat_jade slot 7"
    );

    // 2. Costumed celestial boss carries full gilt hair-crown + 28-Mansion astrolabe halo
    let bp_boss = catalog.resolve_visual("boss_star_mansion").expect("boss_star_mansion");
    let boss = compile_procedural_blueprint(&bp_boss).expect("compile boss_star_mansion");
    assert_eq!(boss.bones.len(), 32);
    assert!(
        boss.parts.iter().any(|p| p.name == "hair_orn_gilt_crown" && p.material.texture_slot == 5),
        "costumed star boss should wear gilt hair-crown on slot 5"
    );
    assert!(
        boss.parts.iter().any(|p| p.name == "star_mansion_inner_ring")
            && boss.parts.iter().filter(|p| p.name.starts_with("star_mansion_star_")).count() == 4,
        "boss_star_mansion must build full 28-Mansion star astrolabe halo"
    );

    // 3. Equipping Helmet cleanly culls hair_orn_gilt_crown so crown never clips helmet
    let dressed = compose_character_with_equipment(
        &bp_boss,
        &builtin_style_set("qingyun", PaperDollTier::Jia, false),
    )
    .expect("compose boss");
    assert!(
        !dressed.parts.iter().any(|p| p.name == "hair_orn_gilt_crown"),
        "equipping helmet must cull hair_orn_gilt_crown"
    );
}

#[test]
fn six_guofeng_style_sets_across_five_tiers_bind_materials_and_refined_ribbons() {
    let bp = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();
    let styles = ["qingyun", "xuantie", "zixiao", "chiyan", "mozhu", "bingxue"];

    for style in styles {
        let wu = compose_character_with_equipment(&bp, &builtin_style_set(style, PaperDollTier::Wu, false)).unwrap();
        let bing = compose_character_with_equipment(&bp, &builtin_style_set(style, PaperDollTier::Bing, false)).unwrap();
        let yi = compose_character_with_equipment(&bp, &builtin_style_set(style, PaperDollTier::Yi, false)).unwrap();
        let jia = compose_character_with_equipment(&bp, &builtin_style_set(style, PaperDollTier::Jia, false)).unwrap();
        let burn = compose_character_with_equipment(&bp, &builtin_style_set(style, PaperDollTier::Jia, true)).unwrap();

        assert_eq!(jia.bones.len(), 32, "{style} must preserve 32-bone WebGL2 cap");

        // Procedural material_graph slots active across all equipped armor/weapon/accessory meshes
        let textured_eq = jia
            .parts
            .iter()
            .filter(|p| p.name.starts_with("eq_") && p.material.texture_slot > 0)
            .count();
        assert!(
            textured_eq >= 12,
            "{style} Jia loadout must bind procedural material_graph texture slots on >= 12 gear parts, got {textured_eq}"
        );

        // Five-tier physical craftsmanship & refined ribbon VFX progression
        assert!(!wu.parts.iter().any(|p| p.name.starts_with("eq_craft_")));
        assert!(bing.parts.iter().any(|p| p.name == "eq_craft_bing_jade_clasp"));
        assert!(
            bing.parts.iter().any(|p| p.name == "eq_tier_bing_wisp_l")
                && !bing.parts.iter().any(|p| p.name.starts_with("eq_tier_bing_mote_")),
            "{style} Bing aura must use silk wisps instead of crude glowing spheres"
        );
        assert!(yi.parts.iter().any(|p| p.name == "eq_craft_yi_tassel_l"));
        assert!(
            jia.parts.iter().any(|p| p.name == "eq_craft_jia_dragon_pauldron_l")
                && jia.parts.iter().any(|p| p.name == "eq_craft_jia_pibo_l" && p.bone == "ribbon_l")
                && jia.parts.iter().any(|p| p.name == "eq_craft_jia_blade_gleam")
                && jia.parts.iter().any(|p| p.name == "eq_tier_jia_gold_silk_l")
                && jia.parts.iter().any(|p| p.name == "eq_tier_jia_weapon_star"),
            "{style} Jia must carry dragon pauldrons, SpringBone pibo, blade gleam, silk-gold wrap, and weapon star"
        );
        assert!(burn.parts.iter().filter(|p| p.name.starts_with("eq_burn_")).count() >= 10);

        // Equipped ribbon / armor pieces receive valid smooth 4-bone skin weights
        let pibo = jia.parts.iter().find(|p| p.name == "eq_craft_jia_pibo_l").unwrap();
        assert_eq!(pibo.skin_weights.len(), pibo.vertices.len());
    }
}

#[test]
fn ten_flagship_star_pets_and_star_boss_compile_and_render_on_hdr_and_ldr_gpu() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let star_pets = [
        ("pet_paopao", "star_paopao_cloud_ring"),
        ("pet_linghu", "star_linghu_tail_flame_0"),
        ("pet_xiaoshenlong", "star_dragon_spirit_pearl"),
        ("pet_qinglian_fairy", "star_lotus_petal_0"),
        ("pet_dahaigui", "star_turtle_gilt_rim"),
        ("pet_yujiao_qilin", "star_qilin_jade_horn"),
        ("pet_hanshuang_crane", "star_crane_crimson_crown"),
        ("pet_chiyu_phoenix", "star_phoenix_tail_ribbon_l"),
        ("mob_rune_golem", "star_golem_bagua_gear"),
        ("boss_star_mansion", "star_mansion_inner_ring"),
    ];

    for (id, expected_part) in star_pets {
        let model = catalog.compile_visual(id).unwrap_or_else(|e| panic!("compile {id}: {e}"));
        assert!(model.bones.len() <= 32, "{id} exceeds 32-bone WebGL2 cap: {}", model.bones.len());
        assert!(
            model.parts.iter().any(|p| p.name == expected_part),
            "{id} missing expected star polish part '{expected_part}'"
        );
        let mat_parts = model.parts.iter().filter(|p| p.material.texture_slot > 0).count();
        assert!(mat_parts >= 3, "{id} must bind procedural material_graph texture slots, got {mat_parts}");
        if id != "boss_star_mansion" && id != "mob_rune_golem" {
            assert!(
                model.parts.iter().any(|p| p.name.starts_with("eye_gongbi_")),
                "{id} must carry upgraded Gongbi jewel spirit eyes"
            );
        }
        for p in &model.parts {
            assert!(model.bones.contains_key(&p.bone), "{id} part {} references unknown bone {}", p.name, p.bone);
            for v in &p.vertices {
                assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite(), "{id} NaN vertex in {}", p.name);
            }
        }
    }

    // Render multi-star-pet & Jia-dressed showcase on BOTH HDR and WebGL2/LDR headless GPU
    let cam = Camera25D {
        target: Vec3::new(0.0, 0.55, 0.0),
        half_height: 1.85,
        yaw_deg: 18.0,
        pitch_deg: 20.0,
        roll_deg: 0.0,
        distance: 20.0,
        outline_px: 1.1,
        vignette_strength: 0.0,
    };
    let line_up = [
        ("pet_linghu", [-2.4, 0.0, 0.2]),
        ("pet_xiaoshenlong", [-1.2, 0.0, -0.2]),
        ("boss_star_mansion", [0.0, 0.0, 0.0]),
        ("pet_chiyu_phoenix", [1.3, 0.0, -0.2]),
        ("pet_yujiao_qilin", [2.4, 0.0, 0.2]),
    ];

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();
        let reqs: Vec<SceneDrawRequest> = line_up
            .iter()
            .map(|&(id, pos)| {
                let mut r = SceneDrawRequest::new(id, pos);
                r.anim_name = Some("idle".into());
                r.time_sec = 0.45;
                r
            })
            .collect();
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut cache, 512, 256, &cam, 0.45, [0.08, 0.11, 0.18, 1.0], &reqs)
            .expect("render star pets showcase");
        let bg = [20i32, 28, 46];
        let mut fg = 0usize;
        let mut blown = 0usize;
        for px in frame.rgba.chunks_exact(4) {
            let diff = (px[0] as i32 - bg[0]).abs() + (px[1] as i32 - bg[1]).abs() + (px[2] as i32 - bg[2]).abs();
            if diff > 32 {
                fg += 1;
            }
            if px[0] >= 250 && px[1] >= 250 && px[2] >= 250 {
                blown += 1;
            }
        }
        assert!(fg > 8_000, "star pet showcase foreground too sparse (is_ldr={is_ldr}, fg={fg})");
        let blown_ratio = blown as f32 / (512.0 * 256.0);
        assert!(
            blown_ratio < 0.035,
            "star pet showcase overexposed (is_ldr={is_ldr}, blown={:.2}%)",
            blown_ratio * 100.0
        );
    }
}
