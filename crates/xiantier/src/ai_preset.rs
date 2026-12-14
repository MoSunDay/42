//! Pure-functional star-tier tactical artifact capping, AI strategy preset resolution,
//! and complete `NpcTierLoadout` composition.
//!
//! Upholds the fair-AI redline across all stars (`1★ 戊-` .. `7★ 甲+`): AI presets tune tactical
//! aggression and public-event counter telemetry (`5★+`) without ever peeking at hidden player inputs.

use std::collections::HashSet;

use game_data::{ChallengeStar, ClassId, GameData, Grade};

use crate::equip_builder::build_tiered_equipment_with_stage_offset;
use crate::error::TierError;
use crate::pet_builder::build_tiered_pet_blueprint;
use crate::ports::{NpcTierLoadout, TierAiPreset};
use crate::tier_profile::resolve_tier_spec;
use crate::BPS_SCALE;

/// Resolve the declarative `TierAiPreset` (artifact cap, grade cap, rage, aggressiveness) for `star`.
pub fn resolve_tier_ai_preset(data: &GameData, star: ChallengeStar) -> Result<TierAiPreset, TierError> {
    let spec = resolve_tier_spec(data, star)?;
    Ok(TierAiPreset {
        star,
        artifact_slots: spec.artifact_slots.min(10),
        artifact_grade_cap: spec.artifact_grade_cap,
        initial_rage: spec.initial_rage,
        aggressiveness_bps: spec.ai_aggressiveness_bps,
        enable_counter_telemetry: spec.enable_counter_telemetry,
    })
}

/// Convert `TierAiPreset.aggressiveness_bps` into a normalized floating-point strategy factor.
pub fn aggressiveness_factor(preset: &TierAiPreset) -> f32 {
    (preset.aggressiveness_bps as f32) / (BPS_SCALE as f32)
}

/// Filter, deduplicate, cap slot count, and clamp grades for an NPC's tactical artifact roster.
///
/// Guarantees every returned `(artifact_id, grade)` exists in `artifacts.toml`, has zero duplicates,
/// obeys `preset.artifact_slots`, and strictly lies within `[spec.min_grade, spec.max_grade]` with
/// `grade <= preset.artifact_grade_cap`. High-tier artifacts whose `min_grade > artifact_grade_cap`
/// are skipped on lower stars and filled from legal catalog artifacts so low-star NPCs never hold
/// illegal divine-only artifacts.
pub fn select_tiered_artifacts(
    data: &GameData,
    star: ChallengeStar,
    preferred_ids: &[&str],
) -> Result<Vec<(String, Grade)>, TierError> {
    let preset = resolve_tier_ai_preset(data, star)?;
    let cap = preset.artifact_slots as usize;
    if cap == 0 {
        return Ok(Vec::new());
    }

    let mut out = Vec::with_capacity(cap);
    let mut seen = HashSet::new();

    for &aid in preferred_ids {
        if out.len() >= cap {
            break;
        }
        let Some(spec) = data.artifact(aid) else {
            continue;
        };
        if spec.min_grade > preset.artifact_grade_cap || !seen.insert(spec.id.as_str()) {
            continue;
        }
        let grade = clamp_artifact_grade(spec.min_grade, spec.max_grade, preset.artifact_grade_cap);
        out.push((spec.id.clone(), grade));
    }

    // Deterministic legal fallback from catalog if preferred list had high-tier-only items skipped
    if out.len() < cap {
        for spec in &data.artifacts.artifacts {
            if out.len() >= cap {
                break;
            }
            if spec.min_grade > preset.artifact_grade_cap || !seen.insert(spec.id.as_str()) {
                continue;
            }
            let grade = clamp_artifact_grade(spec.min_grade, spec.max_grade, preset.artifact_grade_cap);
            out.push((spec.id.clone(), grade));
        }
    }

    Ok(out)
}

const fn clamp_artifact_grade(min_grade: Grade, max_grade: Grade, cap: Grade) -> Grade {
    let hi = if (max_grade as u8) < (cap as u8) { max_grade } else { cap };
    if (hi as u8) < (min_grade as u8) { min_grade } else { hi }
}

/// Pure end-to-end compositor synthesizing gear, summon pets, and AI preset for one tiered NPC unit.
pub fn build_npc_tier_loadout(
    data: &GameData,
    class_id: ClassId,
    pet_specs: &[(u64, &str)],
    star: ChallengeStar,
    stage_offset_bps: u32,
    seed: u64,
) -> Result<NpcTierLoadout, TierError> {
    let gear = build_tiered_equipment_with_stage_offset(data, class_id, star, stage_offset_bps, seed)?;
    let ai_preset = resolve_tier_ai_preset(data, star)?;
    let mut pets = Vec::with_capacity(pet_specs.len());
    for (idx, &(pet_id, archetype_id)) in pet_specs.iter().enumerate() {
        let pet_seed = seed ^ ((idx as u64 + 1).wrapping_mul(0x517C_C1B7_2722_0A95));
        pets.push(build_tiered_pet_blueprint(data, pet_id, archetype_id, star, pet_seed)?);
    }
    Ok(NpcTierLoadout {
        gear,
        pets,
        ai_preset,
    })
}
