//! Authoritative production CLI entrypoint for `game-server` (《仙盟斩道》).
//!
//! Supports:
//! - `game-server serve --config server.toml` (default when no subcommand is passed)
//! - `game-server backup --db data/xianmeng.sqlite --out backups/snapshot.sqlite`
//! - `game-server check-config --config server.toml`

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use game_data::GameData;
use game_server::config::ServerConfig;
use game_server::db::Database;
use game_server::net::RunningGateway;

#[derive(Debug, Parser)]
#[command(
    name = "game-server",
    version,
    about = "《仙盟斩道》纯 Rust 权威 MMO 服务端（WebSocket 二进制网关 + SQLite WAL + WASM 静态托管）"
)]
struct Cli {
    /// Path to `server.toml` configuration file (used when running directly or with `serve`).
    #[arg(long, global = true, default_value = "server.toml")]
    config: PathBuf,

    /// Optional listen address override (e.g. `0.0.0.0:8080` or `127.0.0.1:9000`).
    #[arg(long, global = true)]
    bind: Option<String>,

    /// Optional SQLite database path override (`:memory:` for ephemeral testing).
    #[arg(long, global = true)]
    db: Option<String>,

    /// Optional WASM `web-client` static hosting directory override.
    #[arg(long, global = true)]
    web_root: Option<String>,

    /// Optional procedural `assets/` directory override.
    #[arg(long, global = true)]
    assets_root: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the authoritative WebSocket + HTTP/WASM static hosting gateway.
    Serve,
    /// Perform an online atomic SQLite WAL hot backup (`VACUUM INTO`) without stopping the server.
    Backup {
        /// Source SQLite database path (defaults to `storage.db_path` in `server.toml`).
        #[arg(long)]
        source: Option<PathBuf>,
        /// Destination backup file path.
        #[arg(long)]
        out: PathBuf,
    },
    /// Validate `server.toml` and all embedded `game-data` redlines, then exit.
    CheckConfig,
}

fn load_effective_config(cli: &Cli) -> Result<(ServerConfig, PathBuf), String> {
    let (mut cfg, base_dir) = if cli.config.exists() {
        let cfg = ServerConfig::load_file(&cli.config)?;
        let dir = cli
            .config
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        (cfg, dir)
    } else {
        (ServerConfig::default(), PathBuf::from("."))
    };

    if let Some(bind) = &cli.bind {
        cfg.network.bind_addr = bind.clone();
    }
    if let Some(db) = &cli.db {
        cfg.storage.db_path = db.clone();
    }
    if let Some(web) = &cli.web_root {
        cfg.hosting.web_root = web.clone();
    }
    if let Some(assets) = &cli.assets_root {
        cfg.hosting.assets_root = assets.clone();
    }
    Ok((cfg, base_dir))
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let (cfg, base_dir) = load_effective_config(&cli)?;

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(cfg.logging.level.clone()));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .try_init();

    match cli.command.unwrap_or(Commands::Serve) {
        Commands::CheckConfig => {
            let gw_cfg = cfg.to_gateway_config(&base_dir)?;
            let data = GameData::load_embedded()?;
            println!(
                "CONFIG_OK: bind={} db={:?} web_root={:?} assets_root={:?} maps={} classes={} artifacts={}",
                gw_cfg.bind_addr,
                gw_cfg.db_path,
                gw_cfg.web_root,
                gw_cfg.assets_root,
                data.maps.maps.len(),
                data.classes.classes.len(),
                data.artifacts.artifacts.len(),
            );
        }
        Commands::Backup { source, out } => {
            let src = source.unwrap_or_else(|| {
                let p = PathBuf::from(&cfg.storage.db_path);
                if p.is_absolute() {
                    p
                } else {
                    base_dir.join(p)
                }
            });
            let db = Database::open(&src)?;
            let backed = db.hot_backup_to(&out)?;
            let bytes = std::fs::metadata(&backed)?.len();
            println!(
                r#"{{"ok":true,"source":"{}","backup":"{}","bytes":{}}}"#,
                src.display(),
                backed.display(),
                bytes
            );
        }
        Commands::Serve => {
            let gw_cfg = cfg.to_gateway_config(&base_dir)?;
            let gw = RunningGateway::start(gw_cfg.clone()).await?;
            println!("============================================================");
            println!("  {} READY", game_server::server_banner());
            println!("  WebSocket : ws://{}/ws", gw.local_addr);
            println!("  Browser   : http://{}/", gw.local_addr);
            println!("  Health    : http://{}/health", gw.local_addr);
            println!("  Metrics   : http://{}/metrics", gw.local_addr);
            println!("  Honors    : http://{}/honors", gw.local_addr);
            println!(
                "  GuildWar  : cron='{}' admin_endpoints={}",
                cfg.guild_war.schedule_cron,
                gw_cfg.admin_token.is_some()
            );
            println!("  Storage   : {:?} (backups: {})", gw_cfg.db_path, gw_cfg.backup_dir.display());
            println!("============================================================");

            tokio::signal::ctrl_c().await?;
            println!("Received Ctrl-C, shutting down gracefully...");
            gw.shutdown();
        }
    }

    Ok(())
}
