//! Headless client pool (`HeadlessClientPool`), rate-limited priority OpenCoder wakeup
//! scheduler (`WakeupScheduler`), and full-stack 1,000-agent ecosystem & Human+Agent Hybrid Guild
//! War acceptance harness (`ecosystem`).

pub mod ecosystem;
pub mod item_prep;
pub mod party_coord;
pub mod pet_prep;
pub mod pool;
pub mod scheduler;

pub use ecosystem::{
    format_acceptance_report_md, run_ecosystem_acceptance_audit, ComputeBudgetBill,
    Ecosystem24hTelemetry, EcosystemAcceptanceReport, EcosystemAuditConfig,
    HybridGuildWarTelemetry, LatencySummary, MarketWaveTelemetry,
};
pub use item_prep::{
    plan_pre_war_item_prep, summarize_fleet_item_prep, FleetItemPrepSummary, ItemPrepPolicy,
    ItemWarPrepPlan, ITEM_BURN_RENEWAL_ELIXIR, ITEM_PET_UPGRADE_PILL, ITEM_PRIME_ESSENCE,
};
pub use party_coord::{
    build_party_squad_plan, compile_leader_formation_commands, compile_leader_setup_commands,
    FleetPartyArchetype, PartySquadPlan,
};
pub use pet_prep::{
    plan_pre_war_pet_prep, summarize_fleet_pet_prep, FleetPetPrepSummary, PetWarPrepPlan,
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
        const { assert!(DEFAULT_TARGET_ONLINE_AGENTS >= 1000) };
        assert!(
            std::mem::size_of::<HeadlessAgentState>() < MAX_MEMORY_BUDGET_KB_PER_AGENT * 1024
        );
    }
}
