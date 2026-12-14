//! Startup static foreign-key, DAG cycle detection, and Craft->Identify redline tests
//! for `crates/game-data/data/loot_tables.toml` and `activities.toml`.

use game_data::{validate_game_data, GameData, LootEntrySpec, TomlBundle};

#[test]
fn embedded_loot_tables_and_activities_pass_strict_validation_with_zero_free_text() {
    let data = GameData::load_embedded().expect("embedded GameData with loot_tables.toml must pass");
    assert_eq!(data.activities.activities.len(), 7);
    for act in &data.activities.activities {
        assert!(
            data.loot_tables.get(&act.loot_table_id).is_some(),
            "activity {} missing loot_table_id {}",
            act.id,
            act.loot_table_id
        );
    }
    // Verify embedded activities.toml contains zero legacy free-text `reward_pool` keys
    let raw = TomlBundle::embedded().activities;
    assert!(!raw.contains("reward_pool"), "activities.toml must have zero free-text reward_pool keys");
}

#[test]
fn rejects_unregistered_item_def_id_and_equipment_direct_drop() {
    let mut d = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    d.loot_tables.tables[0].guaranteed.push(LootEntrySpec {
        item_def_id: Some("nonexistent_typo_item".into()),
        sub_table_id: None,
        min_qty: 1,
        max_qty: 1,
        weight: 1,
        chance_bps: 10_000,
        grade: None,
        initial_charges: None,
        bound_override: None,
        map_filter: vec![],
        s_grade_alert: false,
    });
    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.table == "loot_tables.toml" && e.message.contains("nonexistent_typo_item")));

    // Craft -> Identify redline: equipment CANNOT drop directly from activity loot tables!
    let mut d2 = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    d2.loot_tables.tables[0].guaranteed.push(LootEntrySpec {
        item_def_id: Some("eq_weapon_qingfeng_sword".into()),
        sub_table_id: None,
        min_qty: 1,
        max_qty: 1,
        weight: 1,
        chance_bps: 10_000,
        grade: None,
        initial_charges: None,
        bound_override: None,
        map_filter: vec![],
        s_grade_alert: false,
    });
    let errs2 = validate_game_data(&d2).unwrap_err();
    assert!(errs2
        .iter()
        .any(|e| e.table == "loot_tables.toml" && e.message.contains("Craft->Identify")));
}

#[test]
fn rejects_cyclic_sub_table_dag_and_invalid_activity_or_map_refs() {
    let mut d = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    let t0_id = d.loot_tables.tables[0].id.clone();
    let t1_id = d.loot_tables.tables[1].id.clone();
    // Create cycle t0 -> t1 -> t0
    d.loot_tables.tables[0].guaranteed.push(LootEntrySpec {
        item_def_id: None,
        sub_table_id: Some(t1_id.clone()),
        min_qty: 1,
        max_qty: 1,
        weight: 1,
        chance_bps: 10_000,
        grade: None,
        initial_charges: None,
        bound_override: None,
        map_filter: vec![],
        s_grade_alert: false,
    });
    d.loot_tables.tables[1].guaranteed.push(LootEntrySpec {
        item_def_id: None,
        sub_table_id: Some(t0_id),
        min_qty: 1,
        max_qty: 1,
        weight: 1,
        chance_bps: 10_000,
        grade: None,
        initial_charges: None,
        bound_override: None,
        map_filter: vec![],
        s_grade_alert: false,
    });
    d.activities.activities[0].loot_table_id = "lt_missing_table".into();
    d.loot_tables.tables[0].guaranteed[0].map_filter = vec!["M99".into()];

    let errs = validate_game_data(&d).unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Cyclic sub_table_id")));
    assert!(errs.iter().any(|e| e.message.contains("lt_missing_table")));
    assert!(errs.iter().any(|e| e.message.contains("M99")));
}

#[test]
fn embedded_containers_pass_bijection_and_reject_invalid_rules() {
    let data = GameData::load_embedded().expect("embedded GameData with containers.toml");
    assert_eq!(data.containers.containers.len(), 6);
    assert!(data.containers.get("box_newbie_starter_gift").is_some());
    assert!(data.containers.get("box_guild_war_spoils").is_some());
    assert!(data.containers.get("box_minor_artifact_choice").is_some());

    // Fault injection: batch > 50, missing loot_table_id, illegal equipment choice, non-Wu FixedBundle
    let mut bad = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad.containers.containers[0].mode = game_data::ContainerMode::FixedBundle {
        grants: vec![game_data::ContainerChoiceOption {
            item_def_id: "eq_weapon_qingfeng_sword".into(),
            qty: 1,
            grade: Some(game_data::Grade::Bing),
            initial_charges: None,
            bound_override: Some(false),
        }],
    };
    bad.containers.containers[1].max_batch_open = 51;
    bad.containers.containers[2].mode = game_data::ContainerMode::RandomPool {
        loot_table_id: "lt_nonexistent_box".into(),
    };
    bad.containers.containers[4].mode = game_data::ContainerMode::PlayerChoice {
        options: vec![game_data::ContainerChoiceOption {
            item_def_id: "eq_weapon_qingfeng_sword".into(),
            qty: 1,
            grade: None,
            initial_charges: None,
            bound_override: None,
        }],
    };
    let errs = validate_game_data(&bad).unwrap_err();
    assert!(errs.iter().any(|e| e.table == "containers.toml" && e.message.contains("max_batch_open")));
    assert!(errs.iter().any(|e| e.table == "containers.toml" && e.message.contains("lt_nonexistent_box")));
    assert!(errs.iter().any(|e| e.table == "containers.toml" && e.message.contains("Craft->Identify")));
}
