//! Positive & negative startup redline validation tests for Pet Realm (`L01` + `pet_realm.toml`).

use game_data::{validate_game_data, GameData, Grade, MapCategory, TomlBundle};

#[test]
fn embedded_pet_realm_config_and_l01_map_pass_all_redlines() {
    let data = GameData::load_embedded().expect("embedded GameData including pet_realm must pass");

    // 1. World maps strictly keep exact 50% PVP (5 safe + 5 PVP = 10)
    assert_eq!(data.maps.maps.len(), 10);
    assert_eq!(data.maps.maps.iter().filter(|m| m.is_pvp).count(), 5);

    // 2. Dedicated PetRealm map L01 registered in expansion_maps
    let l01 = data.expansion_map("L01").expect("L01 万灵栖境 must exist");
    assert_eq!(l01.name, "万灵栖境·百兽灵渊");
    assert_eq!(l01.category, MapCategory::PetRealm);
    assert!(!l01.is_pvp);
    assert_eq!(l01.map_grid_id, "map_wanling_sanctuary");
    assert_eq!(l01.parent_hub_id, "M01");
    assert_eq!(l01.min_width, 56);
    assert_eq!(l01.min_height, 42);
    assert_eq!(data.find_any_map_grid_id("L01"), Some("map_wanling_sanctuary"));

    // 3. PetRealm hourly spawn enforces 1-hour interval, Bing+ floor, and victory escrow
    let pr = &data.pet_realm;
    assert_eq!(pr.map_id, "L01");
    assert_eq!(pr.hourly_spawn.interval_secs, 3_600);
    assert_eq!(pr.hourly_spawn.min_grade, Grade::Bing);
    assert!(pr.hourly_spawn.min_grade.is_tradable());
    assert!(pr.hourly_spawn.require_victory_for_capture);
    assert_eq!(pr.hourly_spawn.guardian_formations.len(), 4);
    assert!(pr.hourly_spawn.spawn_anchors.len() >= 3);

    // 4. Daily yield fatigue helper scales down cleanly without zeroing out
    assert_eq!(pr.daily_loot_yield_bps(1), 10_000);
    assert_eq!(pr.daily_loot_yield_bps(40), 10_000);
    assert_eq!(pr.daily_loot_yield_bps(41), pr.hidden_encounter.reduced_yield_bps);
    assert_eq!(pr.daily_loot_yield_bps(120), pr.hidden_encounter.floor_yield_bps);

    // 5. Capture rules helpers return strictly decreasing grade modifiers and known tools
    assert!(pr.capture_rules.grade_modifier_bps(Grade::Wu) > pr.capture_rules.grade_modifier_bps(Grade::Ding));
    assert!(pr.capture_rules.grade_modifier_bps(Grade::Bing) > pr.capture_rules.grade_modifier_bps(Grade::Jia));
    assert!(pr.capture_rules.find_tool("item_pet_capture_rope").is_some());
    assert!(pr.capture_rules.find_tool("item_pet_capture_jade_net").is_some());
}

#[test]
fn rejects_hourly_spawn_below_bing_or_non_hourly_or_no_victory_escrow() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pet_realm.hourly_spawn.min_grade = Grade::Ding;
    data.pet_realm.hourly_spawn.interval_secs = 1800;
    data.pet_realm.hourly_spawn.require_victory_for_capture = false;
    data.pet_realm.hourly_spawn.grade_weight_jia_bps = 0;

    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("Grade::Bing")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("interval_secs")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("require_victory_for_capture")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("Bing/Yi/Jia weights")));
}

#[test]
fn rejects_invalid_hidden_encounter_curve_and_weights() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pet_realm.hidden_encounter.grace_steps = 25;
    data.pet_realm.hidden_encounter.pity_steps = 20;
    data.pet_realm.hidden_encounter.skill_count_weights_bps[0] += 500;
    data.pet_realm.hidden_encounter.low_skill_weight_bps = 1000;
    data.pet_realm.hidden_encounter.wild_pet_chance_bps = 9000;
    data.pet_realm.hidden_encounter.lure_bonus_bps = 2000;

    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("step curve")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("skill_count_weights_bps")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("tier weights")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("lure_bonus_bps")));
}

#[test]
fn rejects_pvp_pet_realm_or_overlapping_regions_or_out_of_bounds_anchor() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    let l01 = data
        .maps
        .expansion_maps
        .iter_mut()
        .find(|m| m.id == "L01")
        .unwrap();
    l01.is_pvp = true;
    data.pet_realm.encounter_region_kinds.push("plaza".into());
    data.pet_realm.hourly_spawn.spawn_anchors[0].x = 99;
    data.pet_realm.capture_rules.grade_mod_jia_bps = 500;

    let errs = validate_game_data(&data).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("non-PVP")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("plaza")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("out of map bounds")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("strictly decrease")));
}

#[test]
fn pet_realm_items_and_38_book_loot_tables_pass_bidirectional_fk_checks() {
    let data = GameData::load_embedded().expect("embedded GameData must validate");

    let rope = data.item_def("item_pet_capture_rope").expect("缚灵索");
    let net = data.item_def("item_pet_capture_jade_net").expect("玄玉捕灵网");
    let lure = data.item_def("item_pet_lure_incense").expect("引灵香");
    assert_eq!(rope.fixed_grade, Some(Grade::Ding));
    assert_eq!(net.fixed_grade, Some(Grade::Bing));
    assert!(net.fixed_grade.unwrap().is_tradable());
    assert_eq!(lure.fixed_grade, Some(Grade::Ding));

    let all_books = data.loot_table("lt_sub_pet_books_all_38").expect("38-book pool");
    assert_eq!(all_books.weighted.len(), 38);
    assert!(data.loot_table("lt_pet_realm_hidden").is_some());
    assert!(data.loot_table("lt_pet_realm_hourly_boss").is_some());

    let mut bad = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad.pet_realm.hidden_loot_table_id = "lt_nonexistent".into();
    bad.pet_realm.lure_incense_item_id = "cur_silver".into();
    bad.pet_realm.capture_rules.tools[0].bonus_bps = 9999;
    let errs = validate_game_data(&bad).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("unknown loot table")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("PetLureIncense")));
    assert!(errs.iter().any(|e| e.table == "pet_realm.toml" && e.message.contains("mismatches XianItem")));
}
