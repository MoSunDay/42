//! Declarative TOML policy configuration & fail-fast validation for the
//! Agent Daily-Squad World-recruitment orchestrator (strictly zero credentials).

use std::path::Path;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::WORLD_RECRUIT_COOLDOWN_MS;

use super::SquadFsmConfig;

/// Execution lifecycle mode for `agent-fleet daily-squad`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DailySquadRunMode {
    /// Complete one daily-squad cycle and exit cleanly with JSON telemetry.
    #[default]
    Once,
    /// Continuously repeat cycles on `daemon_cycle_interval_secs` until shutdown signal.
    Daemon,
}

/// Declarative TOML policy governing Agent World recruitment, anti-livelock parameters,
/// daily priority queue, fault-recovery grace periods, and rate-limited wakeup caps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailySquadPolicyConfig {
    pub run_mode: DailySquadRunMode,
    pub daemon_cycle_interval_secs: u64,
    pub max_run_duration_secs: u64,
    pub account_prefix: String,
    pub char_name_prefix: String,
    pub initial_map: String,
    pub priority_activities: Vec<String>,
    pub include_pvp_activities: bool,
    pub target_party_size: u8,
    pub min_depart_size: u8,
    pub shout_cooldown_secs: u64,
    pub fill_timeout_secs: u64,
    pub leader_jitter_max_ms: i64,
    pub max_leader_ratio: f32,
    pub offline_kick_grace_secs: u64,
    pub max_retries_per_activity: u8,
    pub formation_preset_id: String,
    pub human_priority_bonus: i32,
    pub reconnect_max_attempts: u8,
    pub max_llm_concurrency: usize,
    pub llm_qps_limit: f64,
}

impl Default for DailySquadPolicyConfig {
    fn default() -> Self {
        Self {
            run_mode: DailySquadRunMode::Once,
            daemon_cycle_interval_secs: 300,
            max_run_duration_secs: 180,
            account_prefix: "daily_squad".into(),
            char_name_prefix: "仙盟行者".into(),
            initial_map: "M01".into(),
            priority_activities: vec![
                "five_peaks_purge".into(),
                "star_mansions".into(),
                "nine_heavens_tower".into(),
                "dao_sparring".into(),
                "taixu_labyrinth".into(),
            ],
            include_pvp_activities: false,
            target_party_size: 5,
            min_depart_size: 3,
            shout_cooldown_secs: 16,
            fill_timeout_secs: 45,
            leader_jitter_max_ms: 4_000,
            max_leader_ratio: 0.25,
            offline_kick_grace_secs: 12,
            max_retries_per_activity: 3,
            formation_preset_id: "spearhead_rush".into(),
            human_priority_bonus: 25,
            reconnect_max_attempts: 3,
            max_llm_concurrency: 4,
            llm_qps_limit: 5.0,
        }
    }
}

/// Pure fail-fast validation checking every field against authoritative `GameData`
/// and server anti-spam / party-size invariants.
pub fn validate_policy(cfg: &DailySquadPolicyConfig, data: &GameData) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    let min_shout_secs = (WORLD_RECRUIT_COOLDOWN_MS / 1_000) as u64;

    if cfg.priority_activities.is_empty() {
        errs.push("priority_activities must contain at least 1 valid activity ID".into());
    } else {
        for aid in &cfg.priority_activities {
            if data.activity(aid).is_none() {
                errs.push(format!("unknown activity ID in priority_activities: '{aid}'"));
            }
        }
    }

    if cfg.shout_cooldown_secs < min_shout_secs {
        errs.push(format!(
            "shout_cooldown_secs ({}) must be >= {min_shout_secs}s server World recruit cooldown",
            cfg.shout_cooldown_secs
        ));
    }
    if !(0.0 < cfg.max_leader_ratio && cfg.max_leader_ratio <= 1.0) {
        errs.push(format!(
            "max_leader_ratio ({}) must be in (0.0, 1.0]",
            cfg.max_leader_ratio
        ));
    }
    if cfg.target_party_size == 0 || cfg.target_party_size > 5 {
        errs.push(format!(
            "target_party_size ({}) must be within 1..=5",
            cfg.target_party_size
        ));
    }
    if cfg.min_depart_size == 0 || cfg.min_depart_size > cfg.target_party_size {
        errs.push(format!(
            "min_depart_size ({}) must be within 1..=target_party_size ({})",
            cfg.min_depart_size, cfg.target_party_size
        ));
    }
    if cfg.fill_timeout_secs < 3 {
        errs.push("fill_timeout_secs must be >= 3".into());
    }
    if cfg.leader_jitter_max_ms < 200 {
        errs.push("leader_jitter_max_ms must be >= 200".into());
    }
    if cfg.offline_kick_grace_secs < 1 {
        errs.push("offline_kick_grace_secs must be >= 1".into());
    }
    if cfg.max_run_duration_secs < 5 {
        errs.push("max_run_duration_secs must be >= 5".into());
    }
    if cfg.max_retries_per_activity == 0 {
        errs.push("max_retries_per_activity must be >= 1".into());
    }
    if cfg.account_prefix.trim().is_empty() {
        errs.push("account_prefix must not be empty".into());
    }
    if data.formation_preset(&cfg.formation_preset_id).is_none() {
        errs.push(format!(
            "unknown formation_preset_id: '{}'",
            cfg.formation_preset_id
        ));
    }
    if !data.maps.maps.iter().any(|m| m.id == cfg.initial_map) {
        errs.push(format!("unknown initial_map: '{}'", cfg.initial_map));
    }
    if cfg.max_llm_concurrency == 0 || cfg.llm_qps_limit <= 0.0 {
        errs.push("max_llm_concurrency and llm_qps_limit must be positive".into());
    }

    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

/// Pure TOML parser + fail-fast validator.
pub fn parse_policy_toml(toml_str: &str, data: &GameData) -> Result<DailySquadPolicyConfig, String> {
    let cfg: DailySquadPolicyConfig =
        toml::from_str(toml_str).map_err(|e| format!("failed to parse daily squad policy TOML: {e}"))?;
    validate_policy(&cfg, data).map_err(|errs| format!("invalid daily squad policy:\n- {}", errs.join("\n- ")))?;
    Ok(cfg)
}

/// Load and validate a declarative TOML policy file from disk.
pub fn load_policy_file(path: &Path, data: &GameData) -> Result<DailySquadPolicyConfig, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read policy file {}: {e}", path.display()))?;
    parse_policy_toml(&raw, data)
}

/// Pure projection mapping validated `DailySquadPolicyConfig` into `SquadFsmConfig`.
pub fn to_fsm_config(cfg: &DailySquadPolicyConfig) -> SquadFsmConfig {
    SquadFsmConfig {
        priority_activities: cfg.priority_activities.clone(),
        include_pvp_activities: cfg.include_pvp_activities,
        target_party_size: cfg.target_party_size,
        min_depart_size: cfg.min_depart_size,
        shout_cooldown_ms: (cfg.shout_cooldown_secs as i64).saturating_mul(1_000),
        fill_timeout_ms: (cfg.fill_timeout_secs as i64).saturating_mul(1_000),
        leader_jitter_max_ms: cfg.leader_jitter_max_ms,
        max_leader_ratio: cfg.max_leader_ratio,
        offline_kick_grace_ms: (cfg.offline_kick_grace_secs as i64).saturating_mul(1_000),
        max_retries_per_activity: cfg.max_retries_per_activity,
        formation_preset_id: cfg.formation_preset_id.clone(),
        human_priority_bonus: cfg.human_priority_bonus,
    }
}
