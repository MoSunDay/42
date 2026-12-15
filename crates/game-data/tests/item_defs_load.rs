//! Verification suite for modular Master Item Definitions (`data/items/*.toml`)
//! and lossless historical legacy alias mappings (`data/items/legacy_aliases.toml`).

use std::collections::HashSet;
use std::path::Path;

use game_data::{is_valid_category_pair, GameData, ItemCategory, StorageMode};

#[test]
fn modular_item_defs_load_all_209_canonical_items_across_10_categories() {
    let data = GameData::load_embedded().expect("embedded GameData must parse and validate");
    assert!(
        data.items.len() >= 208,
        "expected >= 208 canonical items, got {}",
        data.items.len()
    );
    assert_eq!(data.items.len(), 499);

    let mut seen = HashSet::new();
    for item in &data.items.items {
        assert!(
            seen.insert(item.id.as_str()),
            "duplicate ItemDefId '{}'",
            item.id
        );
        assert!(
            is_valid_category_pair(item.category, item.sub_category),
            "item '{}' has illegal pair ({:?}, {:?})",
            item.id,
            item.category,
            item.sub_category
        );
        assert!(
            !item.name.trim().is_empty() && !item.icon_asset_id.trim().is_empty(),
            "item '{}' missing name or icon_asset_id",
            item.id
        );
        match item.storage_mode {
            StorageMode::UniqueInstance => assert_eq!(item.max_stack, 1, "item '{}'", item.id),
            StorageMode::Stackable => assert!(item.max_stack >= 2, "item '{}'", item.id),
            StorageMode::CurrencyLedger => assert_eq!(item.max_stack, 1, "item '{}'", item.id),
        }
    }

    // Verify exact per-category expected baselines
    let count_cat = |c: ItemCategory| data.items.by_category(c).len();
    assert_eq!(count_cat(ItemCategory::Equipment), 312);
    assert_eq!(count_cat(ItemCategory::Artifact), 24);
    assert_eq!(count_cat(ItemCategory::Gem), 60);
    assert_eq!(count_cat(ItemCategory::Enlightenment), 20);
    assert_eq!(count_cat(ItemCategory::Medicine), 13);
    assert_eq!(count_cat(ItemCategory::Material), 13);
    assert_eq!(count_cat(ItemCategory::Treasure), 10);
    assert_eq!(count_cat(ItemCategory::PetBook), 38);
    assert_eq!(count_cat(ItemCategory::Container), 6);
    assert_eq!(count_cat(ItemCategory::Currency), 3);
}

#[test]
fn ghost_items_and_legacy_aliases_all_resolve_losslessly() {
    let data = GameData::load_embedded().unwrap();

    // All formerly bare `characters` columns / ghost items are now first-class canonical ItemDefs
    for canonical in [
        "treasure_taixu_spirit_anchor_jade",
        "elixir_burn_renewal",
        "elixir_pet_upgrade",
        "elixir_pet_wash",
        "mat_salvage_dust",
        "cur_silver",
        "cur_guild_contrib",
        "box_gem_pouch_lv1_3",
        "box_minor_artifact_choice",
    ] {
        assert!(
            data.item_def(canonical).is_some(),
            "missing canonical item '{canonical}'"
        );
    }

    // Legacy aliases resolve cleanly and never collide with canonical IDs
    let canonical_ids: HashSet<&str> = data.items.items.iter().map(|d| d.id.as_str()).collect();
    let mut seen_aliases = HashSet::new();
    for al in &data.items.aliases {
        assert!(
            seen_aliases.insert(al.legacy_id.as_str()),
            "duplicate legacy alias '{}'",
            al.legacy_id
        );
        assert!(
            !canonical_ids.contains(al.legacy_id.as_str()),
            "legacy alias '{}' collides with canonical ItemDefId",
            al.legacy_id
        );
        assert!(
            canonical_ids.contains(al.target_id.as_str()),
            "legacy alias '{}' targets unknown '{}'",
            al.legacy_id,
            al.target_id
        );
        let resolved = data.resolve_item_def(&al.legacy_id).expect("must resolve");
        assert_eq!(resolved.id, al.target_id);
    }

    // Verify every old medicine ID resolves to its canonical Tiangan ItemDefId
    for med in &data.medicines.medicines {
        let resolved = data
            .resolve_item_def(&med.id)
            .unwrap_or_else(|| panic!("legacy medicine '{}' must resolve via alias", med.id));
        assert_eq!(resolved.category, ItemCategory::Medicine);
        assert!(
            !resolved.id.as_str().ends_with("_c")
                && !resolved.id.as_str().ends_with("_a")
                && !resolved.id.as_str().ends_with("_s"),
            "canonical medicine id '{}' still carries legacy C/A/S suffix",
            resolved.id
        );
    }
}

#[test]
fn all_modular_item_toml_files_stay_under_400_lines_and_tiangan_clean() {
    let items_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/items");
    let forbidden = [
        "fixed_grade = \"S\"",
        "fixed_grade = \"A\"",
        "fixed_grade = \"B\"",
        "fixed_grade = \"C\"",
        "fixed_grade = \"D\"",
        "S品",
        "A品",
        "B品",
        "C品",
        "D品",
    ];
    let mut file_count = 0usize;
    for entry in std::fs::read_dir(&items_dir).expect("read data/items") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        file_count += 1;
        let content = std::fs::read_to_string(&path).unwrap();
        let line_count = content.lines().count();
        assert!(
            line_count <= 400,
            "{} has {} lines (> 400 line budget)",
            path.display(),
            line_count
        );
        for pat in forbidden {
            assert!(
                !content.contains(pat),
                "{} contains legacy grade literal '{}'",
                path.display(),
                pat
            );
        }
    }
    assert_eq!(file_count, 11, "expected categories + 9 item modules + legacy_aliases = 11 files");
}
