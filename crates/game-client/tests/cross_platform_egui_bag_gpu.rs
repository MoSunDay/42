//! End-to-end GPU & cross-platform verification for pure-Rust `egui 0.36 + egui-wgpu 0.36`
//! XianItem UI (`ui_bag`, `ItemIconCache`, `EguiHostState`, `gpu::egui_overlay`).

use game_client::egui_host::EguiHostState;
use game_client::{
    show_bag_window, AssetCatalog, EguiOffscreenRenderer, ItemIconCache, WgpuRenderer,
};
use game_client::bag_panel::{BagPanelState, NativeBagTab};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    CharSnapshot, CombatStats, HeroAppearance, InventoryView, ItemContainer, ItemStackEntry,
    MarketItemPayload, MarketListingView,
};

fn build_rich_snapshot() -> CharSnapshot {
    CharSnapshot {
        char_id: 7,
        name: "青云剑尊".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 8,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 12,
        pos_y: 14,
        silver: 128_000,
        guild_id: Some(1),
        guild_name: Some("昆仑仙盟".into()),
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 3,
        burn_renewal_elixirs: 2,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 2,
        pet_skill_books: Vec::new(),
        inventory: InventoryView {
            bag_capacity: 120,
            warehouse_capacity: 200,
            stacks: vec![
                ItemStackEntry {
                    item_def_id: "gem_chiyang_lv07".into(),
                    count: 4,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: "box_gem_pouch_lv1_3".into(),
                    count: 3,
                    bound: true,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: "elixir_burn_renewal".into(),
                    count: 2,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: "mat_jianzhong_star_steel".into(),
                    count: 15,
                    bound: false,
                    container: ItemContainer::Warehouse,
                },
            ],
            equip_uids: Vec::new(),
            artifact_uids: Vec::new(),
        },
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

fn sample_market_listings() -> Vec<MarketListingView> {
    vec![MarketListingView {
        listing_id: 1001,
        seller_char_id: 2,
        seller_name: "百宝掌柜".into(),
        price_silver: 14_000,
        grade: Grade::Yi,
        category: "gem".into(),
        sub_category: "gem_patk".into(),
        item_def_id: "gem_chiyang_lv07".into(),
        item: MarketItemPayload::Stack {
            item_def_id: "gem_chiyang_lv07".into(),
            count: 2,
        },
    }]
}

#[test]
fn procedural_item_icon_cache_covers_all_10_categories_with_badges() {
    let data = GameData::load_embedded().expect("game-data");
    let catalog = AssetCatalog::load_embedded().expect("asset-catalog");
    let ctx = egui::Context::default();
    let mut cache = ItemIconCache::new();

    for spec in &data.items.categories.categories {
        let cat = spec.id;
        let def = data
            .items
            .by_category(cat)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("missing item for category {cat:?}"));
        let grade = def.fixed_grade.unwrap_or(Grade::Bing);
        let tid = cache
            .ensure_item_icon(&ctx, &catalog, def, grade, None, 64)
            .unwrap_or_else(|| panic!("failed procedural egui icon for {}", def.id.as_str()));
        // Cache hit must return identical TextureId without re-uploading
        let tid_cached = cache
            .ensure_item_icon(&ctx, &catalog, def, grade, None, 64)
            .expect("cached tid");
        assert_eq!(tid, tid_cached);
    }
    assert_eq!(cache.len(), data.items.categories.categories.len());
}

#[test]
fn cross_platform_egui_wgpu_bag_renders_real_gpu_pixels_and_blocks_click_through() {
    let data = GameData::load_embedded().expect("game-data");
    let catalog = AssetCatalog::load_embedded().expect("asset-catalog");
    let renderer = WgpuRenderer::new_headless().expect("headless wgpu renderer");
    let snap = build_rich_snapshot();
    let listings = sample_market_listings();

    let mut host = EguiHostState::new();
    host.set_pixels_per_point(1.0);
    let mut offscreen = EguiOffscreenRenderer::new(&renderer);
    let mut bag_state = BagPanelState::default();
    let mut icon_cache = ItemIconCache::new();
    let mut outbound = Vec::new();

    // Frame 0 warm-up so egui establishes anchored window bounds for subsequent pointer hit-testing
    let mut open_warm = true;
    let warm_out = host.run_frame(1280, 720, 0.5, |ui, _, _| {
        show_bag_window(
            ui.ctx(),
            &mut open_warm,
            &mut bag_state,
            &snap,
            &data,
            Some(&catalog),
            Some(&mut icon_cache),
            &listings,
            &mut outbound,
        );
    });
    let warm_frame = offscreen
        .render_frame(&renderer, &host.ctx, 1280, 720, [0.02, 0.03, 0.06, 1.0], warm_out)
        .expect("warmup egui-wgpu render");
    assert!(warm_frame.stats.textures_uploaded >= 1, "expected font/icon textures uploaded on GPU");

    for (idx, tab) in [NativeBagTab::Bag, NativeBagTab::Warehouse, NativeBagTab::MarketAllCategories]
        .into_iter()
        .enumerate()
    {
        bag_state.active_tab = tab;
        // Move pointer to center of the 1280x720 viewport where the Bag window is anchored
        host.push_pointer_move(640.0, 360.0);
        let mut open = true;
        let full_output = host.run_frame(1280, 720, 1.0 + idx as f64 * 0.25, |ui, _, _| {
            show_bag_window(
                ui.ctx(),
                &mut open,
                &mut bag_state,
                &snap,
                &data,
                Some(&catalog),
                Some(&mut icon_cache),
                &listings,
                &mut outbound,
            );
        });
        assert!(open);
        assert!(
            host.wants_pointer(),
            "hovered Bag window ({tab:?}) must capture pointer for zero click-through"
        );

        let frame = offscreen
            .render_frame(&renderer, &host.ctx, 1280, 720, [0.02, 0.03, 0.06, 1.0], full_output)
            .expect("offscreen egui-wgpu render");
        assert!(
            frame.stats.painted_primitives > 0,
            "expected non-zero egui paint jobs for {tab:?}"
        );
        assert!(
            frame.non_bg_pixels > 20_000,
            "expected visible Guofeng Bag UI pixels for {tab:?}, got {}",
            frame.non_bg_pixels
        );
    }

    // Procedural item icons across Bag/Warehouse/Market must have been uploaded to egui textures
    assert!(
        icon_cache.len() >= 4,
        "expected >= 4 procedural item icons cached, got {}",
        icon_cache.len()
    );

    // Moving pointer outside the centered 920x580 window (top-left corner 8,8) must release pointer to 2.5D map
    host.push_pointer_move(8.0, 8.0);
    let mut open = true;
    let mut out = host.run_frame(1280, 720, 2.0, |ui, _, _| {
        show_bag_window(
            ui.ctx(),
            &mut open,
            &mut bag_state,
            &snap,
            &data,
            Some(&catalog),
            Some(&mut icon_cache),
            &listings,
            &mut outbound,
        );
    });
    out.textures_delta.clear();
    assert!(
        !host.wants_pointer(),
        "pointer outside Bag window must fall through to 2.5D world"
    );
}
