//! 6-stage Xianxia NPC relationship & affinity progression + party-invite acceptance engine.

use game_data::NpcPersonality;
use serde::{Deserialize, Serialize};

pub const MAX_AFFINITY: u16 = 1_000;
pub const MIN_INVITE_AFFINITY: u16 = 50;
pub const GUARANTEED_INVITE_AFFINITY: u16 = 300;
pub const TALK_BASE_AFFINITY_GAIN: u16 = 15;
pub const PK_WIN_AFFINITY_GAIN: u16 = 35;
pub const PK_LOSS_AFFINITY_GAIN: u16 = 18;
pub const PK_DECLINE_AFFINITY_GAIN: u16 = 2;
pub const PARTY_BATTLE_WIN_AFFINITY_GAIN: u16 = 8;
pub const GIFT_AFFINITY_GAIN: u16 = 24;

/// 6-tier Xianxia relationship progression stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BondStage {
    Stranger,
    Acquaintance,
    Friendly,
    Companion,
    Confidant,
    SwornBond,
}

impl BondStage {
    pub const fn zh_label(self) -> &'static str {
        match self {
            Self::Stranger => "萍水相逢",
            Self::Acquaintance => "初识道友",
            Self::Friendly => "友善相交",
            Self::Companion => "熟稔同袍",
            Self::Confidant => "知己道侣",
            Self::SwornBond => "生死莫逆",
        }
    }

    pub const fn min_affinity(self) -> u16 {
        match self {
            Self::Stranger => 0,
            Self::Acquaintance => 50,
            Self::Friendly => 150,
            Self::Companion => 300,
            Self::Confidant => 550,
            Self::SwornBond => 800,
        }
    }

    pub const fn next_threshold(self) -> Option<u16> {
        match self {
            Self::Stranger => Some(50),
            Self::Acquaintance => Some(150),
            Self::Friendly => Some(300),
            Self::Companion => Some(550),
            Self::Confidant => Some(800),
            Self::SwornBond => None,
        }
    }
}

/// Pure classifier mapping affinity points `0..=1000` into a canonical `BondStage`.
pub const fn stage_for_affinity(affinity: u16) -> BondStage {
    if affinity >= 800 {
        BondStage::SwornBond
    } else if affinity >= 550 {
        BondStage::Confidant
    } else if affinity >= 300 {
        BondStage::Companion
    } else if affinity >= 150 {
        BondStage::Friendly
    } else if affinity >= 50 {
        BondStage::Acquaintance
    } else {
        BondStage::Stranger
    }
}

/// Pure saturating addition clamped to `0..=MAX_AFFINITY`.
pub const fn apply_affinity_delta(current: u16, delta: i16) -> u16 {
    if delta >= 0 {
        let next = (current as u32).saturating_add(delta as u32);
        if next > MAX_AFFINITY as u32 {
            MAX_AFFINITY
        } else {
            next as u16
        }
    } else {
        current.saturating_sub(delta.unsigned_abs())
    }
}

/// Compute exact party-invite acceptance probability (`0..=100`%) from affinity and personality.
///
/// - `affinity < 50`: `0%` (politely declines; player should chat/gift/spar first).
/// - `50..=149`: base `35%..=55%` (linear ramp) + personality nuance.
/// - `150..=299`: base `60%..=88%` (linear ramp) + personality nuance.
/// - `>= 300`: guaranteed `100%` acceptance!
pub const fn invite_accept_probability_pct(affinity: u16, personality: NpcPersonality) -> u8 {
    if affinity < MIN_INVITE_AFFINITY {
        return 0;
    }
    if affinity >= GUARANTEED_INVITE_AFFINITY {
        return 100;
    }
    let base: i16 = if affinity < 150 {
        35 + (((affinity - 50) as i32 * 20) / 100) as i16
    } else {
        60 + (((affinity - 150) as i32 * 28) / 150) as i16
    };
    let adjusted = base + personality.invite_bias_pct();
    if adjusted < 15 {
        15
    } else if adjusted > 98 {
        98
    } else {
        adjusted as u8
    }
}

/// Deterministic outcome of inviting a humanized NPC into the player's party.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyInviteDecision {
    pub accepted: bool,
    pub probability_pct: u8,
    pub stage: BondStage,
    pub hint_zh: String,
}

/// Pure deterministic evaluator deciding whether an NPC accepts a party invitation.
/// `roll_0_99` should be drawn from `0..100` using a deterministic seed.
pub fn evaluate_party_invite(
    affinity: u16,
    personality: NpcPersonality,
    roll_0_99: u8,
) -> PartyInviteDecision {
    let stage = stage_for_affinity(affinity);
    let probability_pct = invite_accept_probability_pct(affinity, personality);
    let accepted = probability_pct > 0 && (probability_pct == 100 || (roll_0_99 % 100) < probability_pct);
    let hint_zh = if affinity < MIN_INVITE_AFFINITY {
        format!(
            "当前关系【{}】（友好度 {}/{}），需先提升至 {}（初识道友）方可邀约同行。",
            stage.zh_label(),
            affinity,
            MIN_INVITE_AFFINITY,
            MIN_INVITE_AFFINITY
        )
    } else if accepted {
        format!(
            "关系【{}】（受邀率 {}%），道友欣然应邀入队！",
            stage.zh_label(),
            probability_pct
        )
    } else {
        format!(
            "关系【{}】（当前受邀率 {}%），道友暂时婉拒；提升至 {}（熟稔同袍）可 100% 欣然同行。",
            stage.zh_label(),
            probability_pct,
            GUARANTEED_INVITE_AFFINITY
        )
    };
    PartyInviteDecision {
        accepted,
        probability_pct,
        stage,
        hint_zh,
    }
}

/// Deterministic splitmix64 step for pure seeded rolls (`0..100`).
pub const fn deterministic_roll_100(seed: u64) -> u8 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z % 100) as u8
}
