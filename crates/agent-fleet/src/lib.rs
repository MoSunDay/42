//! Headless client pool (`HeadlessClientPool`), rate-limited priority OpenCoder wakeup
//! scheduler (`WakeupScheduler`), and full-stack 1,000-agent ecosystem & Human+Agent Hybrid Guild
//! War acceptance harness (`ecosystem`).

pub mod challenge_tier_prep;
pub mod daily_squad;
pub mod ecosystem;
pub mod guide_cold_start;
mod guide_cold_start_io;
pub mod guide_personas;
pub mod item_prep;
pub mod life_prep;
pub mod party_coord;
pub mod pet_prep;
pub mod pet_realm_hunt;
pub mod pool;
pub mod scheduler;

pub use ecosystem::{
    format_acceptance_report_md, run_ecosystem_acceptance_audit, ComputeBudgetBill,
    Ecosystem24hTelemetry, EcosystemAcceptanceReport, EcosystemAuditConfig,
    HybridGuildWarTelemetry, LatencySummary, MarketWaveTelemetry,
};
pub use life_prep::{
    assign_balanced_profession, plan_agent_life_cycle, summarize_fleet_life_plans,
    AgentLifePlaybookPlan, FleetLifePrepSummary, LifeFleetPolicy, ALL_FOUR_TRACKS,
    ITEM_ESSENCE_MINOR, ITEM_HEAL_PILL_BING, ITEM_VIGOR_TALISMAN,
};
pub use guide_cold_start::{run_six_persona_cold_start_batch, ColdStartBatchSummary, PersonaGraduationReceipt};
pub use guide_personas::{build_guide_persona_profile, GuidePersonaProfile, NewbieGuidePersonaKind, ALL_SIX_GUIDE_PERSONAS};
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
pub use pet_realm_hunt::{
    plan_pet_realm_hunt, summarize_fleet_pet_realm_hunt, FleetPetRealmHuntSummary, PetRealmHuntPlan,
    JADE_NET_ITEM_ID, ROPE_ITEM_ID,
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
