//! Startup redline invariant validator for `party_formation.toml`.
//!
//! Guarantees:
//! - Strictly 5-member party and `5×3` free formation grid
//! - Zero pure-positive free effects: all 4 non-balanced effects strictly enforce bidirectional trade-offs
//! - `Speed` and `Vitality` cleanly clear the `±speed_jitter_pct` speed jitter band
//! - `applies_to_pets == false` (pets follow owner position only; never receive party effect stats)
//! - All formation coordinate presets stay inside `5×3` with zero overlapping coordinates

use std::collections::HashSet;

use crate::party_schema::{FormationPos, PartyEffectKind, PartyFormationConfig};
use crate::validate::DataValidationError;

const TABLE: &str = "party_formation.toml";

fn err(msg: impl Into<String>) -> DataValidationError {
    DataValidationError {
        table: TABLE,
        message: msg.into(),
    }
}

pub fn validate_party_formation(
    cfg: &PartyFormationConfig,
    errors: &mut Vec<DataValidationError>,
) {
    // 1. Core structural limits
    if cfg.max_party_size != 5 {
        errors.push(err(format!(
            "max_party_size must be 5, got {}",
            cfg.max_party_size
        )));
    }
    if cfg.grid_cols != 5 || cfg.grid_rows != 3 {
        errors.push(err(format!(
            "free formation grid must be 5x3, got {}x{}",
            cfg.grid_cols, cfg.grid_rows
        )));
    }
    if cfg.trail_capacity < 10 {
        errors.push(err(format!(
            "trail_capacity must be >= 10 for 5-member snake follow, got {}",
            cfg.trail_capacity
        )));
    }
    if cfg.follow_step_gap == 0 {
        errors.push(err("follow_step_gap must be >= 1"));
    }
    if cfg.default_effect != PartyEffectKind::Balanced {
        errors.push(err(format!(
            "default_effect must be balanced, got {:?}",
            cfg.default_effect
        )));
    }
    if !cfg.allow_duplicate_effects {
        errors.push(err(
            "allow_duplicate_effects must be true so all 5 members can freely choose identical effects",
        ));
    }
    if cfg.applies_to_pets {
        errors.push(err(
            "applies_to_pets must be false (party effects apply strictly to characters only)",
        ));
    }
    if !(cfg.pet_forward_offset > 0.0 && cfg.row_spacing > cfg.pet_forward_offset * 1.5) {
        errors.push(err(format!(
            "row_spacing ({}) must exceed 1.5x pet_forward_offset ({}) to prevent pet/hero overlap",
            cfg.row_spacing, cfg.pet_forward_offset
        )));
    }

    // 2. Five mutually balanced effects (zero pure-positive free stats)
    let mut seen_effects = HashSet::new();
    for spec in &cfg.effects {
        if !seen_effects.insert(spec.id) {
            errors.push(err(format!("duplicate party effect {:?}", spec.id)));
        }
        if spec.name.trim().is_empty() || spec.short_tag.trim().is_empty() {
            errors.push(err(format!("effect {:?} missing display name/tag", spec.id)));
        }
        validate_effect_tradeoff(spec.id, spec, cfg.speed_jitter_pct, errors);
    }
    for required in PartyEffectKind::ALL {
        if !seen_effects.contains(&required) {
            errors.push(err(format!("missing required party effect {:?}", required)));
        }
    }

    // 3. Coordinate presets: valid 5-point non-overlapping layouts inside 5x3
    let mut seen_presets = HashSet::new();
    for preset in &cfg.presets {
        if preset.id.trim().is_empty() || !seen_presets.insert(preset.id.as_str()) {
            errors.push(err(format!("invalid or duplicate preset id '{}'", preset.id)));
        }
        if preset.positions.len() != cfg.max_party_size as usize {
            errors.push(err(format!(
                "preset '{}' must have exactly {} positions, got {}",
                preset.id,
                cfg.max_party_size,
                preset.positions.len()
            )));
        }
        let mut occupied: HashSet<FormationPos> = HashSet::new();
        for &pos in &preset.positions {
            if pos.col >= cfg.grid_cols || pos.row >= cfg.grid_rows {
                errors.push(err(format!(
                    "preset '{}' contains out-of-bounds position ({}, {}) for {}x{} grid",
                    preset.id, pos.col, pos.row, cfg.grid_cols, cfg.grid_rows
                )));
            }
            if !occupied.insert(pos) {
                errors.push(err(format!(
                    "preset '{}' contains overlapping position ({}, {})",
                    preset.id, pos.col, pos.row
                )));
            }
        }
    }
    if !seen_presets.contains(cfg.default_preset_id.as_str()) {
        errors.push(err(format!(
            "default_preset_id '{}' not found in presets",
            cfg.default_preset_id
        )));
    }
}

fn validate_effect_tradeoff(
    kind: PartyEffectKind,
    spec: &crate::party_schema::PartyEffectSpec,
    jitter_pct: u8,
    errors: &mut Vec<DataValidationError>,
) {
    let jitter = jitter_pct as f32 / 100.0;
    match kind {
        PartyEffectKind::Balanced => {
            if spec.dmg_dealt_pct != 0
                || spec.dmg_taken_pct != 0
                || spec.spd_pct != 0
                || spec.hp_pct != 0
            {
                errors.push(err("balanced effect must have all stat/damage deltas == 0"));
            }
        }
        PartyEffectKind::Offense => {
            if spec.dmg_dealt_pct <= 0 || spec.dmg_taken_pct <= 0 {
                errors.push(err(format!(
                    "offense must increase BOTH dmg_dealt_pct (>0) and dmg_taken_pct (>0), got {}/{}",
                    spec.dmg_dealt_pct, spec.dmg_taken_pct
                )));
            }
            if spec.spd_pct != 0 || spec.hp_pct != 0 {
                errors.push(err("offense must not modify spd_pct or hp_pct"));
            }
        }
        PartyEffectKind::DamageReduction => {
            if spec.dmg_taken_pct >= 0 || spec.dmg_dealt_pct >= 0 {
                errors.push(err(format!(
                    "damage_reduction must reduce BOTH dmg_taken_pct (<0) and dmg_dealt_pct (<0), got {}/{}",
                    spec.dmg_taken_pct, spec.dmg_dealt_pct
                )));
            }
            if spec.dmg_taken_pct <= -80 || spec.dmg_dealt_pct <= -80 {
                errors.push(err("damage_reduction deltas must stay within (-80, 0)"));
            }
            if spec.spd_pct != 0 || spec.hp_pct != 0 {
                errors.push(err("damage_reduction must not modify spd_pct or hp_pct"));
            }
        }
        PartyEffectKind::Speed => {
            if spec.spd_pct <= 0 || spec.hp_pct >= 0 {
                errors.push(err(format!(
                    "speed must have spd_pct > 0 and hp_pct < 0, got spd={} hp={}",
                    spec.spd_pct, spec.hp_pct
                )));
            }
            let min_speed_with_jitter = (1.0 + spec.spd_pct as f32 / 100.0) * (1.0 - jitter);
            let max_balanced_with_jitter = 1.0 + jitter;
            if min_speed_with_jitter <= max_balanced_with_jitter {
                errors.push(err(format!(
                    "speed bonus +{}% fails to beat +/-{}% speed jitter band",
                    spec.spd_pct, jitter_pct
                )));
            }
            if spec.dmg_dealt_pct != 0 || spec.dmg_taken_pct != 0 {
                errors.push(err("speed must not modify dmg_dealt_pct or dmg_taken_pct"));
            }
        }
        PartyEffectKind::Vitality => {
            if spec.hp_pct <= 0 || spec.spd_pct >= 0 {
                errors.push(err(format!(
                    "vitality must have hp_pct > 0 and spd_pct < 0, got hp={} spd={}",
                    spec.hp_pct, spec.spd_pct
                )));
            }
            let max_vitality_spd = (1.0 + spec.spd_pct as f32 / 100.0) * (1.0 + jitter);
            let min_balanced_spd = 1.0 - jitter;
            if max_vitality_spd >= min_balanced_spd {
                errors.push(err(format!(
                    "vitality speed penalty {}% fails to clear +/-{}% speed jitter band",
                    spec.spd_pct, jitter_pct
                )));
            }
            if spec.dmg_dealt_pct != 0 || spec.dmg_taken_pct != 0 {
                errors.push(err("vitality must not modify dmg_dealt_pct or dmg_taken_pct"));
            }
        }
    }
}
