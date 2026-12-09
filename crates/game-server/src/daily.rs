//! Unified Daily Challenge Quota Framework (anti-infinite-farm ACID ledger with 05:00 CST reset
//! & multi-day charge banking) and Safe-Zone Base Daily Output (`dao_sparring` + `M02`–`M05` drops).

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use game_core::{ArtifactInstance, DeterministicRng};
use game_data::{ActivitySpec, EnlightenmentSchool, GameData, GemKind, Grade};
use rusqlite::{params, OptionalExtension, Transaction};
use shared_proto::{DailyQuotaEntry, GameErrorCode};

use crate::auth::gem_kind_to_str;
use crate::db::{grade_str, now_unix_ms, Database, DbError};

static NEXT_REWARD_ITEM_ID: AtomicU64 = AtomicU64::new(500_000);

pub fn next_reward_item_id() -> u64 {
    NEXT_REWARD_ITEM_ID.fetch_add(1, Ordering::Relaxed)
}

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
        self.validate_entry(db, data, char_id, "dao_sparring", current_map_id, 1, 1)?;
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

            if !is_victory {
                return Ok(ActivityClearOutcome {
                    activity_id: "dao_sparring".into(),
                    summary: "论道演武惜败，未扣除今日演武次数且未消耗法器充能".into(),
                    rewards_summary: vec![],
                    updated_quota,
                });
            }

            let silver = data.economy.silver_faucets_per_clear.dao_sparring as i64;
            grant_silver_in_tx(tx, char_id, silver)?;

            // Deterministic safe-zone base gem rotation (Changsheng / Xuantie / Biyu)
            let gem_kind = match (char_id + updated_quota.used_today as u64 + today as u64) % 3 {
                0 => GemKind::Changsheng,
                1 => GemKind::Xuantie,
                _ => GemKind::Biyu,
            };
            grant_gems_in_tx(tx, data, char_id, gem_kind, 1, 2)?;

            // Minor C-grade bound artifact copy for same-artifact recharging
            let art_id = if updated_quota.used_today % 2 == 1 {
                "art_chengfeng_seal"
            } else {
                "art_hanyu_pendant"
            };
            grant_artifact_in_tx(tx, data, char_id, art_id, Grade::C, 2)?;

            // Starter C-grade medicines (bound)
            grant_medicine_in_tx(tx, data, char_id, "med_heal_c", 2)?;
            grant_medicine_in_tx(tx, data, char_id, "med_mp_c", 2)?;

            let rewards_summary = vec![
                format!("银两 +{silver}"),
                format!("1 级{} x2（安全区绑定）", gem_kind_to_str(gem_kind)),
                format!("C 级法器「{art_id}」x1（可用于同名充能）"),
                "C 级回血/回蓝药各 x2".into(),
            ];
            Ok(ActivityClearOutcome {
                activity_id: "dao_sparring".into(),
                summary: format!(
                    "论道演武获胜！（今日已领 {}/{} 次，未扣法器充能）",
                    updated_quota.used_today, updated_quota.daily_limit
                ),
                rewards_summary,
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

        let mut rng = DeterministicRng::new(seed ^ char_id.wrapping_mul(0x517C_C1B7));
        let mut summary = Vec::new();
        match map_id {
            "M02" => {
                // 青丘灵林：寒玉佩 + 疾风点化石 + 解封药
                grant_artifact_in_tx(tx, data, char_id, "art_hanyu_pendant", Grade::C, 3)?;
                let stone_grade = if rng.next_u64() % 100 < 20 {
                    Grade::B
                } else {
                    Grade::C
                };
                grant_enlightenment_stone_in_tx(
                    tx,
                    char_id,
                    EnlightenmentSchool::Jifeng,
                    stone_grade,
                    1,
                )?;
                grant_medicine_in_tx(tx, data, char_id, "med_cleanse_seal_c", 2)?;
                summary.push("青丘灵林：C 级寒玉佩 x1、疾风点化石 x1、解封散 x2".into());
            }
            "M03" => {
                // 百草灵谷：长生琥珀 + 镇岳印 + 回血/回蓝药
                grant_gems_in_tx(tx, data, char_id, GemKind::Changsheng, 1, 3)?;
                grant_medicine_in_tx(tx, data, char_id, "med_heal_c", 3)?;
                grant_medicine_in_tx(tx, data, char_id, "med_mp_c", 3)?;
                summary.push("百草灵谷：1 级长生琥珀 x3、回血/回蓝药各 x3".into());
            }
            "M04" => {
                // 墨竹山庄：玄铁晶 + 玄甲盾
                grant_gems_in_tx(tx, data, char_id, GemKind::Xuantie, 1, 3)?;
                grant_artifact_in_tx(tx, data, char_id, "art_xuanjia_shield", Grade::C, 3)?;
                summary.push("墨竹山庄：1 级玄铁晶 x3、C 级玄甲盾 x1".into());
            }
            "M05" => {
                // 沧澜水府：碧玉髓 + B 级甘霖润世樽（仍低于 A 级保持绑定）+ 青莲点化石
                grant_gems_in_tx(tx, data, char_id, GemKind::Biyu, 1, 3)?;
                grant_artifact_in_tx(tx, data, char_id, "art_ganlin_chalice", Grade::B, 3)?;
                grant_enlightenment_stone_in_tx(
                    tx,
                    char_id,
                    EnlightenmentSchool::Qinglian,
                    Grade::C,
                    1,
                )?;
                summary.push("沧澜水府：1 级碧玉髓 x3、B 级甘霖润世樽 x1、青莲点化石 x1".into());
            }
            _ => {
                // M01 天京仙城：基础银两与补给药
                grant_silver_in_tx(tx, char_id, 5_000)?;
                grant_medicine_in_tx(tx, data, char_id, "med_heal_c", 2)?;
                summary.push("天京仙城：银两 +5000、回血药 x2".into());
            }
        }
        Ok(summary)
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
    let tradable = if level >= data.gems.tradable_min_level {
        1
    } else {
        0
    };
    tx.execute(
        "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
         VALUES (?1, 'gem', ?2, ?3, ?4, ?5)
         ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
         DO UPDATE SET count = count + excluded.count",
        params![
            char_id as i64,
            gem_kind_to_str(gem_kind),
            level.to_string(),
            count as i64,
            tradable
        ],
    )?;
    Ok(())
}

pub fn grant_medicine_in_tx(
    tx: &Transaction<'_>,
    data: &GameData,
    char_id: u64,
    medicine_id: &str,
    count: u32,
) -> Result<(), DbError> {
    let spec = data.medicine(medicine_id).ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown medicine '{medicine_id}'"),
        )
    })?;
    let tradable = if spec.grade.is_tradable() { 1 } else { 0 };
    tx.execute(
        "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
         VALUES (?1, 'medicine', ?2, ?3, ?4, ?5)
         ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
         DO UPDATE SET count = count + excluded.count",
        params![
            char_id as i64,
            medicine_id,
            grade_str(spec.grade),
            count as i64,
            tradable
        ],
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
    let tradable = if grade.is_tradable() { 1 } else { 0 };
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
    let item_id = next_reward_item_id();
    let inst = ArtifactInstance::new(data, item_id, artifact_id, grade, initial_charges)
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
    let tradable = if inst.grade.is_tradable() { 1 } else { 0 };
    tx.execute(
        "INSERT INTO character_artifacts (
            item_id, owner_char_id, artifact_id, grade, charges, max_charges,
            equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, 0, 0, ?7, 1, ?8)",
        params![
            item_id as i64,
            char_id as i64,
            inst.artifact_id,
            grade_str(grade),
            inst.charges as i64,
            inst.max_charges as i64,
            tradable,
            now_unix_ms()
        ],
    )?;
    Ok(item_id)
}
