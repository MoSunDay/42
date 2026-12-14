//! Pure registry lookups and star-bound validators for all NPC dialogue challenges.

use game_data::{ChallengeStar, DialogueChallengeBindingSpec, DialogueChallengeKind, GameData, Grade};

use crate::error::TierError;

/// Lookup the canonical declarative binding for `kind`.
pub fn resolve_dialogue_binding(
    data: &GameData,
    kind: DialogueChallengeKind,
) -> Result<&DialogueChallengeBindingSpec, TierError> {
    data.dialogue_challenge_binding(kind)
        .ok_or(TierError::MissingChallengeBinding(kind))
}

/// Resolve an optional client-requested star against `kind`'s allowed bounds (`None` -> `default_star`).
pub fn resolve_and_validate_star(
    data: &GameData,
    kind: DialogueChallengeKind,
    requested: Option<ChallengeStar>,
) -> Result<ChallengeStar, TierError> {
    let binding = resolve_dialogue_binding(data, kind)?;
    let chosen = requested.unwrap_or(binding.default_star);
    if chosen < binding.min_star || chosen > binding.max_star {
        return Err(TierError::StarOutOfRange {
            kind,
            requested: chosen,
            min: binding.min_star,
            max: binding.max_star,
        });
    }
    Ok(chosen)
}

/// Enforce multi-stage instance star locking (e.g. Five Peaks / Taixu Labyrinth cannot switch star mid-run).
pub fn assert_locked_instance_star(
    data: &GameData,
    kind: DialogueChallengeKind,
    locked_star: ChallengeStar,
    attempted_star: Option<ChallengeStar>,
) -> Result<ChallengeStar, TierError> {
    let binding = resolve_dialogue_binding(data, kind)?;
    if let Some(attempted) = attempted_star {
        if binding.multi_stage_lock && attempted != locked_star {
            return Err(TierError::MultiStageStarLocked {
                locked: locked_star,
                attempted,
            });
        }
    }
    Ok(locked_star)
}

/// Return all legal `ChallengeStar` values allowed for `kind` in ascending order.
pub fn allowed_stars_for_challenge(
    data: &GameData,
    kind: DialogueChallengeKind,
) -> Result<Vec<ChallengeStar>, TierError> {
    let binding = resolve_dialogue_binding(data, kind)?;
    Ok(ChallengeStar::all()
        .into_iter()
        .filter(|&s| s >= binding.min_star && s <= binding.max_star)
        .collect())
}

/// Compute optional per-stage stat offset (in basis points, `10_000 = 1.00x`) for multi-stage dungeons.
/// Keeps stage progression tangible while preserving the selected star's core equipment/pet tier.
pub fn stage_offset_bps(
    data: &GameData,
    kind: DialogueChallengeKind,
    stage_index_1_based: u8,
    total_stages: u8,
) -> Result<u32, TierError> {
    let binding = resolve_dialogue_binding(data, kind)?;
    if binding.stage_scale_step_bps == 0 || total_stages <= 1 {
        return Ok(crate::BPS_SCALE);
    }
    let clamped = stage_index_1_based.clamp(1, total_stages) as i64;
    let mid = (total_stages as i64 + 1) / 2;
    let delta_steps = clamped - mid;
    let adjusted = (crate::BPS_SCALE as i64) + delta_steps * (binding.stage_scale_step_bps as i64);
    Ok(adjusted.clamp(8_500, 11_500) as u32)
}

/// Return the minimum preserved wild-capture pet grade if the challenge enforces a capture floor
/// (e.g. `PetRealmHourlyBoss` strictly preserves `>= Grade::Bing` regardless of selected star).
pub fn preserved_pet_min_grade(
    data: &GameData,
    kind: DialogueChallengeKind,
) -> Result<Option<Grade>, TierError> {
    let binding = resolve_dialogue_binding(data, kind)?;
    Ok(binding.preserve_pet_min_grade)
}

/// Pure parser turning a CLI / UI token string into a validated `ChallengeStar` for `kind`.
pub fn parse_star_token_for_challenge(
    data: &GameData,
    kind: DialogueChallengeKind,
    token: &str,
) -> Result<ChallengeStar, TierError> {
    let parsed = ChallengeStar::parse_token(token)
        .ok_or_else(|| TierError::UnknownStarToken(token.trim().to_string()))?;
    resolve_and_validate_star(data, kind, Some(parsed))
}
