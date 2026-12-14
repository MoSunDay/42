//! Chapter 01 (破境立身) structured teaching cards, four-sect radar comparison,
//! exclusive `S01..S04` sect maps, and 6-point talent branch metadata.

use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};

use crate::chapters::{GuideFactRow, GuidePrincipleCard};

/// Highlighted talent specialization branch for a sect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TalentRouteHint {
    pub talent_id: String,
    pub name_zh: String,
    pub summary_zh: String,
    pub mutually_exclusive_with: Option<String>,
}

/// Four-dimensional combat radar and grounded metadata for one of the Four Sects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectRadarProfile {
    pub class_id: ClassId,
    pub name_zh: String,
    pub role_tag_zh: String,
    pub sect_map_id: String,
    pub sect_map_name_zh: String,
    pub passive_name_zh: String,
    pub skill_count: usize,
    /// `0..=100` radar ratings across burst, control, sustain, and speed.
    pub radar_burst: u8,
    pub radar_control: u8,
    pub radar_sustain: u8,
    pub radar_speed: u8,
    pub recommended_starter_talent_id: String,
    pub routes: Vec<TalentRouteHint>,
}

/// Canonical exclusive sect expansion map (`S01..S04`) for each of the Four Sects.
pub const fn sect_map_id(class_id: ClassId) -> &'static str {
    match class_id {
        ClassId::Lingxu => "S01",
        ClassId::Tianjian => "S02",
        ClassId::Xuanlei => "S03",
        ClassId::Jishi => "S04",
    }
}

/// Build grounded four-sect radar comparison directly from `GameData` (`classes.toml` & `maps.toml`).
pub fn build_four_sect_comparison(data: &GameData) -> Vec<SectRadarProfile> {
    let ordered = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];
    ordered
        .into_iter()
        .filter_map(|cls| {
            let spec = data.class(cls)?;
            let map_id = sect_map_id(cls);
            let map_name = data
                .expansion_map(map_id)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| map_id.to_string());
            let (role_tag, burst, control, sustain, speed) = match cls {
                ClassId::Lingxu => ("先手封印·控场破局", 55, 98, 50, 96),
                ClassId::Tianjian => ("物理爆发·点杀面伤", 98, 45, 55, 82),
                ClassId::Xuanlei => ("群法压血·炸蓝破盾", 94, 68, 52, 65),
                ClassId::Jishi => ("悬壶群疗·物免或法转", 62, 58, 98, 74),
            };
            let starter_talent = spec
                .talents
                .first()
                .map(|t| t.id.clone())
                .unwrap_or_default();
            let routes = spec
                .talents
                .iter()
                .map(|t| {
                    let mutex = match t.id.as_str() {
                        "js_phys_immune_ward" => Some("js_magic_aoe_wrath".to_string()),
                        "js_magic_aoe_wrath" => Some("js_phys_immune_ward".to_string()),
                        _ => None,
                    };
                    TalentRouteHint {
                        talent_id: t.id.clone(),
                        name_zh: t.name.clone(),
                        summary_zh: t.description.clone(),
                        mutually_exclusive_with: mutex,
                    }
                })
                .collect();

            Some(SectRadarProfile {
                class_id: cls,
                name_zh: spec.name.clone(),
                role_tag_zh: role_tag.into(),
                sect_map_id: map_id.into(),
                sect_map_name_zh: map_name,
                passive_name_zh: spec.passive.name.clone(),
                skill_count: spec.skills.len(),
                radar_burst: burst,
                radar_control: control,
                radar_sustain: sustain,
                radar_speed: speed,
                recommended_starter_talent_id: starter_talent,
                routes,
            })
        })
        .collect()
}

/// Build structured Chinese teaching principle cards for all 4 steps of Chapter 01.
pub fn build_ch1_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let sects = build_four_sect_comparison(data);
    let sect_rows: Vec<GuideFactRow> = sects
        .iter()
        .map(|s| GuideFactRow {
            label_zh: format!("{}（{}）", s.name_zh, s.sect_map_id),
            value_zh: format!(
                "{}｜被动「{}」｜{} 项技能｜攻{}/控{}/续{}/速{}",
                s.role_tag_zh,
                s.passive_name_zh,
                s.skill_count,
                s.radar_burst,
                s.radar_control,
                s.radar_sustain,
                s.radar_speed
            ),
            highlight: false,
        })
        .collect();

    vec![
        GuidePrincipleCard {
            step_id: "ch1_01_world_hud".into(),
            headline_zh: "无等级八维核心属性与快捷键速查".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "输出双维".into(),
                    value_zh: "物攻 (PATK) 决定物理点杀/面伤，法攻 (MATK) 决定群法压血与爆发".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "生存双防与气血".into(),
                    value_zh: "气血 (HP)、物防 (PDEF)、法防 (MDEF) 构成抗点杀与抗面伤底座".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "先手与控制博弈".into(),
                    value_zh: "速度 (SPD) 决定出手先后（含 ±5% 乱敏），封命中与封抗性决定封印胜负".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "常用快捷键".into(),
                    value_zh: "Alt+W 属性｜Alt+E 行囊｜Alt+R 灵兽｜Alt+G 养成｜Alt+T 队伍｜Tab 大地图".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "本游戏无人物等级与经验刷怪，一切战力来自属性配装与回合博弈。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch1_02_select_sect".into(),
            headline_zh: "四大门派定位与专属圣地对比".into(),
            rows: sect_rows,
            takeaway_zh: "拜师后永久保留素衣捏脸与性别外观，立即解锁门派被动、全部技能与 6 点天赋。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch1_03_allocate_talents".into(),
            headline_zh: "6 点门派天赋与互斥专精路线".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "灵虚宫路线".into(),
                    value_zh: "禁器玄篆 / 断药玄篆 / 御风先机 / 太乙诛邪，精准封锁敌方核心资源".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "天剑阁路线".into(),
                    value_zh: "绝锋破军单点点杀 vs 万剑归霜/寒锋裂甲物理面伤破甲".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "玄雷殿路线".into(),
                    value_zh: "雷海滔天群法压血 vs 震魂噬灵炸蓝控怒 vs 业莲焚心单体爆发".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "济世谷互斥分支".into(),
                    value_zh: "「磐岳御兵诀」(物理免疫盾) 与「青莲焚世诀」(法术面伤转职) 严格互斥".into(),
                    highlight: true,
                },
            ],
            takeaway_zh: "6 点天赋可随时根据队伍阵容与对手流派重新构筑。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch1_04_first_spar".into(),
            headline_zh: "论道演武：速度序、战意与精力初识".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "免耗演武红利".into(),
                    value_zh: "天京仙城论道演武 PVE 免扣法器充能，最适合磨合技能与配装".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "战意 (Rage)".into(),
                    value_zh: "受击与行动积累战意，是施放高阶逆转法器的核心资源".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "战后精力衔接".into(),
                    value_zh: "打赢对战立刻获得生活技能精力，直接衔接第 2 章「仙工百艺」".into(),
                    highlight: true,
                },
            ],
            takeaway_zh: "打赢首场演武既检验门派手感，又赚到进入生活技能体系的第一桶精力！".into(),
        },
    ]
}
