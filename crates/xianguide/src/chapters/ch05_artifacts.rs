//! Chapter 05 (仙器玄丹 · 24 Tactical Artifacts & 4 Medicine Categories):
//! 24 artifacts across 5 tactical categories, 10-slot dock, same-artifact/embryo recharge
//! (`Wu=1, Ding=2, Bing=3, Yi=5, Jia=8`), PVE 0 / PVP -1 charge rule, and 4 medicine categories
//! with `max_per_battle = 10` & same-turn resistance `[0, 0, 25, 50, 75, 100]%`.

use game_data::{ArtifactCategory, GameData, Grade, MedicineCategory};
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// Aggregated tactical category card across the 24 original artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactCategoryGuideRow {
    pub category: ArtifactCategory,
    pub label_zh: String,
    pub count: usize,
    pub min_rage_cost: u16,
    pub max_rage_cost: u16,
    pub sample_names_zh: Vec<String>,
}

/// Pure summary of artifact dock capacity, recharge tiers, and PVE/PVP charge costs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRechargeRuleSummary {
    pub total_artifacts: usize,
    pub max_equipped: usize,
    pub max_charges: u16,
    pub pve_charge_cost: u16,
    pub pvp_charge_cost: u16,
    pub recharge_wu_to_jia: [u16; 5],
}

/// One of the 4 original medicine categories grounded in `medicines.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicineCategoryGuideRow {
    pub category: MedicineCategory,
    pub label_zh: String,
    pub count: usize,
    pub has_revive: bool,
    pub sample_names_zh: Vec<String>,
}

/// One step of the same-turn medicine diminishing-returns resistance curve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicineResistanceStep {
    pub turn_use_index: u8,
    pub reduction_pct: u8,
    pub effective_pct: u8,
    pub warning_zh: String,
}

fn artifact_category_label_zh(cat: ArtifactCategory) -> &'static str {
    match cat {
        ArtifactCategory::MajorTactic => "高阶群体逆转法器",
        ArtifactCategory::Offensive => "爆发破甲/点杀法器",
        ArtifactCategory::ControlCleanse => "解控净化/封印法器",
        ArtifactCategory::SpeedMod => "抢速控速/节奏法器",
        ArtifactCategory::StatMod => "增益减益/续航法器",
    }
}

fn medicine_category_label_zh(cat: MedicineCategory) -> &'static str {
    match cat {
        MedicineCategory::HealHp => "气血恢复/复活丹药",
        MedicineCategory::RestoreMp => "真气回复丹药",
        MedicineCategory::CleanseSeal => "解封醒神丹药",
        MedicineCategory::CleanseDebuff => "祛除异常丹药",
    }
}

/// Pure projection of all 24 original artifacts grouped by `ArtifactCategory`.
pub fn build_artifact_category_summary(data: &GameData) -> Vec<ArtifactCategoryGuideRow> {
    [
        ArtifactCategory::MajorTactic,
        ArtifactCategory::Offensive,
        ArtifactCategory::ControlCleanse,
        ArtifactCategory::SpeedMod,
        ArtifactCategory::StatMod,
    ]
    .into_iter()
    .map(|category| {
        let matched: Vec<_> = data
            .artifacts
            .artifacts
            .iter()
            .filter(|a| a.category == category)
            .collect();
        let min_rage_cost = matched.iter().map(|a| a.rage_cost).min().unwrap_or(0);
        let max_rage_cost = matched.iter().map(|a| a.rage_cost).max().unwrap_or(0);
        let sample_names_zh = matched.iter().take(4).map(|a| a.name.clone()).collect();
        ArtifactCategoryGuideRow {
            category,
            label_zh: artifact_category_label_zh(category).to_string(),
            count: matched.len(),
            min_rage_cost,
            max_rage_cost,
            sample_names_zh,
        }
    })
    .collect()
}

/// Pure summary of artifact dock slots, per-grade recharge values, and PVE/PVP charge rules.
pub fn build_artifact_recharge_rules(data: &GameData) -> ArtifactRechargeRuleSummary {
    let r = data.artifacts.recharge_by_grade;
    ArtifactRechargeRuleSummary {
        total_artifacts: data.artifacts.artifacts.len(),
        max_equipped: data.artifacts.max_equipped,
        max_charges: data.artifacts.max_charges,
        pve_charge_cost: data.artifacts.pve_charge_cost_per_cast,
        pvp_charge_cost: data.artifacts.pvp_charge_cost_per_cast,
        recharge_wu_to_jia: [
            r.for_grade(Grade::Wu),
            r.for_grade(Grade::Ding),
            r.for_grade(Grade::Bing),
            r.for_grade(Grade::Yi),
            r.for_grade(Grade::Jia),
        ],
    }
}

/// Pure projection of the 4 medicine categories and same-turn resistance steps from `GameData`.
pub fn build_medicine_resistance_guide(
    data: &GameData,
) -> (Vec<MedicineCategoryGuideRow>, Vec<MedicineResistanceStep>) {
    let categories = [
        MedicineCategory::HealHp,
        MedicineCategory::RestoreMp,
        MedicineCategory::CleanseSeal,
        MedicineCategory::CleanseDebuff,
    ]
    .into_iter()
    .map(|category| {
        let matched: Vec<_> = data
            .medicines
            .medicines
            .iter()
            .filter(|m| m.category == category)
            .collect();
        MedicineCategoryGuideRow {
            category,
            label_zh: medicine_category_label_zh(category).to_string(),
            count: matched.len(),
            has_revive: matched.iter().any(|m| m.can_revive),
            sample_names_zh: matched.iter().take(3).map(|m| m.name.clone()).collect(),
        }
    })
    .collect();

    let steps = data
        .medicines
        .same_turn_reduction_pct
        .iter()
        .enumerate()
        .map(|(idx, &red)| {
            let use_no = (idx + 1) as u8;
            let eff = 100u8.saturating_sub(red);
            let warning_zh = if red == 0 {
                format!("本回合第 {use_no} 药：满效 100%（安全免衰减）")
            } else if eff == 0 {
                format!("本回合第 {use_no} 药：衰减 -{red}%（完全失效，切忌浪费药次！）")
            } else {
                format!("本回合第 {use_no} 药：触发抗药衰减 -{red}%（仅剩 {eff}% 药效）")
            };
            MedicineResistanceStep {
                turn_use_index: use_no,
                reduction_pct: red,
                effective_pct: eff,
                warning_zh,
            }
        })
        .collect();

    (categories, steps)
}

/// Pure principle cards for Chapter 5 (`ch5_01..ch5_03`).
pub fn build_ch5_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let art = build_artifact_recharge_rules(data);
    let med = &data.medicines;

    vec![
        GuidePrincipleCard {
            step_id: "ch5_01_equip_artifact_dock".into(),
            headline_zh: format!(
                "{} 件战术法器 · {} 槽法器带与战意翻盘",
                art.total_artifacts, art.max_equipped
            ),
            rows: vec![
                GuideFactRow {
                    label_zh: "高阶逆转四绝".into(),
                    value_zh: "太清净露瓶(全净回血) · 两仪玄光镜(全法减) · 混沌玄黄钟(全物盾) · 归墟造化葫(群拉)".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "战意经济".into(),
                    value_zh: "受击与回合推进累积战意 (Rage)；合理控怒放群体大法器可一招逆转残局".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "法器槽位上限".into(),
                    value_zh: format!(
                        "最多同时装配 {} 件法器进战斗，高/中/小低耗破甲断怒法器自由混搭",
                        art.max_equipped
                    ),
                    highlight: false,
                },
            ],
            takeaway_zh: "战前把净化、减伤、群体拉人与低耗断怒法器合理配满法器带，战意够了直接翻盘。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch5_02_artifact_recharge_rule".into(),
            headline_zh: "法器充能补给 · PVE 0 耗 vs PVP 扣 1 铁律".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "PVE vs PVP 红线".into(),
                    value_zh: format!(
                        "PVE 战斗施放法器扣 {} 点充能（完全免费）；PVP/帮战每次施放扣 {} 点充能",
                        art.pve_charge_cost, art.pvp_charge_cost
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "五品充能额度".into(),
                    value_zh: format!(
                        "同名法器本体或天工「法器灵韵坯」按 戊{} / 丁{} / 丙{} / 乙{} / 甲{} 点充能（上限 {}）",
                        art.recharge_wu_to_jia[0],
                        art.recharge_wu_to_jia[1],
                        art.recharge_wu_to_jia[2],
                        art.recharge_wu_to_jia[3],
                        art.recharge_wu_to_jia[4],
                        art.max_charges
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "战前整备习惯".into(),
                    value_zh: "进野外 PVP 危险区与周末世界帮战前，务必检查关键法器充能是否充足".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "日常 PVE 放法器零损耗随便练手；打 PVP/帮战前记得用同名法器或灵韵坯补满充能。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch5_03_medicine_resistance_drill".into(),
            headline_zh: "四类丹药战术 · 单场 10 药与同回合阶梯抗药".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "四类丹药分工".into(),
                    value_zh: "回血/复活丹 · 回蓝灵露 · 解封醒神丹 · 去异常活络丹".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "单场药次上限".into(),
                    value_zh: format!(
                        "每场战斗全角色累计限用 {} 次丹药，优先把药次留给关键救场与配速解封",
                        med.max_per_battle
                    ),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "同回合抗药衰减".into(),
                    value_zh: format!(
                        "同回合前 {} 药 100% 满效，第 3~6 药依次衰减 -25% / -50% / -75% / -100%",
                        med.same_turn_free_uses
                    ),
                    highlight: true,
                },
            ],
            takeaway_zh: "绝不要在同一回合连续狂嗑 3 颗以上丹药——交错回合配合配速宠喂药解封才是高手节奏。".into(),
        },
    ]
}
