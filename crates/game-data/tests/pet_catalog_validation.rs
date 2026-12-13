//! Redline tests for the 32-species Pet Catalog (`pets.toml` + `pets_catalog.toml`)
//! and 3-factor Pet Composite Rating Formula (`天资 + 技能个数 + 技能等级`).

use std::collections::{HashMap, HashSet};

use game_data::{validate_game_data, GameData, PetRole, TomlBundle};

#[test]
fn embedded_pet_catalog_has_32_unique_species_covering_all_roles_maps_and_specials() {
    let data = GameData::load_embedded().expect("embedded GameData must validate cleanly");
    assert_eq!(data.pets.archetypes.len(), 32);
    assert!(data.pets.archetypes.len() >= 30);
    assert_eq!(data.pets.burn_stat_bonus_pct, 10.0);
    assert!(!data.pets.burn_allow_jade_extension);

    let unique_ids: HashSet<&str> = data.pets.archetypes.iter().map(|p| p.id.as_str()).collect();
    let unique_names: HashSet<&str> = data.pets.archetypes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(unique_ids.len(), 32);
    assert_eq!(unique_names.len(), 32);

    // Every role has >= 5 species
    let mut role_counts: HashMap<PetRole, usize> = HashMap::new();
    let mut covered_maps: HashSet<&str> = HashSet::new();
    let mut special_carriers: HashMap<&str, usize> = HashMap::new();
    let mut skeletons: HashSet<&str> = HashSet::new();

    for arch in &data.pets.archetypes {
        *role_counts.entry(arch.role).or_insert(0) += 1;
        skeletons.insert(arch.skeleton_family.as_str());
        for m in &arch.source_maps {
            covered_maps.insert(m.as_str());
        }
        if let Some(sp) = &arch.innate_special_skill {
            *special_carriers.entry(sp.as_str()).or_insert(0) += 1;
        }
    }

    assert_eq!(role_counts[&PetRole::PhysicalBurst], 8);
    assert_eq!(role_counts[&PetRole::MagicFinisher], 7);
    assert_eq!(role_counts[&PetRole::SpeedSupport], 6);
    assert_eq!(role_counts[&PetRole::TurtleTank], 5);
    assert_eq!(role_counts[&PetRole::ShieldGuard], 6);

    // All 10 world maps (M01..M10) are represented
    assert_eq!(covered_maps.len(), 10);
    // All 12 XianForge procedural creature skeleton families are assigned
    assert_eq!(skeletons.len(), 12);
    // All 10 special skills have >= 2 native carrier archetypes
    for sp in &data.pet_skills.special_skills {
        assert!(
            special_carriers.get(sp.id.as_str()).copied().unwrap_or(0) >= 2,
            "special skill {} must have >= 2 carrier species",
            sp.id
        );
    }

    // 3-factor rating formula max score == 300
    let rf = &data.pets.rating_formula;
    assert_eq!(rf.max_possible_score(9, 2), 300);
    assert_eq!(rf.threshold_yi, 165);
    assert_eq!(rf.threshold_jia, 235);
}

#[test]
fn validator_rejects_fewer_than_30_pet_archetypes() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pets.archetypes.truncate(20);
    let errs = validate_game_data(&data).expect_err("< 30 pet archetypes must fail validation");
    assert!(
        errs.iter()
            .any(|e| e.table == "pets.toml" && e.message.contains("Expected >= 30")),
        "expected >= 30 archetype error, got: {errs:?}"
    );
}

#[test]
fn validator_rejects_inverted_rating_formula_thresholds() {
    let mut data = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    data.pets.rating_formula.threshold_yi = 250;
    let errs = validate_game_data(&data).expect_err("inverted rating thresholds must fail");
    assert!(
        errs.iter()
            .any(|e| e.table == "pets.toml" && e.message.contains("thresholds")),
        "expected threshold error, got: {errs:?}"
    );
}
