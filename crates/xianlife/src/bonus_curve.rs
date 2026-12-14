//! Anti-monopoly golden rank bonus curve (`+4.0% .. +15.0%` diminishing tiers + rookie ramp).
//!
//! Design goals:
//! - Rewarding enough to motivate climbing leaderboards and attracting 仙坊 commissions
//!   (`Top 1 = +15.0%` hard cap, ranked floor `+4.0%`).
//! - Flat enough at the top (`Top 1 - Top 10 <= +3.5%`, specifically `1500 - 1200 = 300 bps`)
//!   that ordinary and mid-tier crafters stay competitive and no single player can monopolize
//!   high-grade production.

use crate::ports::{
    LifeProfile, LifeSkillKind, RankBadge, RankBonusProfile, RankLedgerRow, RankedEntry,
};
use crate::ranking::{annotate_ranked_bonuses, find_ranked_entry, sort_track_leaderboard};
use crate::spec::LifeSkillSpec;
use crate::MAX_RANK_BONUS_BPS_CAP;

/// Compute the deterministic anti-monopoly `RankBonusProfile` for a crafter.
///
/// Tier rules (validated against `life_skills.toml`):
/// - `season_score == 0`: `0 bps`, `RankBadge::Apprentice`, `rank = None`
/// - Rank `1`: `1500 bps` (`+15.0%`, `GoldSovereign`)
/// - Rank `2..=3`: `1350 bps` (`+13.5%`, `PurpleGoldSage`)
/// - Rank `4..=10`: `1200 bps` (`+12.0%`, `CinnabarVirtuoso`)
/// - Rank `11..=30`: `1000 bps` (`+10.0%`, `CyanJadeGrandmaster`)
/// - Rank `31..=80`: `800 bps` (`+8.0%`, `InkJadeMaster`)
/// - Rank `81..=200`: `600 bps` (`+6.0%`, `SilverCraftsman`)
/// - Outside Top 200 with `season_score >= 200`: `400 bps` (`+4.0%`, `BronzeArtisan`)
/// - Rookie with `0 < season_score < 200`: `floor(season_score * 350 / 200)` (`0..=348 bps`, `Apprentice`)
///
/// Hard guardrail: output `bonus_bps` is ALWAYS clamped `<= min(spec.ranking.hard_cap_bps, 1500)`.
pub fn compute_rank_bonus(
    spec: &LifeSkillSpec,
    rank: Option<u32>,
    season_score: u64,
) -> RankBonusProfile {
    if season_score == 0 {
        return RankBonusProfile {
            rank: None,
            season_score: 0,
            bonus_bps: 0,
            badge: RankBadge::Apprentice,
        };
    }

    let cfg = &spec.ranking;
    let effective_cap = cfg.hard_cap_bps.min(MAX_RANK_BONUS_BPS_CAP);

    if let Some(r) = rank.filter(|&r| r >= 1) {
        if let Some(tier) = cfg
            .tiers
            .iter()
            .find(|tier| r >= tier.min_rank && r <= tier.max_rank)
        {
            return RankBonusProfile {
                rank: Some(r),
                season_score,
                bonus_bps: tier.bonus_bps.min(effective_cap),
                badge: tier.badge,
            };
        }
    }

    let (raw_bonus, badge) = if season_score >= cfg.unranked_score_threshold {
        (cfg.unranked_scored_bonus_bps, RankBadge::BronzeArtisan)
    } else if cfg.unranked_score_threshold == 0 {
        (0, RankBadge::Apprentice)
    } else {
        let ramped = ((season_score as u128) * (cfg.rookie_ramp_max_bps as u128)
            / (cfg.unranked_score_threshold as u128)) as u32;
        (ramped.min(cfg.rookie_ramp_max_bps), RankBadge::Apprentice)
    };

    RankBonusProfile {
        rank: rank.filter(|&r| r >= 1),
        season_score,
        bonus_bps: raw_bonus.min(effective_cap),
        badge,
    }
}

/// Human-readable Guofeng title combining the rank seal badge and profession flavor.
pub const fn rank_badge_label(kind: LifeSkillKind, badge: RankBadge) -> &'static str {
    match badge {
        RankBadge::GoldSovereign => "金印·魁首",
        RankBadge::PurpleGoldSage => "紫金印·大宗师",
        RankBadge::CinnabarVirtuoso => match kind {
            LifeSkillKind::EquipForge => "朱砂印·名匠",
            LifeSkillKind::Alchemy => "朱砂印·丹尊",
            LifeSkillKind::ArtifactCraft => "朱砂印·器宗",
            LifeSkillKind::BeastTaming => "朱砂印·灵圣",
        },
        RankBadge::CyanJadeGrandmaster => "青玉印·大师",
        RankBadge::InkJadeMaster => "墨玉印·巧匠",
        RankBadge::SilverCraftsman => "素银印·良工",
        RankBadge::BronzeArtisan => "铜印·匠徒",
        RankBadge::Apprentice => "初学匠徒",
    }
}

/// Rank one isolated track and attach each entry's live anti-monopoly `RankBonusProfile`.
pub fn rank_track_with_bonuses(
    spec: &LifeSkillSpec,
    track: LifeSkillKind,
    entries: &[RankLedgerRow],
) -> Vec<RankedEntry> {
    let sorted = sort_track_leaderboard(track, entries);
    annotate_ranked_bonuses(sorted, |rank, score| compute_rank_bonus(spec, rank, score))
}

/// Pure lookup returning a character's live `RankBonusProfile` from an already-ranked track slice.
pub fn profile_rank_bonus(
    spec: &LifeSkillSpec,
    ranked: &[RankedEntry],
    char_id: u64,
    season_score: u64,
) -> RankBonusProfile {
    let rank = find_ranked_entry(ranked, char_id).map(|entry| entry.rank);
    compute_rank_bonus(spec, rank, season_score)
}

/// Compute the character's currently EFFECTIVE quality bonus for the ongoing 7-day cycle.
///
/// Strictly driven by the settled & published ranking from the PREVIOUS 7-day cycle
/// (`active_rank`, `active_rank_score`), so rankings take effect cleanly throughout the
/// new 7-day cycle without mid-cycle fluctuation, and expire automatically if the crafter
/// scored 0 ranking points in the closing cycle.
pub fn compute_active_cycle_bonus(
    spec: &LifeSkillSpec,
    profile: &LifeProfile,
) -> RankBonusProfile {
    if profile.profession.is_none() || profile.active_rank_score == 0 {
        return compute_rank_bonus(spec, None, 0);
    }
    compute_rank_bonus(spec, profile.active_rank, profile.active_rank_score)
}
