//! Unit tests for the 3-factor Pet Composite Rating (`天资 + 技能个数 + 技能等级 = 甲/乙/丙/丁/戊`),
//! 9-skill / 2-special / zero-same-family invariants, passive stat scaling, and Burn `+10%`.

use game_core::{
    build_rated_pet, compute_character_stats, compute_pet_stats_full, evaluate_pet_rating,
    generate_equipment, normalize_and_dedup_skills, validate_pet_skill_slots, DeterministicRng,
};
use game_data::{ClassId, EquipSlot, GameData, Grade};

fn s(v: &str) -> String {
    v.to_string()
}

#[test]
fn three_factor_pet_rating_matches_all_canonical_boundary_cases() {
    let data = GameData::load_embedded().unwrap();

    // 1. Starter rough blank: apt 107 + 2 low -> Wu
    let (b1, g1) = evaluate_pet_rating(&data, 107, &[s("p_phys_crit_low"), s("p_might_low")]);
    assert_eq!(g1, Grade::Wu);
    assert_eq!(b1.total_score, 28);

    // 2. Max aptitude 220 + only 2 low skills -> Bing (cannot cheese Yi/Jia on aptitude alone!)
    let (b2, g2) = evaluate_pet_rating(&data, 220, &[s("p_phys_crit_low"), s("p_might_low")]);
    assert_eq!(b2.aptitude_score, 100);
    assert_eq!(b2.total_score, 122);
    assert_eq!(g2, Grade::Bing);

    // 3. Low aptitude 112 + 9-skill full-high double-special -> Yi (cannot reach Jia without good aptitude!)
    let full9 = vec![
        s("sp_blade_tempest"),
        s("sp_dragon_rend"),
        s("p_phys_crit_high"),
        s("p_ambush_high"),
        s("p_lifesteal_high"),
        s("p_might_high"),
        s("p_vitality_high"),
        s("p_iron_guard_high"),
        s("p_revive_lotus_high"),
    ];
    let (b3, g3) = evaluate_pet_rating(&data, 112, &full9);
    assert_eq!(b3.skill_count_score, 90);
    assert_eq!(b3.skill_tier_score, 110);
    assert_eq!(g3, Grade::Yi);

    // 4. Mid-apt 170 + 6 skills (5 low + 1 special) = 145 (Bing) -> upgrade 3 lows (+21) = 166 (Yi!)
    let pre_pill = vec![
        s("sp_blade_tempest"),
        s("p_phys_crit_low"),
        s("p_ambush_low"),
        s("p_lifesteal_low"),
        s("p_might_low"),
        s("p_vitality_low"),
    ];
    let (b4_pre, g4_pre) = evaluate_pet_rating(&data, 170, &pre_pill);
    assert_eq!(b4_pre.total_score, 145);
    assert_eq!(g4_pre, Grade::Bing);

    let post_pill = vec![
        s("sp_blade_tempest"),
        s("p_phys_crit_high"),
        s("p_ambush_high"),
        s("p_lifesteal_high"),
        s("p_might_low"),
        s("p_vitality_low"),
    ];
    let (b4_post, g4_post) = evaluate_pet_rating(&data, 170, &post_pill);
    assert_eq!(b4_post.total_score, 166);
    assert_eq!(g4_post, Grade::Yi);

    // 5. Endgame apex: apt 220 + 9 skills (7 high + 2 special) = 300 (Jia)
    let (b5, g5) = evaluate_pet_rating(&data, 220, &full9);
    assert_eq!(b5.total_score, 300);
    assert_eq!(g5, Grade::Jia);
}

#[test]
fn skill_slot_validator_enforces_9_max_2_specials_and_no_same_family_overlap() {
    let data = GameData::load_embedded().unwrap();

    // Same-family Low + High rejected
    assert!(validate_pet_skill_slots(
        &data,
        &[s("p_phys_crit_low"), s("p_phys_crit_high")]
    )
    .is_err());

    // 3 special skills rejected (cap = 2)
    assert!(validate_pet_skill_slots(
        &data,
        &[s("sp_blade_tempest"), s("sp_dragon_rend"), s("sp_karma_duality")]
    )
    .is_err());

    // 10 skills rejected (cap = 9)
    let ten = vec![
        s("p_phys_crit_low"),
        s("p_phys_combo_low"),
        s("p_ambush_low"),
        s("p_lifesteal_low"),
        s("p_might_low"),
        s("p_pursuit_low"),
        s("p_momentum_low"),
        s("p_vengeance_low"),
        s("p_vitality_low"),
        s("p_iron_guard_low"),
    ];
    assert!(validate_pet_skill_slots(&data, &ten).is_err());

    // normalize_and_dedup_skills prefers High over Low and caps at 2 specials / 9 total
    let messy = vec![
        s("p_phys_crit_low"),
        s("sp_blade_tempest"),
        s("p_phys_crit_high"),
        s("sp_dragon_rend"),
        s("sp_karma_duality"),
        s("p_might_low"),
    ];
    let norm = normalize_and_dedup_skills(&data, &messy);
    assert_eq!(norm.len(), 4);
    assert!(norm.contains(&s("p_phys_crit_high")));
    assert!(!norm.contains(&s("p_phys_crit_low")));
    assert!(!norm.contains(&s("sp_karma_duality")));
}

#[test]
fn passive_skills_and_burn_10pct_scale_stats_cleanly_while_staying_below_potential_hero() {
    let data = GameData::load_embedded().unwrap();
    let plain = compute_pet_stats_full(&data, "pet_cangyuan_chi", 220, &[], false).unwrap();
    let with_passives = compute_pet_stats_full(
        &data,
        "pet_cangyuan_chi",
        220,
        &[
            s("p_vitality_high"),
            s("p_might_high"),
            s("p_iron_guard_high"),
            s("p_swift_high"),
            s("p_phys_crit_high"),
            s("p_clear_mind_high"),
        ],
        false,
    )
    .unwrap();
    let burned = compute_pet_stats_full(
        &data,
        "pet_cangyuan_chi",
        220,
        &[
            s("p_vitality_high"),
            s("p_might_high"),
            s("p_iron_guard_high"),
            s("p_swift_high"),
            s("p_phys_crit_high"),
            s("p_clear_mind_high"),
        ],
        true,
    )
    .unwrap();

    assert!(with_passives.hp > plain.hp);
    assert!(with_passives.patk > plain.patk);
    assert!(with_passives.pdef > plain.pdef);
    assert!(with_passives.spd > plain.spd);
    assert_eq!(with_passives.crit_pct, 20);
    assert_eq!(with_passives.seal_resist_pct, 20);

    // Burn boosts all 7 base stats by exactly +10%
    assert_eq!(burned.hp, (with_passives.hp as f32 * 1.10).round() as u32);
    assert_eq!(burned.mp, (with_passives.mp as f32 * 1.10).round() as u32);
    assert_eq!(burned.patk, (with_passives.patk as f32 * 1.10).round() as u32);
    assert_eq!(burned.spd, (with_passives.spd as f32 * 1.10).round() as u32);

    // Even burned max-aptitude Jia pet stays weaker than a fully-built (Jia gear + Lv10 gem + Jia enlightenment) Tianjian hero!
    let mut rng = DeterministicRng::new(77);
    let yanyang_max = data
        .enlightenment
        .schools
        .iter()
        .find(|s| s.school == game_data::EnlightenmentSchool::Yanyang)
        .map(|s| s.ranges.jia.max)
        .unwrap_or(82);
    let pot10_gear: Vec<_> = EquipSlot::all()
        .into_iter()
        .enumerate()
        .map(|(i, slot)| {
            let mut eq = generate_equipment(&data, (i + 1) as u64, slot, Grade::Jia, &mut rng).unwrap();
            eq.equipped = true;
            eq.gem_level = 10;
            eq.gem_kind = Some(data.gems.gems.iter().find(|g| g.allowed_slots.contains(&slot)).unwrap().kind);
            eq.potential_state = game_core::PotentialState::Active {
                activated_war_epoch: 1,
                extension_charges: 0,
            };
            let mut snap = eq.to_snapshot();
            snap.enlightenment = Some(shared_proto::EnlightenmentView {
                school: game_data::EnlightenmentSchool::Yanyang,
                grade: Grade::Jia,
                value: yanyang_max,
            });
            snap
        })
        .collect();
    let pot10_hero = compute_character_stats(&data, ClassId::Tianjian, &pot10_gear).unwrap();
    assert!(burned.patk < pot10_hero.patk, "burned pet patk {} vs hero {}", burned.patk, pot10_hero.patk);
    assert!(burned.hp < pot10_hero.hp, "burned pet hp {} vs hero {}", burned.hp, pot10_hero.hp);

    // build_rated_pet & burn lock check
    let mut pet = build_rated_pet(
        &data,
        9001,
        "pet_yujiao_qilin",
        212,
        vec![
            s("sp_blade_tempest"),
            s("sp_bastion_oath"),
            s("p_phys_crit_high"),
            s("p_vitality_high"),
            s("p_iron_guard_high"),
            s("p_ambush_high"),
            s("p_revive_lotus_high"),
        ],
        2,
    )
    .unwrap();
    assert_eq!(pet.grade, Grade::Jia);
    assert!(pet.assert_tradable().is_ok());
    pet.burn_active = true;
    pet.recalculate_rating(&data);
    assert_eq!(pet.grade, Grade::Jia);
    assert!(pet.assert_tradable().is_err());
}
