//! Verification gate for TODO #13:
//! 1. Three-point cinema 3/4 Portrait Studio renderer across 4 sect themes, Spirit Pets & Celestial NPCs.
//! 2. Instant 1-frame dress-up / face-sculpt sync & bounded PortraitLruCache (zero VRAM leak) +
//!    Guofeng OctagonJade / CircularMedallion egui frame painting.
//! 3. Dedicated GPU `render_portrait_wgpu` 256×256 capture on BOTH HDR and WebGL2/LDR pipelines.

use game_client::rendering::portrait_studio::{
    render_asset_portrait_studio_rgba, render_portrait_wgpu, PortraitLruCache, PortraitTheme,
};
use game_client::ui::item_icon_cache::ItemIconCache;
use game_client::ui::market_tryon::render_hero_bust_portrait_themed;
use game_client::ui::ui_portrait_frame::{
    paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec,
};
use game_client::{AssetCatalog, ProceduralMeshCache, WgpuRenderer};
use game_data::{ClassId, EquipSlot, Grade};
use shared_proto::{EquippedAppearanceEntry, HeroAppearance};
use xianforge_core::RgbaImage;

fn pixel_diff_count(a: &[u8], b: &[u8], thresh: i32) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| {
            (p[0] as i32 - q[0] as i32).abs()
                + (p[1] as i32 - q[1] as i32).abs()
                + (p[2] as i32 - q[2] as i32).abs()
                > thresh
        })
        .count()
}

#[test]
fn portrait_studio_renders_sect_themes_dressup_sync_and_pet_portraits() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");

    // 1. All 4 sect themes produce distinct Guofeng ink-wash backdrops + 3/4 studio bust
    let themes = [
        PortraitTheme::from_class_id(ClassId::Tianjian, true),
        PortraitTheme::from_class_id(ClassId::Xuanlei, true),
        PortraitTheme::from_class_id(ClassId::Lingxu, true),
        PortraitTheme::from_class_id(ClassId::Jishi, true),
    ];
    let mut imgs = Vec::new();
    for theme in themes {
        let img = render_hero_bust_portrait_themed(&catalog, "hero_xuancaie", &[], theme, 128)
            .expect("render sect portrait");
        assert_eq!((img.width, img.height), (128, 128));
        let blown = img
            .data
            .chunks_exact(4)
            .filter(|p| p[0] >= 252 && p[1] >= 252 && p[2] >= 252)
            .count();
        assert!(
            (blown as f32 / (128.0 * 128.0)) < 0.035,
            "portrait {:?} overexposed: {blown} px",
            theme
        );
        imgs.push(img);
    }
    // Distinct backdrops across sects (TianJian vs XuanLei, LingXu vs JiShi)
    assert!(pixel_diff_count(&imgs[0].data, &imgs[1].data, 20) > 2_000);
    assert!(pixel_diff_count(&imgs[2].data, &imgs[3].data, 20) > 2_000);

    // 2. Equipping helmet/armor or changing face appearance immediately updates portrait pixels
    let plain = render_hero_bust_portrait_themed(
        &catalog,
        "hero_jianxiake",
        &[],
        PortraitTheme::TianJian,
        128,
    )
    .expect("plain portrait");
    let dressed_entries = vec![
        EquippedAppearanceEntry {
            slot: EquipSlot::Helmet,
            appearance_id: "app_helmet_chiyan_headband".into(),
            grade: Grade::Jia,
            burn_active: true,
        },
        EquippedAppearanceEntry {
            slot: EquipSlot::Armor,
            appearance_id: "app_armor_chiyan_raiment".into(),
            grade: Grade::Jia,
            burn_active: true,
        },
    ];
    let dressed = render_hero_bust_portrait_themed(
        &catalog,
        "hero_jianxiake",
        &dressed_entries,
        PortraitTheme::TianJian,
        128,
    )
    .expect("dressed portrait");
    let equip_diff = pixel_diff_count(&plain.data, &dressed.data, 24);
    assert!(
        equip_diff > 1_000,
        "equipping Jia helmet/armor must visibly transform 3/4 bust portrait, got {equip_diff} changed px"
    );

    // 3. Pet & NPC/Boss studio portraits compile & render crisply
    for (aid, theme, g) in [
        ("pet_linghu", PortraitTheme::SpiritPet(Grade::Jia), Some(Grade::Jia)),
        ("pet_xiaoshenlong", PortraitTheme::SpiritPet(Grade::Yi), Some(Grade::Yi)),
        ("boss_star_mansion", PortraitTheme::CelestialNpc, None),
    ] {
        let img = render_asset_portrait_studio_rgba(&catalog, aid, theme, g, 128)
            .unwrap_or_else(|e| panic!("portrait studio failed for {aid}: {e}"));
        assert_eq!((img.width, img.height), (128, 128));
        assert!(img.data.iter().any(|&v| v > 120), "{aid} portrait must not be blank");
    }
}

#[test]
fn portrait_lru_cache_evicts_cleanly_and_jade_frames_paint_zero_panic() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let ctx = egui::Context::default();

    // 1. Bounded LRU cache strictly enforces capacity (zero VRAM leak)
    let mut lru = PortraitLruCache::new(8);
    for i in 0..16 {
        let key = format!("k_{i}");
        let tid = lru.get_or_insert_with(&ctx, &key, || Some(RgbaImage::new(16, 16)));
        assert!(tid.is_some());
    }
    assert_eq!(lru.len(), 8, "PortraitLruCache must evict oldest entries cleanly at max_entries=8");

    // 2. ItemIconCache hero/pet/npc portraits + Guofeng OctagonJade & CircularMedallion frames paint cleanly
    let mut cache = ItemIconCache::new();
    let tid_pet = cache.ensure_pet_portrait(&ctx, &catalog, "pet_linghu", Grade::Jia, 96);
    let tid_npc = cache.ensure_npc_portrait(&ctx, &catalog, "boss_star_mansion", 128);
    assert!(tid_pet.is_some() && tid_npc.is_some());
    assert_eq!(cache.portrait_cache_len(), 2);

    // Verify face appearance change produces distinct deterministic encoding
    let app_a = HeroAppearance::default();
    let mut app_b = app_a.clone();
    app_b.hair_style = "flowing_long".into();
    assert_ne!(
        shared_proto::encode_appearance_code(&app_a),
        shared_proto::encode_appearance_code(&app_b)
    );

    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                paint_guofeng_portrait_frame(
                    ui,
                    tid_npc,
                    PortraitFrameSpec {
                        size: 68.0,
                        shape: PortraitFrameShape::OctagonJade,
                        theme: PortraitTheme::CelestialNpc,
                        grade: Some(Grade::Jia),
                        badge: Some("仙"),
                        fallback_glyph: "尊",
                        burn_active: true,
                        clickable: true,
                    },
                );
                paint_guofeng_portrait_frame(
                    ui,
                    tid_pet,
                    PortraitFrameSpec {
                        size: 48.0,
                        shape: PortraitFrameShape::CircularMedallion,
                        theme: PortraitTheme::SpiritPet(Grade::Jia),
                        grade: Some(Grade::Jia),
                        badge: Some("甲"),
                        fallback_glyph: "灵",
                        burn_active: false,
                        clickable: false,
                    },
                );
            });
        });
    });
    let shapes_len = out.shapes.len();
    out.textures_delta.clear();
    assert!(shapes_len >= 10, "Guofeng portrait frames must emit layered jade/gold shapes");
}

#[test]
fn headless_gpu_portrait_studio_renders_256_hero_pet_and_boss_on_hdr_and_ldr() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let cases = [
        ("hero_xuancaie", PortraitTheme::JiShi),
        ("pet_linghu", PortraitTheme::SpiritPet(Grade::Jia)),
        ("boss_star_mansion", PortraitTheme::CelestialNpc),
    ];

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();
        for &(aid, theme) in &cases {
            let frame = render_portrait_wgpu(&mut renderer, &catalog, &mut cache, aid, theme, 256)
                .unwrap_or_else(|e| panic!("GPU portrait failed for {aid} (is_ldr={is_ldr}): {e}"));
            assert_eq!((frame.width, frame.height), (256, 256));
            let blown = frame
                .rgba
                .chunks_exact(4)
                .filter(|p| p[0] >= 252 && p[1] >= 252 && p[2] >= 252)
                .count();
            let blown_ratio = blown as f32 / (256.0 * 256.0);
            assert!(
                blown_ratio < 0.035,
                "GPU portrait {aid} overexposed (is_ldr={is_ldr}, blown={:.2}%)",
                blown_ratio * 100.0
            );
            // Verify lively studio luminance range (key vs shadow contrast)
            let mut min_l = 255u8;
            let mut max_l = 0u8;
            for p in frame.rgba.chunks_exact(4) {
                let l = ((p[0] as u16 * 30 + p[1] as u16 * 59 + p[2] as u16 * 11) / 100) as u8;
                min_l = min_l.min(l);
                max_l = max_l.max(l);
            }
            assert!(
                max_l.saturating_sub(min_l) >= 60,
                "GPU portrait {aid} lacks 3-point tonal contrast (is_ldr={is_ldr}, luma=[{min_l},{max_l}])"
            );
        }
    }
}
