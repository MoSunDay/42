//! Authoritative map entry, single-entity movement, AOI diffing, disconnect leave & flag updates.

use shared_proto::{EntitySummary, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::net::session::OutboundCommand;

use super::{
    cell_of, dispatch_notifications, ResidentEntity, WorldManager, DEFAULT_SPAWN_X,
    DEFAULT_SPAWN_Y, MAP_HEIGHT, MAP_WIDTH,
};

impl WorldManager {
    /// Enter (or switch into) `target_map_id`, cleanly leaving any previous map with AOI `left`
    /// notifications, registering in the target map's 9-cell grid, notifying new AOI neighbors with
    /// `AoiSync { entered }`, and returning `ServerMsg::MapEntered` for the entering player.
    pub fn enter_map(
        &self,
        mut entity: EntitySummary,
        target_map_id: &str,
        spawn_pos: Option<(u16, u16)>,
        outbound: mpsc::Sender<OutboundCommand>,
    ) -> Result<(ServerMsg, u16, u16), GameErrorCode> {
        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();

        let (entered_msg, final_x, final_y) = {
            let mut st = self.inner.lock().unwrap();
            if !st.scenes.contains_key(target_map_id) {
                return Err(GameErrorCode::MapNotFound);
            }

            let char_id = entity.char_id;

            // 1. Remove from previous map (if currently placed in world) & notify old AOI neighbors
            if let Some(prev_map_id) = st.char_map.remove(&char_id) {
                if let Some(prev_scene) = st.scenes.get_mut(&prev_map_id) {
                    if let Some(old_ent) = prev_scene.entities.remove(&char_id) {
                        let old_cell = cell_of(old_ent.summary.pos_x, old_ent.summary.pos_y);
                        prev_scene.remove_from_cell(char_id, old_cell);
                        let old_neighbors =
                            prev_scene.neighbors_of_cell(old_cell.0, old_cell.1, char_id);
                        for nid in old_neighbors {
                            if let Some(n) = prev_scene.entities.get(&nid) {
                                notifications.push((
                                    n.outbound.clone(),
                                    ServerMsg::AoiSync {
                                        map_id: prev_map_id.clone(),
                                        entered: vec![],
                                        moved: vec![],
                                        left: vec![char_id],
                                    },
                                ));
                            }
                        }
                    }
                }
            }

            // 2. Place in target map at validated spawn coords
            let enforce_walk = st.enforce_map_walkable;
            let scene = st.scenes.get_mut(target_map_id).unwrap();
            let (px, py) = if enforce_walk {
                let desired = spawn_pos.unwrap_or_else(|| scene.primary_spawn());
                if let Some(ref g) = scene.grid {
                    if g.is_walkable(desired.0 as usize, desired.1 as usize) {
                        desired
                    } else {
                        scene.primary_spawn()
                    }
                } else {
                    (desired.0.min(MAP_WIDTH - 1), desired.1.min(MAP_HEIGHT - 1))
                }
            } else {
                let (rx, ry) = spawn_pos.unwrap_or((DEFAULT_SPAWN_X, DEFAULT_SPAWN_Y));
                (rx.min(MAP_WIDTH - 1), ry.min(MAP_HEIGHT - 1))
            };
            entity.pos_x = px;
            entity.pos_y = py;

            entity.is_map_owner_guild = scene.is_owner_guild(entity.guild_id);
            let new_cell = cell_of(px, py);

            let visible_ids = scene.neighbors_of_cell(new_cell.0, new_cell.1, char_id);
            let mut visible_entities: Vec<EntitySummary> = Vec::with_capacity(visible_ids.len() + 1);
            visible_entities.push(entity.clone());
            for &nid in &visible_ids {
                if let Some(n) = scene.entities.get(&nid) {
                    visible_entities.push(n.summary.clone());
                    notifications.push((
                        n.outbound.clone(),
                        ServerMsg::AoiSync {
                            map_id: target_map_id.to_string(),
                            entered: vec![entity.clone()],
                            moved: vec![],
                            left: vec![],
                        },
                    ));
                }
            }
            visible_entities.sort_by_key(|e| e.char_id);

            scene.insert_into_cell(char_id, new_cell);
            scene.entities.insert(
                char_id,
                ResidentEntity {
                    summary: entity,
                    outbound,
                },
            );
            let msg = ServerMsg::MapEntered {
                map_id: target_map_id.to_string(),
                is_pvp: scene.spec.is_pvp,
                owner_guild_id: scene.owner_guild_id,
                owner_guild_name: scene.owner_guild_name.clone(),
                entities: visible_entities,
            };
            st.char_map.insert(char_id, target_map_id.to_string());
            (msg, px, py)
        };

        dispatch_notifications(notifications);
        Ok((entered_msg, final_x, final_y))
    }

    /// Move `char_id` to `(target_x, target_y)` on its current map, computing exact 9-cell AOI
    /// enter/move/leave diffs for neighbors AND returning the mover's own `AoiSync` diff.
    pub fn move_entity(
        &self,
        char_id: u64,
        target_x: u16,
        target_y: u16,
    ) -> Result<(String, ServerMsg), GameErrorCode> {
        if target_x >= MAP_WIDTH || target_y >= MAP_HEIGHT {
            return Err(GameErrorCode::BadRequest);
        }

        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();

        let (map_id, self_sync) = {
            let mut st = self.inner.lock().unwrap();
            let Some(map_id) = st.char_map.get(&char_id).cloned() else {
                return Err(GameErrorCode::MapNotFound);
            };
            let enforce_walk = st.enforce_map_walkable;
            let Some(scene) = st.scenes.get_mut(&map_id) else {
                return Err(GameErrorCode::MapNotFound);
            };
            if enforce_walk {
                if let Some(ref g) = scene.grid {
                    if !g.is_walkable(target_x as usize, target_y as usize) {
                        return Err(GameErrorCode::BadRequest);
                    }
                }
            }
            let Some(old_pos) = scene
                .entities
                .get(&char_id)
                .map(|e| (e.summary.pos_x, e.summary.pos_y))
            else {
                return Err(GameErrorCode::CharacterNotFound);
            };

            let old_cell = cell_of(old_pos.0, old_pos.1);
            let new_cell = cell_of(target_x, target_y);

            let old_neighbors = scene.neighbors_of_cell(old_cell.0, old_cell.1, char_id);
            if old_cell != new_cell {
                scene.remove_from_cell(char_id, old_cell);
                scene.insert_into_cell(char_id, new_cell);
            }
            let new_neighbors = scene.neighbors_of_cell(new_cell.0, new_cell.1, char_id);

            let mover_summary = {
                let ent = scene.entities.get_mut(&char_id).unwrap();
                ent.summary.pos_x = target_x;
                ent.summary.pos_y = target_y;
                ent.summary.clone()
            };

            // 1. Entities that dropped out of AOI (old - new)
            let mut self_left = Vec::new();
            for &nid in old_neighbors.difference(&new_neighbors) {
                self_left.push(nid);
                if let Some(n) = scene.entities.get(&nid) {
                    notifications.push((
                        n.outbound.clone(),
                        ServerMsg::AoiSync {
                            map_id: map_id.clone(),
                            entered: vec![],
                            moved: vec![],
                            left: vec![char_id],
                        },
                    ));
                }
            }
            self_left.sort_unstable();

            // 2. Entities newly entering AOI (new - old)
            let mut self_entered = Vec::new();
            for &nid in new_neighbors.difference(&old_neighbors) {
                if let Some(n) = scene.entities.get(&nid) {
                    self_entered.push(n.summary.clone());
                    notifications.push((
                        n.outbound.clone(),
                        ServerMsg::AoiSync {
                            map_id: map_id.clone(),
                            entered: vec![mover_summary.clone()],
                            moved: vec![],
                            left: vec![],
                        },
                    ));
                }
            }
            self_entered.sort_by_key(|e| e.char_id);

            // 3. Entities staying in AOI (old ∩ new) receive lightweight position diff
            for &nid in old_neighbors.intersection(&new_neighbors) {
                if let Some(n) = scene.entities.get(&nid) {
                    notifications.push((
                        n.outbound.clone(),
                        ServerMsg::AoiSync {
                            map_id: map_id.clone(),
                            entered: vec![],
                            moved: vec![(char_id, target_x, target_y)],
                            left: vec![],
                        },
                    ));
                }
            }

            let self_msg = ServerMsg::AoiSync {
                map_id: map_id.clone(),
                entered: self_entered,
                moved: vec![(char_id, target_x, target_y)],
                left: self_left,
            };
            (map_id, self_msg)
        };

        dispatch_notifications(notifications);
        Ok((map_id, self_sync))
    }

    /// Remove `char_id` from the world on disconnect and notify all 9-cell AOI neighbors.
    pub fn leave_world(&self, char_id: u64) {
        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        {
            let mut st = self.inner.lock().unwrap();
            let Some(map_id) = st.char_map.remove(&char_id) else {
                return;
            };
            if let Some(scene) = st.scenes.get_mut(&map_id) {
                if let Some(ent) = scene.entities.remove(&char_id) {
                    let cell = cell_of(ent.summary.pos_x, ent.summary.pos_y);
                    scene.remove_from_cell(char_id, cell);
                    let neighbors = scene.neighbors_of_cell(cell.0, cell.1, char_id);
                    for nid in neighbors {
                        if let Some(n) = scene.entities.get(&nid) {
                            notifications.push((
                                n.outbound.clone(),
                                ServerMsg::AoiSync {
                                    map_id: map_id.clone(),
                                    entered: vec![],
                                    moved: vec![],
                                    left: vec![char_id],
                                },
                            ));
                        }
                    }
                }
            }
        }
        dispatch_notifications(notifications);
    }

    /// Update an online entity's visual/status flags (potential aura, battle state, guild) and
    /// push an `AoiSync { entered: [updated] }` refresh to visible neighbors.
    pub fn update_entity_flags(
        &self,
        char_id: u64,
        has_potential_aura: Option<bool>,
        in_battle: Option<bool>,
        guild: Option<(Option<u64>, Option<String>)>,
    ) {
        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        {
            let mut st = self.inner.lock().unwrap();
            let Some(map_id) = st.char_map.get(&char_id).cloned() else {
                return;
            };
            if let Some(scene) = st.scenes.get_mut(&map_id) {
                let owner_gid = scene.owner_guild_id;
                let Some(updated_summary) = scene.entities.get_mut(&char_id).map(|ent| {
                    if let Some(p) = has_potential_aura {
                        ent.summary.has_potential_aura = p;
                    }
                    if let Some(b) = in_battle {
                        ent.summary.in_battle = b;
                    }
                    if let Some((gid, gname)) = guild {
                        ent.summary.guild_id = gid;
                        ent.summary.guild_name = gname;
                        ent.summary.is_map_owner_guild = owner_gid.is_some() && owner_gid == gid;
                    }
                    ent.summary.clone()
                }) else {
                    return;
                };
                let cell = cell_of(updated_summary.pos_x, updated_summary.pos_y);
                let neighbors = scene.neighbors_of_cell(cell.0, cell.1, char_id);
                for nid in neighbors {
                    if let Some(n) = scene.entities.get(&nid) {
                        notifications.push((
                            n.outbound.clone(),
                            ServerMsg::AoiSync {
                                map_id: map_id.clone(),
                                entered: vec![updated_summary.clone()],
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

    /// Update an online entity's 6-slot equipped 3D appearances (and optional potential aura) and
    /// immediately push an `AoiSync { entered: [updated] }` refresh to all 9-cell AOI neighbors.
    pub fn update_entity_appearance(
        &self,
        char_id: u64,
        equipped_appearances: Vec<shared_proto::EquippedAppearanceEntry>,
        has_potential_aura: Option<bool>,
    ) {
        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        {
            let mut st = self.inner.lock().unwrap();
            let Some(map_id) = st.char_map.get(&char_id).cloned() else {
                return;
            };
            if let Some(scene) = st.scenes.get_mut(&map_id) {
                let Some(updated_summary) = scene.entities.get_mut(&char_id).map(|ent| {
                    ent.summary.equipped_appearances = equipped_appearances;
                    if let Some(p) = has_potential_aura {
                        ent.summary.has_potential_aura = p;
                    }
                    ent.summary.clone()
                }) else {
                    return;
                };
                let cell = cell_of(updated_summary.pos_x, updated_summary.pos_y);
                let neighbors = scene.neighbors_of_cell(cell.0, cell.1, char_id);
                for nid in neighbors {
                    if let Some(n) = scene.entities.get(&nid) {
                        notifications.push((
                            n.outbound.clone(),
                            ServerMsg::AoiSync {
                                map_id: map_id.clone(),
                                entered: vec![updated_summary.clone()],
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

    /// Update an online entity's sect/class, base hero asset, and custom face/hair/gender appearance,
    /// broadcasting an `AoiSync` refresh to all 9-cell AOI neighbors.
    pub fn update_entity_identity(
        &self,
        char_id: u64,
        class_id: game_data::ClassId,
        sect_chosen: bool,
        hero_asset_id: String,
        appearance: shared_proto::HeroAppearance,
    ) {
        let mut notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)> = Vec::new();
        {
            let mut st = self.inner.lock().unwrap();
            let Some(map_id) = st.char_map.get(&char_id).cloned() else {
                return;
            };
            if let Some(scene) = st.scenes.get_mut(&map_id) {
                let Some(updated_summary) = scene.entities.get_mut(&char_id).map(|ent| {
                    ent.summary.class_id = class_id;
                    ent.summary.sect_chosen = sect_chosen;
                    ent.summary.hero_asset_id = hero_asset_id;
                    ent.summary.appearance = appearance;
                    ent.summary.clone()
                }) else {
                    return;
                };
                let cell = cell_of(updated_summary.pos_x, updated_summary.pos_y);
                let neighbors = scene.neighbors_of_cell(cell.0, cell.1, char_id);
                for nid in neighbors {
                    if let Some(n) = scene.entities.get(&nid) {
                        notifications.push((
                            n.outbound.clone(),
                            ServerMsg::AoiSync {
                                map_id: map_id.clone(),
                                entered: vec![updated_summary.clone()],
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

    /// Send an outbound `ServerMsg` directly to an online character placed in the world.
    pub fn send_to_char(&self, char_id: u64, msg: ServerMsg) -> bool {
        let tx = {
            let st = self.inner.lock().unwrap();
            st.char_map
                .get(&char_id)
                .and_then(|mid| st.scenes.get(mid))
                .and_then(|scene| scene.entities.get(&char_id))
                .map(|ent| ent.outbound.clone())
        };
        if let Some(sender) = tx {
            sender.try_send(OutboundCommand::Send(msg)).is_ok()
        } else {
            false
        }
    }
}
