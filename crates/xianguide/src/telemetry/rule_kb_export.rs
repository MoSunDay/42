//! Modality C: Pure compilers transforming `GuideSpec` into DynaReason `TypedRuleKB`
//! cards and multi-hop CoT / `xianmeng-cli` reasoning SFT samples.

use serde::{Deserialize, Serialize};

use crate::error::GuideError;
use crate::spec::GuideSpec;
use crate::telemetry::contains_forbidden_pii;

/// Schema version for Modality C (`TypedRuleCard` & `GuideReasoningSample`).
pub const RULE_KB_SCHEMA_VERSION: u32 = 1;

/// Typed game-rule card consumable by DynaReason's Knowledge HyperCompiler (`.dkw`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRuleCard {
    pub rule_id: String,
    pub game_data_sha256: String,
    pub chapter_id: String,
    pub step_id: String,
    pub domain: String,
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub condition_expr: Option<String>,
    pub numeric_bound: Option<String>,
}

/// Zero-hallucination reasoning & CLI-action SFT sample derived deterministically from `GuideSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideReasoningSample {
    pub sample_id: String,
    pub game_data_sha256: String,
    pub chapter_id: String,
    pub step_id: String,
    pub system_context_zh: String,
    pub question_zh: String,
    pub counterfactual_prompt_zh: String,
    pub reasoning_chain_zh: String,
    pub canonical_answer_zh: String,
    pub canonical_cli_action: Option<String>,
}

/// Compile every declared `ai_knowledge_triples` entry across `GuideSpec` into sorted [`TypedRuleCard`]s.
pub fn compile_rule_cards_from_spec(
    spec: &GuideSpec,
    game_data_sha256: &str,
) -> Vec<TypedRuleCard> {
    let mut cards = Vec::new();
    for step in &spec.steps {
        for triple in &step.ai_knowledge_triples {
            cards.push(TypedRuleCard {
                rule_id: triple.rule_id.clone(),
                game_data_sha256: game_data_sha256.to_string(),
                chapter_id: step.chapter_id.clone(),
                step_id: step.id.clone(),
                domain: triple.domain.clone(),
                subject: triple.subject.clone(),
                relation: triple.relation.clone(),
                object: triple.object.clone(),
                condition_expr: triple.condition_expr.clone(),
                numeric_bound: triple.numeric_bound.clone(),
            });
        }
    }
    cards.sort_by(|a, b| a.rule_id.cmp(&b.rule_id));
    cards
}

/// Compile every embedded counterfactual `QuizCardSpec` in `GuideSpec` into grounded SFT reasoning samples.
pub fn compile_quiz_samples_from_spec(
    spec: &GuideSpec,
    game_data_sha256: &str,
) -> Vec<GuideReasoningSample> {
    let mut samples = Vec::new();
    for step in &spec.steps {
        if let Some(quiz) = &step.quiz_card {
            let answer = quiz
                .options_zh
                .get(quiz.correct_option_idx)
                .cloned()
                .unwrap_or_default();
            let chapter_title = spec
                .chapters
                .iter()
                .find(|c| c.id == step.chapter_id)
                .map(|c| c.title.as_str())
                .unwrap_or(step.chapter_id.as_str());
            samples.push(GuideReasoningSample {
                sample_id: format!("quiz:{}:{}", step.id, quiz.quiz_id),
                game_data_sha256: game_data_sha256.to_string(),
                chapter_id: step.chapter_id.clone(),
                step_id: step.id.clone(),
                system_context_zh: format!(
                    "《仙盟斩道》{chapter_title} · {}：{}",
                    step.title, step.why_it_matters_zh
                ),
                question_zh: quiz.question_zh.clone(),
                counterfactual_prompt_zh: quiz.counterfactual_prompt_zh.clone(),
                reasoning_chain_zh: format!(
                    "核心机制：{}；解析：{}",
                    step.why_it_matters_zh, quiz.explanation_zh
                ),
                canonical_answer_zh: answer,
                canonical_cli_action: quiz.canonical_cli_action.as_deref().map(normalize_cli_action_json),
            });
        }
    }
    samples.sort_by(|a, b| a.sample_id.cmp(&b.sample_id));
    samples
}

/// Pure validator confirming a [`TypedRuleCard`] has complete non-empty fields and zero PII.
pub fn validate_rule_card(card: &TypedRuleCard) -> Result<(), GuideError> {
    if card.rule_id.trim().is_empty()
        || card.game_data_sha256.trim().is_empty()
        || card.subject.trim().is_empty()
        || card.relation.trim().is_empty()
        || card.object.trim().is_empty()
    {
        return Err(GuideError::TelemetryInvariant(
            "TypedRuleCard requires non-empty rule_id, game_data_sha256, subject, relation, object"
                .into(),
        ));
    }
    let raw = serde_json::to_string(card)
        .map_err(|e| GuideError::TelemetryInvariant(format!("serialize failed: {e}")))?;
    if contains_forbidden_pii(&raw) {
        return Err(GuideError::TelemetryInvariant(
            "TypedRuleCard contains forbidden PII/secret marker".into(),
        ));
    }
    Ok(())
}

/// Pure validator confirming a [`GuideReasoningSample`] has complete grounded fields and zero PII.
pub fn validate_reasoning_sample(sample: &GuideReasoningSample) -> Result<(), GuideError> {
    if sample.sample_id.trim().is_empty()
        || sample.system_context_zh.trim().is_empty()
        || sample.question_zh.trim().is_empty()
        || sample.reasoning_chain_zh.trim().is_empty()
        || sample.canonical_answer_zh.trim().is_empty()
    {
        return Err(GuideError::TelemetryInvariant(
            "GuideReasoningSample requires non-empty sample_id, system_context_zh, question_zh, reasoning_chain_zh, canonical_answer_zh"
                .into(),
        ));
    }
    let raw = serde_json::to_string(sample)
        .map_err(|e| GuideError::TelemetryInvariant(format!("serialize failed: {e}")))?;
    if contains_forbidden_pii(&raw) {
        return Err(GuideError::TelemetryInvariant(
            "GuideReasoningSample contains forbidden PII/secret marker".into(),
        ));
    }
    Ok(())
}

/// Normalize either a structured JSON tool call or a xianmeng-cli command string into
/// canonical tool-call JSON for SFT tool-use alignment.
pub fn normalize_cli_action_json(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return trimmed.to_string();
    }
    let mut parts = trimmed.split_whitespace();
    let first = parts.next().unwrap_or("xianmeng-cli");
    let args: Vec<&str> = if first == "xianmeng-cli" {
        parts.collect()
    } else {
        std::iter::once(first).chain(parts).collect()
    };
    serde_json::json!({"tool": "xianmeng-cli", "cmd": args}).to_string()
}
