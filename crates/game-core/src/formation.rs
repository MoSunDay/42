//! Pure-functional 5-member Free Formation layout validator, "Pet Follows Owner" 2.5D/3D
//! coordinate projection, and mutually balanced 5-effect modifier calculations.
//!
//! Ironclad rules enforced here:
//! 1. Up to 5 hero slots placed freely on a `5×3` (`col ∈ 0..5, row ∈ 0..3`) non-overlapping grid.
//! 2. Summon pets strictly follow their owner's `FormationPos` (never independently placed).
//! 3. All 5 `PartyEffectKind` modifiers apply **strictly to characters only** — pets always
//!    receive `PartyEffectModifiers::NEUTRAL` (1.0× across every stat and damage axis).

use std::collections::HashSet;

use game_data::{FormationPos, GameData, PartyEffectKind, PartyFormationConfig};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, CombatStats, GameErrorCode};

use crate::CoreError;

pub const MAX_PARTY_SIZE: usize = 5;
pub const FORMATION_GRID_COLS: u8 = 5;
pub const FORMATION_GRID_ROWS: u8 = 3;

/// Distance along the 45° battlefield normal from arena center to front hero row (`row = 0`).
pub const BASE_FRONT_ROW_OFFSET: f32 = 2.35;

/// Immutable paired `(formation_pos, effect)` assignment for one hero member slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormationSlotConfig {
    pub pos: FormationPos,
    pub effect: PartyEffectKind,
}

impl Default for FormationSlotConfig {
    fn default() -> Self {
        Self {
            pos: FormationPos::default(),
            effect: PartyEffectKind::Balanced,
        }
    }
}

/// Resolved numeric multipliers for one combatant's `PartyEffectKind`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartyEffectModifiers {
    pub effect: PartyEffectKind,
    pub dmg_dealt_pct: i16,
    pub dmg_taken_pct: i16,
    pub spd_pct: i16,
    pub hp_pct: i16,
    pub dmg_dealt_mult: f32,
    pub dmg_taken_mult: f32,
    pub spd_mult: f32,
    pub hp_mult: f32,
}

impl PartyEffectModifiers {
    pub const NEUTRAL: Self = Self {
        effect: PartyEffectKind::Balanced,
        dmg_dealt_pct: 0,
        dmg_taken_pct: 0,
        spd_pct: 0,
        hp_pct: 0,
        dmg_dealt_mult: 1.0,
        dmg_taken_mult: 1.0,
        spd_mult: 1.0,
        hp_mult: 1.0,
    };
}

/// Pure predicate checking whether `pos` lies within the configured `grid_cols × grid_rows` grid.
#[inline]
pub const fn is_valid_formation_pos(cfg: &PartyFormationConfig, pos: FormationPos) -> bool {
    pos.col < cfg.grid_cols && pos.row < cfg.grid_rows
}

/// Validate a slice of hero formation positions (1..=5, in bounds, zero overlaps).
pub fn validate_formation_positions(
    cfg: &PartyFormationConfig,
    positions: &[FormationPos],
) -> Result<(), CoreError> {
    if positions.len() > cfg.max_party_size as usize {
        return Err(CoreError::rejected(
            GameErrorCode::PartyFull,
            format!(
                "formation cannot hold {} members (max {})",
                positions.len(),
                cfg.max_party_size
            ),
        ));
    }
    let mut seen = HashSet::with_capacity(positions.len());
    for &pos in positions {
        if !is_valid_formation_pos(cfg, pos) {
            return Err(CoreError::rejected(
                GameErrorCode::FormationPositionOutOfBounds,
                format!(
                    "formation position ({}, {}) out of bounds for {}x{} grid",
                    pos.col, pos.row, cfg.grid_cols, cfg.grid_rows
                ),
            ));
        }
        if !seen.insert(pos) {
            return Err(CoreError::rejected(
                GameErrorCode::FormationPositionOverlap,
                format!("overlapping formation position ({}, {})", pos.col, pos.row),
            ));
        }
    }
    Ok(())
}

/// Pure immutable update: move `member_idx` to `target` within the `5×3` grid.
///
/// If another member already occupies `target`, cleanly swaps their coordinates so
/// drag-and-drop rearranging never leaves overlapping slots.
pub fn move_or_swap_formation_pos(
    cfg: &PartyFormationConfig,
    positions: &[FormationPos],
    member_idx: usize,
    target: FormationPos,
) -> Result<Vec<FormationPos>, CoreError> {
    validate_formation_positions(cfg, positions)?;
    if member_idx >= positions.len() {
        return Err(CoreError::rejected(
            GameErrorCode::InvalidTarget,
            format!("member index {member_idx} out of range (len {})", positions.len()),
        ));
    }
    if !is_valid_formation_pos(cfg, target) {
        return Err(CoreError::rejected(
            GameErrorCode::FormationPositionOutOfBounds,
            format!(
                "target formation position ({}, {}) out of bounds for {}x{} grid",
                target.col, target.row, cfg.grid_cols, cfg.grid_rows
            ),
        ));
    }
    let mut next = positions.to_vec();
    let old_pos = next[member_idx];
    if old_pos == target {
        return Ok(next);
    }
    if let Some(other_idx) = next.iter().position(|&p| p == target) {
        next[other_idx] = old_pos;
    }
    next[member_idx] = target;
    Ok(next)
}

/// Find the first unoccupied `(col, row)` in `5×3` following the default preset order
/// (used when a new member joins an active party).
pub fn next_available_formation_pos(
    data: &GameData,
    occupied: &[FormationPos],
) -> Result<FormationPos, CoreError> {
    let cfg = &data.party_formation;
    let used: HashSet<FormationPos> = occupied.iter().copied().collect();
    if let Some(preset) = data.formation_preset(&cfg.default_preset_id) {
        for &pos in &preset.positions {
            if is_valid_formation_pos(cfg, pos) && !used.contains(&pos) {
                return Ok(pos);
            }
        }
    }
    for row in 0..cfg.grid_rows {
        for col in 0..cfg.grid_cols {
            let pos = FormationPos::new(col, row);
            if !used.contains(&pos) {
                return Ok(pos);
            }
        }
    }
    Err(CoreError::rejected(
        GameErrorCode::FormationPositionOverlap,
        "no unoccupied formation position available",
    ))
}

/// Build default formation slots (`default_preset_id` coordinates, every member `Balanced`).
pub fn default_formation_slots(data: &GameData, member_count: usize) -> Vec<FormationSlotConfig> {
    let count = member_count.min(data.party_formation.max_party_size as usize);
    let default_effect = data.party_formation.default_effect;
    let preset_positions: Vec<FormationPos> = data
        .formation_preset(&data.party_formation.default_preset_id)
        .map(|p| p.positions.clone())
        .unwrap_or_else(|| (0..5).map(FormationPos::default_for_slot).collect());

    (0..count)
        .map(|idx| FormationSlotConfig {
            pos: preset_positions
                .get(idx)
                .copied()
                .unwrap_or_else(|| FormationPos::default_for_slot(idx as u8)),
            effect: default_effect,
        })
        .collect()
}

/// Resolve a named coordinate preset from `party_formation.toml` for `member_count` slots.
pub fn apply_preset_positions(
    data: &GameData,
    preset_id: &str,
    member_count: usize,
) -> Result<Vec<FormationPos>, CoreError> {
    let preset = data.formation_preset(preset_id).ok_or_else(|| {
        CoreError::rejected(
            GameErrorCode::BadRequest,
            format!("unknown formation preset '{preset_id}'"),
        )
    })?;
    let count = member_count.min(data.party_formation.max_party_size as usize);
    let positions: Vec<FormationPos> = preset.positions.iter().copied().take(count).collect();
    validate_formation_positions(&data.party_formation, &positions)?;
    Ok(positions)
}

/// Canonical "Pet Follows Owner" rule: a summon pet shares its owner's logical `FormationPos`
/// and renders strictly one decoupled forward step ahead of its owner.
#[inline]
pub const fn resolve_pet_follow_pos(owner_pos: FormationPos) -> FormationPos {
    owner_pos
}

/// Deterministic 2.5D/3D battlefield world coordinate and yaw projection for any `5×3` hero slot
/// or its paired front-attached summon pet ("宠跟人走").
///
/// Decoupling `row_spacing` (`1.35`) from `pet_forward_offset` (`0.62`) guarantees every pet sits
/// closer to its own owner (`0.62`) than to any hero standing directly ahead (`0.73`), ensuring
/// clear visual pairing and zero overlapping/clipping across all 15 grid cells on both sides.
pub fn resolve_formation_world_coords(
    side: BattleSide,
    pos: FormationPos,
    is_pet: bool,
    row_spacing: f32,
    pet_forward_offset: f32,
) -> ([f32; 3], f32) {
    let col = pos.col.min(FORMATION_GRID_COLS - 1) as f32;
    let row = pos.row.min(FORMATION_GRID_ROWS - 1) as f32;
    let lane = col - 2.0; // -2.0 .. +2.0 centered on col 2
    let hero_row_offset = BASE_FRONT_ROW_OFFSET + row * row_spacing;
    let row_offset = if is_pet {
        (hero_row_offset - pet_forward_offset).max(0.85)
    } else {
        hero_row_offset
    };

    let diag_x = lane * 1.15;
    let diag_z = lane * 0.95;

    match side {
        BattleSide::TeamA => {
            let x = row_offset * 0.85 + diag_x * 0.72;
            let z = row_offset * 0.72 - diag_z * 0.72;
            ([x, 0.0, z], -135.0)
        }
        BattleSide::TeamB => {
            let x = -row_offset * 0.85 + diag_x * 0.72;
            let z = -row_offset * 0.72 - diag_z * 0.72;
            ([x, 0.0, z], 45.0)
        }
    }
}

/// Resolve numeric combat modifiers for `(effect, is_pet)`.
///
/// **Ironclad rule**: whenever `is_pet == true` (or `applies_to_pets == false` for pets),
/// strictly returns `PartyEffectModifiers::NEUTRAL` (all 1.0×, 0% delta) so pets never gain
/// or lose combat stats from party effects.
pub fn resolve_party_effect_modifiers(
    data: &GameData,
    effect: PartyEffectKind,
    is_pet: bool,
) -> PartyEffectModifiers {
    if is_pet && !data.party_formation.applies_to_pets {
        return PartyEffectModifiers::NEUTRAL;
    }
    if is_pet {
        return PartyEffectModifiers::NEUTRAL;
    }
    let Some(spec) = data.party_effect(effect) else {
        return PartyEffectModifiers::NEUTRAL;
    };
    PartyEffectModifiers {
        effect,
        dmg_dealt_pct: spec.dmg_dealt_pct,
        dmg_taken_pct: spec.dmg_taken_pct,
        spd_pct: spec.spd_pct,
        hp_pct: spec.hp_pct,
        dmg_dealt_mult: (1.0 + spec.dmg_dealt_pct as f32 / 100.0).max(0.10),
        dmg_taken_mult: (1.0 + spec.dmg_taken_pct as f32 / 100.0).max(0.10),
        spd_mult: (1.0 + spec.spd_pct as f32 / 100.0).max(0.10),
        hp_mult: (1.0 + spec.hp_pct as f32 / 100.0).max(0.10),
    }
}

/// Pure immutable stat panel transform applying character `hp_mult` and `spd_mult`
/// (`Speed` and `Vitality` effects). Damage dealt/taken multipliers are applied during hit resolution.
pub fn apply_party_effect_to_stats(
    stats: CombatStats,
    mods: PartyEffectModifiers,
) -> CombatStats {
    CombatStats {
        hp: ((stats.hp as f32) * mods.hp_mult).round().max(1.0) as u32,
        spd: ((stats.spd as f32) * mods.spd_mult).round().max(1.0) as u32,
        ..stats
    }
}
