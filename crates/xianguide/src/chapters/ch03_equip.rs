//! Chapter 03 (First Half · 神兵初成): Level-free five-tier (`戊<丁<丙<乙<甲`) six-slot
//! Guofeng equipment guide cards grounded directly in `GameData` (`equipment.toml` and
//! `equipment_appearances.toml`).

use game_data::{EquipSlot, GameData, Grade, StatKind};
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// One Tiangan equipment tier rule card (zero equipment levels; deterministic fixed stats).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipGradeRuleCard {
    pub grade: Grade,
    pub label_zh: String,
    pub tradable: bool,
    pub salvageable: bool,
    pub trade_rule_zh: String,
    pub weapon_fixed_patk: u32,
    pub armor_fixed_pdef: u32,
}

/// One equipment slot guide row linking fixed stats with all distinct 3D Guofeng appearances.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipSlotGuideRow {
    pub slot: EquipSlot,
    pub slot_name_zh: String,
    pub primary_stat_zh: String,
    pub secondary_stat_zh: String,
    pub appearance_count: usize,
    pub sample_appearance_ids: Vec<String>,
    pub wu_primary: u32,
    pub jia_primary: u32,
}

fn stat_label_zh(stat: StatKind) -> &'static str {
    match stat {
        StatKind::Hp => "气血",
        StatKind::Mp => "真气",
        StatKind::Patk => "物攻",
        StatKind::Matk => "法攻",
        StatKind::Pdef => "物防",
        StatKind::Mdef => "法防",
        StatKind::Spd => "速度",
        StatKind::CritPct => "暴击",
        StatKind::SealHitPct => "封印命中",
        StatKind::SealResistPct => "抗封",
        StatKind::HealPct => "治疗强度",
    }
}

fn grade_label_zh(grade: Grade) -> &'static str {
    match grade {
        Grade::Wu => "戊品",
        Grade::Ding => "丁品",
        Grade::Bing => "丙品",
        Grade::Yi => "乙品",
        Grade::Jia => "甲品",
    }
}

/// Pure function projecting the five Tiangan equipment tiers directly from `GameData`.
pub fn build_equip_tier_rules(data: &GameData) -> Vec<EquipGradeRuleCard> {
    let weapon = data.equip_slot_spec(EquipSlot::Weapon);
    let armor = data.equip_slot_spec(EquipSlot::Armor);

    [Grade::Wu, Grade::Ding, Grade::Bing, Grade::Yi, Grade::Jia]
        .into_iter()
        .map(|grade| {
            let tradable = grade.is_tradable();
            let salvageable = matches!(grade, Grade::Wu | Grade::Ding);
            let trade_rule_zh = if tradable {
                "可自由挂单交易行；禁止分解以防误损珍品".to_string()
            } else {
                "角色绑定不可交易；冗余件可分解回收熔炼灵尘".to_string()
            };
            EquipGradeRuleCard {
                grade,
                label_zh: grade_label_zh(grade).to_string(),
                tradable,
                salvageable,
                trade_rule_zh,
                weapon_fixed_patk: weapon.map_or(0, |s| s.fixed_primary(grade)),
                armor_fixed_pdef: armor.map_or(0, |s| s.fixed_primary(grade)),
            }
        })
        .collect()
}

/// Pure function projecting all 6 equipment slots and their 36 Guofeng 3D appearance styles.
pub fn build_equip_slot_guide(data: &GameData) -> Vec<EquipSlotGuideRow> {
    data.equipment
        .slots
        .iter()
        .map(|spec| {
            let appearances: Vec<&str> = data
                .equipment_appearances
                .appearances
                .iter()
                .filter(|app| app.slot == spec.slot)
                .map(|app| app.id.as_str())
                .collect();
            EquipSlotGuideRow {
                slot: spec.slot,
                slot_name_zh: spec.name.clone(),
                primary_stat_zh: stat_label_zh(spec.primary_stat).to_string(),
                secondary_stat_zh: stat_label_zh(spec.secondary_stat).to_string(),
                appearance_count: appearances.len(),
                sample_appearance_ids: appearances.iter().take(2).map(|s| (*s).to_string()).collect(),
                wu_primary: spec.fixed_primary(Grade::Wu),
                jia_primary: spec.fixed_primary(Grade::Jia),
            }
        })
        .collect()
}

/// Pure principle cards for Chapter 3 first half (`ch3_01_craft_and_identify`, `ch3_02_equip_and_bag`).
pub fn build_ch3_first_half_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let total_appearances = data.equipment_appearances.appearances.len();
    let slot_count = data.equipment.slots.len();
    let craft_cost = data.equipment.craft_rules.craft_cost_silver;
    let identify_cost = data.equipment.craft_rules.identify_cost_silver;
    let wu_dust = data.economy.salvage_and_craft.salvage_wu_dust;
    let ding_dust = data.economy.salvage_and_craft.salvage_ding_dust;

    vec![
        GuidePrincipleCard {
            step_id: "ch3_01_craft_and_identify".into(),
            headline_zh: "无等级天干五品 · 唯一打造精鉴产出".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "装备等级限制".into(),
                    value_zh: if data.equipment.no_equip_level {
                        "无等级！零级即可穿戴甲品毕业神兵".into()
                    } else {
                        "按等级穿戴".into()
                    },
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "外观与属性铁律".into(),
                    value_zh: format!(
                        "{slot_count} 部位共 {total_appearances} 款国风 3D 外观；同品同部位属性 100% 锁定，仅外观不同"
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "产出费用与交易红线".into(),
                    value_zh: format!(
                        "打造 {craft_cost} 银 + 精鉴 {identify_cost} 银；戊/丁品绑定，丙/乙/甲品可自由交易"
                    ),
                    highlight: false,
                },
            ],
            takeaway_zh: "不用苦等每 10 级换装：挑中喜欢的国风外观，攒区域材料打造→精鉴一步到位。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch3_02_equip_and_bag".into(),
            headline_zh: "素衣 3D 实时换装 · 仓库整理与绑定分解".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "3D 实时换装".into(),
                    value_zh: "新角色身着素白中衣；穿戴任意鉴定装备后 3D 人物外观与面板属性即时更新".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "行囊与仙府仓库".into(),
                    value_zh: "按装备/宝石/材料/灵药分栏筛选；常用战斗补给留乾坤百宝袋，囤货移入仙府仓库".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "绑定件分解回收".into(),
                    value_zh: format!(
                        "冗余戊/丁品绑定装备可分解回收熔炼灵尘（戊 +{wu_dust} / 丁 +{ding_dust}），丙品以上受保护不可误拆"
                    ),
                    highlight: true,
                },
            ],
            takeaway_zh: "穿戴心仪高品神兵换装增战，顺手分解多余绑定坯件变废为灵尘，行囊清爽不爆仓。".into(),
        },
    ]
}
