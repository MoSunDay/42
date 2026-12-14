//! Monte Carlo reward-scaling expectation convergence, anti-inflation cap,
//! AI artifact ladder, and end-to-end `build_npc_tier_loadout` tests.

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData, Grade, TomlBundle};
use xiantier::{
    aggressiveness_factor, build_npc_tier_loadout, compute_reward_scale, format_reward_scale_banner,
    resolve_extra_rolls, resolve_tier_ai_preset, scale_chance_bps, scale_quantity_at_least_one,
    scale_quantity_deterministic, scale_silver, scale_vigor_gain, select_tiered_artifacts,
    shift_grade_weight, TierError, BPS_SCALE, MAX_RARE_TREASURE_MULT_BPS_CAP,
};

#[test]
fn reward_scales_are_strictly_monotonic_and_respect_rare_cap() {
    let data = GameData::load_embedded().unwrap();
    let mut prev_silver = 0u32;
    let mut prev_mat = 0u32;
    let mut prev_rare = 0u32;
    let mut prev_vigor = 0u32;

    for star in ChallengeStar::all() {
        let sc = compute_reward_scale(&data, DialogueChallengeKind::StarMansion, star).unwrap();
        assert!(sc.silver_mult_bps > prev_silver);
        assert!(sc.material_qty_mult_bps > prev_mat);
        assert!(sc.rare_treasure_mult_bps > prev_rare);
        assert!(sc.rare_treasure_mult_bps <= MAX_RARE_TREASURE_MULT_BPS_CAP);
        assert!(sc.vigor_mult_bps > prev_vigor);
        assert!(scale_silver(25_000, &sc) > 0);
        assert!(scale_vigor_gain(40, &sc) >= 1);

        let banner = format_reward_scale_banner(&sc);
        assert!(banner.contains(star.zh_badge()));

        prev_silver = sc.silver_mult_bps;
        prev_mat = sc.material_qty_mult_bps;
        prev_rare = sc.rare_treasure_mult_bps;
        prev_vigor = sc.vigor_mult_bps;
    }

    // Tampered config exceeding hard 2.20x cap must be rejected even if unchecked data is passed
    let mut bad = GameData::parse_unchecked(TomlBundle::embedded()).unwrap();
    bad.challenge_tiers.tiers[6].rare_treasure_mult_bps = 25_000;
    let err = compute_reward_scale(&bad, DialogueChallengeKind::HexagramTrial, ChallengeStar::Star7JiaPlus)
        .unwrap_err();
    assert!(matches!(err, TierError::RareMultiplierCapExceeded { .. }));
}

#[test]
fn deterministic_fractional_quantity_converges_within_1_5_pct_over_10k_seeds() {
    const SAMPLES: u64 = 10_000;
    for (base_qty, mult_bps) in [(1u32, 6_500u32), (1, 12_500), (2, 15_500), (3, 26_000)] {
        let mut total = 0u64;
        for seed in 1..=SAMPLES {
            total += scale_quantity_deterministic(base_qty, mult_bps, seed) as u64;
        }
        let sample_mean = (total as f64) / (SAMPLES as f64);
        let expected = (base_qty as f64) * (mult_bps as f64) / (BPS_SCALE as f64);
        let rel_err = (sample_mean - expected).abs() / expected;
        assert!(
            rel_err < 0.015,
            "base={base_qty} mult={mult_bps}: mean={sample_mean:.4} expected={expected:.4} rel_err={rel_err:.4}"
        );
    }

    assert_eq!(scale_quantity_at_least_one(1, 6_500, 12345).max(1), scale_quantity_at_least_one(1, 6_500, 12345));
    assert_eq!(scale_chance_bps(35, 22_000, 10_000), 77); // 0.35% * 2.20 = 0.77%
    assert_eq!(shift_grade_weight(100, Some(Grade::Jia), 5_000), 150);
    assert_eq!(shift_grade_weight(100, Some(Grade::Yi), 5_000), 125);
    assert_eq!(shift_grade_weight(100, Some(Grade::Bing), 5_000), 100);
}

#[test]
fn ai_preset_artifact_caps_dedup_and_full_npc_tier_loadout() {
    let data = GameData::load_embedded().unwrap();
    let all_arts: Vec<&str> = data.artifacts.artifacts.iter().map(|a| a.id.as_str()).collect();
    assert!(all_arts.len() >= 10);

    // 1★ 戊- gets 0 artifacts, low rage, no counter telemetry
    let p1 = resolve_tier_ai_preset(&data, ChallengeStar::Star1WuMinus).unwrap();
    assert_eq!(p1.artifact_slots, 0);
    assert!(!p1.enable_counter_telemetry);
    assert!(aggressiveness_factor(&p1) < 1.0);
    assert!(select_tiered_artifacts(&data, ChallengeStar::Star1WuMinus, &all_arts).unwrap().is_empty());

    // 4★ 丙 caps to 3 unique artifacts <= Bing
    let mut with_dups = vec![all_arts[0], all_arts[0], all_arts[1], all_arts[2], all_arts[3]];
    with_dups.push("unknown_artifact");
    let arts_bing = select_tiered_artifacts(&data, ChallengeStar::Star4Bing, &with_dups).unwrap();
    assert_eq!(arts_bing.len(), 3);
    assert!(arts_bing.iter().all(|(_, g)| *g <= Grade::Bing));

    // 7★ 甲+ gets up to 10 artifacts, counter telemetry enabled, guaranteed +1 extra loot roll
    let p7 = resolve_tier_ai_preset(&data, ChallengeStar::Star7JiaPlus).unwrap();
    assert_eq!(p7.artifact_slots, 10);
    assert!(p7.enable_counter_telemetry);
    assert!(aggressiveness_factor(&p7) > 1.2);
    let arts_jia_plus = select_tiered_artifacts(&data, ChallengeStar::Star7JiaPlus, &all_arts).unwrap();
    assert_eq!(arts_jia_plus.len(), 10);

    let sc7 = compute_reward_scale(&data, DialogueChallengeKind::HexagramTrial, ChallengeStar::Star7JiaPlus).unwrap();
    for seed in 1..=32u64 {
        let extra = resolve_extra_rolls(&sc7, seed);
        assert!((1..=2).contains(&extra));
    }

    // End-to-end composite NPC tier loadout
    let loadout = build_npc_tier_loadout(
        &data,
        ClassId::Tianjian,
        &[(50_001, "pet_cangyuan_chi"), (50_002, "pet_yunling")],
        ChallengeStar::Star7JiaPlus,
        BPS_SCALE,
        8888,
    )
    .unwrap();
    assert_eq!(loadout.gear.equipped_items.len(), 6);
    assert!(loadout.gear.burn_active && loadout.gear.potential_active);
    assert_eq!(loadout.pets.len(), 2);
    assert!(loadout.pets.iter().all(|p| p.grade == Grade::Jia && p.burn_active));
    assert_eq!(loadout.ai_preset.artifact_slots, 10);
}
