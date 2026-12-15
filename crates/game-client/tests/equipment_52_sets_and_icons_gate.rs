//! Comprehensive visual & pixel-integrity gate for the 52-set / 312-piece equipment overhaul:
//! 1. Verifies 52 sets (312 pieces), strict 4-weapon lock (13 剑 / 13 枪 / 13 珠 / 13 折扇), 1:1 icon binding.
//! 2. Renders all 312 standalone 3D equipment icons at 64x64 and verifies 0 blank, 0 crystal fallback,
//!    100% unique rendered pixel hashes across all 312 icons, and visible Wu/Jia/Burn differentiation.
//! 3. Renders live headless `wgpu` 3D scenes showcasing all 4 weapon types & representative new sets.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use game_client::{
    render_procedural_icon, AssetCatalog, Camera25D, ProceduralMeshCache, SceneDrawRequest,
    WgpuRenderer,
};
use game_data::{EquipSlot, GameData, Grade, ItemDomainRef, WeaponType};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{builtin_style_set, compose_character_with_equipment, parse_yaml, AssetModel, PaperDollTier};

fn fnv1a_rgba(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in rgba {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn foreground_diff_pct(rgba: &[u8], blank_bg: &[u8]) -> f32 {
    let total = (rgba.len() / 4).max(1);
    let fg = rgba
        .chunks_exact(4)
        .zip(blank_bg.chunks_exact(4))
        .filter(|(a, b)| {
            (a[0] as i32 - b[0] as i32).abs()
                + (a[1] as i32 - b[1] as i32).abs()
                + (a[2] as i32 - b[2] as i32).abs()
                > 24
        })
        .count();
    fg as f32 / total as f32 * 100.0
}

fn write_ppm(path: &PathBuf, width: u32, height: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut ppm = format!("P6\n{} {}\n255\n", width, height).into_bytes();
    for px in rgba.chunks_exact(4) {
        ppm.extend_from_slice(&px[..3]);
    }
    std::fs::write(path, ppm).expect("write verification PPM");
}

fn blit_icon_tile(
    canvas: &mut [u8],
    cw: usize,
    ox: usize,
    oy: usize,
    tile: usize,
    icon_rgba: &[u8],
    icon_dim: usize,
    border: [u8; 3],
) {
    // Paint dark Guofeng tile card + 2px gold/grade border
    for dy in 0..tile {
        for dx in 0..tile {
            let x = ox + dx;
            let y = oy + dy;
            let idx = (y * cw + x) * 4;
            let is_edge = dx < 2 || dy < 2 || dx >= tile - 2 || dy >= tile - 2;
            if is_edge {
                canvas[idx..idx + 4].copy_from_slice(&[border[0], border[1], border[2], 255]);
            } else {
                canvas[idx..idx + 4].copy_from_slice(&[24, 28, 38, 255]);
            }
        }
    }
    let pad = (tile.saturating_sub(icon_dim)) / 2;
    for dy in 0..icon_dim {
        for dx in 0..icon_dim {
            let src = (dy * icon_dim + dx) * 4;
            let a = icon_rgba[src + 3] as u32;
            if a == 0 {
                continue;
            }
            let x = ox + pad + dx;
            let y = oy + pad + dy;
            let dst = (y * cw + x) * 4;
            let inv = 255 - a;
            for c in 0..3 {
                canvas[dst + c] =
                    ((icon_rgba[src + c] as u32 * a + canvas[dst + c] as u32 * inv) / 255) as u8;
            }
            canvas[dst + 3] = 255;
        }
    }
}

#[test]
fn catalog_52_sets_four_weapon_lock_and_1to1_icon_binding() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("load embedded AssetCatalog");

    let sets = data.equipment_sets();
    assert_eq!(sets.len(), 52, "expected 52 complete Guofeng equipment sets");
    assert_eq!(data.equipment_appearances.appearances.len(), 312);

    let mut wt_counts: BTreeMap<WeaponType, usize> = BTreeMap::new();
    for s in &sets {
        assert_eq!(s.piece_count, 6, "set '{}' missing slots", s.style_tag);
        *wt_counts.entry(s.weapon_type.expect("set weapon_type")).or_default() += 1;
    }
    for wt in [WeaponType::Sword, WeaponType::Spear, WeaponType::Orb, WeaponType::Fan] {
        assert_eq!(wt_counts.get(&wt).copied().unwrap_or(0), 13, "weapon {wt:?} must have 13 sets");
    }

    let mut eq_item_cnt = 0usize;
    for def in &data.items.items {
        if let ItemDomainRef::Equipment { appearance_id, .. } = &def.domain_ref {
            assert_eq!(def.icon_asset_id, *appearance_id, "equipment '{}' icon mismatch", def.id);
            assert!(catalog.has_visual(&def.icon_asset_id), "catalog missing visual for '{}'", def.icon_asset_id);
            eq_item_cnt += 1;
        }
    }
    assert_eq!(eq_item_cnt, 312);

    let rep = catalog.validate_against_game_data(&data).expect("AssetCatalog validation passed");
    assert_eq!(rep.items_catalog_verified, 499);
}

#[test]
fn all_312_equipment_icons_render_distinct_non_blank_and_no_crystal_fallback() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("load embedded AssetCatalog");

    let blank_model = AssetModel::new("blank", "blank", "item");
    let blank_px = render_procedural_icon(&blank_model, Grade::Bing, false, 64);
    let blank_hash = fnv1a_rgba(&blank_px.data);

    let crystal_model = catalog.compile_visual("item_spirit_crystal").expect("compile spirit crystal");
    let crystal_px = render_procedural_icon(&crystal_model, Grade::Bing, false, 64);
    let crystal_hash = fnv1a_rgba(&crystal_px.data);

    let mut hashes: HashSet<u64> = HashSet::new();

    for app in &data.equipment_appearances.appearances {
        let model = catalog
            .compile_equipment_icon(&app.id, Grade::Bing, false)
            .unwrap_or_else(|e| panic!("failed to compile icon for '{}': {e}", app.id));
        let img = render_procedural_icon(&model, Grade::Bing, false, 64);
        let cov = foreground_diff_pct(&img.data, &blank_px.data);
        assert!(
            (4.5..=92.0).contains(&cov),
            "equipment icon '{}' has abnormal foreground coverage {:.1}%",
            app.id,
            cov
        );
        let h = fnv1a_rgba(&img.data);
        assert_ne!(h, blank_hash, "equipment icon '{}' rendered blank!", app.id);
        assert_ne!(h, crystal_hash, "equipment icon '{}' fell back to item_spirit_crystal!", app.id);
        assert!(hashes.insert(h), "equipment icon '{}' collided pixel-for-pixel with another icon!", app.id);
    }
    assert_eq!(hashes.len(), 312, "all 312 equipment icons must have unique rendered pixels");

    // Verify tier (Wu vs Jia) and +10% Burn state produce distinct icon pixels for all 4 weapon types
    let four_weapons = [
        ("app_weapon_qingfeng_sword", "sword"),
        ("app_weapon_chiyan_spear", "spear"),
        ("app_weapon_xuanlei_staff", "orb"),
        ("app_weapon_mozhu_fan", "fan"),
    ];
    for &(wid, kind) in &four_weapons {
        let m_wu = catalog.compile_equipment_icon(wid, Grade::Wu, false).unwrap();
        let m_jia = catalog.compile_equipment_icon(wid, Grade::Jia, false).unwrap();
        let m_burn = catalog.compile_equipment_icon(wid, Grade::Jia, true).unwrap();
        let h_wu = fnv1a_rgba(&render_procedural_icon(&m_wu, Grade::Wu, false, 64).data);
        let h_jia = fnv1a_rgba(&render_procedural_icon(&m_jia, Grade::Jia, false, 64).data);
        let h_burn = fnv1a_rgba(&render_procedural_icon(&m_burn, Grade::Jia, true, 64).data);
        assert_ne!(h_wu, h_jia, "{kind} ({wid}) Wu and Jia icons must differ");
        assert_ne!(h_jia, h_burn, "{kind} ({wid}) Jia normal and Jia+Burn icons must differ");
    }

    if let Ok(export_dir) = std::env::var("XIANARSENAL_EXPORT_DIR") {
        let dir = PathBuf::from(export_dir);
        // Export Sheet 1: 8 representative sets × 6 slots = 48 icons (Jia grade, alternate burn)
        let sheet_sets = [
            ("qingyun", [96, 184, 240]),
            ("chiyan", [235, 110, 68]),
            ("zixiao", [176, 128, 246]),
            ("mozhu", [102, 212, 152]),
            ("qinglong", [68, 206, 198]),
            ("baihu", [228, 224, 210]),
            ("taixu", [150, 146, 245]),
            ("fenghuang", [248, 178, 72]),
        ];
        let slot_order = [
            EquipSlot::Weapon,
            EquipSlot::Armor,
            EquipSlot::Helmet,
            EquipSlot::Belt,
            EquipSlot::Boots,
            EquipSlot::Necklace,
        ];
        let tile = 80usize;
        let gap = 6usize;
        let cols = 6usize;
        let rows = sheet_sets.len();
        let cw = cols * tile + (cols + 1) * gap;
        let ch = rows * tile + (rows + 1) * gap;
        let mut canvas = vec![14u8; cw * ch * 4];
        for i in (3..canvas.len()).step_by(4) {
            canvas[i] = 255;
        }
        for (r, &(style, border)) in sheet_sets.iter().enumerate() {
            let burn = r % 2 == 1;
            for (c, &slot) in slot_order.iter().enumerate() {
                let app = data
                    .equipment_appearances
                    .appearances
                    .iter()
                    .find(|a| a.style_tag == style && a.slot == slot)
                    .unwrap();
                let m = catalog.compile_equipment_icon(&app.id, Grade::Jia, burn).unwrap();
                let icon_px = render_procedural_icon(&m, Grade::Jia, burn, 64);
                let ox = gap + c * (tile + gap);
                let oy = gap + r * (tile + gap);
                blit_icon_tile(&mut canvas, cw, ox, oy, tile, &icon_px.data, 64, border);
            }
        }
        write_ppm(&dir.join("equip_icons_grid.ppm"), cw as u32, ch as u32, &canvas);

        // Export Sheet 2: 16 weapons (4 rows: 剑 / 枪 / 珠 / 折扇 × 4 variants each) at 96px
        let w_tile = 112usize;
        let w_cw = 4 * w_tile + 5 * gap;
        let w_ch = 4 * w_tile + 5 * gap;
        let mut w_canvas = vec![14u8; w_cw * w_ch * 4];
        for i in (3..w_canvas.len()).step_by(4) {
            w_canvas[i] = 255;
        }
        let weapon_rows = [
            (WeaponType::Sword, [120, 210, 250]),
            (WeaponType::Spear, [242, 130, 74]),
            (WeaponType::Orb, [186, 130, 252]),
            (WeaponType::Fan, [110, 224, 168]),
        ];
        for (r, &(wt, border)) in weapon_rows.iter().enumerate() {
            let weapons: Vec<_> = data.weapons_by_type(wt).into_iter().take(4).collect();
            for (c, app) in weapons.iter().enumerate() {
                let m = catalog.compile_equipment_icon(&app.id, Grade::Jia, false).unwrap();
                let icon_px = render_procedural_icon(&m, Grade::Jia, false, 96);
                let ox = gap + c * (w_tile + gap);
                let oy = gap + r * (w_tile + gap);
                blit_icon_tile(&mut w_canvas, w_cw, ox, oy, w_tile, &icon_px.data, 96, border);
            }
        }
        write_ppm(&dir.join("four_weapons_icons.ppm"), w_cw as u32, w_ch as u32, &w_canvas);
    }
}

#[test]
fn wgpu_renders_four_weapon_showcase_and_new_sets_paperdolls() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("init headless wgpu");

    let heroes = [
        ("hero_jianxiake", include_str!("../../../assets/characters/hero_jianxiake.yaml")),
        ("hero_longtaizi", include_str!("../../../assets/characters/hero_longtaizi.yaml")),
        ("hero_lingxugong", include_str!("../../../assets/characters/hero_lingxugong.yaml")),
        ("hero_xuancaie", include_str!("../../../assets/characters/hero_xuancaie.yaml")),
    ];

    // Showcase 1: 4 heroes wielding Sword / Spear / Orb / Fan in full Jia sets (front + back)
    let showcase_sets = ["qingyun", "chiyan", "zixiao", "mozhu"];
    let xs = [-2.4f32, -0.8, 0.8, 2.4];
    let mut draws_a = Vec::new();
    for (i, ((hid, yaml), &style)) in heroes.iter().zip(showcase_sets.iter()).enumerate() {
        let bp = parse_yaml(yaml).unwrap();
        let pieces = builtin_style_set(style, PaperDollTier::Jia, i % 2 == 1);
        let key = format!("gate_4w_{hid}_{style}");
        mesh_cache.insert_composed_model(&key, compose_character_with_equipment(&bp, &pieces).unwrap());

        let mut front = SceneDrawRequest::new(key.clone(), [xs[i], 0.0, 0.65]);
        front.anim_name = Some("idle".into());
        front.time_sec = 0.25;
        front.yaw_deg = 16.0;
        draws_a.push(front);

        let mut back = SceneDrawRequest::new(key, [xs[i], 0.0, -1.35]);
        back.anim_name = Some("idle".into());
        back.time_sec = 0.25;
        back.yaw_deg = 196.0;
        draws_a.push(back);
    }

    let camera = Camera25D {
        target: Vec3::new(0.0, 0.72, -0.25),
        half_height: 2.2,
        yaw_deg: 0.0,
        pitch_deg: 18.0,
        roll_deg: 0.0,
        distance: 18.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };
    let clear = [0.09, 0.12, 0.17, 1.0];
    let img_a = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1024, 512, &camera, 0.25, clear, &draws_a)
        .expect("render 4-weapon showcase");

    // Showcase 2: 4 newly expanded sets (qinglong spear, baihu sword, taixu orb, fenghuang fan)
    let new_sets = ["qinglong", "baihu", "taixu", "fenghuang"];
    let mut draws_b = Vec::new();
    for (i, ((hid, yaml), &style)) in heroes.iter().zip(new_sets.iter()).enumerate() {
        let bp = parse_yaml(yaml).unwrap();
        let pieces = builtin_style_set(style, PaperDollTier::Jia, i % 2 == 0);
        let key = format!("gate_new_{hid}_{style}");
        mesh_cache.insert_composed_model(&key, compose_character_with_equipment(&bp, &pieces).unwrap());

        let mut front = SceneDrawRequest::new(key.clone(), [xs[i], 0.0, 0.65]);
        front.anim_name = Some("idle".into());
        front.time_sec = 0.25;
        front.yaw_deg = 16.0;
        draws_b.push(front);

        let mut back = SceneDrawRequest::new(key, [xs[i], 0.0, -1.35]);
        back.anim_name = Some("idle".into());
        back.time_sec = 0.25;
        back.yaw_deg = 196.0;
        draws_b.push(back);
    }
    let img_b = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1024, 512, &camera, 0.25, clear, &draws_b)
        .expect("render new sets showcase");

    let count_fg = |rgba: &[u8]| -> usize {
        rgba.chunks_exact(4)
            .filter(|p| {
                (p[0] as i32 - 23).abs() > 14
                    || (p[1] as i32 - 31).abs() > 14
                    || (p[2] as i32 - 43).abs() > 14
            })
            .count()
    };
    assert!(count_fg(&img_a.rgba) >= 15_000, "4-weapon 3D showcase rendered too few foreground pixels");
    assert!(count_fg(&img_b.rgba) >= 15_000, "new-sets 3D showcase rendered too few foreground pixels");

    if let Ok(export_dir) = std::env::var("XIANARSENAL_EXPORT_DIR") {
        let dir = PathBuf::from(export_dir);
        write_ppm(&dir.join("four_weapons_3d.ppm"), img_a.width, img_a.height, &img_a.rgba);
        write_ppm(&dir.join("new_sets_3d.ppm"), img_b.width, img_b.height, &img_b.rgba);
    }
}
