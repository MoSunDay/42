//! Six diverse newbie behavioral personas for `agent-fleet` XianGuide cold-start trajectory
//! generation, covering all 4 sects x 4 life professions x distinct decision latency, hint usage,
//! quiz error & combat playstyles (strictly tagged `agent_fleet_persona`).

use game_data::{ClassId, PartyEffectKind};
use serde::{Deserialize, Serialize};

/// Six distinct newbie behavioral archetypes for full 28-step auto-graduation & cold-start data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewbieGuidePersonaKind {
    /// 激进输出：天剑宗 + 铸器，快节奏、低提示、偏好锋矢阵与破军增伤
    AggressiveDps,
    /// 稳健辅助：济世谷 + 炼丹，中等决策时长、偏好玄武阵与固守
    SteadySupport,
    /// 极速封系：灵虚观 + 炼器，重视先手速度、偏好疾风阵与神行
    SpeedController,
    /// 均衡平民：玄雷门 + 驭兽，节奏适中、全面体验日常与合宠
    BalancedCasual,
    /// 高玩老手：轮换四门派×四生活技能，高效决策、极低答题错误、零提示打开
    VeteranTryhard,
    /// 萌新摸索：轮换四门派×四生活技能，慢速阅读、高频打开原理解说提示、较高首答错题率（贡献难例信号）
    CuriousNewbie,
}

/// All 6 newbie personas in canonical deterministic iteration order.
pub const ALL_SIX_GUIDE_PERSONAS: [NewbieGuidePersonaKind; 6] = [
    NewbieGuidePersonaKind::AggressiveDps,
    NewbieGuidePersonaKind::SteadySupport,
    NewbieGuidePersonaKind::SpeedController,
    NewbieGuidePersonaKind::BalancedCasual,
    NewbieGuidePersonaKind::VeteranTryhard,
    NewbieGuidePersonaKind::CuriousNewbie,
];

/// Concrete deterministic build & behavioral parameters derived for one `(persona, agent_idx)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuidePersonaProfile {
    pub kind: NewbieGuidePersonaKind,
    pub persona_tag: &'static str,
    pub display_zh: &'static str,
    pub class_id: ClassId,
    pub class_slug: &'static str,
    pub life_profession: &'static str,
    pub life_recipe_id: &'static str,
    pub enlightenment_school: &'static str,
    pub formation_preset: &'static str,
    pub formation_effect: PartyEffectKind,
    pub formation_effect_slug: &'static str,
    pub base_latency_ms: u64,
    pub latency_jitter_ms: u64,
    pub opens_hints: bool,
    /// Probability in basis points (`0..=10000`) that the agent makes one learning mistake before
    /// reading explanation & submitting the right quiz answer.
    pub initial_quiz_mistake_bps: u16,
}

const FOUR_CLASSES: [(ClassId, &str); 4] = [
    (ClassId::Tianjian, "tianjian"),
    (ClassId::Jishi, "jishi"),
    (ClassId::Lingxu, "lingxu"),
    (ClassId::Xuanlei, "xuanlei"),
];

const FOUR_LIFE_TRACKS: [(&str, &str); 4] = [
    ("equip_forge", "forge_equip_standard"),
    ("alchemy", "alchemy_heal_bing"),
    ("artifact_craft", "artifact_craft_standard"),
    ("beast_taming", "beast_taming_pill_standard"),
];

const FOUR_SCHOOLS: [&str; 4] = ["yanyang", "xuanbing", "qingfeng", "houtu"];

/// Deterministically resolve concrete sect, life skill, formation & behavioral profile for an agent.
pub fn build_guide_persona_profile(
    kind: NewbieGuidePersonaKind,
    agent_idx: usize,
) -> GuidePersonaProfile {
    match kind {
        NewbieGuidePersonaKind::AggressiveDps => GuidePersonaProfile {
            kind,
            persona_tag: "aggressive_dps",
            display_zh: "激进输出",
            class_id: ClassId::Tianjian,
            class_slug: "tianjian",
            life_profession: "equip_forge",
            life_recipe_id: "forge_equip_standard",
            enlightenment_school: "yanyang",
            formation_preset: "spearhead_rush",
            formation_effect: PartyEffectKind::Offense,
            formation_effect_slug: "attack",
            base_latency_ms: 680,
            latency_jitter_ms: 320,
            opens_hints: false,
            initial_quiz_mistake_bps: 1000,
        },
        NewbieGuidePersonaKind::SteadySupport => GuidePersonaProfile {
            kind,
            persona_tag: "steady_support",
            display_zh: "稳健辅助",
            class_id: ClassId::Jishi,
            class_slug: "jishi",
            life_profession: "alchemy",
            life_recipe_id: "alchemy_heal_bing",
            enlightenment_school: "houtu",
            formation_preset: "iron_bastion",
            formation_effect: PartyEffectKind::DamageReduction,
            formation_effect_slug: "defense",
            base_latency_ms: 1350,
            latency_jitter_ms: 550,
            opens_hints: agent_idx.is_multiple_of(3),
            initial_quiz_mistake_bps: 500,
        },
        NewbieGuidePersonaKind::SpeedController => GuidePersonaProfile {
            kind,
            persona_tag: "speed_controller",
            display_zh: "极速封系",
            class_id: ClassId::Lingxu,
            class_slug: "lingxu",
            life_profession: "artifact_craft",
            life_recipe_id: "artifact_craft_standard",
            enlightenment_school: "qingfeng",
            formation_preset: "wind_flank",
            formation_effect: PartyEffectKind::Speed,
            formation_effect_slug: "speed",
            base_latency_ms: 820,
            latency_jitter_ms: 410,
            opens_hints: false,
            initial_quiz_mistake_bps: 1000,
        },
        NewbieGuidePersonaKind::BalancedCasual => GuidePersonaProfile {
            kind,
            persona_tag: "balanced_casual",
            display_zh: "均衡平民",
            class_id: ClassId::Xuanlei,
            class_slug: "xuanlei",
            life_profession: "beast_taming",
            life_recipe_id: "beast_taming_pill_standard",
            enlightenment_school: "xuanbing",
            formation_preset: "balanced_star",
            formation_effect: PartyEffectKind::Vitality,
            formation_effect_slug: "vitality",
            base_latency_ms: 1680,
            latency_jitter_ms: 720,
            opens_hints: agent_idx.is_multiple_of(2),
            initial_quiz_mistake_bps: 1500,
        },
        NewbieGuidePersonaKind::VeteranTryhard => {
            let (class_id, class_slug) = FOUR_CLASSES[agent_idx % FOUR_CLASSES.len()];
            let (life_profession, life_recipe_id) =
                FOUR_LIFE_TRACKS[(agent_idx + 1) % FOUR_LIFE_TRACKS.len()];
            GuidePersonaProfile {
                kind,
                persona_tag: "veteran_tryhard",
                display_zh: "高玩老手",
                class_id,
                class_slug,
                life_profession,
                life_recipe_id,
                enlightenment_school: FOUR_SCHOOLS[agent_idx % FOUR_SCHOOLS.len()],
                formation_preset: "spearhead_rush",
                formation_effect: PartyEffectKind::Speed,
                formation_effect_slug: "speed",
                base_latency_ms: 520,
                latency_jitter_ms: 210,
                opens_hints: false,
                initial_quiz_mistake_bps: 0,
            }
        }
        NewbieGuidePersonaKind::CuriousNewbie => {
            let (class_id, class_slug) = FOUR_CLASSES[(agent_idx + 2) % FOUR_CLASSES.len()];
            let (life_profession, life_recipe_id) =
                FOUR_LIFE_TRACKS[(agent_idx + 3) % FOUR_LIFE_TRACKS.len()];
            GuidePersonaProfile {
                kind,
                persona_tag: "curious_newbie",
                display_zh: "萌新摸索",
                class_id,
                class_slug,
                life_profession,
                life_recipe_id,
                enlightenment_school: FOUR_SCHOOLS[(agent_idx + 2) % FOUR_SCHOOLS.len()],
                formation_preset: "balanced_star",
                formation_effect: PartyEffectKind::DamageReduction,
                formation_effect_slug: "defense",
                base_latency_ms: 2250,
                latency_jitter_ms: 1100,
                opens_hints: true,
                initial_quiz_mistake_bps: 4000,
            }
        }
    }
}

/// Deterministic organic decision latency (`>= 450ms`, never triggers `< 300ms` blind-skip flag).
pub fn deterministic_step_latency_ms(
    profile: &GuidePersonaProfile,
    agent_idx: usize,
    step_ordinal: usize,
) -> u64 {
    let mix = ((agent_idx as u64 + 1).wrapping_mul(2654435761)
        ^ (step_ordinal as u64 + 7).wrapping_mul(40503))
        % profile.latency_jitter_ms.max(1);
    (profile.base_latency_ms + mix).max(450)
}

/// Deterministic check whether this persona makes an initial learning wrong guess on a quiz.
pub fn should_make_initial_quiz_mistake(
    profile: &GuidePersonaProfile,
    agent_idx: usize,
    quiz_ordinal: usize,
) -> bool {
    if profile.initial_quiz_mistake_bps == 0 {
        return false;
    }
    let roll = (((agent_idx as u64 + 3) * 131 + (quiz_ordinal as u64 + 1) * 977) % 10_000) as u16;
    roll < profile.initial_quiz_mistake_bps
}
