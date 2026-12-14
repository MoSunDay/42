//! Pure-functional battle-unit assembler bridging `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`)
//! onto `game-core`'s player-identical stat, pet-rating, artifact, and `BattleUnitInit` engines.
//!
//! Guarantees that selecting `6★ 甲` produces real Jia-grade 6-slot equipment + Lv6 safe gems +
//! Jia-rated pets, `7★ 甲+` produces burned Jia equipment + Lv10 potential gems + burned Jia pets,
//! and `1★ 戊-` produces weakened Wu equipment + 0 gems + weakened Wu pets.

use game_data::{ChallengeStar, ClassId, GameData};
use shared_proto::{
    CombatStats, EquipSnapshot, EquippedAppearanceEntry, TalentAllocation, UnitRef,
};
use xiantier::{
    build_tiered_equipment_with_stage_offset, build_tiered_pet_blueprint, error_code,
    resolve_tier_ai_preset, select_tiered_artifacts, TierError, BPS_SCALE,
};

use crate::artifacts::{ArtifactInstance, ArtifactLoadout};
use crate::battle::{BattleUnitInit, SkillBuild};
use crate::error::CoreError;
use crate::pet_rating::{evaluate_pet_rating, validate_pet_skill_slots};
use crate::pets::PetInstance;
use crate::stats::{compute_character_base_stats, compute_character_stats};

/// Complete player-identical gear & stat assembly produced for one tiered NPC combatant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TieredNpcGearAssembly {
    pub star: ChallengeStar,
    pub stats: CombatStats,
    pub equipped_items: Vec<EquipSnapshot>,
    pub appearances: Vec<EquippedAppearanceEntry>,
}

/// Assemble player-identical 7-stat combat panel, 6-slot `EquipSnapshot`s, and 3D paper-doll
/// appearances for an NPC hero at `star`.
pub fn assemble_tiered_npc_stats(
    data: &GameData,
    class_id: ClassId,
    star: ChallengeStar,
    seed: u64,
) -> Result<TieredNpcGearAssembly, CoreError> {
    assemble_tiered_npc_stats_with_stage_offset(data, class_id, star, BPS_SCALE, seed)
}

/// Assemble player-identical NPC hero stats with an optional multi-stage offset (`10_000 = 1.00x`).
pub fn assemble_tiered_npc_stats_with_stage_offset(
    data: &GameData,
    class_id: ClassId,
    star: ChallengeStar,
    stage_offset_bps: u32,
    seed: u64,
) -> Result<TieredNpcGearAssembly, CoreError> {
    let bp = build_tiered_equipment_with_stage_offset(data, class_id, star, stage_offset_bps, seed)
        .map_err(tier_err_to_core)?;

    let full_stats = compute_character_stats(data, class_id, &bp.equipped_items)?;
    let final_stats = if bp.base_stat_scale_bps == BPS_SCALE {
        full_stats
    } else {
        let raw_base = compute_character_base_stats(data, class_id)?;
        let scaled_base = scale_base_combat_stats(raw_base, bp.base_stat_scale_bps);
        // Preserve exact gear delta (already scaled by `equip_scale_bps * stage_offset_bps`) without double scaling.
        let gear_delta = diff_stats(full_stats, raw_base);
        add_combat_stats(scaled_base, gear_delta)
    };

    Ok(TieredNpcGearAssembly {
        star,
        stats: final_stats,
        equipped_items: bp.equipped_items,
        appearances: bp.appearances,
    })
}

/// Assemble a fully validated, 3-factor rating-checked `PetInstance` matching `star`
/// (including World-Guild-War `burn_active = true` 燃魂 on `7★ 甲+`).
pub fn assemble_tiered_npc_pet(
    data: &GameData,
    pet_id: u64,
    archetype_id: &str,
    star: ChallengeStar,
    seed: u64,
) -> Result<PetInstance, CoreError> {
    let bp = build_tiered_pet_blueprint(data, pet_id, archetype_id, star, seed)
        .map_err(tier_err_to_core)?;
    let arch = data
        .pet(archetype_id)
        .ok_or_else(|| CoreError::UnknownPetArchetype(archetype_id.to_string()))?;

    validate_pet_skill_slots(data, &bp.skills)?;
    let (breakdown, grade) = evaluate_pet_rating(data, bp.aptitude, &bp.skills);

    Ok(PetInstance {
        pet_id,
        archetype_id: arch.id.clone(),
        name: arch.name.clone(),
        role: arch.role,
        grade,
        aptitude: bp.aptitude,
        traits: arch.traits.clone(),
        skills: bp.skills,
        rating_score: breakdown.total_score,
        rating_breakdown: breakdown,
        generation: 1,
        burn_active: bp.burn_active,
        burn_war_epoch: if bp.burn_active { Some(1) } else { None },
        tradable: false,
    })
}

/// Assemble a star-capped `ArtifactLoadout` obeying `xiantier`'s slot and grade caps.
pub fn assemble_tiered_npc_artifacts(
    data: &GameData,
    star: ChallengeStar,
    preferred_ids: &[&str],
    base_item_id: u64,
) -> Result<ArtifactLoadout, CoreError> {
    let selected = select_tiered_artifacts(data, star, preferred_ids).map_err(tier_err_to_core)?;
    let mut loadout = ArtifactLoadout::new();
    for (idx, (aid, grade)) in selected.into_iter().enumerate() {
        let inst = ArtifactInstance::new(
            data,
            base_item_id.saturating_add(idx as u64),
            aid,
            grade,
            10,
        )?;
        loadout.equip(data, inst, idx)?;
    }
    Ok(loadout)
}

/// One-stop pure functional assembler producing a complete battle-ready `BattleUnitInit`
/// (stats, skill build, tiered artifacts, tiered pets, 6-slot appearances, and tiered initial rage).
#[allow(clippy::too_many_arguments)]
pub fn assemble_tiered_npc_unit(
    data: &GameData,
    unit_ref: UnitRef,
    name: impl Into<String>,
    class_id: ClassId,
    talents: &[TalentAllocation],
    artifact_ids: &[&str],
    pet_specs: &[(u64, &str)],
    star: ChallengeStar,
    stage_offset_bps: u32,
    seed: u64,
) -> Result<BattleUnitInit, CoreError> {
    let cls = data.class(class_id).ok_or(CoreError::UnknownClass(class_id))?;
    let gear = assemble_tiered_npc_stats_with_stage_offset(
        data,
        class_id,
        star,
        stage_offset_bps,
        seed,
    )?;
    let ai_preset = resolve_tier_ai_preset(data, star).map_err(tier_err_to_core)?;
    let build = if talents.is_empty() {
        SkillBuild::base_only(class_id)
    } else {
        SkillBuild::validate_and_create(data, class_id, talents)?
    };
    let artifact_base_id = 850_000u64
        .saturating_add((unit_ref.slot as u64) * 100)
        .saturating_add((star.as_u8() as u64) * 10);
    let artifacts = assemble_tiered_npc_artifacts(data, star, artifact_ids, artifact_base_id)?;

    let mut pets = Vec::with_capacity(pet_specs.len());
    for (idx, &(pet_id, archetype_id)) in pet_specs.iter().enumerate() {
        let pet_seed = seed ^ ((idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        pets.push(assemble_tiered_npc_pet(data, pet_id, archetype_id, star, pet_seed)?);
    }

    let mut unit = BattleUnitInit::hero(
        unit_ref,
        name,
        class_id,
        cls.hero_asset_id.clone(),
        gear.stats,
    )
    .with_build(build)
    .with_artifacts(artifacts)
    .with_pet_roster(pets)
    .with_equipped_appearances(gear.appearances);
    unit.initial_rage = ai_preset.initial_rage;
    Ok(unit)
}

fn tier_err_to_core(err: TierError) -> CoreError {
    CoreError::rejected(error_code(&err), err.to_string())
}

const fn scale_u32_bps(val: u32, bps: u32) -> u32 {
    (((val as u64) * (bps as u64) + (BPS_SCALE as u64 / 2)) / (BPS_SCALE as u64)) as u32
}

const fn scale_base_combat_stats(mut s: CombatStats, bps: u32) -> CombatStats {
    s.hp = scale_u32_bps(s.hp, bps);
    s.mp = scale_u32_bps(s.mp, bps);
    s.patk = scale_u32_bps(s.patk, bps);
    s.pdef = scale_u32_bps(s.pdef, bps);
    s.matk = scale_u32_bps(s.matk, bps);
    s.mdef = scale_u32_bps(s.mdef, bps);
    s.spd = scale_u32_bps(s.spd, bps);
    s
}

const fn diff_stats(total: CombatStats, base: CombatStats) -> CombatStats {
    CombatStats {
        hp: total.hp.saturating_sub(base.hp),
        mp: total.mp.saturating_sub(base.mp),
        patk: total.patk.saturating_sub(base.patk),
        pdef: total.pdef.saturating_sub(base.pdef),
        matk: total.matk.saturating_sub(base.matk),
        mdef: total.mdef.saturating_sub(base.mdef),
        spd: total.spd.saturating_sub(base.spd),
        crit_pct: total.crit_pct.saturating_sub(base.crit_pct),
        seal_hit_pct: total.seal_hit_pct.saturating_sub(base.seal_hit_pct),
        seal_resist_pct: total.seal_resist_pct.saturating_sub(base.seal_resist_pct),
        heal_pct: total.heal_pct.saturating_sub(base.heal_pct),
    }
}

const fn add_combat_stats(mut a: CombatStats, b: CombatStats) -> CombatStats {
    a.hp = a.hp.saturating_add(b.hp);
    a.mp = a.mp.saturating_add(b.mp);
    a.patk = a.patk.saturating_add(b.patk);
    a.pdef = a.pdef.saturating_add(b.pdef);
    a.matk = a.matk.saturating_add(b.matk);
    a.mdef = a.mdef.saturating_add(b.mdef);
    a.spd = a.spd.saturating_add(b.spd);
    a.crit_pct = a.crit_pct.saturating_add(b.crit_pct);
    a.seal_hit_pct = a.seal_hit_pct.saturating_add(b.seal_hit_pct);
    a.seal_resist_pct = a.seal_resist_pct.saturating_add(b.seal_resist_pct);
    a.heal_pct = a.heal_pct.saturating_add(b.heal_pct);
    a
}
