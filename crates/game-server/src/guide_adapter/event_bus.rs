//! Authoritative ACID event bus & transition handlers for `guide_adapter`.

use game_data::GameData;
use shared_proto::{GameErrorCode, GuideProgressSnapshot};
use xianguide::{
    claim_step_reward, evaluate_domain_event, replay_chapter, skip_guide_with_signal,
    submit_quiz_answer, to_wire_snapshot, GuideDomainEvent, GuideProgressState,
    GuideRewardOutcome, GuideTransitionOutcome, QuizEvalOutcome, VeteranSkipOutcome,
};

use crate::db::{params, Database, DbError};
use crate::guide_adapter::store::{
    ensure_guide_state_in_tx, guide_err_to_db, insert_step_log_in_tx, save_guide_state_in_tx,
};
use crate::inventory::{tx_grant_items, ItemGrant};

/// Query (and lazily bootstrap if missing) a character's authoritative wire snapshot.
pub fn query_guide_snapshot(
    db: &Database,
    data: &GameData,
    char_id: u64,
    now_ms: i64,
) -> Result<GuideProgressSnapshot, DbError> {
    let state = db.with_immediate_tx(|tx| {
        ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })
    })?;
    Ok(to_wire_snapshot(&data.newbie_guide, &state))
}

/// Authoritatively evaluate a gameplay [`GuideDomainEvent`] and persist all state changes
/// and idempotent step audit logs inside a single ACID transaction.
pub fn record_domain_event(
    db: &Database,
    data: &GameData,
    char_id: u64,
    event: &GuideDomainEvent,
    now_ms: i64,
) -> Result<Option<GuideTransitionOutcome>, DbError> {
    db.with_immediate_tx(|tx| {
        let Some(current) = ensure_guide_state_in_tx(tx, data, char_id, now_ms)? else {
            return Ok(None);
        };
        let outcome = evaluate_domain_event(&data.newbie_guide, &current, event, now_ms)
            .map_err(guide_err_to_db)?;

        let changed = outcome.next_state.completed_steps != current.completed_steps
            || outcome.next_state.pre_satisfied_steps != current.pre_satisfied_steps
            || outcome.next_state.satisfied_predicates != current.satisfied_predicates
            || outcome.next_state.passed_quizzes != current.passed_quizzes
            || outcome.next_state.mode != current.mode
            || outcome.next_state.current_step_id != current.current_step_id;

        if changed {
            save_guide_state_in_tx(tx, char_id, &outcome.next_state)?;
        }
        for ev in &outcome.audit_events {
            insert_step_log_in_tx(
                tx,
                char_id,
                &ev.step_id,
                &ev.event_kind,
                0,
                false,
                "{}",
                ev.timestamp_ms,
                false,
            )?;
        }
        Ok(Some(outcome))
    })
}

/// Record tutorial tip acknowledgment (`dwell_ms`, `hint_opened`) and advance any waiting step.
pub fn ack_tutorial_tip(
    db: &Database,
    data: &GameData,
    char_id: u64,
    step_id: &str,
    dwell_ms: u64,
    hint_opened: bool,
    now_ms: i64,
) -> Result<GuideTransitionOutcome, DbError> {
    db.with_immediate_tx(|tx| {
        let current = ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })?;
        let event = match step_id {
            "ch1_01_world_hud" => GuideDomainEvent::WorldHudExplored,
            "ch3_05_enlightenment_and_burn:burn_rules" => GuideDomainEvent::EquipBurnReviewed,
            "ch3_05_enlightenment_and_burn:market_tryon" => GuideDomainEvent::MarketTryOnInspected,
            _ => GuideDomainEvent::TipAcknowledged {
                step_id: step_id.to_string(),
                dwell_ms,
                hint_opened,
            },
        };
        let outcome = evaluate_domain_event(&data.newbie_guide, &current, &event, now_ms)
            .map_err(guide_err_to_db)?;
        save_guide_state_in_tx(tx, char_id, &outcome.next_state)?;
        insert_step_log_in_tx(
            tx,
            char_id,
            step_id,
            "tip_acknowledged",
            dwell_ms,
            hint_opened,
            "{}",
            now_ms,
            false,
        )?;
        for ev in &outcome.audit_events {
            insert_step_log_in_tx(
                tx,
                char_id,
                &ev.step_id,
                &ev.event_kind,
                dwell_ms,
                hint_opened,
                "{}",
                ev.timestamp_ms,
                false,
            )?;
        }
        Ok(outcome)
    })
}

/// Evaluate a counterfactual quiz submission and persist pass/fail audit log atomically.
#[allow(clippy::too_many_arguments)]
pub fn submit_quiz_answer_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    step_id: &str,
    quiz_id: &str,
    option_idx: u8,
    latency_ms: u64,
    now_ms: i64,
) -> Result<QuizEvalOutcome, DbError> {
    db.with_immediate_tx(|tx| {
        let current = ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })?;
        let outcome = submit_quiz_answer(
            &data.newbie_guide,
            &current,
            step_id,
            quiz_id,
            option_idx as usize,
            now_ms,
        )
        .map_err(guide_err_to_db)?;

        save_guide_state_in_tx(tx, char_id, &outcome.next_state)?;
        let payload = serde_json::json!({
            "quiz_id": quiz_id,
            "option_idx": option_idx,
            "correct": outcome.correct,
        })
        .to_string();
        insert_step_log_in_tx(
            tx,
            char_id,
            step_id,
            "quiz_submitted",
            latency_ms,
            false,
            &payload,
            now_ms,
            false,
        )?;
        if let Some(tr) = &outcome.transition {
            for ev in &tr.audit_events {
                insert_step_log_in_tx(
                    tx,
                    char_id,
                    &ev.step_id,
                    &ev.event_kind,
                    latency_ms,
                    false,
                    &payload,
                    ev.timestamp_ms,
                    false,
                )?;
            }
        }
        Ok(outcome)
    })
}

/// Atomically claim a completed step's silver & bound item rewards with strict DB-level idempotency.
pub fn claim_step_reward_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    step_id: &str,
    now_ms: i64,
) -> Result<GuideRewardOutcome, DbError> {
    db.with_immediate_tx(|tx| {
        let current = ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })?;
        let outcome = claim_step_reward(&data.newbie_guide, &current, step_id, now_ms)
            .map_err(guide_err_to_db)?;

        let payload = serde_json::json!({
            "silver": outcome.granted_silver,
            "items": outcome.granted_items.len(),
        })
        .to_string();
        // Strict UNIQUE(char_id, step_id, 'reward_claimed') guards against concurrent double-claims
        insert_step_log_in_tx(
            tx,
            char_id,
            step_id,
            "reward_claimed",
            0,
            false,
            &payload,
            now_ms,
            true,
        )?;

        if outcome.granted_silver > 0 {
            tx.execute(
                "UPDATE characters SET silver = silver + ?1 WHERE char_id = ?2",
                params![outcome.granted_silver as i64, char_id as i64],
            )?;
        }
        if !outcome.granted_items.is_empty() {
            let grants: Vec<ItemGrant> = outcome
                .granted_items
                .iter()
                .map(|g| ItemGrant {
                    item_def_id: g.item_def_id.clone(),
                    qty: g.count,
                    grade_override: None,
                    bound_override: Some(g.bound),
                    initial_charges: None,
                })
                .collect();
            let source_tag = format!("guide_reward:{step_id}");
            tx_grant_items(tx, data, char_id, &grants, &source_tag)?;
        }

        save_guide_state_in_tx(tx, char_id, &outcome.next_state)?;
        Ok(outcome)
    })
}

/// Skip active onboarding with explicit confirmation and record `guide_skipped` audit log.
pub fn skip_guide_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    confirmed: bool,
    now_ms: i64,
) -> Result<VeteranSkipOutcome, DbError> {
    db.with_immediate_tx(|tx| {
        let current = ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })?;
        let out = skip_guide_with_signal(&current, confirmed, now_ms).map_err(guide_err_to_db)?;
        save_guide_state_in_tx(tx, char_id, &out.next_state)?;
        let payload = serde_json::to_string(&out.signal)?;
        insert_step_log_in_tx(
            tx,
            char_id,
            "_guide_lifecycle",
            "guide_skipped",
            0,
            false,
            &payload,
            now_ms,
            false,
        )?;
        Ok(out)
    })
}

/// Enter chapter replay/review mode and persist updated state.
pub fn replay_chapter_tx(
    db: &Database,
    data: &GameData,
    char_id: u64,
    chapter_id: &str,
    now_ms: i64,
) -> Result<GuideProgressState, DbError> {
    db.with_immediate_tx(|tx| {
        let current = ensure_guide_state_in_tx(tx, data, char_id, now_ms)?.ok_or_else(|| {
            DbError::rejected(GameErrorCode::CharacterNotFound, "角色不存在")
        })?;
        let next =
            replay_chapter(&data.newbie_guide, &current, chapter_id, now_ms).map_err(guide_err_to_db)?;
        save_guide_state_in_tx(tx, char_id, &next)?;
        insert_step_log_in_tx(
            tx,
            char_id,
            chapter_id,
            "chapter_replayed",
            0,
            false,
            "{}",
            now_ms,
            false,
        )?;
        Ok(next)
    })
}
