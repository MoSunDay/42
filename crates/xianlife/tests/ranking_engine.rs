use game_data::{GameData, Grade};
use xianlife::ports::{LifeProfile, LifeSkillKind, RankLedgerRow};
use xianlife::profession::{learn_profession, respec_profession};
use xianlife::ranking::{
    book_taming_quality_bonus_bps, compute_craft_score, compute_craft_score_with_commission_bps,
    find_ranked_entry, fusion_skill_count_quality_bonus_bps, grade_quality_bonus_bps,
    apply_cycle_patch_to_profile, compute_active_cycle_bonus, paginate_leaderboard,
    partition_four_tracks, record_craft_score, settle_and_publish_cycle,
    sort_leaderboard_entries, sort_track_leaderboard, track_board_title,
    DEFAULT_ROLLOVER_RETAIN_BPS, LIFE_RANK_CYCLE_DAYS,
};
use xianlife::spec::load_embedded_spec;

fn sample_row(
    char_id: u64,
    profession: LifeSkillKind,
    season_score: u64,
    lifetime_score: u64,
    total_crafts: u64,
    best_rank: Option<u32>,
) -> RankLedgerRow {
    RankLedgerRow {
        char_id,
        char_name: format!("修士{char_id}"),
        profession,
        season_score,
        lifetime_score,
        total_crafts,
        best_rank,
    }
}

#[test]
fn ranking_craft_score_covers_base_quality_and_commission_with_exact_integer_math() {
    // Zero vigor or zero tier produces zero score.
    assert_eq!(compute_craft_score(0, 10_000, 7_500, true), 0);
    assert_eq!(compute_craft_score(60, 0, 7_500, true), 0);

    // Base score = ceil(vigor * tier_bps / 10_000).
    assert_eq!(compute_craft_score(60, 10_000, 0, false), 60);
    assert_eq!(compute_craft_score(45, 11_500, 0, false), 52); // ceil(51.75) = 52

    // Five-tier grade quality bonuses: Wu/Ding 0%, Bing +15%, Yi +35%, Jia +75%.
    assert_eq!(grade_quality_bonus_bps(Grade::Wu), 0);
    assert_eq!(grade_quality_bonus_bps(Grade::Ding), 0);
    assert_eq!(grade_quality_bonus_bps(Grade::Bing), 1_500);
    assert_eq!(grade_quality_bonus_bps(Grade::Yi), 3_500);
    assert_eq!(grade_quality_bonus_bps(Grade::Jia), 7_500);

    let bing_self = compute_craft_score(60, 10_000, grade_quality_bonus_bps(Grade::Bing), false);
    let yi_self = compute_craft_score(60, 10_000, grade_quality_bonus_bps(Grade::Yi), false);
    let jia_self = compute_craft_score(60, 10_000, grade_quality_bonus_bps(Grade::Jia), false);
    let jia_comm = compute_craft_score(60, 10_000, grade_quality_bonus_bps(Grade::Jia), true);
    assert_eq!(bing_self, 69);
    assert_eq!(yi_self, 81);
    assert_eq!(jia_self, 105);
    assert_eq!(jia_comm, 111); // 60 * (10_000 + 7_500 + 1_000) / 10_000 = 111

    // Book taming & pet fusion stepped bonuses.
    assert_eq!(book_taming_quality_bonus_bps(false, false), 0);
    assert_eq!(book_taming_quality_bonus_bps(true, false), 2_500);
    assert_eq!(book_taming_quality_bonus_bps(false, true), 2_500);
    assert_eq!(book_taming_quality_bonus_bps(true, true), 5_000);
    assert_eq!(fusion_skill_count_quality_bonus_bps(5), 0);
    assert_eq!(fusion_skill_count_quality_bonus_bps(6), 2_000);
    assert_eq!(fusion_skill_count_quality_bonus_bps(7), 3_500);
    assert_eq!(fusion_skill_count_quality_bonus_bps(8), 5_500);
    assert_eq!(fusion_skill_count_quality_bonus_bps(9), 7_500);

    // Spec-parameterized commission bonus matches embedded life_skills.toml (1000 bps).
    let spec = load_embedded_spec(&GameData::load_embedded().expect("game data")).expect("spec");
    assert_eq!(
        compute_craft_score_with_commission_bps(
            60,
            10_000,
            grade_quality_bonus_bps(Grade::Jia),
            true,
            spec.ranking.commission_score_bonus_bps,
        ),
        jia_comm
    );

    // Overflow-safe extreme values do not panic.
    let huge = compute_craft_score(u32::MAX, u32::MAX, 7_500, true);
    assert!(huge > 0);
}

#[test]
fn ranking_deterministic_tie_breaks_exclude_zero_score_and_isolate_four_tracks() {
    assert_eq!(track_board_title(LifeSkillKind::EquipForge), "神匠榜");
    assert_eq!(track_board_title(LifeSkillKind::Alchemy), "丹圣榜");
    assert_eq!(track_board_title(LifeSkillKind::ArtifactCraft), "天工榜");
    assert_eq!(track_board_title(LifeSkillKind::BeastTaming), "御灵榜");

    let rows = vec![
        // Zero-score row must never enter the leaderboard.
        sample_row(99, LifeSkillKind::EquipForge, 0, 5_000, 80, Some(3)),
        // Exact tie-break ladder on EquipForge:
        // (season DESC, lifetime DESC, total_crafts DESC, char_id ASC)
        sample_row(20, LifeSkillKind::EquipForge, 1_000, 2_000, 10, None),
        sample_row(10, LifeSkillKind::EquipForge, 1_000, 2_000, 10, None),
        sample_row(30, LifeSkillKind::EquipForge, 1_000, 2_000, 15, None),
        sample_row(40, LifeSkillKind::EquipForge, 1_000, 3_000, 5, None),
        sample_row(50, LifeSkillKind::EquipForge, 1_200, 1_200, 4, None),
        // Other three tracks must stay strictly isolated.
        sample_row(60, LifeSkillKind::Alchemy, 9_999, 9_999, 99, None),
        sample_row(70, LifeSkillKind::ArtifactCraft, 8_888, 8_888, 88, None),
        sample_row(80, LifeSkillKind::BeastTaming, 7_777, 7_777, 77, None),
    ];

    let forge_board = sort_track_leaderboard(LifeSkillKind::EquipForge, &rows);
    let ids: Vec<(u32, u64)> = forge_board
        .iter()
        .map(|e| (e.rank, e.row.char_id))
        .collect();
    assert_eq!(
        ids,
        vec![(1, 50), (2, 40), (3, 30), (4, 10), (5, 20)],
        "must exclude 0-score and other professions, and break ties strictly deterministically"
    );
    assert!(find_ranked_entry(&forge_board, 99).is_none());
    assert_eq!(find_ranked_entry(&forge_board, 30).map(|e| e.rank), Some(3));

    // Reversed input order produces bit-for-bit identical ranking.
    let mut reversed = rows.clone();
    reversed.reverse();
    assert_eq!(
        sort_track_leaderboard(LifeSkillKind::EquipForge, &reversed),
        forge_board
    );

    // Pagination clamps page >= 1 and returns deterministic windows.
    let page1 = paginate_leaderboard(LifeSkillKind::EquipForge, &forge_board, 0, 2);
    assert_eq!(page1.page, 1);
    assert_eq!(page1.total_ranked, 5);
    assert_eq!(
        page1.entries.iter().map(|e| e.row.char_id).collect::<Vec<_>>(),
        vec![50, 40]
    );
    let page3 = paginate_leaderboard(LifeSkillKind::EquipForge, &forge_board, 3, 2);
    assert_eq!(
        page3.entries.iter().map(|e| e.row.char_id).collect::<Vec<_>>(),
        vec![20]
    );
    let empty_page = paginate_leaderboard(LifeSkillKind::EquipForge, &forge_board, 9, 2);
    assert!(empty_page.entries.is_empty());

    // Partitioning isolates all 4 tracks with zero leakage.
    let all_four = partition_four_tracks(&rows);
    assert_eq!(all_four[0].1.len(), 5);
    assert_eq!(all_four[1].1.len(), 1);
    assert_eq!(all_four[1].1[0].row.char_id, 60);
    assert_eq!(all_four[2].1.len(), 1);
    assert_eq!(all_four[2].1[0].row.char_id, 70);
    assert_eq!(all_four[3].1.len(), 1);
    assert_eq!(all_four[3].1[0].row.char_id, 80);
}

#[test]
fn ranking_respec_immediately_removes_crafter_from_old_board_until_new_track_scored() {
    let spec = load_embedded_spec(&GameData::load_embedded().expect("game data")).expect("spec");
    let base = LifeProfile {
        char_id: 777,
        ..LifeProfile::default()
    };
    let learned = learn_profession(&base, LifeSkillKind::EquipForge, 1_700_000_000_000).expect("learn");
    let scored = record_craft_score(&learned, 1_500);
    assert_eq!(scored.season_score, 1_500);
    assert_eq!(scored.lifetime_score, 1_500);
    assert_eq!(scored.total_crafts, 1);

    let before_row = sample_row(
        scored.char_id,
        scored.profession.expect("prof"),
        scored.season_score,
        scored.lifetime_score,
        scored.total_crafts,
        scored.best_rank,
    );
    assert_eq!(
        sort_track_leaderboard(LifeSkillKind::EquipForge, &[before_row]).len(),
        1
    );

    // Respec from EquipForge -> Alchemy wipes season_score and drops player off both boards.
    let respec = respec_profession(
        &spec,
        &scored,
        LifeSkillKind::Alchemy,
        200_000,
        true,
        1_700_000_000_000 + 8 * 86_400_000,
    )
    .expect("respec");
    let after_row = sample_row(
        respec.next_profile.char_id,
        respec.next_profile.profession.expect("prof"),
        respec.next_profile.season_score,
        respec.next_profile.lifetime_score,
        respec.next_profile.total_crafts,
        respec.next_profile.best_rank,
    );
    assert!(sort_track_leaderboard(LifeSkillKind::EquipForge, std::slice::from_ref(&after_row)).is_empty());
    assert!(sort_track_leaderboard(LifeSkillKind::Alchemy, std::slice::from_ref(&after_row)).is_empty());
    assert!(sort_leaderboard_entries(&[after_row]).is_empty());
}

#[test]
fn ranking_7day_cycle_resets_to_zero_preserves_total_score_and_publishes_for_next_cycle() {
    let spec = load_embedded_spec(&GameData::load_embedded().expect("game data")).expect("spec");
    assert_eq!(LIFE_RANK_CYCLE_DAYS, 7);
    assert_eq!(DEFAULT_ROLLOVER_RETAIN_BPS, 0);

    // Cycle 1: Incumbent earns 10,000, Challenger earns 2,200. Neither has active bonus yet during Cycle 1!
    let mut p_inc = record_craft_score(
        &learn_profession(&LifeProfile { char_id: 1, ..LifeProfile::default() }, LifeSkillKind::Alchemy, 1_000).unwrap(),
        10_000,
    );
    let mut p_chl = record_craft_score(
        &learn_profession(&LifeProfile { char_id: 2, ..LifeProfile::default() }, LifeSkillKind::Alchemy, 1_000).unwrap(),
        2_200,
    );
    assert_eq!(compute_active_cycle_bonus(&spec, &p_inc).bonus_bps, 0);
    assert_eq!(compute_active_cycle_bonus(&spec, &p_chl).bonus_bps, 0);

    // End of Cycle 1 (Day 7): settle & publish Cycle 1 results for Cycle 2, clear ranking score to 0!
    let rows1 = [
        sample_row(1, LifeSkillKind::Alchemy, p_inc.season_score, p_inc.lifetime_score, p_inc.total_crafts, p_inc.best_rank),
        sample_row(2, LifeSkillKind::Alchemy, p_chl.season_score, p_chl.lifetime_score, p_chl.total_crafts, p_chl.best_rank),
    ];
    let patches1 = settle_and_publish_cycle(&rows1, 1);
    p_inc = apply_cycle_patch_to_profile(&p_inc, &patches1[0]);
    p_chl = apply_cycle_patch_to_profile(&p_chl, &patches1[1]);

    // Ranking score cleared to 0, total score permanently preserved!
    assert_eq!(p_inc.season_score, 0);
    assert_eq!(p_inc.lifetime_score, 10_000);
    assert_eq!(p_inc.active_rank_epoch, Some(1));
    assert_eq!(p_inc.active_rank, Some(1));
    assert_eq!(p_inc.active_rank_score, 10_000);
    assert_eq!(compute_active_cycle_bonus(&spec, &p_inc).bonus_bps, 1_500);

    assert_eq!(p_chl.season_score, 0);
    assert_eq!(p_chl.lifetime_score, 2_200);
    assert_eq!(p_chl.active_rank, Some(2));
    assert_eq!(compute_active_cycle_bonus(&spec, &p_chl).bonus_bps, 1_350);

    // Cycle 2: Incumbent stays idle (0 new ranking score); Challenger earns 3,000!
    // During Cycle 2, Incumbent STILL keeps Cycle 1 published #1 (+1500 bps) until Day 14 settlement!
    p_chl = record_craft_score(&p_chl, 3_000);
    assert_eq!(p_chl.season_score, 3_000);
    assert_eq!(p_chl.lifetime_score, 5_200);
    assert_eq!(compute_active_cycle_bonus(&spec, &p_inc).bonus_bps, 1_500);

    // End of Cycle 2 (Day 14): publish Cycle 2 results for Cycle 3, clear ranking score to 0 again!
    let rows2 = [
        sample_row(1, LifeSkillKind::Alchemy, p_inc.season_score, p_inc.lifetime_score, p_inc.total_crafts, p_inc.best_rank),
        sample_row(2, LifeSkillKind::Alchemy, p_chl.season_score, p_chl.lifetime_score, p_chl.total_crafts, p_chl.best_rank),
    ];
    let patches2 = settle_and_publish_cycle(&rows2, 2);
    p_inc = apply_cycle_patch_to_profile(&p_inc, &patches2[0]);
    p_chl = apply_cycle_patch_to_profile(&p_chl, &patches2[1]);

    // Cycle 3: Challenger is now published #1 (+1500 bps); idle Incumbent immediately drops to unranked (0 bps),
    // while Incumbent still retains permanent total score (10,000) & historical best_rank (#1)!
    assert_eq!(p_chl.active_rank_epoch, Some(2));
    assert_eq!(p_chl.active_rank, Some(1));
    assert_eq!(p_chl.season_score, 0);
    assert_eq!(p_chl.lifetime_score, 5_200);
    assert_eq!(compute_active_cycle_bonus(&spec, &p_chl).bonus_bps, 1_500);

    assert_eq!(p_inc.active_rank_epoch, Some(2));
    assert_eq!(p_inc.active_rank, None);
    assert_eq!(p_inc.active_rank_score, 0);
    assert_eq!(p_inc.lifetime_score, 10_000);
    assert_eq!(p_inc.best_rank, Some(1));
    assert_eq!(compute_active_cycle_bonus(&spec, &p_inc).bonus_bps, 0);
}
