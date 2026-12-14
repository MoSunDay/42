//! Interactive PVE loot persistence & hero BattleUnitInit hydration from SQLite snapshots.

use std::collections::HashMap;

use game_core::{
    ArtifactInstance, ArtifactLoadout, BattleUnitInit, DeterministicRng, PetInstance, SkillBuild,
};
use game_data::{ChallengeStar, DialogueChallengeKind, EnlightenmentSchool, GameData, GemKind, Grade};
use xiantier::{
    compute_reward_scale, format_reward_scale_banner, resolve_and_validate_star,
    scale_quantity_at_least_one, scale_silver,
};
use shared_proto::{CharSnapshot, GameErrorCode, UnitRef};

use crate::daily::{
    grant_artifact_in_tx, grant_enlightenment_stone_in_tx, grant_gems_in_tx, grant_silver_in_tx,
    DailyQuotaService,
};
use crate::db::{Database, DbError};

#[allow(clippy::too_many_arguments)]
pub(super) fn grant_interactive_pve_rewards(
    db: &Database,
    data: &GameData,
    char_id: u64,
    encounter: &str,
    challenge_kind: Option<DialogueChallengeKind>,
    challenge_star: Option<ChallengeStar>,
    quota_day: i64,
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

    let kind = challenge_kind
        .or_else(|| DialogueChallengeKind::from_encounter_key(encounter))
        .unwrap_or(DialogueChallengeKind::DaoSparring);
    let resolved_star = challenge_star.unwrap_or_else(|| {
        resolve_and_validate_star(data, kind, None).unwrap_or(ChallengeStar::Star3Ding)
    });
    let scale = compute_reward_scale(data, kind, resolved_star).ok();

    let calc_silver = |base: u32| -> u32 {
        scale.as_ref().map_or(base, |sc| scale_silver(base, sc))
    };
    let calc_qty = |base: u32, salt: u64| -> u32 {
        scale
            .as_ref()
            .map_or(base, |sc| scale_quantity_at_least_one(base, sc.material_qty_mult_bps, seed ^ salt))
    };

    db.with_immediate_tx(|tx| {
        let mut rewards = Vec::new();
        if let Some(sc) = &scale {
            rewards.push(format_reward_scale_banner(sc));
        }
        if let Some(act_spec) = data.activity(kind.activity_id()) {
            match DailyQuotaService::consume_quota_in_tx(
                tx,
                data,
                char_id,
                &act_spec.id,
                1,
                true,
                quota_day,
            ) {
                Ok(q) => {
                    rewards.push(format!(
                        "今日「{}」日常进度：{}/{}（剩余 {} 次）",
                        act_spec.name, q.used_today, q.daily_limit, q.banked_charges
                    ));
                }
                Err(e) if e.error_code() == GameErrorCode::DailyQuotaExhausted => {
                    rewards.push(format!(
                        "今日「{}」奖励配额已满（本次实战演练胜利不发放重复奖励）",
                        act_spec.name
                    ));
                    return Ok(rewards);
                }
                Err(e) => return Err(e),
            }
        }
        match encounter {
            "star_mansion" => {
                let silver = calc_silver(25_000);
                grant_silver_in_tx(tx, char_id, silver as i64)?;
                rewards.push(format!("银两 +{silver}"));
                let gem_qty = calc_qty(2, 0x101);
                grant_gems_in_tx(tx, data, char_id, gem, 2, gem_qty)?;
                rewards.push(format!("{gem:?} Lv2 ×{gem_qty}"));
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
                let silver = calc_silver(18_000);
                grant_silver_in_tx(tx, char_id, silver as i64)?;
                rewards.push(format!("银两 +{silver}"));
                let gem_qty = calc_qty(2, 0x202);
                grant_gems_in_tx(tx, data, char_id, gem, 2, gem_qty)?;
                rewards.push(format!("{gem:?} Lv2 ×{gem_qty}"));
                let stone_grade = if resolved_star >= ChallengeStar::Star6Jia { Grade::Yi } else { Grade::Bing };
                let stone_qty = calc_qty(1, 0x203);
                grant_enlightenment_stone_in_tx(tx, char_id, EnlightenmentSchool::Yanyang, stone_grade, stone_qty)?;
                rewards.push(format!("{}炎阳点化灵石 ×{stone_qty}", stone_grade.zh_title()));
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
                let silver = calc_silver(40_000);
                grant_silver_in_tx(tx, char_id, silver as i64)?;
                rewards.push(format!("银两 +{silver}"));
                rewards.extend(crate::equip_forge::grant_activity_materials_in_tx(
                    tx,
                    data,
                    char_id,
                    Some("M10"),
                    "hexagram_trials",
                    seed,
                )?);
                if let Some(art_spec) = data.artifacts.artifacts.get((rng.next_u64() as usize) % data.artifacts.artifacts.len()) {
                    let art_grade = if resolved_star >= ChallengeStar::Star6Jia && art_spec.max_grade >= Grade::Jia {
                        Grade::Jia
                    } else {
                        Grade::Yi.min(art_spec.max_grade).max(art_spec.min_grade)
                    };
                    let _ = grant_artifact_in_tx(tx, data, char_id, &art_spec.id, art_grade, 8)?;
                    rewards.push(format!("[{}] 法器「{}」", art_grade.zh_title(), art_spec.name));
                }
            }
            _ => {
                let silver = calc_silver(12_000);
                grant_silver_in_tx(tx, char_id, silver as i64)?;
                rewards.push(format!("银两 +{silver}"));
                let gem_qty = calc_qty(1, 0x301);
                grant_gems_in_tx(tx, data, char_id, gem, 1, gem_qty)?;
                rewards.push(format!("{gem:?} Lv1 ×{gem_qty}"));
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

pub(crate) fn build_hero_unit_init(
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
