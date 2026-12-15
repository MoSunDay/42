//! Comprehensive O(1) index & 14-case negative fault-injection test suite for `ItemCatalog`
//! and `validate_item_catalog` bidirectional cross-table referential integrity gate.

use game_data::{
    validate_game_data, BindPolicy, EnlightenmentSchool, GameData, GemKind, Grade, ItemCategory,
    ItemDefId, ItemDomainRef, ItemLegacyAlias, ItemSubCategory, StorageMode, TomlBundle,
    TradePolicy,
};

fn base_unchecked() -> GameData {
    GameData::parse_unchecked(TomlBundle::embedded()).expect("embedded bundle must parse")
}

#[test]
fn item_catalog_o1_indices_cover_all_dimensions_and_reverse_domain_lookups() {
    let data = GameData::load_embedded().expect("embedded GameData must validate cleanly");
    let cat = &data.items;
    assert_eq!(cat.len(), 499);
    assert!(!cat.is_empty());

    // Direct & alias lookups
    assert_eq!(
        cat.canonical_id("med_heal_c").map(|id| id.as_str()),
        Some("med_heal_qingyuan_ding")
    );
    assert_eq!(
        cat.canonical_id("taixu_spirit_anchor_jade").map(|id| id.as_str()),
        Some("treasure_taixu_spirit_anchor_jade")
    );
    assert_eq!(
        cat.canonical_id("app_armor_qingyun_robe").map(|id| id.as_str()),
        Some("eq_armor_qingyun_robe")
    );

    // Category / sub-category sorted queries
    let weapons = cat.by_sub_category(ItemSubCategory::Weapon);
    assert_eq!(weapons.len(), 52);
    assert!(weapons.windows(2).all(|w| w[0].sort_order <= w[1].sort_order));

    // Source map & activity codex queries
    assert!(!cat.by_source_map("M10").is_empty());
    assert!(cat
        .by_source_map("M10")
        .iter()
        .any(|d| d.id == "treasure_taixu_spirit_anchor_jade"));
    assert!(cat
        .by_source_activity("hexagram_trials")
        .iter()
        .any(|d| d.id == "elixir_burn_renewal"));

    // All 7 domain reverse indices return exact matches
    assert_eq!(
        cat.for_equipment_appearance("app_weapon_qingfeng_sword")
            .unwrap()
            .id,
        "eq_weapon_qingfeng_sword"
    );
    assert_eq!(cat.for_artifact("art_taiqing_vase").unwrap().id, "art_taiqing_vase");
    assert_eq!(cat.for_gem(GemKind::Chiyang, 7).unwrap().id, "gem_chiyang_lv07");
    assert_eq!(
        cat.for_enlightenment_stone(EnlightenmentSchool::Yanyang, Grade::Jia)
            .unwrap()
            .id,
        "stone_enlighten_yanyang_jia"
    );
    assert_eq!(
        cat.for_medicine("med_revive_s").unwrap().id,
        "med_revive_taichu_jia"
    );
    assert_eq!(
        cat.for_crafting_material("mat_qingqiu_spirit_wood")
            .unwrap()
            .id,
        "mat_qingqiu_spirit_wood"
    );
    assert_eq!(
        cat.for_pet_book_skill("p_phys_crit_low").unwrap().id,
        "book_pet_p_phys_crit_low"
    );
    assert_eq!(cat.all_sorted().len(), 499);
}

#[test]
fn validator_rejects_14_distinct_item_catalog_fault_injections() {
    // 1. Duplicate canonical ItemDefId
    let mut d = base_unchecked();
    let dup = d.items.items[0].clone();
    d.items.items.push(dup);
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Duplicate canonical ItemDefId")));

    // 2. Legacy alias colliding with canonical ItemDefId
    let mut d = base_unchecked();
    d.items.aliases.push(ItemLegacyAlias {
        legacy_id: "elixir_burn_renewal".into(),
        target_id: ItemDefId::parse("cur_silver").unwrap(),
        note: "collision".into(),
    });
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("collides with canonical ItemDefId")));

    // 3. Legacy alias targeting non-existent ItemDefId
    let mut d = base_unchecked();
    d.items.aliases.push(ItemLegacyAlias {
        legacy_id: "ghost_old_key".into(),
        target_id: ItemDefId::parse("nonexistent_target_item").unwrap(),
        note: "dangling".into(),
    });
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("targets unknown ItemDefId")));

    // 4. Illegal (category, sub_category) pair on an item
    let mut d = base_unchecked();
    d.items.items[0].category = ItemCategory::Medicine;
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("mismatched category pair")));

    // 5. UniqueInstance with max_stack != 1
    let mut d = base_unchecked();
    let eq = d
        .items
        .items
        .iter_mut()
        .find(|i| i.storage_mode == StorageMode::UniqueInstance)
        .unwrap();
    eq.max_stack = 10;
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("must have max_stack == 1")));

    // 6. Stackable with max_stack < 2
    let mut d = base_unchecked();
    let st = d
        .items
        .items
        .iter_mut()
        .find(|i| i.storage_mode == StorageMode::Stackable)
        .unwrap();
    st.max_stack = 1;
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("must have max_stack >= 2")));

    // 7. Unknown source_maps reference
    let mut d = base_unchecked();
    d.items.items[0].source_maps.push("M99".into());
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("unknown source map 'M99'")));

    // 8. Unknown source_activities reference
    let mut d = base_unchecked();
    d.items.items[0].source_activities.push("fake_activity".into());
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("unknown source activity 'fake_activity'")));

    // 9. Reverse closure violation: missing equipment appearance coverage
    let mut d = base_unchecked();
    d.items
        .items
        .retain(|i| i.id != "eq_armor_qingyun_robe");
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("app_armor_qingyun_robe") && e.message.contains("missing master ItemDef")));

    // 10. Forward dangling FK: unknown artifact_id
    let mut d = base_unchecked();
    let art = d
        .items
        .items
        .iter_mut()
        .find(|i| matches!(i.domain_ref, ItemDomainRef::Artifact { .. }))
        .unwrap();
    art.domain_ref = ItemDomainRef::Artifact {
        artifact_id: "art_nonexistent".into(),
    };
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("unknown artifact_id 'art_nonexistent'")));

    // 11. Reverse closure violation: missing gem level
    let mut d = base_unchecked();
    d.items.items.retain(|i| i.id != "gem_chiyang_lv07");
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Gem (Chiyang, lv 7) missing master ItemDef")));

    // 12. Medicine grade mismatch against medicines.toml
    let mut d = base_unchecked();
    let med = d
        .items
        .items
        .iter_mut()
        .find(|i| i.id == "med_heal_qingyuan_ding")
        .unwrap();
    med.fixed_grade = Some(Grade::Jia);
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("mismatches medicines.toml")));

    // 13. Bing+ trade redline violation: Ding item marked AlwaysTradable + AlwaysBound marked Unbound
    let mut d = base_unchecked();
    let dust = d
        .items
        .items
        .iter_mut()
        .find(|i| i.id == "mat_salvage_dust")
        .unwrap();
    dust.trade_policy = TradePolicy::AlwaysTradable;
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("violates Bing+ trade redline")));

    let mut d_bound = base_unchecked();
    let dust2 = d_bound
        .items
        .items
        .iter_mut()
        .find(|i| i.id == "mat_salvage_dust")
        .unwrap();
    dust2.bind_policy = BindPolicy::Unbound;
    let errs_bound = validate_game_data(&d_bound).unwrap_err();
    assert!(errs_bound
        .iter()
        .any(|e| e.message.contains("AlwaysBound") && e.message.contains("BindPolicy::Unbound")));

    // 14. Reverse closure violation: missing pet skill book coverage
    let mut d = base_unchecked();
    d.items
        .items
        .retain(|i| i.id != "book_pet_p_phys_crit_low");
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Pet skill book for 'p_phys_crit_low' missing master ItemDef")));
}
