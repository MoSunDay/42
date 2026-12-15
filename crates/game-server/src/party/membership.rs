//! Party creation, settings, invitations & join application approval (1..=5 members).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;

use game_core::{default_formation_slots, next_available_formation_pos, FormationSlotConfig};
use game_data::{GameData, PartyEffectKind};
use shared_proto::{
    GameErrorCode, PartyApplicationView, PartyGoalTag, PartyInviteView, PartyMemberStatus,
};

use crate::db::{now_unix_ms, Database};
use crate::world::WorldManager;

use super::formation_ops::load_leader_preset;
use super::lifecycle::PartyMutationResult;
use super::{PartyManager, PartyRecord, PartySlot};

impl PartyManager {
    pub fn create_party(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        goal_tag: PartyGoalTag,
        auto_approve: bool,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let saved_slots = load_leader_preset(db, data, leader_char_id);
        let default_slots = default_formation_slots(data, 5);
        let leader_slot_cfg = saved_slots
            .first()
            .or_else(|| default_slots.first())
            .copied()
            .unwrap_or_default();
        let initial_pos = world
            .get_entity(leader_char_id)
            .map(|(_, e)| (e.pos_x, e.pos_y))
            .unwrap_or((10, 10));

        let mut st = self.inner.lock().unwrap();
        if st.char_to_party.contains_key(&leader_char_id) {
            return Err(GameErrorCode::AlreadyInParty);
        }
        let party_id = self.next_party_id.fetch_add(1, Ordering::Relaxed);
        let mut trail = VecDeque::with_capacity(data.party_formation.trail_capacity as usize);
        trail.push_front(initial_pos);

        let record = PartyRecord {
            party_id,
            leader_char_id,
            goal_tag,
            auto_approve,
            slots: vec![PartySlot {
                char_id: leader_char_id,
            npc_id: None,
                status: PartyMemberStatus::Leader,
                formation_pos: leader_slot_cfg.pos,
                effect: leader_slot_cfg.effect,
            }],
            leader_trail: trail,
            pending_invites: HashMap::new(),
            pending_applications: Vec::new(),
        };
        let flags = record.flag_updates();
        st.parties.insert(party_id, record);
        st.char_to_party.insert(leader_char_id, party_id);

        Ok(PartyMutationResult {
            party_id: Some(party_id),
            affected_char_ids: vec![leader_char_id],
            cleared_char_ids: vec![],
            flag_updates: flags,
            notice: Some("队伍已创建（默认均衡，可自由调整布阵与效果）".into()),
        })
    }

    pub fn update_settings(
        &self,
        leader_char_id: u64,
        goal_tag: PartyGoalTag,
        auto_approve: bool,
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
        party.goal_tag = goal_tag;
        party.auto_approve = auto_approve;
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: vec![],
            notice: None,
        })
    }

    pub fn invite_member(
        &self,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        target_char_id: u64,
    ) -> Result<PartyInviteView, GameErrorCode> {
        if leader_char_id == target_char_id {
            return Err(GameErrorCode::InvalidTarget);
        }
        let leader_name = world
            .get_entity(leader_char_id)
            .map(|(_, e)| e.name)
            .unwrap_or_else(|| format!("队长#{leader_char_id}"));
        if world.get_entity(target_char_id).is_none() {
            return Err(GameErrorCode::CharacterNotFound);
        }
        let mut st = self.inner.lock().unwrap();
        if st.char_to_party.contains_key(&target_char_id) {
            return Err(GameErrorCode::AlreadyInParty);
        }
        let &pid = st
            .char_to_party
            .get(&leader_char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id != leader_char_id {
            return Err(GameErrorCode::NotPartyLeader);
        }
        if party.slots.len() >= data.party_formation.max_party_size as usize {
            return Err(GameErrorCode::PartyFull);
        }
        party.pending_invites.insert(target_char_id, now_unix_ms());
        Ok(PartyInviteView {
            party_id: pid,
            leader_char_id,
            leader_name,
            goal_tag: party.goal_tag,
            member_count: party.slots.len() as u8,
            max_size: data.party_formation.max_party_size,
        })
    }

    pub fn respond_invite(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        char_id: u64,
        party_id: u64,
        accept: bool,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        if accept && st.char_to_party.contains_key(&char_id) {
            return Err(GameErrorCode::AlreadyInParty);
        }
        let party = st
            .parties
            .get_mut(&party_id)
            .ok_or(GameErrorCode::PartyNotFound)?;
        if party.pending_invites.remove(&char_id).is_none() {
            return Err(GameErrorCode::PartyInviteNotFound);
        }
        if !accept {
            return Ok(PartyMutationResult {
                party_id: Some(party_id),
                affected_char_ids: vec![party.leader_char_id],
                cleared_char_ids: vec![],
                flag_updates: vec![],
                notice: Some("对方拒绝了组队邀请".into()),
            });
        }
        let leader_id = party.leader_char_id;
        let saved = load_leader_preset(db, data, leader_id);
        let res = Self::insert_member_locked(party, &saved, data, world, char_id)?;
        st.char_to_party.insert(char_id, party_id);
        Ok(res)
    }

    pub fn apply_to_party(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        applicant_char_id: u64,
        party_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let (_, applicant_ent) = world
            .get_entity(applicant_char_id)
            .ok_or(GameErrorCode::CharacterNotFound)?;
        let mut st = self.inner.lock().unwrap();
        if st.char_to_party.contains_key(&applicant_char_id) {
            return Err(GameErrorCode::AlreadyInParty);
        }
        let party = st
            .parties
            .get_mut(&party_id)
            .ok_or(GameErrorCode::PartyNotFound)?;
        if party.slots.len() >= data.party_formation.max_party_size as usize {
            return Err(GameErrorCode::PartyFull);
        }
        if party.auto_approve && !party.any_active_member_in_battle(world) {
            let leader_id = party.leader_char_id;
            let saved = load_leader_preset(db, data, leader_id);
            let res = Self::insert_member_locked(party, &saved, data, world, applicant_char_id)?;
            st.char_to_party.insert(applicant_char_id, party_id);
            return Ok(res);
        }
        if !party
            .pending_applications
            .iter()
            .any(|a| a.char_id == applicant_char_id)
        {
            party.pending_applications.push(PartyApplicationView {
                char_id: applicant_char_id,
                name: applicant_ent.name,
                class_id: applicant_ent.class_id,
                guild_name: applicant_ent.guild_name,
                requested_at_ms: now_unix_ms(),
            });
        }
        Ok(PartyMutationResult {
            party_id: Some(party_id),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: vec![],
            notice: Some("收到新的入队申请".into()),
        })
    }

    pub fn approve_application(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        applicant_char_id: u64,
        accept: bool,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let mut st = self.inner.lock().unwrap();
        let &pid = st
            .char_to_party
            .get(&leader_char_id)
            .ok_or(GameErrorCode::NotInParty)?;
        if accept && st.char_to_party.contains_key(&applicant_char_id) {
            if let Some(p) = st.parties.get_mut(&pid) {
                p.pending_applications
                    .retain(|a| a.char_id != applicant_char_id);
            }
            return Err(GameErrorCode::AlreadyInParty);
        }
        let party = st.parties.get_mut(&pid).ok_or(GameErrorCode::PartyNotFound)?;
        if party.leader_char_id != leader_char_id {
            return Err(GameErrorCode::NotPartyLeader);
        }
        let before = party.pending_applications.len();
        party
            .pending_applications
            .retain(|a| a.char_id != applicant_char_id);
        if party.pending_applications.len() == before {
            return Err(GameErrorCode::PartyInviteNotFound);
        }
        if !accept {
            return Ok(PartyMutationResult {
                party_id: Some(pid),
                affected_char_ids: party.all_char_ids(),
                cleared_char_ids: vec![],
                flag_updates: vec![],
                notice: None,
            });
        }
        let saved = load_leader_preset(db, data, leader_char_id);
        let res = Self::insert_member_locked(party, &saved, data, world, applicant_char_id)?;
        st.char_to_party.insert(applicant_char_id, pid);
        Ok(res)
    }


    fn insert_member_locked(
        party: &mut PartyRecord,
        saved_slots: &[FormationSlotConfig],
        data: &GameData,
        world: &WorldManager,
        char_id: u64,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        if party.slots.len() >= data.party_formation.max_party_size as usize {
            return Err(GameErrorCode::PartyFull);
        }
        let occupied = party.occupied_positions();
        let next_idx = party.slots.len();
        let preferred_cfg = saved_slots.get(next_idx).copied();
        let formation_pos = match preferred_cfg {
            Some(cfg)
                if !occupied.contains(&cfg.pos)
                    && game_core::is_valid_formation_pos(&data.party_formation, cfg.pos) =>
            {
                cfg.pos
            }
            _ => next_available_formation_pos(data, &occupied).map_err(|e| e.error_code())?,
        };
        let effect = preferred_cfg
            .map(|c| c.effect)
            .unwrap_or(PartyEffectKind::Balanced);

        let same_map = match (
            world.get_entity(party.leader_char_id),
            world.get_entity(char_id),
        ) {
            (Some((m1, _)), Some((m2, _))) => m1 == m2,
            _ => false,
        };
        let status = if same_map {
            PartyMemberStatus::Following
        } else {
            PartyMemberStatus::Away
        };
        party.slots.push(PartySlot {
            char_id,
            npc_id: None,
            status,
            formation_pos,
            effect,
        });
        Ok(PartyMutationResult {
            party_id: Some(party.party_id),
            affected_char_ids: party.all_char_ids(),
            cleared_char_ids: vec![],
            flag_updates: party.flag_updates(),
            notice: Some("新成员加入了队伍".into()),
        })
    }

}
