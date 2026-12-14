use std::path::PathBuf;

use agent_fleet::daily_squad::{
    load_policy_file, run_daily_squad_fleet, DailySquadPolicyConfig, DailySquadRunMode,
};
use agent_fleet::{
    format_acceptance_report_md, run_ecosystem_acceptance_audit, EcosystemAuditConfig, FleetConfig,
    HeadlessClientPool, DEFAULT_TARGET_ONLINE_AGENTS,
};
use clap::{Parser, Subcommand, ValueEnum};
use game_data::GameData;
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum FleetMode {
    /// Connect to an external running `game-server` and drive `N` headless agents.
    Fleet,
    /// Run full 1,000-agent live ecosystem stress test + Human+Agent Hybrid Guild War audit.
    EcosystemAudit,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Markdown,
    Json,
}

#[derive(Debug, Subcommand)]
enum FleetSubcommand {
    /// Run engineered event-driven Agents that shout in World chat, form 5-player squads,
    /// configure formations, and complete daily tasks automatically.
    DailySquad {
        /// Target game-server address (`host:port` or `ws://host:port/ws`)
        #[arg(long, default_value = "127.0.0.1:8080")]
        server: String,
        /// Number of balanced-sect headless agents to launch
        #[arg(long, default_value_t = 20)]
        agents: usize,
        /// Optional declarative TOML policy file path (validated fail-fast against GameData)
        #[arg(long)]
        policy: Option<PathBuf>,
        /// Optional JSON output path for `DailySquadMetricsSnapshot`
        #[arg(long)]
        metrics_out: Option<PathBuf>,
        /// Run a single daily cycle and exit (overrides TOML `run_mode`)
        #[arg(long, conflicts_with = "daemon")]
        once: bool,
        /// Run continuously on `daemon_cycle_interval_secs` until Ctrl+C (overrides TOML `run_mode`)
        #[arg(long, conflicts_with = "once")]
        daemon: bool,
        /// Environment variable name holding fleet account password (no plaintext credentials in CLI/TOML)
        #[arg(long, default_value = "XIANMENG_FLEET_PASS")]
        password_env: String,
    },
}

#[derive(Debug, Parser)]
#[command(
    name = "agent-fleet",
    version,
    about = "1,000+ headless agent client pool, OpenCoder wakeup orchestrator & Daily Squad runner"
)]
struct FleetCli {
    #[command(subcommand)]
    command: Option<FleetSubcommand>,
    #[arg(long, value_enum, default_value_t = FleetMode::Fleet)]
    mode: FleetMode,
    #[arg(long, default_value = "127.0.0.1:8080")]
    server: String,
    #[arg(long, default_value_t = DEFAULT_TARGET_ONLINE_AGENTS)]
    agents: usize,
    #[arg(long, default_value_t = 1024)]
    max_ws: usize,
    #[arg(long, default_value_t = 16)]
    max_llm_concurrency: usize,
    #[arg(long, default_value_t = 20.0)]
    llm_qps: f64,
    #[arg(long, default_value_t = 24)]
    battles: usize,
    #[arg(long, value_enum, default_value_t = OutputFormat::Markdown)]
    format: OutputFormat,
    #[arg(long)]
    out: Option<PathBuf>,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let cli = FleetCli::parse();
    if let Some(FleetSubcommand::DailySquad {
        server,
        agents,
        policy,
        metrics_out,
        once,
        daemon,
        password_env,
    }) = cli.command
    {
        run_daily_squad_cmd(server, agents, policy, metrics_out, once, daemon, password_env).await;
        return;
    }

    match cli.mode {
        FleetMode::Fleet => {
            let pool = HeadlessClientPool::new(FleetConfig {
                server_addr: cli.server,
                agent_count: cli.agents,
                max_concurrent_ws: cli.max_ws,
                max_concurrent_llm_sessions: cli.max_llm_concurrency,
                llm_qps_limit: cli.llm_qps,
                concurrent_5v5_battles: cli.battles,
                ..Default::default()
            });
            let metrics = pool.run_fleet_cycle(false).await;
            println!("{}", serde_json::to_string_pretty(&metrics).unwrap());
        }
        FleetMode::EcosystemAudit => {
            let report = run_ecosystem_acceptance_audit(&EcosystemAuditConfig {
                agent_count: cli.agents,
                concurrent_5v5_battles: cli.battles,
                ..Default::default()
            })
            .await;
            let rendered = match cli.format {
                OutputFormat::Markdown => format_acceptance_report_md(&report),
                OutputFormat::Json => serde_json::to_string_pretty(&report).unwrap(),
            };
            if let Some(out) = cli.out {
                if let Some(parent) = out.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).unwrap();
                    }
                }
                std::fs::write(&out, &rendered).unwrap();
                eprintln!(
                    "ecosystem acceptance report written to {} (passed={}, agents={}/{}, p99={:.2}ms, daily_cost=${:.2}, redline_violations={})",
                    out.display(),
                    report.all_acceptance_gates_passed,
                    report.fleet.online_agents,
                    report.fleet.target_agents,
                    report.latency.p99_ms,
                    report.compute_bill.estimated_daily_cost_usd,
                    report.redline_violations,
                );
            } else {
                println!("{rendered}");
            }
        }
    }
}

async fn run_daily_squad_cmd(
    server: String,
    agents: usize,
    policy_path: Option<PathBuf>,
    metrics_out: Option<PathBuf>,
    once: bool,
    daemon: bool,
    password_env: String,
) {
    let data = GameData::load_embedded().expect("failed to load embedded GameData");
    let mut policy = match policy_path {
        Some(p) => match load_policy_file(&p, &data) {
            Ok(cfg) => cfg,
            Err(e) => {
                eprintln!("ERROR: {e}");
                std::process::exit(2);
            }
        },
        None => DailySquadPolicyConfig::default(),
    };
    if once {
        policy.run_mode = DailySquadRunMode::Once;
    } else if daemon {
        policy.run_mode = DailySquadRunMode::Daemon;
    }

    let password = match std::env::var(&password_env) {
        Ok(pw) if !pw.is_empty() => pw,
        _ => {
            eprintln!(
                "ERROR: missing fleet password in environment variable '{password_env}'. Export it before running."
            );
            std::process::exit(2);
        }
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            let _ = shutdown_tx.send(true);
        }
    });

    match run_daily_squad_fleet(&server, agents, &policy, &password, shutdown_rx).await {
        Ok(report) => {
            let rendered = serde_json::to_string_pretty(&report.metrics).unwrap();
            if let Some(out) = metrics_out {
                if let Some(parent) = out.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).unwrap();
                    }
                }
                std::fs::write(&out, &rendered).unwrap();
            }
            println!("{rendered}");
        }
        Err(e) => {
            eprintln!("ERROR: {e}");
            std::process::exit(1);
        }
    }
}
