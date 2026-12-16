//! Structured single-JSON automation CLI and blocking event waiter for OpenCoder Agents.
//!
//! Exit code contract:
//! - `0`: Success (or `events wait` clean timeout)
//! - `1`: Network / transport / local I/O error
//! - `2`: Authoritative business / redline rejection (`ServerMsg::Error`)
//! - `3`: Blocking `events wait` matched a subscribed high-value `AgentAlert` interrupt

pub mod agent_loop;
pub mod cli;
pub mod cli_item;
pub mod cli_challenge;
pub mod cli_daily_squad;
pub mod cli_guide;
pub mod cli_npc_bond;
pub mod cli_life;
pub mod cli_pet_realm;
pub mod output;
pub mod playbook;
pub mod playbook_challenge;
pub mod playbook_items;
pub mod playbook_pet_realm;
pub mod runner;
pub mod transport;

pub use agent_loop::{
    find_persona, load_personas, run_strategic_agent_loop, validate_no_micro_management,
    AgentLoopConfig, AgentLoopSummary, AgentPersona, OpenCoderCliBackend,
    PersonaStrategicReasoner, RollingAgentMemory, StrategicDecisionBackend, StrategicTurnPlan,
    XIANMENG_PERSONAS_JSON, XIANMENG_SKILL_MD,
};
pub use cli::{AgentAction, AutoAction, ChatAction, CliArgs, CliCommand, DailyAction, PartyAction};
pub use cli_guide::GuideAction;
pub use cli_npc_bond::NpcAction;
pub use cli_item::ItemAction;
pub use cli_challenge::{parse_challenge_kind, parse_challenge_star, ChallengeAction};
pub use cli_life::{LifeAction, LifeCommissionAction, LifeTalismanAction};
pub use cli_pet_realm::{parse_unit_ref, BattleAction, PetRealmAction};
pub use output::{
    build_compact_state_summary, cli_json_schema, estimate_tokens, CliErrorDetail, CliExitCode,
    CliOutput,
};
pub use playbook::{AmbushPolicy, TaixuStrategy, WarPrepPlan};
pub use playbook_items::{SurplusMarketStep, WarPrepItemHooks};
pub use runner::execute_cli;
pub use transport::{CliWsClient, SavedSession};

pub fn cli_version_json() -> String {
    serde_json::json!({
        "name": "xianmeng-cli",
        "protocol_version": shared_proto::PROTOCOL_VERSION,
        "ok": true
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_outputs_valid_single_json() {
        let v: serde_json::Value = serde_json::from_str(&cli_version_json()).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["protocol_version"], shared_proto::PROTOCOL_VERSION);
        let schema = cli_json_schema();
        assert!(schema["exit_codes"]["0"].is_string());
        assert!(schema["exit_codes"]["3"].is_string());
    }
}
