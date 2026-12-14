//! Embedded declarative YAML blueprints for the 27 expanded original Xianxia pet species
//! (combined with the 5 core pet blueprints in `catalog::VISUAL_BLUEPRINTS` = 32 unique pets).

use super::catalog::EmbeddedBlueprint;

pub const EXPANDED_PET_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    EmbeddedBlueprint { id: "pet_jianzhong_spirit", group: "creatures", source: include_str!("../../../../assets/creatures/pet_jianzhong_spirit.yaml") },
    EmbeddedBlueprint { id: "pet_mozhu_bear", group: "creatures", source: include_str!("../../../../assets/creatures/pet_mozhu_bear.yaml") },
    EmbeddedBlueprint { id: "pet_shuangya_wolf", group: "creatures", source: include_str!("../../../../assets/creatures/pet_shuangya_wolf.yaml") },
    EmbeddedBlueprint { id: "pet_chizong_lion", group: "creatures", source: include_str!("../../../../assets/creatures/pet_chizong_lion.yaml") },
    EmbeddedBlueprint { id: "pet_tongbi_ape", group: "creatures", source: include_str!("../../../../assets/creatures/pet_tongbi_ape.yaml") },
    EmbeddedBlueprint { id: "pet_zhuying_boy", group: "creatures", source: include_str!("../../../../assets/creatures/pet_zhuying_boy.yaml") },
    EmbeddedBlueprint { id: "pet_youming_envoy", group: "creatures", source: include_str!("../../../../assets/creatures/pet_youming_envoy.yaml") },
    EmbeddedBlueprint { id: "pet_zidian_jiao", group: "creatures", source: include_str!("../../../../assets/creatures/pet_zidian_jiao.yaml") },
    EmbeddedBlueprint { id: "pet_chiyu_phoenix", group: "creatures", source: include_str!("../../../../assets/creatures/pet_chiyu_phoenix.yaml") },
    EmbeddedBlueprint { id: "pet_jiuxiao_roc", group: "creatures", source: include_str!("../../../../assets/creatures/pet_jiuxiao_roc.yaml") },
    EmbeddedBlueprint { id: "pet_canglan_mermaid", group: "creatures", source: include_str!("../../../../assets/creatures/pet_canglan_mermaid.yaml") },
    EmbeddedBlueprint { id: "pet_taixu_bagua", group: "creatures", source: include_str!("../../../../assets/creatures/pet_taixu_bagua.yaml") },
    EmbeddedBlueprint { id: "pet_xuanbing_koi", group: "creatures", source: include_str!("../../../../assets/creatures/pet_xuanbing_koi.yaml") },
    EmbeddedBlueprint { id: "pet_qingluan_finch", group: "creatures", source: include_str!("../../../../assets/creatures/pet_qingluan_finch.yaml") },
    EmbeddedBlueprint { id: "pet_hanshuang_crane", group: "creatures", source: include_str!("../../../../assets/creatures/pet_hanshuang_crane.yaml") },
    EmbeddedBlueprint { id: "pet_xuanye_cat", group: "creatures", source: include_str!("../../../../assets/creatures/pet_xuanye_cat.yaml") },
    EmbeddedBlueprint { id: "pet_xueyu_mink", group: "creatures", source: include_str!("../../../../assets/creatures/pet_xueyu_mink.yaml") },
    EmbeddedBlueprint { id: "pet_baicao_spirit", group: "creatures", source: include_str!("../../../../assets/creatures/pet_baicao_spirit.yaml") },
    EmbeddedBlueprint { id: "pet_bitao_yuan", group: "creatures", source: include_str!("../../../../assets/creatures/pet_bitao_yuan.yaml") },
    EmbeddedBlueprint { id: "pet_chirong_ao", group: "creatures", source: include_str!("../../../../assets/creatures/pet_chirong_ao.yaml") },
    EmbeddedBlueprint { id: "pet_taoling_dew", group: "creatures", source: include_str!("../../../../assets/creatures/pet_taoling_dew.yaml") },
    EmbeddedBlueprint { id: "pet_qinglian_fairy", group: "creatures", source: include_str!("../../../../assets/creatures/pet_qinglian_fairy.yaml") },
    EmbeddedBlueprint { id: "pet_leiwen_bronze", group: "creatures", source: include_str!("../../../../assets/creatures/pet_leiwen_bronze.yaml") },
    EmbeddedBlueprint { id: "pet_rongyan_idol", group: "creatures", source: include_str!("../../../../assets/creatures/pet_rongyan_idol.yaml") },
    EmbeddedBlueprint { id: "pet_baize_deer", group: "creatures", source: include_str!("../../../../assets/creatures/pet_baize_deer.yaml") },
    EmbeddedBlueprint { id: "pet_yujiao_qilin", group: "creatures", source: include_str!("../../../../assets/creatures/pet_yujiao_qilin.yaml") },
    EmbeddedBlueprint { id: "pet_youming_serpent", group: "creatures", source: include_str!("../../../../assets/creatures/pet_youming_serpent.yaml") },
    // --- 5 Dedicated Independent Pet Burn, Meteor Rock & Special Pet Skill Procedural VFX Blueprints ---
    EmbeddedBlueprint { id: "vfx_pet_burn_aura", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_pet_burn_aura.yaml") },
    EmbeddedBlueprint { id: "vfx_capture_rope", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_capture_rope.yaml") },
    EmbeddedBlueprint { id: "vfx_capture_orb_success", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_capture_orb_success.yaml") },
    EmbeddedBlueprint { id: "vfx_capture_orb_fail", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_capture_orb_fail.yaml") },
    EmbeddedBlueprint { id: "vfx_hourly_grade_halo", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_hourly_grade_halo.yaml") },
    EmbeddedBlueprint { id: "vfx_pet_meteor_rock", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_pet_meteor_rock.yaml") },
    EmbeddedBlueprint { id: "vfx_pet_dragon_rend", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_pet_dragon_rend.yaml") },
    EmbeddedBlueprint { id: "vfx_pet_karma_duality", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_pet_karma_duality.yaml") },
    EmbeddedBlueprint { id: "vfx_pet_nirvana_ember", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_pet_nirvana_ember.yaml") },
];
