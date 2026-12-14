//! Authoritative `SessionManager`: duplicate-login kick, session-token reconnect with
//! full active battle snapshot replay, heartbeat tracking, and token-bucket rate limiting.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rand::rngs::OsRng;
use rand::TryRngCore;
use shared_proto::{AgentEventKind, BattleSnapshot, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

/// Generate a cryptographically unpredictable 256-bit session token (`tok_<64 hex chars>`).
/// Never embeds account_id, session_id, or deterministic counters.
pub fn generate_csprng_session_token() -> String {
    let mut raw = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut raw)
        .expect("OS CSPRNG must be available for session token generation");
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(4 + 64);
    out.push_str("tok_");
    for &b in &raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Commands routed to an active connection writer task.
#[derive(Debug, Clone)]
pub enum OutboundCommand {
    Send(ServerMsg),
    KickAndClose(ServerMsg),
}

/// Token-bucket per-connection rate limiter.
#[derive(Debug, Clone)]
pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    refill_per_sec: f64,
    last_refill: Instant,
}

impl TokenBucket {
    pub fn new(capacity: f64, refill_per_sec: f64) -> Self {
        Self {
            capacity,
            tokens: capacity,
            refill_per_sec,
            last_refill: Instant::now(),
        }
    }

    pub fn try_consume(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        self.last_refill = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub session_id: u64,
    pub account_id: u64,
    pub username: String,
    pub token: String,
    pub char_id: Option<u64>,
    pub active_battle: Option<BattleSnapshot>,
    pub outbound: Option<mpsc::Sender<OutboundCommand>>,
    pub last_seen: Instant,
    pub detached_at: Option<Instant>,
}

/// Thread-safe registry managing all online and detached-grace sessions.
pub struct SessionManager {
    next_session_id: AtomicU64,
    reconnect_grace: Duration,
    rotate_token_on_resume: bool,
    inner: Mutex<SessionState>,
}

#[derive(Default)]
struct SessionState {
    by_session: HashMap<u64, SessionRecord>,
    by_token: HashMap<String, u64>,
    by_account: HashMap<u64, u64>,
    life_event_subscribers: HashSet<u64>,
    guide_event_subscribers: HashSet<u64>,
    agent_event_subscribers: HashMap<u64, Vec<AgentEventKind>>,
}

impl SessionManager {
    pub fn new(reconnect_grace: Duration) -> Self {
        Self::new_with_policy(reconnect_grace, false)
    }

    pub fn new_with_policy(reconnect_grace: Duration, rotate_token_on_resume: bool) -> Self {
        Self {
            next_session_id: AtomicU64::new(1),
            reconnect_grace,
            rotate_token_on_resume,
            inner: Mutex::new(SessionState::default()),
        }
    }

    /// Authenticate a connection for `account_id`:
    /// - If `account_id` already has an active connection, sends `DuplicateLogin` kick to old socket!
    /// - Preserves any detached `char_id` & `active_battle` if re-logging in cleanly.
    /// - Issues a fresh 256-bit OS CSPRNG unpredictable session token for future `ResumeSession`.
    pub fn bind_login(
        &self,
        account_id: u64,
        username: String,
        char_id: Option<u64>,
        outbound: mpsc::Sender<OutboundCommand>,
    ) -> (u64, String, Option<BattleSnapshot>) {
        let new_id = self.next_session_id.fetch_add(1, Ordering::Relaxed);
        let token = generate_csprng_session_token();
        let now = Instant::now();

        let mut old_sender_to_kick: Option<mpsc::Sender<OutboundCommand>> = None;
        let mut preserved_battle: Option<BattleSnapshot> = None;

        {
            let mut st = self.inner.lock().unwrap();
            if let Some(prev_sid) = st.by_account.remove(&account_id) {
                if let Some(prev) = st.by_session.remove(&prev_sid) {
                    st.by_token.remove(&prev.token);
                    preserved_battle = prev.active_battle;
                    // Never kick the same WebSocket connection when it re-authenticates cleanly.
                    old_sender_to_kick = prev.outbound.filter(|tx| !tx.same_channel(&outbound));
                }
            }

            let rec = SessionRecord {
                session_id: new_id,
                account_id,
                username,
                token: token.clone(),
                char_id,
                active_battle: preserved_battle.clone(),
                outbound: Some(outbound),
                last_seen: now,
                detached_at: None,
            };
            st.by_session.insert(new_id, rec);
            st.by_token.insert(token.clone(), new_id);
            st.by_account.insert(account_id, new_id);
        }

        // Kick old connection outside mutex to avoid deadlock
        if let Some(old_tx) = old_sender_to_kick {
            let _ = old_tx.try_send(OutboundCommand::KickAndClose(ServerMsg::Error {
                code: GameErrorCode::DuplicateLogin,
                message: "账号已在别处登录，当前连接已下线".into(),
            }));
        }

        (new_id, token, preserved_battle)
    }

    /// Re-attach a freshly opened connection using an existing session `token` within grace window.
    /// Returns `(session_id, account_id, char_id, active_battle_snapshot, active_token)` for seamless replay!
    /// When `rotate_token_on_resume` is enabled, invalidates the old token and issues a fresh 256-bit CSPRNG token.
    #[allow(clippy::type_complexity)]
    pub fn resume_session(
        &self,
        token: &str,
        new_outbound: mpsc::Sender<OutboundCommand>,
    ) -> Result<(u64, u64, Option<u64>, Option<BattleSnapshot>, String), GameErrorCode> {
        let old_sender_to_kick;
        let result = {
            let mut st = self.inner.lock().unwrap();
            let Some(&sid) = st.by_token.get(token) else {
                return Err(GameErrorCode::InvalidToken);
            };
            let Some(rec) = st.by_session.get_mut(&sid) else {
                return Err(GameErrorCode::InvalidToken);
            };
            if let Some(detached) = rec.detached_at {
                if detached.elapsed() > self.reconnect_grace {
                    let tok = rec.token.clone();
                    let acc = rec.account_id;
                    st.by_token.remove(&tok);
                    st.by_account.remove(&acc);
                    st.by_session.remove(&sid);
                    return Err(GameErrorCode::InvalidToken);
                }
            }
            old_sender_to_kick = rec
                .outbound
                .replace(new_outbound.clone())
                .filter(|tx| !tx.same_channel(&new_outbound));
            rec.detached_at = None;
            rec.last_seen = Instant::now();

            let active_token = if self.rotate_token_on_resume {
                let fresh = generate_csprng_session_token();
                rec.token = fresh.clone();
                fresh
            } else {
                rec.token.clone()
            };
            let tuple = (sid, rec.account_id, rec.char_id, rec.active_battle.clone(), active_token.clone());
            if self.rotate_token_on_resume {
                st.by_token.remove(token);
                st.by_token.insert(active_token, sid);
            }
            tuple
        };

        if let Some(old_tx) = old_sender_to_kick {
            let _ = old_tx.try_send(OutboundCommand::KickAndClose(ServerMsg::Error {
                code: GameErrorCode::DuplicateLogin,
                message: "会话已在其他连接恢复".into(),
            }));
        }
        Ok(result)
    }

    /// Mark connection disconnected while preserving session token + active battle during grace period.
    pub fn detach_session(&self, session_id: u64) {
        let mut st = self.inner.lock().unwrap();
        if let Some(rec) = st.by_session.get_mut(&session_id) {
            rec.outbound = None;
            rec.detached_at = Some(Instant::now());
        }
    }

    /// Detach ONLY if `current_tx` is still the active outbound channel for `session_id`
    /// (prevents a closing connection from clobbering a freshly resumed session's outbound channel).
    pub fn detach_session_if_current(
        &self,
        session_id: u64,
        current_tx: &mpsc::Sender<OutboundCommand>,
    ) -> bool {
        let mut st = self.inner.lock().unwrap();
        if let Some(rec) = st.by_session.get_mut(&session_id) {
            if rec
                .outbound
                .as_ref()
                .is_some_and(|tx| tx.same_channel(current_tx))
            {
                rec.outbound = None;
                rec.detached_at = Some(Instant::now());
                return true;
            }
        }
        false
    }

    /// Explicitly sign out and remove `session_id` ONLY if `current_tx` still owns its active
    /// outbound channel (used when a connection switches accounts cleanly on the same WebSocket).
    pub fn sign_out_session_if_current(
        &self,
        session_id: u64,
        current_tx: &mpsc::Sender<OutboundCommand>,
    ) -> Option<(u64, Option<u64>)> {
        let mut st = self.inner.lock().unwrap();
        let owns_channel = st
            .by_session
            .get(&session_id)
            .and_then(|rec| rec.outbound.as_ref())
            .is_some_and(|tx| tx.same_channel(current_tx));
        if !owns_channel {
            return None;
        }
        let rec = st.by_session.remove(&session_id)?;
        st.by_token.remove(&rec.token);
        if st.by_account.get(&rec.account_id) == Some(&session_id) {
            st.by_account.remove(&rec.account_id);
        }
        Some((rec.account_id, rec.char_id))
    }

    /// Attach or update a player's active battle snapshot so disconnect-reconnect replays it immediately.
    pub fn set_active_battle(&self, session_id: u64, snapshot: Option<BattleSnapshot>) {
        let mut st = self.inner.lock().unwrap();
        if let Some(rec) = st.by_session.get_mut(&session_id) {
            rec.active_battle = snapshot;
        }
    }

    /// Attach or clear active battle snapshot by `char_id`.
    pub fn set_active_battle_by_char(&self, char_id: u64, snapshot: Option<BattleSnapshot>) {
        let mut st = self.inner.lock().unwrap();
        for rec in st.by_session.values_mut() {
            if rec.char_id == Some(char_id) {
                rec.active_battle = snapshot.clone();
            }
        }
    }

    /// Send an outbound `ServerMsg` directly to an online character's active session (works in maps,
    /// menus, or battles — ideal for guild chat, rally pings, and guild-war notifications).
    pub fn send_to_char(&self, char_id: u64, msg: ServerMsg) -> bool {
        let tx = {
            let st = self.inner.lock().unwrap();
            st.by_session
                .values()
                .find(|rec| rec.char_id == Some(char_id))
                .and_then(|rec| rec.outbound.clone())
        };
        if let Some(sender) = tx {
            sender.try_send(OutboundCommand::Send(msg)).is_ok()
        } else {
            false
        }
    }

    pub fn is_char_online(&self, char_id: u64) -> bool {
        let st = self.inner.lock().unwrap();
        st.by_session
            .values()
            .any(|rec| rec.char_id == Some(char_id) && rec.outbound.is_some())
    }

    /// Bind a newly created `char_id` to an active session so reconnects and in-session commands see it.
    pub fn set_char_id(&self, session_id: u64, char_id: u64) {
        let mut st = self.inner.lock().unwrap();
        if let Some(rec) = st.by_session.get_mut(&session_id) {
            rec.char_id = Some(char_id);
        }
    }

    /// Query `(account_id, char_id)` for an authenticated session.
    pub fn get_session_identity(&self, session_id: u64) -> Option<(u64, Option<u64>)> {
        let st = self.inner.lock().unwrap();
        st.by_session
            .get(&session_id)
            .map(|rec| (rec.account_id, rec.char_id))
    }

    /// Mark `char_id` as aware of XianLife real-time events (`VigorChanged` / `ProfileSnapshot`).
    pub fn enable_life_events_for_char(&self, char_id: u64) {
        self.inner.lock().unwrap().life_event_subscribers.insert(char_id);
    }

    /// Returns `true` when `char_id`'s client has opted into XianLife real-time event frames.
    pub fn is_life_events_enabled(&self, char_id: u64) -> bool {
        self.inner.lock().unwrap().life_event_subscribers.contains(&char_id)
    }

    /// Mark `char_id` as aware of XianGuide real-time progression frames.
    pub fn enable_guide_events_for_char(&self, char_id: u64) {
        self.inner.lock().unwrap().guide_event_subscribers.insert(char_id);
    }

    /// Returns `true` when `char_id` opted into XianGuide real-time frames.
    pub fn is_guide_events_enabled(&self, char_id: u64) -> bool {
        self.inner.lock().unwrap().guide_event_subscribers.contains(&char_id)
    }

    /// Register `AgentEventKind` wakeup subscriptions for `char_id`.
    pub fn subscribe_agent_events(&self, char_id: u64, kinds: &[AgentEventKind]) {
        let mut st = self.inner.lock().unwrap();
        let entry = st.agent_event_subscribers.entry(char_id).or_default();
        for k in kinds {
            if !entry.contains(k) {
                entry.push(k.clone());
            }
        }
    }

    /// Broadcast an `AgentAlert` to every online character subscribed to `kind`.
    pub fn broadcast_agent_alert_to_subscribers(
        &self,
        kind: AgentEventKind,
        msg: ServerMsg,
    ) -> usize {
        let targets: Vec<mpsc::Sender<OutboundCommand>> = {
            let st = self.inner.lock().unwrap();
            let sub_cids: Vec<u64> = st
                .agent_event_subscribers
                .iter()
                .filter_map(|(&cid, kinds)| kinds.contains(&kind).then_some(cid))
                .collect();
            st.by_session
                .values()
                .filter(|r| {
                    r.detached_at.is_none()
                        && r.char_id.is_some_and(|cid| sub_cids.contains(&cid))
                })
                .filter_map(|r| r.outbound.clone())
                .collect()
        };
        let mut sent = 0usize;
        for tx in targets {
            if tx.try_send(OutboundCommand::Send(msg.clone())).is_ok() {
                sent += 1;
            }
        }
        sent
    }

    /// Look up online `account_id` associated with `char_id` for anti-cheat risk attribution.
    pub fn find_account_id_by_char(&self, char_id: u64) -> Option<u64> {
        let st = self.inner.lock().unwrap();
        st.by_session
            .values()
            .find(|r| r.char_id == Some(char_id))
            .map(|r| r.account_id)
    }

    pub fn touch_heartbeat(&self, session_id: u64) {
        let mut st = self.inner.lock().unwrap();
        if let Some(rec) = st.by_session.get_mut(&session_id) {
            rec.last_seen = Instant::now();
        }
    }

    pub fn online_count(&self) -> usize {
        let st = self.inner.lock().unwrap();
        st.by_session
            .values()
            .filter(|r| r.outbound.is_some())
            .count()
    }

    pub fn total_sessions(&self) -> usize {
        self.inner.lock().unwrap().by_session.len()
    }

    /// Purge detached sessions whose grace window has expired.
    pub fn sweep_expired(&self) -> usize {
        let mut st = self.inner.lock().unwrap();
        let expired_ids: Vec<u64> = st
            .by_session
            .values()
            .filter(|r| {
                r.detached_at
                    .is_some_and(|t| t.elapsed() > self.reconnect_grace)
            })
            .map(|r| r.session_id)
            .collect();
        for sid in &expired_ids {
            if let Some(rec) = st.by_session.remove(sid) {
                st.by_token.remove(&rec.token);
                if st.by_account.get(&rec.account_id) == Some(sid) {
                    st.by_account.remove(&rec.account_id);
                }
            }
        }
        expired_ids.len()
    }
}
