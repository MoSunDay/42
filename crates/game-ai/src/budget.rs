//! Artifact charge economy valve & medicine resistance budget policies.

use serde::{Deserialize, Serialize};
use shared_proto::BattleContext;

/// High-level player/agent combat aggressiveness preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatProfile {
    Conservative,
    Balanced,
    GuildWarAllIn,
}

/// NPC intelligence tier across PVE activities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NpcAiTier {
    Standard,
    Elite,
    HexagramSovereign,
}

/// Artifact charge economy gate governing how aggressively AI consumes PVP charges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactBudgetPolicy {
    /// PVE contexts consume 0 charges -> cast freely whenever tactically valuable.
    PveFree,
    /// Wild PVP / Conservative -> preserve PVP charges for emergencies or confirmed lethals.
    PvpConserve,
    /// Guild War / All-In -> spend PVP charges aggressively to win territory.
    GuildWarAllIn,
}

impl ArtifactBudgetPolicy {
    pub fn for_context(context: &BattleContext, profile: CombatProfile) -> Self {
        if !context.is_pvp() {
            return Self::PveFree;
        }
        match (context, profile) {
            (_, CombatProfile::GuildWarAllIn) | (BattleContext::GuildWar { .. }, CombatProfile::Balanced) => {
                Self::GuildWarAllIn
            }
            _ => Self::PvpConserve,
        }
    }

    /// Utility penalty applied per PVP charge spent (0 in PVE!).
    pub fn charge_penalty(self, remaining_charges: u16, is_emergency_or_lethal: bool) -> f32 {
        match self {
            Self::PveFree => 0.0,
            Self::GuildWarAllIn => {
                if remaining_charges <= 1 && !is_emergency_or_lethal {
                    18.0
                } else {
                    4.0
                }
            }
            Self::PvpConserve => {
                if is_emergency_or_lethal {
                    10.0
                } else if remaining_charges <= 2 {
                    45.0
                } else {
                    28.0
                }
            }
        }
    }

    /// Minimum utility threshold before committing a charged artifact cast.
    pub const fn min_utility_threshold(self) -> f32 {
        match self {
            Self::PveFree => 20.0,
            Self::GuildWarAllIn => 32.0,
            Self::PvpConserve => 62.0,
        }
    }
}
