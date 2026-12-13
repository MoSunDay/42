use std::path::PathBuf;

use game_data::{EnlightenmentSchool, EquipSlot, GameData, GemKind};
use xianarena::balance::ab_test::{run_multi_patch_ab, run_patch_ab, AbEvalMode};
use xianarena::balance::patch::{
    apply_balance_patch, load_patch_from_file, AffixPatch, ArtifactPatch, BalancePatch,
    EnlightenmentPatch, EquipSlotPatch, GemPatch, PatchError, PetRolePatch, PotentialLevelPatch,
    SkillPatch,
};
use xianarena::scenario::resolve_scenario;

#[test]
fn balance_patch_applies_all_nine_override_categories_and_enforces_redline_audit() {
    let base = GameData::load_embedded().unwrap();
    let patch = BalancePatch {
        id: "full_coverage_test".into(),
        name: "全字段覆盖验证".into(),
        description: "Verify all 9 patch dimensions".into(),
        equipment_slots: vec![EquipSlotPatch {
            slot: EquipSlot::Weapon,
            grade: None,
            primary_mult: Some(1.10),
            primary_add: None,
            secondary_mult: Some(1.05),
            secondary_add: None,
        }],
        affixes: vec![AffixPatch {
            affix_id: "affix_spd".into(),
            grade: None,
            mult: Some(0.90),
            add: None,
        }],
        gems: vec![GemPatch {
            kind: GemKind::Liufeng,
            value_per_level: Some(12),
            value_mult: None,
            value_add: None,
        }],
        potential_levels: vec![PotentialLevelPatch {
            gem_level: 8,
            extra_main_stat_pct: 18.0,
        }],
        enlightenments: vec![EnlightenmentPatch {
            school: EnlightenmentSchool::Yanyang,
            range_mult: Some(1.05),
            resonance_2_val: Some(40),
            resonance_4_val: None,
            resonance_6_val: Some(100),
        }],
        hero_skills: vec![SkillPatch {
            skill_id: "xuanlei_sky_thunder".into(),
            power_pct: None,
            power_mult: Some(1.05),
            mp_cost: Some(130),
            speed_factor: None,
            ignore_def_pct: None,
        }],
        pet_skills: vec![SkillPatch {
            skill_id: "pet_fox_triple_flame".into(),
            power_pct: Some(78.0),
            power_mult: None,
            mp_cost: None,
            speed_factor: None,
            ignore_def_pct: None,
        }],
        artifacts: vec![ArtifactPatch {
            artifact_id: "art_suohun_bell".into(),
            rage_cost: Some(45),
            power_pct: None,
            power_mult: None,
        }],
        pets: vec![PetRolePatch {
            archetype_id: "pet_yunling".into(),
            hp_mult: Some(0.98),
            mp_mult: None,
            patk_mult: None,
            pdef_mult: None,
            matk_mult: None,
            mdef_mult: None,
            spd_mult: None,
        }],
    };

    let applied = apply_balance_patch(&base, &patch, true).expect("valid patch must pass redlines");
    assert!(applied.redlines_passed);
    assert!(applied.changes_applied.len() >= 10);
    // Original base GameData must remain completely untouched
    assert_eq!(
        base.gems.gems.iter().find(|g| g.kind == GemKind::Liufeng).unwrap().value_per_level,
        15
    );
    assert_eq!(
        applied.data.gems.gems.iter().find(|g| g.kind == GemKind::Liufeng).unwrap().value_per_level,
        12
    );
    assert_eq!(applied.data.artifact("art_suohun_bell").unwrap().rage_cost, 45);
    assert_eq!(applied.data.pet_skill("pet_fox_triple_flame").unwrap().power_pct, 78.0);

    // Violating the pet <= 82% human redline triggers a warning (or strict rejection)
    let broken_pet = BalancePatch {
        id: "overpowered_pet".into(),
        name: "超模测试宠".into(),
        pets: vec![PetRolePatch {
            archetype_id: "pet_cangyuan_chi".into(),
            hp_mult: None,
            mp_mult: None,
            patk_mult: Some(3.0),
            pdef_mult: None,
            matk_mult: None,
            mdef_mult: None,
            spd_mult: None,
        }],
        ..Default::default()
    };
    let soft = apply_balance_patch(&base, &broken_pet, false).unwrap();
    assert!(!soft.redlines_passed);
    assert!(soft.redline_warnings.iter().any(|w| w.contains("exceeds")));
    assert!(matches!(
        apply_balance_patch(&base, &broken_pet, true),
        Err(PatchError::RedlineRejected(_))
    ));
}

#[test]
fn crn_head_to_head_ab_has_zero_noise_on_identity_patch_and_detects_real_buff_significantly() {
    let base = GameData::load_embedded().unwrap();
    let sc = resolve_scenario("guild_war_safe_lv6").unwrap();

    // 1. Empty identity patch under CRN must yield EXACT 0.0% winrate delta & p=1.0
    let identity = BalancePatch {
        id: "identity".into(),
        name: "零改动基线".into(),
        ..Default::default()
    };
    let r_id = run_patch_ab(
        &base,
        &identity,
        &sc,
        AbEvalMode::HeadToHeadGear,
        16,
        2026_5100,
        true,
    )
    .unwrap();
    assert_eq!(r_id.winrate_delta.delta_mean, 0.0);
    assert_eq!(r_id.winrate_delta.significance, "ns");

    // 2. Strong gear buff (+35% weapon + 35% belt/armor HP) must show large significant positive ΔWR
    let strong_buff = BalancePatch {
        id: "strong_gear_buff".into(),
        name: "测试大幅增强".into(),
        equipment_slots: vec![
            EquipSlotPatch {
                slot: EquipSlot::Weapon,
                grade: None,
                primary_mult: Some(1.35),
                primary_add: None,
                secondary_mult: Some(1.35),
                secondary_add: None,
            },
            EquipSlotPatch {
                slot: EquipSlot::Belt,
                grade: None,
                primary_mult: Some(1.35),
                primary_add: None,
                secondary_mult: Some(1.25),
                secondary_add: None,
            },
        ],
        ..Default::default()
    };
    let r_buff = run_patch_ab(
        &base,
        &strong_buff,
        &sc,
        AbEvalMode::HeadToHeadGear,
        32,
        2026_5100,
        false,
    )
    .unwrap();
    assert!(
        r_buff.winrate_delta.delta_mean >= 12.0,
        "expected >= +12% winrate lift from +35% weapon+belt buff, got {:+.2}%",
        r_buff.winrate_delta.delta_mean
    );
    assert!(r_buff.winrate_delta.ci95_low > 0.0);
    assert!(r_buff.winrate_delta.p_value < 0.05);
}

#[test]
fn multi_patch_toml_batch_runs_ranks_and_writes_reports() {
    let base = GameData::load_embedded().unwrap();
    let sc = resolve_scenario("guild_war_safe_lv6").unwrap();
    let patch_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("patches");

    let patches: Vec<BalancePatch> = [
        "liufeng_speed_nerf.toml",
        "mdef_and_hp_buff.toml",
        "pot8_nerf_to_15pct.toml",
    ]
    .iter()
    .map(|f| load_patch_from_file(&patch_dir.join(f)).expect("load example TOML patch"))
    .collect();

    let multi = run_multi_patch_ab(
        &base,
        &patches,
        &sc,
        AbEvalMode::HeadToHeadGear,
        16,
        2026_5200,
        true,
    )
    .expect("multi-patch AB must pass");
    assert_eq!(multi.results.len(), 3);
    assert!(multi.results.iter().all(|r| r.redlines_passed));

    let md = multi.render_markdown();
    assert!(md.contains("liufeng_speed_nerf"));
    assert!(md.contains("mdef_and_hp_buff"));

    let out_dir = std::env::temp_dir().join("xianarena_test_ab_out");
    multi.write_artifacts(&out_dir).expect("write AB artifacts");
    assert!(out_dir.join("ab_guild_war_safe_lv6_report.json").exists());
    assert!(out_dir.join("ab_guild_war_safe_lv6_report.md").exists());
    let _ = std::fs::remove_dir_all(&out_dir);
}
