//! Exhaustive 32-archetype × 7-star (224 combinations) summon pet synthesis & 3-factor rating tests.

use std::collections::HashSet;

use game_data::{ChallengeStar, GameData, Grade, PetSkillTier};
use xiantier::{build_tiered_pet_blueprint, evaluate_pet_rating_pure, TierError};

#[test]
fn all_32_archetypes_across_7_stars_match_exact_grade_and_skill_rules() {
    let data = GameData::load_embedded().unwrap();
    assert!(
        data.pets.archetypes.len() >= 32,
        "expected >= 32 pet archetypes, got {}",
        data.pets.archetypes.len()
    );

    let mut tested_combos = 0usize;
    for (a_idx, arch) in data.pets.archetypes.iter().enumerate() {
        let mut prev_score = 0u16;
        for star in ChallengeStar::all() {
            let bp = build_tiered_pet_blueprint(
                &data,
                800_000 + (a_idx as u64) * 10 + star.as_u8() as u64,
                &arch.id,
                star,
                2026_1213 + a_idx as u64,
            )
            .expect("valid archetype must synthesize pet");
            tested_combos += 1;

            // 1. Exact 3-factor composite rating agreement
            let (recalc, recalc_grade) = evaluate_pet_rating_pure(&data, bp.aptitude, &bp.skills);
            assert_eq!(bp.rating_breakdown, recalc);
            assert_eq!(bp.rating_score, recalc.total_score);
            assert_eq!(bp.grade, recalc_grade);
            assert_eq!(
                bp.grade,
                star.base_grade(),
                "archetype '{}' at {:?} got grade {:?} (score={}) instead of {:?}",
                arch.id,
                star,
                bp.grade,
                bp.rating_score,
                star.base_grade()
            );

            // 2. Strict Pet System v2 skill slot invariants: <=9 skills, <=2 specials, 0 duplicate family
            assert!(!bp.skills.is_empty());
            assert!(bp.skills.len() <= data.pet_skills.max_skills_per_pet);
            let mut seen_families = HashSet::new();
            let mut special_count = 0usize;
            for sid in &bp.skills {
                let entry = data
                    .pet_skills
                    .find_skill(sid)
                    .unwrap_or_else(|| panic!("unknown pet skill '{sid}'"));
                assert!(
                    seen_families.insert(entry.family_id),
                    "duplicate family '{}' on archetype '{}' at {:?}",
                    entry.family_id,
                    arch.id,
                    star
                );
                if entry.tier == PetSkillTier::Special {
                    special_count += 1;
                }
            }
            assert!(special_count <= data.pet_skills.max_special_skills_per_pet);

            // 3. Anchor assertions for 1★ 戊-, 6★ 甲, 7★ 甲+
            match star {
                ChallengeStar::Star1WuMinus => {
                    assert_eq!(bp.grade, Grade::Wu);
                    assert!(!bp.burn_active);
                    assert_eq!(special_count, 0);
                }
                ChallengeStar::Star6Jia => {
                    assert_eq!(bp.grade, Grade::Jia);
                    assert!(!bp.burn_active);
                    assert!(bp.rating_score >= data.pets.rating_formula.threshold_jia);
                }
                ChallengeStar::Star7JiaPlus => {
                    assert_eq!(bp.grade, Grade::Jia);
                    assert!(bp.burn_active, "7★ 甲+ pet must enable burn_active (燃魂 +10%)");
                    assert_eq!(bp.skills.len(), 9);
                    assert_eq!(special_count, 2);
                    assert!(
                        bp.rating_score >= 270,
                        "7★ 甲+ pet '{}' score {} too low",
                        arch.id,
                        bp.rating_score
                    );
                }
                _ => {
                    assert!(!bp.burn_active);
                }
            }

            if star != ChallengeStar::Star1WuMinus {
                assert!(
                    bp.rating_score >= prev_score,
                    "rating score regressed for '{}' at {:?}: {} < {}",
                    arch.id,
                    star,
                    bp.rating_score,
                    prev_score
                );
            }
            prev_score = bp.rating_score;
        }
    }

    assert!(tested_combos >= 224, "must verify >= 224 combos, got {tested_combos}");
}

#[test]
fn pet_builder_is_deterministic_and_rejects_unknown_archetype() {
    let data = GameData::load_embedded().unwrap();
    let p1 = build_tiered_pet_blueprint(&data, 1, "pet_yunling", ChallengeStar::Star7JiaPlus, 77).unwrap();
    let p2 = build_tiered_pet_blueprint(&data, 1, "pet_yunling", ChallengeStar::Star7JiaPlus, 77).unwrap();
    assert_eq!(p1, p2);

    let err = build_tiered_pet_blueprint(&data, 1, "pet_nonexistent", ChallengeStar::Star4Bing, 77)
        .unwrap_err();
    assert!(matches!(err, TierError::UnknownPetArchetype(_)));
}
