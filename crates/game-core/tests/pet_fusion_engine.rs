//! Deterministic unit & 10,000-trial Monte Carlo verification tests for Pet Fusion (合宠 / 炼灵).

use std::collections::HashSet;

use game_core::{
    build_rated_pet, evaluate_pet_rating, fuse_pets, preview_fusion, DeterministicRng,
    FUSION_DOUBLE_JIA_MIN_APTITUDE, FUSION_MIN_SKILLS, FUSION_SILVER_COST, MAX_PET_SKILLS,
    MAX_PET_SPECIAL_SKILLS,
};
use game_data::{GameData, Grade, PetSkillTier};

fn s(v: &str) -> String {
    v.to_string()
}

#[test]
fn fusion_rejects_same_pet_burned_parent_and_insufficient_silver() {
    let data = GameData::load_embedded().unwrap();
    let mut main = build_rated_pet(
        &data,
        1,
        "pet_jianzhong_spirit",
        112,
        vec![s("sp_blade_tempest"), s("p_phys_crit_low"), s("p_might_low"), s("p_ambush_low")],
        1,
    )
    .unwrap();
    let sub = build_rated_pet(
        &data,
        2,
        "pet_baize_deer",
        110,
        vec![s("sp_bastion_oath"), s("p_vitality_low"), s("p_iron_guard_low"), s("p_fortitude_low")],
        1,
    )
    .unwrap();

    let mut rng = DeterministicRng::new(42);
    let mut silver = 100_000;

    // 1. Same pet rejected
    assert!(fuse_pets(&data, 99, &main, &main, &mut silver, &mut rng).is_err());
    assert_eq!(silver, 100_000);

    // 2. Burned parent rejected (anti-evasion!)
    main.burn_active = true;
    assert!(preview_fusion(&data, &main, &sub).is_err());
    assert!(fuse_pets(&data, 99, &main, &sub, &mut silver, &mut rng).is_err());
    assert_eq!(silver, 100_000);
    main.burn_active = false;

    // 3. Insufficient silver rejected without mutating silver
    let mut broke = FUSION_SILVER_COST - 1;
    assert!(fuse_pets(&data, 99, &main, &sub, &mut broke, &mut rng).is_err());
    assert_eq!(broke, FUSION_SILVER_COST - 1);
}

#[test]
fn fusion_preview_detects_overlapping_families_and_prefers_high_tier_on_dedup() {
    let data = GameData::load_embedded().unwrap();
    let main = build_rated_pet(
        &data,
        10,
        "pet_cangyuan_chi",
        115,
        vec![s("sp_dragon_rend"), s("p_phys_crit_low"), s("p_lifesteal_high")],
        1,
    )
    .unwrap();
    let sub = build_rated_pet(
        &data,
        11,
        "pet_yujiao_qilin",
        120,
        vec![s("sp_blade_tempest"), s("p_phys_crit_high"), s("p_vitality_low")],
        1,
    )
    .unwrap();

    let prev = preview_fusion(&data, &main, &sub).unwrap();
    assert_eq!(prev.overlapping_families, vec![s("p_phys_crit")]);
    assert!(prev.merged_skill_pool.contains(&s("p_phys_crit_high")));
    assert!(!prev.merged_skill_pool.contains(&s("p_phys_crit_low")));
    assert_eq!(prev.candidate_special_skills.len(), 2);
    assert!(prev.aptitude_min <= prev.aptitude_max);
    assert!(prev.min_possible_grade <= prev.max_possible_grade);
}

#[test]
fn monte_carlo_10000_fusions_enforce_9_cap_2_specials_3factor_grade_and_double_jia_floor() {
    let data = GameData::load_embedded().unwrap();
    // Two rich Jia parents with 3 distinct specials across them and 12 distinct general skills
    let main = build_rated_pet(
        &data,
        100,
        "pet_yujiao_qilin",
        214,
        vec![
            s("sp_blade_tempest"),
            s("sp_dragon_rend"),
            s("p_phys_crit_high"),
            s("p_ambush_high"),
            s("p_lifesteal_high"),
            s("p_might_high"),
            s("p_vitality_high"),
            s("p_iron_guard_high"),
        ],
        2,
    )
    .unwrap();
    let sub = build_rated_pet(
        &data,
        101,
        "pet_baize_deer",
        210,
        vec![
            s("sp_bastion_oath"),
            s("p_fortitude_high"),
            s("p_magic_ward_high"),
            s("p_opening_barrier_high"),
            s("p_thorns_high"),
            s("p_clear_mind_high"),
            s("p_revive_lotus_high"),
            s("p_judgment_high"),
        ],
        3,
    )
    .unwrap();
    assert_eq!(main.grade, Grade::Jia);
    assert_eq!(sub.grade, Grade::Jia);

    let mut rng = DeterministicRng::new(2026_1211);
    let mut main_arch_hits = 0u32;
    let mut count_hist = [0u32; 10];
    let mut double_special_hits = 0u32;

    for i in 0..10_000u64 {
        let mut silver = FUSION_SILVER_COST;
        let out = fuse_pets(&data, 10_000 + i, &main, &sub, &mut silver, &mut rng).unwrap();
        assert_eq!(silver, 0);
        assert_eq!(out.offspring.generation, 4);
        assert_eq!(out.consumed_pet_ids, [100, 101]);

        let pet = &out.offspring;
        assert!(pet.aptitude >= FUSION_DOUBLE_JIA_MIN_APTITUDE);
        assert!(pet.aptitude <= data.pets.rating_formula.aptitude_max);
        assert!(pet.skills.len() >= FUSION_MIN_SKILLS && pet.skills.len() <= MAX_PET_SKILLS);
        count_hist[pet.skills.len()] += 1;

        if pet.archetype_id == "pet_yujiao_qilin" {
            main_arch_hits += 1;
        }

        // Verify zero same-family collisions and <= 2 specials
        let mut fams = HashSet::new();
        let mut sp_cnt = 0usize;
        for sid in &pet.skills {
            let entry = data.pet_skills.find_skill(sid).unwrap();
            assert!(fams.insert(entry.family_id));
            if entry.tier == PetSkillTier::Special {
                sp_cnt += 1;
            }
        }
        assert!(sp_cnt <= MAX_PET_SPECIAL_SKILLS);
        if sp_cnt == 2 {
            double_special_hits += 1;
        }

        // Grade & tradability strictly match 3-factor composite rating
        let (bd, expected_grade) = evaluate_pet_rating(&data, pet.aptitude, &pet.skills);
        assert_eq!(pet.grade, expected_grade);
        assert_eq!(pet.rating_score, bd.total_score);
        assert_eq!(pet.tradable, expected_grade.is_tradable());
    }

    // 65% main archetype ratio within statistical tolerance [62%, 68%]
    assert!((6200..=6800).contains(&main_arch_hits), "main_arch_hits={main_arch_hits}");
    // 9-skill apex hits exist and are rare-but-reachable (> 0 and < 40%)
    assert!(count_hist[9] > 50 && count_hist[9] < 4000, "hist={count_hist:?}");
    assert!(double_special_hits > 1000, "double_special_hits={double_special_hits}");
}
