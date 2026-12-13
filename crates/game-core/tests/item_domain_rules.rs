//! Comprehensive pure-function domain tests for `game_core::items` across all 10 ItemCategories.

use game_core::{
    check_usable_in_context, compute_bag_sort_key, compute_salvage_dust_yield,
    default_bound_on_grant, evaluate_tradable, plan_bound_first_consume, plan_stack_merge,
    resolve_canonical_item_id, resolve_legacy_stack_key, split_stack, ConsumeSplitPlan,
    ItemRuleError, StackMergePlan, TradeCheckInput,
};
use game_data::{GameData, Grade, ItemCategory, UsableContext};
use shared_proto::GameErrorCode;

#[test]
fn evaluate_tradable_enforces_redlines_across_all_10_categories() {
    let data = GameData::load_embedded().unwrap();
    let cat = &data.items;

    // 1. Equipment: Bing+ tradable, Wu/Ding bound, unidentified & burned locked
    let eq = cat.get("eq_armor_qingyun_robe").unwrap();
    assert_eq!(
        evaluate_tradable(eq, TradeCheckInput::instance(Grade::Wu, false, false, true)),
        Err(ItemRuleError::GradeBelowBingForbidden { grade: Grade::Wu })
    );
    assert_eq!(
        evaluate_tradable(eq, TradeCheckInput::instance(Grade::Ding, false, false, true)),
        Err(ItemRuleError::GradeBelowBingForbidden { grade: Grade::Ding })
    );
    assert_eq!(
        evaluate_tradable(eq, TradeCheckInput::instance(Grade::Bing, false, false, true)),
        Ok(Grade::Bing)
    );
    assert_eq!(
        evaluate_tradable(eq, TradeCheckInput::instance(Grade::Jia, false, false, false)),
        Err(ItemRuleError::UnidentifiedLocked)
    );
    assert_eq!(
        evaluate_tradable(eq, TradeCheckInput::instance(Grade::Jia, false, true, true)),
        Err(ItemRuleError::BurnActiveLocked)
    );
    assert_eq!(
        evaluate_tradable(eq, TradeCheckInput::instance(Grade::Jia, true, false, true))
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );

    // 2. Artifact: Bing+ tradable
    let art = cat.get("art_taiqing_vase").unwrap();
    assert_eq!(
        evaluate_tradable(art, TradeCheckInput::instance(Grade::Yi, false, false, true)),
        Ok(Grade::Yi)
    );
    assert!(evaluate_tradable(art, TradeCheckInput::instance(Grade::Ding, false, false, true)).is_err());

    // 3. Gem: Lv1..4 bound, Lv5..6 Yi, Lv7..10 Jia
    let gem4 = cat.get("gem_chiyang_lv04").unwrap();
    let gem5 = cat.get("gem_chiyang_lv05").unwrap();
    let gem7 = cat.get("gem_chiyang_lv07").unwrap();
    assert_eq!(
        evaluate_tradable(gem4, TradeCheckInput::stack(false)),
        Err(ItemRuleError::GemLevelBelowMin { level: 4, min_level: 5 })
    );
    assert_eq!(evaluate_tradable(gem5, TradeCheckInput::stack(false)), Ok(Grade::Yi));
    assert_eq!(evaluate_tradable(gem7, TradeCheckInput::stack(false)), Ok(Grade::Jia));

    // 4. Enlightenment Stone: Wu/Ding bound, Bing/Yi/Jia tradable
    assert!(evaluate_tradable(cat.get("stone_enlighten_yanyang_ding").unwrap(), TradeCheckInput::stack(false)).is_err());
    assert_eq!(
        evaluate_tradable(cat.get("stone_enlighten_yanyang_bing").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Bing)
    );

    // 5. Medicine: Ding bound, Yi/Jia tradable
    assert!(evaluate_tradable(cat.get("med_heal_qingyuan_ding").unwrap(), TradeCheckInput::stack(false)).is_err());
    assert_eq!(
        evaluate_tradable(cat.get("med_revive_taichu_jia").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Jia)
    );

    // 6. Material: regional forge tradable, salvage_dust always bound
    assert_eq!(
        evaluate_tradable(cat.get("mat_qingqiu_spirit_wood").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Bing)
    );
    assert!(evaluate_tradable(cat.get("mat_salvage_dust").unwrap(), TradeCheckInput::stack(false)).is_err());

    // 7. Treasure: Taixu Jade (Jia), Burn Renewal (Yi), Pet Upgrade Pill (Yi), Pet Wash (Bing)
    assert_eq!(
        evaluate_tradable(cat.get("treasure_taixu_spirit_anchor_jade").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Jia)
    );
    assert_eq!(
        evaluate_tradable(cat.get("elixir_burn_renewal").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Yi)
    );
    assert_eq!(
        evaluate_tradable(cat.get("elixir_pet_upgrade").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Yi)
    );

    // 8. PetBook: Bing tradable unless bound stack
    let book = cat.get("book_pet_p_phys_crit_low").unwrap();
    assert_eq!(evaluate_tradable(book, TradeCheckInput::stack(false)), Ok(Grade::Bing));
    assert!(evaluate_tradable(book, TradeCheckInput::stack(true)).is_err());

    // 9. Container: gem pouch bound, choice box tradable
    assert!(evaluate_tradable(cat.get("box_gem_pouch_lv1_3").unwrap(), TradeCheckInput::stack(false)).is_err());
    assert_eq!(
        evaluate_tradable(cat.get("box_minor_artifact_choice").unwrap(), TradeCheckInput::stack(false)),
        Ok(Grade::Bing)
    );

    // 10. Currency: always bound
    assert!(evaluate_tradable(cat.get("cur_silver").unwrap(), TradeCheckInput::stack(false)).is_err());

    // Verify default_bound_on_grant agrees with Bing+ & BindOnPickup across all 10 categories
    assert!(default_bound_on_grant(eq, Some(Grade::Ding)));
    assert!(!default_bound_on_grant(eq, Some(Grade::Bing)));
    assert!(default_bound_on_grant(gem4, None));
    assert!(!default_bound_on_grant(gem5, None));
    assert!(default_bound_on_grant(cat.get("mat_salvage_dust").unwrap(), None));
    assert!(!default_bound_on_grant(cat.get("mat_qingqiu_spirit_wood").unwrap(), None));
}

#[test]
fn salvage_stack_merge_split_and_bound_first_consume_behave_deterministically() {
    let data = GameData::load_embedded().unwrap();
    let cat = &data.items;

    // Salvage protects Bing/Yi/Jia while recycling Wu/Ding accurately
    let eq = cat.get("eq_weapon_qingfeng_sword").unwrap();
    assert_eq!(
        compute_salvage_dust_yield(&data, eq, Some(Grade::Wu), 1).unwrap(),
        data.economy.salvage_and_craft.salvage_wu_dust
    );
    assert_eq!(
        compute_salvage_dust_yield(&data, eq, Some(Grade::Ding), 1).unwrap(),
        data.economy.salvage_and_craft.salvage_ding_dust
    );
    assert!(compute_salvage_dust_yield(&data, eq, Some(Grade::Bing), 1).is_err());

    let stone_ding = cat.get("stone_enlighten_yanyang_ding").unwrap();
    let stone_bing = cat.get("stone_enlighten_yanyang_bing").unwrap();
    assert!(compute_salvage_dust_yield(&data, stone_ding, None, 3).unwrap() >= 3);
    assert!(compute_salvage_dust_yield(&data, stone_bing, None, 1).is_err());

    // Stack merge respects max_stack & optional slot cap, rejects UniqueInstance
    let box_def = cat.get("box_forge_material_satchel").unwrap(); // max_stack = 99
    assert_eq!(
        plan_stack_merge(box_def, &[80, 95], 30, Some(3)).unwrap(),
        StackMergePlan {
            slot_counts: vec![99, 99, 7],
            overflow: 0,
        }
    );
    assert_eq!(
        plan_stack_merge(box_def, &[90], 20, Some(1)).unwrap(),
        StackMergePlan {
            slot_counts: vec![99],
            overflow: 11,
        }
    );
    assert!(plan_stack_merge(eq, &[], 1, None).is_err());

    // Split stack boundaries
    assert_eq!(split_stack(box_def, 10, 4).unwrap(), (6, 4));
    assert!(split_stack(box_def, 10, 0).is_err());
    assert!(split_stack(box_def, 10, 10).is_err());
    assert!(split_stack(eq, 2, 1).is_err());

    // Bound-first consumption preserves unbound tradable items
    assert_eq!(
        plan_bound_first_consume(3, 10, 5).unwrap(),
        ConsumeSplitPlan {
            from_bound: 3,
            from_unbound: 2,
        }
    );
    assert_eq!(
        plan_bound_first_consume(8, 10, 5).unwrap(),
        ConsumeSplitPlan {
            from_bound: 5,
            from_unbound: 0,
        }
    );
    assert!(plan_bound_first_consume(2, 2, 5).is_err());
}

#[test]
fn bag_sort_key_use_context_and_legacy_composite_resolvers_are_exact() {
    let data = GameData::load_embedded().unwrap();
    let cat = &data.items;

    // Bag sort ordering: Equipment < Artifact < Gem < Material; higher grade first; unbound before bound
    let eq_jia_unbound = compute_bag_sort_key(cat, cat.get("eq_armor_qingyun_robe").unwrap(), Some(Grade::Jia), false);
    let eq_jia_bound = compute_bag_sort_key(cat, cat.get("eq_armor_qingyun_robe").unwrap(), Some(Grade::Jia), true);
    let eq_bing = compute_bag_sort_key(cat, cat.get("eq_armor_qingyun_robe").unwrap(), Some(Grade::Bing), false);
    let art = compute_bag_sort_key(cat, cat.get("art_taiqing_vase").unwrap(), Some(Grade::Jia), false);
    let mat = compute_bag_sort_key(cat, cat.get("mat_qingqiu_spirit_wood").unwrap(), None, false);
    assert!(eq_jia_unbound < eq_jia_bound);
    assert!(eq_jia_bound < eq_bing);
    assert!(eq_bing < art);
    assert!(art < mat);

    // Every category has a well-defined tab order
    for c in ItemCategory::all() {
        let first = cat.by_category(c).into_iter().next().unwrap();
        let k = compute_bag_sort_key(cat, first, first.fixed_grade, false);
        assert!(k.category_tab_order < u16::MAX);
    }

    // UsableContext guards
    let med = cat.get("med_heal_chizhi_yi").unwrap();
    assert!(check_usable_in_context(med, UsableContext::WorldOnly).is_ok());
    assert!(check_usable_in_context(med, UsableContext::BattleOnly).is_ok());
    assert!(check_usable_in_context(med, UsableContext::OpenContainer).is_err());
    let chest = cat.get("box_guild_war_spoils").unwrap();
    assert!(check_usable_in_context(chest, UsableContext::OpenContainer).is_ok());
    assert!(check_usable_in_context(chest, UsableContext::BattleOnly).is_err());

    // Canonical & legacy composite-key bridge resolution
    assert_eq!(resolve_canonical_item_id(cat, "pet_upgrade_pills").unwrap(), "elixir_pet_upgrade");
    assert_eq!(resolve_canonical_item_id(cat, "wash_pills").unwrap(), "elixir_pet_wash");
    assert_eq!(resolve_legacy_stack_key(cat, "gem", "chiyang", "5").unwrap(), "gem_chiyang_lv05");
    assert_eq!(
        resolve_legacy_stack_key(cat, "enlightenment_stone", "yanyang", "S").unwrap(),
        "stone_enlighten_yanyang_jia"
    );
    assert_eq!(
        resolve_legacy_stack_key(cat, "enlightenment_stone", "qinglian", "Bing").unwrap(),
        "stone_enlighten_qinglian_bing"
    );
    assert_eq!(
        resolve_legacy_stack_key(cat, "medicine", "med_revive_s", "Jia").unwrap(),
        "med_revive_taichu_jia"
    );
    assert!(resolve_legacy_stack_key(cat, "gem", "chiyang", "99").is_err());
    assert!(resolve_canonical_item_id(cat, "totally_unknown_id").is_err());
}
