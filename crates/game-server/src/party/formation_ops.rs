//! Free `5×3` formation placement, 5-effect selection, leader snake-trail computation,
//! and SQLite leader preset persistence (`character_formation_presets`).

use game_core::{
    apply_preset_positions, default_formation_slots, move_or_swap_formation_pos,
    FormationSlotConfig,
};
use game_data::{FormationPos, GameData, PartyEffectKind};
use crate::db::{params, OptionalExtension};
use shared_proto::{GameErrorCode, PartyMemberStatus};

use crate::db::{now_unix_ms, Database};
use crate::world::WorldManager;

use super::lifecycle::PartyMutationResult;
use super::PartyManager;

/// Load a character's persisted 5-slot formation preference from SQLite (or default preset).
pub(super) fn load_leader_preset(
    db: &Database,
    data: &GameData,
    char_id: u64,
) -> Vec<FormationSlotConfig> {
    let raw: Option<String> = db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT slots_json FROM character_formation_presets WHERE char_id = ?1",
                [char_id as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(Into::into)
        })
        .ok()
        .flatten();

    if let Some(json_str) = raw {
        if let Ok(slots) = serde_json::from_str::<Vec<FormationSlotConfig>>(&json_str) {
            let positions: Vec<FormationPos> = slots.iter().map(|s| s.pos).collect();
            if !slots.is_empty()
                && game_core::validate_formation_positions(&data.party_formation, &positions).is_ok()
            {
                return slots;
            }
        }
    }
    default_formation_slots(data, data.party_formation.max_party_size as usize)
}

/// Persist the leader's current formation layout + 5-effect configuration into SQLite.
fn save_leader_preset(db: &Database, data: &GameData, char_id: u64, current: &[FormationSlotConfig]) {
    let mut full = load_leader_preset(db, data, char_id);
    let max_n = data.party_formation.max_party_size as usize;
    if full.len() < max_n {
        full = default_formation_slots(data, max_n);
    }
    // Overwrite first `current.len()` slots and ensure remaining template slots don't overlap
    let mut occupied: Vec<FormationPos> = Vec::with_capacity(max_n);
    for (idx, cfg) in current.iter().enumerate().take(max_n) {
        full[idx] = *cfg;
        occupied.push(cfg.pos);
    }
    for slot in full.iter_mut().skip(current.len()) {
        if occupied.contains(&slot.pos) {
            if let Ok(open) = game_core::next_available_formation_pos(data, &occupied) {
                slot.pos = open;
            }
        }
        occupied.push(slot.pos);
    }
    if let Ok(json_str) = serde_json::to_string(&full) {
        let _ = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_formation_presets (char_id, slots_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(char_id) DO UPDATE SET
                   slots_json = excluded.slots_json,
                   updated_at = excluded.updated_at",
                params![char_id as i64, json_str, now_unix_ms()],
            )?;
            Ok(())
        });
    }
}

impl PartyManager {
    /// Leader moves a member to any valid `(col, row)` in `5×3` (auto-swaps if occupied).
    pub fn set_member_position(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        member_char_id: u64,
        target: FormationPos,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let (pid, affected, snapshot_cfgs) = {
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
            let member_idx = party
                .slot_index(member_char_id)
                .ok_or(GameErrorCode::InvalidTarget)?;
            let current_pos = party.occupied_positions();
            let updated_pos =
                move_or_swap_formation_pos(&data.party_formation, &current_pos, member_idx, target)
                    .map_err(|e| e.error_code())?;
            for (slot, pos) in party.slots.iter_mut().zip(updated_pos) {
                slot.formation_pos = pos;
            }
            let cfgs: Vec<FormationSlotConfig> = party
                .slots
                .iter()
                .map(|s| FormationSlotConfig {
                    pos: s.formation_pos,
                    effect: s.effect,
                })
                .collect();
            (pid, party.all_char_ids(), cfgs)
        };
        save_leader_preset(db, data, leader_char_id, &snapshot_cfgs);
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: affected,
            cleared_char_ids: vec![],
            flag_updates: vec![],
            notice: None,
        })
    }

    /// Leader assigns any of the 5 balanced party effects to one member (duplicates allowed).
    pub fn set_member_effect(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        member_char_id: u64,
        effect: PartyEffectKind,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let (pid, affected, snapshot_cfgs) = {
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
            let slot = party
                .slots
                .iter_mut()
                .find(|s| s.char_id == member_char_id)
                .ok_or(GameErrorCode::InvalidTarget)?;
            slot.effect = effect;
            let cfgs: Vec<FormationSlotConfig> = party
                .slots
                .iter()
                .map(|s| FormationSlotConfig {
                    pos: s.formation_pos,
                    effect: s.effect,
                })
                .collect();
            (pid, party.all_char_ids(), cfgs)
        };
        save_leader_preset(db, data, leader_char_id, &snapshot_cfgs);
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: affected,
            cleared_char_ids: vec![],
            flag_updates: vec![],
            notice: Some(format!("已调整组队效果为【{}】", effect.display_name())),
        })
    }

    /// Leader one-click applies the same effect to all members (supports 5× identical effects).
    pub fn apply_effect_to_all(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        effect: PartyEffectKind,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let (pid, affected, snapshot_cfgs) = {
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
            for slot in &mut party.slots {
                slot.effect = effect;
            }
            let cfgs: Vec<FormationSlotConfig> = party
                .slots
                .iter()
                .map(|s| FormationSlotConfig {
                    pos: s.formation_pos,
                    effect: s.effect,
                })
                .collect();
            (pid, party.all_char_ids(), cfgs)
        };
        save_leader_preset(db, data, leader_char_id, &snapshot_cfgs);
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: affected,
            cleared_char_ids: vec![],
            flag_updates: vec![],
            notice: Some(format!("全队组队效果已统一切换为【{}】", effect.display_name())),
        })
    }

    /// Leader one-click applies a named `5×3` coordinate preset from `party_formation.toml`.
    pub fn apply_formation_preset(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        leader_char_id: u64,
        preset_id: &str,
    ) -> Result<PartyMutationResult, GameErrorCode> {
        let preset_name = data
            .formation_preset(preset_id)
            .map(|p| p.name.clone())
            .ok_or(GameErrorCode::BadRequest)?;
        let (pid, affected, snapshot_cfgs) = {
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
            let positions = apply_preset_positions(data, preset_id, party.slots.len())
                .map_err(|e| e.error_code())?;
            for (slot, pos) in party.slots.iter_mut().zip(positions) {
                slot.formation_pos = pos;
            }
            let cfgs: Vec<FormationSlotConfig> = party
                .slots
                .iter()
                .map(|s| FormationSlotConfig {
                    pos: s.formation_pos,
                    effect: s.effect,
                })
                .collect();
            (pid, party.all_char_ids(), cfgs)
        };
        save_leader_preset(db, data, leader_char_id, &snapshot_cfgs);
        Ok(PartyMutationResult {
            party_id: Some(pid),
            affected_char_ids: affected,
            cleared_char_ids: vec![],
            flag_updates: vec![],
            notice: Some(format!("阵形已切换为【{preset_name}】")),
        })
    }

    /// Pure peek of follower snake-trail targets IF leader moves from `old_leader_pos` to a new tile.
    /// Does NOT mutate `leader_trail` so failed/blocked moves leave state untouched!
    pub fn peek_follower_trail_targets(
        &self,
        data: &GameData,
        leader_char_id: u64,
        old_leader_pos: (u16, u16),
    ) -> Option<Vec<(u64, u16, u16)>> {
        let st = self.inner.lock().unwrap();
        let &pid = st.char_to_party.get(&leader_char_id)?;
        let party = st.parties.get(&pid)?;
        if party.leader_char_id != leader_char_id {
            return None;
        }
        let gap = (data.party_formation.follow_step_gap as usize).max(1);
        let followers: Vec<u64> = party
            .slots
            .iter()
            .filter(|s| s.char_id != leader_char_id && s.status == PartyMemberStatus::Following)
            .map(|s| s.char_id)
            .collect();
        if followers.is_empty() {
            return None;
        }
        // Hypothetical trail after pushing `old_leader_pos` to front (deduplicating no-op repeats)
        let mut preview: Vec<(u16, u16)> = Vec::with_capacity(party.leader_trail.len() + 1);
        preview.push(old_leader_pos);
        for &pt in &party.leader_trail {
            if preview.last().copied() != Some(pt) {
                preview.push(pt);
            }
        }
        let targets = followers
            .into_iter()
            .enumerate()
            .map(|(i, fid)| {
                let idx = (i * gap).min(preview.len().saturating_sub(1));
                let (fx, fy) = preview[idx];
                (fid, fx, fy)
            })
            .collect();
        Some(targets)
    }

    /// Commit `old_leader_pos` into `leader_trail` AFTER `WorldManager::move_party_batch` succeeds.
    pub fn commit_leader_step(
        &self,
        data: &GameData,
        leader_char_id: u64,
        old_leader_pos: (u16, u16),
    ) {
        let mut st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&leader_char_id) else {
            return;
        };
        let Some(party) = st.parties.get_mut(&pid) else {
            return;
        };
        if party.leader_char_id != leader_char_id {
            return;
        }
        if party.leader_trail.front().copied() != Some(old_leader_pos) {
            party.leader_trail.push_front(old_leader_pos);
            let cap = data.party_formation.trail_capacity as usize;
            while party.leader_trail.len() > cap {
                party.leader_trail.pop_back();
            }
        }
    }

    /// Reset a leader's trail to `(x, y)` upon cross-map transition so stale map coords never leak.
    pub fn reset_leader_trail(&self, leader_char_id: u64, x: u16, y: u16) {
        let mut st = self.inner.lock().unwrap();
        let Some(&pid) = st.char_to_party.get(&leader_char_id) else {
            return;
        };
        if let Some(party) = st.parties.get_mut(&pid) {
            if party.leader_char_id == leader_char_id {
                party.leader_trail.clear();
                party.leader_trail.push_front((x, y));
            }
        }
    }
}
