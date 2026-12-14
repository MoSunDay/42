//! Pure-functional XianLife EquipForge sacrifice floor clamp tests.

use std::collections::BTreeMap;

use game_data::{GameData, Grade};
use xianlife::bonus_curve::compute_rank_bonus;
use xianlife::craft::equip_forge::{
    collect_equip_forge_materials, execute_equip_forge_with_floor,
    preview_equip_forge_weights, preview_equip_forge_weights_with_floor,
};
use xianlife::ports::{CraftContext, LifeProfile, LifeSkillKind, VigorState};
use xianlife::spec::{load_embedded_spec, LifeSkillSpec};

fn sample_ctx(spec: &LifeSkillSpec, seed: u64) -> CraftContext {
    let bonus = compute_rank_bonus(spec, Some(1), 500);
    CraftContext {
        crafter_profile: LifeProfile {
            char_id: 42,
            profession: Some(LifeSkillKind::EquipForge),
            vigor: VigorState {
                current_vigor: 1000,
                ..VigorState::default()
            },
            season_score: 500,
            lifetime_score: 500,
            best_rank: Some(1),
            ..LifeProfile::default()
        },
        crafter_name: "玄铁神匠".into(),
        bonus,
        is_commission: false,
        seed,
    }
}

#[test]
fn xianlife_preview_and_forge_respect_clamp_floors() {
    let data = GameData::load_embedded().unwrap();
    let spec = load_embedded_spec(&data).unwrap();
    let recipe_id = "forge_equip_standard";
    let app_id = "app_armor_qingyun_robe";

    let base = preview_equip_forge_weights(&spec, recipe_id, 1500).unwrap();
    let w_bing = preview_equip_forge_weights_with_floor(&spec, recipe_id, 1500, Some(Grade::Bing)).unwrap();
    assert_eq!(w_bing.wu_bps, 0);
    assert_eq!(w_bing.ding_bps, 0);
    assert_eq!(w_bing.yi_bps, base.yi_bps);
    assert_eq!(w_bing.jia_bps, base.jia_bps);
    assert_eq!(w_bing.bing_bps + w_bing.yi_bps + w_bing.jia_bps, 10_000);

    let w_yi = preview_equip_forge_weights_with_floor(&spec, recipe_id, 1500, Some(Grade::Yi)).unwrap();
    assert_eq!(w_yi.wu_bps + w_yi.ding_bps + w_yi.bing_bps, 0);
    assert_eq!(w_yi.jia_bps, base.jia_bps);
    assert_eq!(w_yi.yi_bps + w_yi.jia_bps, 10_000);

    let w_jia = preview_equip_forge_weights_with_floor(&spec, recipe_id, 1500, Some(Grade::Jia)).unwrap();
    assert_eq!(w_jia.jia_bps, 10_000);

    let mut mats = BTreeMap::new();
    for req in collect_equip_forge_materials(&spec, &data, recipe_id, app_id).unwrap() {
        mats.insert(req.item_id, req.count * 10);
    }

    for floor in [Grade::Bing, Grade::Yi, Grade::Jia] {
        for seed in 1u64..=80 {
            let out = execute_equip_forge_with_floor(
                &spec,
                &data,
                &sample_ctx(&spec, seed * 7919),
                recipe_id,
                app_id,
                1_000_000,
                &mats,
                Some(floor),
            )
            .unwrap();
            assert!(
                out.grade.rank_index() >= floor.rank_index(),
                "XianLife forge violated floor {:?}: got {:?}",
                floor,
                out.grade
            );
            assert!(out.is_tradable);
            if floor == Grade::Jia {
                assert_eq!(out.grade, Grade::Jia);
                assert!(out.inscription.is_some());
            }
        }
    }
}
