//! Read-only & transactional `LifeProfileView` snapshot builders for `game-server`.

use game_data::GameData;
use shared_proto::LifeProfileView;
use xianlife::bonus_curve::compute_active_cycle_bonus;
use xianlife::ports::{life_skill_key, LifeProfile, VigorState};
use xianlife::profession::respec_ready_at_ms;
use xianlife::spec::LifeSkillSpec;

use crate::db::{now_unix_ms, params, Database, DbError, OptionalExtension, TursoConn, TursoTx};
use crate::life_adapter::{
    cached_life_spec, domain_badge_to_wire, domain_skill_to_wire, ensure_life_profile_in_tx,
    load_full_life_profile_in_tx, parse_domain_profession, query_live_cycle_rank_in_tx,
    unix_ms_to_day_key,
};

fn build_view_from_profile(
    spec: &LifeSkillSpec,
    profile: &LifeProfile,
    live_cycle_rank: Option<u32>,
    day_key: u32,
) -> LifeProfileView {
    let bonus = compute_active_cycle_bonus(spec, profile);
    let daily_vigor_gained = if profile.vigor.daily_vigor_day_key == day_key {
        profile.vigor.daily_vigor_gained
    } else {
        0
    };
    let daily_talisman_used = if profile.vigor.daily_talisman_day_key == day_key {
        profile.vigor.daily_talisman_used
    } else {
        0
    };
    LifeProfileView {
        profession: profile.profession.map(domain_skill_to_wire),
        current_vigor: profile.vigor.current_vigor,
        max_vigor: spec.vigor.max,
        daily_vigor_gained,
        daily_talisman_used,
        daily_talisman_limit: spec.vigor.talisman.daily_use_limit,
        season_score: profile.season_score,
        lifetime_score: profile.lifetime_score,
        total_crafts: profile.total_crafts,
        current_rank: bonus.rank,
        best_rank: profile.best_rank,
        bonus_bps: bonus.bonus_bps,
        badge: domain_badge_to_wire(bonus.badge),
        respec_ready_at_ms: respec_ready_at_ms(spec, profile),
        active_rank_epoch: profile.active_rank_epoch,
        active_rank_score: profile.active_rank_score,
        live_cycle_rank,
    }
}

/// Build `LifeProfileView` inside an already open transaction (reflecting latest mutations).
pub fn build_life_profile_view_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    now_ms: i64,
) -> Result<LifeProfileView, DbError> {
    let spec = cached_life_spec(data);
    let day_key = unix_ms_to_day_key(now_ms);
    let (profile, _, _) = load_full_life_profile_in_tx(tx, spec, char_id, now_ms)?;
    let live_rank = query_live_cycle_rank_in_tx(tx, &profile)?;
    Ok(build_view_from_profile(spec, &profile, live_rank, day_key))
}

fn query_live_cycle_rank_conn(
    conn: &TursoConn,
    profile: &LifeProfile,
) -> Result<Option<u32>, DbError> {
    let Some(prof) = profile.profession else {
        return Ok(None);
    };
    if profile.season_score == 0 {
        return Ok(None);
    }
    let ahead: i64 = conn.query_row(
        "SELECT COUNT(1) FROM character_life_profiles
         WHERE profession = ?1 AND season_score > 0
           AND (
             season_score > ?2
             OR (season_score = ?2 AND lifetime_score > ?3)
             OR (season_score = ?2 AND lifetime_score = ?3 AND total_crafts > ?4)
             OR (season_score = ?2 AND lifetime_score = ?3 AND total_crafts = ?4 AND char_id < ?5)
           )",
        params![
            life_skill_key(prof),
            profile.season_score as i64,
            profile.lifetime_score as i64,
            profile.total_crafts as i64,
            profile.char_id as i64
        ],
        |r| r.get(0),
    )?;
    Ok(Some((ahead.max(0) as u32).saturating_add(1)))
}

/// Read-only `LifeProfileView` snapshot builder (lazily provisions row if absent).
pub fn build_life_profile_view(
    db: &Database,
    data: &GameData,
    char_id: u64,
) -> Result<LifeProfileView, DbError> {
    let spec = cached_life_spec(data);
    let now_ms = now_unix_ms();
    let day_key = unix_ms_to_day_key(now_ms);

    let loaded: Option<LifeProfile> = db.with_conn(|c| {
        c.query_row(
            "SELECT profession, vigor, daily_vigor_gained, daily_vigor_day_key,
                    daily_talisman_used, daily_talisman_day_key,
                    season_score, lifetime_score, total_crafts, best_rank, last_respec_at,
                    active_rank_epoch, active_rank, active_rank_score
             FROM character_life_profiles WHERE char_id = ?1",
            params![char_id as i64],
            |r| {
                let prof_raw: Option<String> = r.get(0)?;
                Ok(LifeProfile {
                    char_id,
                    profession: parse_domain_profession(prof_raw.as_deref()),
                    vigor: VigorState {
                        current_vigor: r.get::<_, i64>(1)?.max(0) as u32,
                        daily_vigor_gained: r.get::<_, i64>(2)?.max(0) as u32,
                        daily_vigor_day_key: r.get::<_, i64>(3)?.max(0) as u32,
                        daily_talisman_used: r.get::<_, i64>(4)?.max(0) as u32,
                        daily_talisman_day_key: r.get::<_, i64>(5)?.max(0) as u32,
                    },
                    season_score: r.get::<_, i64>(6)?.max(0) as u64,
                    lifetime_score: r.get::<_, i64>(7)?.max(0) as u64,
                    total_crafts: r.get::<_, i64>(8)?.max(0) as u64,
                    best_rank: r.get::<_, Option<i64>>(9)?.map(|v| v.max(1) as u32),
                    last_respec_at_ms: r.get(10)?,
                    active_rank_epoch: r.get::<_, Option<i64>>(11)?.map(|v| v.max(1) as u32),
                    active_rank: r.get::<_, Option<i64>>(12)?.map(|v| v.max(1) as u32),
                    active_rank_score: r.get::<_, i64>(13)?.max(0) as u64,
                })
            },
        )
        .optional()
        .map_err(DbError::from)
    })?;

    let profile = match loaded {
        Some(p) => p,
        None => {
            db.with_immediate_tx(|tx| {
                ensure_life_profile_in_tx(tx, spec, char_id, day_key, now_ms)?;
                Ok(())
            })?;
            LifeProfile {
                char_id,
                vigor: VigorState {
                    current_vigor: spec.vigor.starter,
                    daily_vigor_day_key: day_key,
                    daily_talisman_day_key: day_key,
                    ..VigorState::default()
                },
                ..LifeProfile::default()
            }
        }
    };

    let live_rank = db.with_conn(|c| query_live_cycle_rank_conn(c, &profile))?;
    Ok(build_view_from_profile(spec, &profile, live_rank, day_key))
}
