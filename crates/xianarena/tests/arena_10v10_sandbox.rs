use std::collections::BTreeSet;

use game_data::{ClassId, EnlightenmentSchool, GameData};
use shared_proto::BattleSide;
use xianarena::arena::{run_batch_10v10, run_single_10v10_match, ArenaMatchConfig};
use xianarena::loadout::{
    build_hero_loadout, default_ten_slot_artifacts, EnlightenmentPlan, GearTierPreset,
    HeroLoadoutSpec, TalentRoutePreset, TeamCompPreset,
};

#[test]
fn full_loadout_builder_assembles_gear_gems_potential_enlightenment_talents_10_artifacts_and_5_pets()
{
    let data = GameData::load_embedded().unwrap();

    // 1. Safe Lv6 Lingxu with Split 4+2 enlightenment & speed-tuned pet_yunling
    let lx_spec = HeroLoadoutSpec::standard(ClassId::Lingxu, GearTierPreset::SafeLv6);
    let lx = build_hero_loadout(&data, BattleSide::TeamA, 0, &lx_spec, 1001).unwrap();
    assert_eq!(lx.equipped.len(), 6);
    assert!(lx.equipped.iter().all(|e| e.gem_level == 6 && !e.potential_active));
    assert!(lx
        .active_resonances
        .contains(&(EnlightenmentSchool::Jifeng, 4)));
    assert!(lx
        .active_resonances
        .contains(&(EnlightenmentSchool::Qinglian, 2)));
    assert_eq!(lx.talent_build.points_spent(), 6);
    assert_eq!(lx.equipped_artifact_ids.len(), 10);
    assert_eq!(lx.pets.len(), 5);
    assert_eq!(lx.pets[0].archetype_id, "pet_yunling");
    assert!(lx.starter_pet_speed_ratio.unwrap() > 0.0);

    // 2. Potential Lv8 Tianjian activates potential on all 6 slots & achieves 6-piece Yanyang resonance
    let tj_spec = HeroLoadoutSpec::standard(ClassId::Tianjian, GearTierPreset::PotentialLv8);
    let tj = build_hero_loadout(&data, BattleSide::TeamA, 1, &tj_spec, 1002).unwrap();
    assert!(tj.equipped.iter().all(|e| e.gem_level == 8 && e.potential_active));
    assert!(tj
        .active_resonances
        .contains(&(EnlightenmentSchool::Yanyang, 6)));
    assert_eq!(tj.equipped_artifact_ids.len(), 10);
    assert_eq!(tj.pets.len(), 5);

    // 3. Potential Lv10 > Potential Lv8 > Safe Lv6 stats strictly increase
    let tj6 = build_hero_loadout(
        &data,
        BattleSide::TeamA,
        1,
        &HeroLoadoutSpec::standard(ClassId::Tianjian, GearTierPreset::SafeLv6),
        1002,
    )
    .unwrap();
    let tj10 = build_hero_loadout(
        &data,
        BattleSide::TeamA,
        1,
        &HeroLoadoutSpec::standard(ClassId::Tianjian, GearTierPreset::PotentialLv10),
        1002,
    )
    .unwrap();
    assert!(tj6.final_stats.patk < tj.final_stats.patk);
    assert!(tj.final_stats.patk < tj10.final_stats.patk);

    // 4. Jishi exclusive branch forks unlock branch skills cleanly
    let mut js_ward = HeroLoadoutSpec::standard(ClassId::Jishi, GearTierPreset::SafeLv6);
    js_ward.talent_route = TalentRoutePreset::JsGroupHealPhysWard;
    let built_ward = build_hero_loadout(&data, BattleSide::TeamA, 3, &js_ward, 1003).unwrap();
    assert!(built_ward
        .talent_build
        .unlocked_skills(&data)
        .unwrap()
        .contains(&"jishi_phys_ward".to_string()));

    let mut js_wrath = HeroLoadoutSpec::standard(ClassId::Jishi, GearTierPreset::SafeLv6);
    js_wrath.talent_route = TalentRoutePreset::JsLotusWrathHybrid;
    js_wrath.enlightenment = EnlightenmentPlan::Split2x3 {
        first: EnlightenmentSchool::Qinglian,
        second: EnlightenmentSchool::Youming,
        third: EnlightenmentSchool::Jifeng,
    };
    let built_wrath = build_hero_loadout(&data, BattleSide::TeamA, 3, &js_wrath, 1004).unwrap();
    assert!(built_wrath
        .talent_build
        .unlocked_skills(&data)
        .unwrap()
        .contains(&"jishi_lotus_wrath".to_string()));
    assert_eq!(built_wrath.active_resonances.len(), 3);

    // 5. All 24 canonical artifacts are covered across the 4 default 10-slot class kits!
    let mut covered: BTreeSet<&str> = BTreeSet::new();
    for cid in [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ] {
        for aid in default_ten_slot_artifacts(cid) {
            covered.insert(aid);
        }
    }
    assert_eq!(
        covered.len(),
        data.artifacts.artifacts.len(),
        "4 default 10-slot class artifact kits must cover all 24 canonical artifacts"
    );
}

#[test]
fn ten_v_ten_full_mechanics_match_exercises_hero_skills_pet_skills_artifacts_medicines_summons_and_verifies_sha256()
{
    let data = GameData::load_embedded().unwrap();
    let mut configs = Vec::new();
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    for i in 0..16usize {
        let mut cfg = ArenaMatchConfig::guild_war(
            i as u64 + 1,
            2026_2000 + i as u64 * 97,
            comps[i / 4].build_team_specs(GearTierPreset::SafeLv6),
            comps[i % 4].build_team_specs(GearTierPreset::SafeLv6),
        );
        cfg.max_turns = 28;
        if i < 4 {
            cfg.record_replay = true;
            cfg.verify_replay = true;
        }
        configs.push(cfg);
    }

    let (report, telemetries) = run_batch_10v10(&data, &configs).expect("batch 10v10 must succeed");
    assert_eq!(report.battles_simulated, 16);
    assert_eq!(report.replays_verified, 4);
    assert!(report.avg_hero_skills_per_battle > 10.0);
    assert!(report.avg_pet_skills_per_battle > 3.0);
    assert!(report.avg_artifacts_per_battle > 1.0);
    assert!(report.avg_medicines_per_battle > 0.5);
    assert!(report.avg_pet_damage_share_pct > 4.0);
    assert!(
        report.seal_hit_rate_pct <= 90.0,
        "seal hit rate must reflect true primary attempts, got {}%",
        report.seal_hit_rate_pct
    );
    assert!(!report.pet_skill_counts.is_empty());
    assert!(!report.medicine_counts.is_empty());
    assert!(
        telemetries
            .iter()
            .any(|t| t.team_a.pets_summoned_in_battle + t.team_b.pets_summoned_in_battle > 0),
        "at least one 10v10 match should observe in-battle pet resummoning"
    );

    // Confirm single-match determinism: re-running match #0 produces byte-identical replay digest
    let m0 = run_single_10v10_match(&data, &configs[0]).unwrap();
    assert_eq!(
        m0.telemetry.replay_digest_hex,
        telemetries[0].replay_digest_hex
    );
    assert!(m0.verified_summary.is_some());
}
