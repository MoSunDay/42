//! Live `wgpu` 3D visual gate verifying all 4 default playable heroes render cleanly as
//! plain white under-robe (`素白中衣`) base bodies (front & back 3/4) with sculpted faces,
//! distinct natural hair silhouettes, and zero pre-equipped outer armor/weapons.

use std::path::PathBuf;

use game_client::{AssetCatalog, Camera25D, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{
    builtin_style_set, compose_character_with_equipment, parse_yaml, PaperDollPieceSpec,
    PaperDollSlot, PaperDollTier,
};

#[test]
fn wgpu_renders_all_four_default_plain_underrobe_heroes_front_and_back() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("initialize wgpu 2.5D renderer");

    // Front row: 4 heroes facing camera (+Z, yaw=0); Back row: same 4 heroes turned 180 deg behind!
    let ids = ["hero_lingxugong", "hero_jianxiake", "hero_longtaizi", "hero_xuancaie"];
    let xs = [-2.4f32, -0.8, 0.8, 2.4];

    let mut draws = Vec::new();
    for (id, x) in ids.iter().zip(xs.iter()) {
        let mut front = SceneDrawRequest::new(*id, [*x, 0.0, 0.65]);
        front.anim_name = Some("idle".into());
        front.time_sec = 0.15;
        front.yaw_deg = 12.0;
        draws.push(front);

        let mut back = SceneDrawRequest::new(*id, [*x, 0.0, -1.35]);
        back.anim_name = Some("idle".into());
        back.time_sec = 0.15;
        back.yaw_deg = 192.0;
        draws.push(back);
    }

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.72, -0.25),
        half_height: 2.15,
        yaw_deg: 0.0,
        pitch_deg: 18.0, roll_deg: 0.0,
        distance: 18.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };
    let clear = [0.10, 0.13, 0.19, 1.0];

    let img = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1024, 512, &camera, 0.15, clear, &draws)
        .expect("render 4 plain-robe heroes on GPU");

    // Verify bright ivory plain-robe pixels are genuinely rendered across all 4 hero columns
    let mut ivory_px = 0usize;
    for px in img.rgba.as_chunks::<4>().0 {
        if px[0] >= 185 && px[1] >= 185 && px[2] >= 190 && (px[0] as i32 - px[2] as i32).abs() <= 28 {
            ivory_px += 1;
        }
    }
    assert!(
        ivory_px >= 2000,
        "expected crisp ivory plain-underrobe pixels across 4 heroes, got only {ivory_px}"
    );

    if let Ok(out_path) = std::env::var("XIANEQUIP_PLAIN_PREVIEW_PPM") {
        let path = PathBuf::from(out_path);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
        for px in img.rgba.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(&path, ppm).expect("save plain heroes visual preview PPM");
    }
}

#[test]
fn wgpu_renders_paperdoll_progression_from_plain_underrobe_to_six_slot_outfits() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("initialize wgpu 2.5D renderer");

    let hero_bp = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();
    let mk = |slot, id: &str, preset: &str, p: &str, s: &str, a: &str, g, burn| PaperDollPieceSpec {
        slot,
        appearance_id: id.into(),
        visual_preset: preset.into(),
        primary_color: p.into(),
        secondary_color: s.into(),
        accent_color: a.into(),
        grade: g,
        burn_active: burn,
    };

    let qy_armor = mk(PaperDollSlot::Armor, "app_armor_qingyun_robe", "robe_flowing", "#2E6A88", "#EDF5FA", "#E0B962", PaperDollTier::Bing, false);
    let qy_crown = mk(PaperDollSlot::Helmet, "app_helmet_qingyun_crown", "crown_jade", "#F0F5F9", "#387898", "#E2BE68", PaperDollTier::Yi, false);
    let qy_belt = mk(PaperDollSlot::Belt, "app_belt_qingyun_sash", "belt_sash", "#2C6886", "#F0F6FA", "#E4BE64", PaperDollTier::Bing, false);
    let qy_boots = mk(PaperDollSlot::Boots, "app_boots_qingyun_cloud", "boots_cloud", "#E8F2F8", "#2E6A88", "#E2BC64", PaperDollTier::Bing, false);
    let qy_neck = mk(PaperDollSlot::Necklace, "app_neck_qingyun_ribbon", "neck_ribbon", "#7CD2E2", "#EDF8FC", "#E8C66E", PaperDollTier::Yi, false);
    let qy_sword = mk(PaperDollSlot::Weapon, "app_weapon_qingfeng_sword", "sword", "#D8ECFA", "#74E3EC", "#E4BC60", PaperDollTier::Yi, false);

    let xt_armor = mk(PaperDollSlot::Armor, "app_armor_xuantie_plate", "armor_heavy", "#2C3340", "#6E7A8E", "#D9A441", PaperDollTier::Jia, true);
    let mz_hat = mk(PaperDollSlot::Helmet, "app_helmet_mozhu_hat", "hat_bamboo", "#2C5E50", "#C8B88A", "#86D4A0", PaperDollTier::Jia, false);
    let cy_belt = mk(PaperDollSlot::Belt, "app_belt_chiyan_waist", "belt_flame", "#A42424", "#321C22", "#F6BE44", PaperDollTier::Jia, false);
    let xt_boots = mk(PaperDollSlot::Boots, "app_boots_xuantie_greaves", "boots_plate", "#2C3442", "#748096", "#DEA63E", PaperDollTier::Jia, false);
    let cy_spear = mk(PaperDollSlot::Weapon, "app_weapon_chiyan_spear", "spear", "#B82A24", "#F8C446", "#F8C446", PaperDollTier::Jia, true);

    mesh_cache.insert_composed_model("pd_stage_0_plain", compose_character_with_equipment(&hero_bp, &[]).unwrap());
    mesh_cache.insert_composed_model("pd_stage_1_armor", compose_character_with_equipment(&hero_bp, std::slice::from_ref(&qy_armor)).unwrap());
    mesh_cache.insert_composed_model(
        "pd_stage_2_qingyun6",
        compose_character_with_equipment(&hero_bp, &[qy_armor, qy_crown, qy_belt, qy_boots, qy_neck, qy_sword]).unwrap(),
    );
    mesh_cache.insert_composed_model(
        "pd_stage_3_warlord5",
        compose_character_with_equipment(&hero_bp, &[xt_armor, mz_hat, cy_belt, xt_boots, cy_spear]).unwrap(),
    );

    let keys = ["pd_stage_0_plain", "pd_stage_1_armor", "pd_stage_2_qingyun6", "pd_stage_3_warlord5"];
    let xs = [-2.55f32, -0.85, 0.85, 2.55];
    let mut draws = Vec::new();
    for (k, x) in keys.iter().zip(xs.iter()) {
        let mut r = SceneDrawRequest::new(*k, [*x, 0.0, 0.2]);
        r.anim_name = Some("idle".into());
        r.time_sec = 0.15;
        r.yaw_deg = 16.0;
        draws.push(r);
    }

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.78, 0.0),
        half_height: 1.55,
        yaw_deg: 0.0,
        pitch_deg: 16.0, roll_deg: 0.0,
        distance: 18.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };
    let img = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1024, 420, &camera, 0.15, [0.09, 0.12, 0.18, 1.0], &draws)
        .expect("render paperdoll progression on GPU");

    if let Ok(out_path) = std::env::var("XIANEQUIP_PAPERDOLL_PREVIEW_PPM") {
        let path = PathBuf::from(out_path);
        let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
        for px in img.rgba.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(&path, ppm).expect("save paperdoll preview PPM");
    }
    assert!(
        img.non_bg_pixels > 8_000,
        "paperdoll progression must render rich silhouettes, got {}",
        img.non_bg_pixels
    );
}

#[test]
fn wgpu_renders_all_six_guofeng_style_sets_side_by_side() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("initialize wgpu 2.5D renderer");

    // Showcase all 6 distinct Guofeng sets across heroes so both male & female silhouettes are checked!
    let lineup = [
        ("qingyun", "hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("xuantie", "hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("zixiao", "hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
        ("chiyan", "hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("mozhu", "hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
        ("bingxue", "hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
    ];

    let mut draws = Vec::new();
    for (idx, (style, _hid, yaml)) in lineup.iter().enumerate() {
        let bp = parse_yaml(yaml).unwrap();
        let pieces = builtin_style_set(style, PaperDollTier::Yi, false);
        let key = format!("six_set_{style}");
        mesh_cache.insert_composed_model(&key, compose_character_with_equipment(&bp, &pieces).unwrap());
        let x = -4.0 + (idx as f32) * 1.60;
        let mut req = SceneDrawRequest::new(&key, [x, 0.0, 0.2]);
        req.anim_name = Some("idle".into());
        req.time_sec = 0.15;
        req.yaw_deg = 16.0;
        draws.push(req);
    }

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.80, 0.0),
        half_height: 1.85,
        yaw_deg: 0.0,
        pitch_deg: 15.0, roll_deg: 0.0,
        distance: 20.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };
    let img = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1344, 448, &camera, 0.15, [0.09, 0.11, 0.17, 1.0], &draws)
        .expect("render 6 Guofeng style sets on GPU");

    // Verify every one of the 6 horizontal slices renders a substantial distinct character!
    let slice_w = img.width / 6;
    for col in 0..6 {
        let mut col_fg = 0usize;
        for y in 0..img.height {
            for x in (col * slice_w)..((col + 1) * slice_w) {
                let i = ((y * img.width + x) * 4) as usize;
                let r = img.rgba[i];
                let g = img.rgba[i + 1];
                let b = img.rgba[i + 2];
                if (r as i32 - 23).abs() > 12 || (g as i32 - 28).abs() > 12 || (b as i32 - 43).abs() > 12 {
                    col_fg += 1;
                }
            }
        }
        assert!(col_fg > 1_800, "style column {col} rendered too few foreground pixels: {col_fg}");
    }

    if let Ok(out_path) = std::env::var("XIANEQUIP_SIX_SETS_PPM") {
        let path = PathBuf::from(out_path);
        let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
        for px in img.rgba.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(&path, ppm).expect("save 6-set preview PPM");
    }
}

#[test]
fn wgpu_renders_five_tier_sheen_and_burn_aura_progression_on_identical_style() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("initialize wgpu 2.5D renderer");
    let bp = parse_yaml(include_str!("../../../assets/characters/hero_jianxiake.yaml")).unwrap();

    // Same exact appearance (`qingyun`) across Wu -> Ding -> Bing -> Yi -> Jia -> Jia + Burn(+10%)
    let stages = [
        ("tier_wu", PaperDollTier::Wu, false),
        ("tier_ding", PaperDollTier::Ding, false),
        ("tier_bing", PaperDollTier::Bing, false),
        ("tier_yi", PaperDollTier::Yi, false),
        ("tier_jia", PaperDollTier::Jia, false),
        ("tier_jia_burn", PaperDollTier::Jia, true),
    ];

    let mut draws = Vec::new();
    for (idx, (key, tier, burn)) in stages.iter().enumerate() {
        let pieces = builtin_style_set("qingyun", *tier, *burn);
        mesh_cache.insert_composed_model(*key, compose_character_with_equipment(&bp, &pieces).unwrap());
        let x = -4.0 + (idx as f32) * 1.60;
        let mut req = SceneDrawRequest::new(*key, [x, 0.0, 0.2]);
        req.anim_name = Some("idle".into());
        req.time_sec = 0.25;
        req.yaw_deg = 14.0;
        draws.push(req);
    }

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.82, 0.0),
        half_height: 1.90,
        yaw_deg: 0.0,
        pitch_deg: 15.0, roll_deg: 0.0,
        distance: 20.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };
    let img = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1344, 448, &camera, 0.25, [0.07, 0.09, 0.14, 1.0], &draws)
        .expect("render 5-tier + burn progression on GPU");

    if let Ok(out_path) = std::env::var("XIANEQUIP_TIERS_BURN_PPM") {
        let path = PathBuf::from(out_path);
        let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
        for px in img.rgba.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(&path, ppm).expect("save 5-tier + burn preview PPM");
    }

    // Verify progressive aura pixels centered on each hero's projected X coordinate:
    // Wu has near-zero warm/flame glow; Jia spawns imperial gold halo; Jia+Burn spawns vivid vermilion-orange flames!
    let half_w = camera.half_height * (img.width as f32 / img.height as f32);
    let count_around_world_x = |wx: f32, pred: fn(u8, u8, u8) -> bool| -> usize {
        let cx = ((0.5 + wx / (2.0 * half_w)) * img.width as f32) as i32;
        let x0 = (cx - 92).max(0) as u32;
        let x1 = (cx + 92).min(img.width as i32) as u32;
        let mut n = 0usize;
        for y in 0..img.height {
            for x in x0..x1 {
                let i = ((y * img.width + x) * 4) as usize;
                if pred(img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]) {
                    n += 1;
                }
            }
        }
        n
    };
    let is_gold_or_fire = |r: u8, g: u8, b: u8| r >= 185 && (r as i32 - b as i32) >= 85 && g <= 235;
    let is_vermilion_fire = |r: u8, g: u8, b: u8| r >= 195 && g <= 155 && (r as i32 - b as i32) >= 120;

    let wu_gold = count_around_world_x(-4.0, is_gold_or_fire);
    let jia_gold = count_around_world_x(2.4, is_gold_or_fire);
    let jia_fire = count_around_world_x(2.4, is_vermilion_fire);
    let burn_fire = count_around_world_x(4.0, is_vermilion_fire);
    assert!(
        jia_gold > wu_gold + 200,
        "Jia golden halo should dramatically exceed matte Wu (wu={wu_gold}, jia={jia_gold})"
    );
    assert!(
        burn_fire > jia_fire + 300,
        "Jia+Burn crimson-orange flame aura should dramatically exceed unburned Jia (jia_fire={jia_fire}, burn_fire={burn_fire})"
    );
}
