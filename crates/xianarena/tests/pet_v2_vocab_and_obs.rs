//! Verification for TODO #16 (`xianarena`): 86-skill + 32-species + Tiangan semantic vocab & obs encoder.

use game_core::evaluate_pet_rating;
use game_data::{GameData, Grade, PetRole, PetSkillTier};
use shared_proto::{CombatStats, PetSnapshot};
use xianarena::mechanics::{
    build_pet_v2_semantic_vocab, encode_pet_v2_observation, grade_to_tiangan_idx, tiangan_one_hot,
    PET_V2_OBS_DIM,
};

#[test]
fn xianarena_vocab_covers_all_86_pet_skills_32_species_and_tiangan_grades() {
    let data = GameData::load_embedded().expect("GameData");
    let vocab = build_pet_v2_semantic_vocab(&data);

    assert_eq!(vocab.skills.len(), 86, "must cover all 76 general + 10 special pet skills");
    assert_eq!(vocab.skill_to_token.len(), 86);
    assert_eq!(vocab.species.len(), 32, "must cover all 32 original pet species");
    assert_eq!(vocab.species_to_idx.len(), 32);
    assert_eq!(vocab.tiangan_labels, ["戊", "丁", "丙", "乙", "甲"]);

    let low_c = vocab.skills.iter().filter(|s| s.tier == PetSkillTier::Low).count();
    let high_c = vocab.skills.iter().filter(|s| s.tier == PetSkillTier::High).count();
    let sp_c = vocab.skills.iter().filter(|s| s.tier == PetSkillTier::Special).count();
    assert_eq!((low_c, high_c, sp_c), (38, 38, 10));

    assert_eq!(grade_to_tiangan_idx(Grade::Wu), 0);
    assert_eq!(grade_to_tiangan_idx(Grade::Jia), 4);
    assert_eq!(tiangan_one_hot(Grade::Jia), [0.0, 0.0, 0.0, 0.0, 1.0]);

    let skills: Vec<String> = vec![
        "p_perception_high",
        "p_judgment_high",
        "p_exorcism_high",
        "p_ambush_high",
        "p_phys_combo_high",
        "p_phys_crit_high",
        "p_lifesteal_low",
        "sp_dragon_rend",
        "sp_karma_duality",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    let (bd, grade) = evaluate_pet_rating(&data, 120, &skills);
    let snap = PetSnapshot {
        pet_id: 99,
        archetype_id: "pet_cangyuan_chi".into(),
        name: "满技苍渊螭灵".into(),
        role: PetRole::PhysicalBurst,
        grade,
        aptitude: 120,
        traits: Vec::new(),
        skills,
        rating_score: bd.total_score,
        rating_breakdown: bd,
        generation: 3,
        burn_active: true,
        burn_war_epoch: Some(2),
        stats: CombatStats::default(),
        loadout_slot: Some(0),
        tradable: false,
    };

    let obs = encode_pet_v2_observation(&data, &snap);
    assert_eq!(obs.len(), PET_V2_OBS_DIM);
    assert!(obs.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert_eq!(obs[grade_to_tiangan_idx(grade)], 1.0);
    assert_eq!(obs[10], 1.0, "burn_active flag must be encoded");
    assert_eq!(obs[13], 1.0, "9/9 skills must saturate slot ratio");
    assert_eq!(obs[22], 1.0, "perception encoded");
    assert_eq!(obs[24], 1.0, "judgment encoded");
    assert_eq!(obs[26], 1.0, "exorcism encoded");
    assert_eq!(obs[28], 1.0, "ambush encoded");
    assert_eq!(obs[31], 1.0, "special skill presence encoded");
}
