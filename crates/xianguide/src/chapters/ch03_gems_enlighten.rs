//! Chapter 03 (Second Half · 宝石潜能与点化燃烧): Six attribute gems (2-to-1 synth & safe 1..=6),
//! Lv7..=10 potential destruction redline & Jia-grade Taixu Spirit Anchor Jade, four enlightenment
//! schools (2/4/6-piece resonances), equipment burn (+10% & renewal elixir), and market 3D try-on.

use game_data::{EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade, StatKind};
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// One attribute gem guide entry grounded in `gems.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GemGuideRow {
    pub kind: GemKind,
    pub name_zh: String,
    pub stat_zh: String,
    pub value_per_level: u32,
    pub allowed_slots_zh: Vec<String>,
    pub source_maps: Vec<String>,
    pub tradable_min_level: u8,
}

/// One potential-level risk/reward tier (`7..=10`) grounded in `gems.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PotentialTierRow {
    pub gem_level: u8,
    pub extra_main_stat_pct: f32,
    pub guild_war_destroys_without_jade: bool,
    pub jade_name_zh: String,
}

/// One enlightenment resonance threshold (`2 / 4 / 6` pieces).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnlightenmentResonanceHint {
    pub pieces: u8,
    pub stat_zh: String,
    pub bonus_value: u32,
}

/// One enlightenment school guide entry grounded in `enlightenment.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnlightenmentSchoolGuideRow {
    pub school: EnlightenmentSchool,
    pub name_zh: String,
    pub primary_stat_zh: String,
    pub wu_min: u32,
    pub jia_max: u32,
    pub resonances: Vec<EnlightenmentResonanceHint>,
    pub source_maps: Vec<String>,
}

/// Pure counterfactual comprehension check card for equipment burn + renewal elixir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BurnCounterfactualCard {
    pub quiz_id: String,
    pub question_zh: String,
    pub counterfactual_prompt_zh: String,
    pub options_zh: Vec<String>,
    pub correct_option_idx: u8,
    pub explanation_zh: String,
}

fn stat_zh(stat: StatKind) -> &'static str {
    match stat {
        StatKind::Hp => "气血",
        StatKind::Mp => "真气",
        StatKind::Patk => "物攻",
        StatKind::Matk => "法攻",
        StatKind::Pdef => "物防",
        StatKind::Mdef => "法防",
        StatKind::Spd => "速度",
        StatKind::CritPct => "暴击%",
        StatKind::SealHitPct => "封印命中%",
        StatKind::SealResistPct => "抗封%",
        StatKind::HealPct => "治疗强度%",
    }
}

fn slot_zh(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "武器",
        EquipSlot::Helmet => "头盔",
        EquipSlot::Armor => "铠甲",
        EquipSlot::Necklace => "项链",
        EquipSlot::Belt => "腰带",
        EquipSlot::Boots => "鞋履",
    }
}

/// Pure projection of all 6 attribute gems from `GameData::gems`.
pub fn build_six_gems_guide(data: &GameData) -> Vec<GemGuideRow> {
    let tradable_min = data.gems.tradable_min_level;
    data.gems
        .gems
        .iter()
        .map(|g| GemGuideRow {
            kind: g.kind,
            name_zh: g.name.clone(),
            stat_zh: stat_zh(g.stat).to_string(),
            value_per_level: g.value_per_level,
            allowed_slots_zh: g.allowed_slots.iter().map(|s| slot_zh(*s).to_string()).collect(),
            source_maps: g.source_maps.clone(),
            tradable_min_level: tradable_min,
        })
        .collect()
}

/// Pure projection of the Lv7..=10 potential activation risk/reward table from `GameData::gems`.
pub fn build_potential_safety_table(data: &GameData) -> Vec<PotentialTierRow> {
    let jade_name = data.gems.spirit_anchor_jade.name.clone();
    data.gems
        .potential_bonus_pct_by_level
        .iter()
        .map(|row| PotentialTierRow {
            gem_level: row.gem_level,
            extra_main_stat_pct: row.extra_main_stat_pct,
            guild_war_destroys_without_jade: row.gem_level > data.gems.max_safe_level,
            jade_name_zh: jade_name.clone(),
        })
        .collect()
}

/// Pure projection of all 4 enlightenment schools and their 2/4/6-piece resonances.
pub fn build_four_enlightenment_schools_guide(data: &GameData) -> Vec<EnlightenmentSchoolGuideRow> {
    data.enlightenment
        .schools
        .iter()
        .map(|s| EnlightenmentSchoolGuideRow {
            school: s.school,
            name_zh: s.name.clone(),
            primary_stat_zh: stat_zh(s.primary_stat).to_string(),
            wu_min: s.ranges.for_grade(Grade::Wu).min,
            jia_max: s.ranges.for_grade(Grade::Jia).max,
            resonances: s
                .resonances
                .iter()
                .map(|r| EnlightenmentResonanceHint {
                    pieces: r.pieces,
                    stat_zh: stat_zh(r.stat).to_string(),
                    bonus_value: r.bonus_value,
                })
                .collect(),
            source_maps: s.source_maps.clone(),
        })
        .collect()
}

/// Pure counterfactual check for equipment burn (+10%) & renewal elixir (`九转续燃灵药`).
pub fn build_burn_counterfactual_check(data: &GameData) -> BurnCounterfactualCard {
    let burn_pct = data.equipment.burn_rules.burn_stat_bonus_pct;
    let elixir = &data.equipment.burn_rules.renewal_elixir_name;
    BurnCounterfactualCard {
        quiz_id: "quiz_ch3_equip_burn_renewal".into(),
        question_zh: format!(
            "对装备开启「装备燃烧」可获 +{burn_pct:.0}% 全属性加成；若未续燃，世界帮战结算后会怎样？"
        ),
        counterfactual_prompt_zh: format!(
            "若在结算前使用「{elixir}」续燃，状态会如何变化？"
        ),
        options_zh: vec![
            "装备本体永久销毁，连带宝石消失".into(),
            format!("燃烧状态在世界帮战后熄灭但装备本体不毁；使用「{elixir}」可续燃至下次帮战"),
            "燃烧加成永久存在，无需任何消耗".into(),
        ],
        correct_option_idx: 1,
        explanation_zh: format!(
            "装备燃烧提供 +{burn_pct:.0}% 属性且仅在世界帮战后熄灭（不销毁装备本体，区别于 7~10 级潜能销毁），可用「{elixir}」续燃。"
        ),
    }
}

/// Pure principle cards for Chapter 3 second half (`ch3_03`, `ch3_04`, `ch3_05`).
pub fn build_ch3_second_half_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let safe_max = data.gems.max_safe_level;
    let pot_max = data.gems.max_potential_level;
    let ratio = data.gems.synth_ratio;
    let jade = &data.gems.spirit_anchor_jade;
    let burn = &data.equipment.burn_rules;

    vec![
        GuidePrincipleCard {
            step_id: "ch3_03_gem_synth_socket".into(),
            headline_zh: "六大属性宝石 · 2 合 1 合成与部位镶嵌".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "六种宝石分工".into(),
                    value_zh: "赤阳(物攻)/玄灵(法攻)/玄铁(物防)/碧玉(法防)/流风(速度)/长生(气血)".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "合成与逐级镶嵌".into(),
                    value_zh: format!(
                        "{ratio} 颗同级合成更高 1 级；空槽须从 1 级起逐级镶嵌升级；{} 级起可自由交易",
                        data.gems.tradable_min_level
                    ),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "绝对安全区间".into(),
                    value_zh: format!("1~{safe_max} 级宝石永久保留、零销毁风险，可放心日常养成"),
                    highlight: true,
                },
            ],
            takeaway_zh: "按门派核心属性选对应部位宝石，先稳步合到 6 级安全线吃满零风险战力。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch3_04_potential_and_jade".into(),
            headline_zh: "7~10 级潜能销毁红线 · 甲品太虚定灵玉".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "潜能爆发收益".into(),
                    value_zh: format!(
                        "{}~{pot_max} 级激活潜能，额外 +12% / +22% / +35% / +50% 主属性",
                        safe_max + 1
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "帮战结算红线".into(),
                    value_zh: "未受保护的潜能装备在世界帮战结算后直接销毁！".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "唯一护装至宝".into(),
                    value_zh: format!(
                        "甲品「{}」可将销毁顺延至下次帮战结束，持续持有即可无限续期",
                        jade.name
                    ),
                    highlight: false,
                },
            ],
            takeaway_zh: "手头没有太虚定灵玉时切勿盲目冲 7 级以上潜能；本步仅做安全问答，零毁装风险。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch3_05_enlightenment_and_burn".into(),
            headline_zh: "四大点化共鸣 · 燃烧续燃与交易行 3D 试穿".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "四大流派点化".into(),
                    value_zh: "炎阳(物攻)/疾风(速度)/青莲(气血)/幽冥(法攻)，集齐 2/4/6 件激活强力共鸣".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "装备燃烧与续燃".into(),
                    value_zh: format!(
                        "燃烧提供 +{:.0}% 装备属性、世界帮战后熄灭（不毁装），可用「{}」续燃",
                        burn.burn_stat_bonus_pct, burn.renewal_elixir_name
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "交易行 3D 试穿".into(),
                    value_zh: "按 Alt+X 打开交易行，筛选丙/乙/甲品装备可先 3D 试穿外观再决定入手".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "点化凑齐同流派共鸣收益远超散搭；买外观装前善用交易行 3D 试穿预览上身效果。".into(),
        },
    ]
}
