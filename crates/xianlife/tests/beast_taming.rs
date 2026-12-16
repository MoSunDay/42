use game_data::{GameData, Grade, PetSkillTier};
use xianlife::bonus_curve::compute_rank_bonus;
use xianlife::craft::beast_taming::{
    execute_tame_fuse_pets, execute_tame_learn_book, preview_book_taming, preview_pet_fusion,
};
use xianlife::craft::pet_rating_util::{
    evaluate_taming_pet_rating, TamingPetSnapshot, MAX_PET_SKILLS, MAX_PET_SPECIAL_SKILLS,
};
use xianlife::error::LifeError;
use xianlife::ports::{CraftContext, LifeProfile, LifeSkillKind, VigorState};
use xianlife::rng::derive_seed;
use xianlife::spec::load_embedded_spec;

fn make_ctx(
    spec: &xianlife::spec::LifeSkillSpec,
    profession: LifeSkillKind,
    rank: Option<u32>,
    season_score: u64,
    vigor: u32,
    is_commission: bool,
    seed: u64,
) -> CraftContext {
    let bonus = compute_rank_bonus(spec, rank, season_score);
    CraftContext {
        crafter_profile: LifeProfile {
            char_id: 88,
            profession: Some(profession),
            vigor: VigorState {
                current_vigor: vigor,
                ..VigorState::default()
            },
            season_score,
            lifetime_score: season_score,
            total_crafts: 0,
            best_rank: rank,
            last_respec_at_ms: None,
            ..LifeProfile::default()
        },
        crafter_name: "御灵大宗师".into(),
        bonus,
        is_commission,
        seed,
    }
}

fn sample_pet(
    data: &GameData,
    pet_id: u64,
    archetype_idx: usize,
    aptitude: u16,
    skills: Vec<String>,
) -> TamingPetSnapshot {
    let arch = &data.pets.archetypes[archetype_idx];
    let (bd, grade) = evaluate_taming_pet_rating(data, aptitude, &skills);
    TamingPetSnapshot {
        pet_id,
        archetype_id: arch.id.clone(),
        aptitude,
        skills,
        grade,
        rating_score: bd.total_score,
        generation: 0,
        burn_active: false,
        locked_for_commission: false,
    }
}

#[test]
fn beast_taming_book_guardrails_reject_burn_lock_high_special_and_duplicate_family() {
    let data = GameData::load_embedded().expect("game data");
    let spec = load_embedded_spec(&data).expect("spec");

    let low0 = data.pet_skills.general_families[0].low.id.clone();
    let high0 = data.pet_skills.general_families[0].high.id.clone();
    let low1 = data.pet_skills.general_families[1].low.id.clone();
    let special0 = data.pet_skills.special_skills[0].id.clone();

    let pet = sample_pet(&data, 1001, 0, 100, vec![low0.clone(), special0.clone()]);
    let ctx = make_ctx(&spec, LifeSkillKind::BeastTaming, Some(1), 5_000, 300, false, 77);

    // Reject wrong profession.
    let bad_prof = make_ctx(&spec, LifeSkillKind::EquipForge, Some(1), 5_000, 300, false, 77);
    assert!(matches!(
        execute_tame_learn_book(&spec, &data, &bad_prof, &pet, &low1, None, 50_000, 1),
        Err(LifeError::ProfessionMismatch { .. })
    ));
    // Reject High or Special book.
    assert!(matches!(
        execute_tame_learn_book(&spec, &data, &ctx, &pet, &high0, None, 50_000, 1),
        Err(LifeError::PetOperationRejected(_))
    ));
    assert!(matches!(
        execute_tame_learn_book(&spec, &data, &ctx, &pet, &special0, None, 50_000, 1),
        Err(LifeError::PetOperationRejected(_))
    ));
    // Reject same-family duplicate.
    assert!(matches!(
        execute_tame_learn_book(&spec, &data, &ctx, &pet, &low0, None, 50_000, 1),
        Err(LifeError::PetOperationRejected(_))
    ));
    // Reject burned pet and commission-locked pet (when not executing commission).
    let mut burned = pet.clone();
    burned.burn_active = true;
    assert!(matches!(
        execute_tame_learn_book(&spec, &data, &ctx, &burned, &low1, None, 50_000, 1),
        Err(LifeError::PetOperationRejected(_))
    ));
    let mut locked = pet.clone();
    locked.locked_for_commission = true;
    assert!(matches!(
        execute_tame_learn_book(&spec, &data, &ctx, &locked, &low1, None, 50_000, 1),
        Err(LifeError::PetOperationRejected(_))
    ));
    // Commission context IS allowed on the locked pet.
    let comm_ctx = make_ctx(&spec, LifeSkillKind::BeastTaming, Some(1), 5_000, 300, true, 77);
    assert!(execute_tame_learn_book(&spec, &data, &comm_ctx, &locked, &low1, Some(&special0), 50_000, 1).is_ok());
}

#[test]
fn beast_taming_book_heart_guard_matches_analytical_solution_over_10k_trials() {
    let data = GameData::load_embedded().expect("game data");
    let spec = load_embedded_spec(&data).expect("spec");

    let fams = &data.pet_skills.general_families;
    let special0 = data.pet_skills.special_skills[0].id.clone();
    let pet4 = sample_pet(
        &data,
        2001,
        0,
        104,
        vec![
            special0.clone(),
            fams[0].low.id.clone(),
            fams[1].low.id.clone(),
            fams[2].low.id.clone(),
        ],
    );
    let new_book = fams[3].low.id.clone();

    // Analytical preview verification:
    // 2->3: 40%->46%, 3->4: 25%->29.5%, 4->5: 0%->3.0%; protected weight 10000->7000 (18.9% overwrite risk).
    assert_eq!(preview_book_taming(&spec, 2, false, 0).open_slot_chance_bps, 4_000);
    assert_eq!(preview_book_taming(&spec, 2, false, 1_500).open_slot_chance_bps, 4_600);
    assert_eq!(preview_book_taming(&spec, 3, false, 1_500).open_slot_chance_bps, 2_950);
    let p4_top1 = preview_book_taming(&spec, 4, true, 1_500);
    assert_eq!(p4_top1.open_slot_chance_bps, 300);
    assert_eq!(p4_top1.protected_slot_weight, 7_000);
    assert_eq!(p4_top1.protected_overwrite_risk_bps, 1_891); // floor(7000 / 37000 * 10000)

    let trials = 10_000_u32;
    let mut opened_5th = 0_u32;
    let mut overwritten_protected = 0_u32;
    let mut overwrites_total = 0_u32;
    let mut seed = 0x1122_3344_u64;

    for _ in 0..trials {
        let ctx = make_ctx(&spec, LifeSkillKind::BeastTaming, Some(1), 5_000, 200, false, seed);
        let out = execute_tame_learn_book(
            &spec,
            &data,
            &ctx,
            &pet4,
            &new_book,
            Some(&special0),
            50_000,
            1,
        )
        .expect("learn book");
        seed = out.next_seed;
        if out.opened_new_slot {
            assert_eq!(out.next_pet.skills.len(), 5);
            assert!(out.preserved_protected_skill);
            opened_5th += 1;
        } else {
            assert_eq!(out.next_pet.skills.len(), 4);
            overwrites_total += 1;
            if out.replaced_skill_id.as_deref() == Some(special0.as_str()) {
                assert!(!out.preserved_protected_skill);
                overwritten_protected += 1;
            } else {
                assert!(out.preserved_protected_skill);
            }
        }
    }

    // 4->5 open slot expected ~3.0% (300/10000).
    assert!((220..=390).contains(&opened_5th), "opened_5th={opened_5th}");
    // Conditional protected overwrite rate expected 7000/37000 = 18.92% (never 0% hard-locked!).
    let cond_bps = (overwritten_protected as u64) * 10_000 / (overwrites_total as u64);
    assert!(
        (1_740..=2_050).contains(&cond_bps),
        "protected conditional overwrite {cond_bps} bps should match theoretical 1892 bps"
    );
}

#[test]
fn beast_taming_fusion_guardrails_lineage_and_10k_anti_monopoly_lift() {
    let data = GameData::load_embedded().expect("game data");
    let spec = load_embedded_spec(&data).expect("spec");
    let fams = &data.pet_skills.general_families;
    let sp0 = data.pet_skills.special_skills[0].id.clone();
    let sp1 = data.pet_skills.special_skills[1].id.clone();

    // Two 7-skill pre-padded Jia-grade parents with distinct skills (12 general + 2 special pool).
    let main_pet = sample_pet(
        &data,
        3001,
        0,
        214,
        vec![
            sp0.clone(),
            fams[0].high.id.clone(),
            fams[1].high.id.clone(),
            fams[2].high.id.clone(),
            fams[3].high.id.clone(),
            fams[4].high.id.clone(),
            fams[5].high.id.clone(),
        ],
    );
    let sub_pet = sample_pet(
        &data,
        3002,
        1,
        210,
        vec![
            sp1.clone(),
            fams[6].high.id.clone(),
            fams[7].high.id.clone(),
            fams[8].high.id.clone(),
            fams[9].high.id.clone(),
            fams[10].high.id.clone(),
            fams[11].high.id.clone(),
        ],
    );
    assert_eq!(main_pet.grade, Grade::Jia);
    assert_eq!(sub_pet.grade, Grade::Jia);

    // Reject self-fusion & burned parent.
    let ctx = make_ctx(&spec, LifeSkillKind::BeastTaming, Some(1), 5_000, 300, false, 42);
    assert!(matches!(
        execute_tame_fuse_pets(&spec, &data, &ctx, 4000, &main_pet, &main_pet, 100_000),
        Err(LifeError::PetOperationRejected(_))
    ));
    let mut burned_sub = sub_pet.clone();
    burned_sub.burn_active = true;
    assert!(matches!(
        execute_tame_fuse_pets(&spec, &data, &ctx, 4000, &main_pet, &burned_sub, 100_000),
        Err(LifeError::PetOperationRejected(_))
    ));

    // Preview confirms gentle bounds and caps.
    let prev_base = preview_pet_fusion(&spec, &data, &main_pet, &sub_pet, 0).expect("prev base");
    let prev_top1 = preview_pet_fusion(&spec, &data, &main_pet, &sub_pet, 1_500).expect("prev top1");
    assert!(prev_top1.aptitude_max >= prev_base.aptitude_max);
    assert!(prev_top1.special_inherit_bps <= 3_500);
    assert!(prev_top1.special_inherit_bps > prev_base.special_inherit_bps);
    assert!(prev_top1.general_inherit_tier1_bps - prev_base.general_inherit_tier1_bps <= 400);

    // 10,000-trial Monte Carlo comparing 0-score rookie, Top 10 (+1200 bps), and Top 1 (+1500 bps).
    let run_trials = |rank: Option<u32>, score: u64| -> (u32, u64) {
        let mut ge7 = 0_u32;
        let mut total_ev = 0_u64;
        for i in 0..10_000_u64 {
            let trial_seed = derive_seed(0xAAAA_0001, i);
            let c = make_ctx(&spec, LifeSkillKind::BeastTaming, rank, score, 200, false, trial_seed);
            let out = execute_tame_fuse_pets(&spec, &data, &c, 50_000 + i, &main_pet, &sub_pet, 50_000)
                .expect("fuse");
            assert!((2..=MAX_PET_SKILLS).contains(&out.offspring.skills.len()));
            let sp_cnt = out
                .offspring
                .skills
                .iter()
                .filter(|s| data.pet_skills.tier_of(s) == Some(PetSkillTier::Special))
                .count();
            assert!(sp_cnt <= MAX_PET_SPECIAL_SKILLS);
            assert!(out.offspring.aptitude >= 168, "double-Jia floor violated");
            assert_eq!(out.lineage.main_pet_id, main_pet.pet_id);
            assert_eq!(out.lineage.sub_pet_id, sub_pet.pet_id);
            if out.offspring.skills.len() >= 7 {
                ge7 += 1;
            }
            let base_val = match out.offspring.skills.len() {
                2 => 10_u64,
                3 => 18,
                4 => 32,
                5 => 60,
                6 => 120,
                7 => 260,
                8 => 550,
                _ => 1_200,
            };
            total_ev += base_val * (100 + 35 * (sp_cnt as u64)) * (out.offspring.aptitude as u64) / 10_000;
        }
        (ge7, total_ev)
    };

    let (base_ge7, base_ev) = run_trials(None, 0);
    let (_top10_ge7, top10_ev) = run_trials(Some(10), 2_000);
    let (top1_ge7, top1_ev) = run_trials(Some(1), 5_000);

    let ge7_lift_bps = ((top1_ge7 as i64 - base_ge7 as i64) * 10_000) / (base_ge7 as i64);
    let ev_lift_bps = ((top1_ev as i64 - base_ev as i64) * 10_000) / (base_ev as i64);
    let top_gap_bps = ((top1_ev as i64 - top10_ev as i64) * 10_000) / (top10_ev as i64);

    assert!(
        (1_000..=1_900).contains(&ge7_lift_bps),
        "Top 1 7+ skill lift {ge7_lift_bps} bps (base={base_ge7}, top1={top1_ge7}) should sit near +12%..+16%"
    );
    assert!(
        (1_000..=1_850).contains(&ev_lift_bps),
        "Top 1 fusion EV lift {ev_lift_bps} bps should sit in [+10%, +18%] anti-monopoly sweet spot"
    );
    assert!(
        top_gap_bps <= 350,
        "Top 1 vs Top 10 fusion EV gap {top_gap_bps} bps must stay gentle"
    );
}
