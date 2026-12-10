use std::path::PathBuf;

use agent_fleet::{
    format_acceptance_report_md, run_ecosystem_acceptance_audit, EcosystemAuditConfig, FleetConfig,
    HeadlessClientPool, DEFAULT_TARGET_ONLINE_AGENTS,
};
use clap::{Parser, ValueEnum};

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

#[derive(Debug, Parser)]
#[command(
    name = "agent-fleet",
    version,
    about = "1,000+ headless agent client pool, OpenCoder wakeup orchestrator & ecosystem acceptance runner"
)]
struct FleetCli {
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
