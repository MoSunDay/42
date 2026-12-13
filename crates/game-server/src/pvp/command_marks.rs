//! Team-Private Battle Tactical Command Marks & Leader/Deputy Commander Authorization.
//! Strictly isolates marks by `BattleSide` so enemy teams NEVER receive ally marks.

use std::collections::{HashMap, HashSet};

use shared_proto::{BattleCommandMarkEntry, BattleSide, GameErrorCode, ServerMsg, UnitRef};

use crate::world::WorldManager;

use super::{ActiveBattle, PvpBattleManager};

const ALLOWED_MARK_IDS: &[&str] = &[
    "focus", "seal", "camp", "pet", "rage", "hold", "protect", "med", "cleanse", "custom",
];

fn normalize_mark_id(raw: &str) -> Result<String, GameErrorCode> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if ALLOWED_MARK_IDS.contains(&trimmed.as_str()) {
        Ok(trimmed)
    } else {
        Err(GameErrorCode::BadRequest)
    }
}

fn truncate_custom_label(raw: Option<String>) -> String {
    raw.unwrap_or_default()
        .trim()
        .chars()
        .take(4)
        .collect::<String>()
}

fn side_leader_char_id(participants: &HashMap<u64, UnitRef>, side: BattleSide) -> Option<u64> {
    participants
        .iter()
        .filter(|(_, u)| u.side == side)
        .min_by_key(|(_, u)| u.slot)
        .map(|(&cid, _)| cid)
}

fn is_authorized_commander(battle: &ActiveBattle, char_id: u64, side: BattleSide) -> bool {
    if side_leader_char_id(&battle.participants, side) == Some(char_id) {
        return true;
    }
    battle
        .side_deputies
        .get(&side)
        .is_some_and(|set| set.contains(&char_id))
}

fn build_side_mark_payload(
    battle_id: u64,
    battle: &ActiveBattle,
    side: BattleSide,
) -> (Vec<u64>, ServerMsg) {
    let mut marks: Vec<BattleCommandMarkEntry> = battle
        .side_marks
        .get(&side)
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default();
    marks.sort_by_key(|e| (e.target.side as u8, e.target.slot));

    let mut deputies: Vec<u64> = battle
        .side_deputies
        .get(&side)
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default();
    deputies.sort_unstable();

    let recipients: Vec<u64> = battle
        .participants
        .iter()
        .filter(|(_, u)| u.side == side)
        .map(|(&cid, _)| cid)
        .collect();

    (
        recipients,
        ServerMsg::BattleCommandMarkUpdated {
            battle_id,
            side,
            marks,
            deputy_char_ids: deputies,
        },
    )
}

/// Prune non-persistent marks on downed units at end of turn; returns strictly side-scoped broadcast messages.
pub(super) fn prune_downed_marks_after_turn(
    battle_id: u64,
    battle: &mut ActiveBattle,
) -> Vec<(u64, ServerMsg)> {
    let mut out = Vec::new();
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        let mut changed = false;
        if let Some(map) = battle.side_marks.get_mut(&side) {
            let before = map.len();
            map.retain(|&target, entry| {
                if entry.persist_on_down {
                    return true;
                }
                battle.engine.unit(target).is_some_and(|u| u.alive)
            });
            changed = map.len() != before;
        }
        if changed {
            let (recipients, msg) = build_side_mark_payload(battle_id, battle, side);
            for cid in recipients {
                out.push((cid, msg.clone()));
            }
        }
    }
    out
}

impl PvpBattleManager {
    /// Set, update, or clear a team-private tactical mark and broadcast ONLY to teammates on caller's side.
    pub fn set_battle_command_mark(
        &self,
        world: &WorldManager,
        char_id: u64,
        battle_id: u64,
        target: Option<UnitRef>,
        mark_id: Option<String>,
        custom_label: Option<String>,
    ) -> Result<(), GameErrorCode> {
        let (recipients, msg) = {
            let mut guard = self.battles.lock().unwrap();
            let Some(battle) = guard.get_mut(&battle_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let Some(&caller_ref) = battle.participants.get(&char_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let side = caller_ref.side;
            if !is_authorized_commander(battle, char_id, side) {
                return Err(GameErrorCode::NotPartyLeader);
            }

            let caller_name = battle
                .engine
                .unit(caller_ref)
                .map(|u| u.name.clone())
                .unwrap_or_else(|| format!("修士#{char_id}"));

            let side_map = battle.side_marks.entry(side).or_default();
            match (target, mark_id) {
                (None, _) => {
                    side_map.clear();
                }
                (Some(tgt), None) => {
                    side_map.remove(&tgt);
                }
                (Some(tgt), Some(raw_id)) => {
                    if battle.engine.unit(tgt).is_none() {
                        return Err(GameErrorCode::InvalidTarget);
                    }
                    let id = normalize_mark_id(&raw_id)?;
                    let label = truncate_custom_label(custom_label);
                    if id == "custom" && label.is_empty() {
                        return Err(GameErrorCode::BadRequest);
                    }
                    let persist_on_down = id == "camp";
                    side_map.insert(
                        tgt,
                        BattleCommandMarkEntry {
                            target: tgt,
                            mark_id: id,
                            custom_label: label,
                            set_by_char_id: char_id,
                            set_by_name: caller_name,
                            persist_on_down,
                        },
                    );
                }
            }

            build_side_mark_payload(battle_id, battle, side)
        };

        for cid in recipients {
            world.send_to_char(cid, msg.clone());
        }
        Ok(())
    }

    /// Side leader grants or revokes deputy commander permission for a teammate on the same side.
    pub fn set_battle_deputy_commander(
        &self,
        world: &WorldManager,
        leader_char_id: u64,
        battle_id: u64,
        deputy_char_id: u64,
        authorized: bool,
    ) -> Result<(), GameErrorCode> {
        let (recipients, msg) = {
            let mut guard = self.battles.lock().unwrap();
            let Some(battle) = guard.get_mut(&battle_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let Some(&leader_ref) = battle.participants.get(&leader_char_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let side = leader_ref.side;
            if side_leader_char_id(&battle.participants, side) != Some(leader_char_id) {
                return Err(GameErrorCode::NotPartyLeader);
            }
            let Some(&deputy_ref) = battle.participants.get(&deputy_char_id) else {
                return Err(GameErrorCode::InvalidTarget);
            };
            if deputy_ref.side != side {
                return Err(GameErrorCode::InvalidTarget);
            }
            let set: &mut HashSet<u64> = battle.side_deputies.entry(side).or_default();
            if authorized {
                set.insert(deputy_char_id);
            } else {
                set.remove(&deputy_char_id);
            }
            build_side_mark_payload(battle_id, battle, side)
        };

        for cid in recipients {
            world.send_to_char(cid, msg.clone());
        }
        Ok(())
    }

    /// Build a team-private `BattleCommandMarkUpdated` snapshot for a reconnecting participant.
    pub fn reconnect_marks_for_char(&self, battle_id: u64, char_id: u64) -> Option<ServerMsg> {
        let guard = self.battles.lock().unwrap();
        let battle = guard.get(&battle_id)?;
        let &caller_ref = battle.participants.get(&char_id)?;
        let (_, msg) = build_side_mark_payload(battle_id, battle, caller_ref.side);
        Some(msg)
    }
}
