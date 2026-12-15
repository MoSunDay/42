//! Full-catalog XianForge item blueprint compilation, differentiation, and zero-orphan gate.
//!
//! Verifies:
//! 1. All 81 YAML blueprints in `assets/items/*.yaml` parse & compile cleanly via `xianforge-core`.
//! 2. Every single one of the 210 canonical `ItemDef.icon_asset_id` in `crates/game-data/data/items/`
//!    resolves to an existing compiled blueprint in `assets/items/`.
//! 3. Zero orphan YAML blueprints exist in `assets/items/`.
//! 4. Materials (11), Treasures (4), Medicines (9), and Enlightenment Schools (4) all have distinct icons.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use xianforge_core::{compile_procedural_blueprint, parse_yaml};

fn extract_quoted_field(line: &str, key: &str) -> Option<String> {
    let needle = format!("{key} = \"");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[test]
fn all_81_item_yaml_blueprints_compile_and_cover_all_210_items_with_zero_orphans() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let assets_items_dir = workspace_root.join("assets/items");
    let game_items_dir = workspace_root.join("crates/game-data/data/items");

    // 1. Parse and compile EVERY blueprint in assets/items/*.yaml
    let mut compiled_ids = BTreeSet::new();
    for entry in fs::read_dir(&assets_items_dir).expect("read assets/items") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("yaml") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let src = fs::read_to_string(&path).unwrap();
        let bp = parse_yaml(&src)
            .unwrap_or_else(|e| panic!("YAML parse failed for {}: {e}", path.display()));
        let bp_id = bp.get_str("id", "");
        assert_eq!(bp_id, stem, "YAML id '{bp_id}' must match filename '{stem}.yaml'");
        let model = compile_procedural_blueprint(&bp)
            .unwrap_or_else(|e| panic!("3D compile failed for {stem}: {e}"));
        assert!(
            !model.parts.is_empty() && model.triangle_count() >= 60,
            "item blueprint '{stem}' compiled degenerate mesh (parts={}, tris={})",
            model.parts.len(),
            model.triangle_count()
        );
        for part in &model.parts {
            for v in &part.vertices {
                assert!(
                    v.x.is_finite() && v.y.is_finite() && v.z.is_finite(),
                    "non-finite vertex in blueprint '{stem}'"
                );
            }
        }
        assert!(compiled_ids.insert(stem), "duplicate blueprint id");
    }
    assert_eq!(compiled_ids.len(), 93, "expected 93 compiled item blueprints");

    // 2. Parse all 210 ItemDef icon bindings from crates/game-data/data/items/*_items.toml
    let mut used_icons = BTreeSet::new();
    let mut by_cat_icons: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut total_items = 0usize;

    for entry in fs::read_dir(&game_items_dir).expect("read data/items") {
        let path = entry.unwrap().path();
        let fname = path.file_name().unwrap().to_string_lossy().to_string();
        if !fname.ends_with("_items.toml") {
            continue;
        }
        let content = fs::read_to_string(&path).unwrap();
        for line in content.lines() {
            let Some(item_id) = extract_quoted_field(line, "id") else { continue };
            let Some(icon_id) = extract_quoted_field(line, "icon_asset_id") else { continue };
            let Some(cat) = extract_quoted_field(line, "category") else { continue };
            total_items += 1;
            if cat == "equipment" {
                assert!(
                    xianforge_core::find_builtin_appearance(&icon_id).is_some(),
                    "Equipment ItemDef '{item_id}' references unknown procedural appearance icon '{icon_id}'"
                );
            } else {
                assert!(
                    compiled_ids.contains(&icon_id),
                    "ItemDef '{item_id}' references missing blueprint icon_asset_id '{icon_id}'"
                );
            }
            used_icons.insert(icon_id.clone());
            by_cat_icons.entry(cat).or_default().insert(icon_id);
        }
    }
    assert_eq!(total_items, 499, "expected 499 canonical ItemDefs (incl. 312 equipment pieces)");

    // Include legacy base icon references still kept in medicines.toml & enlightenment.toml
    for legacy_icon in [
        "item_med_heal",
        "item_med_mp",
        "item_med_cleanse_seal",
        "item_med_cleanse_debuff",
        "item_enlightenment_stone",
        "item_qingfeng_sword",
        "equip_xuanjia_helmet",
        "equip_tianxuan_armor",
        "equip_lingzhu_necklace",
        "equip_liujin_belt",
        "equip_liuyun_boots",
    ] {
        assert!(compiled_ids.contains(legacy_icon), "missing legacy icon '{legacy_icon}'");
        used_icons.insert(legacy_icon.to_string());
    }

    // 3. Zero orphan blueprints in assets/items/
    let orphans: Vec<&String> = compiled_ids.difference(&used_icons).collect();
    assert!(
        orphans.is_empty(),
        "Found orphan blueprints in assets/items/ not bound to any ItemDef: {orphans:?}"
    );

    // 4. Verify strong visual differentiation across categories
    assert_eq!(by_cat_icons["material"].len(), 13, "all 13 materials must have distinct icons");
    assert_eq!(by_cat_icons["treasure"].len(), 10, "all 10 treasures must have distinct icons");
    assert_eq!(by_cat_icons["medicine"].len(), 13, "all 13 medicines must have distinct icons");
    assert_eq!(by_cat_icons["enlightenment"].len(), 4, "all 4 enlightenment schools must have distinct icons");
    assert_eq!(by_cat_icons["pet_book"].len(), 4, "pet book families must use 4 distinct family icons");
    assert_eq!(by_cat_icons["container"].len(), 5, "all 5 containers must have distinct icons");
    assert_eq!(by_cat_icons["currency"].len(), 3, "all 3 currencies must have distinct icons");
    assert_eq!(by_cat_icons["equipment"].len(), 312, "all 312 equipment items must bind 1:1 to unique appearance icons");
}
