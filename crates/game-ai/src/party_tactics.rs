//! Pure-functional AI tactical scoring helpers for the 5 mutually balanced Party Effects
//! and smart NPC squad `5×3` free-formation configuration.
//!
//! Strictly respects character-only rules: pets always receive neutral `1.0` / `0.0` priority
//! modifiers and strictly inherit their owner's `FormationPos` ("宠跟人走").

use game_core::battle::{BattleEngine, BattleUnitInit};
use game_core::apply_preset_positions;
use game_data::{ClassId, GameData, PartyEffectKind};
use shared_proto::TurnCommand;

use crate::blackboard::ActionIntent;
use crate::features::BattleFeatures;
use crate::utility::ScoredAction;

/// Pure target-focus multiplier based on the target's `PartyEffectKind`.
///
/// - Exploits fragile `Offense` (`+15%` taken) and low-HP `Speed` (`-12%` HP) heroes
/// - Avoids wasting burst into `DamageReduction` (`-15%` taken) walls
/// - Strictly neutral (`1.0`) for summon pets and `Balanced` heroes
#[inline]
pub fn party_effect_focus_multiplier(effect: PartyEffectKind, is_pet: bool) -> f32 {
    if is_pet {
        return 1.0;
    }
    match effect {
        PartyEffectKind::Offense => 1.14,
        PartyEffectKind::Speed => 1.10,
        PartyEffectKind::Balanced => 1.00,
        PartyEffectKind::Vitality => 0.94,
        PartyEffectKind::DamageReduction => 0.86,
    }
}

/// Pure seal-priority bonus based on the target's `PartyEffectKind` & role.
///
/// Prioritizes shutting down fast `Speed` controllers/attackers and high-burst `Offense` threats,
/// while recognizing `DamageReduction` Jishi healers retain full healing potency.
#[inline]
pub fn party_effect_seal_bonus(
    effect: PartyEffectKind,
    is_pet: bool,
    class_id: Option<ClassId>,
) -> f32 {
    if is_pet {
        return 0.0;
    }
    match effect {
        PartyEffectKind::Speed => 18.0,
        PartyEffectKind::Offense => 14.0,
        PartyEffectKind::DamageReduction => {
            if class_id == Some(ClassId::Jishi) {
                6.0
            } else {
                -10.0
            }
        }
        PartyEffectKind::Balanced | PartyEffectKind::Vitality => 0.0,
    }
}

/// Apply party-effect awareness shaping to a single scored candidate action.
pub fn shape_candidate_for_party_effects(
    engine: &BattleEngine,
    features: &BattleFeatures,
    cand: &mut ScoredAction,
) {
    let target_opt = match &cand.command {
        TurnCommand::BasicAttack { target }
        | TurnCommand::UseSkill { target, .. }
        | TurnCommand::UseArtifact { target, .. } => Some(*target),
        _ => None,
    };
    let Some(t_ref) = target_opt else {
        return;
    };
    if t_ref.side != features.enemy_side {
        return;
    }
    let Some(t_unit) = engine.unit(t_ref) else {
        return;
    };
    match &cand.intent {
        ActionIntent::FocusDamage { .. } => {
            cand.score *= party_effect_focus_multiplier(t_unit.party_effect, t_unit.is_pet);
        }
        ActionIntent::Seal(_) => {
            cand.score += party_effect_seal_bonus(
                t_unit.party_effect,
                t_unit.is_pet,
                t_unit.class_id,
            );
        }
        _ => {}
    }
}

/// Pure helper equipping an NPC `BattleUnitInit` squad with a validated `5×3` preset
/// and per-hero `PartyEffectKind` assignments (while strictly enforcing "宠跟人走" and
/// keeping pets at `PartyEffectKind::Balanced`).
pub fn apply_party_formation_to_squad(
    units: &[BattleUnitInit],
    preset_id: &str,
    hero_effects: &[PartyEffectKind],
    data: &GameData,
) -> Vec<BattleUnitInit> {
    let hero_count = units.iter().filter(|u| !u.is_pet).count().max(1);
    let positions = apply_preset_positions(data, preset_id, hero_count)
        .unwrap_or_else(|_| (0..hero_count).map(|i| game_data::FormationPos::default_for_slot(i as u8)).collect());

    let mut hero_pos_by_slot = [game_data::FormationPos::default(); 5];
    let mut out = Vec::with_capacity(units.len());

    for u in units {
        if !u.is_pet {
            let idx = (u.unit_ref.slot as usize).min(positions.len().saturating_sub(1));
            let pos = positions[idx];
            if (u.unit_ref.slot as usize) < 5 {
                hero_pos_by_slot[u.unit_ref.slot as usize] = pos;
            }
            let eff = hero_effects
                .get(u.unit_ref.slot as usize)
                .copied()
                .unwrap_or(PartyEffectKind::Balanced);
            out.push(u.clone().with_formation(pos, eff));
        }
    }

    for u in units {
        if u.is_pet {
            let owner_slot = (u.unit_ref.slot.saturating_sub(5) as usize).min(4);
            let owner_pos = hero_pos_by_slot[owner_slot];
            out.push(u.clone().with_formation(owner_pos, PartyEffectKind::Balanced));
        }
    }
    out
}

/// Pick a smart counter-archetype `(preset_id, [PartyEffectKind; 5])` for NPC boss/elite squads.
pub fn recommended_npc_squad_formation(
    seed: u64,
    classes: &[ClassId],
) -> (&'static str, Vec<PartyEffectKind>) {
    const PRESETS: [&str; 6] = [
        "line_balanced",
        "spearhead_rush",
        "twin_wings",
        "plum_blossom",
        "iron_shell",
        "crane_surge",
    ];
    let preset = PRESETS[(seed as usize) % PRESETS.len()];
    let effects = classes
        .iter()
        .map(|cls| match cls {
            ClassId::Lingxu => PartyEffectKind::Speed,
            ClassId::Tianjian => PartyEffectKind::Offense,
            ClassId::Xuanlei => PartyEffectKind::Offense,
            ClassId::Jishi => PartyEffectKind::DamageReduction,
        })
        .collect();
    (preset, effects)
}
