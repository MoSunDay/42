//! Chapters 07 & 08 (问道日常、红名疆域与仙盟毕业):
//! All 7 daily-capped activities grounded in `activities.toml`, 50% safe (`M01..M05`) vs 50%
//! conquerable PVP (`M06..M10`) territory atlas from `maps.toml`, the 7-day unified World Guild
//! War pulse, and 5v5 Graduation Trial with XianArena Coach review.

use game_data::GameData;
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// One daily-capped activity card grounded in `activities.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyActivityGuideRow {
    pub activity_id: String,
    pub name_zh: String,
    pub daily_limit: u16,
    pub max_banked_charges: u16,
    pub failure_consumes_quota: bool,
    pub pvp_maps_only: bool,
    pub min_party_size: u8,
    pub max_party_size: u8,
    pub allowed_maps: Vec<String>,
    pub description_zh: String,
}

/// One core map row projecting the exact 50% safe vs 50% PVP territory split from `maps.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerritoryMapSummaryRow {
    pub map_id: String,
    pub name_zh: String,
    pub is_pvp: bool,
    pub conquerable: bool,
    pub is_main_city: bool,
    pub featured_drops: Vec<String>,
}

/// One synchronized world-state pulse triggered at the end of every 7-day World Guild War.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarCycleRuleRow {
    pub subsystem_zh: String,
    pub effect_zh: String,
    pub player_action_zh: String,
}

/// Pure projection of all 7 daily-capped activities from `GameData::activities`.
pub fn build_seven_dailies_guide(data: &GameData) -> Vec<DailyActivityGuideRow> {
    data.activities
        .activities
        .iter()
        .map(|a| DailyActivityGuideRow {
            activity_id: a.id.clone(),
            name_zh: a.name.clone(),
            daily_limit: a.daily_limit,
            max_banked_charges: a.max_banked_charges,
            failure_consumes_quota: a.failure_consumes_quota,
            pvp_maps_only: a.pvp_maps_only,
            min_party_size: a.min_party_size,
            max_party_size: a.max_party_size,
            allowed_maps: a.allowed_maps.clone(),
            description_zh: a.description.clone(),
        })
        .collect()
}

/// Pure projection of the 10 core maps (`M01..M05` safe, `M06..M10` conquerable PVP).
pub fn build_territory_map_atlas(data: &GameData) -> Vec<TerritoryMapSummaryRow> {
    data.maps
        .maps
        .iter()
        .map(|m| TerritoryMapSummaryRow {
            map_id: m.id.clone(),
            name_zh: m.name.clone(),
            is_pvp: m.is_pvp,
            conquerable: m.conquerable,
            is_main_city: m.is_main_city,
            featured_drops: m.featured_drops.clone(),
        })
        .collect()
}

/// Pure summary of the 7-day unified World Guild War synchronization pulse.
pub fn build_seven_day_war_cycle_rules() -> Vec<WarCycleRuleRow> {
    vec![
        WarCycleRuleRow {
            subsystem_zh: "M06~M10 五大 PVP 领地归属".into(),
            effect_zh: "按世界帮战战果重新分配 5 张 PVP 地图占领帮派与领地徽章".into(),
            player_action_zh: "随帮派参战夺图，下周享自家领地单向宣战清场与灵舟免劫红利".into(),
        },
        WarCycleRuleRow {
            subsystem_zh: "Lv7~10 潜能装备销毁结算".into(),
            effect_zh: "未续期的 7~10 级潜能装备在世界帮战结算后直接销毁".into(),
            player_action_zh: "战前务必确认持有并使用甲品「太虚定灵玉」顺延潜能期限".into(),
        },
        WarCycleRuleRow {
            subsystem_zh: "装备燃烧与灵兽燃魂".into(),
            effect_zh: "全部 +10% 装备燃烧与灵兽燃魂状态在世界帮战后统一熄灭".into(),
            player_action_zh: "装备本体不毁，按需囤积「九转续燃灵药」在下周决战前重新续燃".into(),
        },
        WarCycleRuleRow {
            subsystem_zh: "仙工百艺生活排行榜".into(),
            effect_zh: "专精造诣按 60% 滚存至下周，重算 400~1500 bps 反垄断大师加成".into(),
            player_action_zh: "保持日常精力消耗与仙坊接单，稳守大师席位并持续服务全服".into(),
        },
    ]
}

/// Pure principle cards for Chapters 7 & 8 (`ch7_00..ch7_04`, `ch8_01..ch8_02`).
pub fn build_ch7_ch8_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let safe_cnt = data.maps.maps.iter().filter(|m| !m.is_pvp).count();
    let pvp_cnt = data.maps.maps.iter().filter(|m| m.is_pvp).count();
    let total_acts = data.activities.activities.len();

    vec![
        super::ch06_npc_bond::build_ch7_daily_auto_nav_principle_card(data),
        GuidePrincipleCard {
            step_id: "ch7_01_nine_heavens_tower".into(),
            headline_zh: "日常一：九重问道塔（稳定零风险爬塔）".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "次数与失败规则".into(),
                    value_zh: "1~50 层每日 10 层奖励上限；失败不扣次，可放心尝试更高星阶".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "核心稳定产出".into(),
                    value_zh: "基础属性宝石 · 墨竹玄玉锻材 · 小阶战术法器".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "每天上线优先刷完 10 层九重问道塔，零失败惩罚稳拿基础宝石与锻材。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch7_02_taixu_labyrinth".into(),
            headline_zh: "日常二：太虚秘境（25 步 Roguelike · 失败扣次！）".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "高警示红线".into(),
                    value_zh: "每日 1 次（最多存 2 次），进入即扣次且失败扣次！务必先补满丹药与状态".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "核心产出".into(),
                    value_zh: "中/小战术法器充能本体 · 青丘灵木 · 太虚先天灵魄".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "全游仅「太虚秘境」与「灵舟护航」失败扣次：迷雾中巧选祝福与宝箱再战守卫。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch7_03_star_mansions_and_five_peaks".into(),
            headline_zh: "日常三：二十八宿 & 五岳诛邪机制团本".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "二十八宿（日 3 次）".into(),
                    value_zh: "整点/半点降临 M02~M09，产高阶锻材（沧澜海晶铁/雷泽紫电珀）与法器".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "五岳诛邪（日 1 次）".into(),
                    value_zh: "3~5 人 5 关机制解谜团本，主产四大流派点化灵石与九转续燃灵药".into(),
                    highlight: true,
                },
            ],
            takeaway_zh: "善用 10 图掉落图鉴定点找二十八宿，叫上同帮好友 5 人打五岳诛邪攒点化共鸣。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch7_04_pvp_territory_convoy_hexagram".into(),
            headline_zh: format!(
                "日常四：{safe_cnt} 安全 / {pvp_cnt} PVP 领地 · 灵舟护航与六十四卦"
            ),
            rows: vec![
                GuideFactRow {
                    label_zh: "严格 50% 疆域划分".into(),
                    value_zh: "M01~M05 为绝对安全区；M06~M10 为帮派可占领开放 PVP 危险区".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "占领帮双特权".into(),
                    value_zh: "本帮占领图享「单向宣战清场权」+「灵舟护航免疫劫舟」（日 3 次，失败扣次）".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "六十四卦（日 2 次）".into(),
                    value_zh: "仅刷于 PVP 图的 5 人顶级卦主战，全服唯一稳定产出甲品「太虚定灵玉」".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: format!(
                "全服 {total_acts} 大日常无刷级经验；去 PVP 图拉灵舟或打六十四卦前，先看大地图本帮领地徽章。"
            ),
        },
        GuidePrincipleCard {
            step_id: "ch8_01_guild_and_war_cycle".into(),
            headline_zh: "仙盟帮派驻地 (G01) · 七日世界帮战统一脉搏".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "帮派驻地与社交".into(),
                    value_zh: "按 Alt+B 加入或创建帮派，进入仙盟聚义山庄 (G01) 集结组队与分工代工".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "7 日结算四同步".into(),
                    value_zh: "领地重分 · 未续期潜能装销毁 · 燃烧/燃魂熄灭 · 生活榜 60% 滚存".into(),
                    highlight: true,
                },
            ],
            takeaway_zh: "在《仙盟斩道》里独狼难敌世界帮战：尽早加入活跃仙盟，领地、代工与团本全线提速。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch8_02_graduation_trial".into(),
            headline_zh: "5v5 毕业演武试炼 · XianArena AI 教练复盘出师".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "综合 10v10 检验".into(),
                    value_zh: "融合门派心法、五品神兵、灵兽配速、十槽法器、抗药节奏与 5×3 双向阵法".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "AI 教练中文复盘".into(),
                    value_zh: "战后实时输出每回合胜率曲线、关键失误归因与下阶段成长路线建议".into(),
                    highlight: true,
                },
            ],
            takeaway_zh: "打赢 5v5 毕业演武即获「问道初成」称号与毕业三连礼盒，祝道友斩道长青！".into(),
        },
    ]
}
