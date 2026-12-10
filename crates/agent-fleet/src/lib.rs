//! Headless client pool (`HeadlessClientPool`) and rate-limited priority OpenCoder wakeup
//! scheduler (`WakeupScheduler`) engineered for 1,000+ concurrent online agents.

pub mod pool;
pub mod scheduler;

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
