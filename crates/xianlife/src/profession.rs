//! Pure-functional single-profession learning lock and 7-day anti-arbitrage respec engine.
//!
//! Enforces the core division-of-labor rule:
//! - Every character may learn and hold AT MOST ONE active life-skill profession.
//! - Switching professions requires a full 7-day war-epoch cooldown, 100,000 silver fee,
//!   and immediately wipes the old profession's seasonal leaderboard score so no player can
//!   hop professions to farm multiple boards or self-supply all four tracks.

use serde::{Deserialize, Serialize};

use crate::error::LifeError;
use crate::ports::{
    life_skill_key, required_profession_for_action, LifeActionKind, LifeProfile, LifeSkillKind,
    VigorState,
};
use crate::spec::LifeSkillSpec;

const DAY_MS: i64 = 86_400_000;

/// Deterministic immutable output of an authorized profession respec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespecOutcome {
    pub next_profile: LifeProfile,
    pub previous_profession: LifeSkillKind,
    pub new_profession: LifeSkillKind,
    pub silver_spent: u64,
    pub wiped_season_score: u64,
    pub archived_lifetime_score: u64,
    pub next_respec_ready_at_ms: i64,
}

/// Pure helper returning the earliest timestamp (Unix ms) when `profile` may respec again.
pub const fn respec_ready_at_ms(spec: &LifeSkillSpec, profile: &LifeProfile) -> Option<i64> {
    match profile.last_respec_at_ms {
        Some(last_ms) => {
            let cooldown_ms = (spec.profession.respec_cooldown_days as i64) * DAY_MS;
            Some(last_ms.saturating_add(cooldown_ms))
        }
        None => None,
    }
}

/// Pure helper computing remaining respec cooldown in seconds (`0` means ready now).
pub const fn remaining_respec_cooldown_secs(
    spec: &LifeSkillSpec,
    profile: &LifeProfile,
    now_ms: i64,
) -> u64 {
    match respec_ready_at_ms(spec, profile) {
        Some(ready_at) if now_ms < ready_at => ((ready_at - now_ms) as u64).div_ceil(1000),
        _ => 0,
    }
}

/// Learn a character's single life-skill profession for the first time.
/// Rejects if the character already holds ANY active life skill (`ProfessionAlreadyLearned`).
pub fn learn_profession(
    profile: &LifeProfile,
    target: LifeSkillKind,
    now_ms: i64,
) -> Result<LifeProfile, LifeError> {
    if let Some(current) = profile.profession {
        return Err(LifeError::ProfessionAlreadyLearned {
            current: life_skill_key(current).to_string(),
        });
    }
    Ok(LifeProfile {
        profession: Some(target),
        season_score: 0,
        total_crafts: 0,
        best_rank: None,
        last_respec_at_ms: Some(now_ms),
        active_rank_epoch: None,
        active_rank: None,
        active_rank_score: 0,
        ..*profile
    })
}

/// Switch an already-learned single profession under strict anti-arbitrage guardrails:
/// 1. Requires `confirmed == true` explicit client double-confirmation.
/// 2. Rejects switching to the same profession (`RespecSameProfession`).
/// 3. Enforces 7-day cooldown since initial learn or previous respec (`RespecOnCooldown`).
/// 4. Charges `respec_silver_cost` (100,000 silver).
/// 5. Wipes `season_score` and resets active track counters (`best_rank`, `total_crafts`,
///    `lifetime_score` for the new track while archiving previous lifetime honor in outcome).
/// 6. Preserves current vigor clamped to `spec.vigor.max`.
pub fn respec_profession(
    spec: &LifeSkillSpec,
    profile: &LifeProfile,
    target: LifeSkillKind,
    current_silver: u64,
    confirmed: bool,
    now_ms: i64,
) -> Result<RespecOutcome, LifeError> {
    let Some(current) = profile.profession else {
        return Err(LifeError::ProfessionNotLearned);
    };
    if !confirmed {
        return Err(LifeError::InvalidInput(
            "转修生活技能将清零旧赛道当季积分并退榜，必须显式二次确认（confirmed = true）".into(),
        ));
    }
    if current == target {
        return Err(LifeError::RespecSameProfession);
    }

    let remaining_secs = remaining_respec_cooldown_secs(spec, profile, now_ms);
    if remaining_secs > 0 {
        return Err(LifeError::RespecOnCooldown { remaining_secs });
    }

    let fee = spec.profession.respec_silver_cost;
    if current_silver < fee {
        return Err(LifeError::InsufficientSilver {
            required: fee,
            available: current_silver,
        });
    }

    let wiped_season_score = if spec.profession.clear_season_score_on_respec {
        profile.season_score
    } else {
        0
    };
    let next_season_score = if spec.profession.clear_season_score_on_respec {
        0
    } else {
        profile.season_score
    };

    let clamped_vigor = VigorState {
        current_vigor: profile.vigor.current_vigor.min(spec.vigor.max),
        ..profile.vigor
    };

    let next_profile = LifeProfile {
        char_id: profile.char_id,
        profession: Some(target),
        vigor: clamped_vigor,
        season_score: next_season_score,
        lifetime_score: profile.lifetime_score,
        total_crafts: 0,
        best_rank: None,
        last_respec_at_ms: Some(now_ms),
        active_rank_epoch: None,
        active_rank: None,
        active_rank_score: 0,
    };
    let next_ready = respec_ready_at_ms(spec, &next_profile).unwrap_or(now_ms);

    Ok(RespecOutcome {
        next_profile,
        previous_profession: current,
        new_profession: target,
        silver_spent: fee,
        wiped_season_score,
        archived_lifetime_score: profile.lifetime_score,
        next_respec_ready_at_ms: next_ready,
    })
}

/// Hard profession gate invoked before every self-craft or commission acceptance.
pub fn assert_can_execute(
    profile: &LifeProfile,
    required: LifeSkillKind,
) -> Result<(), LifeError> {
    let Some(actual) = profile.profession else {
        return Err(LifeError::ProfessionNotLearned);
    };
    if actual != required {
        return Err(LifeError::ProfessionMismatch {
            required: life_skill_key(required).to_string(),
            actual: life_skill_key(actual).to_string(),
        });
    }
    Ok(())
}

/// Convenience guard mapping a `LifeActionKind` to its required single profession.
pub fn assert_can_execute_action(
    profile: &LifeProfile,
    action: LifeActionKind,
) -> Result<(), LifeError> {
    assert_can_execute(profile, required_profession_for_action(action))
}
