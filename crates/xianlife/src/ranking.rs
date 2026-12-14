//! Pure-functional four-track scoring, deterministic leaderboard sorting, and 7-day 60%
//! war-epoch rollover decay engine.
//!
//! Tracks are strictly isolated (`神匠榜 / 丹圣榜 / 天工榜 / 御灵榜`) so each single-profession
//! crafter competes only within their chosen specialization. All arithmetic uses overflow-safe
//! fixed-point integers (`u64` / `u128`) with zero floating-point non-determinism.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use game_data::Grade;
use serde::{Deserialize, Serialize};

use crate::ports::{
    LifeProfile, LifeSkillKind, RankBadge, RankBonusProfile, RankLedgerRow, RankedEntry,
    ALL_LIFE_SKILLS,
};
use crate::BPS_SCALE;

/// Default commission reputation score bonus (`+10.0% = 1000 bps`).
pub const DEFAULT_COMMISSION_SCORE_BONUS_BPS: u32 = 1_000;

/// Statistical ranking cycle length in days (7-day full reset + next-cycle publication).
pub const LIFE_RANK_CYCLE_DAYS: u32 = 7;

/// Default 7-day cycle retention ratio (`0 bps` => ranking score resets to `0` every 7 days).
pub const DEFAULT_ROLLOVER_RETAIN_BPS: u32 = 0;

/// Maximum leaderboard rows returned per page to protect bandwidth and UI frame budgets.
pub const MAX_LEADERBOARD_PAGE_SIZE: u16 = 100;

/// Immutable paginated slice of a single life-skill leaderboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderboardPageSlice {
    pub track: LifeSkillKind,
    pub page: u16,
    pub page_size: u16,
    pub total_ranked: u32,
    pub entries: Vec<RankedEntry>,
}

/// Deterministic patch emitted for one crafter when a 7-day war epoch rolls over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonRolloverPatch {
    pub char_id: u64,
    pub profession: LifeSkillKind,
    pub published_epoch: u32,
    pub previous_season_score: u64,
    pub next_season_score: u64,
    pub decayed_score: u64,
    pub archived_epoch_rank: Option<u32>,
    pub next_active_rank: Option<u32>,
    pub next_active_rank_score: u64,
    pub next_best_rank: Option<u32>,
    pub lifetime_score: u64,
}

/// Canonical Guofeng leaderboard title for each of the four isolated tracks.
pub const fn track_board_title(kind: LifeSkillKind) -> &'static str {
    match kind {
        LifeSkillKind::EquipForge => "神匠榜",
        LifeSkillKind::Alchemy => "丹圣榜",
        LifeSkillKind::ArtifactCraft => "天工榜",
        LifeSkillKind::BeastTaming => "御灵榜",
    }
}

/// Quality score multiplier (in basis points) rewarded for 5-tier Tiangan craft outputs.
pub const fn grade_quality_bonus_bps(grade: Grade) -> u32 {
    match grade {
        Grade::Wu | Grade::Ding => 0,
        Grade::Bing => 1_500,
        Grade::Yi => 3_500,
        Grade::Jia => 7_500,
    }
}

/// Quality score multiplier (in basis points) for BeastTaming book-learning highlights
/// (`+25%` for opening a new slot or preserving the designated heart-guard skill, `+50%` if both).
pub const fn book_taming_quality_bonus_bps(
    opened_new_slot: bool,
    preserved_protected_skill: bool,
) -> u32 {
    let open_bonus = if opened_new_slot { 2_500 } else { 0 };
    let guard_bonus = if preserved_protected_skill { 2_500 } else { 0 };
    open_bonus + guard_bonus
}

/// Stepped quality score multiplier (in basis points) for BeastTaming fusion outputs (`6+` skills:
/// `+20%` -> `+35%` -> `+55%` -> `+75%`).
pub const fn fusion_skill_count_quality_bonus_bps(result_skill_count: usize) -> u32 {
    match result_skill_count {
        0..=5 => 0,
        6 => 2_000,
        7 => 3_500,
        8 => 5_500,
        _ => 7_500,
    }
}

/// Compute life-skill score earned from one completed craft/taming operation using the canonical
/// `+10%` commission reputation bonus (`DEFAULT_COMMISSION_SCORE_BONUS_BPS`).
///
/// Formula (exact overflow-safe integer arithmetic):
/// - `base = ceil(vigor_spent * recipe_tier_bps / 10_000)`
/// - `total_mult_bps = 10_000 + quality_bonus_bps + (if is_commission { 1_000 } else { 0 })`
/// - `score = ceil(base * total_mult_bps / 10_000)`
pub const fn compute_craft_score(
    vigor_spent: u32,
    recipe_tier_bps: u32,
    quality_bonus_bps: u32,
    is_commission: bool,
) -> u64 {
    compute_craft_score_with_commission_bps(
        vigor_spent,
        recipe_tier_bps,
        quality_bonus_bps,
        is_commission,
        DEFAULT_COMMISSION_SCORE_BONUS_BPS,
    )
}

/// Spec-parameterized variant of `compute_craft_score` accepting `spec.ranking.commission_score_bonus_bps`.
pub const fn compute_craft_score_with_commission_bps(
    vigor_spent: u32,
    recipe_tier_bps: u32,
    quality_bonus_bps: u32,
    is_commission: bool,
    commission_bonus_bps: u32,
) -> u64 {
    if vigor_spent == 0 || recipe_tier_bps == 0 {
        return 0;
    }
    let scale = BPS_SCALE as u128;
    let base = ((vigor_spent as u128) * (recipe_tier_bps as u128)).div_ceil(scale);
    let comm_bps = if is_commission {
        commission_bonus_bps as u128
    } else {
        0
    };
    let mult_bps = scale + (quality_bonus_bps as u128) + comm_bps;
    let total = (base * mult_bps).div_ceil(scale);
    if total > u64::MAX as u128 {
        u64::MAX
    } else {
        total as u64
    }
}

/// Pure immutable update recording one completed profession craft/taming action onto `profile`.
pub const fn record_craft_score(profile: &LifeProfile, gained_score: u64) -> LifeProfile {
    LifeProfile {
        season_score: profile.season_score.saturating_add(gained_score),
        lifetime_score: profile.lifetime_score.saturating_add(gained_score),
        total_crafts: profile.total_crafts.saturating_add(1),
        ..*profile
    }
}

/// Strict total ordering key for leaderboard stability:
/// `(season_score DESC, lifetime_score DESC, total_crafts DESC, char_id ASC)`.
pub fn compare_ledger_rows(a: &RankLedgerRow, b: &RankLedgerRow) -> Ordering {
    b.season_score
        .cmp(&a.season_score)
        .then_with(|| b.lifetime_score.cmp(&a.lifetime_score))
        .then_with(|| b.total_crafts.cmp(&a.total_crafts))
        .then_with(|| a.char_id.cmp(&b.char_id))
}

/// Returns `true` iff `row` is currently eligible to appear on `track`'s leaderboard.
pub const fn is_eligible_for_track(row: &RankLedgerRow, track: LifeSkillKind) -> bool {
    matches!(
        (row.profession, track),
        (LifeSkillKind::EquipForge, LifeSkillKind::EquipForge)
            | (LifeSkillKind::Alchemy, LifeSkillKind::Alchemy)
            | (LifeSkillKind::ArtifactCraft, LifeSkillKind::ArtifactCraft)
            | (LifeSkillKind::BeastTaming, LifeSkillKind::BeastTaming)
    ) && row.season_score > 0
}

/// Deterministically sort eligible (`season_score > 0`) rows into 1-based `RankedEntry` items.
///
/// Note: `bonus.bonus_bps` is initialized to `0` (`Apprentice`) here; apply
/// `annotate_ranked_bonuses` with `compute_rank_bonus` (Todo 3.3) to stamp live bonus curves.
pub fn sort_leaderboard_entries(entries: &[RankLedgerRow]) -> Vec<RankedEntry> {
    let mut eligible: Vec<RankLedgerRow> = entries
        .iter()
        .filter(|row| row.season_score > 0)
        .cloned()
        .collect();
    eligible.sort_by(compare_ledger_rows);
    eligible
        .into_iter()
        .enumerate()
        .map(|(idx, row)| {
            let rank = (idx + 1) as u32;
            let season_score = row.season_score;
            RankedEntry {
                rank,
                row,
                bonus: RankBonusProfile {
                    rank: Some(rank),
                    season_score,
                    bonus_bps: 0,
                    badge: RankBadge::Apprentice,
                },
            }
        })
        .collect()
}

/// Filter strictly to a single profession track (`神匠/丹圣/天工/御灵榜`) and rank deterministically.
pub fn sort_track_leaderboard(
    track: LifeSkillKind,
    entries: &[RankLedgerRow],
) -> Vec<RankedEntry> {
    let track_rows: Vec<RankLedgerRow> = entries
        .iter()
        .filter(|row| is_eligible_for_track(row, track))
        .cloned()
        .collect();
    sort_leaderboard_entries(&track_rows)
}

/// Partition mixed ledger rows into all four strictly isolated track leaderboards.
pub fn partition_four_tracks(entries: &[RankLedgerRow]) -> [(LifeSkillKind, Vec<RankedEntry>); 4] {
    [
        (
            ALL_LIFE_SKILLS[0],
            sort_track_leaderboard(ALL_LIFE_SKILLS[0], entries),
        ),
        (
            ALL_LIFE_SKILLS[1],
            sort_track_leaderboard(ALL_LIFE_SKILLS[1], entries),
        ),
        (
            ALL_LIFE_SKILLS[2],
            sort_track_leaderboard(ALL_LIFE_SKILLS[2], entries),
        ),
        (
            ALL_LIFE_SKILLS[3],
            sort_track_leaderboard(ALL_LIFE_SKILLS[3], entries),
        ),
    ]
}

/// Higher-order pure annotator attaching computed `RankBonusProfile` values to ranked entries.
pub fn annotate_ranked_bonuses(
    ranked: Vec<RankedEntry>,
    resolver: impl Fn(Option<u32>, u64) -> RankBonusProfile,
) -> Vec<RankedEntry> {
    ranked
        .into_iter()
        .map(|entry| {
            let bonus = resolver(Some(entry.rank), entry.row.season_score);
            RankedEntry { bonus, ..entry }
        })
        .collect()
}

/// Slice a ranked leaderboard into a safe 1-based page (`page >= 1`, `1 <= page_size <= 100`).
pub fn paginate_leaderboard(
    track: LifeSkillKind,
    ranked: &[RankedEntry],
    page: u16,
    page_size: u16,
) -> LeaderboardPageSlice {
    let safe_page = page.max(1);
    let safe_size = page_size.clamp(1, MAX_LEADERBOARD_PAGE_SIZE);
    let start = ((safe_page - 1) as usize).saturating_mul(safe_size as usize);
    let slice = if start >= ranked.len() {
        Vec::new()
    } else {
        let end = start.saturating_add(safe_size as usize).min(ranked.len());
        ranked[start..end].to_vec()
    };
    LeaderboardPageSlice {
        track,
        page: safe_page,
        page_size: safe_size,
        total_ranked: ranked.len() as u32,
        entries: slice,
    }
}

/// Lookup one character's ranked entry in an already-ranked track slice.
pub fn find_ranked_entry(ranked: &[RankedEntry], char_id: u64) -> Option<&RankedEntry> {
    ranked.iter().find(|entry| entry.row.char_id == char_id)
}

/// Settle a closing 7-day cycle across all four tracks:
/// - Publishes final rankings for the new 7-day cycle (`next_active_rank`, `next_active_rank_score`);
/// - Resets every crafter's cycle ranking score (`season_score`) strictly to `0`;
/// - Preserves permanent cumulative total score (`lifetime_score`) and historical `best_rank`.
pub fn settle_and_publish_cycle(
    rows: &[RankLedgerRow],
    closing_epoch: u32,
) -> Vec<SeasonRolloverPatch> {
    rollover_season_scores_for_epoch(rows, closing_epoch, DEFAULT_ROLLOVER_RETAIN_BPS)
}

/// Backward-compatible wrapper computing cycle settlement patches with explicit `retain_bps` (`0` for 7-day reset).
pub fn rollover_season_scores(
    rows: &[RankLedgerRow],
    retain_bps: u32,
) -> Vec<SeasonRolloverPatch> {
    rollover_season_scores_for_epoch(rows, 0, retain_bps)
}

fn rollover_season_scores_for_epoch(
    rows: &[RankLedgerRow],
    published_epoch: u32,
    retain_bps: u32,
) -> Vec<SeasonRolloverPatch> {
    let clamped_retain = retain_bps.min(BPS_SCALE) as u128;
    let scale = BPS_SCALE as u128;

    let mut closing_ranks: BTreeMap<(LifeSkillKind, u64), u32> = BTreeMap::new();
    for (track, ranked) in partition_four_tracks(rows) {
        for entry in ranked {
            closing_ranks.insert((track, entry.row.char_id), entry.rank);
        }
    }

    rows.iter()
        .map(|row| {
            let archived_epoch_rank = closing_ranks.get(&(row.profession, row.char_id)).copied();
            let next_best_rank = match (row.best_rank, archived_epoch_rank) {
                (Some(prev), Some(curr)) => Some(prev.min(curr)),
                (None, Some(curr)) => Some(curr),
                (prev, None) => prev,
            };
            let next_season_score =
                ((row.season_score as u128).saturating_mul(clamped_retain) / scale) as u64;
            let decayed_score = row.season_score.saturating_sub(next_season_score);
            SeasonRolloverPatch {
                char_id: row.char_id,
                profession: row.profession,
                published_epoch,
                previous_season_score: row.season_score,
                next_season_score,
                decayed_score,
                archived_epoch_rank,
                next_active_rank: archived_epoch_rank,
                next_active_rank_score: row.season_score,
                next_best_rank,
                lifetime_score: row.lifetime_score,
            }
        })
        .collect()
}

/// Pure helper applying one 7-day cycle settlement patch onto a `LifeProfile`:
/// clears `season_score` to `0`, preserves `lifetime_score`, and activates published rank for the new cycle.
pub const fn apply_cycle_patch_to_profile(
    profile: &LifeProfile,
    patch: &SeasonRolloverPatch,
) -> LifeProfile {
    LifeProfile {
        season_score: patch.next_season_score,
        lifetime_score: patch.lifetime_score,
        best_rank: patch.next_best_rank,
        active_rank_epoch: if patch.published_epoch > 0 {
            Some(patch.published_epoch)
        } else {
            profile.active_rank_epoch
        },
        active_rank: patch.next_active_rank,
        active_rank_score: patch.next_active_rank_score,
        ..*profile
    }
}

pub use crate::bonus_curve::{
    compute_active_cycle_bonus, compute_rank_bonus, profile_rank_bonus, rank_badge_label,
    rank_track_with_bonuses,
};
