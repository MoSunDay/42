//! Cross-platform (`Native + wasm32`) E2E verification for pure-Rust XianItem
//! Unified Tooltip, Chat Item Links (including XSS/injection defense), and `XianItemUiState`
//! GPU rendering via `egui 0.36 + egui-wgpu 0.36`.

use game_client::egui_host::EguiHostState;
use game_client::{
    build_item_tooltip_model, format_chat_item_link, parse_chat_item_links,
    render_chat_line_with_links, resolve_link_to_inspect, AssetCatalog, ChatMessageSegment,
    EguiOffscreenRenderer, WgpuRenderer, XianItemUiState,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    CharSnapshot, CombatStats, HeroAppearance, InventoryView, ItemContainer, ItemStackEntry,
    MarketItemPayload, MarketListingView, ServerMsg,
};

fn sample_char() -> CharSnapshot {
    CharSnapshot {
        char_id: 9,
        name: "紫霄散仙".into(),
        class_id: ClassId::Xuanlei,
        sect_chosen: true,
        hero_asset_id: "hero_longtaizi".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 8,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 95_000,
        guild_id: None,
        guild_name: None,
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 2,
        burn_renewal_elixirs: 2,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 1,
        pet_skill_books: Vec::new(),
        inventory: InventoryView {
            bag_capacity: 120,
            warehouse_capacity: 200,
            stacks: vec![
                ItemStackEntry {
                    item_def_id: "gem_chiyang_lv07".into(),
                    count: 3,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: "gem_chiyang_lv07".into(),
                    count: 5,
                    bound: false,
                    container: ItemContainer::Warehouse,
                },
                ItemStackEntry {
                    item_def_id: "box_minor_artifact_choice".into(),
                    count: 1,
                    bound: false,
                    container: ItemContainer::Bag,
                },
                ItemStackEntry {
                    item_def_id: "mat_jianzhong_star_steel".into(),
                    count: 12,
                    bound: false,
                    container: ItemContainer::Bag,
                },
            ],
            equip_uids: Vec::new(),
            artifact_uids: Vec::new(),
        },
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn unified_tooltip_model_covers_all_10_categories_owned_counts_and_sources() {
    let data = GameData::load_embedded().expect("game-data");
    let snap = sample_char();

    for spec in &data.items.categories.categories {
        let def = data
            .items
            .by_category(spec.id)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("missing item for category {:?}", spec.id));
        let model = build_item_tooltip_model(def, Some(&snap), &data, None, None, None);
        assert_eq!(model.item_def_id, def.id.as_str());
        assert!(!model.name.is_empty());
        assert!(!model.category_zh.is_empty());
        assert!(!model.trade_badge.is_empty());
        assert!(!model.domain_lines.is_empty(), "expected domain lines for {}", def.id.as_str());
    }

    let gem = data.items.resolve("gem_chiyang_lv07").unwrap();
    let gem_model = build_item_tooltip_model(gem, Some(&snap), &data, None, None, None);
    assert_eq!(gem_model.owned_bag, 3);
    assert_eq!(gem_model.owned_warehouse, 5);
    assert!(!gem_model.bound);
    assert!(!gem_model.source_maps.is_empty());

    let choice_box = data.items.resolve("box_minor_artifact_choice").unwrap();
    let box_model = build_item_tooltip_model(choice_box, Some(&snap), &data, None, None, None);
    assert!(box_model.domain_lines.iter().any(|l| l.contains("自选宝匣")));
}

#[test]
fn chat_item_link_parser_validates_tokens_and_blocks_xss_injection() {
    let data = GameData::load_embedded().expect("game-data");
    let token = format_chat_item_link("item", Grade::Yi, "gem_chiyang_lv07", "七级赤阳宝石");
    assert_eq!(token, "[[item:Yi:gem_chiyang_lv07:七级赤阳宝石]]");

    let msg = format!("刚开出 {token} 欢迎交易！非法注入 [[item:Yi:<script>:xss]] [[bad:Jia:gem_chiyang_lv07:名称]]");
    let segs = parse_chat_item_links(&msg);
    let links: Vec<_> = segs
        .iter()
        .filter_map(|s| match s {
            ChatMessageSegment::Link(l) => Some(l),
            ChatMessageSegment::Plain(_) => None,
        })
        .collect();
    assert_eq!(links.len(), 1, "only the 1 whitelisted link must parse, malicious tokens stay plain text");
    assert_eq!(links[0].id, "gem_chiyang_lv07");
    assert_eq!(links[0].grade, Grade::Yi);

    let insp = resolve_link_to_inspect(links[0], &data).expect("resolve to canonical inspect");
    assert_eq!(insp.item_def_id, "gem_chiyang_lv07");
    assert_eq!(insp.grade_override, Some(Grade::Yi));
}

#[test]
fn xianitem_ui_host_renders_bag_tooltip_modal_and_chat_links_on_real_gpu() {
    let data = GameData::load_embedded().expect("game-data");
    let catalog = AssetCatalog::load_embedded().expect("asset-catalog");
    let renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut offscreen = EguiOffscreenRenderer::new(&renderer);
    let mut host = EguiHostState::new();
    let snap = sample_char();

    let mut ui_state = XianItemUiState::new();
    ui_state.open_tab("bag");
    assert!(ui_state.open_inspect_from_token_or_id(
        "[[item:Yi:gem_chiyang_lv07:七级赤阳宝石]]",
        &data
    ));
    ui_state.apply_server_msg(&ServerMsg::InventoryFeedback {
        summary: "已自动整理乾坤百宝袋".into(),
        inventory: snap.inventory.clone(),
    });
    ui_state.apply_server_msg(&ServerMsg::MarketListings {
        listings: vec![MarketListingView {
            listing_id: 42,
            seller_char_id: 3,
            seller_name: "百宝掌柜".into(),
            price_silver: 12_000,
            grade: Grade::Yi,
            category: "gem".into(),
            sub_category: "gem_patk".into(),
            item_def_id: "gem_chiyang_lv07".into(),
            item: MarketItemPayload::Stack {
                item_def_id: "gem_chiyang_lv07".into(),
                count: 2,
            },
        }],
    });

    let chat_line = "世界频道：出售 [[item:Yi:gem_chiyang_lv07:七级赤阳宝石]] 急出！";
    // Frame 0 sizing pass + Frame 1 full GPU render pass
    for step in 0..2 {
        let full_output = host.run_frame(1280, 720, 1.0 + step as f64 * 0.1, |ui, _, _| {
            ui_state.paint_all(ui.ctx(), Some(&snap), &data, Some(&catalog));
            egui::Window::new("聊天栏").show(ui.ctx(), |ui| {
                let _ = render_chat_line_with_links(ui, chat_line, &data);
            });
        });
        let frame = offscreen
            .render_frame(&renderer, &host.ctx, 1280, 720, [0.02, 0.03, 0.06, 1.0], full_output)
            .expect("offscreen gpu render");
        if step == 1 {
            assert!(frame.stats.painted_primitives > 0);
            assert!(
                frame.non_bg_pixels > 25_000,
                "expected visible Bag + Tooltip Modal + Chat Link pixels, got {}",
                frame.non_bg_pixels
            );
        }
    }
    assert!(ui_state.has_visible_window());
    assert_eq!(ui_state.last_feedback.as_deref(), Some("已自动整理乾坤百宝袋"));
    assert_eq!(ui_state.market_listings.len(), 1);
}
