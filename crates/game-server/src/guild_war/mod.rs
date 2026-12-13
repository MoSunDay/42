//! Authoritative Guild War Engine:
//! `Idle` -> `Registration` -> `Preparation` (5-man squad & party-formation assembly) ->
//! `ActiveBattle` (5v5/10v10 matchmaking with inherited party formations & 5-effects) -> `Settling`.

mod battle_runner;
mod matchmaking;
mod squads;

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;

use game_data::{FormationPos, GameData, PartyEffectKind};
use crate::db::params;
use serde::{Deserialize, Serialize};
use shared_proto::{AgentEventKind, GameErrorCode, GuildWarStage, ServerMsg};

use crate::db::{now_unix_ms, Database, DbError};
use crate::guild::{can_signup_war_or_rally, GuildManager};
use crate::net::session::SessionManager;

pub const WAR_WIN_POINTS: u32 = 100;
pub const WAR_FAST_CAPTURE_BONUS: u32 = 20;
pub const WAR_LOSS_POINTS: u32 = 15;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarSquad {
    pub squad_id: u64,
    pub guild_id: u64,
    pub target_map_id: String,
    pub member_char_ids: Vec<u64>,
    #[serde(default)]
    pub member_formations: Vec<(FormationPos, PartyEffectKind)>,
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

pub(super) struct WarRuntimeState {
    pub(super) war_epoch: u32,
    pub(super) stage: GuildWarStage,
    /// `guild_id -> target_map_id` (`M06`..`M10`)
    pub(super) signups: HashMap<u64, String>,
    /// `squad_id -> WarSquad`
    pub(super) squads: HashMap<u64, WarSquad>,
    /// `(map_id, guild_id) -> accumulated war points`
    pub(super) map_scores: HashMap<(String, u64), u32>,
    /// `char_id -> WarMemberMerit`
    pub(super) merits: HashMap<u64, WarMemberMerit>,
    /// Completed matches for this war epoch
    pub(super) matches: Vec<WarMatchRecord>,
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
    pub(super) next_squad_id: AtomicU64,
    pub(super) next_battle_id: AtomicU64,
    pub(super) inner: Mutex<WarRuntimeState>,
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

    // Register a 1..=5 member combat squad during `Preparation` (or `ActiveBattle` reinforcement).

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

    // Run one full matchmaking & 5v5 `BattleContext::GuildWar` combat round across all contested
    // PVP maps (`M06`–`M10`):
    // - Pairs squads from DIFFERENT guilds contesting the same map (round offset rotates pairings!)
    // - Hydrates real SQLite gear/gems/potential/talents/10-artifacts/5-pets for every member
    // - Executes real deterministic 5v5 `BattleEngine` combat with `ArtifactBudgetPolicy::GuildWarAllIn`
    // - Deducts and persists `-1` PVP artifact charge per cast back to SQLite `character_artifacts`!
    // - Records deterministic replay digest in `battle_replays` + updates guild points & member merit!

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
}


