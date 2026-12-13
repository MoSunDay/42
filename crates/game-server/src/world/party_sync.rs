//! Atomic party-wide AOI synchronization:
//! - Batched 5-member snake-trail movement (`move_party_batch`)
//! - Party visual badge / leader-flag updates (`update_party_flags`)
//! - Same-map follower relocation on "Return to Party"

use std::collections::{HashMap, HashSet};

use shared_proto::{EntitySummary, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::net::session::OutboundCommand;

use super::{cell_of, dispatch_notifications, WorldManager, MAP_HEIGHT, MAP_WIDTH};

#[derive(Default)]
struct NeighborDiff {
    entered: Vec<EntitySummary>,
    moved: Vec<(u64, u16, u16)>,
    left: Vec<u64>,
}

impl WorldManager {
    /// Atomically update `party_id`, `is_party_leader`, and `party_follow_index` on online
    /// world entities and push a single `AoiSync { entered }` refresh per visible neighbor.
    pub fn update_party_flags(&self, updates: &[(u64, Option<u64>, bool, Option<u8>)]) {
        if updates.is_empty() {
            return;
        }
        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        {
            let mut st = self.inner.lock().unwrap();
            let mut by_map: HashMap<String, Vec<EntitySummary>> = HashMap::new();
            for &(cid, party_id, is_leader, follow_idx) in updates {
                let Some(map_id) = st.char_map.get(&cid).cloned() else {
                    continue;
                };
                if let Some(scene) = st.scenes.get_mut(&map_id) {
                    if let Some(ent) = scene.entities.get_mut(&cid) {
                        ent.summary.party_id = party_id;
                        ent.summary.is_party_leader = is_leader;
                        ent.summary.party_follow_index = follow_idx;
                        by_map.entry(map_id).or_default().push(ent.summary.clone());
                    }
                }
            }
            for (map_id, updated_list) in by_map {
                let Some(scene) = st.scenes.get(&map_id) else {
                    continue;
                };
                let mut per_recipient: HashMap<u64, Vec<EntitySummary>> = HashMap::new();
                for summary in updated_list {
                    let cell = cell_of(summary.pos_x, summary.pos_y);
                    let mut recipients = scene.neighbors_of_cell(cell.0, cell.1, summary.char_id);
                    recipients.insert(summary.char_id);
                    for nid in recipients {
                        per_recipient.entry(nid).or_default().push(summary.clone());
                    }
                }
                for (nid, entered) in per_recipient {
                    if let Some(n) = scene.entities.get(&nid) {
                        notifications.push((
                            n.outbound.clone(),
                            ServerMsg::AoiSync {
                                map_id: map_id.clone(),
                                entered,
                                moved: vec![],
                                left: vec![],
                            },
                        ));
                    }
                }
            }
        }
        dispatch_notifications(notifications);
    }

    /// Atomically advance a party leader to `leader_target` and all same-map `Following`
    /// followers to their snake-trail target coordinates in a single lock acquisition.
    ///
    /// - Validates leader bounds & walkability BEFORE mutating any coordinates.
    /// - Clamps each follower to walkable coordinates (falling back to leader target if needed).
    /// - Coalesces all neighbor `AoiSync` diffs into one message per recipient to prevent packet storms.
    /// - Returns `(map_id, leader_self_sync, actual_moved_coords)` where `actual_moved_coords`
    ///   includes the leader and every moved follower for persistence.
    #[allow(clippy::type_complexity)]
    pub fn move_party_batch(
        &self,
        leader_char_id: u64,
        leader_target: (u16, u16),
        follower_targets: &[(u64, u16, u16)],
    ) -> Result<(String, ServerMsg, Vec<(u64, u16, u16)>), GameErrorCode> {
        let (lx, ly) = leader_target;
        if lx >= MAP_WIDTH || ly >= MAP_HEIGHT {
            return Err(GameErrorCode::BadRequest);
        }

        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();

        let (map_id, leader_sync, moved_coords) = {
            let mut st = self.inner.lock().unwrap();
            let Some(map_id) = st.char_map.get(&leader_char_id).cloned() else {
                return Err(GameErrorCode::MapNotFound);
            };
            let enforce_walk = st.enforce_map_walkable;
            let Some(scene) = st.scenes.get_mut(&map_id) else {
                return Err(GameErrorCode::MapNotFound);
            };
            if enforce_walk {
                if let Some(ref g) = scene.grid {
                    if !g.is_walkable(lx as usize, ly as usize) {
                        return Err(GameErrorCode::BadRequest);
                    }
                }
            }
            if !scene.entities.contains_key(&leader_char_id) {
                return Err(GameErrorCode::CharacterNotFound);
            }

            // Build validated movement plan: leader first, followed by same-map online followers
            let mut movers: Vec<(u64, u16, u16)> = Vec::with_capacity(1 + follower_targets.len());
            movers.push((leader_char_id, lx, ly));
            for &(fid, fx, fy) in follower_targets {
                if fid == leader_char_id || !scene.entities.contains_key(&fid) {
                    continue;
                }
                let mut tx = fx.min(MAP_WIDTH - 1);
                let mut ty = fy.min(MAP_HEIGHT - 1);
                if enforce_walk {
                    if let Some(ref g) = scene.grid {
                        if !g.is_walkable(tx as usize, ty as usize) {
                            tx = lx;
                            ty = ly;
                        }
                    }
                }
                movers.push((fid, tx, ty));
            }

            let mover_ids: HashSet<u64> = movers.iter().map(|&(cid, _, _)| cid).collect();
            let mut old_neighbors_map: HashMap<u64, HashSet<u64>> = HashMap::new();

            // 1. Capture pre-move AOI neighborhoods and update spatial cells + coordinates
            for &(cid, tx, ty) in &movers {
                let (old_x, old_y) = {
                    let ent = scene.entities.get(&cid).unwrap();
                    (ent.summary.pos_x, ent.summary.pos_y)
                };
                let old_cell = cell_of(old_x, old_y);
                let new_cell = cell_of(tx, ty);
                old_neighbors_map.insert(cid, scene.neighbors_of_cell(old_cell.0, old_cell.1, cid));
                if old_cell != new_cell {
                    scene.remove_from_cell(cid, old_cell);
                    scene.insert_into_cell(cid, new_cell);
                }
                let ent = scene.entities.get_mut(&cid).unwrap();
                ent.summary.pos_x = tx;
                ent.summary.pos_y = ty;
            }

            // 2. Compute coalesced diffs for every external neighbor AND every party mover
            let mut diffs: HashMap<u64, NeighborDiff> = HashMap::new();
            for &(cid, tx, ty) in &movers {
                let new_cell = cell_of(tx, ty);
                let new_neighbors = scene.neighbors_of_cell(new_cell.0, new_cell.1, cid);
                let old_neighbors = old_neighbors_map.get(&cid).unwrap();
                let mover_summary = scene.entities.get(&cid).unwrap().summary.clone();

                // Self sees own position update
                diffs.entry(cid).or_default().moved.push((cid, tx, ty));

                // Dropped out of AOI (old - new)
                for &nid in old_neighbors.difference(&new_neighbors) {
                    if !mover_ids.contains(&nid) {
                        diffs.entry(cid).or_default().left.push(nid);
                    }
                    diffs.entry(nid).or_default().left.push(cid);
                }

                // Newly entered AOI (new - old)
                for &nid in new_neighbors.difference(old_neighbors) {
                    if !mover_ids.contains(&nid) {
                        if let Some(n) = scene.entities.get(&nid) {
                            diffs.entry(cid).or_default().entered.push(n.summary.clone());
                        }
                    }
                    diffs.entry(nid).or_default().entered.push(mover_summary.clone());
                }

                // Stayed in AOI (old ∩ new)
                for &nid in old_neighbors.intersection(&new_neighbors) {
                    diffs.entry(nid).or_default().moved.push((cid, tx, ty));
                }
            }

            let mut leader_self_sync = ServerMsg::AoiSync {
                map_id: map_id.clone(),
                entered: vec![],
                moved: movers.clone(),
                left: vec![],
            };

            for (rid, mut diff) in diffs {
                diff.entered.sort_by_key(|e| e.char_id);
                diff.entered.dedup_by_key(|e| e.char_id);
                diff.moved.sort_by_key(|m| m.0);
                diff.moved.dedup_by_key(|m| m.0);
                diff.left.sort_unstable();
                diff.left.dedup();
                let msg = ServerMsg::AoiSync {
                    map_id: map_id.clone(),
                    entered: diff.entered,
                    moved: diff.moved,
                    left: diff.left,
                };
                if rid == leader_char_id {
                    leader_self_sync = msg;
                } else if let Some(ent) = scene.entities.get(&rid) {
                    notifications.push((ent.outbound.clone(), msg));
                }
            }

            (map_id, leader_self_sync, movers)
        };

        dispatch_notifications(notifications);
        Ok((map_id, leader_sync, moved_coords))
    }
}
