//! Conquerable territory ownership sync and atomic wild-PVP battle locks.

use std::collections::HashSet;

use crate::db::params;
use shared_proto::{EntitySummary, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::db::{now_unix_ms, Database};
use crate::net::session::OutboundCommand;

use super::{cell_of, dispatch_notifications, MapMetadata, WorldManager};

impl WorldManager {
    pub fn set_map_owner(
        &self,
        db: Option<&Database>,
        map_id: &str,
        owner_guild_id: Option<u64>,
        owner_guild_name: Option<String>,
        war_epoch: u32,
    ) -> Result<(), GameErrorCode> {
        if let Some(db) = db {
            let _ = db.with_immediate_tx(|tx| {
                tx.execute(
                    "INSERT INTO map_territories (map_id, owner_guild_id, won_epoch, updated_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(map_id) DO UPDATE SET
                        owner_guild_id = excluded.owner_guild_id,
                        won_epoch = excluded.won_epoch,
                        updated_at = excluded.updated_at",
                    params![
                        map_id,
                        owner_guild_id.map(|g| g as i64),
                        war_epoch as i64,
                        now_unix_ms()
                    ],
                )?;
                Ok(())
            });
        }

        let mut st = self.inner.lock().unwrap();
        let Some(scene) = st.scenes.get_mut(map_id) else {
            return Err(GameErrorCode::MapNotFound);
        };
        if !scene.spec.conquerable && owner_guild_id.is_some() {
            return Err(GameErrorCode::SafeZoneNoPvp);
        }
        scene.owner_guild_id = owner_guild_id;
        scene.owner_guild_name = owner_guild_name;
        for ent in scene.entities.values_mut() {
            ent.summary.is_map_owner_guild =
                scene.owner_guild_id.is_some() && scene.owner_guild_id == ent.summary.guild_id;
        }
        Ok(())
    }



    /// Atomically validate ALL Wild PVP rules (same map, !in_battle, 50% PVP map gate, same-guild
    /// protection, and territory conqueror one-way challenge privilege) and mark both entities
    /// `in_battle = true` under a single lock so concurrent challengers cannot double-lock a target.
    pub fn try_lock_pvp_pair(
        &self,
        attacker_id: u64,
        target_id: u64,
    ) -> Result<(String, EntitySummary, EntitySummary, MapMetadata), GameErrorCode> {
        if attacker_id == target_id {
            return Err(GameErrorCode::InvalidTarget);
        }

        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        let locked = {
            let mut st = self.inner.lock().unwrap();
            let Some(att_map) = st.char_map.get(&attacker_id).cloned() else {
                return Err(GameErrorCode::TargetNotInSameMap);
            };
            let Some(tgt_map) = st.char_map.get(&target_id).cloned() else {
                return Err(GameErrorCode::TargetNotInSameMap);
            };
            if att_map != tgt_map {
                return Err(GameErrorCode::TargetNotInSameMap);
            }
            let Some(scene) = st.scenes.get_mut(&att_map) else {
                return Err(GameErrorCode::MapNotFound);
            };
            let (att_summary, tgt_summary) = match (
                scene.entities.get(&attacker_id),
                scene.entities.get(&target_id),
            ) {
                (Some(a), Some(t)) => (a.summary.clone(), t.summary.clone()),
                _ => return Err(GameErrorCode::TargetNotInSameMap),
            };

            if att_summary.in_battle || tgt_summary.in_battle {
                return Err(GameErrorCode::TargetBusyInBattle);
            }

            // Enforce 50% PVP + Same Guild + Conqueror One-Way Challenge Redline!
            crate::pvp::evaluate_wild_pvp_challenge(
                scene.spec.is_pvp,
                scene.owner_guild_id,
                att_summary.guild_id,
                tgt_summary.guild_id,
            )?;

            // Lock both participants in_battle atomically
            let mut att_updated = att_summary;
            let mut tgt_updated = tgt_summary;
            att_updated.in_battle = true;
            tgt_updated.in_battle = true;
            if let Some(a) = scene.entities.get_mut(&attacker_id) {
                a.summary.in_battle = true;
            }
            if let Some(t) = scene.entities.get_mut(&target_id) {
                t.summary.in_battle = true;
            }

            // Broadcast in_battle state to visible AOI bystanders
            let mut bystanders = HashSet::new();
            let ac = cell_of(att_updated.pos_x, att_updated.pos_y);
            let tc = cell_of(tgt_updated.pos_x, tgt_updated.pos_y);
            bystanders.extend(scene.neighbors_of_cell(ac.0, ac.1, attacker_id));
            bystanders.extend(scene.neighbors_of_cell(tc.0, tc.1, target_id));
            bystanders.remove(&attacker_id);
            bystanders.remove(&target_id);
            for bid in bystanders {
                if let Some(b) = scene.entities.get(&bid) {
                    notifications.push((
                        b.outbound.clone(),
                        ServerMsg::AoiSync {
                            map_id: att_map.clone(),
                            entered: vec![att_updated.clone(), tgt_updated.clone()],
                            moved: vec![],
                            left: vec![],
                        },
                    ));
                }
            }

            let meta = MapMetadata {
                map_id: scene.spec.id.clone(),
                name: scene.spec.name.clone(),
                is_pvp: scene.spec.is_pvp,
                conquerable: scene.spec.conquerable,
                owner_guild_id: scene.owner_guild_id,
                owner_guild_name: scene.owner_guild_name.clone(),
            };
            (att_map, att_updated, tgt_updated, meta)
        };

        dispatch_notifications(notifications);
        Ok(locked)
    }

    /// Atomically validate ALL Wild PVP rules across full 1..=5 vs 1..=5 party squads and lock
    /// every participant `in_battle = true` under a single lock acquisition.
    pub fn try_lock_pvp_parties(
        &self,
        attacker_ids: &[u64],
        target_ids: &[u64],
    ) -> Result<(String, Vec<EntitySummary>, Vec<EntitySummary>, MapMetadata), GameErrorCode> {
        if attacker_ids.is_empty() || target_ids.is_empty() {
            return Err(GameErrorCode::InvalidTarget);
        }
        let att_set: HashSet<u64> = attacker_ids.iter().copied().collect();
        if target_ids.iter().any(|id| att_set.contains(id)) {
            return Err(GameErrorCode::InvalidTarget);
        }

        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        let locked = {
            let mut st = self.inner.lock().unwrap();
            let Some(shared_map) = st.char_map.get(&attacker_ids[0]).cloned() else {
                return Err(GameErrorCode::TargetNotInSameMap);
            };
            for &cid in attacker_ids.iter().chain(target_ids.iter()) {
                if st.char_map.get(&cid).map(String::as_str) != Some(shared_map.as_str()) {
                    return Err(GameErrorCode::TargetNotInSameMap);
                }
            }
            let Some(scene) = st.scenes.get_mut(&shared_map) else {
                return Err(GameErrorCode::MapNotFound);
            };

            let mut att_summaries = Vec::with_capacity(attacker_ids.len());
            let mut tgt_summaries = Vec::with_capacity(target_ids.len());
            for &cid in attacker_ids {
                let Some(e) = scene.entities.get(&cid) else {
                    return Err(GameErrorCode::TargetNotInSameMap);
                };
                if e.summary.in_battle {
                    return Err(GameErrorCode::TargetBusyInBattle);
                }
                att_summaries.push(e.summary.clone());
            }
            for &cid in target_ids {
                let Some(e) = scene.entities.get(&cid) else {
                    return Err(GameErrorCode::TargetNotInSameMap);
                };
                if e.summary.in_battle {
                    return Err(GameErrorCode::TargetBusyInBattle);
                }
                tgt_summaries.push(e.summary.clone());
            }

            let att_guilds: Vec<Option<u64>> = att_summaries.iter().map(|s| s.guild_id).collect();
            let tgt_guilds: Vec<Option<u64>> = tgt_summaries.iter().map(|s| s.guild_id).collect();
            crate::pvp::evaluate_wild_pvp_party_challenge(
                scene.spec.is_pvp,
                scene.owner_guild_id,
                &att_guilds,
                &tgt_guilds,
            )?;

            // Atomically lock every combatant on both sides
            let mut all_updated = Vec::with_capacity(att_summaries.len() + tgt_summaries.len());
            for s in &mut att_summaries {
                s.in_battle = true;
                if let Some(e) = scene.entities.get_mut(&s.char_id) {
                    e.summary.in_battle = true;
                }
                all_updated.push(s.clone());
            }
            for s in &mut tgt_summaries {
                s.in_battle = true;
                if let Some(e) = scene.entities.get_mut(&s.char_id) {
                    e.summary.in_battle = true;
                }
                all_updated.push(s.clone());
            }

            let combatant_ids: HashSet<u64> =
                attacker_ids.iter().chain(target_ids.iter()).copied().collect();
            let mut bystanders = HashSet::new();
            for s in &all_updated {
                let cell = cell_of(s.pos_x, s.pos_y);
                bystanders.extend(scene.neighbors_of_cell(cell.0, cell.1, s.char_id));
            }
            bystanders.retain(|id| !combatant_ids.contains(id));
            for bid in bystanders {
                if let Some(b) = scene.entities.get(&bid) {
                    notifications.push((
                        b.outbound.clone(),
                        ServerMsg::AoiSync {
                            map_id: shared_map.clone(),
                            entered: all_updated.clone(),
                            moved: vec![],
                            left: vec![],
                        },
                    ));
                }
            }

            let meta = MapMetadata {
                map_id: scene.spec.id.clone(),
                name: scene.spec.name.clone(),
                is_pvp: scene.spec.is_pvp,
                conquerable: scene.spec.conquerable,
                owner_guild_id: scene.owner_guild_id,
                owner_guild_name: scene.owner_guild_name.clone(),
            };
            (shared_map, att_summaries, tgt_summaries, meta)
        };

        dispatch_notifications(notifications);
        Ok(locked)
    }

}
