//! PVP 灵舟护航 / 劫舟 (`spirit_convoy`, strictly PVP maps M06–M10).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSnapshot, DailyQuotaEntry, GameErrorCode};

use crate::daily::DailyQuotaService;
use crate::db::{Database, DbError};
use crate::inventory::ItemGrant;
use crate::loot::{tx_dispatch_loot_table, tx_grant_structured_rewards, LootContext};
use crate::net::session::SessionManager;
use crate::pvp::{evaluate_wild_pvp_challenge, PvpBattleManager};
use crate::world::WorldManager;

use super::{convoy_exclusive_gem, gem_def_id};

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
                let escort_cid = c.escort_char_id;
                drop(guard);
                let _ = settle_convoy_raid_vigor(db, data, escort_cid, raider_char_id);
                return Ok(None);
            }
            c.status = ConvoyStatus::RaidedBy { raider_char_id };
            self.by_escort.lock().unwrap().remove(&c.escort_char_id);
            (c.escort_char_id, raider_char_id, c.map_id.clone())
        };

        let (escort_cid, raider_cid, map_id) = convoy_info;
        let base_silver = data.economy.silver_faucets_per_clear.spirit_convoy_pvp as u32;
        let raider_cut = (base_silver * 40) / 100; // 19,200
        let escort_cut = base_silver - raider_cut; // 28,800
        let gem_id = gem_def_id(convoy_exclusive_gem(&map_id), 3);

        let (mut raider_rewards, mut escort_rewards) = db.with_immediate_tx(|tx| {
            let r_out = tx_grant_structured_rewards(
                tx,
                data,
                raider_cid,
                "spirit_convoy_raid",
                &[ItemGrant::new("cur_silver", raider_cut), ItemGrant::new(gem_id.clone(), 1)],
            )?;
            let e_out = tx_grant_structured_rewards(
                tx,
                data,
                escort_cid,
                "spirit_convoy_raid",
                &[ItemGrant::new("cur_silver", escort_cut)],
            )?;
            Ok((r_out.summary_lines, e_out.summary_lines))
        })?;
        if let Ok(settled) = settle_convoy_raid_vigor(db, data, raider_cid, escort_cid) {
            for s in settled {
                if s.char_id == raider_cid { raider_rewards.push(s.summary_line); }
                else if s.char_id == escort_cid { escort_rewards.push(s.summary_line); }
            }
        }

        Ok(Some(ConvoySettlement {
            convoy_id,
            map_id,
            escort_rewards,
            raider_rewards,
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

        let loot_out = db.with_immediate_tx(|tx| {
            tx_dispatch_loot_table(
                tx,
                data,
                convoy.escort_char_id,
                "lt_spirit_convoy",
                LootContext::new("spirit_convoy", seed ^ convoy.convoy_id)
                    .with_map(&convoy.map_id, is_map_owner),
            )
        })?;

        Ok(ConvoySettlement {
            convoy_id,
            map_id: convoy.map_id,
            escort_rewards: loot_out.summary_lines,
            raider_rewards: vec![],
            s_grade_alert: loot_out.s_grade_alert,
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



fn settle_convoy_raid_vigor(
    db: &Database,
    data: &GameData,
    winner_cid: u64,
    loser_cid: u64,
) -> Result<Vec<crate::life_adapter::battle_vigor::SettledCharVigor>, DbError> {
    let bid = crate::life_adapter::battle_vigor::allocate_activity_battle_id(36, winner_cid);
    crate::life_adapter::battle_vigor::apply_battle_vigor_settlement(
        db,
        data,
        &crate::life_adapter::battle_vigor::BattleVigorBatch {
            battle_id: bid,
            battle_kind: xianlife::ports::BattleKind::SpiritConvoyPvp,
            total_turns: 6,
            loser_retreated: false,
            winners: vec![winner_cid],
            losers: vec![loser_cid],
        },
    )
}

impl SpiritConvoyManager {
    /// Launch a differentiated 灵舟护航 (`spirit_convoy`) 4-turn escort-defense ambush battle
    /// (TeamA defends `聚灵宝舟·核心` against 4 ExitOnDeath raider NPCs) for an active convoy.
    #[allow(clippy::too_many_arguments)]
    pub fn start_convoy_ambush_battle(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        parties: &crate::party::PartyManager,
        pvp: &PvpBattleManager,
        escort_char_id: u64,
        star: Option<game_data::ChallengeStar>,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let (snap, _) = pvp.start_interactive_pve_with_opts(
            db,
            data,
            world,
            sessions,
            parties,
            escort_char_id,
            "spirit_convoy",
            star,
            crate::pvp::InteractivePveOpts {
                stage_or_floor: Some(1),
                taixu_blessings: &[],
                is_convoy_ambush: true,
            },
            today,
        )?;
        Ok(snap)
    }
}
