//! Standalone dependency-isolation, deterministic PRNG, readiness & dialogue catalog tests for `crates/xiantier`.

use game_data::{ChallengeStar, DialogueChallengeKind, EquipSlot, GameData, Grade, PetRole};
use shared_proto::{
    CombatStats, EquipSnapshot, GameErrorCode, ItemContainer, PetRatingBreakdown, PetSnapshot,
};
use xiantier::rng::{derive_seed, fnv1a_64, next_u64, roll_bps, roll_index, roll_range_u32};
use xiantier::{
    allowed_stars_for_challenge, assert_locked_instance_star, build_all_tier_preview_cards,
    error_code, evaluate_party_readiness, parse_star_token_for_challenge, preserved_pet_min_grade,
    recommend_star_for_score, resolve_and_validate_star, score_character_loadout, stage_offset_bps,
    CharLoadoutScore, PartyReadinessHint, TierError, BPS_SCALE, MAX_RARE_TREASURE_MULT_BPS_CAP,
    XIANTIER_CONTRACT_VERSION,
};

#[test]
fn cargo_toml_enforces_zero_io_and_zero_forbidden_dependencies() {
    let manifest = include_str!("../Cargo.toml");
    for forbidden in [
        "game-server",
        "game-client",
        "game-ai",
        "game-core",
        "turso",
        "tokio",
        "wgpu",
        "egui",
        "rayon",
        "reqwest",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "crates/xiantier/Cargo.toml must NEVER depend on forbidden crate '{forbidden}'"
        );
    }
    assert_eq!(XIANTIER_CONTRACT_VERSION, 1);
    assert_eq!(BPS_SCALE, 10_000);
    assert_eq!(MAX_RARE_TREASURE_MULT_BPS_CAP, 22_000);
}

#[test]
fn pure_rng_is_bit_deterministic_and_bounded() {
    let s0 = derive_seed(0xCAFE_BABE, fnv1a_64(b"star_mansion"));
    let (s1, v1) = next_u64(s0);
    let (s1_b, v1_b) = next_u64(s0);
    assert_eq!((s1, v1), (s1_b, v1_b));

    let mut cur = s1;
    for _ in 0..64 {
        let (n, r) = roll_range_u32(cur, 118, 130);
        assert!((118..=130).contains(&r));
        let (n2, idx) = roll_index(n, 6);
        assert!(idx < 6);
        let (n3, always) = roll_bps(n2, BPS_SCALE);
        assert!(always);
        let (n4, never) = roll_bps(n3, 0);
        assert!(!never);
        cur = n4;
    }
}

#[test]
fn preview_cards_and_dialogue_catalog_cover_all_seven_stars_and_challenges() {
    let data = GameData::load_embedded().unwrap();
    let empty_score = score_character_loadout(&[], &[]);
    assert_eq!(recommend_star_for_score(empty_score), ChallengeStar::Star1WuMinus);

    let cards = build_all_tier_preview_cards(&data, empty_score).unwrap();
    assert_eq!(cards.len(), 7);
    assert_eq!(cards[0].tiangan_badge, "戊-");
    assert_eq!(cards[0].gem_level, 0);
    assert_eq!(cards[0].gem_summary, "0 宝石");
    assert_eq!(cards[5].tiangan_badge, "甲");
    assert_eq!(cards[5].gem_level, 6);
    assert!(!cards[5].burn_active);
    assert_eq!(cards[6].tiangan_badge, "甲+");
    assert_eq!(cards[6].gem_level, 10);
    assert!(cards[6].burn_active && cards[6].potential_active);

    for kind in DialogueChallengeKind::all() {
        let allowed = allowed_stars_for_challenge(&data, kind).unwrap();
        assert_eq!(allowed.len(), 7);
        let default_star = resolve_and_validate_star(&data, kind, None).unwrap();
        assert!(allowed.contains(&default_star));
        let parsed = parse_star_token_for_challenge(&data, kind, "甲+").unwrap();
        assert_eq!(parsed, ChallengeStar::Star7JiaPlus);
    }

    assert_eq!(
        preserved_pet_min_grade(&data, DialogueChallengeKind::PetRealmHourlyBoss).unwrap(),
        Some(Grade::Bing)
    );
    assert_eq!(
        stage_offset_bps(&data, DialogueChallengeKind::FivePeaksPurge, 1, 5).unwrap(),
        9_300
    );
    assert_eq!(
        stage_offset_bps(&data, DialogueChallengeKind::FivePeaksPurge, 5, 5).unwrap(),
        10_700
    );

    let lock_err = assert_locked_instance_star(
        &data,
        DialogueChallengeKind::FivePeaksPurge,
        ChallengeStar::Star1WuMinus,
        Some(ChallengeStar::Star7JiaPlus),
    )
    .unwrap_err();
    assert_eq!(error_code(&lock_err), GameErrorCode::BadRequest);
    assert!(matches!(lock_err, TierError::MultiStageStarLocked { .. }));
}

#[test]
fn readiness_scoring_aligns_jia_and_jia_plus_loadouts() {
    let make_slot = |slot: EquipSlot, grade: Grade, gem_level: u8, burn: bool, pot: bool| EquipSnapshot {
        item_id: 1,
        item_def_id: "eq".into(),
        slot,
        name: "装备".into(),
        grade,
        appearance_id: "app".into(),
        identified: true,
        primary_value: 100,
        secondary_value: 80,
        affixes: vec![],
        gem_kind: None,
        gem_level,
        potential_active: pot,
        activated_war_epoch: None,
        extension_charges: 0,
        burn_active: burn,
        burn_war_epoch: None,
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment: None,
        tradable: true,
        equipped: true,
        container: ItemContainer::Equipped,
        crafter_name: None,
        crafter_badge: None,
        guaranteed_min_grade: None,
    };
    let slots = [
        EquipSlot::Weapon,
        EquipSlot::Helmet,
        EquipSlot::Armor,
        EquipSlot::Necklace,
        EquipSlot::Belt,
        EquipSlot::Boots,
    ];
    let jia_pet = |burn: bool| PetSnapshot {
        pet_id: 1,
        archetype_id: "pet_yunling".into(),
        name: "云灵团".into(),
        role: PetRole::SpeedSupport,
        grade: Grade::Jia,
        aptitude: 128,
        traits: vec![],
        skills: vec![],
        rating_score: 260,
        rating_breakdown: PetRatingBreakdown::default(),
        generation: 1,
        burn_active: burn,
        burn_war_epoch: None,
        stats: CombatStats::default(),
        loadout_slot: Some(0),
        tradable: !burn,
    };

    let jia_gear: Vec<_> = slots.iter().map(|&s| make_slot(s, Grade::Jia, 6, false, false)).collect();
    let jia_score = score_character_loadout(&jia_gear, &[jia_pet(false)]);
    assert_eq!(recommend_star_for_score(jia_score), ChallengeStar::Star6Jia);
    assert_eq!(evaluate_party_readiness(jia_score, ChallengeStar::Star6Jia), PartyReadinessHint::Matched);

    let jia_plus_gear: Vec<_> = slots.iter().map(|&s| make_slot(s, Grade::Jia, 10, true, true)).collect();
    let jia_plus_score: CharLoadoutScore = score_character_loadout(&jia_plus_gear, &[jia_pet(true)]);
    assert_eq!(recommend_star_for_score(jia_plus_score), ChallengeStar::Star7JiaPlus);
    assert_eq!(evaluate_party_readiness(jia_plus_score, ChallengeStar::Star7JiaPlus), PartyReadinessHint::Matched);
}
