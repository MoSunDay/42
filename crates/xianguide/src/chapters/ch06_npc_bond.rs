//! Chapters 6 & 7 XianBond & Daily Auto-Navigation structured teaching tables and principle cards.
//!
//! Pure, zero-IO builders grounded directly in embedded `GameData` (`npcs`, `daily_guides`),
//! shared across the pure-Rust `game-client` UI drawer and DynaReason / SFT dataset compilers.

use std::collections::BTreeSet;

use game_data::GameData;
use serde::{Deserialize, Serialize};

use super::{GuideFactRow, GuidePrincipleCard};

/// Structured teaching row describing one of the 6 XianBond affinity stages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcBondStageGuideRow {
    pub stage_code: String,
    pub label_zh: String,
    pub affinity_range_zh: String,
    pub invite_rate_zh: String,
}

/// Structured teaching row describing one of the 5 NPC dialogue random event types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcDialogueEventGuideRow {
    pub event_code: String,
    pub title_zh: String,
    pub mechanic_zh: String,
    pub affinity_reward_zh: String,
}

/// Pure 6-stage affinity & party-invite acceptance ladder (matches `crates/xianbond` rules).
pub fn build_npc_bond_stages_guide() -> Vec<NpcBondStageGuideRow> {
    vec![
        NpcBondStageGuideRow {
            stage_code: "stranger".into(),
            label_zh: "萍水相逢".into(),
            affinity_range_zh: "0 ~ 49".into(),
            invite_rate_zh: "0%（婉拒入队，请先闲谈/奉茶/切磋结缘）".into(),
        },
        NpcBondStageGuideRow {
            stage_code: "acquaintance".into(),
            label_zh: "初识道友".into(),
            affinity_range_zh: "50 ~ 149".into(),
            invite_rate_zh: "35% ~ 55%（随友好度线性上升并受性格微调）".into(),
        },
        NpcBondStageGuideRow {
            stage_code: "friendly".into(),
            label_zh: "友善相交".into(),
            affinity_range_zh: "150 ~ 299".into(),
            invite_rate_zh: "60% ~ 88%（较高概率欣然同行）".into(),
        },
        NpcBondStageGuideRow {
            stage_code: "companion".into(),
            label_zh: "熟稔同袍".into(),
            affinity_range_zh: "300 ~ 549".into(),
            invite_rate_zh: "100% 必接受入队（保底门槛）".into(),
        },
        NpcBondStageGuideRow {
            stage_code: "confidant".into(),
            label_zh: "知己道侣".into(),
            affinity_range_zh: "550 ~ 799".into(),
            invite_rate_zh: "100% 必接受入队 · 默契同袍".into(),
        },
        NpcBondStageGuideRow {
            stage_code: "sworn_bond".into(),
            label_zh: "生死莫逆".into(),
            affinity_range_zh: "800 ~ 1000".into(),
            invite_rate_zh: "100% 必接受入队 · 满阶挚交".into(),
        },
    ]
}

/// Pure summary table of all 5 random events triggered by daily humanized NPC social dialogue.
pub fn build_npc_dialogue_events_guide() -> Vec<NpcDialogueEventGuideRow> {
    vec![
        NpcDialogueEventGuideRow {
            event_code: "pk_challenge".into(),
            title_zh: "突发切磋 · 以武会友 (PK)".into(),
            mechanic_zh: "进入实时 10v10 切磋实战（玩家+宠 vs NPC+固定召唤兽），免扣装备耐久、法器充能与日常额度".into(),
            affinity_reward_zh: "胜 +35 / 败 +18 / 婉拒 +2 友好度（含灵石礼遇）".into(),
        },
        NpcDialogueEventGuideRow {
            event_code: "dao_riddle".into(),
            title_zh: "问道机锋 · 仙途考校".into(),
            mechanic_zh: "围绕仙盟玩法规则出题，答对获全额奖励，答错仍有鼓励收获".into(),
            affinity_reward_zh: "答对 +20~22 / 答错 +8 友好度 + 灵石".into(),
        },
        NpcDialogueEventGuideRow {
            event_code: "gift_exchange".into(),
            title_zh: "道友相赠 · 结缘厚礼".into(),
            mechanic_zh: "一见如故直接馈赠盘缠灵石与祝福".into(),
            affinity_reward_zh: "+18 友好度 + 灵石".into(),
        },
        NpcDialogueEventGuideRow {
            event_code: "secret_rumor".into(),
            title_zh: "九州秘闻 · 坊间奇讯".into(),
            mechanic_zh: "分享高阶玩法秘诀与锦囊盘缠".into(),
            affinity_reward_zh: "+16 友好度 + 灵石".into(),
        },
        NpcDialogueEventGuideRow {
            event_code: "quiet_chat".into(),
            title_zh: "清茶淡话 · 烹茶论心".into(),
            mechanic_zh: "闲谈品茗稳步沉淀情谊".into(),
            affinity_reward_zh: "+10 友好度 + 220 灵石".into(),
        },
    ]
}

/// Pure principle cards for XianBond onboarding steps (`ch6_03` and `ch6_04`).
pub fn build_ch6_npc_bond_principle_cards(data: &GameData) -> Vec<GuidePrincipleCard> {
    let total_npcs = data.npcs.npcs.len();
    let safe_maps: BTreeSet<&str> = data.npcs.npcs.iter().map(|n| n.map_id.as_str()).collect();
    let safe_map_count = safe_maps.len();

    vec![
        GuidePrincipleCard {
            step_id: "ch6_03_npc_bond_and_event".into(),
            headline_zh: format!(
                "全服 {total_npcs} 位拟人道友（{safe_map_count} 安全区）· 每日 10 人结交与免损 PK"
            ),
            rows: vec![
                GuideFactRow {
                    label_zh: "固定人格与天干对齐".into(),
                    value_zh: "每位 NPC 固化四大门派、6 部位纸娃娃外观与固定召唤兽，天干评级（戊-至甲+）与玩家实时对齐".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "每日 10 人结交红线".into(),
                    value_zh: "北京时间 0 点重置；同日重复闲谈不扣次，既有商店/打造/日常职能永不受 10 人限额约束".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "随机奇遇与免损切磋".into(),
                    value_zh: "首次闲谈必触随机事件（含实时 PK 实战：0 耐久/0 充能/0 日常损耗，胜 +35 / 败 +18 友好度）".into(),
                    highlight: false,
                },
            ],
            takeaway_zh: "每天优先逛逛「道友名录」用满 10 次结交机会，切磋 PK 无任何战损，大胆迎战涨好感最快！".into(),
        },
        GuidePrincipleCard {
            step_id: "ch6_04_npc_gift_and_party_invite".into(),
            headline_zh: "奉茶增好感 · 6 阶邀队率与 NPC 携宠 5×3 并肩作战".into(),
            rows: vec![
                GuideFactRow {
                    label_zh: "每日奉茶赠礼".into(),
                    value_zh: "每名 NPC 每日可奉茶 1 次（100 灵石 → +24 友好度），快速迈过 50 初识门槛".into(),
                    highlight: false,
                },
                GuideFactRow {
                    label_zh: "6 阶邀队概率阶梯".into(),
                    value_zh: "<50（萍水相逢）0% 婉拒；50~299 按好感与性格渐进；>=300（熟稔同袍）100% 必接受入队".into(),
                    highlight: true,
                },
                GuideFactRow {
                    label_zh: "真实占槽与携宠助战".into(),
                    value_zh: "入队 NPC 真实占据队伍 1..5 槽，支持 5×3 阵位/5 阵效，PVE 日常携固定灵兽自动作战（胜场 +8 好感）".into(),
                    highlight: true,
                },
            ],
            takeaway_zh: "单人刷塔、探太虚秘境或凑五人队时，邀 1~4 位高好感拟人道友同行即可补齐封/医/输出位。".into(),
        },
    ]
}

/// Pure principle card for `ch7_00_daily_hub_and_auto_nav` (Redesigned Daily Hub + Right-Side Auto-Nav).
pub fn build_ch7_daily_auto_nav_principle_card(data: &GameData) -> GuidePrincipleCard {
    let daily_count = data.daily_guides.guides.len();
    GuidePrincipleCard {
        step_id: "ch7_00_daily_hub_and_auto_nav".into(),
        headline_zh: format!("重塑版日常总览（{daily_count} 大专属指引）· 右侧点击自动导航"),
        rows: vec![
            GuideFactRow {
                label_zh: "双栏日常指引中心".into(),
                value_zh: "按待完成/全部/安全区/PVP 筛选，顶部常驻今日 NPC 结交 X/10 胶囊，每项日常含 3 步指引与组队贴士".into(),
                highlight: false,
            },
            GuideFactRow {
                label_zh: "右侧人物指引常驻".into(),
                value_zh: "新手毕业或跳过后右侧仍常驻「日常指引」；支持在日常面板点击「固定右侧指引」切换焦点".into(),
                highlight: true,
            },
            GuideFactRow {
                label_zh: "点击自动导航全链路".into(),
                value_zh: "点击指引卡片即触发跨图传送 + 落地 A* 自动寻路 + 2.5D 翡翠光链八卦信标 + 到达自动开启交互".into(),
                highlight: true,
            },
        ],
        takeaway_zh: "以后做日常无需死记坐标：点右侧指引信息或日常面板「自动导航前往」，一路光链直达目标道友！".into(),
    }
}
