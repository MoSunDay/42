//! Golden JSON Schema descriptors and pure runtime JSON contract validators for all three
//! XianGuide AI training data modalities (Macro Trajectory, Combat Pair/DPO, Rule-KB / SFT).

use serde_json::{json, Value};

use crate::error::GuideError;
use crate::telemetry::{
    contains_forbidden_pii, RULE_KB_SCHEMA_VERSION, TOKENIZER_SCHEMA_VERSION,
};
use crate::GUIDE_SCHEMA_VERSION;

/// Export Draft-2020-12 Golden JSON Schemas for all 3 AI training modalities.
pub fn export_all_golden_schemas() -> Value {
    json!({
        "bundle_schema_version": GUIDE_SCHEMA_VERSION,
        "combat_tokenizer_schema_version": TOKENIZER_SCHEMA_VERSION,
        "rule_kb_schema_version": RULE_KB_SCHEMA_VERSION,
        "schemas": {
            "macro_decision_step": {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "title": "MacroDecisionStep",
                "type": "object",
                "required": [
                    "schema_version", "game_data_sha256", "anon_player_id", "split_bucket",
                    "source_kind", "guide_step_id", "obs_snapshot", "legal_action_space",
                    "chosen_action", "decision_latency_ms", "hint_opened", "post_obs_delta",
                    "shaped_reward", "timestamp_ms"
                ],
                "properties": {
                    "schema_version": { "type": "integer", "const": GUIDE_SCHEMA_VERSION },
                    "game_data_sha256": { "type": "string", "minLength": 16 },
                    "anon_player_id": { "type": "string", "pattern": "^[0-9a-f]{64}$" },
                    "split_bucket": { "enum": ["train", "val", "test"] },
                    "source_kind": { "enum": ["human_organic", "human_veteran_replay", "agent_fleet_persona", "oracle_synthetic"] },
                    "guide_step_id": { "type": "string", "minLength": 1 },
                    "decision_latency_ms": { "type": "integer", "minimum": 0 },
                    "hint_opened": { "type": "boolean" },
                    "shaped_reward": { "type": "number" }
                }
            },
            "combat_tutorial_record": {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "title": "CombatTutorialRecord",
                "type": "object",
                "required": [
                    "tokenizer_schema_version", "game_data_sha256", "anon_player_id", "split_bucket",
                    "source_kind", "battle_kind", "turn", "obs_tensors", "legal_mask",
                    "player_action", "oracle_policy_pi", "oracle_value_v", "regret_delta_v_pct",
                    "decision_grade"
                ],
                "properties": {
                    "tokenizer_schema_version": { "type": "integer", "const": TOKENIZER_SCHEMA_VERSION },
                    "anon_player_id": { "type": "string", "pattern": "^[0-9a-f]{64}$" },
                    "split_bucket": { "enum": ["train", "val", "test"] },
                    "turn": { "type": "integer", "minimum": 1 },
                    "oracle_value_v": { "type": "number", "minimum": -1.0, "maximum": 1.0 },
                    "decision_grade": { "enum": ["optimal", "good", "mistake", "blunder"] }
                }
            },
            "typed_rule_card": {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "title": "TypedRuleCard",
                "type": "object",
                "required": [
                    "rule_id", "game_data_sha256", "chapter_id", "step_id",
                    "domain", "subject", "relation", "object"
                ]
            },
            "guide_reasoning_sample": {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "title": "GuideReasoningSample",
                "type": "object",
                "required": [
                    "sample_id", "game_data_sha256", "chapter_id", "step_id",
                    "system_context_zh", "question_zh", "counterfactual_prompt_zh",
                    "reasoning_chain_zh", "canonical_answer_zh"
                ]
            }
        }
    })
}

fn require_object_fields<'a>(
    val: &'a Value,
    required: &[&str],
    kind: &str,
) -> Result<&'a serde_json::Map<String, Value>, GuideError> {
    let raw = serde_json::to_string(val)
        .map_err(|e| GuideError::TelemetryInvariant(format!("{kind} serialize error: {e}")))?;
    if contains_forbidden_pii(&raw) {
        return Err(GuideError::TelemetryInvariant(format!(
            "{kind} violated PII/secret redline"
        )));
    }
    let obj = val
        .as_object()
        .ok_or_else(|| GuideError::TelemetryInvariant(format!("{kind} must be JSON object")))?;
    for &field in required {
        if !obj.contains_key(field) {
            return Err(GuideError::TelemetryInvariant(format!(
                "{kind} missing required Golden field '{field}'"
            )));
        }
    }
    Ok(obj)
}

fn verify_anon_hex(obj: &serde_json::Map<String, Value>, kind: &str) -> Result<(), GuideError> {
    let anon = obj
        .get("anon_player_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let ok = anon.len() == 64 && anon.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !ok {
        return Err(GuideError::TelemetryInvariant(format!(
            "{kind}.anon_player_id must be 64 lowercase hex chars"
        )));
    }
    Ok(())
}

/// Pure Golden JSON contract check for Modality A (`MacroDecisionStep`).
pub fn validate_macro_json_contract(val: &Value) -> Result<(), GuideError> {
    const REQ: [&str; 14] = [
        "schema_version",
        "game_data_sha256",
        "anon_player_id",
        "split_bucket",
        "source_kind",
        "guide_step_id",
        "obs_snapshot",
        "legal_action_space",
        "chosen_action",
        "decision_latency_ms",
        "hint_opened",
        "post_obs_delta",
        "shaped_reward",
        "timestamp_ms",
    ];
    let obj = require_object_fields(val, &REQ, "MacroDecisionStep")?;
    verify_anon_hex(obj, "MacroDecisionStep")?;
    if obj.get("schema_version").and_then(Value::as_u64) != Some(u64::from(GUIDE_SCHEMA_VERSION)) {
        return Err(GuideError::TelemetryInvariant(
            "MacroDecisionStep schema_version mismatch".into(),
        ));
    }
    Ok(())
}

/// Pure Golden JSON contract check for Modality B (`CombatTutorialRecord`).
pub fn validate_combat_json_contract(val: &Value) -> Result<(), GuideError> {
    const REQ: [&str; 14] = [
        "tokenizer_schema_version",
        "game_data_sha256",
        "anon_player_id",
        "split_bucket",
        "source_kind",
        "battle_kind",
        "turn",
        "obs_tensors",
        "legal_mask",
        "player_action",
        "oracle_policy_pi",
        "oracle_value_v",
        "regret_delta_v_pct",
        "decision_grade",
    ];
    let obj = require_object_fields(val, &REQ, "CombatTutorialRecord")?;
    verify_anon_hex(obj, "CombatTutorialRecord")?;
    if obj.get("tokenizer_schema_version").and_then(Value::as_u64)
        != Some(u64::from(TOKENIZER_SCHEMA_VERSION))
    {
        return Err(GuideError::TelemetryInvariant(
            "CombatTutorialRecord tokenizer_schema_version mismatch".into(),
        ));
    }
    let v = obj
        .get("oracle_value_v")
        .and_then(Value::as_f64)
        .unwrap_or(f64::NAN);
    if !(-1.0..=1.0).contains(&v) {
        return Err(GuideError::TelemetryInvariant(
            "CombatTutorialRecord oracle_value_v out of [-1.0, 1.0]".into(),
        ));
    }
    Ok(())
}

/// Pure Golden JSON contract check for Modality C (`TypedRuleCard` & `GuideReasoningSample`).
pub fn validate_rule_card_json_contract(val: &Value) -> Result<(), GuideError> {
    const REQ: [&str; 8] = [
        "rule_id",
        "game_data_sha256",
        "chapter_id",
        "step_id",
        "domain",
        "subject",
        "relation",
        "object",
    ];
    let _ = require_object_fields(val, &REQ, "TypedRuleCard")?;
    Ok(())
}

pub fn validate_reasoning_sample_json_contract(val: &Value) -> Result<(), GuideError> {
    const REQ: [&str; 9] = [
        "sample_id",
        "game_data_sha256",
        "chapter_id",
        "step_id",
        "system_context_zh",
        "question_zh",
        "counterfactual_prompt_zh",
        "reasoning_chain_zh",
        "canonical_answer_zh",
    ];
    let _ = require_object_fields(val, &REQ, "GuideReasoningSample")?;
    Ok(())
}
