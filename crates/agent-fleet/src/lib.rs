//! Headless client pool (`HeadlessClientPool`), rate-limited priority OpenCoder wakeup
//! scheduler (`WakeupScheduler`), and full-stack 1,000-agent ecosystem & Human+Agent Hybrid Guild
//! War acceptance harness (`ecosystem`).

pub mod ecosystem;
pub mod pool;
pub mod scheduler;

pub use ecosystem::{
    format_acceptance_report_md, run_ecosystem_acceptance_audit, ComputeBudgetBill,
    Ecosystem24hTelemetry, EcosystemAcceptanceReport, EcosystemAuditConfig,
    HybridGuildWarTelemetry, LatencySummary, MarketWaveTelemetry,
};
pub use pool::{
    detect_safe_ws_concurrency, FleetConfig, FleetMetricsSnapshot, HeadlessAgentState,
    HeadlessClientPool, MAX_MEMORY_BUDGET_KB_PER_AGENT,
};
pub use scheduler::{SchedulerMetrics, WakeupPriority, WakeupRequest, WakeupScheduler};

pub const DEFAULT_TARGET_ONLINE_AGENTS: usize = 1000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_target_is_1000_plus() {
        assert!(DEFAULT_TARGET_ONLINE_AGENTS >= 1000);
        assert!(
            std::mem::size_of::<HeadlessAgentState>() < MAX_MEMORY_BUDGET_KB_PER_AGENT * 1024
        );
    }
}
