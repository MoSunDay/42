//! Timed World Contention Challenges:
//! 1. **二十八宿 (`star_mansions`)** — daily cap 3, failure costs 0, Four Symbols Elite AI (`M02`–`M09`).
//! 2. **六十四卦 (`hexagram_trials`)** — daily cap 2, failure costs 0, strictly PVP-only maps (`M06`–`M10`),
//!    10-artifact Hexagram Sovereign AI + fair `PlayerTelemetryTracker` + ultra-rare S-grade 「太虚定灵玉」 drop
//!    + seamless synergy with territory conqueror one-way PVP map sweeping!

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_ai::{
    build_hexagram_sovereign_squad, build_star_mansion_squad, decide_hexagram_sovereign_turn,
    decide_star_mansion_turn, CombatProfile, HexagramEncounterKind, PlayerTelemetryTracker,
    StarMansionFormation, StrategyConfig, TeamDecisionPlanner,
};
use game_core::{
    compute_character_base_stats, generate_equipment, generate_pet, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng, SkillBuild,
};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, DailyQuotaEntry, GameErrorCode};

use crate::auth::{equip_slot_to_str, AuthCharService};
use crate::daily::{
    grant_artifact_in_tx, grant_enlightenment_stone_in_tx, grant_gems_in_tx, grant_silver_in_tx,
    next_reward_item_id, DailyQuotaService,
};
use crate::db::{grade_str, now_unix_ms, Database, DbError};
use crate::world::WorldManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldSpawnKind {
    StarMansion(StarMansionFormation),
    HexagramTrial(HexagramEncounterKind),
}

impl WorldSpawnKind {
    pub const fn activity_id(self) -> &'static str {
        match self {
            Self::StarMansion(_) => "star_mansions",
            Self::HexagramTrial(_) => "hexagram_trials",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::StarMansion(f) => f.title(),
            Self::HexagramTrial(h) => h.title(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpawnState {
    Available,
    Engaged { by_char_id: u64 },
    Defeated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldChallengeSpawn {
    pub spawn_id: u64,
    pub kind: WorldSpawnKind,
    pub title: String,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub state: SpawnState,
    pub wave_index: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeSettlement {
    pub spawn_id: u64,
    pub activity_id: String,
    pub map_id: String,
    pub title: String,
    pub victory: bool,
    pub turns_played: u16,
    pub s_grade_alert: Option<String>,
    pub summary: String,
    pub rewards_summary: Vec<String>,
    pub updated_quota: DailyQuotaEntry,
}

/// Authoritative timed world spawn & contention lock manager for 二十八宿 & 六十四卦.
pub struct WorldChallengeManager {
    next_spawn_id: AtomicU64,
    spawns: Mutex<HashMap<u64, WorldChallengeSpawn>>,
}

impl Default for WorldChallengeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldChallengeManager {
    pub fn new() -> Self {
        Self {
            next_spawn_id: AtomicU64::new(1),
            spawns: Mutex::new(HashMap::new()),
        }
    }

    /// Trigger an hourly / half-hour world wave spawning:
    /// - 4 **二十八宿** squads across `M02`–`M09` (covering all 4 Four-Symbol formations)
    /// - 5 **六十四卦** Sovereign squads — strictly 1 per open-PVP map (`M06`–`M10`, zero safe-map spawns!)
    pub fn spawn_wave(&self, data: &GameData, wave_index: u64) -> Vec<WorldChallengeSpawn> {
        let mut created = Vec::with_capacity(9);

        // 1. 4 Star Mansion spawns rotating across M02..M09
        let star_maps = ["M02", "M03", "M04", "M05", "M06", "M07", "M08", "M09"];
        let formations = [
            StarMansionFormation::AzureDragonControl,
            StarMansionFormation::WhiteTigerBurst,
            StarMansionFormation::VermilionBirdMagic,
            StarMansionFormation::BlackTortoiseCounter,
        ];
        for (i, &form) in formations.iter().enumerate() {
            let map_idx = ((wave_index as usize) * 2 + i) % star_maps.len();
            let map_id = star_maps[map_idx];
            let sid = self.next_spawn_id.fetch_add(1, Ordering::Relaxed);
            let spawn = WorldChallengeSpawn {
                spawn_id: sid,
                kind: WorldSpawnKind::StarMansion(form),
                title: form.title().to_string(),
                map_id: map_id.to_string(),
                pos_x: 24 + (i as u16) * 18,
                pos_y: 28 + ((wave_index as u16 * 7 + i as u16 * 11) % 60),
                state: SpawnState::Available,
                wave_index,
            };
            created.push(spawn);
        }

        // 2. 5 Hexagram Sovereign spawns STRICTLY on the 5 open-PVP maps (M06..M10)
        let pvp_maps: Vec<&str> = data
            .maps
            .maps
            .iter()
            .filter(|m| m.is_pvp)
            .map(|m| m.id.as_str())
            .collect();
        let hex_kinds = [
            HexagramEncounterKind::QianHeaven,
            HexagramEncounterKind::KunEarth,
            HexagramEncounterKind::JiJiHarmony,
            HexagramEncounterKind::DaYouBlaze,
        ];
        for (i, &map_id) in pvp_maps.iter().enumerate() {
            let hk = hex_kinds[(wave_index as usize + i) % hex_kinds.len()];
            let sid = self.next_spawn_id.fetch_add(1, Ordering::Relaxed);
            let spawn = WorldChallengeSpawn {
                spawn_id: sid,
                kind: WorldSpawnKind::HexagramTrial(hk),
                title: hk.title().to_string(),
                map_id: map_id.to_string(),
                pos_x: 40 + (i as u16) * 12,
                pos_y: 44 + ((wave_index as u16 * 9 + i as u16 * 13) % 50),
                state: SpawnState::Available,
                wave_index,
            };
            created.push(spawn);
        }

        let mut guard = self.spawns.lock().unwrap();
        for s in &created {
            guard.insert(s.spawn_id, s.clone());
        }
        created
    }

    pub fn list_available_spawns(&self, map_id: Option<&str>) -> Vec<WorldChallengeSpawn> {
        let guard = self.spawns.lock().unwrap();
        let mut out: Vec<WorldChallengeSpawn> = guard
            .values()
            .filter(|s| s.state == SpawnState::Available)
            .filter(|s| map_id.is_none_or(|m| s.map_id == m))
            .cloned()
            .collect();
        out.sort_by_key(|s| s.spawn_id);
        out
    }

    pub fn get_spawn(&self, spawn_id: u64) -> Option<WorldChallengeSpawn> {
        self.spawns.lock().unwrap().get(&spawn_id).cloned()
    }

    /// Atomic claim mutex: prevents two competing parties/players from engaging the same timed
    /// Star Mansion or Hexagram Sovereign spawn simultaneously!
    pub fn try_claim_spawn(
        &self,
        spawn_id: u64,
        expected_activity_id: &str,
        map_id: &str,
        char_id: u64,
    ) -> Result<WorldChallengeSpawn, GameErrorCode> {
        let mut guard = self.spawns.lock().unwrap();
        let resolved_id = if spawn_id == 0 {
            let mut candidates: Vec<u64> = guard
                .values()
                .filter(|s| {
                    s.state == SpawnState::Available
                        && s.kind.activity_id() == expected_activity_id
                        && s.map_id == map_id
                })
                .map(|s| s.spawn_id)
                .collect();
            candidates.sort_unstable();
            match candidates.first().copied() {
                Some(id) => id,
                None => return Err(GameErrorCode::InvalidTarget),
            }
        } else {
            spawn_id
        };
        let Some(spawn) = guard.get_mut(&resolved_id) else {
            return Err(GameErrorCode::InvalidTarget);
        };
        if spawn.kind.activity_id() != expected_activity_id {
            return Err(GameErrorCode::BadRequest);
        }
        if spawn.map_id != map_id {
            return Err(GameErrorCode::TargetNotInSameMap);
        }
        match spawn.state {
            SpawnState::Available => {
                spawn.state = SpawnState::Engaged {
                    by_char_id: char_id,
                };
                Ok(spawn.clone())
            }
            SpawnState::Engaged { .. } => Err(GameErrorCode::TargetBusyInBattle),
            SpawnState::Defeated => Err(GameErrorCode::InvalidTarget),
        }
    }

    /// Release a claimed spawn back to `Available` if the challenging squad wipes (enables retry
    /// or another contesting guild to swoop in!), or mark permanently `Defeated` on victory.
    pub fn finish_spawn(&self, spawn_id: u64, victory: bool) {
        let mut guard = self.spawns.lock().unwrap();
        if let Some(s) = guard.get_mut(&spawn_id) {
            s.state = if victory {
                SpawnState::Defeated
            } else {
                SpawnState::Available
            };
        }
    }

    /// Build a live 10v10 encounter (`BattleEngine`) pitting a player squad against a real
    /// `game-ai` 二十八宿 (`Elite`) or 六十四卦 (`HexagramSovereign`, 10-artifact) NPC squad.
    pub fn build_npc_encounter(
        data: &GameData,
        spawn: &WorldChallengeSpawn,
        player_units: Vec<BattleUnitInit>,
        battle_id: u64,
        seed: u64,
    ) -> Result<BattleEngine, DbError> {
        let npc_units = match spawn.kind {
            WorldSpawnKind::StarMansion(form) => {
                build_star_mansion_squad(data, form, BattleSide::TeamB, seed)
            }
            WorldSpawnKind::HexagramTrial(hk) => {
                build_hexagram_sovereign_squad(data, hk, BattleSide::TeamB, seed)
            }
        };
        let mut all_units = player_units;
        all_units.extend(npc_units);
        let init = BattleInitState::new(
            battle_id,
            BattleContext::PveActivity {
                activity_id: spawn.kind.activity_id().to_string(),
                stage: 1,
            },
            seed,
            all_units,
        );
        BattleEngine::new(init, data).map_err(|e| DbError::rejected(e.error_code(), e.to_string()))
    }

    /// Simulate a real turn-by-turn encounter between a player's 5-hero squad (with `game-ai`
    /// auto-combat) and the smart NPC squad (`decide_star_mansion_turn` / `decide_hexagram_sovereign_turn`),
    /// returning `(victory, turns_played)`.
    pub fn run_encounter_with_smart_npc(
        data: &GameData,
        spawn: &WorldChallengeSpawn,
        player_units: Vec<BattleUnitInit>,
        seed: u64,
    ) -> Result<(bool, u16), DbError> {
        let mut engine = Self::build_npc_encounter(data, spawn, player_units, seed, seed)?;
        let mut tracker = PlayerTelemetryTracker::new();
        let player_strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);

        let mut turns = 0u16;
        while !engine.is_finished() && turns < 40 {
            let p_plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
                &engine,
                data,
                BattleSide::TeamA,
                &player_strat,
            );
            for (u, act) in p_plan.decisions {
                let _ = engine.submit_command(u, act.command);
            }

            let npc_plan = match spawn.kind {
                WorldSpawnKind::StarMansion(form) => {
                    decide_star_mansion_turn(&engine, data, BattleSide::TeamB, form)
                }
                WorldSpawnKind::HexagramTrial(_) => {
                    decide_hexagram_sovereign_turn(&engine, data, BattleSide::TeamB, &tracker)
                }
            };
            for (u, act) in npc_plan.decisions {
                let _ = engine.submit_command(u, act.command);
            }

            let res = engine
                .resolve_turn(data)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            tracker.observe_turn(BattleSide::TeamB, res.turn, &res.events);
            turns = res.turn;
            if res.finished {
                return Ok((res.winner == Some(BattleSide::TeamA), turns));
            }
        }
        Ok((false, turns))
    }

    /// Execute a full authoritative 二十八宿 or 六十四卦 challenge end-to-end:
    /// 1. Validates map/PVP/party/daily quota (`3/day` for 二十八宿, `2/day` for 六十四卦).
    /// 2. Atomically claims `spawn_id` (blocking concurrent competing challengers!).
    /// 3. Runs or applies combat outcome against real Elite / 10-artifact Hexagram Sovereign AI.
    /// 4. On victory: marks spawn `Defeated`, consumes 1 daily quota inside `BEGIN IMMEDIATE`,
    ///    and issues tiered loot (with `+15%` map-conqueror bonus + `0.35%` S-grade 太虚定灵玉 check!).
    ///    On defeat: releases spawn back to `Available` and consumes **0** quota (`failure_consumes_quota = false`).
    #[allow(clippy::too_many_arguments)]
    pub fn execute_challenge(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        world: &WorldManager,
        char_id: u64,
        activity_id: &str,
        map_id: &str,
        spawn_id: u64,
        party_size: u8,
        forced_outcome: Option<bool>,
        loot_seed: u64,
    ) -> Result<ChallengeSettlement, DbError> {
        // 1. Validate map/PVP/party/daily quota BEFORE locking spawn
        daily.validate_entry(db, data, char_id, activity_id, map_id, party_size, 1)?;

        // 2. Atomic contention claim lock on spawn_id
        let spawn = self
            .try_claim_spawn(spawn_id, activity_id, map_id, char_id)
            .map_err(|code| DbError::rejected(code, "无法抢占该挑战刷新点"))?;

        // 3. Resolve battle (either live smart-NPC battle or explicit outcome for deterministic tests)
        let (victory, turns_played) = match forced_outcome {
            Some(v) => (v, 6),
            None => {
                let player_squad = build_challenger_squad(db, data, char_id, loot_seed)?;
                Self::run_encounter_with_smart_npc(data, &spawn, player_squad, loot_seed)?
            }
        };

        // 4. Update spawn state (Defeated on win, Released back to Available on defeat!)
        self.finish_spawn(spawn.spawn_id, victory);

        // 5. Check territory conqueror bonus (+15% silver on owned PVP map!)
        let is_map_owner = world
            .get_map_metadata(map_id)
            .and_then(|m| m.owner_guild_id)
            .is_some_and(|owner_gid| {
                db.get_character(char_id as i64)
                    .ok()
                    .flatten()
                    .and_then(|c| c.guild_id)
                    == Some(owner_gid as i64)
            });

        // 6. Settle quota & loot atomically in SQLite
        let today = daily.current_day();
        self.settle_loot_in_db(
            db,
            data,
            char_id,
            &spawn,
            victory,
            turns_played,
            is_map_owner,
            today,
            loot_seed,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn settle_loot_in_db(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        spawn: &WorldChallengeSpawn,
        victory: bool,
        turns_played: u16,
        is_map_owner: bool,
        today: i64,
        loot_seed: u64,
    ) -> Result<ChallengeSettlement, DbError> {
        let activity_id = spawn.kind.activity_id();
        db.with_immediate_tx(|tx| {
            let updated_quota = DailyQuotaService::consume_quota_in_tx(
                tx,
                data,
                char_id,
                activity_id,
                1,
                victory,
                today,
            )?;

            if !victory {
                return Ok(ChallengeSettlement {
                    spawn_id: spawn.spawn_id,
                    activity_id: activity_id.to_string(),
                    map_id: spawn.map_id.clone(),
                    title: spawn.title.clone(),
                    victory: false,
                    turns_played,
                    s_grade_alert: None,
                    summary: format!(
                        "挑战「{}」失败，未扣除今日奖励次数且已释放刷新点",
                        spawn.title
                    ),
                    rewards_summary: vec![],
                    updated_quota,
                });
            }

            let mut rng =
                DeterministicRng::new(loot_seed ^ char_id.wrapping_mul(0xBF58_476D) ^ spawn.spawn_id);
            let mut rewards = Vec::new();
            let mut s_grade_alert: Option<String> = None;

            match spawn.kind {
                WorldSpawnKind::StarMansion(_) => {
                    let base_silver = data.economy.silver_faucets_per_clear.star_mansions as i64;
                    let silver = if is_map_owner {
                        base_silver * (100 + data.economy.guild_owner_daily_bonus_pct as i64) / 100
                    } else {
                        base_silver
                    };
                    grant_silver_in_tx(tx, char_id, silver)?;
                    rewards.push(format!("银两 +{silver}"));

                    // High-tier gem (Lv3..Lv5; Lv5 is tradable!)
                    let gem_kind = regional_gem_for_map(&spawn.map_id);
                    let gem_lvl = match rng.next_u64() % 100 {
                        0..=24 => 5,
                        25..=64 => 4,
                        _ => 3,
                    };
                    grant_gems_in_tx(tx, data, char_id, gem_kind, gem_lvl, 1)?;
                    rewards.push(format!("{gem_lvl} 级宝石 x1"));

                    // Medium/high tactic artifact (B/A)
                    let star_arts = [
                        "art_ganlin_chalice",
                        "art_pojun_sword",
                        "art_lihuo_lamp",
                        "art_suxue_cup",
                        "art_suohun_bell",
                    ];
                    let art_id = star_arts[(rng.next_u64() as usize) % star_arts.len()];
                    let art_grade = if matches!(art_id, "art_suxue_cup" | "art_suohun_bell")
                        || rng.next_u64() % 100 < 40
                    {
                        Grade::A
                    } else {
                        Grade::B
                    };
                    grant_artifact_in_tx(tx, data, char_id, art_id, art_grade, 4)?;
                    rewards.push(format!("{:?} 级法器「{art_id}」x1", art_grade));

                    // Enlightenment stone (B/A)
                    let schools = [
                        EnlightenmentSchool::Yanyang,
                        EnlightenmentSchool::Youming,
                        EnlightenmentSchool::Jifeng,
                        EnlightenmentSchool::Qinglian,
                    ];
                    let school = schools[(rng.next_u64() as usize) % schools.len()];
                    let st_grade = if rng.next_u64() % 100 < 35 {
                        Grade::A
                    } else {
                        Grade::B
                    };
                    grant_enlightenment_stone_in_tx(tx, char_id, school, st_grade, 1)?;
                    rewards.push(format!("{:?} 级点化石 x1", st_grade));
                }
                WorldSpawnKind::HexagramTrial(_) => {
                    let base_silver = data.economy.silver_faucets_per_clear.hexagram_trials as i64;
                    let silver = if is_map_owner {
                        base_silver * (100 + data.economy.guild_owner_daily_bonus_pct as i64) / 100
                    } else {
                        base_silver
                    };
                    grant_silver_in_tx(tx, char_id, silver)?;
                    rewards.push(format!("银两 +{silver}"));

                    // Guaranteed A/S tradable equipment blank!
                    let eq_grade = if rng.next_u64() % 100 < 15 {
                        Grade::S
                    } else {
                        Grade::A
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
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 0, 0, NULL, 0, NULL, 1, 'bag', 1, ?9)",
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
                    rewards.push(format!("{:?} 级可交易装备「{}」x1", eq_grade, eq.name));
                    if eq_grade == Grade::S {
                        s_grade_alert = Some(format!("六十四卦掉落 S 级极品装备「{}」", eq.name));
                    }

                    // Top Major Tactic Artifact (A/S, 100% tradable!)
                    let major_arts = [
                        ("art_taiqing_vase", Grade::A),
                        ("art_liangyi_mirror", Grade::A),
                        ("art_xuanhuang_bell", Grade::A),
                        ("art_suohun_bell", Grade::A),
                        ("art_guixu_gourd", Grade::S),
                    ];
                    let (art_id, min_g) = major_arts[(rng.next_u64() as usize) % major_arts.len()];
                    let max_g = data
                        .artifact(art_id)
                        .map(|a| a.max_grade)
                        .unwrap_or(Grade::A);
                    let rolled = if min_g == Grade::S || rng.next_u64() % 100 < 15 {
                        Grade::S
                    } else {
                        Grade::A
                    };
                    let art_grade = rolled.min(max_g).max(min_g);
                    grant_artifact_in_tx(tx, data, char_id, art_id, art_grade, 6)?;
                    rewards.push(format!("{:?} 级大法器「{art_id}」x1", art_grade));
                    if art_grade == Grade::S && s_grade_alert.is_none() {
                        s_grade_alert = Some(format!("六十四卦掉落 S 级大法器「{art_id}」"));
                    }

                    // Ultra-rare S-grade 「太虚定灵玉」 drop roll (exact 0.35% = 35 / 10_000!)
                    let rate_bps =
                        (data.economy.spirit_anchor_jade_budget.hexagram_drop_rate_pct * 100.0)
                            .round() as u64;
                    if (rng.next_u64() % 10_000) < rate_bps {
                        tx.execute(
                            "UPDATE characters SET spirit_anchor_jades = spirit_anchor_jades + 1, version = version + 1
                             WHERE char_id = ?1",
                            [char_id as i64],
                        )?;
                        rewards.push("【S 级至宝】太虚定灵玉 x1！".into());
                        s_grade_alert = Some("六十四卦爆出 S 级至宝「太虚定灵玉」！".into());
                    }
                }
            }

            let summary = format!(
                "击败「{}」（{}，{} 回合）！今日进度 {}/{}",
                spawn.title,
                spawn.map_id,
                turns_played,
                updated_quota.used_today,
                updated_quota.daily_limit
            );
            Ok(ChallengeSettlement {
                spawn_id: spawn.spawn_id,
                activity_id: activity_id.to_string(),
                map_id: spawn.map_id.clone(),
                title: spawn.title.clone(),
                victory: true,
                turns_played,
                s_grade_alert,
                summary,
                rewards_summary: rewards,
                updated_quota,
            })
        })
    }
}

fn regional_gem_for_map(map_id: &str) -> GemKind {
    match map_id {
        "M03" => GemKind::Changsheng,
        "M04" => GemKind::Xuantie,
        "M05" => GemKind::Biyu,
        "M06" => GemKind::Chiyang,
        "M07" => GemKind::Xuanling,
        "M08" => GemKind::Liufeng,
        _ => GemKind::Chiyang,
    }
}

/// Construct a full 5-hero squad headed by `char_id` (+ 4 sect companions) for automated challenge resolution.
fn build_challenger_squad(
    db: &Database,
    data: &GameData,
    char_id: u64,
    seed: u64,
) -> Result<Vec<BattleUnitInit>, DbError> {
    let snap = AuthCharService::build_char_snapshot(db, data, char_id)?;
    let mut rng = DeterministicRng::new(seed ^ 0xA11E_5001);
    let mut out = Vec::with_capacity(5);

    let build0 = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
    let mut loadout0 = ArtifactLoadout::new();
    for a in &snap.artifacts {
        if let Some(s) = a.equipped_slot {
            if let Ok(inst) =
                ArtifactInstance::new(data, a.item_id, a.artifact_id.clone(), a.grade, a.charges)
            {
                let _ = loadout0.equip(data, inst, s as usize);
            }
        }
    }
    let pet0 = generate_pet(data, 700_000, "pet_yunling", Grade::A, &mut rng).unwrap();
    let mut lead = BattleUnitInit::hero(
        shared_proto::UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        snap.name,
        snap.class_id,
        snap.hero_asset_id,
        snap.stats,
    )
    .with_build(build0)
    .with_artifacts(loadout0)
    .with_pet_roster(vec![pet0]);
    lead.initial_rage = 80;
    out.push(lead);

    let helpers = [
        (ClassId::Lingxu, "盟友·灵虚", "pet_yunling"),
        (ClassId::Tianjian, "盟友·天剑", "pet_cangyuan_chi"),
        (ClassId::Xuanlei, "盟友·玄雷", "pet_jiuwei_fox"),
        (ClassId::Jishi, "盟友·济世", "pet_xuanjia_turtle"),
    ];
    for (idx, (cid, name, pet_arch)) in helpers.into_iter().enumerate() {
        let cls = data.class(cid).unwrap();
        let mut stats = compute_character_base_stats(data, cid).unwrap();
        stats.hp = (stats.hp as f32 * 2.0) as u32;
        stats.patk = (stats.patk as f32 * 1.9) as u32;
        stats.matk = (stats.matk as f32 * 1.9) as u32;
        stats.pdef = (stats.pdef as f32 * 1.8) as u32;
        stats.mdef = (stats.mdef as f32 * 1.8) as u32;
        stats.spd = (stats.spd as f32 * 1.7) as u32;
        let pet = generate_pet(data, 700_001 + idx as u64, pet_arch, Grade::A, &mut rng).unwrap();
        let mut h = BattleUnitInit::hero(
            shared_proto::UnitRef {
                side: BattleSide::TeamA,
                slot: (idx + 1) as u8,
            },
            name,
            cid,
            cls.hero_asset_id.clone(),
            stats,
        )
        .with_pet_roster(vec![pet]);
        h.initial_rage = 80;
        out.push(h);
    }

    Ok(out)
}
