use game_data::GameData;
use xianlife::bonus_curve::{
    compute_rank_bonus, profile_rank_bonus, rank_badge_label, rank_track_with_bonuses,
};
use xianlife::craft::{
    apply_grade_weight_shift, expected_grade_value_scaled, roll_five_grade,
    spec_equip_grade_shift_caps, GradeShiftCaps,
};
use xianlife::ports::{
    total_grade_weight_bps, FiveGradeWeights, LifeSkillKind, RankBadge, RankLedgerRow,
};
use xianlife::spec::{equip_base_weights, load_embedded_spec};
use xianlife::{BPS_SCALE, MAX_RANK_BONUS_BPS_CAP};

#[test]
fn bonus_curve_tiers_rookie_ramp_and_hard_cap_are_exact_and_monotonic() {
    let spec = load_embedded_spec(&GameData::load_embedded().expect("game data")).expect("spec");

    // 0 score gets 0 bps even if caller passes a bogus rank.
    let zero = compute_rank_bonus(&spec, Some(1), 0);
    assert_eq!(zero.bonus_bps, 0);
    assert_eq!(zero.badge, RankBadge::Apprentice);
    assert_eq!(zero.rank, None);

    // Rookie linear ramp: 0..200 score maps monotonically to 0..350 bps.
    let mut prev_bps = 0;
    for score in [1_u64, 25, 50, 100, 150, 199] {
        let p = compute_rank_bonus(&spec, None, score);
        assert_eq!(p.badge, RankBadge::Apprentice);
        assert!(p.bonus_bps >= prev_bps);
        assert!(p.bonus_bps < 350);
        prev_bps = p.bonus_bps;
    }
    assert_eq!(compute_rank_bonus(&spec, None, 100).bonus_bps, 175);

    // Unranked (or rank > 200) with score >= 200 earns +4.0% (400 bps) BronzeArtisan floor.
    let unranked_200 = compute_rank_bonus(&spec, None, 200);
    assert_eq!(unranked_200.bonus_bps, 400);
    assert_eq!(unranked_200.badge, RankBadge::BronzeArtisan);
    let rank_250 = compute_rank_bonus(&spec, Some(250), 500);
    assert_eq!(rank_250.bonus_bps, 400);
    assert_eq!(rank_250.badge, RankBadge::BronzeArtisan);

    // All 6 ranked tiers must match exact design table and badges.
    let expected_tiers = [
        (1, 1_500, RankBadge::GoldSovereign),
        (2, 1_350, RankBadge::PurpleGoldSage),
        (3, 1_350, RankBadge::PurpleGoldSage),
        (4, 1_200, RankBadge::CinnabarVirtuoso),
        (10, 1_200, RankBadge::CinnabarVirtuoso),
        (11, 1_000, RankBadge::CyanJadeGrandmaster),
        (30, 1_000, RankBadge::CyanJadeGrandmaster),
        (31, 800, RankBadge::InkJadeMaster),
        (80, 800, RankBadge::InkJadeMaster),
        (81, 600, RankBadge::SilverCraftsman),
        (200, 600, RankBadge::SilverCraftsman),
    ];
    for (rank, expected_bps, expected_badge) in expected_tiers {
        let prof = compute_rank_bonus(&spec, Some(rank), 2_000);
        assert_eq!(prof.rank, Some(rank));
        assert_eq!(prof.bonus_bps, expected_bps);
        assert_eq!(prof.badge, expected_badge);
        assert!(prof.bonus_bps <= MAX_RANK_BONUS_BPS_CAP);
    }

    // Strictly non-increasing as rank worsens from 1 to 250.
    let mut prev_rank_bps = u32::MAX;
    for r in 1..=250 {
        let b = compute_rank_bonus(&spec, Some(r), 500).bonus_bps;
        assert!(b <= prev_rank_bps, "rank {r} broke monotonicity");
        prev_rank_bps = b;
    }

    // Anti-monopoly gap guardrail: Top 1 - Top 10 <= 350 bps (3.5%).
    let top1 = compute_rank_bonus(&spec, Some(1), 5_000).bonus_bps;
    let top10 = compute_rank_bonus(&spec, Some(10), 2_000).bonus_bps;
    assert_eq!(top1 - top10, 300);
    assert!(top1 - top10 <= spec.ranking.max_top1_to_top10_gap_bps);

    // Guofeng badge labels are profession-aware for CinnabarVirtuoso.
    assert_eq!(
        rank_badge_label(LifeSkillKind::EquipForge, RankBadge::CinnabarVirtuoso),
        "朱砂印·名匠"
    );
    assert_eq!(
        rank_badge_label(LifeSkillKind::Alchemy, RankBadge::CinnabarVirtuoso),
        "朱砂印·丹尊"
    );
    assert_eq!(
        rank_badge_label(LifeSkillKind::ArtifactCraft, RankBadge::CinnabarVirtuoso),
        "朱砂印·器宗"
    );
    assert_eq!(
        rank_badge_label(LifeSkillKind::BeastTaming, RankBadge::CinnabarVirtuoso),
        "朱砂印·灵圣"
    );
}

#[test]
fn bonus_grade_weight_shift_conserves_10000_bps_hits_ev_sweet_spot_and_blocks_monopoly() {
    let spec = load_embedded_spec(&GameData::load_embedded().expect("game data")).expect("spec");
    let base = equip_base_weights(&spec.equip_forge);
    let caps = spec_equip_grade_shift_caps(&spec);
    assert_eq!(total_grade_weight_bps(base), BPS_SCALE);

    // Zero bonus is exact identity.
    assert_eq!(apply_grade_weight_shift(base, 0, caps), base);

    // Top 1 (+1500 bps) hits exact calibrated 245 bps (2.45%) Jia weight and conserves 10,000 bps.
    let top1_w = apply_grade_weight_shift(base, 1_500, caps);
    assert_eq!(total_grade_weight_bps(top1_w), BPS_SCALE);
    assert_eq!(top1_w.jia_bps, 245);
    assert_eq!(top1_w.yi_bps, 1_534);
    assert_eq!(top1_w.bing_bps, 3_270);
    assert!(top1_w.jia_bps <= caps.max_jia_weight_bps);

    // Attempting to pass an absurd bonus (50_000 bps) is clamped strictly by hard cap (1500 bps).
    assert_eq!(apply_grade_weight_shift(base, 50_000, caps), top1_w);

    // Strict monotonicity across every bonus step 0..=1500.
    let mut prev = base;
    for bonus in (0..=1_500).step_by(50) {
        let cur = apply_grade_weight_shift(base, bonus, caps);
        assert_eq!(total_grade_weight_bps(cur), BPS_SCALE);
        assert!(cur.jia_bps >= prev.jia_bps);
        assert!(cur.yi_bps >= prev.yi_bps);
        assert!(cur.bing_bps >= prev.bing_bps);
        assert!(cur.wu_bps + cur.ding_bps <= prev.wu_bps + prev.ding_bps);
        assert!(cur.jia_bps <= caps.max_jia_weight_bps);
        prev = cur;
    }

    // Economic EV check: Top 1 lift vs 0-score rookie MUST fall inside [+10.0%, +18.0%],
    // Top 1 vs Top 10 gap MUST stay <= +3.5%, and ordinary 0-score players keep 2.00% Jia rate.
    let top10_w = apply_grade_weight_shift(base, 1_200, caps);
    let market_value_curves: [[u64; 5]; 2] = [
        [10, 25, 80, 220, 800],  // standard market valuation curve
        [1, 3, 10, 35, 150],     // steeper high-grade premium curve
    ];
    for values in market_value_curves {
        let ev_base = expected_grade_value_scaled(base, values);
        let ev_top1 = expected_grade_value_scaled(top1_w, values);
        let ev_top10 = expected_grade_value_scaled(top10_w, values);

        let lift_bps = (ev_top1 - ev_base) * (BPS_SCALE as u128) / ev_base;
        let gap_bps = (ev_top1 - ev_top10) * (BPS_SCALE as u128) / ev_top10;

        assert!(
            (1_000..=1_800).contains(&lift_bps),
            "Top 1 EV lift {lift_bps} bps must sit in [+10%, +18%] sweet spot"
        );
        assert!(
            gap_bps <= 350,
            "Top 1 vs Top 10 EV gap {gap_bps} bps must stay <= 3.5% anti-monopoly bound"
        );
    }
    // Ordinary player still enjoys > 80% of Top 1's Jia rate (200 vs 245 bps).
    assert!(base.jia_bps * 100 / top1_w.jia_bps >= 80);

    // Edge case: tiny low-tier pool still conserves exact total weight without underflow.
    let tight_base = FiveGradeWeights {
        wu_bps: 20,
        ding_bps: 30,
        bing_bps: 5_000,
        yi_bps: 4_000,
        jia_bps: 950,
    };
    let tight_caps = GradeShiftCaps {
        max_bonus_bps: 1_500,
        jia_shift_mult_bps: 15_000,
        yi_shift_mult_bps: 12_000,
        bing_shift_mult_bps: 6_000,
        max_jia_weight_bps: 1_100,
    };
    let shifted_tight = apply_grade_weight_shift(tight_base, 1_500, tight_caps);
    assert_eq!(total_grade_weight_bps(shifted_tight), BPS_SCALE);
    assert_eq!(shifted_tight.wu_bps + shifted_tight.ding_bps, 0);

    // Deterministic grade rolling is bit-reproducible.
    let (g1, s1) = roll_five_grade(42, top1_w);
    let (g2, s2) = roll_five_grade(42, top1_w);
    assert_eq!((g1, s1), (g2, s2));
}

#[test]
fn bonus_pipeline_annotates_ranked_leaderboard_and_resolves_unranked_profiles() {
    let spec = load_embedded_spec(&GameData::load_embedded().expect("game data")).expect("spec");
    let rows = vec![
        RankLedgerRow {
            char_id: 101,
            char_name: "天锻宗师".into(),
            profession: LifeSkillKind::EquipForge,
            season_score: 4_000,
            lifetime_score: 9_000,
            total_crafts: 80,
            best_rank: Some(1),
        },
        RankLedgerRow {
            char_id: 102,
            char_name: "玄铁匠人".into(),
            profession: LifeSkillKind::EquipForge,
            season_score: 2_500,
            lifetime_score: 3_000,
            total_crafts: 40,
            best_rank: Some(2),
        },
    ];
    let ranked = rank_track_with_bonuses(&spec, LifeSkillKind::EquipForge, &rows);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].bonus.bonus_bps, 1_500);
    assert_eq!(ranked[0].bonus.badge, RankBadge::GoldSovereign);
    assert_eq!(ranked[1].bonus.bonus_bps, 1_350);
    assert_eq!(ranked[1].bonus.badge, RankBadge::PurpleGoldSage);

    let r1 = profile_rank_bonus(&spec, &ranked, 101, 4_000);
    assert_eq!(r1.bonus_bps, 1_500);
    let newcomer = profile_rank_bonus(&spec, &ranked, 999, 100);
    assert_eq!(newcomer.bonus_bps, 175);
    assert_eq!(newcomer.badge, RankBadge::Apprentice);
}
