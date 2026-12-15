//! Production Tokio Binary WebSocket + HTTP Static Hosting Gateway (`0.0.0.0:8080`).

mod admin;
mod admin_anticheat;
pub mod anticheat_classify;
pub mod anticheat_hooks;
pub mod audit_sink;
mod handlers_activities_a;
mod handlers_activities_b;
mod handlers_artifacts_pets;
mod handlers_auth;
mod handlers_challenge_tier;
mod handlers_chat;
mod handlers_equipment;
mod handlers_guide;
mod handlers_guild;
mod handlers_inventory;
mod handlers_life;
mod handlers_market;
mod handlers_npc_bond;
mod handlers_party;
mod handlers_pet_realm;
mod handlers_world_battle;
mod http;
pub mod idempotency;
pub mod ingress;
pub mod shield;
mod ws_client;
mod ws_session;

pub use ws_client::WsBinaryClient;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::Arc;
use std::time::Duration;

use game_data::GameData;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::challenges::WorldChallengeManager;
use crate::daily::DailyQuotaService;
use crate::db::Database;
use crate::five_peaks::FivePeaksManager;
use crate::guild::GuildManager;
use crate::guild_war::GuildWarManager;
use crate::market::{P2pTradeManager, StallManager};
use crate::net::session::SessionManager;
use crate::npc_bond::NpcBondManager;
use crate::party::PartyManager;
use crate::pet_realm::PetRealmManager;
use crate::pvp::PvpBattleManager;
use crate::taixu::TaixuLabyrinthManager;
use crate::tower_convoy::{NineHeavensTowerManager, SpiritConvoyManager};
use crate::war_settlement::WarAuctionManager;
use crate::world::WorldManager;
use http::handle_tcp_connection;

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub bind_addr: SocketAddr,
    pub web_root: Option<PathBuf>,
    pub assets_root: Option<PathBuf>,
    pub db_path: Option<PathBuf>,
    pub db_journal_mode: crate::db::DbJournalMode,
    pub backup_dir: PathBuf,
    pub admin_token: Option<String>,
    pub allow_auto_register_on_login: bool,
    pub reconnect_grace: Duration,
    pub rate_limit_burst: f64,
    pub rate_limit_per_sec: f64,
    /// When `true`, `WorldManager` enforces authoritative MapData v2 walkability/bounds on `EnterMap` & `MoveTo`.
    pub enforce_map_walkable: bool,
    /// When `true`, `ResumeSession` rotates to a fresh 256-bit CSPRNG token and revokes the old token.
    pub rotate_token_on_resume: bool,
    /// Maximum concurrent TCP/WS connections per resolved client IP (`0` = unlimited).
    pub max_conns_per_ip: usize,
    /// Hard timeout for reading the initial HTTP/1.1 request line + headers (slowloris defense).
    pub http_header_timeout: Duration,
    /// Hard timeout before an unauthenticated WebSocket connection must authenticate or be evicted.
    pub unauth_first_frame_timeout: Duration,
    /// Trusted reverse-proxy peer IPs permitted to supply `X-Forwarded-For` & `X-Forwarded-Proto`.
    pub trusted_proxies: Vec<IpAddr>,
    /// When `true`, rejects `/ws` upgrades that did not arrive via a trusted TLS-terminating proxy.
    pub require_tls: bool,
    /// Anti-cheat & Wire Frame v2 rollout mode (`Off` / `AuditOnly` / `EnforceCli` / `EnforceAll`).
    pub shield_mode: xian_shield_wire::ShieldPolicyMode,
    /// Shared CLI build authentication secret (loaded from env `XIAN_SHIELD_BUILD_KEY_HEX`; never hardcoded).
    pub shield_build_key: Option<xian_shield_wire::SecretKey32>,
    /// Silent keepalive challenge minimum / maximum jitter interval & deadline (ms).
    pub shield_challenge_min_ms: u64,
    pub shield_challenge_max_ms: u64,
    pub shield_challenge_timeout_ms: u64,
    /// Dynamic list of revoked CLI build IDs rejected during handshake.
    pub shield_revoked_build_ids: Vec<String>,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            web_root: None,
            assets_root: None,
            db_path: None,
            db_journal_mode: crate::db::DbJournalMode::Mvcc,
            backup_dir: PathBuf::from("backups"),
            admin_token: None,
            allow_auto_register_on_login: true,
            reconnect_grace: Duration::from_secs(120),
            rate_limit_burst: 60.0,
            rate_limit_per_sec: 40.0,
            enforce_map_walkable: false,
            rotate_token_on_resume: false,
            max_conns_per_ip: 0,
            http_header_timeout: Duration::from_secs(5),
            unauth_first_frame_timeout: Duration::from_secs(10),
            trusted_proxies: Vec::new(),
            require_tls: false,
            shield_mode: xian_shield_wire::ShieldPolicyMode::Off,
            shield_build_key: None,
            shield_challenge_min_ms: 12_000,
            shield_challenge_max_ms: 28_000,
            shield_challenge_timeout_ms: 6_000,
            shield_revoked_build_ids: Vec::new(),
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
    pub parties: PartyManager,
    pub npc_bond: NpcBondManager,
    pub world_chat: crate::world_chat::WorldChatAndRecruitService,
    pub pet_realm: PetRealmManager,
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
    pub max_conns_per_ip: usize,
    pub http_header_timeout: Duration,
    pub unauth_first_frame_timeout: Duration,
    pub trusted_proxies: Vec<IpAddr>,
    pub require_tls: bool,
    pub ip_conns: ingress::IpConnTracker,
    pub shield: shield::ShieldGatewayRuntime,
    pub anticheat: anticheat_hooks::BusinessAnticheatGuard,
    pub idempotency: idempotency::IdempotencyStore,
    /// Bounds concurrent blocking SHA-256 / SQLite OS worker threads so async Ping/AOI/Battle
    /// dispatch stays sub-10ms P99 even under 1,000-agent thundering-herd login bursts.
    pub db_blocking_sem: Arc<tokio::sync::Semaphore>,
}

impl GatewayState {
    pub fn new(cfg: &GatewayConfig) -> Result<Self, std::io::Error> {
        let db = match &cfg.db_path {
            Some(path) => Database::open_with_mode(path, cfg.db_journal_mode),
            None => Database::open_in_memory(),
        }
        .map_err(|e| std::io::Error::other(format!("failed to open database: {e}")))?;
        let data = GameData::load_embedded()
            .map_err(|e| std::io::Error::other(format!("failed to load game data: {e}")))?;
        let world = WorldManager::new(&data, &db)
            .map_err(|e| std::io::Error::other(format!("failed to initialize world scenes: {e}")))?;
        world.set_enforce_map_walkable(cfg.enforce_map_walkable);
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
            parties: PartyManager::new(),
            npc_bond: NpcBondManager::new(),
            world_chat: crate::world_chat::WorldChatAndRecruitService::new(),
            pet_realm: PetRealmManager::new(),
            pvp: PvpBattleManager::new(),
            stalls: StallManager::new(),
            p2p_trades: P2pTradeManager::new(),
            sessions: SessionManager::new_with_policy(
                cfg.reconnect_grace,
                cfg.rotate_token_on_resume,
            ),
            web_root: cfg.web_root.clone(),
            assets_root: cfg.assets_root.clone(),
            backup_dir: cfg.backup_dir.clone(),
            admin_token: cfg.admin_token.clone(),
            allow_auto_register_on_login: cfg.allow_auto_register_on_login,
            current_war_epoch: AtomicU32::new(1),
            rate_limit_burst: cfg.rate_limit_burst,
            rate_limit_per_sec: cfg.rate_limit_per_sec,
            max_conns_per_ip: cfg.max_conns_per_ip,
            http_header_timeout: cfg.http_header_timeout,
            unauth_first_frame_timeout: cfg.unauth_first_frame_timeout,
            trusted_proxies: cfg.trusted_proxies.clone(),
            require_tls: cfg.require_tls,
            ip_conns: ingress::IpConnTracker::new(),
            shield: shield::ShieldGatewayRuntime::new(
                cfg.shield_mode,
                cfg.shield_build_key.clone(),
                cfg.shield_challenge_min_ms,
                cfg.shield_challenge_max_ms,
                cfg.shield_challenge_timeout_ms,
                cfg.shield_revoked_build_ids.clone(),
            ),
            anticheat: anticheat_hooks::BusinessAnticheatGuard::new(),
            idempotency: idempotency::IdempotencyStore::new(),
            db_blocking_sem: Arc::new(tokio::sync::Semaphore::new(8)),
        })
    }
}

/// Running handle to the spawned Tokio WebSocket + HTTP Static Gateway.
pub struct RunningGateway {
    pub local_addr: SocketAddr,
    pub state: Arc<GatewayState>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    bg_shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
}

impl RunningGateway {
    pub async fn start(cfg: GatewayConfig) -> std::io::Result<Self> {
        let listener = TcpListener::bind(cfg.bind_addr).await?;
        let local_addr = listener.local_addr()?;
        let state = Arc::new(GatewayState::new(&cfg)?);
        let _ = state.pet_realm.recover_or_spawn_current_wave(
            &state.db,
            &state.data,
            shield::now_unix_ms(),
            true,
        );
        let audit_tx = audit_sink::spawn_audit_batch_writer(
            state.db.clone(),
            state.anticheat.persisted_counter_handle(),
        );
        state.anticheat.attach_audit_sink(audit_tx);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let (bg_shutdown_tx, bg_shutdown_rx) = tokio::sync::watch::channel(false);
        crate::pet_realm::hourly_broadcast::spawn_hourly_ticker_task(
            state.clone(),
            bg_shutdown_rx,
        );
        crate::life_adapter::commission_tx::spawn_commission_expiry_sweeper(
            Arc::new(state.db.clone()),
            state.data.clone(),
        );

        let accept_state = state.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, peer)) => {
                                let st = accept_state.clone();
                                tokio::spawn(async move {
                                    let _ = handle_tcp_connection(stream, peer.ip(), st).await;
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
            bg_shutdown_tx: Some(bg_shutdown_tx),
        })
    }

    pub fn shutdown(mut self) {
        if let Some(tx) = self.bg_shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

