//! Four-track leaderboard query engine (WS + HTTP) returning BOTH:
//! 1. **Published Active Cycle Board** (`published_epoch` / `published_entries` / `published_self_entry`):
//!    settled results from the previous 7-day cycle taking effect throughout the entire new cycle.
//! 2. **Live Ongoing 7-Day Cycle Board** (`entries` / `self_entry`):
//!    real-time ranking score accumulating toward the next 7-day reset & publication.

mod rollover;
pub use rollover::{
    rollover_all_professions_in_tx, settle_and_publish_life_cycle, LifeEpochRolloverSummary,
};

use std::collections::BTreeMap;

use game_data::GameData;
use shared_proto::{LifeLeaderboardView, LifeRankEntryView, WireLifeSkillKind};
use xianlife::bonus_curve::compute_rank_bonus;
use xianlife::ports::{life_skill_key, ALL_LIFE_SKILLS};
use xianlife::ranking::{LIFE_RANK_CYCLE_DAYS, MAX_LEADERBOARD_PAGE_SIZE};

use crate::db::{params, Database, DbError, OptionalExtension, TursoConn};
use crate::life_adapter::{
    cached_life_spec, domain_badge_to_wire, domain_skill_to_wire, parse_domain_profession,
    wire_skill_to_domain,
};

const MAX_LEADERBOARD_TOP: i64 = 200;

fn query_published_board_conn(
    c: &TursoConn,
    spec: &xianlife::spec::LifeSkillSpec,
    prof_key: &str,
    offset: i64,
    safe_size: u16,
    viewer_char_id: Option<u64>,
) -> Result<(Option<u32>, Vec<LifeRankEntryView>, Option<LifeRankEntryView>), DbError> {
    let latest_epoch_opt: Option<i64> = c.query_row(
        "SELECT MAX(war_epoch) FROM life_rank_history",
        (),
        |r| r.get(0),
    )?;
    let Some(latest_epoch) = latest_epoch_opt.filter(|&e| e >= 1) else {
        return Ok((None, Vec::new(), None));
    };

    let mut published_entries = Vec::new();
    if offset < MAX_LEADERBOARD_TOP {
        let limit = (safe_size as i64).min(MAX_LEADERBOARD_TOP - offset);
        let mut stmt = c.prepare(
            "SELECT h.final_rank, h.char_id, c.name, h.season_score,
                    COALESCE(lp.lifetime_score, h.season_score), COALESCE(lp.total_crafts, 0)
             FROM life_rank_history h
             JOIN characters c ON c.char_id = h.char_id
             LEFT JOIN character_life_profiles lp ON lp.char_id = h.char_id
             WHERE h.war_epoch = ?1 AND h.profession = ?2
             ORDER BY h.final_rank ASC
             LIMIT ?3 OFFSET ?4",
        )?;
        let mut rows = stmt.query(params![latest_epoch, prof_key, limit, offset])?;
        while let Some(r) = rows.next()? {
            let rank = r.get::<_, i64>(0)?.max(1) as u32;
            let char_id = r.get::<_, i64>(1)? as u64;
            let char_name: String = r.get(2)?;
            let settled_score = r.get::<_, i64>(3)?.max(0) as u64;
            let lifetime_score = r.get::<_, i64>(4)?.max(0) as u64;
            let total_crafts = r.get::<_, i64>(5)?.max(0) as u64;
            let bonus = compute_rank_bonus(spec, Some(rank), settled_score);
            published_entries.push(LifeRankEntryView {
                rank,
                char_id,
                char_name,
                season_score: settled_score,
                lifetime_score,
                total_crafts,
                bonus_bps: bonus.bonus_bps,
                badge: domain_badge_to_wire(bonus.badge),
            });
        }
    }

    let published_self_entry = if let Some(cid) = viewer_char_id {
        c.query_row(
            "SELECT h.final_rank, c.name, h.season_score,
                    COALESCE(lp.lifetime_score, h.season_score), COALESCE(lp.total_crafts, 0)
             FROM life_rank_history h
             JOIN characters c ON c.char_id = h.char_id
             LEFT JOIN character_life_profiles lp ON lp.char_id = h.char_id
             WHERE h.war_epoch = ?1 AND h.profession = ?2 AND h.char_id = ?3",
            params![latest_epoch, prof_key, cid as i64],
            |r| {
                let rank = r.get::<_, i64>(0)?.max(1) as u32;
                let char_name: String = r.get(1)?;
                let settled_score = r.get::<_, i64>(2)?.max(0) as u64;
                let lifetime_score = r.get::<_, i64>(3)?.max(0) as u64;
                let total_crafts = r.get::<_, i64>(4)?.max(0) as u64;
                let bonus = compute_rank_bonus(spec, Some(rank), settled_score);
                Ok(LifeRankEntryView {
                    rank,
                    char_id: cid,
                    char_name,
                    season_score: settled_score,
                    lifetime_score,
                    total_crafts,
                    bonus_bps: bonus.bonus_bps,
                    badge: domain_badge_to_wire(bonus.badge),
                })
            },
        )
        .optional()?
    } else {
        None
    };

    Ok((Some(latest_epoch as u32), published_entries, published_self_entry))
}

/// Paginated O(log N) indexed leaderboard query returning both the published previous-cycle
/// active rankings AND the live ongoing 7-day cycle ranking race.
pub fn query_leaderboard(
    db: &Database,
    data: &GameData,
    kind: WireLifeSkillKind,
    page: u16,
    page_size: u16,
    viewer_char_id: Option<u64>,
    next_rollover_epoch: u32,
) -> Result<LifeLeaderboardView, DbError> {
    let spec = cached_life_spec(data);
    let domain_kind = wire_skill_to_domain(kind);
    let prof_key = life_skill_key(domain_kind);
    let safe_page = page.max(1);
    let safe_size = page_size.clamp(1, MAX_LEADERBOARD_PAGE_SIZE);
    let offset = ((safe_page - 1) as i64).saturating_mul(safe_size as i64);

    db.with_conn(|c| {
        let total_ranked_raw: i64 = c.query_row(
            "SELECT COUNT(1) FROM character_life_profiles
             WHERE profession = ?1 AND season_score > 0",
            params![prof_key],
            |r| r.get(0),
        )?;
        let total_ranked = total_ranked_raw.max(0) as u32;

        let mut entries = Vec::new();
        if offset < MAX_LEADERBOARD_TOP {
            let limit = (safe_size as i64).min(MAX_LEADERBOARD_TOP - offset);
            let mut stmt = c.prepare(
                "SELECT lp.char_id, c.name, lp.season_score, lp.lifetime_score, lp.total_crafts
                 FROM character_life_profiles lp
                 JOIN characters c ON c.char_id = lp.char_id
                 WHERE lp.profession = ?1 AND lp.season_score > 0
                 ORDER BY lp.season_score DESC, lp.lifetime_score DESC, lp.total_crafts DESC, lp.char_id ASC
                 LIMIT ?2 OFFSET ?3",
            )?;
            let mut rows = stmt.query(params![prof_key, limit, offset])?;
            let mut idx = 0_u32;
            while let Some(r) = rows.next()? {
                let rank = (offset as u32) + idx + 1;
                let char_id = r.get::<_, i64>(0)? as u64;
                let char_name: String = r.get(1)?;
                let season_score = r.get::<_, i64>(2)?.max(0) as u64;
                let lifetime_score = r.get::<_, i64>(3)?.max(0) as u64;
                let total_crafts = r.get::<_, i64>(4)?.max(0) as u64;
                let projected_bonus = compute_rank_bonus(spec, Some(rank), season_score);
                entries.push(LifeRankEntryView {
                    rank,
                    char_id,
                    char_name,
                    season_score,
                    lifetime_score,
                    total_crafts,
                    bonus_bps: projected_bonus.bonus_bps,
                    badge: domain_badge_to_wire(projected_bonus.badge),
                });
                idx += 1;
            }
        }

        let self_entry = if let Some(cid) = viewer_char_id {
            let row: Option<(String, i64, i64, i64)> = c
                .query_row(
                    "SELECT c.name, lp.season_score, lp.lifetime_score, lp.total_crafts
                     FROM character_life_profiles lp
                     JOIN characters c ON c.char_id = lp.char_id
                     WHERE lp.char_id = ?1 AND lp.profession = ?2 AND lp.season_score > 0",
                    params![cid as i64, prof_key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((char_name, ss, ls, tc)) = row {
                let ahead: i64 = c.query_row(
                    "SELECT COUNT(1) FROM character_life_profiles
                     WHERE profession = ?1 AND season_score > 0
                       AND (
                         season_score > ?2
                         OR (season_score = ?2 AND lifetime_score > ?3)
                         OR (season_score = ?2 AND lifetime_score = ?3 AND total_crafts > ?4)
                         OR (season_score = ?2 AND lifetime_score = ?3 AND total_crafts = ?4 AND char_id < ?5)
                       )",
                    params![prof_key, ss, ls, tc, cid as i64],
                    |r| r.get(0),
                )?;
                let rank = (ahead.max(0) as u32) + 1;
                let projected = compute_rank_bonus(spec, Some(rank), ss.max(0) as u64);
                Some(LifeRankEntryView {
                    rank,
                    char_id: cid,
                    char_name,
                    season_score: ss.max(0) as u64,
                    lifetime_score: ls.max(0) as u64,
                    total_crafts: tc.max(0) as u64,
                    bonus_bps: projected.bonus_bps,
                    badge: domain_badge_to_wire(projected.badge),
                })
            } else {
                None
            }
        } else {
            None
        };

        let (published_epoch, published_entries, published_self_entry) =
            query_published_board_conn(c, spec, prof_key, offset, safe_size, viewer_char_id)?;

        Ok(LifeLeaderboardView {
            kind,
            page: safe_page,
            page_size: safe_size,
            total_ranked,
            entries,
            self_entry,
            next_rollover_epoch,
            cycle_days: LIFE_RANK_CYCLE_DAYS as u8,
            published_epoch,
            published_entries,
            published_self_entry,
        })
    })
}

/// Parse HTTP query string for `GET /life/leaderboard?kind=...&page=...&page_size=...&char_id=...`.
pub fn query_leaderboard_http_json(
    db: &Database,
    data: &GameData,
    raw_path: &str,
    next_rollover_epoch: u32,
) -> Result<Vec<u8>, DbError> {
    let query = raw_path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut kind_opt: Option<WireLifeSkillKind> = None;
    let mut page: u16 = 1;
    let mut page_size: u16 = 20;
    let mut char_id: Option<u64> = None;

    for pair in query.split('&').filter(|s| !s.is_empty()) {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "kind" => kind_opt = parse_domain_profession(Some(v)).map(domain_skill_to_wire),
                "page" => { if let Ok(p) = v.parse::<u16>() { page = p; } }
                "page_size" => { if let Ok(ps) = v.parse::<u16>() { page_size = ps; } }
                "char_id" => { if let Ok(cid) = v.parse::<u64>() { char_id = Some(cid); } }
                _ => {}
            }
        }
    }

    if let Some(kind) = kind_opt {
        let board = query_leaderboard(db, data, kind, page, page_size, char_id, next_rollover_epoch)?;
        Ok(serde_json::to_vec(&board)?)
    } else {
        let mut all = BTreeMap::new();
        for domain_kind in ALL_LIFE_SKILLS {
            let wire_kind = domain_skill_to_wire(domain_kind);
            let board = query_leaderboard(db, data, wire_kind, page, page_size, char_id, next_rollover_epoch)?;
            all.insert(life_skill_key(domain_kind), board);
        }
        Ok(serde_json::to_vec(&all)?)
    }
}
