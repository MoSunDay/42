//! Humanized NPC companion recruitment, dismissal & synthetic slot management inside `PartyManager`.

use game_core::next_available_formation_pos;
use game_data::{FormationPos, GameData, PartyEffectKind};
use shared_proto::{GameErrorCode, PartyGoalTag, PartyMemberStatus};

use crate::db::Database;
use crate::world::WorldManager;

use super::lifecycle::PartyMutationResult;
use super::{PartyManager, PartyRecord, PartySlot};

/// Reserved high synthetic `char_id` base for recruited humanized NPC party members.
/// Never collides with SQLite AUTOINCREMENT player `char_id`s.
pub const NPC_PARTY_CHAR_ID_BASE: u64 = 9_000_000_000;

/// Pure predicate identifying synthetic party `char_id`s owned by humanized NPC companions.
pub const fn is_npc_party_char_id(char_id: u64) -> bool {
    char_id >= NPC_PARTY_CHAR_ID_BASE
}

/// Deterministic synthetic `char_id` derived from `npc_id`'s index in `GameData.npcs`.
pub fn synthetic_npc_char_id(data: &GameData, npc_id: &str) -> Option<u64> {
    data.npcs
        .npcs
        .iter()
        .position(|n| n.id == npc_id)
        .map(|idx| NPC_PARTY_CHAR_ID_BASE + (idx as u64) + 1)
}

impl PartyManager {
    /// Recruit a humanized NPC into `leader_char_id`'s party (auto-creates a party if solo).
    pub fn add_npc_companion(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        npc_id: &str,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let Some(npc_spec) = data.npc(npc_id) else {
            return Err(GameErrorCode::InvalidTarget);
        };
        let npc_cid = synthetic_npc_char_id(data, npc_id).ok_or(GameErrorCode::InvalidTarget)?;

        // Ensure caller has a party (if not in any party, auto-create one as leader)
        let party_id = match self.get_party_id(leader_char_id) {
            Some(pid) => pid,
            None => {
                let res = self.create_party(
                    db,
                    data,
                    world,
                    leader_char_id,
                    PartyGoalTag::DailyActivities,
                    false,
                )?;
                res.party_id.ok_or(GameErrorCode::PartyNotFound)?
            }
        };

        let mut st = self.inner.lock().unwrap();
        let party = st
            .parties
            .get_mut(&party_id)
            .ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id != leader_char_id {
            return Err(GameErrorCode::NotPartyLeader);
        }
        if party.any_active_member_in_battle(world) {
            return Err(GameErrorCode::PartyLockedInBattle);
        }
        if party
            .slots
            .iter()
            .any(|s| s.npc_id.as_deref() == Some(npc_id) || s.char_id == npc_cid)
        {
            return Err(GameErrorCode::AlreadyInParty);
        }
        if party.slots.len() >= data.party_formation.max_party_size as usize {
            return Err(GameErrorCode::PartyFull);
        }

        let occupied = party.occupied_positions();
        let pos = next_available_formation_pos(data, &occupied)
            .unwrap_or_else(|_| FormationPos::default_for_slot(party.slots.len() as u8));

        party.slots.push(PartySlot {
            char_id: npc_cid,
            npc_id: Some(npc_spec.id.clone()),
            status: PartyMemberStatus::Following,
            formation_pos: pos,
            effect: PartyEffectKind::Balanced,
        });

        Ok(PartyMutationResult {
            party_id: Some(party_id),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some(format!("道友【{}】已携灵兽【{}】加入队伍！", npc_spec.name, npc_spec.fixed_pet.pet_name)),
        })
    }

    /// Dismiss a recruited humanized NPC companion from `leader_char_id`'s party.
    pub fn remove_npc_companion(
        &self,
        world: &WorldManager,
        leader_char_id: u64,
        npc_id: &str,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&leader_char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id != leader_char_id {
            return Err(GameErrorCode::NotPartyLeader);
        }
        if party.any_active_member_in_battle(world) {
            return Err(GameErrorCode::PartyLockedInBattle);
        }
        let before = party.slots.len();
        party.slots.retain(|s| s.npc_id.as_deref() != Some(npc_id));
        if party.slots.len() == before {
            return Err(GameErrorCode::InvalidTarget);
        }
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some("已请离队伍中的 NPC 道友".into()),
        })
    }

    /// Return all `npc_id`s currently recruited inside `char_id`'s party.
    pub fn recruited_npc_ids_for(&self, char_id: u64) -> Vec<String> {
        let st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&char_id) else {
            return vec![];
        };
        let Some(party) = st.parties.get(&pid) else {
            return vec![];
        };
        party
            .slots
            .iter()
            .filter_map(|s| s.npc_id.clone())
            .collect()
    }
}

/// Pure helper checking whether a party still contains at least one human player.
pub(super) fn party_has_any_human(party: &PartyRecord) -> bool {
    party.slots.iter().any(|s| s.npc_id.is_none())
}
