//! Automated & visual verification for TODO #15:
//! - Market five-tier filtering (`All Bing+`, `Bing`, `Yi`, `Jia`) & 6-style appearance filtering
//! - Pre-purchase 3D Try-On composition (non-mutating overlay onto buyer's real loadout + solo plain-body mode)
//! - Pure-Rust full-body 3D turntable RGBA8 preview renderer (shared by WASM `render_paperdoll_tryon_rgba`)
//!   + native `egui` rendering smoke test!

use std::path::PathBuf;

use game_client::{
    render_paperdoll_tryon_preview, render_social_egui_frame, AssetCatalog, MarketGradeFilter,
    SocialPanelState, SocialTab,
};
use game_data::{ClassId, EquipSlot, GameData, Grade};
use shared_proto::{
    CharSnapshot, CombatStats, EquipSnapshot, MarketItemPayload, MarketListingView,
};

fn make_eq(id: u64, slot: EquipSlot, app_id: &str, grade: Grade, equipped: bool, burn: bool) -> EquipSnapshot {
    EquipSnapshot {
        item_id: id,
        item_def_id: String::new(),
        slot,
        grade,
        name: app_id.into(),
        appearance_id: app_id.into(),
        identified: true,
        primary_value: 150,
        secondary_value: 260,
        affixes: Vec::new(),
        gem_kind: None,
        gem_level: 0,
        potential_active: false,
        activated_war_epoch: None,
        extension_charges: 0,
        burn_active: burn,
        burn_war_epoch: if burn { Some(1) } else { None },
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment: None,
        tradable: grade.is_tradable(),
        equipped,
        container: if equipped {
            shared_proto::ItemContainer::Equipped
        } else {
            shared_proto::ItemContainer::Bag
        },
        crafter_name: None,
        crafter_badge: None,
        guaranteed_min_grade: None,
    }
}

fn mock_buyer(equips: Vec<EquipSnapshot>) -> CharSnapshot {
    CharSnapshot {
        char_id: 77,
        name: "坊市鉴宝客".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: Default::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 6,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 8,
        silver: 500_000,
        guild_id: None,
        guild_name: None,
        equipment: equips,
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 0,
        pet_skill_books: Vec::new(),
        inventory: Default::default(),
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

#[test]
fn market_five_tier_style_filter_and_non_mutating_3d_tryon_preview() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut panel = SocialPanelState::new(data);
    panel.active_tab = SocialTab::MarketAPlus;

    let buyer_initial_equips = vec![
        make_eq(1, EquipSlot::Armor, "app_armor_qingyun_robe", Grade::Bing, true, false),
        make_eq(2, EquipSlot::Weapon, "app_weapon_qingfeng_sword", Grade::Yi, true, false),
    ];
    panel.char_snap = Some(mock_buyer(buyer_initial_equips.clone()));

    panel.market_listings = vec![
        MarketListingView {
            listing_id: 101,
            seller_char_id: 88,
            seller_name: "玄铁匠师".into(),
            grade: Grade::Bing,
            price_silver: 12_000,
            item_def_id: String::new(),
            category: "equipment".into(),
            sub_category: "helmet".into(),
            item: MarketItemPayload::Equipment(make_eq(
                501,
                EquipSlot::Helmet,
                "app_helmet_xuantie_helm",
                Grade::Bing,
                false,
                false,
            )),
        },
        MarketListingView {
            listing_id: 102,
            seller_char_id: 89,
            seller_name: "赤焰宗主".into(),
            grade: Grade::Jia,
            price_silver: 88_000,
            item_def_id: String::new(),
            category: "equipment".into(),
            sub_category: "armor".into(),
            item: MarketItemPayload::Equipment(make_eq(
                502,
                EquipSlot::Armor,
                "app_armor_chiyan_raiment",
                Grade::Jia,
                false,
                true,
            )),
        },
        MarketListingView {
            listing_id: 103,
            seller_char_id: 90,
            seller_name: "昆仑仙子".into(),
            grade: Grade::Yi,
            price_silver: 42_000,
            item_def_id: String::new(),
            category: "equipment".into(),
            sub_category: "necklace".into(),
            item: MarketItemPayload::Equipment(make_eq(
                503,
                EquipSlot::Necklace,
                "app_neck_bingxue_shawl",
                Grade::Yi,
                false,
                false,
            )),
        },
    ];

    // 1. Five-tier filter verification (All Bing+ / Bing / Yi / Jia)
    panel.market_grade_filter = MarketGradeFilter::AllAPlus;
    assert_eq!(panel.market_listing_cards().len(), 3);
    panel.market_grade_filter = MarketGradeFilter::GradeBing;
    assert_eq!(panel.market_listing_cards().len(), 1);
    assert_eq!(panel.market_listing_cards()[0].listing_id, 101);
    panel.market_grade_filter = MarketGradeFilter::GradeA;
    assert_eq!(panel.market_listing_cards()[0].listing_id, 103);
    panel.market_grade_filter = MarketGradeFilter::GradeS;
    assert_eq!(panel.market_listing_cards()[0].listing_id, 102);

    // 2. Style filter verification (`chiyan` matches only listing #102)
    panel.market_grade_filter = MarketGradeFilter::AllAPlus;
    panel.market_style_filter = Some("chiyan".into());
    let styled = panel.market_listing_cards();
    assert_eq!(styled.len(), 1);
    assert_eq!(styled[0].listing_id, 102);
    assert_eq!(styled[0].style_tag.as_deref(), Some("chiyan"));
    panel.market_style_filter = None;

    // 3. Start pre-purchase 3D Try-On overlay on Jia+Burn Chiyan Armor (#102)
    let preview = panel
        .start_market_tryon(102, false)
        .expect("start tryon")
        .clone();
    assert_eq!(preview.composed_appearances.len(), 2);
    assert!(preview.paperdoll_key.contains("app_armor_chiyan_raiment:Jia:B"));
    assert!(preview.paperdoll_key.contains("app_weapon_qingfeng_sword:Yi"));
    // Real buyer loadout MUST remain completely untouched!
    assert_eq!(panel.char_snap.as_ref().unwrap().equipment, buyer_initial_equips);

    // 4. Solo plain-body try-on shows ONLY the listing over `素白中衣`
    let solo = panel
        .start_market_tryon(102, true)
        .expect("start solo tryon")
        .clone();
    assert_eq!(solo.composed_appearances.len(), 1);
    assert!(!solo.paperdoll_key.contains("app_weapon_qingfeng_sword"));

    // 5. Render full-body 3D turntable RGBA8 previews (Before vs Try-On Front vs Try-On Back)
    let cur_apps = shared_proto::extract_equipped_appearances(&buyer_initial_equips);
    let img_cur = render_paperdoll_tryon_preview(&catalog, "hero_jianxiake", &cur_apps, 16.0, 220, 280)
        .expect("render current");
    let img_try_front = render_paperdoll_tryon_preview(
        &catalog,
        "hero_jianxiake",
        &preview.composed_appearances,
        16.0,
        220,
        280,
    )
    .expect("render tryon front");
    let img_try_back = render_paperdoll_tryon_preview(
        &catalog,
        "hero_jianxiake",
        &preview.composed_appearances,
        196.0,
        220,
        280,
    )
    .expect("render tryon back");

    let diff_count = |a: &[u8], b: &[u8]| -> usize {
        a.as_chunks::<4>().0.iter()
            .zip(b.as_chunks::<4>().0.iter())
            .filter(|(p, q)| {
                (p[0] as i32 - q[0] as i32).abs()
                    + (p[1] as i32 - q[1] as i32).abs()
                    + (p[2] as i32 - q[2] as i32).abs()
                    > 30
            })
            .count()
    };
    let diff_tryon = diff_count(&img_cur.data, &img_try_front.data);
    let diff_turn = diff_count(&img_try_front.data, &img_try_back.data);
    assert!(diff_tryon > 1_500, "try-on must visibly swap buyer outfit pixels, got {diff_tryon}");
    assert!(diff_turn > 1_500, "180-deg turntable rotation must visibly change view, got {diff_turn}");

    // Export 3-panel contact sheet (Current | Try-On Front | Try-On Back) for visual QA
    if let Ok(out_path) = std::env::var("XIANEQUIP_TODO15_PPM") {
        let w = 220usize;
        let h = 280usize;
        let mut ppm = format!("P6\n{} {}\n255\n", w * 3, h).into_bytes();
        for y in 0..h {
            for panel_img in [&img_cur, &img_try_front, &img_try_back] {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    ppm.extend_from_slice(&panel_img.data[i..i + 3]);
                }
            }
        }
        std::fs::write(PathBuf::from(out_path), ppm).expect("save TODO #15 tryon PPM");
    }

    // 6. Smoke-test native egui market rendering with active try-on card!
    let ctx = egui::Context::default();
    let mut out = Vec::new();
    assert!(render_social_egui_frame(&ctx, &mut panel, &mut out) > 0);
}
