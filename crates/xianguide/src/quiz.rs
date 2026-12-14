//! Pure counterfactual comprehension quiz evaluation linked directly into guide progression.

use crate::error::GuideError;
use crate::ports::{GuideDomainEvent, QuizEvalOutcome, StepStatus};
use crate::spec::{find_step, GuideSpec};
use crate::state::{evaluate_domain_event, step_status, GuideProgressState};

/// Evaluate a player's answer to a step's counterfactual comprehension quiz.
///
/// - Wrong answers never advance the step, returning the mechanistic Chinese explanation
///   so the player learns the underlying rule and can retry immediately.
/// - Correct answers emit a `GuideDomainEvent::QuizPassed` transition into the guide DAG.
pub fn submit_quiz_answer(
    spec: &GuideSpec,
    state: &GuideProgressState,
    step_id: &str,
    quiz_id: &str,
    option_idx: usize,
    now_ms: i64,
) -> Result<QuizEvalOutcome, GuideError> {
    let step = find_step(spec, step_id).ok_or_else(|| GuideError::UnknownStep(step_id.into()))?;
    let in_replay = state.replay_chapter_id.as_deref() == Some(step.chapter_id.as_str());
    let status = step_status(spec, state, step_id);

    if status == StepStatus::Locked && !in_replay {
        return Err(GuideError::StepLocked(step_id.into()));
    }

    let quiz = step
        .quiz_card
        .as_ref()
        .ok_or_else(|| GuideError::QuizNotConfigured(step_id.into()))?;

    if quiz.quiz_id != quiz_id {
        return Err(GuideError::QuizMismatch {
            expected: quiz.quiz_id.clone(),
            actual: quiz_id.into(),
        });
    }
    if option_idx >= quiz.options_zh.len() {
        return Err(GuideError::QuizInvalidOption {
            option_idx,
            option_count: quiz.options_zh.len(),
        });
    }
    if state.passed_quizzes.contains(quiz_id) && !in_replay {
        return Err(GuideError::QuizAlreadyPassed(quiz_id.into()));
    }

    let correct = option_idx == quiz.correct_option_idx;
    if !correct {
        let mut next = state.clone();
        next.updated_at_ms = now_ms;
        return Ok(QuizEvalOutcome {
            next_state: next,
            step_id: step.id.clone(),
            quiz_id: quiz.quiz_id.clone(),
            correct: false,
            explanation_zh: quiz.explanation_zh.clone(),
            transition: None,
        });
    }

    let transition = evaluate_domain_event(
        spec,
        state,
        &GuideDomainEvent::QuizPassed {
            quiz_id: quiz.quiz_id.clone(),
        },
        now_ms,
    )?;

    Ok(QuizEvalOutcome {
        next_state: transition.next_state.clone(),
        step_id: step.id.clone(),
        quiz_id: quiz.quiz_id.clone(),
        correct: true,
        explanation_zh: quiz.explanation_zh.clone(),
        transition: Some(transition),
    })
}
