//! 九重问道塔试炼 (`nine_heavens_tower`, 50 floors + first-clear + 10/day farming cap).

use std::collections::HashMap;
use std::sync::Mutex;

use game_data::{ChallengeStar, DialogueChallengeKind, GameData, GemKind, Grade};
use xiantier::{error_code as tier_error_code, resolve_and_validate_star};
use shared_proto::{DailyQuotaEntry, GameErrorCode};

use crate::daily::DailyQuotaService;
use crate::db::{now_unix_ms, params, Database, DbError};
use crate::inventory::ItemGrant;
use crate::loot::{tx_dispatch_loot_table, tx_grant_structured_rewards, LootContext};

use super::tower_battle::run_tower_floor_battle;
use super::{gem_def_id, TOWER_MAX_FLOOR};

// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TowerClearOutcome {
    pub floor: u8,
    pub is_first_clear: bool,
    pub victory: bool,
    pub turns_played: u16,
    pub highest_floor_now: u8,
    pub summary: String,
    pub rewards_summary: Vec<String>,
    pub updated_quota: Option<DailyQuotaEntry>,
}

/// Authoritative 50-floor Nine Heavens Tower manager separating permanent first-clear progression
/// from the strict 10-floor daily farming quota.
#[derive(Default)]
pub struct NineHeavensTowerManager {
    /// `char_id -> highest_floor_cleared` (0..=50). Hydrated lazily from `audit_logs` on restart.
    progress: Mutex<HashMap<u64, u8>>,
}

impl NineHeavensTowerManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn highest_floor(&self, db: &Database, char_id: u64) -> u8 {
        if let Some(&f) = self.progress.lock().unwrap().get(&char_id) {
            return f;
        }
        // Hydrate persisted highest floor from audit_logs if server restarted
        let persisted: u8 = db
            .with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT detail_json FROM audit_logs
                     WHERE action_type = 'tower_first_clear' AND actor_char_id = ?1",
                )?;
                let rows = stmt
                    .query_map([char_id as i64], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut max_f = 0u8;
                for d in rows {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&d) {
                        max_f = max_f.max(v["floor"].as_u64().unwrap_or(0) as u8);
                    }
                }
                Ok(max_f)
            })
            .unwrap_or(0);
        self.progress.lock().unwrap().insert(char_id, persisted);
        persisted
    }

    /// Challenge `floor` (`1..=50`) in `M01` 天京仙城:
    /// - `floor == highest + 1` -> **First-Clear Climb**: does NOT consume the daily 10-floor quota,
    ///   permanently unlocks `highest = floor` on victory, and awards one-time milestone rewards!
    /// - `floor <= highest` -> **Daily Farming / Trial**: strictly bounded by `daily_limit = 10` floors/day
    ///   and issues steady Lv1-3 gems, C/B salvage blanks, minor recharge artifacts, and `2,200` silver!
    #[allow(clippy::too_many_arguments)]
    pub fn challenge_floor(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        char_id: u64,
        current_map_id: &str,
        floor: u8,
        forced_outcome: Option<bool>,
        seed: u64,
    ) -> Result<TowerClearOutcome, DbError> {
        self.challenge_floor_with_star(db, data, daily, char_id, current_map_id, floor, None, forced_outcome, seed)
    }

    /// Star-parameterized 九重问道塔 floor challenge (`star = None` preserves legacy defaults).
    #[allow(clippy::too_many_arguments)]
    pub fn challenge_floor_with_star(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        char_id: u64,
        current_map_id: &str,
        floor: u8,
        requested_star: Option<ChallengeStar>,
        forced_outcome: Option<bool>,
        seed: u64,
    ) -> Result<TowerClearOutcome, DbError> {
        let resolved_star = resolve_and_validate_star(data, DialogueChallengeKind::NineHeavensTower, requested_star)
            .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?;
        let explicit_star = requested_star.map(|_| resolved_star);
        if floor == 0 || floor > TOWER_MAX_FLOOR {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!("九重问道塔层数需在 1..={TOWER_MAX_FLOOR} 之间"),
            ));
        }
        if current_map_id != "M01" {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "请在天京仙城 (M01) 进入九重问道塔",
            ));
        }

        let highest = self.highest_floor(db, char_id);
        if floor > highest.saturating_add(1) {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                format!("需先通关第 {} 层，方可挑战第 {} 层", highest + 1, floor),
            ));
        }

        let is_first_clear = floor == highest.saturating_add(1);
        if !is_first_clear {
            // Daily farming floor MUST pass the strict 10-floor daily cap!
            daily.validate_entry(db, data, char_id, "nine_heavens_tower", current_map_id, 1, 1)?;
        }

        // Run real battle (guardian floors 5..=50 use real BossScriptRuntime!)
        let (victory, turns_played) = match forced_outcome {
            Some(v) => (v, 4),
            None => run_tower_floor_battle(db, data, char_id, floor, resolved_star, seed)?,
        };

        if !victory {
            let mut loss_summary = Vec::new();
            if let Ok(settled) = crate::life_adapter::battle_vigor::settle_pve_vigor(
                db, data, 35, xianlife::ports::BattleKind::NineHeavensTower, &[char_id], false, turns_played,
            ) {
                for s in settled {
                    loss_summary.push(s.summary_line);
                }
            }
            return Ok(TowerClearOutcome {
                floor,
                is_first_clear,
                victory: false,
                turns_played,
                highest_floor_now: highest,
                summary: format!("九重问道塔第 {floor} 层试炼惜败，未扣除每日试炼次数"),
                rewards_summary: loss_summary,
                updated_quota: None,
            });
        }

        let today = daily.current_day();
        let (mut rewards_summary, updated_quota) = db.with_immediate_tx(|tx| {
            let mut rewards = Vec::new();
            let mut quota_opt = None;

            if is_first_clear {
                // One-time First-Clear reward (does NOT consume daily 10-floor quota!)
                let first_silver = 3_500u32 + u32::from(floor) * 350;
                let gem_lvl = match floor {
                    1..=15 => 2,
                    16..=35 => 3,
                    _ => 4,
                };
                let mut grants = vec![
                    ItemGrant::new("cur_silver", first_silver),
                    ItemGrant::new(gem_def_id(tower_gem_for_floor(floor), gem_lvl), 1),
                ];
                if floor.is_multiple_of(5) {
                    let milestone_arts = [
                        "art_chengfeng_seal",
                        "art_xuanshuang_seal",
                        "art_cangqiong_drum",
                        "art_zhenyue_seal",
                        "art_jinglei_drum",
                    ];
                    let aid = milestone_arts[((floor / 5) as usize) % milestone_arts.len()];
                    let spec = data.artifact(aid).unwrap();
                    let g = if floor >= 30 { Grade::Yi } else { Grade::Bing }
                        .max(spec.min_grade)
                        .min(spec.max_grade);
                    grants.push(ItemGrant::new(aid, 1).with_grade(g).with_initial_charges(4));
                }
                let out = tx_grant_structured_rewards(tx, data, char_id, "nine_heavens_tower", &grants)?;
                rewards.extend(out.summary_lines);

                tx.execute(
                    "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                     VALUES ('tower_first_clear', ?1, ?2, ?3, ?4)",
                    params![
                        char_id as i64,
                        floor as i64,
                        format!(r#"{{"floor":{}}}"#, floor),
                        now_unix_ms()
                    ],
                )?;
            } else {
                // Daily farming floor -> atomically consume 1 of 10 daily tower quota!
                let q = DailyQuotaService::consume_quota_in_tx(
                    tx,
                    data,
                    char_id,
                    "nine_heavens_tower",
                    1,
                    true,
                    today,
                )?;
                quota_opt = Some(q);

                let farm_out = tx_dispatch_loot_table(
                    tx,
                    data,
                    char_id,
                    "lt_nine_heavens_tower_farm",
                    {
                        let l = LootContext::new("nine_heavens_tower", seed ^ u64::from(floor)).with_map("M04", false);
                        if let Some(s) = explicit_star {
                            l.with_challenge_star(data, DialogueChallengeKind::NineHeavensTower, s)
                        } else {
                            l
                        }
                    },
                )?;
                rewards.extend(farm_out.summary_lines);

                let gem_lvl = if floor >= 35 { 3 } else if floor >= 15 { 2 } else { 1 };
                let gem_out = tx_grant_structured_rewards(
                    tx,
                    data,
                    char_id,
                    "nine_heavens_tower",
                    &[ItemGrant::new(gem_def_id(tower_gem_for_floor(floor), gem_lvl), 1)],
                )?;
                rewards.extend(gem_out.summary_lines);

                if floor.is_multiple_of(5) {
                    let ms_out = tx_dispatch_loot_table(
                        tx,
                        data,
                        char_id,
                        "lt_nine_heavens_tower_milestone",
                        {
                            let l = LootContext::new("nine_heavens_tower", seed ^ (u64::from(floor) * 257)).with_map("M01", false);
                            if let Some(s) = explicit_star {
                                l.with_challenge_star(data, DialogueChallengeKind::NineHeavensTower, s)
                            } else {
                                l
                            }
                        },
                    )?;
                    rewards.extend(ms_out.summary_lines);
                }
            }

            if let Some(s) = explicit_star {
                if let Ok(rec) = crate::challenge_dialogue::record_challenge_star_clear_in_tx(
                    tx, data, char_id, DialogueChallengeKind::NineHeavensTower, s, turns_played,
                ) {
                    rewards.extend(rec.milestone_summary_lines);
                }
            }
            Ok((rewards, quota_opt))
        })?;
        if let Ok(settled) = crate::life_adapter::battle_vigor::settle_pve_vigor_with_star(
            db, data, 35, xianlife::ports::BattleKind::NineHeavensTower, &[char_id], true, turns_played,
            explicit_star.map(|s| (DialogueChallengeKind::NineHeavensTower, s)),
        ) {
            for s in settled {
                rewards_summary.push(s.summary_line);
            }
        }

        let highest_now = if is_first_clear {
            let mut guard = self.progress.lock().unwrap();
            let entry = guard.entry(char_id).or_insert(0);
            *entry = (*entry).max(floor);
            *entry
        } else {
            highest
        };

        let summary = if is_first_clear {
            format!("九重问道塔第 {floor} 层首通成功！（当前最高 {highest_now}/50 层，未占日限）")
        } else {
            let used = updated_quota.as_ref().map(|q| q.used_today).unwrap_or(0);
            format!("九重问道塔第 {floor} 层试炼完成！（今日试炼收益 {used}/10 层）")
        };

        Ok(TowerClearOutcome {
            floor,
            is_first_clear,
            victory: true,
            turns_played,
            highest_floor_now: highest_now,
            summary,
            rewards_summary,
            updated_quota,
        })
    }
}

fn tower_gem_for_floor(floor: u8) -> GemKind {
    match floor % 6 {
        0 => GemKind::Liufeng,
        1 => GemKind::Changsheng,
        2 => GemKind::Xuantie,
        3 => GemKind::Biyu,
        4 => GemKind::Chiyang,
        _ => GemKind::Xuanling,
    }
}


