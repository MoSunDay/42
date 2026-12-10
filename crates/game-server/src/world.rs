//! 10-Map Scene Manager (`M01`–`M10`, strictly 5 Safe + 5 Conquerable PVP) with
//! 9-cell spatial grid AOI (`CELL_SIZE = 16`, O(1) neighborhood lookup) and live
//! territory ownership / potential aura / battle state synchronization.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use game_data::{GameData, MapSpec};
use rusqlite::{params, OptionalExtension};
use shared_proto::{EntitySummary, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;

use crate::db::{now_unix_ms, Database, DbError};
use crate::net::session::OutboundCommand;

pub const MAP_WIDTH: u16 = 120;
pub const MAP_HEIGHT: u16 = 120;
pub const AOI_CELL_SIZE: u16 = 16;
pub const DEFAULT_SPAWN_X: u16 = 10;
pub const DEFAULT_SPAWN_Y: u16 = 10;

#[inline]
pub fn cell_of(x: u16, y: u16) -> (u16, u16) {
    (x / AOI_CELL_SIZE, y / AOI_CELL_SIZE)
}

#[derive(Debug, Clone)]
pub struct MapMetadata {
    pub map_id: String,
    pub name: String,
    pub is_pvp: bool,
    pub conquerable: bool,
    pub owner_guild_id: Option<u64>,
    pub owner_guild_name: Option<String>,
}

#[derive(Debug, Clone)]
struct ResidentEntity {
    summary: EntitySummary,
    outbound: mpsc::Sender<OutboundCommand>,
}

struct MapScene {
    spec: MapSpec,
    owner_guild_id: Option<u64>,
    owner_guild_name: Option<String>,
    entities: HashMap<u64, ResidentEntity>,
    cells: HashMap<(u16, u16), HashSet<u64>>,
}

impl MapScene {
    fn new(spec: MapSpec, owner_guild_id: Option<u64>, owner_guild_name: Option<String>) -> Self {
        Self {
            spec,
            owner_guild_id,
            owner_guild_name,
            entities: HashMap::new(),
            cells: HashMap::new(),
        }
    }

    fn neighbors_of_cell(&self, cx: u16, cy: u16, exclude_char_id: u64) -> HashSet<u64> {
        let mut out = HashSet::new();
        let min_x = cx.saturating_sub(1);
        let max_x = cx.saturating_add(1);
        let min_y = cy.saturating_sub(1);
        let max_y = cy.saturating_add(1);
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                if let Some(ids) = self.cells.get(&(x, y)) {
                    for &id in ids {
                        if id != exclude_char_id {
                            out.insert(id);
                        }
                    }
                }
            }
        }
        out
    }

    fn insert_into_cell(&mut self, char_id: u64, cell: (u16, u16)) {
        self.cells.entry(cell).or_default().insert(char_id);
    }

    fn remove_from_cell(&mut self, char_id: u64, cell: (u16, u16)) {
        if let Some(set) = self.cells.get_mut(&cell) {
            set.remove(&char_id);
            if set.is_empty() {
                self.cells.remove(&cell);
            }
        }
    }

    fn is_owner_guild(&self, guild_id: Option<u64>) -> bool {
        self.owner_guild_id.is_some() && self.owner_guild_id == guild_id
    }
}

struct WorldInner {
    scenes: HashMap<String, MapScene>,
    char_map: HashMap<u64, String>,
}

/// Thread-safe authoritative world manager hosting all 10 maps and spatial AOI broadcasting.
pub struct WorldManager {
    inner: Mutex<WorldInner>,
}

impl WorldManager {
    /// Initialize all 10 maps from `GameData` and hydrate conqueror guild ownership from SQLite.
    pub fn new(data: &GameData, db: &Database) -> Result<Self, DbError> {
        let ownership: HashMap<String, (u64, String)> = db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT t.map_id, t.owner_guild_id, g.name
                 FROM map_territories t
                 JOIN guilds g ON g.guild_id = t.owner_guild_id
                 WHERE t.owner_guild_id IS NOT NULL",
            )?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        (r.get::<_, i64>(1)? as u64, r.get::<_, String>(2)?),
                    ))
                })?
                .collect::<Result<HashMap<_, _>, _>>()?;
            Ok(rows)
        })?;

        let mut scenes = HashMap::with_capacity(data.maps.maps.len());
        for spec in &data.maps.maps {
            let (gid, gname) = ownership
                .get(&spec.id)
                .map(|(id, name)| (Some(*id), Some(name.clone())))
                .unwrap_or((None, None));
            scenes.insert(spec.id.clone(), MapScene::new(spec.clone(), gid, gname));
        }

        Ok(Self {
            inner: Mutex::new(WorldInner {
                scenes,
                char_map: HashMap::new(),
            }),
        })
    }

    /// Return immutable metadata for all 10 maps (useful for map guide & territory checks).
    pub fn list_maps(&self) -> Vec<MapMetadata> {
        let st = self.inner.lock().unwrap();
        let mut out: Vec<MapMetadata> = st
            .scenes
            .values()
            .map(|s| MapMetadata {
                map_id: s.spec.id.clone(),
                name: s.spec.name.clone(),
                is_pvp: s.spec.is_pvp,
                conquerable: s.spec.conquerable,
                owner_guild_id: s.owner_guild_id,
                owner_guild_name: s.owner_guild_name.clone(),
            })
            .collect();
        out.sort_by(|a, b| a.map_id.cmp(&b.map_id));
        out
    }

    pub fn get_map_metadata(&self, map_id: &str) -> Option<MapMetadata> {
        let st = self.inner.lock().unwrap();
        st.scenes.get(map_id).map(|s| MapMetadata {
            map_id: s.spec.id.clone(),
            name: s.spec.name.clone(),
            is_pvp: s.spec.is_pvp,
            conquerable: s.spec.conquerable,
            owner_guild_id: s.owner_guild_id,
            owner_guild_name: s.owner_guild_name.clone(),
        })
    }

    /// Update a conquerable PVP map's owning guild (in memory + optional SQLite persistence) and
    /// refresh `is_map_owner_guild` flags for all resident entities on that map.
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
            let (px, py) = spawn_pos.unwrap_or((DEFAULT_SPAWN_X, DEFAULT_SPAWN_Y));
            let px = px.min(MAP_WIDTH - 1);
            let py = py.min(MAP_HEIGHT - 1);
            entity.pos_x = px;
            entity.pos_y = py;

            let scene = st.scenes.get_mut(target_map_id).unwrap();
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
            let Some(scene) = st.scenes.get_mut(&map_id) else {
                return Err(GameErrorCode::MapNotFound);
            };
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

    /// Query a character's current live map and `EntitySummary` (for PVP / activity interceptors).
    pub fn get_entity(&self, char_id: u64) -> Option<(String, EntitySummary)> {
        let st = self.inner.lock().unwrap();
        let map_id = st.char_map.get(&char_id)?;
        let scene = st.scenes.get(map_id)?;
        let ent = scene.entities.get(&char_id)?;
        Some((map_id.clone(), ent.summary.clone()))
    }

    pub fn map_entity_count(&self, map_id: &str) -> usize {
        let st = self.inner.lock().unwrap();
        st.scenes
            .get(map_id)
            .map(|s| s.entities.len())
            .unwrap_or(0)
    }

    pub fn online_entity_count(&self) -> usize {
        self.inner.lock().unwrap().char_map.len()
    }

    /// Persist a character's map and coordinates to SQLite.
    pub fn persist_location(
        db: &Database,
        char_id: u64,
        map_id: &str,
        pos_x: u16,
        pos_y: u16,
    ) -> Result<(), DbError> {
        db.with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE characters SET map_id = ?1, pos_x = ?2, pos_y = ?3 WHERE char_id = ?4",
                params![map_id, pos_x as i64, pos_y as i64, char_id as i64],
            )?;
            Ok(())
        })
    }

    /// Hydrate an `EntitySummary` from SQLite for entering a map.
    pub fn load_entity_summary(
        db: &Database,
        data: &GameData,
        char_id: u64,
    ) -> Result<EntitySummary, DbError> {
        let ch = db
            .get_character(char_id as i64)?
            .ok_or_else(|| DbError::rejected(GameErrorCode::CharacterNotFound, "character not found"))?;
        let class_id = crate::auth::parse_class_id(&ch.class_id)?;
        let hero_asset_id = data
            .class(class_id)
            .map(|c| c.hero_asset_id.clone())
            .unwrap_or_else(|| "hero_jianxiake".to_string());
        let (guild_name, has_potential_aura) = db.with_conn(|conn| {
            let gname: Option<String> = match ch.guild_id {
                Some(gid) => conn
                    .query_row("SELECT name FROM guilds WHERE guild_id = ?1", [gid], |r| {
                        r.get(0)
                    })
                    .optional()?,
                None => None,
            };
            let pot_cnt: i64 = conn.query_row(
                "SELECT COUNT(1) FROM items_equipment
                 WHERE owner_char_id = ?1 AND location = 'equipped' AND potential_active = 1",
                [char_id as i64],
                |r| r.get(0),
            )?;
            Ok((gname, pot_cnt > 0))
        })?;
        Ok(EntitySummary {
            char_id,
            name: ch.name,
            class_id,
            hero_asset_id,
            pos_x: ch.pos_x as u16,
            pos_y: ch.pos_y as u16,
            guild_id: ch.guild_id.map(|g| g as u64),
            guild_name,
            is_map_owner_guild: false,
            in_battle: false,
            has_potential_aura,
        })
    }
}

fn dispatch_notifications(notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)>) {
    for (tx, msg) in notifications {
        let _ = tx.try_send(OutboundCommand::Send(msg));
    }
}
