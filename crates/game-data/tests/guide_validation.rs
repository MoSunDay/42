//! Startup cross-reference & redline validation tests for `newbie_guide.toml` + `newbie_guide/*.toml`.

use std::collections::BTreeSet;

use game_data::{validate_game_data, GameData, TomlBundle};

#[test]
fn embedded_newbie_guide_loads_all_8_chapters_31_steps_and_full_system_coverage() {
    let data = GameData::load_embedded().expect("embedded GameData including newbie_guide must load");
    let guide = &data.newbie_guide;

    assert_eq!(guide.schema_version, 1);
    assert_eq!(guide.chapters.len(), 8, "must declare all 8 onboarding chapters");
    assert_eq!(guide.steps.len(), 31, "must declare all 31 hands-on onboarding steps (incl. XianBond + Daily Auto-Nav)");
    assert!(!guide.starter_kits.is_empty(), "must provide anti-soft-lock starter kits");

    // Every starter kit item must be bound=true
    for kit in &guide.starter_kits {
        for item in kit.items.iter().chain(kit.recovery_items.iter()) {
            assert!(
                item.bound,
                "starter kit '{}' item '{}' must be bound",
                kit.id, item.item_def_id
            );
            assert!(
                data.items.resolve(&item.item_def_id).is_some(),
                "starter kit item '{}' must resolve in ItemCatalog",
                item.item_def_id
            );
        }
    }

    // Verify all 7 daily activities are explicitly covered across the 28 steps
    let covered_activities: BTreeSet<&str> = guide
        .steps
        .iter()
        .flat_map(|s| s.referenced_activity_ids.iter().map(String::as_str))
        .collect();
    for act in &data.activities.activities {
        assert!(
            covered_activities.contains(act.id.as_str()),
            "daily activity '{}' must be covered in newbie_guide",
            act.id
        );
    }

    // Verify key maps (M01, S01..S04, L01, G01, M06..M10) and AI rule triples are present
    let covered_maps: BTreeSet<&str> = guide
        .steps
        .iter()
        .flat_map(|s| s.referenced_map_ids.iter().map(String::as_str))
        .collect();
    for required_map in ["M01", "S01", "S02", "S03", "S04", "L01", "G01", "M06", "M10"] {
        assert!(
            covered_maps.contains(required_map),
            "map '{required_map}' must be covered in newbie_guide"
        );
    }

    let covered_npcs: BTreeSet<&str> = guide
        .steps
        .iter()
        .flat_map(|s| s.referenced_npc_ids.iter().map(String::as_str))
        .collect();
    for required_npc in ["npc_m01_taishang_elder", "npc_m01_sparring_referee", "npc_m01_tower_swordsman"] {
        assert!(
            covered_npcs.contains(required_npc),
            "humanized NPC {required_npc} must be referenced in newbie_guide"
        );
    }
    assert!(
        guide.steps.iter().any(|s| s.quiz_card.as_ref().is_some_and(|q| q.quiz_id == "quiz_ch6_npc_bond_rules")),
        "newbie_guide must include XianBond counterfactual quiz quiz_ch6_npc_bond_rules"
    );

    let triple_count: usize = guide.steps.iter().map(|s| s.ai_knowledge_triples.len()).sum();
    assert!(triple_count >= 15, "must embed >= 15 DynaReason rule triples (incl. XianBond & Daily Auto-Nav)");
}

#[test]
fn validator_rejects_invalid_map_item_prereq_cycle_and_unbound_kit() {
    let base = GameData::parse_unchecked(TomlBundle::embedded()).expect("parse embedded");

    // 1. Invalid map reference
    let mut bad_map = base.clone();
    bad_map.newbie_guide.steps[0]
        .referenced_map_ids
        .push("M999_INVALID".into());
    let errs = validate_game_data(&bad_map).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "newbie_guide.toml" && e.message.contains("M999_INVALID")),
        "must reject unknown map id: {errs:?}"
    );

    // 2. Invalid starter kit item_def_id
    let mut bad_item = base.clone();
    bad_item.newbie_guide.starter_kits[0].items[0].item_def_id = "item_does_not_exist".into();
    let errs = validate_game_data(&bad_item).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "newbie_guide.toml" && e.message.contains("item_does_not_exist")),
        "must reject unknown item id: {errs:?}"
    );

    // 3. Unbound starter kit item (anti-arbitrage redline)
    let mut unbound = base.clone();
    unbound.newbie_guide.starter_kits[0].items[0].bound = false;
    let errs = validate_game_data(&unbound).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "newbie_guide.toml" && e.message.contains("bound=true")),
        "must reject unbound starter kit item: {errs:?}"
    );

    // 4. Unknown prerequisite step ID
    let mut bad_pre = base.clone();
    bad_pre.newbie_guide.steps[1]
        .prereq_step_ids
        .push("step_missing_xyz".into());
    let errs = validate_game_data(&bad_pre).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "newbie_guide.toml" && e.message.contains("step_missing_xyz")),
        "must reject unknown prereq step: {errs:?}"
    );

    // 5. Unknown referenced_npc_id
    let mut bad_npc = base.clone();
    bad_npc.newbie_guide.steps[0]
        .referenced_npc_ids
        .push("npc_nonexistent_ghost".into());
    let errs = validate_game_data(&bad_npc).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "newbie_guide.toml" && e.message.contains("npc_nonexistent_ghost")),
        "must reject unknown referenced_npc_id: {errs:?}"
    );

    // 6. DAG cycle
    let mut cyclic = base;
    let last_id = cyclic.newbie_guide.steps.last().unwrap().id.clone();
    cyclic.newbie_guide.steps[0].prereq_step_ids.push(last_id);
    let errs = validate_game_data(&cyclic).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.table == "newbie_guide.toml" && e.message.contains("cycle")),
        "must reject prerequisite cycle: {errs:?}"
    );
}
