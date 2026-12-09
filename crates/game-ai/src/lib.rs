//! Deterministic Utility AI & Team Blackboard for auto-combat and high-challenge NPCs (`wasm32` compatible).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatProfile {
    Conservative,
    Balanced,
    GuildWarAllIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NpcAiTier {
    Standard,
    Elite,
    HexagramSovereign,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_profiles_constructible() {
        assert_ne!(CombatProfile::Conservative, CombatProfile::GuildWarAllIn);
        assert_ne!(NpcAiTier::Standard, NpcAiTier::HexagramSovereign);
    }
}
