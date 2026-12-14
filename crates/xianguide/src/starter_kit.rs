//! Pure anti-soft-lock starter-kit grant rules with strict bound-item anti-arbitrage enforcement.

use crate::error::GuideError;
use crate::ports::{StarterKitGrant, StepStatus};
use crate::spec::{find_starter_kit, find_step, GuideSpec};
use crate::state::{step_status, GuideProgressState};

/// Grant a step's bound training starter kit, or zero-silver recovery substitutes if the step
/// is still incomplete and the player accidentally consumed their initial supplies.
pub fn request_starter_kit(
    spec: &GuideSpec,
    state: &GuideProgressState,
    step_id: &str,
    allow_recovery_replacement: bool,
    now_ms: i64,
) -> Result<StarterKitGrant, GuideError> {
    let step = find_step(spec, step_id).ok_or_else(|| GuideError::UnknownStep(step_id.into()))?;
    let status = step_status(spec, state, step_id);
    if status == StepStatus::Locked {
        return Err(GuideError::StepLocked(step_id.into()));
    }

    let kit_id = step
        .starter_kit_id
        .as_deref()
        .ok_or_else(|| GuideError::StarterKitUnavailable(step_id.into()))?;
    let kit = find_starter_kit(spec, kit_id)
        .ok_or_else(|| GuideError::StarterKitUnavailable(kit_id.into()))?;

    let already_claimed = state.claimed_kits.contains(step_id);
    if !already_claimed {
        assert_all_bound(&kit.items, &kit.id)?;
        let mut next = state.clone();
        next.claimed_kits.insert(step_id.into());
        next.updated_at_ms = now_ms;
        return Ok(StarterKitGrant {
            next_state: next,
            step_id: step.id.clone(),
            kit_id: kit.id.clone(),
            items: kit.items.clone(),
            silver: kit.silver,
            is_recovery_replacement: false,
        });
    }

    let step_incomplete = status == StepStatus::Unlocked;
    if allow_recovery_replacement && step_incomplete && !kit.recovery_items.is_empty() {
        assert_all_bound(&kit.recovery_items, &kit.id)?;
        let mut next = state.clone();
        next.updated_at_ms = now_ms;
        return Ok(StarterKitGrant {
            next_state: next,
            step_id: step.id.clone(),
            kit_id: kit.id.clone(),
            items: kit.recovery_items.clone(),
            silver: 0,
            is_recovery_replacement: true,
        });
    }

    Err(GuideError::StarterKitAlreadyClaimed(step_id.into()))
}

fn assert_all_bound(
    items: &[crate::ports::GuideItemGrant],
    kit_id: &str,
) -> Result<(), GuideError> {
    for item in items {
        if !item.bound {
            return Err(GuideError::SpecInvariant(format!(
                "starter kit '{kit_id}' contains unbound item '{}'",
                item.item_def_id
            )));
        }
    }
    Ok(())
}
