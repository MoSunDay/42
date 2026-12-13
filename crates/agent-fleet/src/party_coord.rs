//! Pure-functional 5-Agent Party & Free Formation Coordination Helpers for `agent-fleet`.
//!
//! Enables headless agent squads to form 5-member parties, select balanced 5-effect
//! assignments & `5×3` coordinate presets, and coordinate leader-trail movement cleanly
//! over `shared-proto` binary WebSockets.

use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use serde::{Deserialize, Serialize};
use shared_proto::{ClientMsg, PartyCommand, PartyGoalTag};

/// Immutable formation + 5-effect strategy assigned to one 5-agent squad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartySquadPlan {
    pub squad_name: String,
    pub goal_tag: PartyGoalTag,
    pub preset_id: String,
    pub member_char_ids: Vec<u64>,
    pub member_positions: Vec<FormationPos>,
    pub member_effects: Vec<PartyEffectKind>,
}

/// Pure archetype selector for 5-agent squads (supports mixed role-optimal or homogeneous 5-same builds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FleetPartyArchetype {
    /// All 5 heroes default to `Balanced` (0% / 0%).
    AllBalanced,
    /// High-risk burst: all 5 heroes on `Offense` (+15% dealt / +15% taken).
    AllOffense,
    /// Attrition wall: all 5 heroes on `DamageReduction` (-15% taken / -15% dealt).
    AllDamageReduction,
    /// Speed blitz: all 5 heroes on `Speed` (+12% SPD / -12% HP).
    AllSpeed,
    /// High-HP bruiser: all 5 heroes on `Vitality` (+12% HP / -12% SPD).
    AllVitality,
    /// Classic role-tailored mix: Lingxu=Speed, Tianjian/Xuanlei=Offense, Jishi=DamageReduction.
    ClassicMixed,
}

/// Pure function computing a validated 1..=5 member `PartySquadPlan` from character IDs & classes.
pub fn build_party_squad_plan(
    data: &GameData,
    squad_name: impl Into<String>,
    goal_tag: PartyGoalTag,
    preset_id: &str,
    members: &[(u64, ClassId)],
    archetype: FleetPartyArchetype,
) -> PartySquadPlan {
    let clamped: Vec<(u64, ClassId)> = members.iter().copied().take(5).collect();
    let member_char_ids: Vec<u64> = clamped.iter().map(|(cid, _)| *cid).collect();
    let positions = game_core::apply_preset_positions(data, preset_id, clamped.len())
        .unwrap_or_else(|_| {
            (0..clamped.len())
                .map(|i| FormationPos::default_for_slot(i as u8))
                .collect()
        });
    let effects: Vec<PartyEffectKind> = clamped
        .iter()
        .map(|(_, cls)| match archetype {
            FleetPartyArchetype::AllBalanced => PartyEffectKind::Balanced,
            FleetPartyArchetype::AllOffense => PartyEffectKind::Offense,
            FleetPartyArchetype::AllDamageReduction => PartyEffectKind::DamageReduction,
            FleetPartyArchetype::AllSpeed => PartyEffectKind::Speed,
            FleetPartyArchetype::AllVitality => PartyEffectKind::Vitality,
            FleetPartyArchetype::ClassicMixed => match cls {
                ClassId::Lingxu => PartyEffectKind::Speed,
                ClassId::Tianjian | ClassId::Xuanlei => PartyEffectKind::Offense,
                ClassId::Jishi => PartyEffectKind::DamageReduction,
            },
        })
        .collect();

    PartySquadPlan {
        squad_name: squad_name.into(),
        goal_tag,
        preset_id: preset_id.to_string(),
        member_char_ids,
        member_positions: positions,
        member_effects: effects,
    }
}

/// Pure function generating the ordered leader `ClientMsg` command sequence to create the party,
/// invite members, apply preset coordinates, and assign per-member 5-effect trade-offs.
pub fn compile_leader_setup_commands(plan: &PartySquadPlan) -> Vec<ClientMsg> {
    let mut cmds = Vec::new();
    cmds.push(ClientMsg::Party(PartyCommand::Create {
        goal_tag: plan.goal_tag,
        auto_approve: true,
    }));
    for &cid in plan.member_char_ids.iter().skip(1) {
        cmds.push(ClientMsg::Party(PartyCommand::Invite { target_char_id: cid }));
    }
    cmds
}

/// Pure function generating the post-join leader formation & 5-effect configuration messages.
pub fn compile_leader_formation_commands(plan: &PartySquadPlan) -> Vec<ClientMsg> {
    let mut cmds = Vec::new();
    cmds.push(ClientMsg::Party(PartyCommand::ApplyFormationPreset {
        preset_id: plan.preset_id.clone(),
    }));
    let all_same = plan
        .member_effects
        .first()
        .is_some_and(|first| plan.member_effects.iter().all(|e| e == first));
    if all_same {
        if let Some(&eff) = plan.member_effects.first() {
            cmds.push(ClientMsg::Party(PartyCommand::ApplyEffectToAll { effect: eff }));
        }
    } else {
        for (&cid, &eff) in plan.member_char_ids.iter().zip(plan.member_effects.iter()) {
            cmds.push(ClientMsg::Party(PartyCommand::SetMemberEffect {
                member_char_id: cid,
                effect: eff,
            }));
        }
    }
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_squad_plan_compiles_mixed_and_uniform_archetypes() {
        let data = GameData::load_embedded().unwrap();
        let roster = [
            (1, ClassId::Lingxu),
            (2, ClassId::Tianjian),
            (3, ClassId::Xuanlei),
            (4, ClassId::Jishi),
            (5, ClassId::Tianjian),
        ];

        let mixed = build_party_squad_plan(
            &data,
            "青云一队",
            PartyGoalTag::GuildWar,
            "spearhead_rush",
            &roster,
            FleetPartyArchetype::ClassicMixed,
        );
        assert_eq!(mixed.member_char_ids.len(), 5);
        assert_eq!(mixed.member_effects[0], PartyEffectKind::Speed);
        assert_eq!(mixed.member_effects[3], PartyEffectKind::DamageReduction);
        let form_cmds = compile_leader_formation_commands(&mixed);
        assert_eq!(form_cmds.len(), 6); // 1 preset + 5 individual effects

        let uniform = build_party_squad_plan(
            &data,
            "五输出莽夫队",
            PartyGoalTag::WildPvp,
            "twin_wings",
            &roster,
            FleetPartyArchetype::AllOffense,
        );
        let uni_cmds = compile_leader_formation_commands(&uniform);
        assert_eq!(uni_cmds.len(), 2); // 1 preset + 1 ApplyEffectToAll
    }
}
