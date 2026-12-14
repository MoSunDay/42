//! Chapter 02 (仙工百艺 · XianLife) structured teaching cards, four-track unique
//! profession overview, battle-vigor rules, anti-monopoly rank curve, and escrow commission guide.

use serde::{Deserialize, Serialize};

use crate::chapters::{GuideFactRow, GuidePrincipleCard};

/// Structured career overview card for one of the four mutually exclusive XianLife tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeProfessionGuideCard {
    pub profession_key: String,
    pub title_zh: String,
    pub leaderboard_name_zh: String,
    pub core_outputs_zh: String,
    pub starter_recipe_id: String,
    pub commission_role_zh: String,
    pub min_ranked_bonus_bps: u32,
    pub max_anti_monopoly_bonus_bps: u32,
}

/// Return canonical guide cards for all 4 mutually exclusive XianLife professions.
pub fn build_four_life_professions_guide() -> Vec<LifeProfessionGuideCard> {
    vec![
        LifeProfessionGuideCard {
            profession_key: "equip_forge".into(),
            title_zh: "打造装备 · 神匠".into(),
            leaderboard_name_zh: "神匠榜".into(),
            core_outputs_zh: "消耗区域锻材与精力打造六部位五品装备，丙/乙/甲可自由交易，乙/甲铭刻工匠落款".into(),
            starter_recipe_id: "forge_equip_standard".into(),
            commission_role_zh: "承接全服神兵委造，按榜位享 +4%~+15% 温和品质上浮".into(),
            min_ranked_bonus_bps: 400,
            max_anti_monopoly_bonus_bps: 1500,
        },
        LifeProfessionGuideCard {
            profession_key: "alchemy".into(),
            title_zh: "炼丹 · 丹师".into(),
            leaderboard_name_zh: "丹圣榜".into(),
            core_outputs_zh: "消耗草木灵材与精力炼制 4 类战术战斗丹药及养成灵药，可触发「丹成双珠」".into(),
            starter_recipe_id: "alchemy_heal_bing".into(),
            commission_role_zh: "向全服帮战队伍稳定供给丙+高阶回血/复活/解封/去异常精丹".into(),
            min_ranked_bonus_bps: 400,
            max_anti_monopoly_bonus_bps: 1500,
        },
        LifeProfessionGuideCard {
            profession_key: "artifact_craft".into(),
            title_zh: "炼器(法器) · 天工".into(),
            leaderboard_name_zh: "天工榜".into(),
            core_outputs_zh: "消耗灵矿与精力铸炼 24 件战术法器（附带额外初始灵韵）或凝炼法器灵韵坯补能".into(),
            starter_recipe_id: "artifact_essence_minor".into(),
            commission_role_zh: "承接法器铸造与 PVP 战前批量充能坯供应".into(),
            min_ranked_bonus_bps: 400,
            max_anti_monopoly_bonus_bps: 1500,
        },
        LifeProfessionGuideCard {
            profession_key: "beast_taming".into(),
            title_zh: "训兽(打书/炼妖) · 御灵".into(),
            leaderboard_name_zh: "御灵榜".into(),
            core_outputs_zh: "施展「御灵铭书」（指定 1 个护心技降低顶书权重）与「百兽合宠」（温和上移天资与多技期望）".into(),
            starter_recipe_id: "tame_learn_book_guided".into(),
            commission_role_zh: "通过仙坊双锁代工安全帮客户打书/合宠，宠物不转移所有权零盗宠风险".into(),
            min_ranked_bonus_bps: 400,
            max_anti_monopoly_bonus_bps: 1500,
        },
    ]
}

/// Build structured Chinese teaching principle cards for all 4 steps of Chapter 02.
pub fn build_ch2_principle_cards() -> Vec<GuidePrincipleCard> {
    let prof_rows: Vec<GuideFactRow> = build_four_life_professions_guide()
        .into_iter()
        .map(|p| GuideFactRow {
            label_zh: format!("{}（{}）", p.title_zh, p.leaderboard_name_zh),
            value_zh: p.core_outputs_zh,
            highlight: false,
        })
        .collect();

    vec![
        GuidePrincipleCard {
            step_id: "ch2_01_vigor_loop".into(),
            headline_zh: "全对战「胜加败降」精力闭环与防刷规则".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "基础上下限".into(),
                    value_zh: "创角初始 120 精力，上限 1000，零离线自然恢复".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "胜必加 · 败必降".into(),
                    value_zh: "覆盖帮战(+80/-35)、护送(+55/-30)、六十四卦(+50/-25)、野外PVP(+45/-25)、问道塔(+25/-12)等全战场".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "凝精灵符流通".into(),
                    value_zh: "多余精力可封存为「凝精灵符」供交易行流通，每日使用有硬上限防止脚本垄断".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "防互刷保护".into(),
                    value_zh: "24h 同对手阶梯递减 + 每日精力软递减，秒投送分仅获保底并上报风控".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "精力必须靠真刀真枪打赢战斗赚取，战败或逃跑则会扣除精力！".into(),
        },
        GuidePrincipleCard {
            step_id: "ch2_02_learn_life_skill".into(),
            headline_zh: "一人一技唯一专精与 7 日高门槛转修".into(),
            rows: prof_rows,
            takeaway_zh: "每角色物理锁死 1 门生活专精；转修需满 7 日冷静期、支付高额银两且清零当季榜分。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch2_03_first_craft".into(),
            headline_zh: "四系独立积分排行与「+4% ~ +15%」反垄断黄金曲线".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "反垄断区间".into(),
                    value_zh: "入榜即享 +4.0% 起步加成，魁首硬封顶 +15.0%（1500 bps），既有追求又不致一家独大".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "7 日 60% 滚存".into(),
                    value_zh: "每 7 日帮战周期结算积分按 60% 滚存衰减，历史最高分永入殿堂，新人 3 周期可追赶前 30".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "代工口碑加成".into(),
                    value_zh: "承接仙坊代工委造单完成作业，额外享受 +10% 积分口碑奖励".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "稳定打胜仗赚精力、持续产出与接单，就能稳步攀升对应赛道榜单。".into(),
        },
        GuidePrincipleCard {
            step_id: "ch2_04_commission_intro".into(),
            headline_zh: "仙坊双锁代工委造：跨专精安全分工交易".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "为什么需要代工".into(),
                    value_zh: "一人仅学 1 系专精，遇到其他赛道需求（如神匠想给宝宝护心打书）即可委托榜单大师".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "双锁托管零风险".into(),
                    value_zh: "材料与代工费由系统托管，宠物打书/炼妖全程不转移所有权，彻底杜绝盗宠与掉包".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "精力消耗归属".into(),
                    value_zh: "代工消耗受托工匠精力并按工匠榜位加成结算，成交后系统扣 5% 税并结算工匠口碑分".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "善用仙坊代工，既能自己专精冲榜赚取银两，也能借全服大师之力配齐毕业配置！".into(),
        },
    ]
}
