//! Structured single-JSON automation CLI and blocking event waiter for OpenCoder Agents.
//!
//! Exit code contract:
//! - `0`: Success (or `events wait` clean timeout)
//! - `1`: Network / transport / local I/O error
//! - `2`: Authoritative business / redline rejection (`ServerMsg::Error`)
//! - `3`: Blocking `events wait` matched a subscribed high-value `AgentAlert` interrupt

pub mod agent_loop;
pub mod cli;
pub mod output;
pub mod playbook;
pub mod runner;
pub mod transport;

pub use agent_loop::{
    find_persona, load_personas, run_strategic_agent_loop, validate_no_micro_management,
    AgentLoopConfig, AgentLoopSummary, AgentPersona, OpenCoderCliBackend,
    PersonaStrategicReasoner, RollingAgentMemory, StrategicDecisionBackend, StrategicTurnPlan,
    XIANMENG_PERSONAS_JSON, XIANMENG_SKILL_MD,
};
pub use cli::{AgentAction, AutoAction, CliArgs, CliCommand};
pub use output::{
    build_compact_state_summary, cli_json_schema, estimate_tokens, CliErrorDetail, CliExitCode,
    CliOutput,
};
pub use playbook::{AmbushPolicy, TaixuStrategy, WarPrepPlan};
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
        assert_eq!(schema["exit_codes"]["0"].is_string(), true);
        assert_eq!(schema["exit_codes"]["3"].is_string(), true);
    }
}
