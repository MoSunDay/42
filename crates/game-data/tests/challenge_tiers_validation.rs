use game_data::{
    validate_game_data, ChallengeStar, DialogueChallengeKind, GameData, Grade, TomlBundle,
    MAX_CHALLENGE_RARE_TREASURE_MULT_BPS,
};

#[test]
fn embedded_challenge_tiers_load_and_verify_all_seven_anchors() {
    let data = GameData::load_embedded().expect("embedded game data must pass validation");
    assert!(!data.challenge_tiers.allow_direct_equip_drop);
    assert!(data.challenge_tiers.rare_treasure_mult_cap_bps <= MAX_CHALLENGE_RARE_TREASURE_MULT_BPS);
    assert_eq!(data.challenge_tiers.tiers.len(), 7);
    assert_eq!(data.challenge_tiers.bindings.len(), 7);

    let wu_minus = data.challenge_tier(ChallengeStar::Star1WuMinus).unwrap();
    assert_eq!(wu_minus.equip_grade, Grade::Wu);
    assert_eq!(wu_minus.pet_grade, Grade::Wu);
    assert_eq!(wu_minus.gem_level, 0);
    assert!(wu_minus.equip_scale_bps < 10_000);
    assert!(!wu_minus.equip_burn_active && !wu_minus.pet_burn_active && !wu_minus.potential_active);

    let jia = data.challenge_tier(ChallengeStar::Star6Jia).unwrap();
    assert_eq!(jia.equip_grade, Grade::Jia);
    assert_eq!(jia.pet_grade, Grade::Jia);
    assert_eq!(jia.gem_level, data.gems.max_safe_level);
    assert!(!jia.equip_burn_active && !jia.pet_burn_active && !jia.potential_active);

    let jia_plus = data.challenge_tier(ChallengeStar::Star7JiaPlus).unwrap();
    assert_eq!(jia_plus.equip_grade, Grade::Jia);
    assert_eq!(jia_plus.pet_grade, Grade::Jia);
    assert_eq!(jia_plus.gem_level, data.gems.max_potential_level);
    assert!(jia_plus.potential_active && jia_plus.equip_burn_active && jia_plus.pet_burn_active);
    assert!(jia_plus.silver_mult_bps > jia.silver_mult_bps);
    assert!(jia_plus.rare_treasure_mult_bps <= MAX_CHALLENGE_RARE_TREASURE_MULT_BPS);

    for kind in DialogueChallengeKind::all() {
        let binding = data
            .dialogue_challenge_binding(kind)
            .expect("all 7 dialogue challenges must be registered");
        assert!(binding.min_star <= binding.default_star && binding.default_star <= binding.max_star);
    }
}

#[test]
fn challenge_star_token_parser_and_bit_masks_work() {
    assert_eq!(ChallengeStar::parse_token("1"), Some(ChallengeStar::Star1WuMinus));
    assert_eq!(ChallengeStar::parse_token("1★"), Some(ChallengeStar::Star1WuMinus));
    assert_eq!(ChallengeStar::parse_token("戊-"), Some(ChallengeStar::Star1WuMinus));
    assert_eq!(ChallengeStar::parse_token("wu-"), Some(ChallengeStar::Star1WuMinus));
    assert_eq!(ChallengeStar::parse_token("甲"), Some(ChallengeStar::Star6Jia));
    assert_eq!(ChallengeStar::parse_token("jia+"), Some(ChallengeStar::Star7JiaPlus));
    assert_eq!(ChallengeStar::parse_token("甲+"), Some(ChallengeStar::Star7JiaPlus));
    assert_eq!(ChallengeStar::parse_token("7★"), Some(ChallengeStar::Star7JiaPlus));
    assert_eq!(ChallengeStar::parse_token("0"), None);
    assert_eq!(ChallengeStar::parse_token("8"), None);

    let mut mask = 0u8;
    for star in ChallengeStar::all() {
        assert_eq!(mask & star.bit_mask(), 0);
        mask |= star.bit_mask();
    }
    assert_eq!(mask, 0b0111_1111);
}

#[test]
fn rejects_non_zero_gem_or_unweakened_wu_minus() {
    let mut bad_gem = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_gem.challenge_tiers.tiers[0].gem_level = 1;
    assert!(validate_game_data(&bad_gem).is_err());

    let mut bad_scale = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_scale.challenge_tiers.tiers[0].equip_scale_bps = 10_000;
    assert!(validate_game_data(&bad_scale).is_err());
}

#[test]
fn rejects_non_jia_pet_on_six_star_and_missing_burn_or_gems_on_seven_star() {
    let mut bad_six = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_six.challenge_tiers.tiers[5].pet_grade = Grade::Yi;
    assert!(validate_game_data(&bad_six).is_err());

    let mut bad_seven_burn = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_seven_burn.challenge_tiers.tiers[6].equip_burn_active = false;
    assert!(validate_game_data(&bad_seven_burn).is_err());

    let mut bad_seven_pet_burn = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_seven_pet_burn.challenge_tiers.tiers[6].pet_burn_active = false;
    assert!(validate_game_data(&bad_seven_pet_burn).is_err());

    let mut bad_seven_gem = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_seven_gem.challenge_tiers.tiers[6].gem_level = 9;
    assert!(validate_game_data(&bad_seven_gem).is_err());
}

#[test]
fn rejects_economic_redline_violations_and_non_monotonic_rewards() {
    let mut bad_direct_equip = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_direct_equip.challenge_tiers.allow_direct_equip_drop = true;
    assert!(validate_game_data(&bad_direct_equip).is_err());

    let mut bad_rare_cap = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_rare_cap.challenge_tiers.tiers[6].rare_treasure_mult_bps = 25_000;
    assert!(validate_game_data(&bad_rare_cap).is_err());

    let mut bad_mono = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_mono.challenge_tiers.tiers[4].silver_mult_bps =
        bad_mono.challenge_tiers.tiers[3].silver_mult_bps;
    assert!(validate_game_data(&bad_mono).is_err());
}

#[test]
fn rejects_unknown_activity_missing_binding_or_downgraded_pet_realm_min_grade() {
    let mut bad_act = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad_act.challenge_tiers.bindings[0].activity_id = "nonexistent_activity".to_string();
    assert!(validate_game_data(&bad_act).is_err());

    let mut missing = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    missing.challenge_tiers.bindings.pop();
    assert!(validate_game_data(&missing).is_err());

    let mut bad_pet_realm = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    let pr = bad_pet_realm
        .challenge_tiers
        .bindings
        .iter_mut()
        .find(|b| b.kind == DialogueChallengeKind::PetRealmHourlyBoss)
        .unwrap();
    pr.preserve_pet_min_grade = Some(Grade::Ding);
    assert!(validate_game_data(&bad_pet_realm).is_err());
}
