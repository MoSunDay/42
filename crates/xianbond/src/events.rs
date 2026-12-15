//! Deterministic random dialogue event engine (PK Duel, Dao Riddle, Gift Exchange, Secret Rumor, Quiet Chat).

use game_data::NpcProfileSpec;
use serde::{Deserialize, Serialize};

use crate::affinity::{PK_DECLINE_AFFINITY_GAIN, PK_LOSS_AFFINITY_GAIN, PK_WIN_AFFINITY_GAIN};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NpcEventKind {
    PkChallenge,
    DaoRiddle,
    GiftExchange,
    SecretRumor,
    QuietChat,
}

impl NpcEventKind {
    pub const fn zh_title(self) -> &'static str {
        match self {
            Self::PkChallenge => "突发切磋 · 以武会友 (PK)",
            Self::DaoRiddle => "仙途论道 · 机锋问答",
            Self::GiftExchange => "结缘回礼 · 道友相赠",
            Self::SecretRumor => "九州秘闻 · 奇遇锦囊",
            Self::QuietChat => "烹茶清谈 · 意气相投",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueEventChoice {
    pub choice_idx: u8,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolledDialogueEvent {
    pub kind: NpcEventKind,
    pub title: String,
    pub prompt: String,
    pub choices: Vec<DialogueEventChoice>,
    pub correct_choice_idx: Option<u8>,
    pub reward_silver: u64,
    pub bonus_affinity: u16,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventChoiceResolution {
    pub launch_pk_battle: bool,
    pub affinity_delta: i16,
    pub silver_reward: u64,
    pub outcome_text: String,
}

struct DaoRiddleSpec {
    question: &'static str,
    options: [&'static str; 3],
    correct: u8,
    explain: &'static str,
}

const DAO_RIDDLES: &[DaoRiddleSpec] = &[
    DaoRiddleSpec {
        question: "【论道一问】仙盟斩道中，同一回合对己方连服多粒丹药时，从第几粒开始药效出现衰减？",
        options: ["第 2 粒即衰减", "第 3 粒开始阶梯衰减（75%）", "永远不衰减"],
        correct: 1,
        explain: "每回合前 2 粒丹药享 100% 全效，第 3/4/5 粒分别衰减至 75%/50%/25%，故关键回合须精准用药。",
    },
    DaoRiddleSpec {
        question: "【论道一问】装备与灵兽采用天干五阶评级体系，从低到高排序正确的是？",
        options: ["戊 → 丁 → 丙 → 乙 → 甲", "甲 → 乙 → 丙 → 丁 → 戊", "丁 → 戊 → 丙 → 甲 → 乙"],
        correct: 0,
        explain: "天干五阶由低至高依次为 戊、丁、丙、乙、甲，丙品及以上可自由流通交易。",
    },
    DaoRiddleSpec {
        question: "【论道一问】面对高护盾龟甲阵容时，玄雷殿哪一招式最擅长直接破盾打开突破口？",
        options: ["风雷破盾", "聚灵归元", "春风化雨"],
        correct: 0,
        explain: "玄雷殿「风雷破盾」专克高额护盾，能迅速撕开对手防线。",
    },
    DaoRiddleSpec {
        question: "【论道一问】五人小队布阵采用几乘几的自由坐标与阵效体系？",
        options: ["固定 3×3 且全队锁死同一效果", "5×3 自由坐标，每名队员可独立挑选 5 种阵效", "仅前排 1×5 直线排列"],
        correct: 1,
        explain: "5×3 自由阵法允许每位队员（含结交入队的拟人 NPC）自由落位并独立选配 5 种阵效。",
    },
    DaoRiddleSpec {
        question: "【论道一问】若想在安全区外无惧劫舟、安心完成灵舟护航，哪种方式最稳妥？",
        options: ["单人空装硬闯敌帮占领图", "优先选择本帮占领的开放战区并邀好友护航", "原地站着不动"],
        correct: 1,
        explain: "本帮占领战区享有护航宣战庇护，搭配可靠队友同行更是稳妥。",
    },
    DaoRiddleSpec {
        question: "【论道一问】灵兽综合评级（戊至甲）由哪三大核心因子共同评定？",
        options: ["仅看名字长度", "资质、技能数量/品质与特殊技能三因子", "随机抽签决定"],
        correct: 1,
        explain: "灵兽评级严格遵循资质、技能与特殊技能三因子综合评分，化灵丹与合宠可稳步进阶。",
    },
];

const RUMOR_TIPS: &[(&str, u64)] = &[
    ("听闻整点时分万灵栖境必现丙品以上明雷灵兽，早去一步便能先占机缘！顺手送你一袋盘缠灵石。", 450),
    ("天京论道演武免扣法器充能与装备耐久，最适合带上刚入队的新伙伴磨合连招！这点灵石请你喝茶。", 400),
    ("听说二十八宿整点半点降临安全区与战区，若带上高友好度 NPC 队友，1 人也能轻松组出满编强阵！", 500),
    ("坊间传言：与安全区道友友好度达到 300（熟稔同袍）后，邀请组队必百发百中欣然应诺！", 420),
];

fn next_u64(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Deterministic random event roller invoked on a player's first daily talk with `npc`.
pub fn roll_dialogue_event(
    npc: &NpcProfileSpec,
    player_rating_label: &str,
    seed: u64,
) -> RolledDialogueEvent {
    let mut s = seed ^ npc.fixed_pet.signature_seed;
    let w = npc.event_weights;
    let total = w.total().max(1);
    let roll = (next_u64(&mut s) % (total as u64)) as u32;

    let c1 = w.pk_duel as u32;
    let c2 = c1 + w.dao_riddle as u32;
    let c3 = c2 + w.gift_exchange as u32;
    let c4 = c3 + w.secret_rumor as u32;

    if roll < c1 {
        RolledDialogueEvent {
            kind: NpcEventKind::PkChallenge,
            title: NpcEventKind::PkChallenge.zh_title().to_string(),
            prompt: format!(
                "{}（{} · 对齐评级 {}）携固定灵兽【{}】向你发起切磋邀请：「{}」\n（友好切磋免扣装备耐久与日常额度；获胜 +{} 友好度与灵石，败北亦可获 +{} 友好度！）",
                npc.name,
                sect_zh_name(npc.class_id),
                player_rating_label,
                npc.fixed_pet.pet_name,
                npc.pk_taunt,
                PK_WIN_AFFINITY_GAIN,
                PK_LOSS_AFFINITY_GAIN
            ),
            choices: vec![
                DialogueEventChoice {
                    choice_idx: 1,
                    label: "应战切磋 (进入 PK 实战)".to_string(),
                },
                DialogueEventChoice {
                    choice_idx: 0,
                    label: "婉言谢绝 (改日再战)".to_string(),
                },
            ],
            correct_choice_idx: None,
            reward_silver: 600,
            bonus_affinity: PK_WIN_AFFINITY_GAIN,
            explanation: "应战将立即进入 1v1+灵兽 回合制实战，对手评级与你精确对齐。".to_string(),
        }
    } else if roll < c2 {
        let idx = (next_u64(&mut s) as usize) % DAO_RIDDLES.len();
        let r = &DAO_RIDDLES[idx];
        RolledDialogueEvent {
            kind: NpcEventKind::DaoRiddle,
            title: NpcEventKind::DaoRiddle.zh_title().to_string(),
            prompt: format!("{} 微笑提问：{}", npc.name, r.question),
            choices: r
                .options
                .iter()
                .enumerate()
                .map(|(i, opt)| DialogueEventChoice {
                    choice_idx: i as u8,
                    label: (*opt).to_string(),
                })
                .collect(),
            correct_choice_idx: Some(r.correct),
            reward_silver: 480,
            bonus_affinity: 24,
            explanation: r.explain.to_string(),
        }
    } else if roll < c3 {
        let silver = 380 + (next_u64(&mut s) % 240);
        RolledDialogueEvent {
            kind: NpcEventKind::GiftExchange,
            title: NpcEventKind::GiftExchange.zh_title().to_string(),
            prompt: format!(
                "{} 取出随身灵囊递来：「与道友一见如故，这 {silver} 灵石与一路祝愿请务必收下！」",
                npc.name
            ),
            choices: vec![DialogueEventChoice {
                choice_idx: 1,
                label: "拱手谢纳回礼".to_string(),
            }],
            correct_choice_idx: Some(1),
            reward_silver: silver,
            bonus_affinity: 18,
            explanation: "道友慷慨相赠，彼此情谊愈发深厚。".to_string(),
        }
    } else if roll < c4 {
        let idx = (next_u64(&mut s) as usize) % RUMOR_TIPS.len();
        let (tip, silver) = RUMOR_TIPS[idx];
        RolledDialogueEvent {
            kind: NpcEventKind::SecretRumor,
            title: NpcEventKind::SecretRumor.zh_title().to_string(),
            prompt: format!("{} 压低声音分享秘闻：「{tip}」", npc.name),
            choices: vec![DialogueEventChoice {
                choice_idx: 1,
                label: "铭记秘闻并收下锦囊".to_string(),
            }],
            correct_choice_idx: Some(1),
            reward_silver: silver,
            bonus_affinity: 16,
            explanation: "收下秘闻锦囊与盘缠灵石。".to_string(),
        }
    } else {
        RolledDialogueEvent {
            kind: NpcEventKind::QuietChat,
            title: NpcEventKind::QuietChat.zh_title().to_string(),
            prompt: format!(
                "你与 {} 烹茶闲话半晌，相谈甚欢，彼此心境澄明了不少。",
                npc.name
            ),
            choices: vec![DialogueEventChoice {
                choice_idx: 1,
                label: "举杯致谢".to_string(),
            }],
            correct_choice_idx: Some(1),
            reward_silver: 220,
            bonus_affinity: 10,
            explanation: "清茶淡话，情谊自然增长。".to_string(),
        }
    }
}

/// Pure resolver evaluating a player's choice on an active dialogue random event.
pub fn resolve_dialogue_event_choice(
    event: &RolledDialogueEvent,
    choice_idx: u8,
) -> EventChoiceResolution {
    match event.kind {
        NpcEventKind::PkChallenge => {
            if choice_idx == 1 {
                EventChoiceResolution {
                    launch_pk_battle: true,
                    affinity_delta: 0,
                    silver_reward: 0,
                    outcome_text: "欣然应战！双方即刻亮明灵兽与阵势，进入切磋实战！".to_string(),
                }
            } else {
                EventChoiceResolution {
                    launch_pk_battle: false,
                    affinity_delta: PK_DECLINE_AFFINITY_GAIN as i16,
                    silver_reward: 0,
                    outcome_text: format!(
                        "婉言约改日再战，道友拱手含笑致意（友好度 +{}）。",
                        PK_DECLINE_AFFINITY_GAIN
                    ),
                }
            }
        }
        NpcEventKind::DaoRiddle => {
            if event.correct_choice_idx == Some(choice_idx) {
                EventChoiceResolution {
                    launch_pk_battle: false,
                    affinity_delta: event.bonus_affinity as i16,
                    silver_reward: event.reward_silver,
                    outcome_text: format!(
                        "妙答！{} 获得 {} 灵石与额外 +{} 友好度！",
                        event.explanation, event.reward_silver, event.bonus_affinity
                    ),
                }
            } else {
                EventChoiceResolution {
                    launch_pk_battle: false,
                    affinity_delta: 8,
                    silver_reward: event.reward_silver / 3,
                    outcome_text: format!(
                        "略差一着。{} 仍赠你 {} 灵石与 +8 友好度聊表切磋之乐。",
                        event.explanation,
                        event.reward_silver / 3
                    ),
                }
            }
        }
        NpcEventKind::GiftExchange | NpcEventKind::SecretRumor | NpcEventKind::QuietChat => {
            EventChoiceResolution {
                launch_pk_battle: false,
                affinity_delta: event.bonus_affinity as i16,
                silver_reward: event.reward_silver,
                outcome_text: format!(
                    "{} 获得 {} 灵石与 +{} 友好度！",
                    event.explanation, event.reward_silver, event.bonus_affinity
                ),
            }
        }
    }
}

pub const fn sect_zh_name(class_id: game_data::ClassId) -> &'static str {
    match class_id {
        game_data::ClassId::Lingxu => "灵虚宫",
        game_data::ClassId::Tianjian => "天剑阁",
        game_data::ClassId::Xuanlei => "玄雷殿",
        game_data::ClassId::Jishi => "济世谷",
    }
}
