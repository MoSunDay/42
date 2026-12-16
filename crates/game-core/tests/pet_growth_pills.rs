//! Unit tests for Pet Upgrade Pills (化灵丹: random Low -> High + dynamic 3-factor re-grade)
//! and Low Pet Skill Books (低级灵诀: pre-fusion padding).

use game_core::{
    apply_skill_upgrade_pill, build_rated_pet, learn_low_pet_book, list_upgradable_low_skills,
    DeterministicRng,
};
use game_data::{GameData, Grade};

fn s(v: &str) -> String {
    v.to_string()
}

#[test]
fn upgrade_pill_promotes_random_low_to_high_preserves_specials_and_upgrades_grade() {
    let data = GameData::load_embedded().unwrap();
    // Apt 170 + 6 skills (1 special + 5 low) = 145 score (Bing).
    // Feeding 3 pills adds +21 score -> 166 score (Yi!).
    let mut pet = build_rated_pet(
        &data,
        501,
        "pet_jianzhong_spirit",
        170,
        vec![
            s("sp_blade_tempest"),
            s("p_phys_crit_low"),
            s("p_might_low"),
            s("p_vitality_low"),
            s("p_ambush_low"),
            s("p_lifesteal_low"),
        ],
        2,
    )
    .unwrap();
    assert_eq!(pet.grade, Grade::Bing);
    assert_eq!(pet.rating_score, 145);
    assert_eq!(list_upgradable_low_skills(&data, &pet).len(), 5);

    let initial_stats = pet.compute_stats(&data).unwrap();
    let mut pills = 10u32;
    let mut rng = DeterministicRng::new(20_26_06);

    for step in 1..=5 {
        let out = apply_skill_upgrade_pill(&data, &mut pet, &mut pills, &mut rng).unwrap();
        assert_eq!(out.new_rating_score, out.old_rating_score + 7);
        assert!(out.from_skill_id.ends_with("_low"));
        assert!(out.to_skill_id.ends_with("_high"));
        assert_eq!(pet.skills.len(), 6);
        // Special skill stays untouched at slot 0!
        assert_eq!(pet.skills[0], "sp_blade_tempest");
        if step == 3 {
            assert_eq!(out.new_grade, Grade::Yi);
            assert!(pet.tradable);
        }
    }

    assert_eq!(pills, 5);
    assert_eq!(pet.rating_score, 145 + 35);
    let final_stats = pet.compute_stats(&data).unwrap();
    assert!(final_stats.hp > initial_stats.hp);
    assert!(final_stats.patk > initial_stats.patk);
    assert_eq!(final_stats.crit_pct, 20);

    // No low skills left -> must reject WITHOUT consuming remaining pills!
    assert!(apply_skill_upgrade_pill(&data, &mut pet, &mut pills, &mut rng).is_err());
    assert_eq!(pills, 5);
}

#[test]
fn upgrade_pill_distribution_across_multiple_low_skills_is_uniform() {
    let data = GameData::load_embedded().unwrap();
    let base = build_rated_pet(
        &data,
        502,
        "pet_jiuwei_fox",
        110,
        vec![
            s("sp_ninefold_flare"),
            s("p_magic_amp_low"),
            s("p_magic_crit_low"),
            s("p_magic_combo_low"),
        ],
        1,
    )
    .unwrap();

    let mut rng = DeterministicRng::new(9991);
    let mut hits = [0u32; 4];
    for _ in 0..900 {
        let mut p = base.clone();
        let mut pills = 1;
        let out = apply_skill_upgrade_pill(&data, &mut p, &mut pills, &mut rng).unwrap();
        hits[out.slot_idx] += 1;
    }
    // Slot 0 is special skill -> NEVER picked
    assert_eq!(hits[0], 0);
    // Slots 1, 2, 3 each picked roughly ~300 times (+/- 55)
    for (idx, &hit_count) in hits.iter().enumerate().skip(1) {
        assert!((245..=355).contains(&hit_count), "slot {idx} hits = {}", hit_count);
    }
}

#[test]
fn low_pet_book_validates_tier_dedup_and_supports_padding() {
    let data = GameData::load_embedded().unwrap();
    let mut pet = build_rated_pet(
        &data,
        503,
        "pet_cangyuan_chi",
        105,
        vec![s("p_phys_crit_high"), s("p_might_low")],
        1,
    )
    .unwrap();

    let mut books = 5u32;
    let mut rng = DeterministicRng::new(777);

    // Reject High book, Special book, and same-family Low book without consuming books
    assert!(learn_low_pet_book(&data, &mut pet, "p_ambush_high", &mut books, &mut rng).is_err());
    assert!(learn_low_pet_book(&data, &mut pet, "sp_dragon_rend", &mut books, &mut rng).is_err());
    assert!(learn_low_pet_book(&data, &mut pet, "p_phys_crit_low", &mut books, &mut rng).is_err());
    assert_eq!(books, 5);

    // Valid new Low book succeeds and consumes 1 book
    let res = learn_low_pet_book(&data, &mut pet, "p_ambush_low", &mut books, &mut rng).unwrap();
    assert_eq!(books, 4);
    assert_eq!(res.learned_skill_id, "p_ambush_low");
    assert!(pet.skills.contains(&s("p_ambush_low")));
}
