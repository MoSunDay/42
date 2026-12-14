//! Unified Daily Challenge Quota Framework (anti-infinite-farm ACID ledger with 05:00 CST reset
//! & multi-day charge banking) and Safe-Zone Base Daily Output (`dao_sparring` + `M02`–`M05` drops).

use std::sync::atomic::{AtomicI64, Ordering};

use game_data::{ActivitySpec, ChallengeStar, DialogueChallengeKind, EnlightenmentSchool, GameData, GemKind, Grade};
use xiantier::{compute_reward_scale, error_code as tier_error_code, resolve_and_validate_star};
use crate::db::{params, OptionalExtension, TursoTx as Transaction};
use shared_proto::{DailyQuotaEntry, GameErrorCode};

use crate::auth::gem_kind_to_str;
use crate::db::{grade_str, now_unix_ms, Database, DbError};
use crate::inventory::{tx_grant_items, ItemGrant};
use crate::loot::{tx_dispatch_loot_table, LootContext};

/// Convert Unix epoch milliseconds to logical server reset day (resets daily at 05:00 UTC+8 = 21:00 UTC).
pub fn server_reset_day_from_unix_ms(unix_ms: i64) -> i64 {
    const THREE_HOURS_MS: i64 = 3 * 3_600 * 1_000;
    const DAY_MS: i64 = 86_400 * 1_000;
    (unix_ms + THREE_HOURS_MS).div_euclid(DAY_MS)
}

/// Compute rolled-over `(used_today, banked_charges)` from a stored quota row at `today`.
pub fn compute_rolled_quota(
    spec: &ActivitySpec,
    stored: Option<(i64, i64, i64)>, // (reset_day, used_today, banked_charges)
    today: i64,
) -> (u16, u16) {
    let daily = spec.daily_limit;
    let max_bank = spec.max_banked_charges.max(daily);
    match stored {
        None => (0, daily.min(max_bank)),
        Some((saved_day, saved_used, saved_banked)) => {
            if today <= saved_day {
                (saved_used.max(0) as u16, saved_banked.max(0) as u16)
            } else {
                let elapsed_days = (today - saved_day).min(30) as u16;
                let added = elapsed_days.saturating_mul(daily);
                let new_banked = (saved_banked.max(0) as u16)
                    .saturating_add(added)
                    .min(max_bank);
                (0, new_banked)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityClearOutcome {
    pub activity_id: String,
    pub summary: String,
    pub rewards_summary: Vec<String>,
    pub updated_quota: DailyQuotaEntry,
}

/// Thread-safe unified daily quota & safe-zone activity service.
pub struct DailyQuotaService {
    /// `-1` uses live wall-clock 05:00 CST day; `>= 0` overrides logical server day for deterministic tests.
    override_day: AtomicI64,
}

impl Default for DailyQuotaService {
    fn default() -> Self {
        Self::new()
    }
}

impl DailyQuotaService {
    pub fn new() -> Self {
        Self {
            override_day: AtomicI64::new(-1),
        }
    }

    pub fn current_day(&self) -> i64 {
        let ov = self.override_day.load(Ordering::Relaxed);
        if ov >= 0 {
            ov
        } else {
            server_reset_day_from_unix_ms(now_unix_ms())
        }
    }

    /// Override logical server reset day (useful for deterministic multi-day rollover & banking tests).
    pub fn set_override_day(&self, day: Option<i64>) {
        self.override_day
            .store(day.unwrap_or(-1), Ordering::Relaxed);
    }

    /// Validate map/PVP/party/quota preconditions BEFORE launching an activity.
    #[allow(clippy::too_many_arguments)]
    pub fn validate_entry(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        activity_id: &str,
        current_map_id: &str,
        party_size: u8,
        cost_charges: u16,
    ) -> Result<DailyQuotaEntry, DbError> {
        let spec = data.activity(activity_id).ok_or_else(|| {
            DbError::rejected(
                GameErrorCode::BadRequest,
                format!("unknown activity '{activity_id}'"),
            )
        })?;
        let map_spec = data
            .map(current_map_id)
            .ok_or_else(|| DbError::rejected(GameErrorCode::MapNotFound, "map not found"))?;
        if spec.pvp_maps_only && !map_spec.is_pvp {
            return Err(DbError::rejected(
                GameErrorCode::ActivityRequiresPvpMap,
                format!("活动「{}」只能在开放 PVP 地图开启", spec.name),
            ));
        }
        if !spec.allowed_maps.iter().any(|m| m == current_map_id) {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!("当前地图 {current_map_id} 无法开启「{}」", spec.name),
            ));
        }
        if party_size < spec.min_party_size || party_size > spec.max_party_size {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!(
                    "「{}」要求队伍人数 {}..={}，当前 {}",
                    spec.name, spec.min_party_size, spec.max_party_size, party_size
                ),
            ));
        }

        let today = self.current_day();
        let entry = self.query_activity_quota(db, data, char_id, activity_id, today)?;
        if entry.banked_charges < cost_charges {
            return Err(DbError::rejected(
                GameErrorCode::DailyQuotaExhausted,
                format!("今日「{}」可用次数已耗尽", spec.name),
            ));
        }
        Ok(entry)
    }

    pub fn query_activity_quota(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        activity_id: &str,
        today: i64,
    ) -> Result<DailyQuotaEntry, DbError> {
        let spec = data.activity(activity_id).ok_or_else(|| {
            DbError::rejected(
                GameErrorCode::BadRequest,
                format!("unknown activity '{activity_id}'"),
            )
        })?;
        let stored: Option<(i64, i64, i64)> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT reset_day, used_today, banked_charges
                     FROM character_daily_quotas
                     WHERE char_id = ?1 AND activity_id = ?2",
                    params![char_id as i64, activity_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?)
        })?;
        let (used_today, banked_charges) = compute_rolled_quota(spec, stored, today);
        Ok(DailyQuotaEntry {
            activity_id: spec.id.clone(),
            used_today,
            daily_limit: spec.daily_limit,
            banked_charges,
        })
    }

    pub fn query_all_quotas(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
    ) -> Result<Vec<DailyQuotaEntry>, DbError> {
        let today = self.current_day();
        let mut out = Vec::with_capacity(data.activities.activities.len());
        for spec in &data.activities.activities {
            out.push(self.query_activity_quota(db, data, char_id, &spec.id, today)?);
        }
        Ok(out)
    }

    /// Atomically consume `cost_charges` quota inside an active SQLite `BEGIN IMMEDIATE` transaction.
    /// Enforces failure-cost policy (`failure_consumes_quota`) and prevents concurrent race over-farming.
    pub fn consume_quota_in_tx(
        tx: &Transaction<'_>,
        data: &GameData,
        char_id: u64,
        activity_id: &str,
        cost_charges: u16,
        is_victory: bool,
        today: i64,
    ) -> Result<DailyQuotaEntry, DbError> {
        let spec = data.activity(activity_id).ok_or_else(|| {
            DbError::rejected(
                GameErrorCode::BadRequest,
                format!("unknown activity '{activity_id}'"),
            )
        })?;
        let stored: Option<(i64, i64, i64)> = tx
            .query_row(
                "SELECT reset_day, used_today, banked_charges
                 FROM character_daily_quotas
                 WHERE char_id = ?1 AND activity_id = ?2",
                params![char_id as i64, activity_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (used_today, banked_charges) = compute_rolled_quota(spec, stored, today);

        // Defeat does NOT consume quota unless the activity explicitly penalizes failure!
        if !is_victory && !spec.failure_consumes_quota {
            return Ok(DailyQuotaEntry {
                activity_id: spec.id.clone(),
                used_today,
                daily_limit: spec.daily_limit,
                banked_charges,
            });
        }

        if banked_charges < cost_charges {
            return Err(DbError::rejected(
                GameErrorCode::DailyQuotaExhausted,
                format!("今日「{}」配额已耗尽，禁止无限刷取", spec.name),
            ));
        }

        let new_used = used_today.saturating_add(cost_charges);
        let new_banked = banked_charges - cost_charges;

        tx.execute(
            "INSERT INTO character_daily_quotas (char_id, activity_id, reset_day, used_today, banked_charges)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(char_id, activity_id) DO UPDATE SET
                reset_day = excluded.reset_day,
                used_today = excluded.used_today,
                banked_charges = excluded.banked_charges",
            params![
                char_id as i64,
                activity_id,
                today,
                new_used as i64,
                new_banked as i64
            ],
        )?;

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('daily_quota_consumed', ?1, NULL, ?2, ?3)",
            params![
                char_id as i64,
                format!(
                    r#"{{"activity":"{}","day":{},"cost":{},"victory":{},"remaining":{}}}"#,
                    activity_id, today, cost_charges, is_victory, new_banked
                ),
                now_unix_ms()
            ],
        )?;

        Ok(DailyQuotaEntry {
            activity_id: spec.id.clone(),
            used_today: new_used,
            daily_limit: spec.daily_limit,
            banked_charges: new_banked,
        })
    }

    /// Execute a safe-zone **论道演武 (`dao_sparring`)** session in `M01` (天京仙城):
    /// - Strictly capped at `daily_limit = 2/day` (zero infinite farming under concurrency)
    /// - Zero PVP artifact charge consumption
    /// - On victory, atomically deducts 1 quota and issues silver + bound C minor artifact recharge +
    ///   safe-zone Lv1 gems + C medicines.
    pub fn execute_dao_sparring(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        current_map_id: &str,
        is_victory: bool,
    ) -> Result<ActivityClearOutcome, DbError> {
        self.execute_dao_sparring_with_star(db, data, char_id, current_map_id, None, is_victory)
    }

    /// Star-parameterized 论道演武 (`star = None` preserves legacy unscaled rewards; `Some(star)` scales via `xiantier`).
    pub fn execute_dao_sparring_with_star(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        current_map_id: &str,
        requested_star: Option<ChallengeStar>,
        is_victory: bool,
    ) -> Result<ActivityClearOutcome, DbError> {
        self.validate_entry(db, data, char_id, "dao_sparring", current_map_id, 1, 1)?;
        let explicit_star = match requested_star {
            Some(s) => Some(
                resolve_and_validate_star(data, DialogueChallengeKind::DaoSparring, Some(s))
                    .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?,
            ),
            None => None,
        };
        let vigor_scale = explicit_star
            .and_then(|s| compute_reward_scale(data, DialogueChallengeKind::DaoSparring, s).ok());
        let today = self.current_day();

        db.with_immediate_tx(|tx| {
            let updated_quota = Self::consume_quota_in_tx(
                tx,
                data,
                char_id,
                "dao_sparring",
                1,
                is_victory,
                today,
            )?;

            let spar_bid = crate::life_adapter::battle_vigor::allocate_activity_battle_id(37, char_id);
            let vigor_settled = crate::life_adapter::battle_vigor::apply_battle_vigor_settlement_in_tx_scaled(
                tx,
                data,
                &crate::life_adapter::battle_vigor::BattleVigorBatch {
                    battle_id: spar_bid,
                    battle_kind: xianlife::ports::BattleKind::DaoSparring,
                    total_turns: 4,
                    loser_retreated: false,
                    winners: if is_victory { vec![char_id] } else { vec![] },
                    losers: if is_victory { vec![] } else { vec![char_id] },
                },
                vigor_scale.as_ref(),
            )?;
            if !is_victory {
                return Ok(ActivityClearOutcome {
                    activity_id: "dao_sparring".into(),
                    summary: "论道演武惜败，未扣除今日演武次数且未消耗法器充能".into(),
                    rewards_summary: vigor_settled.into_iter().map(|s| s.summary_line).collect(),
                    updated_quota,
                });
            }

            let seed = (today as u64)
                ^ char_id.wrapping_mul(0x517C_C1B7)
                ^ u64::from(updated_quota.used_today);
            let mut lctx = LootContext::new("dao_sparring", seed).with_map("M01", false);
            if let Some(s) = explicit_star {
                lctx = lctx.with_challenge_star(data, DialogueChallengeKind::DaoSparring, s);
            }
            let mut out = tx_dispatch_loot_table(tx, data, char_id, "lt_dao_sparring", lctx)?;
            if let Some(s) = explicit_star {
                if let Ok(rec) = crate::challenge_dialogue::record_challenge_star_clear_in_tx(
                    tx, data, char_id, DialogueChallengeKind::DaoSparring, s, 4,
                ) {
                    out.summary_lines.extend(rec.milestone_summary_lines);
                }
            }
            Ok(ActivityClearOutcome {
                activity_id: "dao_sparring".into(),
                summary: format!(
                    "论道演武获胜！（今日已领 {}/{} 次，未扣法器充能）",
                    updated_quota.used_today, updated_quota.daily_limit
                ),
                rewards_summary: out
                    .summary_lines
                    .into_iter()
                    .chain(vigor_settled.into_iter().map(|s| s.summary_line))
                    .collect(),
                updated_quota,
            })
        })
    }

    /// Safe-zone regional drop generator (`M02`–`M05`) bound to a daily-capped activity (`star_mansions`
    /// / `taixu_labyrinth` / `nine_heavens_tower` / `five_peaks_purge`), guaranteeing each safe map
    /// yields its exact featured gem/enlightenment/artifact/medicine profile with strict A+ tradability!
    pub fn grant_safe_zone_map_bundle_in_tx(
        tx: &Transaction<'_>,
        data: &GameData,
        char_id: u64,
        map_id: &str,
        seed: u64,
    ) -> Result<Vec<String>, DbError> {
        let map_spec = data
            .map(map_id)
            .ok_or_else(|| DbError::rejected(GameErrorCode::MapNotFound, "unknown map"))?;
        if map_spec.is_pvp {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "expected safe-zone map M01-M05",
            ));
        }

        let table_id = match map_id {
            "M02" => "lt_safe_zone_m02",
            "M03" => "lt_safe_zone_m03",
            "M04" => "lt_safe_zone_m04",
            "M05" => "lt_safe_zone_m05",
            _ => "lt_safe_zone_m01",
        };
        let out = tx_dispatch_loot_table(
            tx,
            data,
            char_id,
            table_id,
            LootContext::new("safe_zone_map", seed).with_map(map_id, false),
        )?;
        Ok(out.summary_lines)
    }
}

// ============================================================================
// Reusable ACID Reward Ledger Helpers (shared by TODO #25 and TODO #29..#32)
// ============================================================================

pub fn grant_silver_in_tx(tx: &Transaction<'_>, char_id: u64, amount: i64) -> Result<(), DbError> {
    if amount <= 0 {
        return Ok(());
    }
    tx.execute(
        "UPDATE characters SET silver = silver + ?1, version = version + 1 WHERE char_id = ?2",
        params![amount, char_id as i64],
    )?;
    Ok(())
}

pub fn grant_gems_in_tx(
    tx: &Transaction<'_>,
    data: &GameData,
    char_id: u64,
    gem_kind: GemKind,
    level: u8,
    count: u32,
) -> Result<(), DbError> {
    let def_id = format!("gem_{}_lv{level:02}", gem_kind_to_str(gem_kind));
    let _ = tx_grant_items(tx, data, char_id, &[ItemGrant::new(def_id, count)], "legacy_grant_gem")?;
    Ok(())
}

pub fn grant_medicine_in_tx(
    tx: &Transaction<'_>,
    data: &GameData,
    char_id: u64,
    medicine_id: &str,
    count: u32,
) -> Result<(), DbError> {
    let def = data.items.resolve(medicine_id).ok_or_else(|| {
        DbError::rejected(GameErrorCode::BadRequest, format!("unknown medicine '{medicine_id}'"))
    })?;
    let _ = tx_grant_items(
        tx,
        data,
        char_id,
        &[ItemGrant::new(def.id.as_str(), count)],
        "legacy_grant_medicine",
    )?;
    Ok(())
}

pub fn grant_enlightenment_stone_in_tx(
    tx: &Transaction<'_>,
    char_id: u64,
    school: EnlightenmentSchool,
    grade: Grade,
    count: u32,
) -> Result<(), DbError> {
    let key = match school {
        EnlightenmentSchool::Yanyang => "yanyang",
        EnlightenmentSchool::Youming => "youming",
        EnlightenmentSchool::Jifeng => "jifeng",
        EnlightenmentSchool::Qinglian => "qinglian",
    };
    let g_low = match grade {
        Grade::Wu => "wu",
        Grade::Ding => "ding",
        Grade::Bing => "bing",
        Grade::Yi => "yi",
        Grade::Jia => "jia",
    };
    let def_id = format!("stone_enlighten_{key}_{g_low}");
    let bound = if grade.is_tradable() { 0i64 } else { 1i64 };
    let tradable = 1 - bound;
    let now = now_unix_ms();
    tx.execute(
        "INSERT INTO character_inventory_stacks (owner_char_id, container, item_def_id, bound, count, updated_at)
         VALUES (?1, 'bag', ?2, ?3, ?4, ?5)
         ON CONFLICT(owner_char_id, container, item_def_id, bound)
         DO UPDATE SET count = count + excluded.count, updated_at = excluded.updated_at",
        params![char_id as i64, def_id, bound, count as i64, now],
    )?;
    tx.execute(
        "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
         VALUES (?1, 'enlightenment_stone', ?2, ?3, ?4, ?5)
         ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
         DO UPDATE SET count = count + excluded.count",
        params![char_id as i64, key, grade_str(grade), count as i64, tradable],
    )?;
    Ok(())
}

pub fn grant_artifact_in_tx(
    tx: &Transaction<'_>,
    data: &GameData,
    char_id: u64,
    artifact_id: &str,
    grade: Grade,
    initial_charges: u16,
) -> Result<u64, DbError> {
    let grant = ItemGrant::new(artifact_id, 1)
        .with_grade(grade)
        .with_initial_charges(initial_charges);
    let entries = tx_grant_items(tx, data, char_id, &[grant], "legacy_grant_artifact")?;
    entries
        .first()
        .and_then(|e| e.item_uid)
        .ok_or_else(|| DbError::rejected(GameErrorCode::BadRequest, "法器铸造失败"))
}
