//! Unit and redline invariant tests for the 86-skill Pet Skill Catalog
//! (38 paired general families = 76 skills + 10 special skills).

use std::collections::HashSet;

use game_data::{
    validate_game_data, GameData, PetSkillTier, PetSkillTrigger, TomlBundle,
};

#[test]
fn embedded_pet_skills_catalog_loads_all_86_unique_skills() {
    let data = GameData::load_embedded().expect("embedded GameData must validate cleanly");
    let book = &data.pet_skills;

    assert_eq!(book.max_skills_per_pet, 9);
    assert_eq!(book.max_special_skills_per_pet, 2);
    assert_eq!(book.general_families.len(), 38);
    assert_eq!(book.special_skills.len(), 10);
    assert_eq!(book.total_skill_count(), 86);

    let entries = book.all_entries();
    assert_eq!(entries.len(), 86);

    let unique_ids: HashSet<&str> = entries.iter().map(|e| e.id).collect();
    let unique_names: HashSet<&str> = entries.iter().map(|e| e.name).collect();
    assert_eq!(unique_ids.len(), 86);
    assert_eq!(unique_names.len(), 86);

    // Every general family supports Low -> High upgrade pill lookup and same-family dedup
    for fam in &book.general_families {
        assert_eq!(book.tier_of(&fam.low.id), Some(PetSkillTier::Low));
        assert_eq!(book.tier_of(&fam.high.id), Some(PetSkillTier::High));
        assert_eq!(
            book.upgrade_low_to_high(&fam.low.id),
            Some(fam.high.id.as_str())
        );
        assert_eq!(book.upgrade_low_to_high(&fam.high.id), None);
        assert!(book.is_same_family(&fam.low.id, &fam.high.id));
    }

    // Special skills are never upgradable by 化灵丹
    for sp in &book.special_skills {
        assert_eq!(book.tier_of(&sp.id), Some(PetSkillTier::Special));
        assert_eq!(book.upgrade_low_to_high(&sp.id), None);
    }

    // Active skills (4 general families * 2 tiers + 8 active specials = 16) all carry valid active profiles
    let active_count = entries
        .iter()
        .filter(|e| e.trigger == PetSkillTrigger::Active && e.active.is_some())
        .count();
    assert_eq!(active_count, 16);
}

#[test]
fn legacy_v22_15_traits_all_map_losslessly_to_new_catalog() {
    let data = GameData::load_embedded().unwrap();
    let legacy = [
        ("swift_feed", "p_swift_feed_low"),
        ("blessed_revive_low", "p_revive_lotus_low"),
        ("blessed_revive_med", "p_revive_lotus_high"),
        ("stealth_opening", "p_stealth_low"),
        ("iron_shell", "p_iron_guard_low"),
        ("anti_crit", "p_fortitude_low"),
        ("magic_burst", "p_magic_amp_low"),
        ("magic_crit", "p_magic_crit_low"),
        ("perception", "p_perception_low"),
        ("double_strike", "p_phys_combo_low"),
        ("phys_crit", "p_phys_crit_low"),
        ("vampiric", "p_lifesteal_low"),
        ("guardian_shield", "p_opening_barrier_low"),
        ("thorns_counter", "p_thorns_low"),
        ("seal_resist", "p_clear_mind_low"),
    ];
    for (old_key, expected_new_id) in legacy {
        assert_eq!(
            data.pet_skills.migrate_legacy_trait(old_key),
            Some(expected_new_id),
            "legacy trait {old_key} must map to {expected_new_id}"
        );
    }
}

#[test]
fn validator_rejects_shenwu_banned_skill_name() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pet_skills.general_families[0].low.name = "必杀".to_string();
    data.pet_skills.general_families[0].high.name = "高阶·必杀".to_string();
    let errs = validate_game_data(&data).expect_err("Shenwu skill name must be rejected");
    assert!(
        errs.iter()
            .any(|e| e.table == "pet_skills.toml" && e.message.contains("Shenwu")),
        "expected Shenwu collision error, got: {errs:?}"
    );
}

#[test]
fn validator_rejects_class_or_artifact_name_collision() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pet_skills.special_skills[0].name = "九天玄雷".to_string();
    let errs = validate_game_data(&data).expect_err("Hero skill collision must be rejected");
    assert!(
        errs.iter()
            .any(|e| e.table == "pet_skills.toml" && e.message.contains("collides")),
        "expected collision error, got: {errs:?}"
    );
}

#[test]
fn validator_rejects_illegal_skill_cap_or_high_prefix() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pet_skills.max_skills_per_pet = 12;
    data.pet_skills.general_families[0].high.name = "高级破煞".to_string();
    let errs = validate_game_data(&data).expect_err("Invalid cap & prefix must be rejected");
    assert!(errs.iter().any(|e| e.message.contains("max_skills_per_pet")));
    assert!(errs.iter().any(|e| e.message.contains("must match")));
}
