//! 「九重问道塔试炼」 (`nine_heavens_tower`, 50 floors + non-quota first-clear + 10/day farming cap)
//! & 「PVP 灵舟护航 / 劫舟」 (`spirit_convoy`, strictly PVP maps `M06`–`M10`, 3/day, raid interception
//! integrated with Conqueror One-Way PVP Immunity & `BattleContext::PvpWild`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_ai::{
    build_tower_guardian_encounter, BossScriptRuntime, CombatProfile, StrategyConfig,
    TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, generate_equipment, generate_pet, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng,
    SkillBuild,
};
use game_data::{ClassId, EquipSlot, GameData, GemKind, Grade};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, BattleSnapshot, DailyQuotaEntry, GameErrorCode, UnitRef};

use crate::auth::{equip_slot_to_str, AuthCharService};
use crate::daily::{
    grant_artifact_in_tx, grant_gems_in_tx, grant_medicine_in_tx, grant_silver_in_tx,
    next_reward_item_id, DailyQuotaService,
};
use crate::db::{grade_str, now_unix_ms, Database, DbError};
use crate::net::session::SessionManager;
use crate::pvp::{evaluate_wild_pvp_challenge, PvpBattleManager};
use crate::world::WorldManager;

pub const TOWER_MAX_FLOOR: u8 = 50;
pub const CONVOY_DEFAULT_TIMEOUT_MS: i64 = 180_000; // 3 minutes

// ============================================================================
// 1. 九重问道塔试炼 (50 Floors + One-Time First-Clear + Daily 10-Floor Farming Cap)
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
            None => run_tower_floor_battle(db, data, char_id, floor, seed)?,
        };

        if !victory {
            return Ok(TowerClearOutcome {
                floor,
                is_first_clear,
                victory: false,
                turns_played,
                highest_floor_now: highest,
                summary: format!("九重问道塔第 {floor} 层试炼惜败，未扣除每日试炼次数"),
                rewards_summary: vec![],
                updated_quota: None,
            });
        }

        let today = daily.current_day();
        let (rewards_summary, updated_quota) = db.with_immediate_tx(|tx| {
            let mut rng = DeterministicRng::new(
                seed ^ char_id.wrapping_mul(0x9999_1234) ^ (floor as u64 * 257),
            );
            let mut rewards = Vec::new();
            let mut quota_opt = None;

            if is_first_clear {
                // One-time First-Clear reward (does NOT consume daily 10-floor quota!)
                let first_silver = (3_500 + floor as i64 * 350) as i64;
                grant_silver_in_tx(tx, char_id, first_silver)?;
                rewards.push(format!("首通银两 +{first_silver}（不占每日 10 层上限）"));

                let gem_lvl = match floor {
                    1..=15 => 2,
                    16..=35 => 3,
                    _ => 4,
                };
                let gk = tower_gem_for_floor(floor);
                grant_gems_in_tx(tx, data, char_id, gk, gem_lvl, 1)?;
                rewards.push(format!("首通 {gem_lvl} 级宝石 x1"));

                if floor % 5 == 0 {
                    // Milestone Guardian Floor bonus: minor/medium tactic artifact!
                    let milestone_arts = [
                        "art_chengfeng_seal",
                        "art_xuanshuang_seal",
                        "art_cangqiong_drum",
                        "art_zhenyue_seal",
                        "art_jinglei_drum",
                    ];
                    let aid = milestone_arts[((floor / 5) as usize) % milestone_arts.len()];
                    let spec = data.artifact(aid).unwrap();
                    let g = if floor >= 30 { Grade::A } else { Grade::B }
                        .max(spec.min_grade)
                        .min(spec.max_grade);
                    grant_artifact_in_tx(tx, data, char_id, aid, g, 4)?;
                    rewards.push(format!("守关首通 {:?} 级法器「{}」x1", g, spec.name));
                }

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

                let silver = data.economy.silver_faucets_per_clear.nine_heavens_tower_per_floor as i64;
                grant_silver_in_tx(tx, char_id, silver)?;
                rewards.push(format!("银两 +{silver}"));

                let gem_lvl = if floor >= 35 {
                    3
                } else if floor >= 15 {
                    2
                } else {
                    1
                };
                grant_gems_in_tx(tx, data, char_id, tower_gem_for_floor(floor), gem_lvl, 1)?;
                rewards.push(format!("{gem_lvl} 级基础宝石 x1"));

                // Bound C/B equipment salvage fodder
                let eq_grade = if floor >= 25 && rng.next_u64() % 100 < 40 {
                    Grade::B
                } else {
                    Grade::C
                };
                let slots = EquipSlot::all();
                let slot = slots[(rng.next_u64() as usize) % slots.len()];
                let eq_id = next_reward_item_id();
                let eq = generate_equipment(data, eq_id, slot, eq_grade, &mut rng)
                    .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
                let affixes_json = serde_json::to_string(&eq.affixes)?;
                tx.execute(
                    "INSERT INTO items_equipment (
                        item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                        affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                        extension_charges, enlightenment_json, tradable, location, version, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 0, 0, NULL, 0, NULL, 0, 'bag', 1, ?9)",
                    params![
                        eq_id as i64,
                        char_id as i64,
                        equip_slot_to_str(slot),
                        eq.name,
                        grade_str(eq_grade),
                        eq.primary_value as i64,
                        eq.secondary_value as i64,
                        affixes_json,
                        now_unix_ms()
                    ],
                )?;
                rewards.push(format!("{:?} 级绑定胚子「{}」x1（可分解灵尘）", eq_grade, eq.name));

                if floor % 5 == 0 {
                    let minor_arts = [
                        "art_chengfeng_seal",
                        "art_xuanshuang_seal",
                        "art_cangqiong_drum",
                        "art_zhenyue_seal",
                    ];
                    let aid = minor_arts[(rng.next_u64() as usize) % minor_arts.len()];
                    grant_artifact_in_tx(tx, data, char_id, aid, Grade::C, 3)?;
                    rewards.push(format!("C 级充能小法器「{aid}」x1"));
                }
                grant_medicine_in_tx(tx, data, char_id, "med_heal_c", 1)?;
            }

            Ok((rewards, quota_opt))
        })?;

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

fn run_tower_floor_battle(
    db: &Database,
    data: &GameData,
    char_id: u64,
    floor: u8,
    seed: u64,
) -> Result<(bool, u16), DbError> {
    let snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    let mut rng = DeterministicRng::new(seed ^ char_id.wrapping_mul(0x70E0_1111));

    // Build player + 4 allied companions
    let mut player_units = Vec::with_capacity(5);
    let mut st0 = snap.stats;
    st0.hp = st0.hp.max(4600);
    st0.patk = st0.patk.max(1250);
    st0.matk = st0.matk.max(1250);
    st0.pdef = st0.pdef.max(880);
    st0.mdef = st0.mdef.max(880);
    st0.spd = st0.spd.max(640);
    let build0 = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
    let pet0 = generate_pet(data, 780_000, "pet_yunling", Grade::A, &mut rng).unwrap();
    let mut lead = BattleUnitInit::hero(
        UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        snap.name,
        snap.class_id,
        snap.hero_asset_id,
        st0,
    )
    .with_build(build0)
    .with_pet_roster(vec![pet0]);
    lead.initial_rage = 80;
    player_units.push(lead);

    for (idx, (cid, name, parch)) in [
        (ClassId::Lingxu, "问道伴行·灵虚", "pet_yunling"),
        (ClassId::Tianjian, "问道伴行·天剑", "pet_cangyuan_chi"),
        (ClassId::Xuanlei, "问道伴行·玄雷", "pet_jiuwei_fox"),
        (ClassId::Jishi, "问道伴行·济世", "pet_xuanjia_turtle"),
    ]
    .into_iter()
    .enumerate()
    {
        let cls = data.class(cid).unwrap();
        let mut st = compute_character_base_stats(data, cid).unwrap();
        st.hp = (st.hp as f32 * 2.2) as u32;
        st.patk = (st.patk as f32 * 2.0) as u32;
        st.matk = (st.matk as f32 * 2.0) as u32;
        st.pdef = (st.pdef as f32 * 1.9) as u32;
        st.mdef = (st.mdef as f32 * 1.9) as u32;
        st.spd = (st.spd as f32 * 1.8) as u32;
        let mut lo = ArtifactLoadout::new();
        if cid == ClassId::Lingxu {
            if let Ok(b) = ArtifactInstance::new(data, 780_050, "art_suohun_bell", Grade::A, 10) {
                let _ = lo.equip(data, b, 0);
            }
        }
        let pet = generate_pet(data, 780_001 + idx as u64, parch, Grade::A, &mut rng).unwrap();
        let mut u = BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamA,
                slot: (idx + 1) as u8,
            },
            name,
            cid,
            cls.hero_asset_id.clone(),
            st,
        )
        .with_artifacts(lo)
        .with_pet_roster(vec![pet]);
        u.initial_rage = 80;
        player_units.push(u);
    }

    let (enemy_units, boss_script_opt) = if floor % 5 == 0 {
        let (u, sc) = build_tower_guardian_encounter(data, floor, BattleSide::TeamB, seed);
        (u, Some(sc))
    } else {
        // Scaled standard floor defenders
        let scale = 0.60 + (floor as f32) * 0.011;
        let mut enemies = Vec::new();
        for (i, cid) in [ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi]
            .into_iter()
            .enumerate()
        {
            let cls = data.class(cid).unwrap();
            let mut st = compute_character_base_stats(data, cid).unwrap();
            st.hp = (st.hp as f32 * scale) as u32;
            st.patk = (st.patk as f32 * scale) as u32;
            st.matk = (st.matk as f32 * scale) as u32;
            st.pdef = (st.pdef as f32 * scale) as u32;
            st.mdef = (st.mdef as f32 * scale) as u32;
            enemies.push(BattleUnitInit::hero(
                UnitRef {
                    side: BattleSide::TeamB,
                    slot: i as u8,
                },
                format!("问道第{floor}层守卫{}", i + 1),
                cid,
                cls.hero_asset_id.clone(),
                st,
            ));
        }
        (enemies, None)
    };

    let mut all_units = player_units;
    all_units.extend(enemy_units);
    let init = BattleInitState::new(
        seed,
        BattleContext::PveActivity {
            activity_id: "nine_heavens_tower".into(),
            stage: floor,
        },
        seed,
        all_units,
    );
    let mut engine = BattleEngine::new(init, data)
        .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
    let mut boss_rt = BossScriptRuntime::new();
    let p_strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
    let e_strat = StrategyConfig::from_profile(CombatProfile::Balanced);

    let mut turns = 0u16;
    while !engine.is_finished() && turns < 40 {
        let p_plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
            &engine,
            data,
            BattleSide::TeamA,
            &p_strat,
        );
        for (u, a) in p_plan.decisions {
            let _ = engine.submit_command(u, a.command);
        }
        let e_plan = match &boss_script_opt {
            Some(sc) => boss_rt.decide_boss_turn(&mut engine, data, BattleSide::TeamB, sc),
            None => TeamDecisionPlanner::decide_team_turn_with_strategy(
                &engine,
                data,
                BattleSide::TeamB,
                &e_strat,
            ),
        };
        for (u, a) in e_plan.decisions {
            let _ = engine.submit_command(u, a.command);
        }
        let res = engine
            .resolve_turn(data)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
        turns = res.turn;
        if res.finished {
            return Ok((res.winner == Some(BattleSide::TeamA), turns));
        }
    }
    Ok((false, turns))
}

// ============================================================================
// 2. PVP 灵舟护航 / 劫舟 (Strictly PVP Maps M06–M10, Daily Cap 3, Owner Immune!)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConvoyStatus {
    InTransit,
    UnderRaid { raider_char_id: u64 },
    Completed,
    RaidedBy { raider_char_id: u64 },
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveConvoy {
    pub convoy_id: u64,
    pub escort_char_id: u64,
    pub escort_guild_id: Option<u64>,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub started_at_ms: i64,
    pub expires_at_ms: i64,
    pub status: ConvoyStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvoySettlement {
    pub convoy_id: u64,
    pub map_id: String,
    pub escort_rewards: Vec<String>,
    pub raider_rewards: Vec<String>,
    pub s_grade_alert: Option<String>,
}

/// Authoritative PVP Spirit Convoy & Raid Interception Manager (`M06`–`M10`, 3/day).
pub struct SpiritConvoyManager {
    next_convoy_id: AtomicU64,
    convoys: Mutex<HashMap<u64, ActiveConvoy>>, // convoy_id -> ActiveConvoy
    by_escort: Mutex<HashMap<u64, u64>>,        // escort_char_id -> convoy_id
}

impl Default for SpiritConvoyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SpiritConvoyManager {
    pub fn new() -> Self {
        Self {
            next_convoy_id: AtomicU64::new(1),
            convoys: Mutex::new(HashMap::new()),
            by_escort: Mutex::new(HashMap::new()),
        }
    }

    pub fn list_active_convoys(&self, map_id: Option<&str>) -> Vec<ActiveConvoy> {
        let guard = self.convoys.lock().unwrap();
        let mut out: Vec<ActiveConvoy> = guard
            .values()
            .filter(|c| matches!(c.status, ConvoyStatus::InTransit | ConvoyStatus::UnderRaid { .. }))
            .filter(|c| map_id.is_none_or(|m| c.map_id == m))
            .cloned()
            .collect();
        out.sort_by_key(|c| c.convoy_id);
        out
    }

    pub fn get_convoy(&self, convoy_id: u64) -> Option<ActiveConvoy> {
        self.convoys.lock().unwrap().get(&convoy_id).cloned()
    }

    /// Launch a PVP Spirit Convoy strictly on an open-PVP map (`M06`–`M10`), consuming 1 of 3
    /// daily quotas atomically (`failure_consumes_quota = true`) and exposing convoy coords!
    #[allow(clippy::too_many_arguments)]
    pub fn start_convoy(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        world: &WorldManager,
        escort_char_id: u64,
        map_id: &str,
        now_ms: i64,
        timeout_ms: i64,
    ) -> Result<(ActiveConvoy, DailyQuotaEntry), DbError> {
        // Reject if already escorting an active convoy
        if self.by_escort.lock().unwrap().contains_key(&escort_char_id) {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "已有正在进行的灵舟护航任务",
            ));
        }

        // Strict PVP-map-only & daily cap (3/day) check!
        daily.validate_entry(db, data, escort_char_id, "spirit_convoy", map_id, 1, 1)?;
        let today = daily.current_day();
        let quota = db.with_immediate_tx(|tx| {
            DailyQuotaService::consume_quota_in_tx(
                tx,
                data,
                escort_char_id,
                "spirit_convoy",
                1,
                false, // failure_consumes_quota = true -> deducts 1 immediately on start!
                today,
            )
        })?;

        let (pos_x, pos_y, guild_id) = match world.get_entity(escort_char_id) {
            Some((_, e)) => (e.pos_x, e.pos_y, e.guild_id),
            None => {
                let ch = db.get_character(escort_char_id as i64)?;
                let gid = ch.as_ref().and_then(|c| c.guild_id).map(|g| g as u64);
                let px = ch.as_ref().map(|c| c.pos_x as u16).unwrap_or(10);
                let py = ch.as_ref().map(|c| c.pos_y as u16).unwrap_or(10);
                (px, py, gid)
            }
        };

        let convoy_id = self.next_convoy_id.fetch_add(1, Ordering::Relaxed);
        let convoy = ActiveConvoy {
            convoy_id,
            escort_char_id,
            escort_guild_id: guild_id,
            map_id: map_id.to_string(),
            pos_x,
            pos_y,
            started_at_ms: now_ms,
            expires_at_ms: now_ms + timeout_ms.max(1),
            status: ConvoyStatus::InTransit,
        };

        self.convoys.lock().unwrap().insert(convoy_id, convoy.clone());
        self.by_escort.lock().unwrap().insert(escort_char_id, convoy_id);
        Ok((convoy, quota))
    }

    /// Attempt to raid (`劫舟`) an active convoy on the same PVP map!
    ///
    /// Enforces Conqueror One-Way PVP Privilege via `evaluate_wild_pvp_challenge`:
    /// - If the convoy belongs to the map's conquering guild -> **STRICTLY REJECTED with
    ///   `GameErrorCode::TargetIsMapOwnerProtected`** (owning guild escorts with 100% raid immunity!).
    /// - Same guild -> `Err(SameGuildProtected)`.
    /// - Otherwise launches a live `BattleContext::PvpWild` encounter via `PvpBattleManager`
    ///   (consuming PVP artifact charges & alerting escort with `AgentAlert::Ambush`!).
    #[allow(clippy::too_many_arguments)]
    pub fn attempt_raid_convoy(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        pvp: &PvpBattleManager,
        raider_char_id: u64,
        convoy_id: u64,
        now_ms: i64,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        // 1. Validate convoy active & not timed out
        let (map_id, escort_char_id, escort_guild_id) = {
            let mut guard = self.convoys.lock().unwrap();
            let Some(c) = guard.get_mut(&convoy_id) else {
                return Err(GameErrorCode::InvalidTarget);
            };
            if c.status != ConvoyStatus::InTransit {
                return Err(GameErrorCode::TargetBusyInBattle);
            }
            if now_ms > c.expires_at_ms {
                c.status = ConvoyStatus::TimedOut;
                self.by_escort.lock().unwrap().remove(&c.escort_char_id);
                return Err(GameErrorCode::InvalidTarget);
            }
            if c.escort_char_id == raider_char_id {
                return Err(GameErrorCode::InvalidTarget);
            }
            (c.map_id.clone(), c.escort_char_id, c.escort_guild_id)
        };

        // 2. Verify raider presence & Conqueror One-Way PVP Immunity!
        let (raider_map, raider_ent) = world
            .get_entity(raider_char_id)
            .ok_or(GameErrorCode::TargetNotInSameMap)?;
        if raider_map != map_id {
            return Err(GameErrorCode::TargetNotInSameMap);
        }
        let meta = world
            .get_map_metadata(&map_id)
            .ok_or(GameErrorCode::MapNotFound)?;
        evaluate_wild_pvp_challenge(
            meta.is_pvp,
            meta.owner_guild_id,
            raider_ent.guild_id,
            escort_guild_id,
        )?;

        // 3. Launch real live BattleContext::PvpWild raid battle!
        let battle_snap = pvp.initiate_wild_pvp(
            db,
            data,
            world,
            sessions,
            raider_char_id,
            escort_char_id,
            today,
        )?;

        if let Some(c) = self.convoys.lock().unwrap().get_mut(&convoy_id) {
            c.status = ConvoyStatus::UnderRaid { raider_char_id };
        }
        Ok(battle_snap)
    }

    /// Settle a raid fight outcome (`raider_won == true` splits 40% silver + 1 exclusive gem to raider
    /// and 60% silver to escort; `raider_won == false` returns convoy to `InTransit` cleanly!).
    pub fn settle_raid_outcome(
        &self,
        db: &Database,
        data: &GameData,
        convoy_id: u64,
        raider_won: bool,
    ) -> Result<Option<ConvoySettlement>, DbError> {
        let convoy_info = {
            let mut guard = self.convoys.lock().unwrap();
            let Some(c) = guard.get_mut(&convoy_id) else {
                return Err(DbError::rejected(GameErrorCode::InvalidTarget, "convoy not found"));
            };
            let ConvoyStatus::UnderRaid { raider_char_id } = c.status else {
                return Err(DbError::rejected(GameErrorCode::BadRequest, "convoy is not under raid"));
            };
            if !raider_won {
                c.status = ConvoyStatus::InTransit;
                return Ok(None);
            }
            c.status = ConvoyStatus::RaidedBy { raider_char_id };
            self.by_escort.lock().unwrap().remove(&c.escort_char_id);
            (c.escort_char_id, raider_char_id, c.map_id.clone())
        };

        let (escort_cid, raider_cid, map_id) = convoy_info;
        let base_silver = data.economy.silver_faucets_per_clear.spirit_convoy_pvp as i64;
        let raider_cut = (base_silver * 40) / 100; // 19,200
        let escort_cut = base_silver - raider_cut; // 28,800
        let gem_kind = convoy_exclusive_gem(&map_id);

        db.with_immediate_tx(|tx| {
            grant_silver_in_tx(tx, raider_cid, raider_cut)?;
            grant_gems_in_tx(tx, data, raider_cid, gem_kind, 3, 1)?;
            grant_silver_in_tx(tx, escort_cid, escort_cut)?;
            Ok(())
        })?;

        Ok(Some(ConvoySettlement {
            convoy_id,
            map_id,
            escort_rewards: vec![format!("劫舟残余银两 +{escort_cut}")],
            raider_rewards: vec![
                format!("劫舟掠夺银两 +{raider_cut}"),
                "掠夺区域 3 级宝石 x1".into(),
            ],
            s_grade_alert: None,
        }))
    }

    /// Complete an un-raided convoy cleanly on arrival before `expires_at_ms` (rejects timed-out convoys!).
    pub fn complete_convoy(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        convoy_id: u64,
        now_ms: i64,
        seed: u64,
    ) -> Result<ConvoySettlement, DbError> {
        let convoy = {
            let mut guard = self.convoys.lock().unwrap();
            let Some(c) = guard.get_mut(&convoy_id) else {
                return Err(DbError::rejected(GameErrorCode::InvalidTarget, "灵舟护航记录不存在"));
            };
            if c.status != ConvoyStatus::InTransit {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "灵舟当前处于遇袭或已结束状态",
                ));
            }
            if now_ms > c.expires_at_ms {
                c.status = ConvoyStatus::TimedOut;
                self.by_escort.lock().unwrap().remove(&c.escort_char_id);
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "灵舟护航已超时失败（未发放护送奖励）",
                ));
            }
            c.status = ConvoyStatus::Completed;
            self.by_escort.lock().unwrap().remove(&c.escort_char_id);
            c.clone()
        };

        let is_map_owner = world
            .get_map_metadata(&convoy.map_id)
            .and_then(|m| m.owner_guild_id)
            .is_some_and(|gid| convoy.escort_guild_id == Some(gid));

        let mut rng = DeterministicRng::new(seed ^ convoy.escort_char_id ^ convoy.convoy_id);
        let (escort_rewards, s_grade_alert) = db.with_immediate_tx(|tx| {
            let mut rewards = Vec::new();
            let mut s_alert = None;

            let base_silver = data.economy.silver_faucets_per_clear.spirit_convoy_pvp as i64;
            let silver = if is_map_owner {
                base_silver * (100 + data.economy.guild_owner_daily_bonus_pct as i64) / 100
            } else {
                base_silver
            };
            grant_silver_in_tx(tx, convoy.escort_char_id, silver)?;
            rewards.push(format!("护航流通银两 +{silver}"));

            let gk = convoy_exclusive_gem(&convoy.map_id);
            let gem_lvl = if rng.next_u64() % 100 < 20 { 5 } else { 4 };
            grant_gems_in_tx(tx, data, convoy.escort_char_id, gk, gem_lvl, 1)?;
            rewards.push(format!("{} 专属 {gem_lvl} 级宝石 x1", convoy.map_id));

            grant_medicine_in_tx(tx, data, convoy.escort_char_id, "med_heal_a", 1)?;
            rewards.push("A 级可交易回血药 x1".into());

            // M10 幽冥裂谷 ultra-rare 0.08% (8/10_000) 太虚定灵玉 drop roll!
            if convoy.map_id == "M10" {
                let bps = (data.economy.spirit_anchor_jade_budget.convoy_m10_drop_rate_pct * 100.0)
                    .round() as u64;
                if (rng.next_u64() % 10_000) < bps {
                    tx.execute(
                        "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades + 1, version = version + 1
                         WHERE char_id = ?1",
                        [convoy.escort_char_id as i64],
                    )?;
                    rewards.push("【S 级至宝】太虚定灵玉 x1！".into());
                    s_alert = Some("幽冥裂谷灵舟护航奇遇爆出 S 级「太虚定灵玉」！".into());
                }
            }

            Ok((rewards, s_alert))
        })?;

        Ok(ConvoySettlement {
            convoy_id,
            map_id: convoy.map_id,
            escort_rewards,
            raider_rewards: vec![],
            s_grade_alert,
        })
    }

    /// Sweep expired convoys whose `expires_at_ms < now_ms`, returning the count timed out.
    pub fn sweep_expired_convoys(&self, now_ms: i64) -> usize {
        let mut guard = self.convoys.lock().unwrap();
        let mut by_esc = self.by_escort.lock().unwrap();
        let mut expired = 0usize;
        for c in guard.values_mut() {
            if c.status == ConvoyStatus::InTransit && now_ms > c.expires_at_ms {
                c.status = ConvoyStatus::TimedOut;
                by_esc.remove(&c.escort_char_id);
                expired += 1;
            }
        }
        expired
    }
}

fn convoy_exclusive_gem(map_id: &str) -> GemKind {
    match map_id {
        "M06" => GemKind::Chiyang,  // 苍莽剑冢 -> 赤阳石
        "M07" => GemKind::Xuanling, // 雷泽古墟 -> 玄灵珠
        "M08" => GemKind::Liufeng,  // 昆仑冰原 -> 流风石
        "M09" => GemKind::Chiyang,  // 赤焰火山 -> 赤阳石
        _ => GemKind::Liufeng,      // 幽冥裂谷 -> 流风石
    }
}
