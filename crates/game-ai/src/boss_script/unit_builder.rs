//! Shared `xiantier`-backed Boss unit constructor preserving scripted puzzle signature artifacts
//! while dressing every Boss/minion in exact `1★ 戊-` .. `7★ 甲+` real equipment, gems, burn & pets.

use game_core::{
    assemble_tiered_npc_pet, assemble_tiered_npc_stats_with_stage_offset, ArtifactInstance,
    ArtifactLoadout, BattleUnitInit, DeterministicRng, SkillBuild,
};
use game_data::{ChallengeStar, ClassId, GameData, Grade};
use shared_proto::{BattleSide, DeathExitPolicy, TalentAllocation, UnitRef};
use xiantier::{resolve_tier_ai_preset, select_tiered_artifacts, BPS_SCALE};

/// Construct a scripted Boss / minion unit dressed in real `star`-tier gear, gems, burn & pets.
///
/// `role_scale` modulates relative Boss vs minion weight (typically `0.85..=1.25`) cleanly clamped
/// around `star`'s baseline so Bosses remain distinct from minions without breaking tier identity.
/// Scripted `artifact_ids` are preserved in their exact slots (`0..`) so `ForceArtifact` puzzle
/// triggers work reliably at every star, clamped to `[spec.min_grade, max(spec.min_grade, tier_cap)]`.
#[allow(clippy::too_many_arguments)]
pub(super) fn boss_unit_with_star(
    star: ChallengeStar,
    data: &GameData,
    side: BattleSide,
    slot: u8,
    cid: ClassId,
    name: &str,
    role_scale: f32,
    artifact_ids: &[&str],
    pet_ids: &[&str],
    rng: &mut DeterministicRng,
) -> BattleUnitInit {
    let offset_bps = ((role_scale * (BPS_SCALE as f32)).round() as u32).clamp(8_200, 11_800);
    let seed = rng.next_u64();
    let gear = assemble_tiered_npc_stats_with_stage_offset(data, cid, star, offset_bps, seed)
        .expect("canonical Boss unit gear must assemble cleanly");
    let preset = resolve_tier_ai_preset(data, star).expect("canonical star tier preset must exist");

    let cls = data.class(cid).unwrap();
    let build = match cid {
        ClassId::Tianjian => SkillBuild::validate_and_create(
            data,
            cid,
            &[TalentAllocation { talent_id: "tj_single_focus".into(), rank: 2 }],
        )
        .unwrap(),
        ClassId::Xuanlei => SkillBuild::validate_and_create(
            data,
            cid,
            &[TalentAllocation { talent_id: "xl_aoe_focus".into(), rank: 2 }],
        )
        .unwrap(),
        _ => SkillBuild::base_only(cid),
    };

    let loadout = build_scripted_boss_artifacts(data, star, slot, artifact_ids, preset.artifact_grade_cap);

    let pets = pet_ids
        .iter()
        .enumerate()
        .map(|(i, pid)| {
            let pet_seed = rng.next_u64();
            assemble_tiered_npc_pet(data, 80_000 + (slot as u64) * 10 + i as u64, pid, star, pet_seed)
                .expect("canonical Boss pet must assemble cleanly")
        })
        .collect();

    let mut u = BattleUnitInit::hero(
        UnitRef { side, slot },
        name,
        cid,
        cls.hero_asset_id.clone(),
        gear.stats,
    )
    .with_build(build)
    .with_artifacts(loadout)
    .with_pet_roster(pets)
    .with_equipped_appearances(gear.appearances)
    .with_death_policy(DeathExitPolicy::ExitOnDeath);
    u.initial_rage = preset.initial_rage.max(45);
    crate::npc_smart::strip_wraith_from_npc_pets(&mut u);
    u
}

fn build_scripted_boss_artifacts(
    data: &GameData,
    star: ChallengeStar,
    slot: u8,
    scripted_ids: &[&str],
    grade_cap: Grade,
) -> ArtifactLoadout {
    let mut loadout = ArtifactLoadout::new();
    let mut next_slot = 0usize;

    // 1. Preserve scripted Boss signature artifacts in exact slots 0.. so BossRule ForceArtifact fires reliably
    for &aid in scripted_ids {
        if next_slot >= 10 {
            break;
        }
        let Some(spec) = data.artifact(aid) else { continue };
        let capped = if spec.max_grade < grade_cap {
            spec.max_grade
        } else {
            grade_cap
        };
        let legal_grade = if capped < spec.min_grade {
            spec.min_grade
        } else {
            capped
        };
        if let Ok(inst) = ArtifactInstance::new(
            data,
            70_000 + (slot as u64) * 50 + next_slot as u64,
            aid,
            legal_grade,
            10,
        ) {
            if loadout.equip(data, inst, next_slot).is_ok() {
                next_slot += 1;
            }
        }
    }

    // 2. For high stars (5★+), supplement remaining capacity up to tier cap with extra tactical artifacts
    if star >= ChallengeStar::Star5Yi && next_slot < 10 {
        let extras = [
            "art_hanyu_pendant",
            "art_suohun_bell",
            "art_liangyi_mirror",
            "art_xuanhuang_bell",
            "art_taiqing_vase",
            "art_suxue_cup",
        ];
        if let Ok(tiered) = select_tiered_artifacts(data, star, &extras) {
            let cap = resolve_tier_ai_preset(data, star)
                .map(|p| p.artifact_slots as usize)
                .unwrap_or(next_slot);
            for (aid, grade) in tiered {
                if next_slot >= cap || next_slot >= 10 {
                    break;
                }
                if scripted_ids.contains(&aid.as_str()) {
                    continue;
                }
                if let Ok(inst) = ArtifactInstance::new(
                    data,
                    75_000 + (slot as u64) * 50 + next_slot as u64,
                    aid,
                    grade,
                    10,
                ) {
                    if loadout.equip(data, inst, next_slot).is_ok() {
                        next_slot += 1;
                    }
                }
            }
        }
    }

    loadout
}
