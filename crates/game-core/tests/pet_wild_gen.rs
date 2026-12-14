//! Deterministic replayability, 10,000-sample statistical diversity, and zero-leak Bing+ redline
//! tests for `game_core::pet_wild_gen`.

use std::collections::{BTreeMap, HashSet};

use game_core::{
    evaluate_pet_rating, roll_guaranteed_bing_plus_pet, roll_hidden_encounter_wild_pet_count,
    roll_pet_realm_hidden_step_trigger, roll_wild_random_pet, DeterministicRng,
};
use game_data::{GameData, Grade, PetSkillTier};

#[test]
fn hidden_encounter_random_pet_covers_all_32_species_full_aptitude_and_random_skills() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let mut rng = DeterministicRng::new(0x5EED_A11E_0001);

    let mut seen_archetypes = HashSet::new();
    let mut seen_skill_counts = HashSet::new();
    let mut min_apt = u16::MAX;
    let mut max_apt = 0u16;
    let mut low_count = 0usize;
    let mut high_count = 0usize;
    let mut special_count = 0usize;
    let mut grade_hist: BTreeMap<Grade, usize> = BTreeMap::new();

    for i in 0..10_000u64 {
        let pet = roll_wild_random_pet(&data, i + 1, &mut rng).expect("roll hidden wild pet");
        let (bd, expected_grade) = evaluate_pet_rating(&data, pet.aptitude, &pet.skills);
        assert_eq!(pet.grade, expected_grade);
        assert_eq!(pet.rating_score, bd.total_score);
        assert_eq!(pet.tradable, pet.grade.is_tradable());

        seen_archetypes.insert(pet.archetype_id.clone());
        seen_skill_counts.insert(pet.skills.len());
        min_apt = min_apt.min(pet.aptitude);
        max_apt = max_apt.max(pet.aptitude);
        *grade_hist.entry(pet.grade).or_insert(0) += 1;

        for sid in &pet.skills {
            let entry = data.pet_skills.find_skill(sid).expect("valid skill");
            match entry.tier {
                PetSkillTier::Low => low_count += 1,
                PetSkillTier::High => high_count += 1,
                PetSkillTier::Special => special_count += 1,
            }
        }
    }

    assert_eq!(seen_archetypes.len(), 32, "must cover all 32 pet archetypes");
    assert_eq!(min_apt, data.pets.rating_formula.aptitude_min);
    assert_eq!(max_apt, data.pets.rating_formula.aptitude_max);
    for sc in 1..=6 {
        assert!(seen_skill_counts.contains(&sc), "missing random skill count {sc}");
    }
    assert!(low_count > 10_000 && high_count > 3_000 && special_count > 500);
    assert!(grade_hist.get(&Grade::Wu).copied().unwrap_or(0) > 500);
    assert!(grade_hist.get(&Grade::Ding).copied().unwrap_or(0) > 2_000);
    assert!(grade_hist.get(&Grade::Bing).copied().unwrap_or(0) > 1_000);
    assert!(grade_hist.get(&Grade::Yi).copied().unwrap_or(0) > 50);
}

#[test]
fn hourly_visible_spawn_guarantees_100pct_bing_plus_with_zero_wu_or_ding_leaks() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let mut rng = DeterministicRng::new(0x5EED_B176_0002);

    let mut seen_archetypes = HashSet::new();
    let mut bing = 0usize;
    let mut yi = 0usize;
    let mut jia = 0usize;
    let mut distinct_aptitudes = HashSet::new();

    for i in 0..10_000u64 {
        let pet =
            roll_guaranteed_bing_plus_pet(&data, i + 1, &mut rng).expect("roll hourly Bing+ pet");
        let (bd, expected_grade) = evaluate_pet_rating(&data, pet.aptitude, &pet.skills);
        assert_eq!(pet.grade, expected_grade);
        assert_eq!(pet.rating_score, bd.total_score);
        assert!(
            pet.grade >= Grade::Bing,
            "hourly spawn leaked sub-Bing grade {:?} (score={})",
            pet.grade,
            pet.rating_score
        );
        assert!(
            pet.rating_score >= data.pets.rating_formula.threshold_bing,
            "rating_score {} < Bing threshold",
            pet.rating_score
        );
        assert!(pet.tradable, "every Bing+ hourly summon must be tradable");

        seen_archetypes.insert(pet.archetype_id.clone());
        distinct_aptitudes.insert(pet.aptitude);
        match pet.grade {
            Grade::Bing => bing += 1,
            Grade::Yi => yi += 1,
            Grade::Jia => jia += 1,
            other => panic!("forbidden sub-Bing grade {other:?}"),
        }
    }

    assert_eq!(seen_archetypes.len(), 32);
    assert!(distinct_aptitudes.len() >= 45, "aptitude must stay richly varied");
    // Config targets: Bing 62%, Yi 30%, Jia 8% (+/- 3% tolerance across 10k draws)
    assert!((5_900..=6_500).contains(&bing), "bing={bing}");
    assert!((2_700..=3_300).contains(&yi), "yi={yi}");
    assert!((600..=1_050).contains(&jia), "jia={jia}");
}

#[test]
fn wild_generators_and_step_trigger_are_bit_identical_for_same_seed() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let mut r1 = DeterministicRng::new(0xCAFE_BABE_1234);
    let mut r2 = DeterministicRng::new(0xCAFE_BABE_1234);

    for i in 0..50u64 {
        assert_eq!(
            roll_wild_random_pet(&data, i, &mut r1).unwrap(),
            roll_wild_random_pet(&data, i, &mut r2).unwrap()
        );
        assert_eq!(
            roll_guaranteed_bing_plus_pet(&data, i, &mut r1).unwrap(),
            roll_guaranteed_bing_plus_pet(&data, i, &mut r2).unwrap()
        );
    }

    let h = &data.pet_realm.hidden_encounter;
    for step in 0..h.grace_steps {
        assert!(!roll_pet_realm_hidden_step_trigger(h, step, &mut r1));
    }
    assert!(roll_pet_realm_hidden_step_trigger(h, h.pity_steps, &mut r1));

    // Lure incense strictly lifts wild summon encounter rate over 5,000 samples
    let mut base_hits = 0usize;
    let mut lure_hits = 0usize;
    for _ in 0..5_000 {
        if roll_hidden_encounter_wild_pet_count(h, false, &mut r1) > 0 {
            base_hits += 1;
        }
        if roll_hidden_encounter_wild_pet_count(h, true, &mut r1) > 0 {
            lure_hits += 1;
        }
    }
    assert!(lure_hits > base_hits + 600, "lure_hits={lure_hits} vs base_hits={base_hits}");
}
