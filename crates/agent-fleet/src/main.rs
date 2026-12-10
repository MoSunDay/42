use agent_fleet::{FleetConfig, HeadlessClientPool, DEFAULT_TARGET_ONLINE_AGENTS};
use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    name = "agent-fleet",
    version,
    about = "1,000+ headless agent client pool & rate-limited OpenCoder wakeup orchestrator"
)]
struct FleetCli {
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
    #[arg(long, default_value_t = 20)]
    battles: usize,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let cli = FleetCli::parse();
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
