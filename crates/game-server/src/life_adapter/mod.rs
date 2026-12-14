//! Thin host adapter bridging `game-server` Turso persistence, combat settlement,
//! inventory, and WebSocket gateway to the standalone pure-functional `crates/xianlife` crate.

pub mod battle_vigor;
pub mod commission_tx;
pub mod craft_tx;
pub mod leaderboard;
pub mod profession_tx;
pub mod profile;
pub mod talisman;
pub mod taming_tx;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use game_data::GameData;
use shared_proto::{GameErrorCode, WireLifeRankBadge, WireLifeSkillKind};
use xianlife::bonus_curve::compute_active_cycle_bonus;
use xianlife::error::{error_code as life_error_code, LifeError};
use xianlife::ports::{
    life_skill_key, LifeProfile, LifeSkillKind, RankBadge, RankBonusProfile, VigorState,
};
use xianlife::spec::{load_embedded_spec, LifeSkillSpec};

use crate::db::{now_unix_ms, params, Database, DbError, OptionalExtension, TursoTx};

static LIFE_SPEC_CACHE: OnceLock<LifeSkillSpec> = OnceLock::new();

/// Pure cached accessor for the validated canonical `LifeSkillSpec`.
pub fn cached_life_spec(data: &GameData) -> &'static LifeSkillSpec {
    LIFE_SPEC_CACHE.get_or_init(|| {
        load_embedded_spec(data).expect("embedded life_skills.toml must pass all startup redlines")
    })
}

/// Convert Unix epoch milliseconds to a deterministic UTC day integer (`days since epoch`).
pub fn unix_ms_to_day_key(unix_ms: i64) -> u32 {
    (unix_ms.max(0) / 86_400_000) as u32
}

/// Current UTC day key used for daily battle vigor soft cap and daily talisman limit windows.
pub fn current_day_key_utc() -> u32 {
    unix_ms_to_day_key(now_unix_ms())
}

/// Map `xianlife::LifeError` cleanly into `DbError` with its exact wire `GameErrorCode`.
pub fn map_life_err(err: LifeError) -> DbError {
    let code = life_error_code(&err);
    DbError::rejected(code, err.to_string())
}

pub const fn wire_skill_to_domain(kind: WireLifeSkillKind) -> LifeSkillKind {
    match kind {
        WireLifeSkillKind::EquipForge => LifeSkillKind::EquipForge,
        WireLifeSkillKind::Alchemy => LifeSkillKind::Alchemy,
        WireLifeSkillKind::ArtifactCraft => LifeSkillKind::ArtifactCraft,
        WireLifeSkillKind::BeastTaming => LifeSkillKind::BeastTaming,
    }
}

pub const fn domain_skill_to_wire(kind: LifeSkillKind) -> WireLifeSkillKind {
    match kind {
        LifeSkillKind::EquipForge => WireLifeSkillKind::EquipForge,
        LifeSkillKind::Alchemy => WireLifeSkillKind::Alchemy,
        LifeSkillKind::ArtifactCraft => WireLifeSkillKind::ArtifactCraft,
        LifeSkillKind::BeastTaming => WireLifeSkillKind::BeastTaming,
    }
}

pub const fn domain_badge_to_wire(badge: RankBadge) -> WireLifeRankBadge {
    match badge {
        RankBadge::Apprentice => WireLifeRankBadge::Apprentice,
        RankBadge::BronzeArtisan => WireLifeRankBadge::BronzeArtisan,
        RankBadge::SilverCraftsman => WireLifeRankBadge::SilverCraftsman,
        RankBadge::InkJadeMaster => WireLifeRankBadge::InkJadeMaster,
        RankBadge::CyanJadeGrandmaster => WireLifeRankBadge::CyanJadeGrandmaster,
        RankBadge::CinnabarVirtuoso => WireLifeRankBadge::CinnabarVirtuoso,
        RankBadge::PurpleGoldSage => WireLifeRankBadge::PurpleGoldSage,
        RankBadge::GoldSovereign => WireLifeRankBadge::GoldSovereign,
    }
}

pub fn parse_domain_profession(raw: Option<&str>) -> Option<LifeSkillKind> {
    match raw {
        Some("equip_forge") => Some(LifeSkillKind::EquipForge),
        Some("alchemy") => Some(LifeSkillKind::Alchemy),
        Some("artifact_craft") => Some(LifeSkillKind::ArtifactCraft),
        Some("beast_taming") => Some(LifeSkillKind::BeastTaming),
        _ => None,
    }
}

/// Lazily provision a character's `character_life_profiles` row (default starter vigor = 120)
/// inside an open immediate transaction. Returns `false` if `char_id` does not exist in `characters`.
pub fn ensure_life_profile_in_tx(
    tx: &TursoTx<'_>,
    spec: &LifeSkillSpec,
    char_id: u64,
    day_key: u32,
    now_ms: i64,
) -> Result<bool, DbError> {
    if char_id == 0 {
        return Ok(false);
    }
    let exists: i64 = tx.query_row(
        "SELECT COUNT(1) FROM characters WHERE char_id = ?1",
        params![char_id as i64],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Ok(false);
    }
    tx.execute(
        "INSERT OR IGNORE INTO character_life_profiles (
            char_id, profession, vigor, daily_vigor_gained, daily_vigor_day_key,
            daily_talisman_used, daily_talisman_day_key, season_score, lifetime_score,
            total_crafts, best_rank, last_respec_at, version, updated_at
         ) VALUES (?1, NULL, ?2, 0, ?3, 0, ?3, 0, 0, 0, NULL, NULL, 1, ?4)",
        params![
            char_id as i64,
            spec.vigor.starter as i64,
            day_key as i64,
            now_ms
        ],
    )?;
    Ok(true)
}

/// Read current `VigorState` for an existing `character_life_profiles` row.
pub fn load_vigor_state_in_tx(tx: &TursoTx<'_>, char_id: u64) -> Result<Option<VigorState>, DbError> {
    tx.query_row(
        "SELECT vigor, daily_vigor_gained, daily_vigor_day_key, daily_talisman_used, daily_talisman_day_key
         FROM character_life_profiles WHERE char_id = ?1",
        params![char_id as i64],
        |r| {
            Ok(VigorState {
                current_vigor: r.get::<_, i64>(0)?.max(0) as u32,
                daily_vigor_gained: r.get::<_, i64>(1)?.max(0) as u32,
                daily_vigor_day_key: r.get::<_, i64>(2)?.max(0) as u32,
                daily_talisman_used: r.get::<_, i64>(3)?.max(0) as u32,
                daily_talisman_day_key: r.get::<_, i64>(4)?.max(0) as u32,
            })
        },
    )
    .optional()
    .map_err(DbError::from)
}

/// Load a character's full `LifeProfile`, display name, and optimistic `version` inside a tx.
pub fn load_full_life_profile_in_tx(
    tx: &TursoTx<'_>,
    spec: &LifeSkillSpec,
    char_id: u64,
    now_ms: i64,
) -> Result<(LifeProfile, String, i64), DbError> {
    let day_key = unix_ms_to_day_key(now_ms);
    if !ensure_life_profile_in_tx(tx, spec, char_id, day_key, now_ms)? {
        return Err(DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在"));
    }
    let char_name: String = tx.query_row(
        "SELECT name FROM characters WHERE char_id = ?1",
        params![char_id as i64],
        |r| r.get(0),
    )?;
    let (profile, version) = tx.query_row(
        "SELECT profession, vigor, daily_vigor_gained, daily_vigor_day_key,
                daily_talisman_used, daily_talisman_day_key,
                season_score, lifetime_score, total_crafts, best_rank, last_respec_at,
                active_rank_epoch, active_rank, active_rank_score, version
         FROM character_life_profiles WHERE char_id = ?1",
        params![char_id as i64],
        |r| {
            let prof_raw: Option<String> = r.get(0)?;
            Ok((
                LifeProfile {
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
                },
                r.get::<_, i64>(14)?,
            ))
        },
    )?;
    Ok((profile, char_name, version))
}

/// Compute a character's ongoing 7-day cycle live ranking position (informational preview only;
/// does NOT take effect until the 7-day cycle settles and publishes for the next cycle).
pub fn query_live_cycle_rank_in_tx(
    tx: &TursoTx<'_>,
    profile: &LifeProfile,
) -> Result<Option<u32>, DbError> {
    let Some(prof) = profile.profession else {
        return Ok(None);
    };
    if profile.season_score == 0 {
        return Ok(None);
    }
    let ahead: i64 = tx.query_row(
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

/// Authoritative active `RankBonusProfile` applied during crafting, taming & commissions.
///
/// Strictly driven by the settled & published results of the PREVIOUS 7-day cycle
/// (`active_rank`, `active_rank_score`), so rankings take effect cleanly throughout the
/// entire new 7-day cycle and expire when a crafter scores 0 in a cycle.
pub fn compute_live_bonus_in_tx(
    _tx: &TursoTx<'_>,
    spec: &LifeSkillSpec,
    profile: &LifeProfile,
) -> Result<RankBonusProfile, DbError> {
    Ok(compute_active_cycle_bonus(spec, profile))
}

/// Persist an updated `LifeProfile` under optimistic version locking (`version = expected_ver`).
pub fn save_life_profile_in_tx(
    tx: &TursoTx<'_>,
    profile: &LifeProfile,
    expected_version: i64,
    now_ms: i64,
) -> Result<(), DbError> {
    let prof_key = profile.profession.map(life_skill_key);
    let updated = tx.execute(
        "UPDATE character_life_profiles
         SET profession = ?1, vigor = ?2, daily_vigor_gained = ?3, daily_vigor_day_key = ?4,
             daily_talisman_used = ?5, daily_talisman_day_key = ?6,
             season_score = ?7, lifetime_score = ?8, total_crafts = ?9,
             best_rank = ?10, last_respec_at = ?11,
             active_rank_epoch = ?12, active_rank = ?13, active_rank_score = ?14,
             version = version + 1, updated_at = ?15
         WHERE char_id = ?16 AND version = ?17",
        params![
            prof_key,
            profile.vigor.current_vigor as i64,
            profile.vigor.daily_vigor_gained as i64,
            profile.vigor.daily_vigor_day_key as i64,
            profile.vigor.daily_talisman_used as i64,
            profile.vigor.daily_talisman_day_key as i64,
            profile.season_score as i64,
            profile.lifetime_score as i64,
            profile.total_crafts as i64,
            profile.best_rank.map(|r| r as i64),
            profile.last_respec_at_ms,
            profile.active_rank_epoch.map(|e| e as i64),
            profile.active_rank.map(|r| r as i64),
            profile.active_rank_score as i64,
            now_ms,
            profile.char_id as i64,
            expected_version
        ],
    )?;
    if updated != 1 {
        return Err(DbError::rejected(
            GameErrorCode::IdempotencyConflict,
            "生活技能状态并发冲突，已原子回滚",
        ));
    }
    Ok(())
}

/// Read aggregated `(item_def_id -> total bag count across bound & unbound stacks)` inside a tx.
pub fn read_bag_material_map_in_tx(
    tx: &TursoTx<'_>,
    char_id: u64,
) -> Result<BTreeMap<String, u32>, DbError> {
    let mut stmt = tx.prepare(
        "SELECT item_def_id, SUM(count) FROM character_inventory_stacks
         WHERE owner_char_id = ?1 AND container = 'bag' AND count > 0
         GROUP BY item_def_id",
    )?;
    let mut rows = stmt.query(params![char_id as i64])?;
    let mut map = BTreeMap::new();
    while let Some(r) = rows.next()? {
        let def_id: String = r.get(0)?;
        let cnt: i64 = r.get(1)?;
        if cnt > 0 {
            map.insert(def_id, cnt.min(i64::from(u32::MAX)) as u32);
        }
    }
    Ok(map)
}

/// Convenience read-only vigor lookup for integration tests and HUD refresh.
pub fn read_character_vigor(db: &Database, data: &GameData, char_id: u64) -> Result<u32, DbError> {
    let spec = cached_life_spec(data);
    db.with_conn(|c| {
        let val: Option<i64> = c
            .query_row(
                "SELECT vigor FROM character_life_profiles WHERE char_id = ?1",
                params![char_id as i64],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val.map(|v| v.max(0) as u32).unwrap_or(spec.vigor.starter))
    })
}
