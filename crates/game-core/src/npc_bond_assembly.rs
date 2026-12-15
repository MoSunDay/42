//! Pure-functional combat unit assembler for humanized NPCs (party companions & PK duel opponents).
//!
//! Guarantees:
//! - Fixed sect (`npc.class_id`)
//! - Fixed 3D humanoid face/hair & fixed 6-slot equipment appearances (`npc.fixed_appearance`)
//! - Fixed summon spirit beast (`npc.fixed_pet`: fixed archetype, fixed custom name, fixed skill seed)
//! - Concrete combat rating & pet rating strictly aligned with the player's TianGan tier (`aligned_star`).

use game_data::{ChallengeStar, ClassId, EquipSlot, FormationPos, GameData, Grade, NpcProfileSpec, PartyEffectKind};
use shared_proto::{EquippedAppearanceEntry, HeroAppearance, HeroGender, UnitRef};

use crate::battle::BattleUnitInit;
use crate::error::CoreError;
use crate::npc_tier_assembly::{
    assemble_tiered_npc_artifacts, assemble_tiered_npc_pet, assemble_tiered_npc_stats,
};
use crate::battle::SkillBuild;
use crate::pets::PetInstance;
use xiantier::{error_code, resolve_tier_ai_preset, resolve_tier_spec};

/// Default sect-aligned tactical artifact preferences for humanized NPCs.
pub fn preferred_artifacts_for_sect(class_id: ClassId) -> &'static [&'static str] {
    match class_id {
        ClassId::Lingxu => &["art_hanyu_pendant", "art_suohun_bell", "art_liangyi_mirror", "art_xuanhuang_bell"],
        ClassId::Tianjian => &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_xuanjia_shield"],
        ClassId::Xuanlei => &["art_lihuo_lamp", "art_chixiao_banner", "art_xuanhuang_bell", "art_liangyi_mirror"],
        ClassId::Jishi => &["art_ganlin_chalice", "art_taiqing_vase", "art_zhenyue_seal", "art_xuanjia_shield"],
    }
}

/// Pure helper converting `NpcProfileSpec`'s fixed appearance into `HeroAppearance`.
pub fn fixed_hero_appearance(npc: &NpcProfileSpec) -> HeroAppearance {
    let a = &npc.fixed_appearance;
    HeroAppearance {
        gender: HeroGender::from_str_flex(&a.gender),
        hair_style: a.hair_style.clone(),
        hair_color: a.hair_color.clone(),
        skin_tone: a.skin_tone.clone(),
        face_shape: a.face_shape.clone(),
        eye_style: a.eye_style.clone(),
        eye_color: a.eye_color.clone(),
        brow_style: a.brow_style.clone(),
        mouth_style: a.mouth_style.clone(),
        face_width_pct: 100,
        chin_length_pct: 100,
        eye_scale_pct: 100,
        eye_spacing_pct: 100,
        brow_tilt_pct: 100,
        lip_hue_idx: a.lip_hue_idx.min(4),
    }
}

/// Pure helper building fixed 6-slot `EquippedAppearanceEntry` rendered at `grade`/`burn_active`.
pub fn fixed_equipped_appearances(
    npc: &NpcProfileSpec,
    grade: Grade,
    burn_active: bool,
) -> Vec<EquippedAppearanceEntry> {
    let a = &npc.fixed_appearance;
    vec![
        EquippedAppearanceEntry { slot: EquipSlot::Weapon, appearance_id: a.weapon_appearance_id.clone(), grade, burn_active },
        EquippedAppearanceEntry { slot: EquipSlot::Armor, appearance_id: a.armor_appearance_id.clone(), grade, burn_active },
        EquippedAppearanceEntry { slot: EquipSlot::Helmet, appearance_id: a.helmet_appearance_id.clone(), grade, burn_active },
        EquippedAppearanceEntry { slot: EquipSlot::Belt, appearance_id: a.belt_appearance_id.clone(), grade, burn_active },
        EquippedAppearanceEntry { slot: EquipSlot::Boots, appearance_id: a.boots_appearance_id.clone(), grade, burn_active },
        EquippedAppearanceEntry { slot: EquipSlot::Necklace, appearance_id: a.necklace_appearance_id.clone(), grade, burn_active },
    ]
}

/// Assemble the NPC's fixed signature summon spirit beast aligned to `aligned_star`.
pub fn assemble_humanized_npc_fixed_pet(
    data: &GameData,
    npc: &NpcProfileSpec,
    aligned_star: ChallengeStar,
    pet_id: u64,
) -> Result<PetInstance, CoreError> {
    let mut pet = assemble_tiered_npc_pet(
        data,
        pet_id,
        &npc.fixed_pet.archetype_id,
        aligned_star,
        npc.fixed_pet.signature_seed,
    )?;
    pet.name = npc.fixed_pet.pet_name.clone();
    Ok(pet)
}

/// Assemble a complete humanized NPC `BattleUnitInit` (fixed sect, fixed face/hair, fixed 6-slot
/// gear appearance, fixed summon pet in roster slot 0, and stats strictly aligned to `aligned_star`).
#[allow(clippy::too_many_arguments)]
pub fn assemble_humanized_npc_unit(
    data: &GameData,
    npc: &NpcProfileSpec,
    unit_ref: UnitRef,
    aligned_star: ChallengeStar,
    formation_pos: Option<FormationPos>,
    party_effect: PartyEffectKind,
) -> Result<BattleUnitInit, CoreError> {
    let gear = assemble_tiered_npc_stats(
        data,
        npc.class_id,
        aligned_star,
        npc.fixed_pet.signature_seed ^ 0x5A5A_A5A5,
    )?;
    let tier_spec = resolve_tier_spec(data, aligned_star)
        .map_err(|e| CoreError::rejected(error_code(&e), e.to_string()))?;
    let ai_preset = resolve_tier_ai_preset(data, aligned_star)
        .map_err(|e| CoreError::rejected(error_code(&e), e.to_string()))?;
    let artifact_base_id = 950_000u64
        .saturating_add((unit_ref.slot as u64) * 100)
        .saturating_add((aligned_star.as_u8() as u64) * 10);
    let artifacts = assemble_tiered_npc_artifacts(
        data,
        aligned_star,
        preferred_artifacts_for_sect(npc.class_id),
        artifact_base_id,
    )?;
    let fixed_pet_id = 9_500_000u64
        .saturating_add(npc.fixed_pet.signature_seed % 100_000)
        .saturating_add((unit_ref.slot as u64) * 1_000);
    let fixed_pet = assemble_humanized_npc_fixed_pet(data, npc, aligned_star, fixed_pet_id)?;

    let hero_app = fixed_hero_appearance(npc);
    let base_asset = shared_proto::base_hero_asset_for_gender(hero_app.gender).to_string();
    let fixed_gear_apps = fixed_equipped_appearances(npc, aligned_star.base_grade(), tier_spec.equip_burn_active);

    let mut unit = BattleUnitInit::hero(
        unit_ref,
        npc.name.clone(),
        npc.class_id,
        base_asset,
        gear.stats,
    )
    .with_build(SkillBuild::base_only(npc.class_id))
    .with_artifacts(artifacts)
    .with_pet_roster(vec![fixed_pet])
    .with_appearance(hero_app)
    .with_equipped_appearances(fixed_gear_apps);
    if let Some(pos) = formation_pos {
        unit = unit.with_formation(pos, party_effect);
    } else {
        unit = unit.with_party_effect(party_effect);
    }
    unit.initial_rage = ai_preset.initial_rage;
    Ok(unit)
}
