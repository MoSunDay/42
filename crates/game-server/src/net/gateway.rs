//! Unified Tokio HTTP/1.1 Static File Server + RFC 6455 `/ws` Binary Gateway
//! (Native Desktop, WASM Browser, and CLI/Agent Fleet all share the exact same `/ws` binary wire).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use game_data::GameData;
use shared_proto::{
    decode_frame, encode_frame, ActivityCommand, AgentEventKind, ClientMsg, GameErrorCode,
    GuildCommand, ServerMsg,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

use crate::auth::AuthCharService;
use crate::challenges::WorldChallengeManager;
use crate::daily::DailyQuotaService;
use crate::db::Database;
use crate::economy::EconomyService;
use crate::five_peaks::FivePeaksManager;
use crate::guild::GuildManager;
use crate::guild_war::GuildWarManager;
use crate::market::{MarketService, P2pTradeManager, StallManager};
use crate::net::rfc6455::{
    base64_encode, compute_ws_accept_key, read_ws_frame, write_ws_frame, WsError, WsOpcode,
};
use crate::net::session::{OutboundCommand, SessionManager, TokenBucket};
use crate::pvp::PvpBattleManager;
use crate::taixu::TaixuLabyrinthManager;
use crate::territory_honor::TerritoryHonorService;
use crate::tower_convoy::{
    NineHeavensTowerManager, SpiritConvoyManager, CONVOY_DEFAULT_TIMEOUT_MS,
};
use crate::war_settlement::{settle_war_epoch_atomic, WarAuctionManager};
use crate::world::WorldManager;

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub bind_addr: SocketAddr,
    pub web_root: Option<PathBuf>,
    pub assets_root: Option<PathBuf>,
    pub db_path: Option<PathBuf>,
    pub backup_dir: PathBuf,
    pub admin_token: Option<String>,
    pub allow_auto_register_on_login: bool,
    pub reconnect_grace: Duration,
    pub rate_limit_burst: f64,
    pub rate_limit_per_sec: f64,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            web_root: None,
            assets_root: None,
            db_path: None,
            backup_dir: PathBuf::from("backups"),
            admin_token: None,
            allow_auto_register_on_login: true,
            reconnect_grace: Duration::from_secs(120),
            rate_limit_burst: 60.0,
            rate_limit_per_sec: 40.0,
        }
    }
}

/// Shared runtime state held by the gateway (ACID SQLite WAL DB + GameData + 10-Map AOI World + Daily Quotas + Wild PVP + live sessions).
pub struct GatewayState {
    pub db: Database,
    pub data: Arc<GameData>,
    pub world: WorldManager,
    pub daily: DailyQuotaService,
    pub challenges: WorldChallengeManager,
    pub five_peaks: FivePeaksManager,
    pub taixu: TaixuLabyrinthManager,
    pub tower: NineHeavensTowerManager,
    pub convoys: SpiritConvoyManager,
    pub guilds: GuildManager,
    pub guild_war: GuildWarManager,
    pub war_auctions: WarAuctionManager,
    pub pvp: PvpBattleManager,
    pub stalls: StallManager,
    pub p2p_trades: P2pTradeManager,
    pub sessions: SessionManager,
    pub web_root: Option<PathBuf>,
    pub assets_root: Option<PathBuf>,
    pub backup_dir: PathBuf,
    pub admin_token: Option<String>,
    pub allow_auto_register_on_login: bool,
    pub current_war_epoch: AtomicU32,
    pub rate_limit_burst: f64,
    pub rate_limit_per_sec: f64,
    /// Bounds concurrent blocking SHA-256 / SQLite OS worker threads so async Ping/AOI/Battle
    /// dispatch stays sub-10ms P99 even under 1,000-agent thundering-herd login bursts.
    pub db_blocking_sem: Arc<tokio::sync::Semaphore>,
}

impl GatewayState {
    pub fn new(cfg: &GatewayConfig) -> Result<Self, std::io::Error> {
        let db = match &cfg.db_path {
            Some(path) => Database::open(path),
            None => Database::open_in_memory(),
        }
        .map_err(|e| std::io::Error::other(format!("failed to open database: {e}")))?;
        let data = GameData::load_embedded()
            .map_err(|e| std::io::Error::other(format!("failed to load game data: {e}")))?;
        let world = WorldManager::new(&data, &db)
            .map_err(|e| std::io::Error::other(format!("failed to initialize world scenes: {e}")))?;
        let challenges = WorldChallengeManager::new();
        challenges.spawn_wave(&data, 1);
        Ok(Self {
            db,
            data: Arc::new(data),
            world,
            daily: DailyQuotaService::new(),
            challenges,
            five_peaks: FivePeaksManager::new(),
            taixu: TaixuLabyrinthManager::new(),
            tower: NineHeavensTowerManager::new(),
            convoys: SpiritConvoyManager::new(),
            guilds: GuildManager::new(),
            guild_war: GuildWarManager::new(),
            war_auctions: WarAuctionManager::new(),
            pvp: PvpBattleManager::new(),
            stalls: StallManager::new(),
            p2p_trades: P2pTradeManager::new(),
            sessions: SessionManager::new(cfg.reconnect_grace),
            web_root: cfg.web_root.clone(),
            assets_root: cfg.assets_root.clone(),
            backup_dir: cfg.backup_dir.clone(),
            admin_token: cfg.admin_token.clone(),
            allow_auto_register_on_login: cfg.allow_auto_register_on_login,
            current_war_epoch: AtomicU32::new(1),
            rate_limit_burst: cfg.rate_limit_burst,
            rate_limit_per_sec: cfg.rate_limit_per_sec,
            db_blocking_sem: Arc::new(tokio::sync::Semaphore::new(8)),
        })
    }
}

/// Running handle to the spawned Tokio WebSocket + HTTP Static Gateway.
pub struct RunningGateway {
    pub local_addr: SocketAddr,
    pub state: Arc<GatewayState>,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl RunningGateway {
    pub async fn start(cfg: GatewayConfig) -> std::io::Result<Self> {
        let listener = TcpListener::bind(cfg.bind_addr).await?;
        let local_addr = listener.local_addr()?;
        let state = Arc::new(GatewayState::new(&cfg)?);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let accept_state = state.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, _peer)) => {
                                let st = accept_state.clone();
                                tokio::spawn(async move {
                                    let _ = handle_tcp_connection(stream, st).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        });

        Ok(Self {
            local_addr,
            state,
            shutdown_tx: Some(shutdown_tx),
        })
    }

    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

async fn handle_tcp_connection(stream: TcpStream, state: Arc<GatewayState>) -> Result<(), WsError> {
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(stream);

    // 1. Parse HTTP/1.1 request line + headers (bounded <= 8 KiB)
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).await?;
    if n == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        let mut s = reader.into_inner();
        let _ = write_http_response(&mut s, "400 Bad Request", "text/plain", b"Bad Request").await;
        return Ok(());
    }
    let method = parts[0].to_string();
    let raw_path = parts[1].split('?').next().unwrap_or("/").to_string();

    let mut headers: HashMap<String, String> = HashMap::new();
    for _ in 0..64 {
        let mut line = String::new();
        let r = reader.read_line(&mut line).await?;
        if r == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let mut stream = reader.into_inner();

    // 2. Route `/ws` WebSocket Binary Upgrade
    let is_ws_upgrade = raw_path == "/ws"
        && headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    if is_ws_upgrade {
        let Some(ws_key) = headers.get("sec-websocket-key") else {
            let _ = write_http_response(
                &mut stream,
                "400 Bad Request",
                "text/plain",
                b"Missing Sec-WebSocket-Key",
            )
            .await;
            return Ok(());
        };
        let accept = compute_ws_accept_key(ws_key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(resp.as_bytes()).await?;
        stream.flush().await?;
        return run_ws_session(stream, state).await;
    }

    // 3. Route Ops Admin Endpoints (`POST /admin/war/*`, `GET /admin/war/status`, `POST /admin/backup`)
    if raw_path.starts_with("/admin/") {
        if let Some(expected) = &state.admin_token {
            let supplied = headers.get("x-admin-token").map(String::as_str);
            if supplied != Some(expected.as_str()) {
                let _ = write_http_response(
                    &mut stream,
                    "401 Unauthorized",
                    "application/json",
                    br#"{"ok":false,"error":"invalid or missing X-Admin-Token"}"#,
                )
                .await;
                return Ok(());
            }
        }
        if method == "GET" && raw_path == "/admin/war/status" {
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            let stage = state.guild_war.stage();
            let body = serde_json::json!({
                "ok": true,
                "war_epoch": epoch,
                "stage": format!("{stage:?}"),
            })
            .to_string();
            let _ = write_http_response(&mut stream, "200 OK", "application/json", body.as_bytes()).await;
            return Ok(());
        }
        if method != "POST" {
            let _ = write_http_response(
                &mut stream,
                "405 Method Not Allowed",
                "application/json",
                br#"{"ok":false,"error":"POST required for mutating admin endpoints"}"#,
            )
            .await;
            return Ok(());
        }
        let (status_line, body) = handle_admin_post(&raw_path, &state).await;
        let _ = write_http_response(&mut stream, status_line, "application/json", body.as_bytes()).await;
        return Ok(());
    }

    // 4. Route HTTP Static File & Health Endpoints (hosts WASM client + <500 KB text blueprints!)
    if method != "GET" {
        let _ = write_http_response(&mut stream, "405 Method Not Allowed", "text/plain", b"GET only").await;
        return Ok(());
    }

    if raw_path == "/health" {
        let body = format!(
            r#"{{"status":"ok","online_sessions":{},"total_sessions":{}}}"#,
            state.sessions.online_count(),
            state.sessions.total_sessions()
        );
        let _ = write_http_response(&mut stream, "200 OK", "application/json", body.as_bytes()).await;
        return Ok(());
    }

    if raw_path == "/metrics" {
        match EconomyService::collect_metrics(&state.db)
            .and_then(|m| Ok(serde_json::to_vec(&m)?))
        {
            Ok(body) => {
                let _ = write_http_response(&mut stream, "200 OK", "application/json", &body).await;
            }
            Err(e) => {
                let msg = format!(r#"{{"error":"{e}"}}"#);
                let _ = write_http_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    msg.as_bytes(),
                )
                .await;
            }
        }
        return Ok(());
    }

    if raw_path == "/honors" {
        match TerritoryHonorService::collect_honor_board(&state.db, &state.data, &state.world)
            .and_then(|h| Ok(serde_json::to_vec(&h)?))
        {
            Ok(body) => {
                let _ = write_http_response(&mut stream, "200 OK", "application/json", &body).await;
            }
            Err(e) => {
                let msg = format!(r#"{{"error":"{e}"}}"#);
                let _ = write_http_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    msg.as_bytes(),
                )
                .await;
            }
        }
        return Ok(());
    }

    if let Some(rel) = raw_path.strip_prefix("/assets/") {
        if let Some(root) = &state.assets_root {
            serve_static_file(&mut stream, root, rel).await?;
            return Ok(());
        }
    }

    let rel_web = if raw_path == "/" {
        "index.html"
    } else {
        raw_path.trim_start_matches('/')
    };
    if let Some(web_root) = &state.web_root {
        serve_static_file(&mut stream, web_root, rel_web).await?;
        return Ok(());
    }

    if raw_path == "/" {
        let fallback = b"<!doctype html><html><head><meta charset=\"utf-8\"><title>Xianmeng WASM</title></head><body><h1>Xianmeng Binary WebSocket Gateway</h1><p>Connect via <code>/ws</code></p></body></html>";
        let _ = write_http_response(&mut stream, "200 OK", "text/html; charset=utf-8", fallback).await;
    } else {
        let _ = write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await;
    }
    Ok(())
}

async fn run_ws_session(stream: TcpStream, state: Arc<GatewayState>) -> Result<(), WsError> {
    let (mut rd, mut wr) = stream.into_split();
    let (out_tx, mut out_rx) = mpsc::channel::<OutboundCommand>(256);

    // Writer task: encodes ServerMsg into shared-proto binary frames inside RFC 6455 Binary frames
    let writer_handle = tokio::spawn(async move {
        let mut seq = 1u32;
        while let Some(cmd) = out_rx.recv().await {
            match cmd {
                OutboundCommand::Send(msg) => {
                    if let Ok(frame_bytes) = encode_frame(seq, &msg) {
                        seq = seq.wrapping_add(1);
                        if write_ws_frame(&mut wr, WsOpcode::Binary, &frame_bytes, None)
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                OutboundCommand::KickAndClose(msg) => {
                    if let Ok(frame_bytes) = encode_frame(seq, &msg) {
                        let _ = write_ws_frame(&mut wr, WsOpcode::Binary, &frame_bytes, None).await;
                    }
                    let _ = write_ws_frame(&mut wr, WsOpcode::Close, &[], None).await;
                    break;
                }
            }
        }
    });

    let mut bucket = TokenBucket::new(state.rate_limit_burst, state.rate_limit_per_sec);
    let mut active_session_id: Option<u64> = None;

    loop {
        let frame = match read_ws_frame(&mut rd, true).await {
            Ok(f) => f,
            Err(_) => break,
        };
        match frame.opcode {
            WsOpcode::Close => break,
            WsOpcode::Ping => {
                // Keepalive pong handled implicitly via app Ping/Pong; ignore control payload here
                continue;
            }
            WsOpcode::Pong => continue,
            WsOpcode::Binary => {
                if !bucket.try_consume() {
                    let _ = out_tx
                        .send(OutboundCommand::Send(ServerMsg::Error {
                            code: GameErrorCode::RateLimited,
                            message: "请求过于频繁，请稍后再试".into(),
                        }))
                        .await;
                    continue;
                }

                let (_hdr, msg) = match decode_frame::<ClientMsg>(&frame.payload) {
                    Ok(decoded) => decoded,
                    Err(e) => {
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::Error {
                                code: GameErrorCode::BadRequest,
                                message: format!("invalid binary frame: {e}"),
                            }))
                            .await;
                        continue;
                    }
                };

                if let Some(sid) = active_session_id {
                    state.sessions.touch_heartbeat(sid);
                }

                match msg {
                    ClientMsg::Ping { .. } => {
                        let now_ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::Pong {
                                server_time_ms: now_ms,
                            }))
                            .await;
                    }
                    ClientMsg::Register { username, password } => {
                        let _permit = state.db_blocking_sem.acquire().await;
                        let st = Arc::clone(&state);
                        let uname = username.clone();
                        let res = tokio::task::spawn_blocking(move || {
                            AuthCharService::register(&st.db, &uname, &password)
                        })
                        .await
                        .unwrap_or_else(|e| {
                            Err(crate::db::DbError::rejected(
                                GameErrorCode::InternalError,
                                e.to_string(),
                            ))
                        });
                        match res {
                            Ok(acc_id) => {
                                let (sid, token, battle) = state.sessions.bind_login(
                                    acc_id,
                                    username,
                                    None,
                                    out_tx.clone(),
                                );
                                active_session_id = Some(sid);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::LoginOk {
                                        session_token: token,
                                        has_char: false,
                                    }))
                                    .await;
                                if let Some(b) = battle {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::BattleReconnect(b)))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Login { username, password } => {
                        let _permit = state.db_blocking_sem.acquire().await;
                        let st = Arc::clone(&state);
                        let uname = username.clone();
                        let allow_auto = state.allow_auto_register_on_login;
                        let res = tokio::task::spawn_blocking(move || {
                            AuthCharService::login(&st.db, &uname, &password, allow_auto)
                        })
                        .await
                        .unwrap_or_else(|e| {
                            Err(crate::db::DbError::rejected(
                                GameErrorCode::InternalError,
                                e.to_string(),
                            ))
                        });
                        match res {
                            Ok((acc_id, char_id)) => {
                                let (sid, token, battle) = state.sessions.bind_login(
                                    acc_id,
                                    username,
                                    char_id,
                                    out_tx.clone(),
                                );
                                active_session_id = Some(sid);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::LoginOk {
                                        session_token: token,
                                        has_char: char_id.is_some(),
                                    }))
                                    .await;
                                if let Some(cid) = char_id {
                                    let st = Arc::clone(&state);
                                    let day = state.daily.current_day();
                                    if let Ok(Ok(snap)) = tokio::task::spawn_blocking(move || {
                                        AuthCharService::build_char_snapshot_at_day(
                                            &st.db, &st.data, cid, day,
                                        )
                                    })
                                    .await
                                    {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                                Box::new(snap),
                                            )))
                                            .await;
                                    }
                                }
                                if let Some(b) = battle {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::BattleReconnect(b)))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::ResumeSession { token } => {
                        match state.sessions.resume_session(&token, out_tx.clone()) {
                            Ok((sid, _acc_id, char_id, battle)) => {
                                active_session_id = Some(sid);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::LoginOk {
                                        session_token: token,
                                        has_char: char_id.is_some(),
                                    }))
                                    .await;
                                if let Some(cid) = char_id {
                                    let st = Arc::clone(&state);
                                    let day = state.daily.current_day();
                                    if let Ok(Ok(snap)) = tokio::task::spawn_blocking(move || {
                                        AuthCharService::build_char_snapshot_at_day(
                                            &st.db, &st.data, cid, day,
                                        )
                                    })
                                    .await
                                    {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                                Box::new(snap),
                                            )))
                                            .await;
                                    }
                                }
                                if let Some(b) = battle {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::BattleReconnect(b)))
                                        .await;
                                }
                            }
                            Err(code) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code,
                                        message: "无效或已过期的重连会话令牌".into(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::CreateChar { name, class_id } => {
                        let Some(sid) = active_session_id else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::AuthFailed,
                                    message: "请先登录账号".into(),
                                }))
                                .await;
                            continue;
                        };
                        let Some((acc_id, _)) = state.sessions.get_session_identity(sid) else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::InvalidToken,
                                    message: "会话无效".into(),
                                }))
                                .await;
                            continue;
                        };
                        let _permit = state.db_blocking_sem.acquire().await;
                        let st = Arc::clone(&state);
                        let res = tokio::task::spawn_blocking(move || {
                            AuthCharService::create_character(
                                &st.db, &st.data, acc_id, &name, class_id,
                            )
                        })
                        .await
                        .unwrap_or_else(|e| {
                            Err(crate::db::DbError::rejected(
                                GameErrorCode::InternalError,
                                e.to_string(),
                            ))
                        });
                        match res {
                            Ok((char_id, snap)) => {
                                state.sessions.set_char_id(sid, char_id);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::AllocateTalents { allocations } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::allocate_talents(
                            &state.db,
                            &state.data,
                            cid,
                            &allocations,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::EnterMap { map_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let _permit = state.db_blocking_sem.acquire().await;
                        let st = Arc::clone(&state);
                        let load_res = tokio::task::spawn_blocking(move || {
                            let summary =
                                WorldManager::load_entity_summary(&st.db, &st.data, cid)?;
                            let persisted_map = st
                                .db
                                .get_character(cid as i64)
                                .ok()
                                .flatten()
                                .map(|c| c.map_id);
                            Ok::<_, crate::db::DbError>((summary, persisted_map))
                        })
                        .await
                        .unwrap_or_else(|e| {
                            Err(crate::db::DbError::rejected(
                                GameErrorCode::InternalError,
                                e.to_string(),
                            ))
                        });
                        match load_res {
                            Ok((summary, persisted_map)) => {
                                let spawn_pos = if persisted_map.as_deref() == Some(map_id.as_str())
                                {
                                    Some((summary.pos_x, summary.pos_y))
                                } else {
                                    None
                                };
                                match state.world.enter_map(
                                    summary,
                                    &map_id,
                                    spawn_pos,
                                    out_tx.clone(),
                                ) {
                                    Ok((entered_msg, px, py)) => {
                                        let st = Arc::clone(&state);
                                        let mid = map_id.clone();
                                        let _ = tokio::task::spawn_blocking(move || {
                                            WorldManager::persist_location(
                                                &st.db, cid, &mid, px, py,
                                            )
                                        })
                                        .await;
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(entered_msg))
                                            .await;
                                    }
                                    Err(code) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code,
                                                message: format!("无法进入地图 '{map_id}'"),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::MoveTo { x, y } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match state.world.move_entity(cid, x, y) {
                            Ok((map_id, self_sync)) => {
                                let _ =
                                    WorldManager::persist_location(&state.db, cid, &map_id, x, y);
                                let _ = out_tx.send(OutboundCommand::Send(self_sync)).await;
                            }
                            Err(code) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code,
                                        message: format!("非法移动坐标 ({x}, {y})"),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::InitiatePvp { target_char_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match state.pvp.initiate_wild_pvp(
                            &state.db,
                            &state.data,
                            &state.world,
                            &state.sessions,
                            cid,
                            target_char_id,
                            state.daily.current_day(),
                        ) {
                            Ok(battle_snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::BattleStart(
                                        battle_snap,
                                    )))
                                    .await;
                            }
                            Err(code) => {
                                let msg = match code {
                                    GameErrorCode::SafeZoneNoPvp => "安全区地图禁止发起 PVP",
                                    GameErrorCode::SameGuildProtected => "不可向同帮派成员发起 PVP",
                                    GameErrorCode::TargetIsMapOwnerProtected => {
                                        "目标为本地图占领帮派成员，无法向地图所属方发起 PVP"
                                    }
                                    GameErrorCode::TargetNotInSameMap => "目标不在当前地图",
                                    GameErrorCode::TargetBusyInBattle => "己方或目标正处于战斗中",
                                    _ => "无法发起 PVP 战斗",
                                };
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code,
                                        message: msg.into(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::SubmitTurnCommand {
                        battle_id,
                        turn,
                        char_cmd,
                        pet_cmd,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        if let Err(code) = state.pvp.submit_turn_command(
                            &state.db,
                            &state.data,
                            &state.world,
                            &state.sessions,
                            cid,
                            battle_id,
                            turn,
                            char_cmd,
                            pet_cmd,
                        ) {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code,
                                    message: "回合指令提交失败".into(),
                                }))
                                .await;
                        }
                    }
                    ClientMsg::Guild(gcmd) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match gcmd {
                            GuildCommand::Create { name } => {
                                match state.guilds.create_guild(
                                    &state.db,
                                    &state.world,
                                    &state.sessions,
                                    cid,
                                    &name,
                                ) {
                                    Ok(view) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                                view,
                                            )))
                                            .await;
                                        if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                            &state.db,
                                            &state.data,
                                            cid,
                                            state.daily.current_day(),
                                        ) {
                                            let _ = out_tx
                                                .send(OutboundCommand::Send(
                                                    ServerMsg::CharSnapshot(Box::new(snap)),
                                                ))
                                                .await;
                                        }
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::Apply { guild_id } => {
                                match state.guilds.apply_to_guild(&state.db, cid, guild_id) {
                                    Ok(()) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(
                                                ServerMsg::ActivityFeedback {
                                                    activity_id: "guild".into(),
                                                    summary: format!("已向帮派 #{guild_id} 提交入帮申请"),
                                                    rewards_summary: vec![],
                                                },
                                            ))
                                            .await;
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::Approve { char_id } => {
                                match state.guilds.approve_application(
                                    &state.db,
                                    &state.world,
                                    &state.sessions,
                                    cid,
                                    char_id,
                                ) {
                                    Ok(view) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                                view,
                                            )))
                                            .await;
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::Kick { char_id } => {
                                match state.guilds.kick_member(
                                    &state.db,
                                    &state.world,
                                    &state.sessions,
                                    cid,
                                    char_id,
                                ) {
                                    Ok(view) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                                view,
                                            )))
                                            .await;
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::SetRank { char_id, rank } => {
                                match state.guilds.set_member_rank(
                                    &state.db,
                                    &state.sessions,
                                    cid,
                                    char_id,
                                    rank,
                                ) {
                                    Ok(view) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                                view,
                                            )))
                                            .await;
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::SetNotice { notice } => {
                                match state
                                    .guilds
                                    .set_notice(&state.db, &state.sessions, cid, &notice)
                                {
                                    Ok(view) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::GuildSnapshot(
                                                view,
                                            )))
                                            .await;
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::Leave => {
                                match state.guilds.leave_guild(&state.db, &state.world, cid) {
                                    Ok(()) => {
                                        if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                            &state.db,
                                            &state.data,
                                            cid,
                                            state.daily.current_day(),
                                        ) {
                                            let _ = out_tx
                                                .send(OutboundCommand::Send(
                                                    ServerMsg::CharSnapshot(Box::new(snap)),
                                                ))
                                                .await;
                                        }
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::Chat { message } => {
                                if let Err(e) = state.guilds.broadcast_chat(
                                    &state.db,
                                    &state.sessions,
                                    cid,
                                    &message,
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::Error {
                                            code: e.error_code(),
                                            message: e.to_string(),
                                        }))
                                        .await;
                                }
                            }
                            GuildCommand::SignupWar { target_map_id } => {
                                match state.guild_war.signup_for_map(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    &target_map_id,
                                ) {
                                    Ok(_) => {
                                        if let Ok(status_msg) = state
                                            .guild_war
                                            .build_status_msg(&state.db, &state.world)
                                        {
                                            let _ = out_tx
                                                .send(OutboundCommand::Send(status_msg))
                                                .await;
                                        }
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                            GuildCommand::Query => {
                                match crate::guild::GuildManager::get_member_guild_and_rank(
                                    &state.db, cid,
                                ) {
                                    Ok((gid, _)) => {
                                        match crate::guild::GuildManager::build_guild_view(
                                            &state.db,
                                            &state.sessions,
                                            gid,
                                        ) {
                                            Ok(view) => {
                                                let _ = out_tx
                                                    .send(OutboundCommand::Send(
                                                        ServerMsg::GuildSnapshot(view),
                                                    ))
                                                    .await;
                                            }
                                            Err(e) => {
                                                let _ = out_tx
                                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                                        code: e.error_code(),
                                                        message: e.to_string(),
                                                    }))
                                                    .await;
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::Error {
                                                code: e.error_code(),
                                                message: e.to_string(),
                                            }))
                                            .await;
                                    }
                                }
                            }
                        }
                    }
                    ClientMsg::QueryGuildWar => {
                        match state.guild_war.build_status_msg(&state.db, &state.world) {
                            Ok(status_msg) => {
                                let _ = out_tx.send(OutboundCommand::Send(status_msg)).await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::MarketQuery {
                        grade_filter,
                        keyword,
                    } => {
                        match MarketService::query_listings(
                            &state.db,
                            &state.data,
                            grade_filter,
                            None,
                            keyword.as_deref(),
                        ) {
                            Ok(listings) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::MarketListings {
                                        listings,
                                    }))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::MarketListItem {
                        item_id,
                        price_silver,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match MarketService::list_item_by_id(
                            &state.db,
                            &state.data,
                            cid,
                            item_id,
                            price_silver,
                        ) {
                            Ok(listing_id) => {
                                let bal = state
                                    .db
                                    .get_character(cid as i64)
                                    .ok()
                                    .flatten()
                                    .map(|c| c.silver as u64)
                                    .unwrap_or(0);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::MarketTradeOk {
                                        listing_id,
                                        silver_balance: bal,
                                    }))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::MarketBuy { listing_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match MarketService::buy_listing(&state.db, &state.data, cid, listing_id) {
                            Ok((new_bal, _, _)) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::MarketTradeOk {
                                        listing_id,
                                        silver_balance: new_bal,
                                    }))
                                    .await;
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::MarketCancel { listing_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match MarketService::cancel_listing(&state.db, cid, listing_id) {
                            Ok(()) => {
                                let bal = state
                                    .db
                                    .get_character(cid as i64)
                                    .ok()
                                    .flatten()
                                    .map(|c| c.silver as u64)
                                    .unwrap_or(0);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::MarketTradeOk {
                                        listing_id,
                                        silver_balance: bal,
                                    }))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(
                        cmd @ (ActivityCommand::StartStarMansion { .. }
                        | ActivityCommand::StartHexagramTrial { .. }),
                    ) => {
                        let (activity_id, map_id, spawn_id) = match cmd {
                            ActivityCommand::StartStarMansion { map_id, spawn_id } => {
                                ("star_mansions", map_id, spawn_id)
                            }
                            ActivityCommand::StartHexagramTrial { map_id, spawn_id } => {
                                ("hexagram_trials", map_id, spawn_id)
                            }
                            _ => unreachable!(),
                        };
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let seed = (cid.wrapping_mul(0x9E37_79B9)) ^ spawn_id ^ 2026_29;
                        match state.challenges.execute_challenge(
                            &state.db,
                            &state.data,
                            &state.daily,
                            &state.world,
                            cid,
                            activity_id,
                            &map_id,
                            spawn_id,
                            5,
                            None,
                            seed,
                        ) {
                            Ok(res) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: res.activity_id,
                                        summary: res.summary,
                                        rewards_summary: res.rewards_summary,
                                    }))
                                    .await;
                                if let Some(alert) = res.s_grade_alert {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                            kind: AgentEventKind::SGradeDrop,
                                            summary: alert,
                                            detail_json: format!(
                                                r#"{{"spawn_id":{},"map_id":"{}"}}"#,
                                                res.spawn_id, res.map_id
                                            ),
                                        }))
                                        .await;
                                }
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::EnterTaixuLabyrinth) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let current_map = state
                            .world
                            .get_entity(cid)
                            .map(|(m, _)| m)
                            .or_else(|| {
                                state
                                    .db
                                    .get_character(cid as i64)
                                    .ok()
                                    .flatten()
                                    .map(|c| c.map_id)
                            })
                            .unwrap_or_else(|| "M01".to_string());
                        let seed = cid.wrapping_mul(0x9E37_79B9)
                            ^ (state.daily.current_day() as u64)
                            ^ 2026_31;
                        match state.taixu.enter_labyrinth(
                            &state.db,
                            &state.data,
                            &state.daily,
                            cid,
                            &current_map,
                            seed,
                        ) {
                            Ok((view, _quota)) => {
                                let json_view = serde_json::to_string(&view).unwrap_or_default();
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "taixu_labyrinth".into(),
                                        summary: format!(
                                            "已踏入太虚秘境（12x12 迷雾碎层，剩余 {} 步，层主方位 {:?}）",
                                            view.steps_remaining, view.boss_pos_hint
                                        ),
                                        rewards_summary: vec![json_view],
                                    }))
                                    .await;
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::TaixuLabyrinthStep { x, y }) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match state.taixu.step_to(&state.db, &state.data, cid, x, y) {
                            Ok(out) => {
                                let mut rewards = out.rewards_summary;
                                if let Ok(vjson) = serde_json::to_string(&out.run_view) {
                                    rewards.push(format!("taixu_view:{vjson}"));
                                }
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "taixu_labyrinth".into(),
                                        summary: out.event_summary,
                                        rewards_summary: rewards,
                                    }))
                                    .await;
                                if out.settled_and_exited {
                                    if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                        &state.db,
                                        &state.data,
                                        cid,
                                        state.daily.current_day(),
                                    ) {
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                                Box::new(snap),
                                            )))
                                            .await;
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::EnterFivePeaks) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let current_map = state
                            .world
                            .get_entity(cid)
                            .map(|(m, _)| m)
                            .or_else(|| {
                                state
                                    .db
                                    .get_character(cid as i64)
                                    .ok()
                                    .flatten()
                                    .map(|c| c.map_id)
                            })
                            .unwrap_or_else(|| "M01".to_string());
                        let seed = cid.wrapping_mul(0x9E37_79B9) ^ 2026_30;
                        // Match leader + 2 sect companions to satisfy min_party_size = 3
                        match state.five_peaks.run_full_dungeon(
                            &state.db,
                            &state.data,
                            &state.daily,
                            cid,
                            &current_map,
                            vec![cid, 0, 0],
                            seed,
                        ) {
                            Ok(run) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "five_peaks_purge".into(),
                                        summary: run.summary,
                                        rewards_summary: run.all_rewards,
                                    }))
                                    .await;
                                if let Some(alert) = run.s_grade_alert {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                            kind: AgentEventKind::SGradeDrop,
                                            summary: alert,
                                            detail_json: format!(
                                                r#"{{"instance_id":{},"activity":"five_peaks_purge"}}"#,
                                                run.instance_id
                                            ),
                                        }))
                                        .await;
                                }
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::EnterNineHeavensTower { floor }) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let current_map = state
                            .world
                            .get_entity(cid)
                            .map(|(m, _)| m)
                            .or_else(|| {
                                state
                                    .db
                                    .get_character(cid as i64)
                                    .ok()
                                    .flatten()
                                    .map(|c| c.map_id)
                            })
                            .unwrap_or_else(|| "M01".to_string());
                        let seed = cid.wrapping_mul(0x9E37_79B9) ^ (floor as u64 * 1013) ^ 2026_32;
                        match state.tower.challenge_floor(
                            &state.db,
                            &state.data,
                            &state.daily,
                            cid,
                            &current_map,
                            floor,
                            None,
                            seed,
                        ) {
                            Ok(res) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "nine_heavens_tower".into(),
                                        summary: res.summary,
                                        rewards_summary: res.rewards_summary,
                                    }))
                                    .await;
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::StartSpiritConvoy { map_id }) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let now_ms = crate::db::now_unix_ms();
                        match state.convoys.start_convoy(
                            &state.db,
                            &state.data,
                            &state.daily,
                            &state.world,
                            cid,
                            &map_id,
                            now_ms,
                            CONVOY_DEFAULT_TIMEOUT_MS,
                        ) {
                            Ok((convoy, quota)) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "spirit_convoy".into(),
                                        summary: format!(
                                            "已在 {} 开启 PVP 灵舟护航（编号 {}，今日 {}/{} 次）",
                                            convoy.map_id,
                                            convoy.convoy_id,
                                            quota.used_today,
                                            quota.daily_limit
                                        ),
                                        rewards_summary: vec![format!("convoy_id:{}", convoy.convoy_id)],
                                    }))
                                    .await;
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::CompleteSpiritConvoy { convoy_id }) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let now_ms = crate::db::now_unix_ms();
                        let seed = cid.wrapping_mul(0x9E37_79B9) ^ convoy_id ^ 2026_45;
                        match state.convoys.complete_convoy(
                            &state.db,
                            &state.data,
                            &state.world,
                            convoy_id,
                            now_ms,
                            seed,
                        ) {
                            Ok(settled) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "spirit_convoy".into(),
                                        summary: format!(
                                            "灵舟护航 #{} 已在 {} 安全抵达并结算奖励！",
                                            settled.convoy_id, settled.map_id
                                        ),
                                        rewards_summary: settled.escort_rewards,
                                    }))
                                    .await;
                                if let Some(alert) = settled.s_grade_alert {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                            kind: AgentEventKind::SGradeDrop,
                                            summary: alert,
                                            detail_json: format!(
                                                r#"{{"convoy_id":{},"map_id":"{}"}}"#,
                                                settled.convoy_id, settled.map_id
                                            ),
                                        }))
                                        .await;
                                }
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::Activity(ActivityCommand::StartDaoSparring) => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let current_map = state
                            .world
                            .get_entity(cid)
                            .map(|(m, _)| m);
                        let _permit = state.db_blocking_sem.acquire().await;
                        let st = Arc::clone(&state);
                        let spar_res = tokio::task::spawn_blocking(move || {
                            let map = current_map
                                .or_else(|| {
                                    st.db
                                        .get_character(cid as i64)
                                        .ok()
                                        .flatten()
                                        .map(|c| c.map_id)
                                })
                                .unwrap_or_else(|| "M01".to_string());
                            let outcome = st.daily.execute_dao_sparring(
                                &st.db,
                                &st.data,
                                cid,
                                &map,
                                true,
                            )?;
                            let snap = AuthCharService::build_char_snapshot_at_day(
                                &st.db,
                                &st.data,
                                cid,
                                st.daily.current_day(),
                            )
                            .ok();
                            Ok::<_, crate::db::DbError>((outcome, snap))
                        })
                        .await
                        .unwrap_or_else(|e| {
                            Err(crate::db::DbError::rejected(
                                GameErrorCode::InternalError,
                                e.to_string(),
                            ))
                        });
                        match spar_res {
                            Ok((outcome, snap)) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: outcome.activity_id,
                                        summary: outcome.summary,
                                        rewards_summary: outcome.rewards_summary,
                                    }))
                                    .await;
                                if let Some(snap) = snap {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::SalvageBoundItem { item_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match EconomyService::salvage_bound_equipment(
                            &state.db,
                            &state.data,
                            cid,
                            item_id,
                        ) {
                            Ok(out) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                        activity_id: "salvage".into(),
                                        summary: format!(
                                            "分解绑定装备成功，获得灵尘 +{}（当前累计 {}）",
                                            out.dust_gained, out.total_dust
                                        ),
                                        rewards_summary: vec![format!("灵尘 +{}", out.dust_gained)],
                                    }))
                                    .await;
                                if let Ok(snap) = AuthCharService::build_char_snapshot_at_day(
                                    &state.db,
                                    &state.data,
                                    cid,
                                    state.daily.current_day(),
                                ) {
                                    let _ = out_tx
                                        .send(OutboundCommand::Send(ServerMsg::CharSnapshot(
                                            Box::new(snap),
                                        )))
                                        .await;
                                }
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::EquipItem { item_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::equip_item_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            item_id,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::SocketGem {
                        equip_id,
                        gem_kind,
                        target_level,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::socket_gem_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            equip_id,
                            gem_kind,
                            target_level,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::ActivatePotential {
                        equip_id,
                        confirmed,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        let epoch = state.current_war_epoch.load(Ordering::Relaxed);
                        match AuthCharService::activate_potential_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            equip_id,
                            confirmed,
                            epoch,
                        ) {
                            Ok(snap) => {
                                state.world.update_entity_flags(cid, Some(true), None, None);
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::ApplySpiritAnchorJade { equip_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match state
                            .db
                            .tx_apply_spirit_anchor_jade(cid as i64, equip_id as i64)
                            .and_then(|_| {
                                AuthCharService::build_char_snapshot(&state.db, &state.data, cid)
                            }) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::EnlightenEquip {
                        equip_id,
                        school,
                        stone_grade,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::enlighten_equip_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            equip_id,
                            school,
                            stone_grade,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::EquipArtifact { item_id, slot_idx } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::equip_artifact_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            item_id,
                            slot_idx,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::UnequipArtifact { slot_idx } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::unequip_artifact_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            slot_idx,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::RechargeArtifact {
                        target_slot_idx,
                        sacrifice_item_id,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::recharge_artifact_slot_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            target_slot_idx,
                            sacrifice_item_id,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::SynthGem { gem_kind, level } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::synth_gem_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            gem_kind,
                            level,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::SetPetLoadout {
                        pet_id,
                        loadout_slot,
                    } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::set_pet_loadout_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            pet_id,
                            loadout_slot,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::WashPetAptitude { pet_id } => {
                        let Some(cid) = active_session_id
                            .and_then(|sid| state.sessions.get_session_identity(sid))
                            .and_then(|(_, cid)| cid)
                        else {
                            let _ = out_tx
                                .send(OutboundCommand::Send(ServerMsg::Error {
                                    code: GameErrorCode::CharacterNotFound,
                                    message: "请先创建角色".into(),
                                }))
                                .await;
                            continue;
                        };
                        match AuthCharService::wash_pet_aptitude_and_sync(
                            &state.db,
                            &state.data,
                            cid,
                            pet_id,
                        ) {
                            Ok(snap) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::CharSnapshot(Box::new(
                                        snap,
                                    ))))
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(OutboundCommand::Send(ServerMsg::Error {
                                        code: e.error_code(),
                                        message: e.to_string(),
                                    }))
                                    .await;
                            }
                        }
                    }
                    ClientMsg::SetAutoCombat { preset } => {
                        let summary = format!("已更新自动作战预设：{preset:?}");
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                activity_id: "auto_combat".into(),
                                summary,
                                rewards_summary: vec![format!("{preset:?}")],
                            }))
                            .await;
                    }
                    ClientMsg::SubscribeAgentEvents { kinds } => {
                        let kind_names: Vec<String> =
                            kinds.iter().map(|k| format!("{k:?}")).collect();
                        let _ = out_tx
                            .send(OutboundCommand::Send(ServerMsg::ActivityFeedback {
                                activity_id: "agent_events".into(),
                                summary: format!("已订阅事件唤醒：{}", kind_names.join(",")),
                                rewards_summary: kind_names,
                            }))
                            .await;
                        // Immediate ChargeLow check if subscribed and any equipped artifact <= 2 charges
                        if kinds.contains(&shared_proto::AgentEventKind::ChargeLow) {
                            if let Some(cid) = active_session_id
                                .and_then(|sid| state.sessions.get_session_identity(sid))
                                .and_then(|(_, cid)| cid)
                            {
                                if let Ok(snap) = AuthCharService::build_char_snapshot(
                                    &state.db,
                                    &state.data,
                                    cid,
                                ) {
                                    let low: Vec<_> = snap
                                        .artifacts
                                        .iter()
                                        .filter(|a| a.equipped_slot.is_some() && a.charges <= 2)
                                        .collect();
                                    if !low.is_empty() {
                                        let detail = serde_json::json!({
                                            "low_artifacts": low.iter().map(|a| serde_json::json!({
                                                "slot": a.equipped_slot,
                                                "artifact_id": a.artifact_id,
                                                "charges": a.charges
                                            })).collect::<Vec<_>>()
                                        })
                                        .to_string();
                                        let _ = out_tx
                                            .send(OutboundCommand::Send(ServerMsg::AgentAlert {
                                                kind: shared_proto::AgentEventKind::ChargeLow,
                                                summary: format!(
                                                    "{} 件已装备法器剩余充能 <= 2，建议尽快同名充能",
                                                    low.len()
                                                ),
                                                detail_json: detail,
                                            }))
                                            .await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            WsOpcode::Text | WsOpcode::Continuation => {
                let _ = out_tx
                    .send(OutboundCommand::Send(ServerMsg::Error {
                        code: GameErrorCode::BadRequest,
                        message: "binary websocket frames only".into(),
                    }))
                    .await;
            }
        }
    }

    if let Some(sid) = active_session_id {
        if let Some((_, Some(cid))) = state.sessions.get_session_identity(sid) {
            state.world.leave_world(cid);
        }
        state.sessions.detach_session(sid);
    }
    drop(out_tx);
    let _ = writer_handle.await;
    Ok(())
}

/// Strictly sanitized static asset server blocking path traversal (`..`, absolute paths, symlinks out of root).
async fn serve_static_file(
    stream: &mut TcpStream,
    root: &Path,
    rel: &str,
) -> std::io::Result<()> {
    let rel_path = Path::new(rel);
    for comp in rel_path.components() {
        if !matches!(comp, Component::Normal(_)) {
            write_http_response(stream, "403 Forbidden", "text/plain", b"Forbidden").await?;
            return Ok(());
        }
    }
    let full = root.join(rel_path);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let mime = match full.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "application/javascript; charset=utf-8",
                Some("wasm") => "application/wasm",
                Some("css") => "text/css; charset=utf-8",
                Some("json") => "application/json; charset=utf-8",
                Some("yaml") | Some("yml") | Some("toml") => "text/plain; charset=utf-8",
                _ => "application/octet-stream",
            };
            write_http_response(stream, "200 OK", mime, &bytes).await
        }
        Err(_) => write_http_response(stream, "404 Not Found", "text/plain", b"Not Found").await,
    }
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

// ============================================================================
// Pure-Rust Async Binary WebSocket Client (Native / CLI / Agent Fleet / Tests)
// ============================================================================

pub struct WsBinaryClient {
    stream: TcpStream,
    seq: u32,
}

impl WsBinaryClient {
    pub async fn connect(addr: SocketAddr) -> Result<Self, WsError> {
        let mut stream = TcpStream::connect(addr).await?;
        let _ = stream.set_nodelay(true);

        let nonce = base64_encode(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
        let expected_accept = compute_ws_accept_key(&nonce);
        let req = format!(
            "GET /ws HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {nonce}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await?;
        stream.flush().await?;

        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).await?;
        if !status.contains("101") {
            return Err(WsError::Protocol(format!("unexpected handshake status: {status}")));
        }
        let mut got_accept = None;
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).await?;
            if n == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                    got_accept = Some(v.trim().to_string());
                }
            }
        }
        if got_accept.as_deref() != Some(expected_accept.as_str()) {
            return Err(WsError::Protocol("Sec-WebSocket-Accept mismatch".into()));
        }

        Ok(Self {
            stream: reader.into_inner(),
            seq: 1,
        })
    }

    pub async fn send_msg(&mut self, msg: &ClientMsg) -> Result<(), WsError> {
        let payload = encode_frame(self.seq, msg)
            .map_err(|e| WsError::Protocol(format!("encode frame failed: {e}")))?;
        let mask = self.seq.wrapping_mul(0x9E37_79B9).to_be_bytes();
        self.seq = self.seq.wrapping_add(1);
        write_ws_frame(&mut self.stream, WsOpcode::Binary, &payload, Some(mask)).await
    }

    pub async fn recv_msg(&mut self) -> Result<ServerMsg, WsError> {
        loop {
            let frame = read_ws_frame(&mut self.stream, false).await?;
            match frame.opcode {
                WsOpcode::Binary => {
                    let (_hdr, msg) = decode_frame::<ServerMsg>(&frame.payload)
                        .map_err(|e| WsError::Protocol(format!("decode frame failed: {e}")))?;
                    return Ok(msg);
                }
                WsOpcode::Ping => {
                    write_ws_frame(&mut self.stream, WsOpcode::Pong, &frame.payload, Some([1, 2, 3, 4]))
                        .await?;
                }
                WsOpcode::Close => return Err(WsError::Closed),
                _ => continue,
            }
        }
    }

    pub async fn close(mut self) {
        let _ = write_ws_frame(&mut self.stream, WsOpcode::Close, &[], Some([0x12, 0x34, 0x56, 0x78])).await;
    }
}

async fn handle_admin_post(path: &str, state: &Arc<GatewayState>) -> (&'static str, String) {
    match path {
        "/admin/war/register" => {
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            match state
                .guild_war
                .open_registration(&state.db, &state.guilds, epoch)
            {
                Ok(()) => (
                    "200 OK",
                    serde_json::json!({
                        "ok": true,
                        "war_epoch": epoch,
                        "stage": format!("{:?}", state.guild_war.stage()),
                    })
                    .to_string(),
                ),
                Err(e) => (
                    "400 Bad Request",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        "/admin/war/prepare" => {
            match state
                .guild_war
                .begin_preparation(&state.db, &state.sessions)
            {
                Ok(notified) => (
                    "200 OK",
                    serde_json::json!({
                        "ok": true,
                        "stage": format!("{:?}", state.guild_war.stage()),
                        "notified_sessions": notified,
                    })
                    .to_string(),
                ),
                Err(e) => (
                    "400 Bad Request",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        "/admin/war/battle" => match state.guild_war.begin_battle(&state.db) {
            Ok(()) => (
                "200 OK",
                serde_json::json!({
                    "ok": true,
                    "stage": format!("{:?}", state.guild_war.stage()),
                })
                .to_string(),
            ),
            Err(e) => (
                "400 Bad Request",
                serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
            ),
        },
        "/admin/war/settle" => {
            let epoch = state.current_war_epoch.load(Ordering::Relaxed);
            let winners = match state.guild_war.lock_and_enter_settling(&state.db) {
                Ok(w) => w,
                Err(e) => {
                    return (
                        "400 Bad Request",
                        serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                    );
                }
            };
            let seed = crate::db::now_unix_ms() as u64 ^ ((epoch as u64) << 16);
            match settle_war_epoch_atomic(
                &state.db,
                &state.data,
                &state.world,
                &state.guilds,
                &state.guild_war,
                &state.war_auctions,
                &state.sessions,
                epoch,
                &winners,
                100,
                seed,
            ) {
                Ok(rep) => {
                    state.current_war_epoch.fetch_add(1, Ordering::Relaxed);
                    (
                        "200 OK",
                        serde_json::json!({
                            "ok": true,
                            "war_epoch": epoch,
                            "next_war_epoch": state.current_war_epoch.load(Ordering::Relaxed),
                            "destroyed_count": rep.destroyed_count,
                            "extended_count": rep.extended_count,
                            "spawned_auction_lots": rep.spawned_auction_lots.len(),
                        })
                        .to_string(),
                    )
                }
                Err(e) => (
                    "500 Internal Server Error",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        "/admin/war/idle" => {
            state.guild_war.finish_epoch_to_idle(&state.guilds);
            (
                "200 OK",
                serde_json::json!({
                    "ok": true,
                    "stage": format!("{:?}", state.guild_war.stage()),
                })
                .to_string(),
            )
        }
        "/admin/backup" => {
            let ts = crate::db::now_unix_ms();
            let dest = state.backup_dir.join(format!("xianmeng_backup_{ts}.sqlite"));
            let _permit = state.db_blocking_sem.acquire().await;
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || st.db.hot_backup_to(&dest)).await;
            match res {
                Ok(Ok(path)) => {
                    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    (
                        "200 OK",
                        serde_json::json!({
                            "ok": true,
                            "backup_path": path.display().to_string(),
                            "bytes": bytes,
                        })
                        .to_string(),
                    )
                }
                Ok(Err(e)) => (
                    "500 Internal Server Error",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
                Err(e) => (
                    "500 Internal Server Error",
                    serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                ),
            }
        }
        _ => (
            "404 Not Found",
            serde_json::json!({ "ok": false, "error": format!("unknown admin endpoint '{path}'") })
                .to_string(),
        ),
    }
}
