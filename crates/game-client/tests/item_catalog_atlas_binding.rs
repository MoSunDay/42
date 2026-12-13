//! Integration tests for XianItem embedded blueprint mounting (`ITEM_BLUEPRINTS`),
//! 210-item `ItemCatalog` <-> `AssetCatalog` closure, and procedural icon badge compositing
//! (Tiangan 5-tier frame + Gem Lv1~10 corner badge + Bound padlock seal).

use game_client::{
    composite_item_icon_badges, derive_item_icon_badges, render_procedural_icon, AssetCatalog,
    BlueprintBundle, ItemIconBadgeSpec, ProceduralAtlas, ITEM_BLUEPRINTS,
};
use game_data::{GameData, Grade};

#[test]
fn embedded_item_blueprints_cover_100_percent_of_master_item_catalog() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded AssetCatalog");

    assert_eq!(ITEM_BLUEPRINTS.len(), 81, "expected all 81 assets/items/*.yaml mounted");
    let report = catalog
        .validate_against_game_data(&data)
        .unwrap_or_else(|e| panic!("Catalog validation failed:\n{}", e.join("\n")));

    assert_eq!(report.items_catalog_verified, 210);
    assert!(
        report.distinct_item_blueprints >= 75,
        "expected >= 75 distinct item icon blueprints bound, got {}",
        report.distinct_item_blueprints
    );

    // Every single embedded item blueprint must stay within budget:
    // 1:1 icon binding < 0.6 KiB, shared 1:N icon binding (multiple ItemDefIds) < 0.75 KiB.
    for bp in ITEM_BLUEPRINTS {
        let bound_cnt = data
            .items
            .items
            .iter()
            .filter(|d| d.icon_asset_id == bp.id)
            .count();
        let limit = if bound_cnt > 1 { 768 } else { 614 };
        assert!(
            bp.source.len() <= limit,
            "Item blueprint '{}' exceeded {limit} B (bound={bound_cnt}): {} bytes",
            bp.id,
            bp.source.len()
        );
        let m = catalog
            .compile_visual(bp.id)
            .unwrap_or_else(|e| panic!("compile item blueprint '{}' failed: {e}", bp.id));
        assert!(m.vertex_count() > 50, "'{}' too few vertices", bp.id);
        assert!(m.triangle_count() > 50, "'{}' too few triangles", bp.id);
    }

    // BlueprintBundle must include all 81 item blueprints
    let bundle = BlueprintBundle::build_from_embedded();
    for bp in ITEM_BLUEPRINTS {
        assert!(
            bundle.visuals.contains_key(bp.id),
            "BlueprintBundle missing embedded item blueprint '{}'",
            bp.id
        );
    }
}

#[test]
fn item_icon_overlay_renders_gem_level_badges_and_bound_lock_seal() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded AssetCatalog");
    let mut atlas = ProceduralAtlas::new(1024, 1024);

    // 1. Safe Lv1 bound gem vs Potential Lv10 tradable gem must differ visually in badge regions
    let gem_lv1 = data.items.get("gem_chiyang_lv01").expect("gem_chiyang_lv01");
    let gem_lv10 = data.items.get("gem_chiyang_lv10").expect("gem_chiyang_lv10");
    assert_eq!(
        derive_item_icon_badges(gem_lv1, None),
        ItemIconBadgeSpec {
            gem_level: Some(1),
            bound: true
        }
    );
    assert_eq!(
        derive_item_icon_badges(gem_lv10, None),
        ItemIconBadgeSpec {
            gem_level: Some(10),
            bound: false
        }
    );

    let r1 = atlas
        .get_or_render_item_icon(&catalog, &data, "gem_chiyang_lv01", None, false, None, 64)
        .expect("render lv1 gem");
    let r10 = atlas
        .get_or_render_item_icon(&catalog, &data, "gem_chiyang_lv10", None, true, None, 64)
        .expect("render lv10 gem");
    let p1 = atlas.extract_region_rgba(r1);
    let p10 = atlas.extract_region_rgba(r10);
    assert_eq!(p1.len(), 64 * 64 * 4);
    assert_ne!(p1, p10, "Lv1 bound gem icon must visually differ from Lv10 ignited gem icon");

    // 2. Direct pixel verification: compositing gem badge & bound lock modifies top-right & bottom-left
    let model = catalog.compile_visual_with_grade("gem_chiyang", Grade::Jia).unwrap();
    let base = render_procedural_icon(&model, Grade::Jia, false, 64);
    let mut with_badges = base.clone();
    composite_item_icon_badges(
        &mut with_badges,
        ItemIconBadgeSpec {
            gem_level: Some(9),
            bound: true,
        },
    );
    assert_ne!(base.data, with_badges.data, "badges must visibly composite onto icon");

    // Top-right corner (gem level pill) & bottom-left corner (bound lock) must both change
    let mut top_right_changed = 0usize;
    let mut bot_left_changed = 0usize;
    for y in 4..18 {
        for x in 40..60 {
            if base.get_pixel(x, y) != with_badges.get_pixel(x, y) {
                top_right_changed += 1;
            }
        }
    }
    for y in 46..60 {
        for x in 4..18 {
            if base.get_pixel(x, y) != with_badges.get_pixel(x, y) {
                bot_left_changed += 1;
            }
        }
    }
    assert!(top_right_changed >= 40, "expected visible gem badge pixels in top-right, got {top_right_changed}");
    assert!(bot_left_changed >= 40, "expected visible bound lock pixels in bottom-left, got {bot_left_changed}");

    // 3. Legacy alias resolution works seamlessly through get_or_render_item_icon
    let r_alias = atlas
        .get_or_render_item_icon(&catalog, &data, "med_heal_c", None, false, None, 64)
        .expect("legacy alias medicine render");
    assert_eq!(r_alias.width, 64);
}
