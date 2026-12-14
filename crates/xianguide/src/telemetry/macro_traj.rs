//! Modality A: Macro progression & build-decision trajectory contracts (`MacroGuideTrajectory`).
//!
//! Captures out-of-battle character lifecycle decisions (sect choice, talent allocation,
//! life-skill selection, equipment forge/gem/enlightenment, pet capture/book/fusion,
//! artifact loadout, formation & daily activity planning) for SFT / BC / Offline RL.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::GuideError;
use crate::telemetry::{assign_split_bucket, contains_forbidden_pii, DataSourceKind, SplitBucket};
use crate::GUIDE_SCHEMA_VERSION;

/// One structured macro decision transition emitted during newbie guide progression.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroDecisionStep {
    pub schema_version: u32,
    pub game_data_sha256: String,
    pub anon_player_id: String,
    pub split_bucket: SplitBucket,
    pub source_kind: DataSourceKind,
    pub guide_step_id: String,
    pub obs_snapshot: Value,
    pub legal_action_space: Vec<String>,
    pub chosen_action: Value,
    pub decision_latency_ms: u64,
    pub hint_opened: bool,
    pub post_obs_delta: Value,
    pub shaped_reward: f32,
    pub timestamp_ms: i64,
}

/// Input arguments for [`build_macro_decision_step`].
#[derive(Debug, Clone)]
pub struct MacroStepInput {
    pub game_data_sha256: String,
    pub anon_player_id: String,
    pub source_kind: DataSourceKind,
    pub guide_step_id: String,
    pub obs_snapshot: Value,
    pub legal_action_space: Vec<String>,
    pub chosen_action: Value,
    pub decision_latency_ms: u64,
    pub hint_opened: bool,
    pub post_obs_delta: Value,
    pub shaped_reward: f32,
    pub timestamp_ms: i64,
}

/// Purely construct and validate a leak-free, PII-scrubbed [`MacroDecisionStep`].
pub fn build_macro_decision_step(input: MacroStepInput) -> Result<MacroDecisionStep, GuideError> {
    let split_bucket = assign_split_bucket(&input.anon_player_id);
    let record = MacroDecisionStep {
        schema_version: GUIDE_SCHEMA_VERSION,
        game_data_sha256: input.game_data_sha256,
        anon_player_id: input.anon_player_id,
        split_bucket,
        source_kind: input.source_kind,
        guide_step_id: input.guide_step_id,
        obs_snapshot: input.obs_snapshot,
        legal_action_space: input.legal_action_space,
        chosen_action: input.chosen_action,
        decision_latency_ms: input.decision_latency_ms,
        hint_opened: input.hint_opened,
        post_obs_delta: input.post_obs_delta,
        shaped_reward: input.shaped_reward,
        timestamp_ms: input.timestamp_ms,
    };
    validate_macro_step(&record)?;
    Ok(record)
}

/// Enforce non-empty version/player metadata, finite reward, and zero PII leakage.
pub fn validate_macro_step(step: &MacroDecisionStep) -> Result<(), GuideError> {
    if step.anon_player_id.len() != 64 || !step.anon_player_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(GuideError::TelemetryInvariant(
            "anon_player_id must be a 64-char SHA-256 hex digest".into(),
        ));
    }
    if step.game_data_sha256.trim().is_empty() || step.guide_step_id.trim().is_empty() {
        return Err(GuideError::TelemetryInvariant(
            "game_data_sha256 and guide_step_id must be non-empty".into(),
        ));
    }
    if !step.shaped_reward.is_finite() {
        return Err(GuideError::TelemetryInvariant(
            "shaped_reward must be finite".into(),
        ));
    }
    let serialized = serde_json::to_string(step)
        .map_err(|e| GuideError::TelemetryInvariant(format!("serialize failed: {e}")))?;
    if contains_forbidden_pii(&serialized) {
        return Err(GuideError::TelemetryInvariant(
            "macro telemetry payload contains forbidden PII/secret marker".into(),
        ));
    }
    Ok(())
}
