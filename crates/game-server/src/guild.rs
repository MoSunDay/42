//! Guild Lifecycle, 4-Tier Role Permissions (Leader / ViceLeader / WarCaptain / Member),
//! Anti-Hopping Leave Cooldown, War-Period Membership Lock, Real-Time Guild Channel Broadcast,
//! and One-Click Squad Rally Pings (`AgentEventKind::GuildPing`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;

use crate::db::{params, OptionalExtension};
use shared_proto::{
    AgentEventKind, GameErrorCode, GuildInfoView, GuildMemberView, GuildRank, ServerMsg,
};

use crate::auth::parse_class_id;
use crate::db::{now_unix_ms, Database, DbError};
use crate::net::session::SessionManager;
use crate::world::WorldManager;

pub const GUILD_CREATE_COST_SILVER: i64 = 20_000;
pub const GUILD_LEAVE_COOLDOWN_MS: i64 = 24 * 3_600 * 1_000; // 24h anti-hopping cooldown
pub const GUILD_MAX_MEMBERS: usize = 50;

pub fn guild_rank_to_db(rank: GuildRank) -> &'static str {
    match rank {
        GuildRank::Leader => "leader",
        GuildRank::ViceLeader => "vice_leader",
        GuildRank::WarCaptain => "elder",
        GuildRank::Member => "member",
    }
}

pub fn parse_guild_rank(s: &str) -> Result<GuildRank, DbError> {
    match s {
        "leader" => Ok(GuildRank::Leader),
        "vice_leader" => Ok(GuildRank::ViceLeader),
        "elder" => Ok(GuildRank::WarCaptain),
        "member" => Ok(GuildRank::Member),
        other => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown guild rank '{other}'"),
        )),
    }
}

pub const fn rank_level(rank: GuildRank) -> u8 {
    match rank {
        GuildRank::Leader => 4,
        GuildRank::ViceLeader => 3,
        GuildRank::WarCaptain => 2,
        GuildRank::Member => 1,
    }
}

pub const fn can_manage_members(rank: GuildRank) -> bool {
    matches!(rank, GuildRank::Leader | GuildRank::ViceLeader)
}

pub const fn can_signup_war_or_rally(rank: GuildRank) -> bool {
    matches!(
        rank,
        GuildRank::Leader | GuildRank::ViceLeader | GuildRank::WarCaptain
    )
}

#[derive(Default)]
struct GuildRuntimeState {
    /// `guild_id -> pending applicant char_ids`
    applications: HashMap<u64, HashSet<u64>>,
    /// `char_id -> unix_ms until which joining/creating a guild is blocked (24h leave cooldown)`
    leave_cooldown_until: HashMap<u64, i64>,
}

/// Thread-safe authoritative guild management, permission & real-time broadcast service.
pub struct GuildManager {
    war_lock_active: AtomicBool,
    override_now_ms: AtomicI64,
    state: Mutex<GuildRuntimeState>,
}

impl Default for GuildManager {
    fn default() -> Self {
        Self::new()
    }
}

impl GuildManager {
    pub fn new() -> Self {
        Self {
            war_lock_active: AtomicBool::new(false),
            override_now_ms: AtomicI64::new(-1),
            state: Mutex::new(GuildRuntimeState::default()),
        }
    }

    pub fn set_war_lock(&self, locked: bool) {
        self.war_lock_active.store(locked, Ordering::Relaxed);
    }

    pub fn is_war_locked(&self) -> bool {
        self.war_lock_active.load(Ordering::Relaxed)
    }

    pub fn set_override_now_ms(&self, now_ms: Option<i64>) {
        self.override_now_ms
            .store(now_ms.unwrap_or(-1), Ordering::Relaxed);
    }

    pub fn current_now_ms(&self) -> i64 {
        let ov = self.override_now_ms.load(Ordering::Relaxed);
        if ov >= 0 {
            ov
        } else {
            now_unix_ms()
        }
    }

    fn check_cooldown(&self, char_id: u64, now_ms: i64) -> Result<(), DbError> {
        let st = self.state.lock().unwrap();
        if let Some(&until) = st.leave_cooldown_until.get(&char_id) {
            if now_ms < until {
                return Err(DbError::rejected(
                    GameErrorCode::GuildActionBlockedDuringWar,
                    "退帮冷却期（24小时）内暂不可创建或加入新帮派",
                ));
            }
        }
        Ok(())
    }

    /// Create a brand-new guild with unique name, deducting `20,000` silver and appointing creator as Leader.
    pub fn create_guild(
        &self,
        db: &Database,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        name: &str,
    ) -> Result<GuildInfoView, DbError> {
        let name = name.trim();
        if name.chars().count() < 2 || name.chars().count() > 16 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "帮派名称长度需在 2~16 字之间",
            ));
        }
        if self.is_war_locked() {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮战期间禁止创建帮派",
            ));
        }
        let now = self.current_now_ms();
        self.check_cooldown(char_id, now)?;

        let guild_id = db.with_immediate_tx(|tx| {
            let existing_gid: Option<i64> = tx
                .query_row(
                    "SELECT guild_id FROM characters WHERE char_id = ?1",
                    [char_id as i64],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if existing_gid.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::AlreadyInGuild,
                    "角色已加入帮派，请先退帮",
                ));
            }

            let name_taken: i64 = tx.query_row(
                "SELECT COUNT(1) FROM guilds WHERE name = ?1",
                [name],
                |r| r.get(0),
            )?;
            if name_taken > 0 {
                return Err(DbError::rejected(
                    GameErrorCode::GuildNameTaken,
                    format!("帮派名「{name}」已被占用"),
                ));
            }

            let debited = tx.execute(
                "UPDATE characters SET silver = silver - ?1, version = version + 1
                 WHERE char_id = ?2 AND silver >= ?1",
                params![GUILD_CREATE_COST_SILVER, char_id as i64],
            )?;
            if debited != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::InsufficientCurrency,
                    format!("创建帮派需要 {GUILD_CREATE_COST_SILVER} 银两"),
                ));
            }

            tx.execute(
                "INSERT INTO guilds (name, leader_char_id, notice, treasury_silver, war_points, version, created_at)
                 VALUES (?1, ?2, '欢迎加入仙盟，备战帮战争夺领地！', 0, 0, 1, ?3)",
                params![name, char_id as i64, now],
            )?;
            let gid = tx.last_insert_rowid() as u64;

            tx.execute(
                "INSERT INTO guild_members (guild_id, char_id, rank, joined_at)
                 VALUES (?1, ?2, 'leader', ?3)",
                params![gid as i64, char_id as i64, now],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = ?1, version = version + 1 WHERE char_id = ?2",
                params![gid as i64, char_id as i64],
            )?;
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
                 VALUES ('guild_created', ?1, ?2, ?3, ?4)",
                params![char_id as i64, gid as i64, format!(r#"{{"name":"{name}"}}"#), now],
            )?;
            Ok(gid)
        })?;

        world.update_entity_flags(char_id, None, None, Some((Some(guild_id), Some(name.to_string()))));
        Self::build_guild_view(db, sessions, guild_id)
    }

    /// Submit a membership application to `guild_id`.
    pub fn apply_to_guild(
        &self,
        db: &Database,
        char_id: u64,
        guild_id: u64,
    ) -> Result<(), DbError> {
        if self.is_war_locked() {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮战期间禁止申请入帮",
            ));
        }
        let now = self.current_now_ms();
        self.check_cooldown(char_id, now)?;

        db.with_conn(|conn| {
            let exists: i64 = conn.query_row(
                "SELECT COUNT(1) FROM guilds WHERE guild_id = ?1",
                [guild_id as i64],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Err(DbError::rejected(
                    GameErrorCode::GuildNotFound,
                    "目标帮派不存在",
                ));
            }
            let current_gid: Option<i64> = conn
                .query_row(
                    "SELECT guild_id FROM characters WHERE char_id = ?1",
                    [char_id as i64],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if current_gid.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::AlreadyInGuild,
                    "你已经加入帮派",
                ));
            }
            Ok(())
        })?;

        self.state
            .lock()
            .unwrap()
            .applications
            .entry(guild_id)
            .or_default()
            .insert(char_id);
        Ok(())
    }

    /// Approve a pending applicant (`Leader | ViceLeader` only!).
    pub fn approve_application(
        &self,
        db: &Database,
        world: &WorldManager,
        sessions: &SessionManager,
        approver_char_id: u64,
        applicant_char_id: u64,
    ) -> Result<GuildInfoView, DbError> {
        if self.is_war_locked() {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮战期间禁止审批入帮",
            ));
        }
        let now = self.current_now_ms();
        self.check_cooldown(applicant_char_id, now)?;

        let (guild_id, approver_rank) = Self::get_member_guild_and_rank(db, approver_char_id)?;
        if !can_manage_members(approver_rank) {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅帮主或副帮主可审批成员加入",
            ));
        }

        // Verify pending application exists
        {
            let st = self.state.lock().unwrap();
            let has_app = st
                .applications
                .get(&guild_id)
                .is_some_and(|set| set.contains(&applicant_char_id));
            if !has_app {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "该角色未向本帮提交入帮申请",
                ));
            }
        }

        let guild_name: String = db.with_immediate_tx(|tx| {
            let member_cnt: i64 = tx.query_row(
                "SELECT COUNT(1) FROM guild_members WHERE guild_id = ?1",
                [guild_id as i64],
                |r| r.get(0),
            )?;
            if member_cnt as usize >= GUILD_MAX_MEMBERS {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "帮派成员已满",
                ));
            }
            let cur_gid: Option<i64> = tx
                .query_row(
                    "SELECT guild_id FROM characters WHERE char_id = ?1",
                    [applicant_char_id as i64],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if cur_gid.is_some() {
                return Err(DbError::rejected(
                    GameErrorCode::AlreadyInGuild,
                    "申请人已加入其他帮派",
                ));
            }
            tx.execute(
                "INSERT INTO guild_members (guild_id, char_id, rank, joined_at)
                 VALUES (?1, ?2, 'member', ?3)",
                params![guild_id as i64, applicant_char_id as i64, now],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = ?1, version = version + 1 WHERE char_id = ?2",
                params![guild_id as i64, applicant_char_id as i64],
            )?;
            let gname: String = tx.query_row(
                "SELECT name FROM guilds WHERE guild_id = ?1",
                [guild_id as i64],
                |r| r.get(0),
            )?;
            Ok(gname)
        })?;

        // Remove applicant from all pending queues
        {
            let mut st = self.state.lock().unwrap();
            for set in st.applications.values_mut() {
                set.remove(&applicant_char_id);
            }
        }

        world.update_entity_flags(
            applicant_char_id,
            None,
            None,
            Some((Some(guild_id), Some(guild_name))),
        );
        Self::build_guild_view(db, sessions, guild_id)
    }

    /// Kick a lower-ranked member (`Leader | ViceLeader`, strict hierarchy `actor > target`).
    pub fn kick_member(
        &self,
        db: &Database,
        world: &WorldManager,
        sessions: &SessionManager,
        actor_char_id: u64,
        target_char_id: u64,
    ) -> Result<GuildInfoView, DbError> {
        if self.is_war_locked() {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮战期间禁止踢出成员",
            ));
        }
        if actor_char_id == target_char_id {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "不可踢出自己，请使用退帮功能",
            ));
        }
        let (actor_gid, actor_rank) = Self::get_member_guild_and_rank(db, actor_char_id)?;
        let (target_gid, target_rank) = Self::get_member_guild_and_rank(db, target_char_id)?;
        if actor_gid != target_gid {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "目标不在本帮派中",
            ));
        }
        if !can_manage_members(actor_rank) || rank_level(actor_rank) <= rank_level(target_rank) {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "权限不足，无法踢出同级或更高级成员",
            ));
        }

        let now = self.current_now_ms();
        db.with_immediate_tx(|tx| {
            tx.execute(
                "DELETE FROM guild_members WHERE guild_id = ?1 AND char_id = ?2",
                params![actor_gid as i64, target_char_id as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = NULL, version = version + 1 WHERE char_id = ?1",
                [target_char_id as i64],
            )?;
            Ok(())
        })?;

        self.state
            .lock()
            .unwrap()
            .leave_cooldown_until
            .insert(target_char_id, now + GUILD_LEAVE_COOLDOWN_MS);
        world.update_entity_flags(target_char_id, None, None, Some((None, None)));
        Self::build_guild_view(db, sessions, actor_gid)
    }

    /// Appoint rank (`Leader` only!). Passing `GuildRank::Leader` transfers leadership atomically!
    pub fn set_member_rank(
        &self,
        db: &Database,
        sessions: &SessionManager,
        actor_char_id: u64,
        target_char_id: u64,
        new_rank: GuildRank,
    ) -> Result<GuildInfoView, DbError> {
        let (actor_gid, actor_rank) = Self::get_member_guild_and_rank(db, actor_char_id)?;
        if actor_rank != GuildRank::Leader {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅帮主可任命职位或禅让帮主",
            ));
        }
        let (target_gid, _) = Self::get_member_guild_and_rank(db, target_char_id)?;
        if actor_gid != target_gid {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "目标不在本帮派中",
            ));
        }
        if actor_char_id == target_char_id {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "无法对自己变更职位",
            ));
        }

        db.with_immediate_tx(|tx| {
            if new_rank == GuildRank::Leader {
                // Atomic leadership transfer (禅让): old Leader -> ViceLeader, target -> Leader
                tx.execute(
                    "UPDATE guild_members SET rank = 'vice_leader' WHERE guild_id = ?1 AND char_id = ?2",
                    params![actor_gid as i64, actor_char_id as i64],
                )?;
                tx.execute(
                    "UPDATE guild_members SET rank = 'leader' WHERE guild_id = ?1 AND char_id = ?2",
                    params![actor_gid as i64, target_char_id as i64],
                )?;
                tx.execute(
                    "UPDATE guilds SET leader_char_id = ?1, version = version + 1 WHERE guild_id = ?2",
                    params![target_char_id as i64, actor_gid as i64],
                )?;
            } else {
                tx.execute(
                    "UPDATE guild_members SET rank = ?1 WHERE guild_id = ?2 AND char_id = ?3",
                    params![guild_rank_to_db(new_rank), actor_gid as i64, target_char_id as i64],
                )?;
            }
            Ok(())
        })?;

        Self::build_guild_view(db, sessions, actor_gid)
    }

    /// Update guild hall notice (`Leader | ViceLeader` only!).
    pub fn set_notice(
        &self,
        db: &Database,
        sessions: &SessionManager,
        actor_char_id: u64,
        notice: &str,
    ) -> Result<GuildInfoView, DbError> {
        let (gid, rank) = Self::get_member_guild_and_rank(db, actor_char_id)?;
        if !can_manage_members(rank) {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅帮主或副帮主可修改帮派公告",
            ));
        }
        if notice.chars().count() > 200 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "公告长度不能超过 200 字",
            ));
        }
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE guilds SET notice = ?1, version = version + 1 WHERE guild_id = ?2",
                params![notice, gid as i64],
            )?;
            Ok(())
        })?;
        Self::build_guild_view(db, sessions, gid)
    }

    /// Leave current guild (triggers 24h anti-hopping cooldown; blocked during war!).
    pub fn leave_guild(
        &self,
        db: &Database,
        world: &WorldManager,
        char_id: u64,
    ) -> Result<(), DbError> {
        if self.is_war_locked() {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮战期间禁止退出帮派",
            ));
        }
        let (gid, rank) = Self::get_member_guild_and_rank(db, char_id)?;
        if rank == GuildRank::Leader {
            let member_cnt: i64 = db.with_conn(|conn| {
                Ok(conn.query_row(
                    "SELECT COUNT(1) FROM guild_members WHERE guild_id = ?1",
                    [gid as i64],
                    |r| r.get(0),
                )?)
            })?;
            if member_cnt > 1 {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "帮主退帮前请先禅让给其他成员，或先遣散成员再解散帮派",
                ));
            }
            return self.disband_guild(db, world, char_id);
        }

        let now = self.current_now_ms();
        db.with_immediate_tx(|tx| {
            tx.execute(
                "DELETE FROM guild_members WHERE guild_id = ?1 AND char_id = ?2",
                params![gid as i64, char_id as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = NULL, version = version + 1 WHERE char_id = ?1",
                [char_id as i64],
            )?;
            Ok(())
        })?;

        self.state
            .lock()
            .unwrap()
            .leave_cooldown_until
            .insert(char_id, now + GUILD_LEAVE_COOLDOWN_MS);
        world.update_entity_flags(char_id, None, None, Some((None, None)));
        Ok(())
    }

    /// Disband guild (`Leader` only; strictly forbidden during guild war OR while owning ANY territory!).
    pub fn disband_guild(
        &self,
        db: &Database,
        world: &WorldManager,
        leader_char_id: u64,
    ) -> Result<(), DbError> {
        if self.is_war_locked() {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮战报名或进行期间禁止解散帮派",
            ));
        }
        let (gid, rank) = Self::get_member_guild_and_rank(db, leader_char_id)?;
        if rank != GuildRank::Leader {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅帮主可解散帮派",
            ));
        }

        let owned_maps: i64 = db.with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(1) FROM map_territories WHERE owner_guild_id = ?1",
                [gid as i64],
                |r| r.get(0),
            )?)
        })?;
        if owned_maps > 0 {
            return Err(DbError::rejected(
                GameErrorCode::GuildActionBlockedDuringWar,
                "帮派当前拥有 PVP 领地，领地归属期间禁止解散帮派",
            ));
        }

        let member_ids = Self::list_member_ids(db, gid)?;
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE characters SET guild_id = NULL, version = version + 1 WHERE guild_id = ?1",
                [gid as i64],
            )?;
            tx.execute(
                "DELETE FROM guild_members WHERE guild_id = ?1",
                [gid as i64],
            )?;
            tx.execute("DELETE FROM guilds WHERE guild_id = ?1", [gid as i64])?;
            Ok(())
        })?;

        self.state.lock().unwrap().applications.remove(&gid);
        for mid in member_ids {
            world.update_entity_flags(mid, None, None, Some((None, None)));
        }
        Ok(())
    }

    /// Broadcast real-time chat message to ALL online members of sender's guild!
    pub fn broadcast_chat(
        &self,
        db: &Database,
        sessions: &SessionManager,
        sender_char_id: u64,
        message: &str,
    ) -> Result<usize, DbError> {
        let message = message.trim();
        if message.is_empty() || message.chars().count() > 200 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "帮派消息长度需在 1~200 字之间",
            ));
        }
        let (gid, _) = Self::get_member_guild_and_rank(db, sender_char_id)?;
        let sender_name = db
            .get_character(sender_char_id as i64)?
            .map(|c| c.name)
            .unwrap_or_else(|| format!("修士{sender_char_id}"));
        let members = Self::list_member_ids(db, gid)?;

        let msg = ServerMsg::GuildChatBroadcast {
            sender_char_id,
            sender_name,
            message: message.to_string(),
        };
        let mut delivered = 0usize;
        for cid in members {
            if sessions.send_to_char(cid, msg.clone()) {
                delivered += 1;
            }
        }
        Ok(delivered)
    }

    /// One-click squad rally call (`Leader | ViceLeader | WarCaptain` only!):
    /// broadcasts both guild channel message AND `AgentAlert::GuildPing` wakeup event!
    pub fn rally_members(
        &self,
        db: &Database,
        sessions: &SessionManager,
        caller_char_id: u64,
        target_map_id: &str,
        note: &str,
    ) -> Result<usize, DbError> {
        let (gid, rank) = Self::get_member_guild_and_rank(db, caller_char_id)?;
        if !can_signup_war_or_rally(rank) {
            return Err(DbError::rejected(
                GameErrorCode::GuildPermissionDenied,
                "仅帮主、副帮主或战堂堂主可发起帮派集结令",
            ));
        }
        let caller_name = db
            .get_character(caller_char_id as i64)?
            .map(|c| c.name)
            .unwrap_or_else(|| format!("修士{caller_char_id}"));
        let summary = format!("【帮派集结令】{caller_name} 呼叫前往 {target_map_id} 集结：{note}");
        let members = Self::list_member_ids(db, gid)?;

        let chat = ServerMsg::GuildChatBroadcast {
            sender_char_id: caller_char_id,
            sender_name: caller_name,
            message: summary.clone(),
        };
        let ping = ServerMsg::AgentAlert {
            kind: AgentEventKind::GuildPing,
            summary,
            detail_json: format!(
                r#"{{"guild_id":{},"target_map_id":"{}","caller_char_id":{}}}"#,
                gid, target_map_id, caller_char_id
            ),
        };
        let mut delivered = 0usize;
        for cid in members {
            if sessions.send_to_char(cid, chat.clone()) {
                let _ = sessions.send_to_char(cid, ping.clone());
                delivered += 1;
            }
        }
        Ok(delivered)
    }

    pub fn get_member_guild_and_rank(
        db: &Database,
        char_id: u64,
    ) -> Result<(u64, GuildRank), DbError> {
        let row: Option<(i64, String)> = db.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT guild_id, rank FROM guild_members WHERE char_id = ?1",
                    [char_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?)
        })?;
        let Some((gid, rank_str)) = row else {
            return Err(DbError::rejected(
                GameErrorCode::GuildNotFound,
                "你尚未加入任何帮派",
            ));
        };
        Ok((gid as u64, parse_guild_rank(&rank_str)?))
    }

    pub fn list_member_ids(db: &Database, guild_id: u64) -> Result<Vec<u64>, DbError> {
        db.with_conn(|conn| {
            let mut stmt =
                conn.prepare("SELECT char_id FROM guild_members WHERE guild_id = ?1")?;
            let ids = stmt
                .query_map([guild_id as i64], |r| Ok(r.get::<_, i64>(0)? as u64))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ids)
        })
    }

    pub fn build_guild_view(
        db: &Database,
        sessions: &SessionManager,
        guild_id: u64,
    ) -> Result<GuildInfoView, DbError> {
        db.with_conn(|conn| {
            let (name, notice): (String, String) = conn
                .query_row(
                    "SELECT name, notice FROM guilds WHERE guild_id = ?1",
                    [guild_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| {
                    DbError::rejected(GameErrorCode::GuildNotFound, "帮派不存在")
                })?;

            let mut map_stmt = conn.prepare(
                "SELECT map_id FROM map_territories WHERE owner_guild_id = ?1 ORDER BY map_id ASC",
            )?;
            let owned_maps: Vec<String> = map_stmt
                .query_map([guild_id as i64], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;

            let mut mem_stmt = conn.prepare(
                "SELECT m.char_id, c.name, c.class_id, m.rank
                 FROM guild_members m
                 JOIN characters c ON c.char_id = m.char_id
                 WHERE m.guild_id = ?1
                 ORDER BY m.joined_at ASC",
            )?;
            let raw_members = mem_stmt
                .query_map([guild_id as i64], |r| {
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;

            let mut members = Vec::with_capacity(raw_members.len());
            for (cid, cname, cls_str, rank_str) in raw_members {
                members.push(GuildMemberView {
                    char_id: cid,
                    name: cname,
                    class_id: parse_class_id(&cls_str)?,
                    rank: parse_guild_rank(&rank_str)?,
                    online: sessions.is_char_online(cid),
                    war_merit: 0,
                });
            }

            Ok(GuildInfoView {
                guild_id,
                name,
                notice,
                owned_maps,
                members,
            })
        })
    }
}
