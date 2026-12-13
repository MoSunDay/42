//! Verification test for all 12 XianForge procedural creature skeleton families
//! and all 32 original Xianxia pet YAML blueprints (zero baked images, WASM-ready).

use std::collections::BTreeSet;

use xianforge_core::{compile_procedural_blueprint, parse_yaml};

const ALL_32_PET_BLUEPRINTS: &[(&str, &str)] = &[
    ("pet_paopao", include_str!("../../../assets/creatures/pet_paopao.yaml")),
    ("pet_dahaigui", include_str!("../../../assets/creatures/pet_dahaigui.yaml")),
    ("pet_linghu", include_str!("../../../assets/creatures/pet_linghu.yaml")),
    ("pet_xiaoshenlong", include_str!("../../../assets/creatures/pet_xiaoshenlong.yaml")),
    ("mob_rune_golem", include_str!("../../../assets/creatures/mob_rune_golem.yaml")),
    ("pet_jianzhong_spirit", include_str!("../../../assets/creatures/pet_jianzhong_spirit.yaml")),
    ("pet_mozhu_bear", include_str!("../../../assets/creatures/pet_mozhu_bear.yaml")),
    ("pet_shuangya_wolf", include_str!("../../../assets/creatures/pet_shuangya_wolf.yaml")),
    ("pet_chizong_lion", include_str!("../../../assets/creatures/pet_chizong_lion.yaml")),
    ("pet_tongbi_ape", include_str!("../../../assets/creatures/pet_tongbi_ape.yaml")),
    ("pet_zhuying_boy", include_str!("../../../assets/creatures/pet_zhuying_boy.yaml")),
    ("pet_youming_envoy", include_str!("../../../assets/creatures/pet_youming_envoy.yaml")),
    ("pet_zidian_jiao", include_str!("../../../assets/creatures/pet_zidian_jiao.yaml")),
    ("pet_chiyu_phoenix", include_str!("../../../assets/creatures/pet_chiyu_phoenix.yaml")),
    ("pet_jiuxiao_roc", include_str!("../../../assets/creatures/pet_jiuxiao_roc.yaml")),
    ("pet_canglan_mermaid", include_str!("../../../assets/creatures/pet_canglan_mermaid.yaml")),
    ("pet_taixu_bagua", include_str!("../../../assets/creatures/pet_taixu_bagua.yaml")),
    ("pet_xuanbing_koi", include_str!("../../../assets/creatures/pet_xuanbing_koi.yaml")),
    ("pet_qingluan_finch", include_str!("../../../assets/creatures/pet_qingluan_finch.yaml")),
    ("pet_hanshuang_crane", include_str!("../../../assets/creatures/pet_hanshuang_crane.yaml")),
    ("pet_xuanye_cat", include_str!("../../../assets/creatures/pet_xuanye_cat.yaml")),
    ("pet_xueyu_mink", include_str!("../../../assets/creatures/pet_xueyu_mink.yaml")),
    ("pet_baicao_spirit", include_str!("../../../assets/creatures/pet_baicao_spirit.yaml")),
    ("pet_bitao_yuan", include_str!("../../../assets/creatures/pet_bitao_yuan.yaml")),
    ("pet_chirong_ao", include_str!("../../../assets/creatures/pet_chirong_ao.yaml")),
    ("pet_taoling_dew", include_str!("../../../assets/creatures/pet_taoling_dew.yaml")),
    ("pet_qinglian_fairy", include_str!("../../../assets/creatures/pet_qinglian_fairy.yaml")),
    ("pet_leiwen_bronze", include_str!("../../../assets/creatures/pet_leiwen_bronze.yaml")),
    ("pet_rongyan_idol", include_str!("../../../assets/creatures/pet_rongyan_idol.yaml")),
    ("pet_baize_deer", include_str!("../../../assets/creatures/pet_baize_deer.yaml")),
    ("pet_yujiao_qilin", include_str!("../../../assets/creatures/pet_yujiao_qilin.yaml")),
    ("pet_youming_serpent", include_str!("../../../assets/creatures/pet_youming_serpent.yaml")),
];

#[test]
fn all_32_pet_blueprints_and_12_skeleton_families_compile_cleanly() {
    assert_eq!(ALL_32_PET_BLUEPRINTS.len(), 32);
    let mut skeletons = BTreeSet::new();
    let mut total_bytes = 0usize;

    for (expected_id, src) in ALL_32_PET_BLUEPRINTS {
        total_bytes += src.len();
        let val = parse_yaml(src).unwrap_or_else(|e| panic!("YAML parse failed for {expected_id}: {e}"));
        assert_eq!(val.get_str("id", ""), *expected_id);
        let arch = val
            .get("creature")
            .map(|c| c.get_str("archetype", ""))
            .unwrap_or_default();
        assert!(!arch.is_empty(), "{expected_id} missing creature.archetype");
        skeletons.insert(arch);

        let model = compile_procedural_blueprint(&val)
            .unwrap_or_else(|e| panic!("3D compile failed for {expected_id}: {e}"));
        assert!(
            model.vertex_count() > 150,
            "{expected_id} vertex_count too low: {}",
            model.vertex_count()
        );
        assert!(
            model.triangle_count() > 150,
            "{expected_id} triangle_count too low: {}",
            model.triangle_count()
        );
        assert!(
            model.animations.len() >= 10,
            "{expected_id} missing standard 10 animations (got {})",
            model.animations.len()
        );
    }

    assert_eq!(skeletons.len(), 12, "expected 12 creature skeleton families, got {skeletons:?}");
    assert!(
        total_bytes < 20 * 1024,
        "all 32 pure-text pet YAMLs must stay < 20 KiB, got {total_bytes} bytes"
    );
}
