//! Verifies four-channel `crates/xiantier` star reward scaling in `game-server::loot`:
//! 1. All 7 star tiers (`1★ 戊-` .. `7★ 甲+`) monotonic silver scaling, banner, and DB ledger parity.
//! 2. Unbiased deterministic fractional material scaling convergence & determinism.
//! 3. Extra rolls + high-grade weight shift on weighted sub-tables.
//! 4. Hard anti-inflation cap `<= 2.20x` on ultra-rare S/Jia treasures (even against adversarial scales).
//! 5. Legacy `challenge_star = None` zero-change compatibility & zero direct finished-equipment drops.

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData, Grade, ItemDomainRef};
use game_server::auth::AuthCharService;
use game_server::db::Database;
use game_server::inventory::query_item_ledger;
use game_server::loot::{effective_entry_chance_bps, tx_dispatch_loot_table, LootContext};
use xiantier::{compute_reward_scale, scale_silver, RewardScaleSpec, MAX_RARE_TREASURE_MULT_BPS_CAP};

fn create_test_char(db: &Database, data: &GameData, uname: &str, cname: &str) -> (u64, u64) {
    let aid = AuthCharService::register(db, uname, "pw").unwrap();
    let (cid, snap) = AuthCharService::create_character(db, data, aid, cname, ClassId::Tianjian).unwrap();
    (cid, snap.silver)
}

#[test]
fn seven_star_tiers_scale_silver_monotonically_with_banner_and_ledger_parity() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let mut prev_silver = 0u32;

    for (idx, star) in ChallengeStar::all().into_iter().enumerate() {
        let (cid, init_silver) = create_test_char(
            &db,
            &data,
            &format!("loot_star_u{idx}"),
            &format!("星阶测号{idx}"),
        );
        let expected_scale =
            compute_reward_scale(&data, DialogueChallengeKind::StarMansion, star).unwrap();
        let expected_silver = scale_silver(18_000, &expected_scale);

        let outcome = db
            .with_immediate_tx(|tx| {
                tx_dispatch_loot_table(
                    tx,
                    &data,
                    cid,
                    "lt_star_mansions",
                    LootContext::new("star_mansions", 0x57A2_0001 + idx as u64)
                        .with_map("M06", false)
                        .with_challenge_star(&data, DialogueChallengeKind::StarMansion, star),
                )
            })
            .expect("star loot dispatch must succeed");

        let silver_granted: u32 = outcome
            .grants
            .iter()
            .filter(|g| g.item_def_id == "cur_silver")
            .map(|g| g.qty)
            .sum();
        assert_eq!(silver_granted, expected_silver, "exact silver for {star:?}");
        assert!(
            silver_granted > prev_silver,
            "silver must strictly ascend across 1★..7★: {prev_silver} -> {silver_granted}"
        );
        prev_silver = silver_granted;

        // First summary line must carry star banner
        let first_line = outcome
            .summary_lines
            .first()
            .expect("scaled outcome must include summary banner");
        assert!(
            first_line.contains(&format!("{}★ {}", star.as_u8(), star.zh_badge())),
            "banner must contain star badge, got: {first_line}"
        );

        // Equipment zero direct-drop iron law
        for g in &outcome.grants {
            if let Some(def) = data.items.get(&g.item_def_id) {
                assert!(
                    !matches!(def.domain_ref, ItemDomainRef::Equipment { .. }),
                    "finished equipment must never direct-drop: {}",
                    g.item_def_id
                );
            }
        }

        // Atomic Turso silver & ledger consistency
        let after = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
        assert_eq!(
            after.silver,
            init_silver + u64::from(silver_granted),
            "DB silver balance must match granted scaled silver"
        );
        let ledger = query_item_ledger(&db, cid, None, None, 50).unwrap();
        assert!(
            ledger.iter().any(|l| l.item_def_id == "cur_silver" && l.delta == silver_granted as i64),
            "item_ledger_logs must record exact scaled silver delta"
        );
    }
}

#[test]
fn legacy_none_star_preserves_base_silver_without_banner_and_stacks_territory_bonus() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let (cid, _) = create_test_char(&db, &data, "legacy_loot_u", "旧路测试");

    let legacy = db
        .with_immediate_tx(|tx| {
            tx_dispatch_loot_table(
                tx,
                &data,
                cid,
                "lt_star_mansions",
                LootContext::new("star_mansions", 42_424).with_map("M06", false),
            )
        })
        .unwrap();
    let legacy_silver: u32 = legacy
        .grants
        .iter()
        .filter(|g| g.item_def_id == "cur_silver")
        .map(|g| g.qty)
        .sum();
    assert_eq!(legacy_silver, 18_000);
    assert!(
        !legacy.summary_lines[0].contains("★"),
        "legacy non-star dispatch must not inject a star banner"
    );

    // Conqueror +15% stacks cleanly on top of 7★ scaled silver
    let jia_plus_owner = db
        .with_immediate_tx(|tx| {
            tx_dispatch_loot_table(
                tx,
                &data,
                cid,
                "lt_star_mansions",
                LootContext::new("star_mansions", 42_424)
                    .with_map("M06", true)
                    .with_challenge_star(&data, DialogueChallengeKind::StarMansion, ChallengeStar::Star7JiaPlus),
            )
        })
        .unwrap();
    let owner_silver: u32 = jia_plus_owner
        .grants
        .iter()
        .filter(|g| g.item_def_id == "cur_silver")
        .map(|g| g.qty)
        .sum();
    let scale = compute_reward_scale(&data, DialogueChallengeKind::StarMansion, ChallengeStar::Star7JiaPlus).unwrap();
    let expected = ((u64::from(scale_silver(18_000, &scale))
        * (100 + u64::from(data.economy.guild_owner_daily_bonus_pct)))
        / 100) as u32;
    assert_eq!(owner_silver, expected);
}

#[test]
fn deterministic_material_scaling_converges_and_extra_rolls_plus_grade_shift_work() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let (cid, _) = create_test_char(&db, &data, "mc_mat_u", "材料统计号");

    // 1. Determinism check: identical (seed, star) yields identical grant quantities
    let (cid_a, _) = create_test_char(&db, &data, "det_a", "确定性甲");
    let (cid_b, _) = create_test_char(&db, &data, "det_b", "确定性乙");
    let run_det = |target_cid: u64, seed: u64| {
        db.with_immediate_tx(|tx| {
            tx_dispatch_loot_table(
                tx,
                &data,
                target_cid,
                "lt_hexagram_trials",
                LootContext::new("hexagram_trials", seed).with_challenge_star(
                    &data,
                    DialogueChallengeKind::HexagramTrial,
                    ChallengeStar::Star6Jia,
                ),
            )
        })
        .unwrap()
    };
    let d1 = run_det(cid_a, 99_123);
    let d2 = run_det(cid_a, 99_123);
    let d1_pairs: Vec<(&str, u32)> = d1.grants.iter().map(|g| (g.item_def_id.as_str(), g.qty)).collect();
    let d2_pairs: Vec<(&str, u32)> = d2.grants.iter().map(|g| (g.item_def_id.as_str(), g.qty)).collect();
    assert_eq!(d1_pairs, d2_pairs, "identical (char, seed, star) must be 100% deterministic");
    let _ = cid_b;

    // 2. Material expectation convergence across 1★ (0.65x), 4★ (1.00x), 6★ (1.90x), 7★ (2.60x)
    //    Base `mat_youming_abyss_iron` in `lt_hexagram_trials` is uniform 2..=3 (mean = 2.50)
    let trials = 240u64;
    let mut avg_iron = Vec::new();
    let mut jia_art_counts = Vec::new();
    for star in [
        ChallengeStar::Star1WuMinus,
        ChallengeStar::Star4Bing,
        ChallengeStar::Star6Jia,
        ChallengeStar::Star7JiaPlus,
    ] {
        let mut iron_sum = 0u64;
        let mut jia_arts = 0u64;
        db.with_immediate_tx(|tx| {
            for t in 0..trials {
                let out = tx_dispatch_loot_table(
                    tx,
                    &data,
                    cid,
                    "lt_hexagram_trials",
                    LootContext::new("hexagram_trials", 0xABCD_0000 + t).with_challenge_star(
                        &data,
                        DialogueChallengeKind::HexagramTrial,
                        star,
                    ),
                )?;
                for g in &out.grants {
                    if g.item_def_id == "mat_youming_abyss_iron" {
                        iron_sum += u64::from(g.qty);
                    }
                    if g.item_def_id.starts_with("art_") && g.grade == Some(Grade::Jia) {
                        jia_arts += 1;
                    }
                    if g.item_def_id == "treasure_taixu_spirit_anchor_jade" {
                        assert_eq!(g.qty, 1, "rare S/Jia treasure qty must never scale past 1");
                    }
                }
            }
            Ok(())
        })
        .unwrap();

        let mean = iron_sum as f64 / trials as f64;
        let scale = compute_reward_scale(&data, DialogueChallengeKind::HexagramTrial, star).unwrap();
        let expected_mean = 2.50 * (scale.material_qty_mult_bps as f64 / 10_000.0);
        assert!(
            (mean - expected_mean).abs() < 0.35,
            "iron mean {mean:.3} drifted from expected {expected_mean:.3} at {star:?}"
        );
        avg_iron.push(mean);
        jia_art_counts.push(jia_arts);
    }
    assert!(avg_iron[0] < avg_iron[1] && avg_iron[1] < avg_iron[2] && avg_iron[2] < avg_iron[3]);
    assert!(
        jia_art_counts[3] >= jia_art_counts[0],
        "high_grade_weight_shift must not reduce Jia artifact yield at 7★ vs 1★: {jia_art_counts:?}"
    );

    // 3. Extra rolls on `lt_star_mansions` (non-rare weighted pools increase grant count at 7★ vs 1★)
    let count_star_drops = |star: ChallengeStar| -> usize {
        let mut total = 0usize;
        db.with_immediate_tx(|tx| {
            for t in 0..40u64 {
                let out = tx_dispatch_loot_table(
                    tx,
                    &data,
                    cid,
                    "lt_star_mansions",
                    LootContext::new("star_mansions", 0x9900 + t).with_challenge_star(
                        &data,
                        DialogueChallengeKind::StarMansion,
                        star,
                    ),
                )?;
                total += out.grants.iter().filter(|g| g.item_def_id != "cur_silver").count();
            }
            Ok(())
        })
        .unwrap();
        total
    };
    let drops_1 = count_star_drops(ChallengeStar::Star1WuMinus);
    let drops_7 = count_star_drops(ChallengeStar::Star7JiaPlus);
    assert!(
        drops_7 > drops_1,
        "7★ extra rolls must produce strictly more non-silver drop entries than 1★ ({drops_1} vs {drops_7})"
    );
}

#[test]
fn rare_treasure_multiplier_hard_capped_at_220_pct_even_against_adversarial_scale() {
    let data = GameData::load_embedded().unwrap();
    let hex_tbl = data.loot_tables.get("lt_hexagram_trials").unwrap();
    let jade_entry = hex_tbl
        .guaranteed
        .iter()
        .find(|e| e.item_def_id.as_deref() == Some("treasure_taixu_spirit_anchor_jade"))
        .expect("lt_hexagram_trials must contain treasure_taixu_spirit_anchor_jade");
    assert_eq!(jade_entry.chance_bps, 35);

    let mut prev_bps = 0u16;
    for star in ChallengeStar::all() {
        let scale = compute_reward_scale(&data, DialogueChallengeKind::HexagramTrial, star).unwrap();
        assert!(scale.rare_treasure_mult_bps <= MAX_RARE_TREASURE_MULT_BPS_CAP);
        let eff = effective_entry_chance_bps(&data, jade_entry, Some(&scale));
        assert!(
            eff >= prev_bps && eff <= 77,
            "rare treasure chance must ascend monotonically and never exceed 2.20x (77 bps): {star:?} -> {eff}"
        );
        prev_bps = eff;
    }
    assert_eq!(prev_bps, 77, "7★ 甲+ rare treasure chance must cap at exact 77 bps (2.20x)");

    // Defense-in-depth: even a synthetic RewardScaleSpec requesting 99_999 bps is clamped to 22_000 bps (77 bps)
    let adversarial = RewardScaleSpec {
        kind: DialogueChallengeKind::HexagramTrial,
        star: ChallengeStar::Star7JiaPlus,
        silver_mult_bps: 28_000,
        material_qty_mult_bps: 26_000,
        extra_roll_guaranteed: 2,
        extra_roll_chance_bps: 0,
        high_grade_weight_shift_bps: 3_000,
        rare_treasure_mult_bps: 99_999,
        vigor_mult_bps: 13_500,
    };
    let ctx = LootContext::new("hexagram_trials", 1).with_reward_scale(adversarial);
    assert_eq!(
        ctx.reward_scale.unwrap().rare_treasure_mult_bps,
        MAX_RARE_TREASURE_MULT_BPS_CAP
    );
    assert_eq!(
        effective_entry_chance_bps(&data, jade_entry, Some(&adversarial)),
        77
    );
}
