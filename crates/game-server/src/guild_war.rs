//! Authoritative Guild War Engine:
//! `Idle` -> `Registration` (M06–M10 PVP territory signup) -> `Preparation` (5-man squad assembly &
//! WarCountdown wakeup) -> `ActiveBattle` (multi-squad 5v5 `BattleContext::GuildWar` matchmaking,
//! PVP `-1` artifact charge sync, `BattleRecorder` replay archival, merit & score ledger) -> `Settling`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{
    ArtifactInstance, ArtifactLoadout, BattleInitState, BattleRecorder, BattleUnitInit,
    PetInstance, SkillBuild,
};
use game_data::GameData;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use shared_proto::{
    AgentEventKind, BattleContext, BattleEvent, BattleSide, CharSnapshot, GameErrorCode,
    GuildWarMapStanding, GuildWarStage, ServerMsg, UnitRef,
};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database, DbError};
use crate::guild::{can_signup_war_or_rally, GuildManager};
use crate::net::session::SessionManager;
use crate::world::WorldManager;

pub const WAR_WIN_POINTS: u32 = 100;
pub const WAR_FAST_CAPTURE_BONUS: u32 = 20;
pub const WAR_LOSS_POINTS: u32 = 15;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarSquad {
    pub squad_id: u64,
    pub guild_id: u64,
    pub target_map_id: String,
    pub member_char_ids: Vec<u64>,
    pub wins: u32,
    pub losses: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarMemberMerit {
    pub char_id: u64,
    pub guild_id: u64,
    pub wins: u32,
    pub kills: u32,
    pub damage_dealt: u64,
    pub healing_done: u64,
    pub artifact_casts: u32,
    pub merit_score: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarMatchRecord {
    pub battle_id: u64,
    pub war_epoch: u32,
    pub map_id: String,
    pub squad_a_id: u64,
    pub guild_a_id: u64,
    pub squad_b_id: u64,
    pub guild_b_id: u64,
    pub winner_guild_id: Option<u64>,
    pub turns_played: u16,
    pub artifact_charges_consumed: u32,
    pub replay_digest_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarWinner {
    pub map_id: String,
    pub winner_guild_id: u64,
    pub winner_guild_name: String,
    pub points: u32,
}

struct WarRuntimeState {
    war_epoch: u32,
    stage: GuildWarStage,
    /// `guild_id -> target_map_id` (`M06`..`M10`)
    signups: HashMap<u64, String>,
    /// `squad_id -> WarSquad`
    squads: HashMap<u64, WarSquad>,
    /// `(map_id, guild_id) -> accumulated war points`
    map_scores: HashMap<(String, u64), u32>,
    /// `char_id -> WarMemberMerit`
    merits: HashMap<u64, WarMemberMerit>,
    /// Completed matches for this war epoch
    matches: Vec<WarMatchRecord>,
}

impl Default for WarRuntimeState {
    fn default() -> Self {
        Self {
            war_epoch: 0,
            stage: GuildWarStage::Idle,
            signups: HashMap::new(),
            squads: HashMap::new(),
            map_scores: HashMap::new(),
            merits: HashMap::new(),
            matches: Vec::new(),
        }
    }
}

/// Thread-safe authoritative Guild War Scheduler, Matchmaker, and Score Engine.
pub struct GuildWarManager {
    next_squad_id: AtomicU64,
    next_battle_id: AtomicU64,
    inner: Mutex<WarRuntimeState>,
}

impl Default for GuildWarManager {
    fn default() -> Self {
        Self::new()
    }
}

impl GuildWarManager {
    pub fn new() -> Self {
        Self {
            next_squad_id: AtomicU64::new(1),
            next_battle_id: AtomicU64::new(50_000),
            inner: Mutex::new(WarRuntimeState::default()),
        }
    }

    pub fn stage(&self) -> GuildWarStage {
        self.inner.lock().unwrap().stage
    }

    pub fn current_epoch(&self) -> u32 {
        self.inner.lock().unwrap().war_epoch
    }

    /// Stage 1: Open Guild War Registration for `war_epoch` (`Idle -> Registration`).
    /// Locks guild membership changes (`GuildManager::set_war_lock(true)`).
    pub fn open_registration(
        &self,
        db: &Database,
        guilds: &GuildManager,
        war_epoch: u32,
    ) -> Result<(), DbError> {
        {
            let mut st = self.inner.lock().unwrap();
            if st.stage != GuildWarStage::Idle {
                return Err(DbError::rejected(
                    GameErrorCode::GuildWarNotInStage,
                    format!("当前帮战处于 {:?} 阶段，无法开启新一轮报名", st.stage),
                ));
            }
            st.war_epoch = war_epoch;
            st.stage = GuildWarStage::Registration;
            st.signups.clear();
            st.squads.clear();
            st.map_scores.clear();
            st.merits.clear();
            st.matches.clear();
        }

        guilds.set_war_lock(true);
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO war_epochs (war_epoch, stage, started_at)
                 VALUES (?1, 'signup', ?2)
                 ON CONFLICT(war_epoch) DO UPDATE SET stage = 'signup', started_at = excluded.started_at",
                params![war_epoch as i64, now_unix_ms()],
            )?;
            Ok(())
        })
    }

    /// Register a guild to contest one of the 5 conquerable PVP maps (`M06`–`M10`).
    /// Requires `Leader | ViceLeader | WarCaptain` rank and `Registration` stage!
    pub fn signup_for_map(
        &self,
        db: &Database,
        data: &GameData,
        actor_char_id: u64,
        target_map_id: &str,
    ) -> Result<u64, DbError> {
        let map_spec = data
            .map(target_map_id)
            .ok_or_else(|| DbError::rejected(GameErrorCode::MapNotFound, "目标地图不存在"))?;
        if !map_spec.is_pvp || !map_spec.conquerable {
            return Err(DbError::rejected(
                GameErrorCode::SafeZoneNoPvp,
                "仅 5 张开放 PVP 领地地图（M06~M10）可发起帮战宣战",
            ));
        }

        let (guild_id, rank) = GuildManager::get_member_guild_and_rank(db, actor_char_id)?;
        if !can_signup_war_or_rally(rank) {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅帮主、副帮主或战堂堂主可进行帮战领地宣战报名",
            ));
        }

        let mut st = self.inner.lock().unwrap();
        if st.stage != GuildWarStage::Registration {
            return Err(DbError::rejected(
                GameErrorCode::GuildWarNotInStage,
                "当前非帮战宣战报名阶段",
            ));
        }
        st.signups.insert(guild_id, target_map_id.to_string());
        st.map_scores
            .entry((target_map_id.to_string(), guild_id))
            .or_insert(0);
        Ok(guild_id)
    }

    /// Stage 2: Transition `Registration -> Preparation` (15-min staging window for 5-man squads,
    /// final Potential Activation, Lv7–10 Gem Socketing, 10-slot Artifact Recharge, and 太虚定灵玉!).
    /// Broadcasts `AgentAlert::WarCountdown` to all online members of signed-up guilds!
    pub fn begin_preparation(
        &self,
        db: &Database,
        sessions: &SessionManager,
    ) -> Result<usize, DbError> {
        let (epoch, signed_guilds): (u32, Vec<(u64, String)>) = {
            let mut st = self.inner.lock().unwrap();
            if st.stage != GuildWarStage::Registration {
                return Err(DbError::rejected(
                    GameErrorCode::GuildWarNotInStage,
                    "仅报名阶段可进入备战期",
                ));
            }
            st.stage = GuildWarStage::Preparation;
            (
                st.war_epoch,
                st.signups
                    .iter()
                    .map(|(&gid, mid)| (gid, mid.clone()))
                    .collect(),
            )
        };

        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE war_epochs SET stage = 'matching' WHERE war_epoch = ?1",
                [epoch as i64],
            )?;
            Ok(())
        })?;

        let mut notified = 0usize;
        for (gid, map_id) in signed_guilds {
            if let Ok(members) = GuildManager::list_member_ids(db, gid) {
                for cid in members {
                    let sent = sessions.send_to_char(
                        cid,
                        ServerMsg::AgentAlert {
                            kind: AgentEventKind::WarCountdown,
                            summary: format!(
                                "第 {epoch} 期帮战进入集结备战期（目标领地 {map_id}），请抓紧激活潜能/充能法器/组 5 人战团！"
                            ),
                            detail_json: format!(
                                r#"{{"war_epoch":{},"guild_id":{},"target_map_id":"{}"}}"#,
                                epoch, gid, map_id
                            ),
                        },
                    );
                    if sent {
                        notified += 1;
                    }
                }
            }
        }
        Ok(notified)
    }

    /// Register a 1..=5 member combat squad during `Preparation` (or `ActiveBattle` reinforcement).
    /// Verifies every member belongs to `guild_id`, guild signed up for a PVP map, and zero duplicate
    /// assignment across squads.
    pub fn register_squad(
        &self,
        db: &Database,
        guild_id: u64,
        member_char_ids: Vec<u64>,
    ) -> Result<WarSquad, DbError> {
        if member_char_ids.is_empty() || member_char_ids.len() > 5 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "帮战小队人数须在 1~5 人之间",
            ));
        }
        let unique: HashSet<u64> = member_char_ids.iter().copied().collect();
        if unique.len() != member_char_ids.len() {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "小队内不可包含重复成员",
            ));
        }

        // Verify all members belong to guild_id in SQLite
        for &cid in &member_char_ids {
            let (mgid, _) = GuildManager::get_member_guild_and_rank(db, cid)?;
            if mgid != guild_id {
                return Err(DbError::rejected(
                    GameErrorCode::GuildPermissionDenied,
                    format!("角色 {cid} 不属于帮派 {guild_id}"),
                ));
            }
        }

        let mut st = self.inner.lock().unwrap();
        if !matches!(
            st.stage,
            GuildWarStage::Preparation | GuildWarStage::ActiveBattle
        ) {
            return Err(DbError::rejected(
                GameErrorCode::GuildWarNotInStage,
                "仅备战期或开战期可组建帮战小队",
            ));
        }
        let Some(target_map_id) = st.signups.get(&guild_id).cloned() else {
            return Err(DbError::rejected(
                GameErrorCode::GuildWarNotInStage,
                "本帮尚未报名本期帮战",
            ));
        };
        // Reject member already assigned to another active squad
        for existing in st.squads.values() {
            if existing
                .member_char_ids
                .iter()
                .any(|cid| unique.contains(cid))
            {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "存在已在其他帮战小队中的成员",
                ));
            }
        }

        let squad_id = self.next_squad_id.fetch_add(1, Ordering::Relaxed);
        let squad = WarSquad {
            squad_id,
            guild_id,
            target_map_id,
            member_char_ids,
            wins: 0,
            losses: 0,
        };
        st.squads.insert(squad_id, squad.clone());
        Ok(squad)
    }

    /// Stage 3: Transition `Preparation -> ActiveBattle`!
    pub fn begin_battle(&self, db: &Database) -> Result<(), DbError> {
        let epoch = {
            let mut st = self.inner.lock().unwrap();
            if st.stage != GuildWarStage::Preparation {
                return Err(DbError::rejected(
                    GameErrorCode::GuildWarNotInStage,
                    "仅备战期可正式开战",
                ));
            }
            st.stage = GuildWarStage::ActiveBattle;
            st.war_epoch
        };
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE war_epochs SET stage = 'fighting' WHERE war_epoch = ?1",
                [epoch as i64],
            )?;
            Ok(())
        })
    }

    /// Run one full matchmaking & 5v5 `BattleContext::GuildWar` combat round across all contested
    /// PVP maps (`M06`–`M10`):
    /// - Pairs squads from DIFFERENT guilds contesting the same map (round offset rotates pairings!)
    /// - Hydrates real SQLite gear/gems/potential/talents/10-artifacts/5-pets for every member
    /// - Executes real deterministic 5v5 `BattleEngine` combat with `ArtifactBudgetPolicy::GuildWarAllIn`
    /// - Deducts and persists `-1` PVP artifact charge per cast back to SQLite `character_artifacts`!
    /// - Records deterministic replay digest in `battle_replays` + updates guild points & member merit!
    pub fn run_matchmaking_round(
        &self,
        db: &Database,
        data: &GameData,
        round_index: u32,
        today: i64,
    ) -> Result<Vec<WarMatchRecord>, DbError> {
        let (war_epoch, pairings): (u32, Vec<(WarSquad, WarSquad)>) = {
            let st = self.inner.lock().unwrap();
            if st.stage != GuildWarStage::ActiveBattle {
                return Err(DbError::rejected(
                    GameErrorCode::GuildWarNotInStage,
                    "当前非帮战正式开战期",
                ));
            }

            // Group squads by target_map_id
            let mut by_map: HashMap<String, Vec<WarSquad>> = HashMap::new();
            for sq in st.squads.values() {
                by_map
                    .entry(sq.target_map_id.clone())
                    .or_default()
                    .push(sq.clone());
            }

            let mut pairs = Vec::new();
            let mut map_keys: Vec<String> = by_map.keys().cloned().collect();
            map_keys.sort();

            for map_id in map_keys {
                let mut sqs = by_map.remove(&map_id).unwrap_or_default();
                sqs.sort_by_key(|s| (s.guild_id, s.squad_id));

                // Group by guild and rotate intra-guild order by round_index for diverse pairings!
                let mut by_guild: HashMap<u64, Vec<WarSquad>> = HashMap::new();
                for s in sqs {
                    by_guild.entry(s.guild_id).or_default().push(s);
                }
                let mut gids: Vec<u64> = by_guild.keys().copied().collect();
                gids.sort_unstable();
                if gids.len() < 2 {
                    continue;
                }
                for list in by_guild.values_mut() {
                    if !list.is_empty() {
                        let shift = (round_index as usize) % list.len();
                        list.rotate_left(shift);
                    }
                }

                // Greedy cross-guild pairing: pick two different guilds with remaining squads
                loop {
                    let mut active_gids: Vec<u64> = gids
                        .iter()
                        .copied()
                        .filter(|g| by_guild.get(g).is_some_and(|v| !v.is_empty()))
                        .collect();
                    active_gids.sort_by(|a, b| {
                        let ca = by_guild[a].len();
                        let cb = by_guild[b].len();
                        cb.cmp(&ca).then_with(|| a.cmp(b))
                    });
                    if active_gids.len() < 2 {
                        break;
                    }
                    let g1 = active_gids[0];
                    let g2 = active_gids[1];
                    let s1 = by_guild.get_mut(&g1).unwrap().remove(0);
                    let s2 = by_guild.get_mut(&g2).unwrap().remove(0);
                    pairs.push((s1, s2));
                }
            }
            (st.war_epoch, pairs)
        };

        let mut records = Vec::with_capacity(pairings.len());
        for (idx, (sq_a, sq_b)) in pairings.into_iter().enumerate() {
            let rec = self.execute_single_5v5_war_battle(
                db,
                data,
                war_epoch,
                round_index,
                idx as u32,
                &sq_a,
                &sq_b,
                today,
            )?;
            records.push(rec);
        }
        Ok(records)
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_single_5v5_war_battle(
        &self,
        db: &Database,
        data: &GameData,
        war_epoch: u32,
        round_index: u32,
        pair_index: u32,
        sq_a: &WarSquad,
        sq_b: &WarSquad,
        today: i64,
    ) -> Result<WarMatchRecord, DbError> {
        let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
        let seed = battle_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ ((war_epoch as u64) << 32)
            ^ ((round_index as u64) << 16)
            ^ (pair_index as u64);

        let mut units = Vec::with_capacity(sq_a.member_char_ids.len() + sq_b.member_char_ids.len());
        let mut unit_to_char: HashMap<UnitRef, (u64, u64)> = HashMap::new(); // UnitRef -> (char_id, guild_id)
        let mut artifact_db_ids: HashMap<(UnitRef, u8), u64> = HashMap::new();

        for (slot, &cid) in sq_a.member_char_ids.iter().enumerate() {
            let snap = AuthCharService::build_char_snapshot_at_day(db, data, cid, today)?;
            let uref = UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            };
            units.push(build_war_hero_init(data, uref, &snap, &mut artifact_db_ids));
            unit_to_char.insert(uref, (cid, sq_a.guild_id));
        }
        for (slot, &cid) in sq_b.member_char_ids.iter().enumerate() {
            let snap = AuthCharService::build_char_snapshot_at_day(db, data, cid, today)?;
            let uref = UnitRef {
                side: BattleSide::TeamB,
                slot: slot as u8,
            };
            units.push(build_war_hero_init(data, uref, &snap, &mut artifact_db_ids));
            unit_to_char.insert(uref, (cid, sq_b.guild_id));
        }

        let init = BattleInitState::new(
            battle_id,
            BattleContext::GuildWar {
                war_epoch,
                map_id: sq_a.target_map_id.clone(),
            },
            seed,
            units,
        );
        let mut recorder = BattleRecorder::new(init, data)
            .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;

        // All-in Guild War strategy (pours PVP artifact charges aggressively!)
        let war_strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);

        let mut turns = 0u16;
        let mut winner_side: Option<BattleSide> = None;
        let mut artifact_charges_consumed = 0u32;
        let mut total_kills = 0u32;
        let mut match_merits: HashMap<u64, WarMemberMerit> = HashMap::new();
        for &(cid, gid) in unit_to_char.values() {
            match_merits.entry(cid).or_insert_with(|| WarMemberMerit {
                char_id: cid,
                guild_id: gid,
                ..Default::default()
            });
        }

        while !recorder.engine().is_finished() && turns < 35 {
            for side in [BattleSide::TeamA, BattleSide::TeamB] {
                let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
                    recorder.engine(),
                    data,
                    side,
                    &war_strat,
                );
                for (u, act) in plan.decisions {
                    let _ = recorder.submit_command(u, act.command);
                }
            }
            let res = recorder
                .resolve_turn(data)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            turns = res.turn;

            // Tally personal merits & PVP artifact charge consumption directly from BattleEvents!
            for ev in &res.events {
                match ev {
                    BattleEvent::DamageDealt {
                        actor, amount, ..
                    } => {
                        let owner_ref = UnitRef {
                            side: actor.side,
                            slot: actor.slot % 5,
                        };
                        if let Some(&(cid, _)) = unit_to_char.get(&owner_ref) {
                            if let Some(m) = match_merits.get_mut(&cid) {
                                m.damage_dealt += *amount as u64;
                            }
                        }
                    }
                    BattleEvent::Healed { actor, amount, .. } => {
                        let owner_ref = UnitRef {
                            side: actor.side,
                            slot: actor.slot % 5,
                        };
                        if let Some(&(cid, _)) = unit_to_char.get(&owner_ref) {
                            if let Some(m) = match_merits.get_mut(&cid) {
                                m.healing_done += *amount as u64;
                            }
                        }
                    }
                    BattleEvent::UnitDefeated { unit, .. } => {
                        if !unit.is_pet_slot() {
                            total_kills += 1;
                        }
                        let win_side = match unit.side {
                            BattleSide::TeamA => BattleSide::TeamB,
                            BattleSide::TeamB => BattleSide::TeamA,
                        };
                        for (&uref, &(cid, _)) in &unit_to_char {
                            if uref.side == win_side && !unit.is_pet_slot() {
                                if let Some(m) = match_merits.get_mut(&cid) {
                                    m.kills += 1;
                                }
                            }
                        }
                    }
                    BattleEvent::ArtifactCast {
                        actor,
                        pvp_charge_consumed,
                        ..
                    } => {
                        if *pvp_charge_consumed {
                            artifact_charges_consumed += 1;
                        }
                        if let Some(&(cid, _)) = unit_to_char.get(actor) {
                            if let Some(m) = match_merits.get_mut(&cid) {
                                m.artifact_casts += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }

            if res.finished {
                winner_side = res.winner;
                break;
            }
        }

        // Tie-breaker if hit 35-turn soft cap: side with more surviving HP wins!
        if winner_side.is_none() {
            let hp_a: u64 = recorder
                .engine()
                .alive_units_on_side(BattleSide::TeamA)
                .into_iter()
                .filter_map(|u| recorder.engine().unit(u))
                .map(|u| u.hp as u64)
                .sum();
            let hp_b: u64 = recorder
                .engine()
                .alive_units_on_side(BattleSide::TeamB)
                .into_iter()
                .filter_map(|u| recorder.engine().unit(u))
                .map(|u| u.hp as u64)
                .sum();
            winner_side = Some(if hp_a >= hp_b {
                BattleSide::TeamA
            } else {
                BattleSide::TeamB
            });
        }

        let replay = recorder.finalize();
        let replay_digest_hex = replay.digest_hex();
        let replay_blob = replay.to_bytes().unwrap_or_default();
        let excitement_score =
            (turns as i64) * 10 + (artifact_charges_consumed as i64) * 40 + (total_kills as i64) * 25;

        let (winner_gid, loser_gid, pts_win, pts_loss) = match winner_side {
            Some(BattleSide::TeamA) => {
                let bonus = if turns <= 15 {
                    WAR_FAST_CAPTURE_BONUS
                } else {
                    0
                };
                (sq_a.guild_id, sq_b.guild_id, WAR_WIN_POINTS + bonus, WAR_LOSS_POINTS)
            }
            Some(BattleSide::TeamB) => {
                let bonus = if turns <= 15 {
                    WAR_FAST_CAPTURE_BONUS
                } else {
                    0
                };
                (sq_b.guild_id, sq_a.guild_id, WAR_WIN_POINTS + bonus, WAR_LOSS_POINTS)
            }
            None => (sq_a.guild_id, sq_b.guild_id, WAR_LOSS_POINTS, WAR_LOSS_POINTS),
        };

        // Persist PVP artifact charge reductions, guild war points, and battle replay atomically!
        let mut charge_updates = Vec::new();
        for (&(uref, slot_idx), &item_id) in &artifact_db_ids {
            if let Some(u) = recorder.engine().unit(uref) {
                if let Some(art) = u.artifacts.get(slot_idx as usize) {
                    charge_updates.push((item_id, art.charges));
                }
            }
        }
        let winner_str = match winner_side {
            Some(BattleSide::TeamA) => "team_a",
            Some(BattleSide::TeamB) => "team_b",
            None => "draw",
        };
        db.with_immediate_tx(|tx| {
            let now = now_unix_ms();
            for (item_id, new_charges) in &charge_updates {
                tx.execute(
                    "UPDATE character_artifacts SET charges = ?1, updated_at = ?2 WHERE item_id = ?3",
                    params![*new_charges as i64, now, *item_id as i64],
                )?;
            }
            tx.execute(
                "UPDATE guilds SET war_points = war_points + ?1, version = version + 1 WHERE guild_id = ?2",
                params![pts_win as i64, winner_gid as i64],
            )?;
            tx.execute(
                "UPDATE guilds SET war_points = war_points + ?1, version = version + 1 WHERE guild_id = ?2",
                params![pts_loss as i64, loser_gid as i64],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO battle_replays (
                    battle_id, war_epoch, map_id, winner_side, total_turns, excitement_score,
                    final_digest_hex, replay_blob, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    battle_id as i64,
                    war_epoch as i64,
                    sq_a.target_map_id,
                    winner_str,
                    turns as i64,
                    excitement_score,
                    replay_digest_hex,
                    replay_blob,
                    now
                ],
            )?;
            Ok(())
        })?;

        let record = WarMatchRecord {
            battle_id,
            war_epoch,
            map_id: sq_a.target_map_id.clone(),
            squad_a_id: sq_a.squad_id,
            guild_a_id: sq_a.guild_id,
            squad_b_id: sq_b.squad_id,
            guild_b_id: sq_b.guild_id,
            winner_guild_id: Some(winner_gid),
            turns_played: turns,
            artifact_charges_consumed,
            replay_digest_hex,
        };

        // Update in-memory scores, squad win/loss tallies, and personal merits
        {
            let mut st = self.inner.lock().unwrap();
            *st.map_scores
                .entry((sq_a.target_map_id.clone(), winner_gid))
                .or_insert(0) += pts_win;
            *st.map_scores
                .entry((sq_a.target_map_id.clone(), loser_gid))
                .or_insert(0) += pts_loss;

            if let Some(sa) = st.squads.get_mut(&sq_a.squad_id) {
                if winner_gid == sq_a.guild_id {
                    sa.wins += 1;
                } else {
                    sa.losses += 1;
                }
            }
            if let Some(sb) = st.squads.get_mut(&sq_b.squad_id) {
                if winner_gid == sq_b.guild_id {
                    sb.wins += 1;
                } else {
                    sb.losses += 1;
                }
            }

            for (cid, mut mm) in match_merits {
                if mm.guild_id == winner_gid {
                    mm.wins = 1;
                }
                mm.merit_score = mm.wins * 50
                    + mm.kills * 15
                    + (mm.damage_dealt / 1000) as u32
                    + (mm.healing_done / 800) as u32;
                let entry = st.merits.entry(cid).or_insert_with(|| WarMemberMerit {
                    char_id: cid,
                    guild_id: mm.guild_id,
                    ..Default::default()
                });
                entry.wins += mm.wins;
                entry.kills += mm.kills;
                entry.damage_dealt += mm.damage_dealt;
                entry.healing_done += mm.healing_done;
                entry.artifact_casts += mm.artifact_casts;
                entry.merit_score += mm.merit_score;
            }
            st.matches.push(record.clone());
        }

        Ok(record)
    }

    /// Stage 4: Lock war (`ActiveBattle -> Settling`), blocking new signups/matches and computing
    /// final territory winners for all contested PVP maps (`M06`–`M10`)!
    pub fn lock_and_enter_settling(&self, db: &Database) -> Result<Vec<MapWarWinner>, DbError> {
        let map_winners_raw: Vec<(String, u64, u32)> = {
            let mut st = self.inner.lock().unwrap();
            if st.stage != GuildWarStage::ActiveBattle {
                return Err(DbError::rejected(
                    GameErrorCode::GuildWarNotInStage,
                    "仅开战期可进入结算锁定阶段",
                ));
            }
            st.stage = GuildWarStage::Settling;

            let mut by_map: HashMap<String, Vec<(u64, u32)>> = HashMap::new();
            for ((mid, gid), &pts) in &st.map_scores {
                by_map.entry(mid.clone()).or_default().push((*gid, pts));
            }
            let mut winners = Vec::new();
            let mut keys: Vec<String> = by_map.keys().cloned().collect();
            keys.sort();
            for mid in keys {
                let mut rows = by_map.remove(&mid).unwrap();
                rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                if let Some(&(gid, pts)) = rows.first() {
                    winners.push((mid, gid, pts));
                }
            }
            winners
        };

        let mut winners = Vec::with_capacity(map_winners_raw.len());
        for (mid, gid, pts) in map_winners_raw {
            let gname = db
                .with_conn(|conn| {
                    Ok(conn
                        .query_row("SELECT name FROM guilds WHERE guild_id = ?1", [gid as i64], |r| {
                            r.get::<_, String>(0)
                        })
                        .unwrap_or_else(|_| format!("帮派#{gid}")))
                })?;
            winners.push(MapWarWinner {
                map_id: mid,
                winner_guild_id: gid,
                winner_guild_name: gname,
                points: pts,
            });
        }
        Ok(winners)
    }

    /// Return stage cleanly to `Idle` and release `GuildManager::set_war_lock(false)` once settlement finishes.
    pub fn finish_epoch_to_idle(&self, guilds: &GuildManager) {
        self.inner.lock().unwrap().stage = GuildWarStage::Idle;
        guilds.set_war_lock(false);
    }

    /// Build live `ServerMsg::GuildWarStatus` across all 5 PVP maps (`M06`–`M10`).
    pub fn build_status_msg(
        &self,
        db: &Database,
        world: &WorldManager,
    ) -> Result<ServerMsg, DbError> {
        let (war_epoch, stage, scores_snapshot) = {
            let st = self.inner.lock().unwrap();
            (st.war_epoch, st.stage, st.map_scores.clone())
        };

        let guild_names: HashMap<u64, String> = db.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT guild_id, name FROM guilds")?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?))
                })?
                .collect::<Result<HashMap<_, _>, _>>()?;
            Ok(rows)
        })?;

        let mut maps = Vec::new();
        for m in world.list_maps().into_iter().filter(|m| m.is_pvp) {
            let mut standings: Vec<(u64, String, u32)> = scores_snapshot
                .iter()
                .filter(|((mid, _), _)| mid == &m.map_id)
                .map(|((_, gid), &pts)| {
                    (
                        *gid,
                        guild_names
                            .get(gid)
                            .cloned()
                            .unwrap_or_else(|| format!("帮派#{gid}")),
                        pts,
                    )
                })
                .collect();
            standings.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            maps.push(GuildWarMapStanding {
                map_id: m.map_id,
                current_owner_guild_id: m.owner_guild_id,
                standings,
            });
        }

        Ok(ServerMsg::GuildWarStatus {
            war_epoch,
            stage,
            maps,
        })
    }

    pub fn member_merits(&self) -> Vec<WarMemberMerit> {
        let st = self.inner.lock().unwrap();
        let mut out: Vec<WarMemberMerit> = st.merits.values().cloned().collect();
        out.sort_by(|a, b| {
            b.merit_score
                .cmp(&a.merit_score)
                .then_with(|| a.char_id.cmp(&b.char_id))
        });
        out
    }

    pub fn completed_matches(&self) -> Vec<WarMatchRecord> {
        self.inner.lock().unwrap().matches.clone()
    }
}

trait UnitRefExt {
    fn is_pet_slot(self) -> bool;
}
impl UnitRefExt for UnitRef {
    fn is_pet_slot(self) -> bool {
        self.slot >= 5
    }
}

fn build_war_hero_init(
    data: &GameData,
    unit_ref: UnitRef,
    snap: &CharSnapshot,
    artifact_db_ids: &mut HashMap<(UnitRef, u8), u64>,
) -> BattleUnitInit {
    let build = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
    let mut loadout = ArtifactLoadout::new();
    for a in &snap.artifacts {
        if let Some(slot_idx) = a.equipped_slot {
            if let Ok(inst) =
                ArtifactInstance::new(data, a.item_id, a.artifact_id.clone(), a.grade, a.charges)
            {
                if loadout.equip(data, inst, slot_idx as usize).is_ok() {
                    artifact_db_ids.insert((unit_ref, slot_idx), a.item_id);
                }
            }
        }
    }
    let mut slotted_pets: Vec<(u8, PetInstance)> = snap
        .pets
        .iter()
        .filter_map(|p| {
            let s = p.loadout_slot?;
            Some((
                s,
                PetInstance {
                    pet_id: p.pet_id,
                    archetype_id: p.archetype_id.clone(),
                    name: p.name.clone(),
                    role: p.role,
                    grade: p.grade,
                    aptitude: p.aptitude,
                    traits: p.traits.clone(),
                    tradable: p.tradable,
                },
            ))
        })
        .collect();
    slotted_pets.sort_by_key(|(s, _)| *s);
    let pet_roster: Vec<PetInstance> = slotted_pets.into_iter().map(|(_, p)| p).collect();

    let mut init = BattleUnitInit::hero(
        unit_ref,
        snap.name.clone(),
        snap.class_id,
        snap.hero_asset_id.clone(),
        snap.stats,
    )
    .with_build(build)
    .with_artifacts(loadout)
    .with_pet_roster(pet_roster);
    init.initial_rage = 85;
    init
}
