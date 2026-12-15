//! Party departure, kick, leader transfer, disband, Away/Return ("暂离/归队") & disconnect failover.

use shared_proto::{GameErrorCode, PartyMemberStatus};

use crate::world::WorldManager;

use super::{PartyManager, PartyRecord, ReturnToPartyOutcome};

/// Result of membership mutations indicating which party (if still alive) and which removed
/// character IDs need world badge & snapshot refreshes.
#[derive(Debug, Clone)]
pub struct PartyMutationResult {
    pub party_id: Option<u64>,
    pub affected_char_ids: Vec<u64>,
    pub cleared_char_ids: Vec<u64>,
    pub flag_updates: Vec<(u64, Option<u64>, bool, Option<u8>)>,
    pub notice: Option<String>,
}

impl PartyManager {
    pub fn leave_party(
        &self,
        world: &WorldManager,
        char_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if world.get_entity(char_id).is_some_and(|(_, e)| e.in_battle) {
            return Err(GameErrorCode::PartyLockedInBattle);
        }
        party.slots.retain(|s| s.char_id != char_id);
        let is_empty = !super::npc_companion::party_has_any_human(party);
        if is_empty {
            st.parties.remove(&pid);
            st.char_to_party.remove(&char_id);
            return Ok(PartyMutationResult {
                party_id: None,
                affected_char_ids: vec![],
                cleared_char_ids: vec![char_id],
                flag_updates: vec![(char_id, None, false, None)],
                notice: None,
            });
        }

        if party.leader_char_id == char_id {
            Self::promote_next_leader(party, world);
        }
        let mut flags = party.flag_updates();
        flags.push((char_id, None, false, None));
        let affected = party.all_char_ids();
        st.char_to_party.remove(&char_id);
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: affected,
            cleared_char_ids: vec![char_id],
            flag_updates: flags,
            notice: Some("有队员离开了队伍".into()),
        })
    }

    pub fn kick_member(
        &self,
        world: &WorldManager,
        leader_char_id: u64,
        target_char_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        if leader_char_id == target_char_id {
            return Err(GameErrorCode::InvalidTarget);
        }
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
        party.slots.retain(|s| s.char_id != target_char_id);
        if party.slots.len() == before {
            return Err(GameErrorCode::InvalidTarget);
        }
        let mut flags = party.flag_updates();
        flags.push((target_char_id, None, false, None));
        let affected = party.all_char_ids();
        st.char_to_party.remove(&target_char_id);
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: affected,
            cleared_char_ids: vec![target_char_id],
            flag_updates: flags,
            notice: Some("队长移出了一名成员".into()),
        })
    }

    pub fn transfer_leader(
        &self,
        world: &WorldManager,
        leader_char_id: u64,
        target_char_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        if leader_char_id == target_char_id {
            return Err(GameErrorCode::InvalidTarget);
        }
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&leader_char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id != leader_char_id {
            return Err(GameErrorCode::NotPartyLeader);
        }
        let Some(target_idx) = party.slot_index(target_char_id) else {
            return Err(GameErrorCode::InvalidTarget);
        };
        if party.slots[target_idx].npc_id.is_some() || party.slots[target_idx].status == PartyMemberStatus::Offline {
            return Err(GameErrorCode::InvalidTarget);
        }
        let old_idx = party.slot_index(leader_char_id);
        party.leader_char_id = target_char_id;
        party.slots[target_idx].status = PartyMemberStatus::Leader;
        if let Some(oi) = old_idx {
            let same_map = match (
                world.get_entity(target_char_id),
                world.get_entity(leader_char_id),
            ) {
                (Some((m1, _)), Some((m2, _))) => m1 == m2,
                _ => false,
            };
            party.slots[oi].status = if same_map {
                PartyMemberStatus::Following
            } else {
                PartyMemberStatus::Away
            };
        }
        party.leader_trail.clear();
        if let Some((_, ent)) = world.get_entity(target_char_id) {
            party.leader_trail.push_front((ent.pos_x, ent.pos_y));
        }
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some("队长职位已移交".into()),
        })
    }

    pub fn disband_party(
        &self,
        world: &WorldManager,
        leader_char_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&leader_char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id != leader_char_id {
            return Err(GameErrorCode::NotPartyLeader);
        }
        if party.any_active_member_in_battle(world) {
            return Err(GameErrorCode::PartyLockedInBattle);
        }
        let removed_party = st.parties.remove(&pid).unwrap();
        let all_ids = removed_party.all_char_ids();
        for &cid in &all_ids {
            st.char_to_party.remove(&cid);
        }
        let flags = all_ids.iter().map(|&cid| (cid, None, false, None)).collect();
        Ok(PartyMutationResult {
            party_id: None,
            affected_char_ids: vec![],
            cleared_char_ids: all_ids,
            flag_updates: flags,
            notice: Some("队伍已解散".into()),
        })
    }

    /// Member steps away ("暂离"): retains party slot & formation slot, stops following leader.
    pub fn set_away(
        &self,
        world: &WorldManager,
        char_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id == char_id {
            return Err(GameErrorCode::InvalidTarget);
        }
        if world.get_entity(char_id).is_some_and(|(_, e)| e.in_battle) {
            return Err(GameErrorCode::PartyLockedInBattle);
        }
        if let Some(slot) = party.slots.iter_mut().find(|s| s.char_id == char_id) {
            slot.status = PartyMemberStatus::Away;
        }
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some("已进入暂离状态，可自由移动与交易".into()),
        })
    }

    /// Member returns to party ("归队"): restores `Following` and returns target map/coords.
    pub fn return_to_party(
        &self,
        world: &WorldManager,
        char_id: u64,
    ) -> Result<(ReturnToPartyOutcome, PartyMutationResult), GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id == char_id {
            return Err(GameErrorCode::InvalidTarget);
        }
        if world.get_entity(char_id).is_some_and(|(_, e)| e.in_battle) {
            return Err(GameErrorCode::PartyLockedInBattle);
        }
        let Some((leader_map, leader_ent)) = world.get_entity(party.leader_char_id) else {
            return Err(GameErrorCode::PartyCrossMapBlocked);
        };
        let member_map = world.get_entity(char_id).map(|(m, _)| m);
        let tail_pos = party
            .leader_trail
            .back()
            .copied()
            .unwrap_or((leader_ent.pos_x, leader_ent.pos_y));
        if let Some(slot) = party.slots.iter_mut().find(|s| s.char_id == char_id) {
            slot.status = PartyMemberStatus::Following;
        }
        let outcome = if member_map.as_deref() == Some(leader_map.as_str()) {
            ReturnToPartyOutcome::SameMap {
                party_id: pid,
                map_id: leader_map,
                target_pos: tail_pos,
            }
        } else {
            ReturnToPartyOutcome::CrossMap {
                party_id: pid,
                target_map_id: leader_map,
                target_pos: tail_pos,
            }
        };
        let mutation = PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some("队员已归队并恢复跟随".into()),
        };
        Ok((outcome, mutation))
    }

    /// Handle player disconnect: mark `Offline` and immediately hand leadership to next online
    /// `Following` (or `Away`) member so the party never stalls.
    pub fn on_player_disconnect(
        &self,
        world: &WorldManager,
        char_id: u64,
    ) -> Option<PartyMutationResult> {
        let mut st = self.inner.lock().unwrap();
        let pid = *st.char_to_party.get(&char_id)?;
        let party = st.parties.get_mut(&pid)?;
        if let Some(slot) = party.slots.iter_mut().find(|s| s.char_id == char_id) {
            slot.status = PartyMemberStatus::Offline;
        }
        let any_online = party
            .slots
            .iter()
            .any(|s| s.status != PartyMemberStatus::Offline);
        if !any_online {
            // Preserve the party across reconnect grace windows (and single-shot CLI invocations)
            // instead of silently destroying the party when all members are briefly detached.
            return None;
        }
        if party.leader_char_id == char_id {
            Self::promote_next_leader(party, world);
        }
        Some(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some("队员离线，队长已顺位移交".into()),
        })
    }

    /// Restore an `Offline` party member upon `Login` / `ResumeSession`.
    pub fn on_player_reconnect(&self, char_id: u64) {
        let mut st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&char_id) else {
            return;
        };
        let Some(party) = st.parties.get_mut(&pid) else {
            return;
        };
        if let Some(slot) = party.slots.iter_mut().find(|s| s.char_id == char_id) {
            if slot.status == PartyMemberStatus::Offline {
                slot.status = if party.leader_char_id == char_id {
                    PartyMemberStatus::Leader
                } else {
                    PartyMemberStatus::Following
                };
            }
        }
    }


    fn promote_next_leader(party: &mut PartyRecord, world: &WorldManager) {
        let next_idx = party
            .slots
            .iter()
            .position(|s| s.npc_id.is_none() && s.status == PartyMemberStatus::Following)
            .or_else(|| {
                party
                    .slots
                    .iter()
                    .position(|s| s.status == PartyMemberStatus::Away)
            })
            .or_else(|| {
                party
                    .slots
                    .iter()
                    .position(|s| s.status != PartyMemberStatus::Offline)
            });
        if let Some(idx) = next_idx {
            let new_leader = party.slots[idx].char_id;
            party.leader_char_id = new_leader;
            party.slots[idx].status = PartyMemberStatus::Leader;
            party.leader_trail.clear();
            if let Some((_, ent)) = world.get_entity(new_leader) {
                party.leader_trail.push_front((ent.pos_x, ent.pos_y));
            }
        }
    }
}
