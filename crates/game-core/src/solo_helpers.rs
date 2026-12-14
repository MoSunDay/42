//! Pure-functional Solo Challenge 4-Helper Squad Builder (`单人挑战帮手编队`).
//!
//! When a solo player enters any challenge mode, spawns 4 random AI helpers with:
//! - Strict 5-person team composition: **1 Healer (`Jishi`) + 1 Sealer (`Lingxu`) + 3 DPS (`Tianjian`/`Xuanlei`)**
//!   adapting automatically to the solo player's own sect!
//! - **Zero pets (`pet_roster = []`)** on all 4 helpers.
//! - **Player-matched power level** ("和自己差不多水平"): helper stats scale from each helper's class base
//!   by the player's actual stat uplift ratios with subtle natural peer variance (`96%..=104%`),
//!   matched talent rank budget, matched artifact tier/count, and matched 3D equipment tier visuals.

use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{BattleSide, CharSnapshot, CombatStats, TalentAllocation, UnitRef};

use crate::artifacts::{ArtifactInstance, ArtifactLoadout};
use crate::battle::{BattleUnitInit, SkillBuild};
use crate::error::CoreError;
use crate::npc_equipment::generate_npc_random_equipment;
use crate::rng::DeterministicRng;
use crate::stats::compute_character_base_stats;

const JISHI_NAMES: [&str; 4] = [
    "青云师妹·济世",
    "妙手灵医·济世",
    "百草丹心·济世",
    "悬壶道友·济世",
];
const LINGXU_NAMES: [&str; 4] = [
    "灵虚道友·封脉",
    "玄符散人·灵虚",
    "玉清阵师·灵虚",
    "星篆道友·灵虚",
];
const TIANJIAN_NAMES: [&str; 4] = [
    "御剑客·天剑",
    "青锋游侠·天剑",
    "问剑师兄·天剑",
    "凌霄剑客·天剑",
];
const XUANLEI_NAMES: [&str; 4] = [
    "雷法客·玄雷",
    "紫霄散人·玄雷",
    "御雷道友·玄雷",
    "天霄法师·玄雷",
];

fn random_dps_class(rng: &mut DeterministicRng) -> ClassId {
    if rng.gen_range_u32(0, 1) == 0 {
        ClassId::Tianjian
    } else {
        ClassId::Xuanlei
    }
}

/// Pure composition planner returning the 4 helper classes `[slot1, slot2, slot3, slot4]`
/// that combine with the solo player (`slot0`) into **1 Healer (`Jishi`) + 1 Sealer (`Lingxu`) + 3 DPS**.
pub fn plan_solo_helper_classes(
    player_class: ClassId,
    player_sect_chosen: bool,
    seed: u64,
) -> [ClassId; 4] {
    let mut rng = DeterministicRng::new(seed ^ 0x5010_D951_A7B3_19C5);
    let effective_class = if player_sect_chosen {
        player_class
    } else {
        ClassId::Tianjian
    };
    match effective_class {
        ClassId::Jishi => [
            ClassId::Lingxu,
            random_dps_class(&mut rng),
            random_dps_class(&mut rng),
            random_dps_class(&mut rng),
        ],
        ClassId::Lingxu => [
            ClassId::Jishi,
            random_dps_class(&mut rng),
            random_dps_class(&mut rng),
            random_dps_class(&mut rng),
        ],
        ClassId::Tianjian | ClassId::Xuanlei => [
            ClassId::Jishi,
            ClassId::Lingxu,
            random_dps_class(&mut rng),
            random_dps_class(&mut rng),
        ],
    }
}

/// Pure helper inferring a representative Tiangan equipment tier from the player's equipped gear.
pub fn infer_player_matched_grade(lead_snap: &CharSnapshot) -> Grade {
    let equipped: Vec<Grade> = lead_snap
        .equipment
        .iter()
        .filter(|e| e.equipped && e.identified)
        .map(|e| e.grade)
        .collect();
    if equipped.is_empty() {
        return Grade::Wu;
    }
    let sum: usize = equipped.iter().map(|g| g.rank_index()).sum();
    let avg = (sum * 2 + equipped.len()) / (equipped.len() * 2);
    match avg {
        0 => Grade::Wu,
        1 => Grade::Ding,
        2 => Grade::Bing,
        3 => Grade::Yi,
        _ => Grade::Jia,
    }
}

/// Pure stat scaler computing peer-level helper combat stats anchored directly to the player's
/// effective combat stats relative to their own class base, with natural `±4%` peer jitter.
pub fn scale_helper_stats_to_player(
    data: &GameData,
    player_class: ClassId,
    player_stats: CombatStats,
    helper_class: ClassId,
    rng: &mut DeterministicRng,
) -> Result<CombatStats, CoreError> {
    let base_p = compute_character_base_stats(data, player_class)?;
    let base_h = compute_character_base_stats(data, helper_class)?;

    let ratio = |cur: u32, base: u32| -> f32 { (cur as f32 / base.max(1) as f32).max(1.0) };
    let hp_r = ratio(player_stats.hp, base_p.hp);
    let mp_r = ratio(player_stats.mp, base_p.mp);
    let atk_r = ratio(player_stats.patk, base_p.patk).max(ratio(player_stats.matk, base_p.matk));
    let pdef_r = ratio(player_stats.pdef, base_p.pdef);
    let mdef_r = ratio(player_stats.mdef, base_p.mdef);
    let spd_r = ratio(player_stats.spd, base_p.spd);

    let jitter = |r: &mut DeterministicRng| -> f32 { r.gen_range_u32(96, 104) as f32 / 100.0 };
    let scale = |base: u32, mul: f32, j: f32| -> u32 {
        ((base as f32 * mul * j).round() as u32).max(base)
    };

    let bonus_crit = player_stats.crit_pct.saturating_sub(base_p.crit_pct);
    let bonus_seal_hit = player_stats.seal_hit_pct.saturating_sub(base_p.seal_hit_pct);
    let bonus_seal_res = player_stats.seal_resist_pct.saturating_sub(base_p.seal_resist_pct);
    let bonus_heal = player_stats.heal_pct.saturating_sub(base_p.heal_pct);

    Ok(CombatStats {
        hp: scale(base_h.hp, hp_r, jitter(rng)),
        mp: scale(base_h.mp, mp_r, jitter(rng)),
        patk: scale(base_h.patk, atk_r, jitter(rng)),
        pdef: scale(base_h.pdef, pdef_r, jitter(rng)),
        matk: scale(base_h.matk, atk_r, jitter(rng)),
        mdef: scale(base_h.mdef, mdef_r, jitter(rng)),
        spd: scale(base_h.spd, spd_r, jitter(rng)),
        crit_pct: base_h.crit_pct.saturating_add(bonus_crit),
        seal_hit_pct: base_h.seal_hit_pct.saturating_add(bonus_seal_hit),
        seal_resist_pct: base_h.seal_resist_pct.saturating_add(bonus_seal_res),
        heal_pct: base_h.heal_pct.saturating_add(bonus_heal),
    })
}

fn build_matched_talents(
    data: &GameData,
    class_id: ClassId,
    point_budget: u8,
) -> Vec<TalentAllocation> {
    if point_budget == 0 {
        return Vec::new();
    }
    let Some(cls) = data.class(class_id) else {
        return Vec::new();
    };
    let mut remaining = point_budget.min(data.classes.bonus_skill_points);
    let mut allocs = Vec::new();
    for t in &cls.talents {
        if remaining == 0 {
            break;
        }
        let take = remaining.min(t.max_rank);
        if take > 0 {
            allocs.push(TalentAllocation {
                talent_id: t.id.clone(),
                rank: take,
            });
            remaining -= take;
        }
    }
    allocs
}

fn signature_artifacts_for_class(class_id: ClassId) -> &'static [&'static str] {
    match class_id {
        ClassId::Jishi => &["art_xuanjia_shield", "art_hanyu_pendant", "art_ganlin_chalice"],
        ClassId::Lingxu => &["art_chengfeng_seal", "art_xuanshuang_seal", "art_suohun_bell"],
        ClassId::Tianjian => &["art_cangqiong_drum", "art_suiyue_hammer", "art_guanri_cone"],
        ClassId::Xuanlei => &["art_zhenyue_seal", "art_chengfeng_seal", "art_lihuo_lamp"],
    }
}

fn clamp_grade_to_range(target: Grade, min_g: Grade, max_g: Grade) -> Grade {
    if target < min_g {
        min_g
    } else if target > max_g {
        max_g
    } else {
        target
    }
}

fn build_matched_artifact_loadout(
    data: &GameData,
    class_id: ClassId,
    matched_grade: Grade,
    player_equipped_art_count: usize,
    uid_base: u64,
) -> ArtifactLoadout {
    let mut loadout = ArtifactLoadout::new();
    let count = player_equipped_art_count.min(3);
    if count == 0 {
        return loadout;
    }
    let full_charges = data.artifacts.max_charges;
    for (idx, art_id) in signature_artifacts_for_class(class_id)
        .iter()
        .take(count)
        .enumerate()
    {
        if let Some(spec) = data.artifact(art_id) {
            let grade = clamp_grade_to_range(matched_grade, spec.min_grade, spec.max_grade);
            if let Ok(inst) = ArtifactInstance::new(
                data,
                uid_base + idx as u64,
                *art_id,
                grade,
                full_charges,
            ) {
                let _ = loadout.equip(data, inst, idx);
            }
        }
    }
    loadout
}

fn pick_helper_name(class_id: ClassId, rng: &mut DeterministicRng, used: &mut Vec<&'static str>) -> String {
    let pool: &[&'static str] = match class_id {
        ClassId::Jishi => &JISHI_NAMES,
        ClassId::Lingxu => &LINGXU_NAMES,
        ClassId::Tianjian => &TIANJIAN_NAMES,
        ClassId::Xuanlei => &XUANLEI_NAMES,
    };
    let start = rng.gen_range_u32(0, (pool.len() - 1) as u32) as usize;
    for offset in 0..pool.len() {
        let candidate = pool[(start + offset) % pool.len()];
        if !used.contains(&candidate) {
            used.push(candidate);
            return candidate.to_string();
        }
    }
    pool[start].to_string()
}

/// Build 4 random peer-level, **petless** AI helpers (`TeamA` slots `1..=4`) that combine with
/// the solo player (`slot 0`) into a strict **1 Healer + 1 Sealer + 3 DPS** 5-hero squad.
pub fn build_solo_matched_helpers(
    data: &GameData,
    lead_snap: &CharSnapshot,
    lead_effective_stats: CombatStats,
    seed: u64,
) -> Result<Vec<BattleUnitInit>, CoreError> {
    let helper_classes = plan_solo_helper_classes(lead_snap.class_id, lead_snap.sect_chosen, seed);
    let matched_grade = infer_player_matched_grade(lead_snap);
    let player_has_gear = lead_snap.equipment.iter().any(|e| e.equipped && e.identified);
    let player_talent_pts: u8 = lead_snap
        .talents
        .iter()
        .map(|t| t.rank)
        .fold(0u8, u8::saturating_add);
    let player_art_count = lead_snap
        .artifacts
        .iter()
        .filter(|a| a.equipped_slot.is_some())
        .count();

    let mut rng = DeterministicRng::new(seed ^ 0xA11E_4004_9E37_79B9);
    let mut used_names: Vec<&'static str> = Vec::with_capacity(4);
    let mut helpers = Vec::with_capacity(4);

    for (idx, class_id) in helper_classes.into_iter().enumerate() {
        let slot = (idx + 1) as u8;
        let cls = data
            .class(class_id)
            .ok_or(CoreError::UnknownClass(class_id))?;
        let stats = scale_helper_stats_to_player(
            data,
            lead_snap.class_id,
            lead_effective_stats,
            class_id,
            &mut rng,
        )?;
        let talents = build_matched_talents(data, class_id, player_talent_pts);
        let build = SkillBuild::validate_and_create(data, class_id, &talents)
            .unwrap_or_else(|_| SkillBuild::base_only(class_id));
        let loadout = build_matched_artifact_loadout(
            data,
            class_id,
            matched_grade,
            player_art_count,
            640_000 + (idx as u64) * 16,
        );
        let appearances = if player_has_gear {
            generate_npc_random_equipment(
                data,
                seed ^ ((slot as u64) * 0x517C_C1B7),
                &[matched_grade],
                0,
                0.0,
            )
            .appearances
        } else {
            Vec::new()
        };
        let name = pick_helper_name(class_id, &mut rng, &mut used_names);

        let unit = BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamA,
                slot,
            },
            name,
            class_id,
            cls.hero_asset_id.clone(),
            stats,
        )
        .with_build(build)
        .with_artifacts(loadout)
        .with_pet_roster(Vec::new())
        .with_formation(FormationPos::default_for_slot(slot), PartyEffectKind::Balanced)
        .with_equipped_appearances(appearances);

        helpers.push(unit);
    }

    Ok(helpers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planned_squad_always_forms_1_healer_1_sealer_3_dps_for_every_player_class() {
        for player_class in [
            ClassId::Jishi,
            ClassId::Lingxu,
            ClassId::Tianjian,
            ClassId::Xuanlei,
        ] {
            let mut saw_tj_helper = false;
            let mut saw_xl_helper = false;
            for seed in 1u64..=64 {
                let helpers = plan_solo_helper_classes(player_class, true, seed * 0x9E37_79B9);
                let mut all = vec![player_class];
                all.extend_from_slice(&helpers);
                assert_eq!(all.len(), 5);
                let healers = all.iter().filter(|&&c| c == ClassId::Jishi).count();
                let sealers = all.iter().filter(|&&c| c == ClassId::Lingxu).count();
                let dps = all
                    .iter()
                    .filter(|&&c| matches!(c, ClassId::Tianjian | ClassId::Xuanlei))
                    .count();
                assert_eq!(healers, 1, "player={player_class:?} seed={seed}");
                assert_eq!(sealers, 1, "player={player_class:?} seed={seed}");
                assert_eq!(dps, 3, "player={player_class:?} seed={seed}");
                if helpers.contains(&ClassId::Tianjian) {
                    saw_tj_helper = true;
                }
                if helpers.contains(&ClassId::Xuanlei) {
                    saw_xl_helper = true;
                }
            }
            assert!(
                saw_tj_helper && saw_xl_helper,
                "DPS helper slots must randomize across both Tianjian & Xuanlei for {player_class:?}"
            );
        }
    }
}
