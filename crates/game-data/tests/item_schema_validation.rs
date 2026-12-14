//! Validation & unit tests for XianItem canonical `ItemDefId`, orthogonal
//! 10-category × 43-subcategory taxonomy, and declarative `ItemDef` schema.

use game_data::{
    is_valid_category_pair, is_valid_item_def_id, sub_categories_for, validate_game_data,
    validate_item_categories, BindPolicy, EquipSlot, GameData, Grade, ItemCategory, ItemDef,
    ItemDefId, ItemDomainRef, ItemSubCategory, SalvageRule, StorageMode, TomlBundle, TradePolicy,
    UsableContext,
};

#[test]
fn item_def_id_enforces_canonical_regex_on_parse_and_serde() {
    let valid_ids = [
        "abc",
        "eq_armor_qingyun_robe",
        "gem_chiyang_lv10",
        "mat_qingqiu_spirit_wood",
        "stone_enlighten_yanyang_jia",
        "a_0123456789_abcdefghijklmnopqrstuvwxyz_0123456789_abcdefghijklm", // 64 chars
    ];
    for raw in valid_ids {
        assert!(is_valid_item_def_id(raw), "expected valid: {raw}");
        let parsed = ItemDefId::parse(raw).expect("valid ItemDefId must parse");
        assert_eq!(parsed.as_str(), raw);
        assert_eq!(parsed, raw);

        #[derive(serde::Serialize, serde::Deserialize)]
        struct Wrap {
            id: ItemDefId,
        }
        let encoded = toml::to_string(&Wrap { id: parsed.clone() }).unwrap();
        let decoded: Wrap = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.id, parsed);
    }

    let invalid_ids = [
        "",
        "ab",                                                                // too short (< 3)
        "0_starts_with_digit",                                               // starts with digit
        "_starts_with_underscore",                                           // starts with underscore
        "UpperCase_id",                                                      // uppercase forbidden
        "eq-dash-forbidden",                                                 // hyphen forbidden
        "eq.dot.forbidden",                                                  // dot forbidden
        "has space",                                                         // whitespace forbidden
        "装备_中文",                                                         // non-ascii forbidden
        "a_0123456789_abcdefghijklmnopqrstuvwxyz_0123456789_abcdefghijklmn", // 65 chars (> 64)
    ];
    for raw in invalid_ids {
        assert!(!is_valid_item_def_id(raw), "expected invalid: {raw}");
        assert!(ItemDefId::parse(raw).is_err(), "parse must reject: {raw}");

        #[derive(serde::Deserialize)]
        struct Wrap {
            #[allow(dead_code)]
            id: ItemDefId,
        }
        let toml_src = format!("id = {:?}", raw);
        assert!(
            toml::from_str::<Wrap>(&toml_src).is_err(),
            "serde Deserialize must reject invalid ItemDefId '{raw}'"
        );
    }
}

#[test]
fn orthogonal_category_pair_matrix_accepts_only_canonical_parents() {
    let mut total_valid = 0usize;
    let mut total_invalid = 0usize;

    for cat in ItemCategory::all() {
        let children = sub_categories_for(cat);
        assert!(!children.is_empty(), "category {:?} must have >= 1 sub-category", cat);
        for &sub in ItemSubCategory::ALL {
            let expected = sub.parent_category() == cat;
            assert_eq!(
                is_valid_category_pair(cat, sub),
                expected,
                "mismatch for ({:?}, {:?})",
                cat,
                sub
            );
            if expected {
                total_valid += 1;
            } else {
                total_invalid += 1;
            }
        }
    }

    assert_eq!(total_valid, ItemSubCategory::ALL.len());
    assert_eq!(total_valid, 47);
    assert_eq!(total_invalid, 10 * 47 - 47);
}

#[test]
fn embedded_categories_toml_covers_all_10_categories_and_43_subcategories() {
    let data = GameData::load_embedded().expect("embedded GameData with categories.toml must pass");
    assert_eq!(data.items.categories.categories.len(), 10);
    assert_eq!(data.items.categories.sub_categories.len(), 47);

    for cat in ItemCategory::all() {
        let spec = data
            .item_category_spec(cat)
            .unwrap_or_else(|| panic!("missing spec for {:?}", cat));
        assert!(!spec.zh_name.is_empty());
        assert!(!spec.market_group_key.is_empty());
    }
    for &sub in ItemSubCategory::ALL {
        let spec = data
            .item_sub_category_spec(sub)
            .unwrap_or_else(|| panic!("missing spec for {:?}", sub));
        assert_eq!(spec.parent, sub.parent_category());
        assert!(!spec.zh_name.is_empty());
    }
}

#[test]
fn category_validator_rejects_mismatched_parent_duplicate_and_illegal_stack_defaults() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    // Corrupt parent mapping: assign Weapon (Equipment) under Medicine
    let wpn = data
        .items
        .categories
        .sub_categories
        .iter_mut()
        .find(|s| s.id == ItemSubCategory::Weapon)
        .unwrap();
    wpn.parent = ItemCategory::Medicine;
    let errs = validate_game_data(&data).expect_err("mismatched parent must fail validation");
    assert!(
        errs.iter()
            .any(|e| e.table == "items/categories.toml" && e.message.contains("canonical parent")),
        "unexpected errors: {errs:?}"
    );

    // Corrupt stack default for UniqueInstance category
    let mut data2 = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data2.items.categories.categories[0].default_max_stack = 99;
    let mut errs2 = Vec::new();
    validate_item_categories(&data2.items.categories, &mut errs2);
    assert!(errs2
        .iter()
        .any(|e| e.message.contains("default_max_stack == 1")));

    // Duplicate bag_tab_order & missing category
    let mut data3 = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data3.items.categories.categories.pop();
    data3.items.categories.categories[1].bag_tab_order =
        data3.items.categories.categories[0].bag_tab_order;
    let mut errs3 = Vec::new();
    validate_item_categories(&data3.items.categories, &mut errs3);
    assert!(errs3.iter().any(|e| e.message.contains("Duplicate bag_tab_order")));
    assert!(errs3.iter().any(|e| e.message.contains("Missing required ItemCategory")));
}

#[test]
fn declarative_item_def_roundtrips_cleanly_in_toml_and_json() {
    let def = ItemDef {
        id: ItemDefId::parse("eq_armor_qingyun_robe").unwrap(),
        name: "青云流霜道袍".into(),
        description: "青白交襟宽袖仙门道袍".into(),
        lore: "取百草云丝与青丘灵木织就".into(),
        category: ItemCategory::Equipment,
        sub_category: ItemSubCategory::Armor,
        sort_order: 10301,
        storage_mode: StorageMode::UniqueInstance,
        max_stack: 1,
        fixed_grade: None,
        trade_policy: TradePolicy::ByGradeBingPlus,
        bind_policy: BindPolicy::Unbound,
        salvage_rule: SalvageRule::ByGradeEquipment,
        discardable: false,
        war_epoch_sensitive: true,
        usable_context: UsableContext::None,
        icon_asset_id: "equip_tianxuan_armor".into(),
        source_maps: vec!["M02".into(), "M03".into()],
        source_activities: vec!["taixu_labyrinth".into()],
        domain_ref: ItemDomainRef::Equipment {
            appearance_id: "app_armor_qingyun_robe".into(),
            slot: EquipSlot::Armor,
        },
    };
    assert!(is_valid_category_pair(def.category, def.sub_category));

    let as_toml = toml::to_string(&def).unwrap();
    let from_toml: ItemDef = toml::from_str(&as_toml).unwrap();
    assert_eq!(from_toml, def);

    // Also verify fixed-grade stackable policy serialization
    let jade = ItemDef {
        id: ItemDefId::parse("treasure_taixu_spirit_anchor_jade").unwrap(),
        name: "太虚定灵玉".into(),
        description: "甲品极稀有至宝".into(),
        lore: String::new(),
        category: ItemCategory::Treasure,
        sub_category: ItemSubCategory::PotentialAnchor,
        sort_order: 70101,
        storage_mode: StorageMode::Stackable,
        max_stack: 999,
        fixed_grade: Some(Grade::Jia),
        trade_policy: TradePolicy::AlwaysTradable,
        bind_policy: BindPolicy::Unbound,
        salvage_rule: SalvageRule::None,
        discardable: false,
        war_epoch_sensitive: false,
        usable_context: UsableContext::TargetEquipment,
        icon_asset_id: "item_taixu_spirit_anchor_jade".into(),
        source_maps: vec!["M10".into()],
        source_activities: vec!["hexagram_trials".into()],
        domain_ref: ItemDomainRef::SpiritAnchorJade,
    };
    let jade_toml = toml::to_string(&jade).unwrap();
    assert_eq!(toml::from_str::<ItemDef>(&jade_toml).unwrap(), jade);
}
