//! Modality B: Combat tutorial tensor & TacticalOracle DPO preference pair contracts.
//!
//! Strictly aligned with `XianArena` `TOKENIZER_SCHEMA_VERSION = 1` and
//! `crates/xianarena/src/oracle/coach.rs` regret grading (`ΔV = actual - optimal`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::GuideError;
use crate::telemetry::{assign_split_bucket, contains_forbidden_pii, DataSourceKind, SplitBucket};

/// Frozen XianArena combat state/action tokenizer schema version (`1`).
pub const TOKENIZER_SCHEMA_VERSION: u32 = 1;

/// Regret-based turn quality grade mirroring `xianarena::oracle::coach::TurnDecisionGrade`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatDecisionGrade {
    /// `ΔV > -1.5%`
    Optimal,
    /// `-4.0% < ΔV <= -1.5%`
    Good,
    /// `-8.0% < ΔV <= -4.0%`
    Mistake,
    /// `ΔV <= -8.0%`
    Blunder,
}

/// DPO / preference optimization pair contrasting TacticalOracle optimal move vs human mistake.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombatDpoPair {
    pub chosen_oracle_action: Value,
    pub rejected_player_action: Value,
    pub regret_delta_v_pct: f32,
    pub attribution_zh: String,
}

/// One combat turn record aligned with `XianArena` (`TOKENIZER_SCHEMA_VERSION = 1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombatTutorialRecord {
    pub tokenizer_schema_version: u32,
    pub game_data_sha256: String,
    pub anon_player_id: String,
    pub split_bucket: SplitBucket,
    pub source_kind: DataSourceKind,
    pub battle_kind: String,
    pub drill_id: Option<String>,
    pub turn: u16,
    pub obs_tensors: Value,
    #[serde(default)]
    pub legal_mask: Vec<bool>,
    pub player_action: Value,
    pub oracle_policy_pi: Vec<f32>,
    pub oracle_value_v: f32,
    pub regret_delta_v_pct: f32,
    pub decision_grade: CombatDecisionGrade,
    pub dpo_pair: Option<CombatDpoPair>,
}

/// Input arguments for [`build_combat_tutorial_record`].
#[derive(Debug, Clone)]
pub struct CombatTutorialInput {
    pub game_data_sha256: String,
    pub anon_player_id: String,
    pub source_kind: DataSourceKind,
    pub battle_kind: String,
    pub drill_id: Option<String>,
    pub turn: u16,
    pub obs_tensors: Value,
    pub legal_mask: Vec<bool>,
    pub player_action: Value,
    pub oracle_action: Value,
    pub oracle_policy_pi: Vec<f32>,
    pub oracle_value_v: f32,
    pub regret_delta_v_pct: f32,
    pub attribution_zh: String,
}

/// Pure constructor building & validating a PII-free, tokenizer-v1 [`CombatTutorialRecord`].
pub fn build_combat_tutorial_record(
    input: CombatTutorialInput,
) -> Result<CombatTutorialRecord, GuideError> {
    let split_bucket = assign_split_bucket(&input.anon_player_id);
    let decision_grade = classify_regret_grade(input.regret_delta_v_pct);
    let dpo_pair = build_dpo_pair_if_regretful(
        input.oracle_action,
        input.player_action.clone(),
        input.regret_delta_v_pct,
        input.attribution_zh,
    );
    let rec = CombatTutorialRecord {
        tokenizer_schema_version: TOKENIZER_SCHEMA_VERSION,
        game_data_sha256: input.game_data_sha256,
        anon_player_id: input.anon_player_id,
        split_bucket,
        source_kind: input.source_kind,
        battle_kind: input.battle_kind,
        drill_id: input.drill_id,
        turn: input.turn,
        obs_tensors: input.obs_tensors,
        legal_mask: input.legal_mask,
        player_action: input.player_action,
        oracle_policy_pi: input.oracle_policy_pi,
        oracle_value_v: input.oracle_value_v,
        regret_delta_v_pct: input.regret_delta_v_pct,
        decision_grade,
        dpo_pair,
    };
    validate_combat_tutorial_record(&rec)?;
    Ok(rec)
}

/// Pure invariant validator enforcing tokenizer v1, simplex policy, bounded value, and zero PII.
pub fn validate_combat_tutorial_record(rec: &CombatTutorialRecord) -> Result<(), GuideError> {
    if rec.tokenizer_schema_version != TOKENIZER_SCHEMA_VERSION {
        return Err(GuideError::TelemetryInvariant(format!(
            "tokenizer_schema_version must be {TOKENIZER_SCHEMA_VERSION}"
        )));
    }
    if rec.anon_player_id.len() != 64 || !rec.anon_player_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(GuideError::TelemetryInvariant(
            "anon_player_id must be a 64-char SHA-256 hex digest".into(),
        ));
    }
    if rec.turn == 0 || rec.game_data_sha256.trim().is_empty() || rec.battle_kind.trim().is_empty() {
        return Err(GuideError::TelemetryInvariant(
            "turn >= 1, game_data_sha256, and battle_kind must be non-empty".into(),
        ));
    }
    if !rec.oracle_value_v.is_finite() || !(-1.0..=1.0).contains(&rec.oracle_value_v) {
        return Err(GuideError::TelemetryInvariant(
            "oracle_value_v must be finite and within [-1.0, 1.0]".into(),
        ));
    }
    if !rec.regret_delta_v_pct.is_finite() {
        return Err(GuideError::TelemetryInvariant(
            "regret_delta_v_pct must be finite".into(),
        ));
    }
    if !rec.oracle_policy_pi.is_empty() {
        if !rec.legal_mask.is_empty() && rec.legal_mask.len() != rec.oracle_policy_pi.len() {
            return Err(GuideError::TelemetryInvariant(
                "legal_mask length must match oracle_policy_pi length".into(),
            ));
        }
        let sum: f32 = rec.oracle_policy_pi.iter().copied().sum();
        if rec.oracle_policy_pi.iter().any(|&p| !p.is_finite() || p < 0.0) || (sum - 1.0).abs() > 1e-2 {
            return Err(GuideError::TelemetryInvariant(format!(
                "oracle_policy_pi must be a valid probability distribution (sum={sum:.4})"
            )));
        }
    }
    let serialized = serde_json::to_string(rec)
        .map_err(|e| GuideError::TelemetryInvariant(format!("serialize failed: {e}")))?;
    if contains_forbidden_pii(&serialized) {
        return Err(GuideError::TelemetryInvariant(
            "combat telemetry payload contains forbidden PII/secret marker".into(),
        ));
    }
    Ok(())
}

/// Pure regret classifier matching XianArena Coach thresholds.
pub fn classify_regret_grade(delta_v_pct: f32) -> CombatDecisionGrade {
    if delta_v_pct <= -8.0 {
        CombatDecisionGrade::Blunder
    } else if delta_v_pct <= -4.0 {
        CombatDecisionGrade::Mistake
    } else if delta_v_pct <= -1.5 {
        CombatDecisionGrade::Good
    } else {
        CombatDecisionGrade::Optimal
    }
}

/// Automatically build a DPO preference pair whenever human/agent regret crosses `<= -4.0%`.
pub fn build_dpo_pair_if_regretful(
    oracle_action: Value,
    player_action: Value,
    regret_delta_v_pct: f32,
    attribution_zh: impl Into<String>,
) -> Option<CombatDpoPair> {
    if regret_delta_v_pct <= -4.0 && oracle_action != player_action {
        Some(CombatDpoPair {
            chosen_oracle_action: oracle_action,
            rejected_player_action: player_action,
            regret_delta_v_pct,
            attribution_zh: attribution_zh.into(),
        })
    } else {
        None
    }
}
