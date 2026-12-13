//! Interactive PVE loot persistence & hero BattleUnitInit hydration from SQLite snapshots.

use std::collections::HashMap;

use game_core::{
    ArtifactInstance, ArtifactLoadout, BattleUnitInit, DeterministicRng, PetInstance, SkillBuild,
};
use game_data::{EnlightenmentSchool, GameData, GemKind, Grade};
use shared_proto::{CharSnapshot, UnitRef};

use crate::daily::{
    grant_artifact_in_tx, grant_enlightenment_stone_in_tx, grant_gems_in_tx, grant_silver_in_tx,
};
use crate::db::{Database, DbError};

pub(super) fn grant_interactive_pve_rewards(
    db: &Database,
    data: &GameData,
    char_id: u64,
    encounter: &str,
    seed: u64,
) -> Result<Vec<String>, DbError> {
    let mut rng = DeterministicRng::new(seed ^ 0x5A17_9C2D);
    let gems = [
        GemKind::Chiyang,
        GemKind::Xuanling,
        GemKind::Xuantie,
        GemKind::Biyu,
        GemKind::Liufeng,
        GemKind::Changsheng,
    ];
    let gem = gems[(rng.next_u64() as usize) % gems.len()];

    db.with_immediate_tx(|tx| {
        let mut rewards = Vec::new();
        match encounter {
            "star_mansion" => {
                grant_silver_in_tx(tx, char_id, 25_000)?;
                rewards.push("银两 +25,000".into());
                grant_gems_in_tx(tx, data, char_id, gem, 2, 2)?;
                rewards.push(format!("{gem:?} Lv2 ×2"));
                rewards.extend(crate::equip_forge::grant_activity_materials_in_tx(
                    tx,
                    data,
                    char_id,
                    Some("M07"),
                    "star_mansions",
                    seed,
                )?);
            }
            "tower_trial" => {
                grant_silver_in_tx(tx, char_id, 18_000)?;
                rewards.push("银两 +18,000".into());
                grant_gems_in_tx(tx, data, char_id, gem, 2, 2)?;
                rewards.push(format!("{gem:?} Lv2 ×2"));
                grant_enlightenment_stone_in_tx(tx, char_id, EnlightenmentSchool::Yanyang, Grade::Bing, 1)?;
                rewards.push("丙品炎阳点化灵石 ×1".into());
                rewards.extend(crate::equip_forge::grant_activity_materials_in_tx(
                    tx,
                    data,
                    char_id,
                    Some("M04"),
                    "nine_heavens_tower",
                    seed,
                )?);
            }
            "hexagram_boss" => {
                grant_silver_in_tx(tx, char_id, 40_000)?;
                rewards.push("银两 +40,000".into());
                rewards.extend(crate::equip_forge::grant_activity_materials_in_tx(
                    tx,
                    data,
                    char_id,
                    Some("M10"),
                    "hexagram_trials",
                    seed,
                )?);
                if let Some(art_spec) = data.artifacts.artifacts.get((rng.next_u64() as usize) % data.artifacts.artifacts.len()) {
                    let _ = grant_artifact_in_tx(tx, data, char_id, &art_spec.id, Grade::Yi, 8)?;
                    rewards.push(format!("[乙品] 法器「{}」", art_spec.name));
                }
            }
            _ => {
                grant_silver_in_tx(tx, char_id, 12_000)?;
                rewards.push("银两 +12,000".into());
                grant_gems_in_tx(tx, data, char_id, gem, 1, 1)?;
                rewards.push(format!("{gem:?} Lv1 ×1"));
                rewards.extend(crate::equip_forge::grant_activity_materials_in_tx(
                    tx,
                    data,
                    char_id,
                    Some("M03"),
                    "dao_sparring",
                    seed,
                )?);
            }
        }
        Ok(rewards)
    })
}

pub(super) fn build_hero_unit_init(
    data: &GameData,
    unit_ref: UnitRef,
    snap: &CharSnapshot,
    artifact_db_ids: &mut HashMap<(UnitRef, u8), u64>,
) -> BattleUnitInit {
    let build = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));

    let mut loadout = ArtifactLoadout::new();
    for a in &snap.artifacts {
        if let Some(slot_idx) = a.equipped_slot {
            if let Ok(inst) =
                ArtifactInstance::new(data, a.item_id, a.artifact_id.clone(), a.grade, a.charges)
            {
                if loadout.equip(data, inst, slot_idx as usize).is_ok() {
                    artifact_db_ids.insert((unit_ref, slot_idx), a.item_id);
                }
            }
        }
    }

    let mut slotted_pets: Vec<(u8, PetInstance)> = snap
        .pets
        .iter()
        .filter_map(|p| {
            let slot = p.loadout_slot?;
            Some((slot, PetInstance::from_snapshot(p)))
        })
        .collect();
    slotted_pets.sort_by_key(|(s, _)| *s);

    let mut init = BattleUnitInit::hero(
        unit_ref,
        snap.name.clone(),
        snap.class_id,
        snap.hero_asset_id.clone(),
        snap.stats,
    )
    .with_build(build)
    .with_artifacts(loadout)
    .with_slotted_pet_roster(slotted_pets)
    .with_appearance(snap.appearance.clone())
    .with_equipped_appearances(shared_proto::extract_equipped_appearances(&snap.equipment));
    if !snap.sect_chosen {
        init.class_id = None;
        init.skill_build = None;
    }
    init.initial_rage = 50;
    init
}
