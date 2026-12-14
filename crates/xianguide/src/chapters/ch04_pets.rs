//! Chapter 04 (万灵归心 · Pet System v2 & XianPetRealm `L01`):
//! Dedicated Pet Realm (`L01`) hidden/hourly capture curve, 32-pet archetype catalog summary,
//! 38 general skill pairs + 10 special skills four counter-chains, washing, skill-book learning,
//! twin-embryo 9-skill fusion, Upgrade Pill (`化灵丹`), Burn Soul (`燃魂 +10%`), and 5-slot loadout.

use game_data::{GameData, PetRole};
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// Summary of original pet archetypes grouped by tactical role (`PetRole`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetCatalogSummaryRow {
    pub role: PetRole,
    pub role_label_zh: String,
    pub archetype_count: usize,
    pub innate_special_count: usize,
    pub sample_names_zh: Vec<String>,
}

/// One of the four canonical Pet System v2 skill counter-chains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetSkillCounterChainCard {
    pub chain_id: String,
    pub title_zh: String,
    pub defended_mechanic_zh: String,
    pub counter_mechanic_zh: String,
    pub tactical_tip_zh: String,
}

/// Pure summary of `L01` Pet Realm capture probability curve & hourly Bing+ escrow rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetCaptureCurveSummary {
    pub map_id: String,
    pub base_rate_full_hp_bps: u16,
    pub max_low_hp_bonus_bps: u16,
    pub low_hp_floor_pct: u8,
    pub control_status_bonus_bps: u16,
    pub min_rate_bps: u16,
    pub max_rate_bps: u16,
    pub hourly_require_victory: bool,
    pub total_general_pairs: usize,
    pub total_special_skills: usize,
    pub max_skills_per_pet: usize,
    pub max_loadout_slots: usize,
    pub max_battle_summons: u8,
}

fn pet_role_label_zh(role: PetRole) -> &'static str {
    match role {
        PetRole::SpeedSupport => "配速卡速灵兽",
        PetRole::TurtleTank => "龟速血耐灵兽",
        PetRole::MagicFinisher => "高速法攻守尸灵兽",
        PetRole::PhysicalBurst => "单点爆发攻宠",
        PetRole::ShieldGuard => "护盾保护肉盾灵兽",
    }
}

/// Pure aggregation of all 32 original pet archetypes in `GameData::pets`.
pub fn build_pet_catalog_role_summary(data: &GameData) -> Vec<PetCatalogSummaryRow> {
    [
        PetRole::SpeedSupport,
        PetRole::TurtleTank,
        PetRole::MagicFinisher,
        PetRole::PhysicalBurst,
        PetRole::ShieldGuard,
    ]
    .into_iter()
    .map(|role| {
        let matched: Vec<_> = data
            .pets
            .archetypes
            .iter()
            .filter(|a| a.role == role)
            .collect();
        let innate_special_count = matched
            .iter()
            .filter(|a| a.innate_special_skill.is_some())
            .count();
        let sample_names_zh = matched
            .iter()
            .take(3)
            .map(|a| a.name.clone())
            .collect();
        PetCatalogSummaryRow {
            role,
            role_label_zh: pet_role_label_zh(role).to_string(),
            archetype_count: matched.len(),
            innate_special_count,
            sample_names_zh,
        }
    })
    .collect()
}

/// Pure construction of the 4 canonical Pet System v2 skill counter-chains.
pub fn build_pet_skill_counter_chains(data: &GameData) -> Vec<PetSkillCounterChainCard> {
    let general_pairs = data.pet_skills.general_families.len();
    let specials = data.pet_skills.special_skills.len();
    vec![
        PetSkillCounterChainCard {
            chain_id: "survival_vs_anti_revive".into(),
            title_zh: "保命 ↔ 断生".into(),
            defended_mechanic_zh: "神佑/保命触发濒死留血或复活翻盘".into(),
            counter_mechanic_zh: "断生/审判直击压制保命与神佑触发概率".into(),
            tactical_tip_zh: format!(
                "共 {general_pairs} 对低/高一般技与 {specials} 项特殊技；守尸输出宠常配断生防对面残血神佑。"
            ),
        },
        PetSkillCounterChainCard {
            chain_id: "ghost_vs_exorcise".into(),
            title_zh: "幽冥魂 ↔ 镇邪".into(),
            defended_mechanic_zh: "幽冥魂免疫封印且倒地 5 回合后自动复活".into(),
            counter_mechanic_zh: "镇邪对幽冥魂目标造成高额增伤并直接逐出场外".into(),
            tactical_tip_zh: "残局拉鬼魂宠拖回合时，务必防备敌方补出带镇邪的清场宠。".into(),
        },
        PetSkillCounterChainCard {
            chain_id: "stealth_vs_true_sight".into(),
            title_zh: "遁形 ↔ 洞虚".into(),
            defended_mechanic_zh: "遁形开场隐身规避集火，稳保先手喂药或偷袭".into(),
            counter_mechanic_zh: "洞虚无视隐身直接锁定遁形目标并附加增伤".into(),
            tactical_tip_zh: "千速隐身喂药宠极强，但遇敌方洞虚法宠需及时换位或开法器保命。".into(),
        },
        PetSkillCounterChainCard {
            chain_id: "thorns_vs_ambush".into(),
            title_zh: "棘返 ↔ 潜袭".into(),
            defended_mechanic_zh: "棘返受近身物攻时反震伤害并打断连击".into(),
            counter_mechanic_zh: "潜袭（偷袭）免疫反震与反击，稳打物理连击".into(),
            tactical_tip_zh: "主力物理连击宠打书优先配潜袭，避免撞上血耐棘返宠自伤暴毙。".into(),
        },
    ]
}

/// Pure summary of `L01` Pet Realm capture rules grounded directly in `GameData::pet_realm`.
pub fn build_pet_capture_curve_summary(data: &GameData) -> PetCaptureCurveSummary {
    let cap = &data.pet_realm.capture_rules;
    PetCaptureCurveSummary {
        map_id: data.pet_realm.map_id.clone(),
        base_rate_full_hp_bps: cap.base_rate_full_hp_bps,
        max_low_hp_bonus_bps: cap.max_low_hp_bonus_bps,
        low_hp_floor_pct: cap.low_hp_floor_pct,
        control_status_bonus_bps: cap.control_status_bonus_bps,
        min_rate_bps: cap.min_rate_bps,
        max_rate_bps: cap.max_rate_bps,
        hourly_require_victory: data.pet_realm.hourly_spawn.require_victory_for_capture,
        total_general_pairs: data.pet_skills.general_families.len(),
        total_special_skills: data.pet_skills.special_skills.len(),
        max_skills_per_pet: data.pet_skills.max_skills_per_pet,
        max_loadout_slots: data.pets.max_loadout_slots,
        max_battle_summons: data.pets.max_battle_summons,
    }
}

/// Pure principle cards for all 4 steps of Chapter 4 (`ch4_01..ch4_04`).
pub fn build_ch4_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let curve = build_pet_capture_curve_summary(data);
    let pet_count = data.pets.archetypes.len();
    let burn_pct = data.pets.burn_stat_bonus_pct;

    vec![
        GuidePrincipleCard {
            step_id: "ch4_01_enter_pet_realm".into(),
            headline_zh: "万灵栖境 (L01) · 暗雷捉宠与整点丙+明雷首领".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "区域划分".into(),
                    value_zh: "安全广场休整补给；捕捉区漫步触发暗雷遇敌（引灵香额外 +20% 野生灵兽概率）".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "整点丙+保底明雷".into(),
                    value_zh: "每整点刷新丙/乙/甲品保底明雷首领；捕获后进入托管，须击败全部守护阵营方可落袋！".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "每日捉宠无上限".into(),
                    value_zh: "仅额外掉落有日疲劳衰减，捕捉灵兽本身永不受疲劳限制".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "整点明雷切忌抓完就逃跑——必须打赢护灵阵营才能把丙+珍品带出秘境。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch4_02_capture_wild_pet".into(),
            headline_zh: "实战捕捉公式 · 压血 + 控制 + 捕兽道具".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "压低气血红利".into(),
                    value_zh: format!(
                        "目标气血 <= {}% 时提供最高 +{}% 捕捉率（基础 {}%）",
                        curve.low_hp_floor_pct,
                        curve.max_low_hp_bonus_bps / 100,
                        curve.base_rate_full_hp_bps / 100
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "封印控制与工具".into(),
                    value_zh: format!(
                        "封印/混乱等控制再 +{}%；缚灵索 +15%，玄玉捕灵网 +20% 且对丙+额外 +15%",
                        curve.control_status_bonus_bps / 100
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "命中上下界".into(),
                    value_zh: format!(
                        "单次捕捉成功率区间 {}%~{}%",
                        curve.min_rate_bps / 100,
                        curve.max_rate_bps / 100
                    ),
                    highlight: false,
                },
            ],
            takeaway_zh: "别满血硬丢索：先控血到 20% 以下、顺手补封印再抛缚灵索，一击入栏。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch4_03_pet_wash_and_book".into(),
            headline_zh: "32 灵兽图鉴 · 洗髓打书与四大技能克制链".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "灵兽与技能库".into(),
                    value_zh: format!(
                        "{pet_count} 种原创灵兽图鉴；{} 对低/高一般技 + {} 项专属特殊技",
                        curve.total_general_pairs, curve.total_special_skills
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "四大核心克制链".into(),
                    value_zh: "保命↔断生 · 幽冥魂↔镇邪 · 遁形↔洞虚 · 棘返↔潜袭".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "洗髓与护心打书".into(),
                    value_zh: "洗髓丹重随天资；高阶打书可经仙坊委造御灵大师指定护心技降低误顶风险".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "先用低级灵诀垫书凑格，再针对敌方体系补断生/镇邪/洞虚克制技。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch4_04_pet_fusion_and_loadout".into(),
            headline_zh: "双胚 9 技炼妖 · 化灵丹/燃魂与 5 槽出战".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "炼妖合宠机制".into(),
                    value_zh: format!(
                        "主副双亲合成新一代灵兽，融合天资区间并继承最多 {} 项技能",
                        curve.max_skills_per_pet
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "化灵丹与燃魂".into(),
                    value_zh: format!(
                        "化灵丹将低级技升阶为高级技；燃魂提供 +{burn_pct:.0}% 全属性但不可交易且随帮战结算"
                    ),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "5 槽战术出战序列".into(),
                    value_zh: format!(
                        "单场战斗最多轮换出战 {} 只灵兽（灵兽栏位上限 {} 只）：首发攻/法宠 + 配速喂药宠 + 残局鬼魂/解封宠",
                        curve.max_battle_summons, curve.max_loadout_slots
                    ),
                    highlight: true,
                },
            ],
            takeaway_zh: "把最稳的灵兽排进 1 号首发位，同时留好配速与解封替补槽应对高难战局。".into(),
        },
    ]
}
