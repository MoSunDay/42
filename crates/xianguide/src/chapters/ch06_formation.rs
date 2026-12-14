//! Chapter 06 (结阵问道 · 5-Member Party, 5×3 Bidirectional Free Formation & Battle Marks):
//! Grounded directly in `GameData::party_formation` (`party_formation.toml`): zero pure-positive
//! free-lunch effects, pets strictly excluded (`applies_to_pets == false`), 6 classic 5×3 presets,
//! and team-only tactical command marks + deputy commander workflow.

use game_data::{FormationPos, GameData, PartyEffectKind};
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// One bidirectional party formation effect card grounded in `party_formation.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormationEffectGuideRow {
    pub effect: PartyEffectKind,
    pub name_zh: String,
    pub short_tag: String,
    pub dmg_dealt_pct: i16,
    pub dmg_taken_pct: i16,
    pub spd_pct: i16,
    pub hp_pct: i16,
    pub is_bidirectional_or_neutral: bool,
    pub applies_to_pets: bool,
    pub description_zh: String,
}

/// One classic `5×3` formation layout preset grounded in `party_formation.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormationPresetGuideRow {
    pub preset_id: String,
    pub name_zh: String,
    pub description_zh: String,
    pub positions: Vec<FormationPos>,
}

/// One team-visible battle command mark card used during 5v5 / 10v10 coordination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleMarkGuideRow {
    pub mark_id: String,
    pub label_zh: String,
    pub usage_zh: String,
}

/// Pure check confirming no effect grants a pure positive bonus without an explicit trade-off.
fn is_zero_free_lunch(dmg_dealt: i16, dmg_taken: i16, spd: i16, hp: i16) -> bool {
    let has_buff = dmg_dealt > 0 || dmg_taken < 0 || spd > 0 || hp > 0;
    let has_tradeoff = dmg_dealt < 0 || dmg_taken > 0 || spd < 0 || hp < 0;
    !has_buff || has_tradeoff
}

/// Pure projection of all 5 bidirectional party formation effects from `GameData`.
pub fn build_formation_effects_guide(data: &GameData) -> Vec<FormationEffectGuideRow> {
    let applies_to_pets = data.party_formation.applies_to_pets;
    data.party_formation
        .effects
        .iter()
        .map(|eff| FormationEffectGuideRow {
            effect: eff.id,
            name_zh: eff.name.clone(),
            short_tag: eff.short_tag.clone(),
            dmg_dealt_pct: eff.dmg_dealt_pct,
            dmg_taken_pct: eff.dmg_taken_pct,
            spd_pct: eff.spd_pct,
            hp_pct: eff.hp_pct,
            is_bidirectional_or_neutral: is_zero_free_lunch(
                eff.dmg_dealt_pct,
                eff.dmg_taken_pct,
                eff.spd_pct,
                eff.hp_pct,
            ),
            applies_to_pets,
            description_zh: eff.description.clone(),
        })
        .collect()
}

/// Pure projection of all 6 classic `5×3` coordinate presets from `GameData`.
pub fn build_formation_presets_guide(data: &GameData) -> Vec<FormationPresetGuideRow> {
    data.party_formation
        .presets
        .iter()
        .map(|p| FormationPresetGuideRow {
            preset_id: p.id.clone(),
            name_zh: p.name.clone(),
            description_zh: p.description.clone(),
            positions: p.positions.clone(),
        })
        .collect()
}

/// Pure catalog of team-visible tactical battle command marks.
pub fn build_battle_command_marks_guide() -> Vec<BattleMarkGuideRow> {
    vec![
        BattleMarkGuideRow {
            mark_id: "focus".into(),
            label_zh: "集火".into(),
            usage_zh: "标记敌方核心脆皮或一速封系，全队单点爆发优先点杀".into(),
        },
        BattleMarkGuideRow {
            mark_id: "seal".into(),
            label_zh: "封印".into(),
            usage_zh: "指示灵虚封印手优先控住敌方高战意治疗或主输出".into(),
        },
        BattleMarkGuideRow {
            mark_id: "corpse_guard".into(),
            label_zh: "守尸".into(),
            usage_zh: "指示玄雷群法或龟速法宠压制敌方倒地单位防止拉起反打".into(),
        },
        BattleMarkGuideRow {
            mark_id: "cleanse".into(),
            label_zh: "解封".into(),
            usage_zh: "提醒济世治疗或配速宠优先对被封己方核心施放净化/解封丹".into(),
        },
        BattleMarkGuideRow {
            mark_id: "protect".into(),
            label_zh: "保护".into(),
            usage_zh: "标记残血己方主力，血耐肉盾宠保护或施放减伤法器护航".into(),
        },
    ]
}

/// Pure principle cards for Chapter 6 (`ch6_01_party_and_formation`, `ch6_02_battle_marks`).
pub fn build_ch6_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let pf = &data.party_formation;
    let preset_count = pf.presets.len();

    vec![
        GuidePrincipleCard {
            step_id: "ch6_01_party_and_formation".into(),
            headline_zh: format!(
                "{} 人自由小队 · {}×{} 双向制衡阵法（宠不吃阵）",
                pf.max_party_size, pf.grid_cols, pf.grid_rows
            ),
            rows: vec![
                GuideFactRow {
                    label_zh: "零纯正面无代价铁律".into(),
                    value_zh: "输出(+15%伤/+15%易伤) · 减伤(-15%/-15%) · 速度(+11%速/-32%血) · 血牛(+45%血/-11%速)".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "召唤兽排斥红线".into(),
                    value_zh: if !pf.applies_to_pets {
                        "召唤兽严格不吃阵法数值加成，仅按「宠跟人走」随主人落位前排".into()
                    } else {
                        "召唤兽共享阵法".into()
                    },
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "阵势预设与拖拽".into(),
                    value_zh: format!(
                        "内置 {preset_count} 套国风经典阵势模板，一键套用后仍可在 {}×{} 棋盘自由拖拽微调",
                        pf.grid_cols, pf.grid_rows
                    ),
                    highlight: false,
                },
            ],
            takeaway_zh: "抢一速封系站「速度位」要提防 -32% 脆皮风险；血耐治疗站「血牛位」配减伤法器极稳。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch6_02_battle_marks".into(),
            headline_zh: "团队指挥标记 · 副指挥协同与自动预设".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "己方独占战术视野".into(),
                    value_zh: "队长与指定副指挥可在战中自由标注 集火 / 封印 / 守尸 / 解封 / 保护，仅己方可见".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "30 秒回合决策配合".into(),
                    value_zh: "开局先打标再出招，5 人 10 单位火力集中秒核心远胜各自为战".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "自动作战预设".into(),
                    value_zh: "日常简单 PVE 可配置自动作战技能预设减负，高难挑战与 PVP 随时接管手操".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "善用集火与守尸标记对齐全队目标，哪怕野队 5 人也能打出帮战级协同。".into(),
        },
    ]
}
