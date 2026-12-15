//! Authoritative 5-member Party Manager (`PartyManager`):
//! - 1..=5 member lifecycle (create/invite/apply/approve/leave/kick/transfer/disband)
//! - Classic turn-based MMO "暂离 (Away) / 归队 (Return)" with cross-map catch-up
//! - Bounded leader movement trail (`leader_trail`) for 5-member snake follow
//! - Free `5×3` hero formation placement + independent 5-effect selection + SQLite preset persistence

mod formation_ops;
mod lifecycle;
mod membership;
mod npc_companion;

pub use npc_companion::{is_npc_party_char_id, synthetic_npc_char_id, NPC_PARTY_CHAR_ID_BASE};

pub use lifecycle::PartyMutationResult;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;

use game_data::{FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    PartyApplicationView, PartyGoalTag, PartyMemberStatus, PartyMemberView, PartySnapshot,
    PartySummaryView,
};

use crate::db::Database;
use crate::world::WorldManager;

/// One member slot inside a live 1..=5 player party.
#[derive(Debug, Clone)]
pub(super) struct PartySlot {
    pub char_id: u64,
    pub npc_id: Option<String>,
    pub status: PartyMemberStatus,
    pub formation_pos: FormationPos,
    pub effect: PartyEffectKind,
}

/// Live in-memory authoritative party record.
#[derive(Debug, Clone)]
pub(super) struct PartyRecord {
    pub party_id: u64,
    pub leader_char_id: u64,
    pub goal_tag: PartyGoalTag,
    pub auto_approve: bool,
    pub slots: Vec<PartySlot>,
    /// Recent leader coordinates `[newest, ..., oldest]` for snake-trail follower positioning.
    pub leader_trail: VecDeque<(u16, u16)>,
    /// `invited_char_id -> invited_at_ms`
    pub pending_invites: HashMap<u64, i64>,
    pub pending_applications: Vec<PartyApplicationView>,
}

impl PartyRecord {
    pub(super) fn slot_index(&self, char_id: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.char_id == char_id)
    }

    pub(super) fn occupied_positions(&self) -> Vec<FormationPos> {
        self.slots.iter().map(|s| s.formation_pos).collect()
    }

    pub(super) fn following_char_ids(&self) -> Vec<u64> {
        self.slots
            .iter()
            .filter(|s| s.npc_id.is_none() && s.char_id != self.leader_char_id && s.status == PartyMemberStatus::Following)
            .map(|s| s.char_id)
            .collect()
    }

    pub(super) fn all_char_ids(&self) -> Vec<u64> {
        self.slots.iter().filter(|s| s.npc_id.is_none()).map(|s| s.char_id).collect()
    }

    pub(super) fn flag_updates(&self) -> Vec<(u64, Option<u64>, bool, Option<u8>)> {
        let mut follow_rank = 1u8;
        self.slots
            .iter()
            .filter(|s| s.npc_id.is_none())
            .map(|s| {
                if s.char_id == self.leader_char_id {
                    (s.char_id, Some(self.party_id), true, Some(0))
                } else if s.status == PartyMemberStatus::Following {
                    let idx = follow_rank;
                    follow_rank = follow_rank.saturating_add(1);
                    (s.char_id, Some(self.party_id), false, Some(idx))
                } else {
                    (s.char_id, Some(self.party_id), false, None)
                }
            })
            .collect()
    }

    pub(super) fn any_active_member_in_battle(&self, world: &WorldManager) -> bool {
        self.slots.iter().any(|s| {
            s.npc_id.is_none() && matches!(s.status, PartyMemberStatus::Leader | PartyMemberStatus::Following)
                && world
                    .get_entity(s.char_id)
                    .is_some_and(|(_, ent)| ent.in_battle)
        })
    }
}

#[derive(Default)]
pub(super) struct PartyStore {
    pub parties: HashMap<u64, PartyRecord>,
    pub char_to_party: HashMap<u64, u64>,
}

/// Outcome returned when a member executes `PartyCommand::ReturnToParty`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReturnToPartyOutcome {
    SameMap {
        party_id: u64,
        map_id: String,
        target_pos: (u16, u16),
    },
    CrossMap {
        party_id: u64,
        target_map_id: String,
        target_pos: (u16, u16),
    },
}

/// One active battle-ready party member with their custom formation coordinate and 5-effect choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyCombatantSpec {
    pub char_id: u64,
    pub npc_id: Option<String>,
    pub formation_pos: FormationPos,
    pub effect: PartyEffectKind,
}

impl PartyCombatantSpec {
    pub fn human(char_id: u64, formation_pos: FormationPos, effect: PartyEffectKind) -> Self {
        Self { char_id, npc_id: None, formation_pos, effect }
    }
}

/// Thread-safe authoritative 5-member party coordinator.
pub struct PartyManager {
    pub(super) next_party_id: AtomicU64,
    pub(super) inner: Mutex<PartyStore>,
}

impl Default for PartyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PartyManager {
    pub fn new() -> Self {
        Self {
            next_party_id: AtomicU64::new(1),
            inner: Mutex::new(PartyStore::default()),
        }
    }

    pub fn active_party_count(&self) -> usize {
        self.inner.lock().unwrap().parties.len()
    }

    pub fn get_party_id(&self, char_id: u64) -> Option<u64> {
        self.inner.lock().unwrap().char_to_party.get(&char_id).copied()
    }

    /// Returns `true` iff `char_id` is currently a non-leader member in `Following` status
    /// (therefore blocked from issuing independent `MoveTo` or `EnterMap`).
    pub fn is_active_follower(&self, char_id: u64) -> bool {
        let st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&char_id) else {
            return false;
        };
        st.parties.get(&pid).is_some_and(|p| {
            p.leader_char_id != char_id
                && p.slots
                    .iter()
                    .any(|s| s.char_id == char_id && s.status == PartyMemberStatus::Following)
        })
    }

    /// Returns `true` iff `char_id` is the leader of an active party.
    pub fn is_leader(&self, char_id: u64) -> bool {
        let st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&char_id) else {
            return false;
        };
        st.parties
            .get(&pid)
            .is_some_and(|p| p.leader_char_id == char_id)
    }

    /// Fetch the leader + all `Following` members (with custom `formation_pos` & `effect`)
    /// if `char_id` is currently in an active party in `Leader` or `Following` status.
    pub fn following_combatants_for(&self, char_id: u64) -> Option<Vec<PartyCombatantSpec>> {
        let st = self.inner.lock().unwrap();
        let &pid = st.char_to_party.get(&char_id)?;
        let party = st.parties.get(&pid)?;
        let self_slot = party.slots.iter().find(|s| s.char_id == char_id)?;
        if !matches!(
            self_slot.status,
            PartyMemberStatus::Leader | PartyMemberStatus::Following
        ) {
            return None;
        }
        let mut out: Vec<PartyCombatantSpec> = party
            .slots
            .iter()
            .filter(|s| {
                matches!(
                    s.status,
                    PartyMemberStatus::Leader | PartyMemberStatus::Following
                )
            })
            .map(|s| PartyCombatantSpec {
                char_id: s.char_id,
                npc_id: s.npc_id.clone(),
                formation_pos: s.formation_pos,
                effect: s.effect,
            })
            .collect();
        // Ensure leader is always slot 0 for clean battlefield ordering
        if let Some(lpos) = out.iter().position(|c| c.char_id == party.leader_char_id) {
            if lpos != 0 {
                let leader = out.remove(lpos);
                out.insert(0, leader);
            }
        }
        Some(out)
    }

    /// Return current world `EntitySummary` party badge fields for `char_id`.
    pub fn following_human_combatants_for(&self, char_id: u64) -> Option<Vec<PartyCombatantSpec>> {
        self.following_combatants_for(char_id)
            .map(|list| list.into_iter().filter(|s| s.npc_id.is_none()).collect())
    }

    pub fn entity_party_fields(&self, char_id: u64) -> (Option<u64>, bool, Option<u8>) {
        let st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&char_id) else {
            return (None, false, None);
        };
        let Some(party) = st.parties.get(&pid) else {
            return (None, false, None);
        };
        for (cid, p, is_l, fidx) in party.flag_updates() {
            if cid == char_id {
                return (p, is_l, fidx);
            }
        }
        (None, false, None)
    }

    /// Return all `char_id`s belonging to `party_id`.
    pub fn member_char_ids(&self, party_id: u64) -> Vec<u64> {
        let st = self.inner.lock().unwrap();
        st.parties
            .get(&party_id)
            .map(PartyRecord::all_char_ids)
            .unwrap_or_default()
    }

    /// Return `Following` non-leader `char_id`s for a leader's party.
    pub fn active_followers_of_leader(&self, leader_char_id: u64) -> Option<(u64, Vec<u64>)> {
        let st = self.inner.lock().unwrap();
        let &pid = st.char_to_party.get(&leader_char_id)?;
        let party = st.parties.get(&pid)?;
        if party.leader_char_id != leader_char_id {
            return None;
        }
        Some((pid, party.following_char_ids()))
    }

    /// Build a live `PartySnapshot` hydrated with current world/DB metadata.
    pub fn snapshot_for_party(
        &self,
        party_id: u64,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
    ) -> Option<PartySnapshot> {
        let record = {
            let st = self.inner.lock().unwrap();
            st.parties.get(&party_id)?.clone()
        };
        let in_battle = record.any_active_member_in_battle(world);
        let leader_day = crate::daily::server_reset_day_from_unix_ms(crate::db::now_unix_ms());
        let leader_snap = crate::auth::AuthCharService::build_char_snapshot_at_day(
            db, data, record.leader_char_id, leader_day,
        ).ok();
        let leader_aligned_label = leader_snap
            .as_ref()
            .map(|cs| xianbond::align_npc_rating_to_player(data, cs).rating_label)
            .unwrap_or_else(|| "戊".to_string());
        let leader_loc = world
            .get_entity(record.leader_char_id)
            .map(|(m, e)| (m, e.pos_x, e.pos_y))
            .unwrap_or_else(|| ("M01".into(), 23, 18));

        let mut members = Vec::with_capacity(record.slots.len());
        for (idx, slot) in record.slots.iter().enumerate() {
            if let Some(npc_id) = slot.npc_id.as_deref() {
                if let Some(npc) = data.npc(npc_id) {
                    let bond = db.get_npc_bond(record.leader_char_id, npc_id).unwrap_or_default();
                    let hero_app = xianbond::npc_hero_appearance(&npc.fixed_appearance);
                    members.push(PartyMemberView {
                        char_id: slot.char_id,
                        slot_idx: idx as u8,
                        name: npc.name.clone(),
                        class_id: npc.class_id,
                        hero_asset_id: shared_proto::base_hero_asset_for_gender(hero_app.gender).to_string(),
                        guild_id: None,
                        guild_name: Some(npc.title.clone()),
                        map_id: leader_loc.0.clone(),
                        pos_x: leader_loc.1,
                        pos_y: leader_loc.2,
                        status: slot.status,
                        formation_pos: slot.formation_pos,
                        effect: slot.effect,
                        in_battle,
                        is_npc: true,
                        npc_id: Some(npc.id.clone()),
                        rating_label: leader_aligned_label.clone(),
                        pet_name: Some(npc.fixed_pet.pet_name.clone()),
                        pet_archetype_id: Some(npc.fixed_pet.archetype_id.clone()),
                        affinity: bond.affinity,
                    });
                }
                continue;
            }
            let (map_id, ent) = match world.get_entity(slot.char_id) {
                Some((mid, e)) => (mid, e),
                None => {
                    let Ok(e) = WorldManager::load_entity_summary(db, data, slot.char_id) else {
                        continue;
                    };
                    let mid = db
                        .get_character(slot.char_id as i64)
                        .ok()
                        .flatten()
                        .map(|c| c.map_id)
                        .unwrap_or_else(|| "M01".into());
                    (mid, e)
                }
            };
            members.push(PartyMemberView {
                char_id: slot.char_id,
                slot_idx: idx as u8,
                name: ent.name,
                class_id: ent.class_id,
                hero_asset_id: ent.hero_asset_id,
                guild_id: ent.guild_id,
                guild_name: ent.guild_name,
                map_id,
                pos_x: ent.pos_x,
                pos_y: ent.pos_y,
                status: slot.status,
                formation_pos: slot.formation_pos,
                effect: slot.effect,
                in_battle: ent.in_battle,
                is_npc: false,
                npc_id: None,
                rating_label: String::new(),
                pet_name: None,
                pet_archetype_id: None,
                affinity: 0,
            });
        }
        Some(PartySnapshot {
            party_id: record.party_id,
            leader_char_id: record.leader_char_id,
            goal_tag: record.goal_tag,
            auto_approve: record.auto_approve,
            in_battle,
            members,
            pending_applications: record.pending_applications,
        })
    }

    /// List open parties (sorted by same-map first, then party_id).
    pub fn list_nearby_parties(
        &self,
        caller_map_id: Option<&str>,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
    ) -> Vec<PartySummaryView> {
        let records: Vec<PartyRecord> = {
            let st = self.inner.lock().unwrap();
            st.parties.values().cloned().collect()
        };
        let max_size = data.party_formation.max_party_size;
        let mut out = Vec::new();
        for p in records {
            let (map_id, leader_ent) = match world.get_entity(p.leader_char_id) {
                Some(pair) => pair,
                None => {
                    let Ok(e) = WorldManager::load_entity_summary(db, data, p.leader_char_id) else {
                        continue;
                    };
                    let mid = db
                        .get_character(p.leader_char_id as i64)
                        .ok()
                        .flatten()
                        .map(|c| c.map_id)
                        .unwrap_or_else(|| "M01".into());
                    (mid, e)
                }
            };
            out.push(PartySummaryView {
                party_id: p.party_id,
                leader_char_id: p.leader_char_id,
                leader_name: leader_ent.name,
                leader_class: leader_ent.class_id,
                map_id,
                goal_tag: p.goal_tag,
                auto_approve: p.auto_approve,
                member_count: p.slots.len() as u8,
                max_size,
                in_battle: p.any_active_member_in_battle(world),
            });
        }
        out.sort_by(|a, b| {
            let a_same = caller_map_id.is_some_and(|m| m == a.map_id);
            let b_same = caller_map_id.is_some_and(|m| m == b.map_id);
            b_same.cmp(&a_same).then_with(|| a.party_id.cmp(&b.party_id))
        });
        out
    }
}
