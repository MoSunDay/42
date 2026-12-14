//! World map metadata, walkability, portal, pathfinding, entity lookup & persistence helpers.

use game_data::GameData;
use crate::db::{params, OptionalExtension};
use shared_proto::{EntitySummary, EquippedAppearanceEntry, GameErrorCode, ServerMsg};
use tokio::sync::mpsc;
use xianforge_core::maps_core::find_walkable_path;

use crate::db::{Database, DbError};
use crate::net::session::OutboundCommand;

use super::{MapMetadata, WorldManager, MAP_HEIGHT, MAP_WIDTH};

impl WorldManager {
    pub fn set_enforce_map_walkable(&self, enforce: bool) {
        self.inner.lock().unwrap().enforce_map_walkable = enforce;
    }

    /// Return authoritative MapData v2 grid dimensions `(width, height)` for `map_id`.
    pub fn map_dimensions(&self, map_id: &str) -> Option<(u16, u16)> {
        let st = self.inner.lock().unwrap();
        let g = st.scenes.get(map_id)?.grid.as_ref()?;
        Some((g.width as u16, g.height as u16))
    }

    /// Return authoritative primary spawn tile `(x, y)` from the map's MapData v2 grid.
    pub fn primary_spawn(&self, map_id: &str) -> Option<(u16, u16)> {
        let st = self.inner.lock().unwrap();
        st.scenes.get(map_id).map(|s| s.primary_spawn())
    }

    /// Check whether `(x, y)` is walkable on `map_id`'s authoritative MapData v2 collision grid.
    pub fn is_grid_walkable(&self, map_id: &str, x: u16, y: u16) -> bool {
        let st = self.inner.lock().unwrap();
        let Some(scene) = st.scenes.get(map_id) else {
            return false;
        };
        match &scene.grid {
            Some(g) => g.is_walkable(x as usize, y as usize),
            None => x < MAP_WIDTH && y < MAP_HEIGHT,
        }
    }

    /// Return all MapData v2 region kinds covering `(x, y)` on `map_id`.
    pub fn region_kinds_at(&self, map_id: &str, x: u16, y: u16) -> Vec<String> {
        let st = self.inner.lock().unwrap();
        let Some(grid) = st.scenes.get(map_id).and_then(|s| s.grid.as_ref()) else {
            return Vec::new();
        };
        let ux = x as usize;
        let uy = y as usize;
        grid.regions
            .iter()
            .filter(|r| ux >= r.x && ux < r.x + r.w && uy >= r.y && uy < r.y + r.h)
            .map(|r| r.kind.clone())
            .collect()
    }

    /// Return integer elevation layer (`0..=5`) at `(x, y)` on `map_id`.
    pub fn tile_elevation(&self, map_id: &str, x: u16, y: u16) -> u8 {
        let st = self.inner.lock().unwrap();
        st.scenes
            .get(map_id)
            .and_then(|s| s.grid.as_ref())
            .map(|g| g.elevation_at(x as usize, y as usize))
            .unwrap_or(1)
    }

    /// Check whether `(x, y)` lies within any portal marker's trigger radius on `map_id`, returning
    /// `(target_server_map_id, optional_landing_xy)`.
    pub fn portal_at(&self, map_id: &str, x: u16, y: u16) -> Option<(String, Option<(u16, u16)>)> {
        let st = self.inner.lock().unwrap();
        let g = st.scenes.get(map_id)?.grid.as_ref()?;
        for mk in &g.markers {
            if mk.kind != "portal" {
                continue;
            }
            let r = (mk.radius.max(1)) as f32;
            let dx = x as f32 - mk.x as f32;
            let dy = y as f32 - mk.y as f32;
            if dx * dx + dy * dy <= r * r {
                if mk.target_map.is_empty() {
                    continue;
                }
                let target_grid = mk.target_map.as_str();
                let target_server_id = st
                    .grid_to_map_id
                    .get(target_grid)
                    .cloned()
                    .unwrap_or_else(|| target_grid.to_string());
                let landing = match (mk.target_x, mk.target_y) {
                    (Some(tx), Some(ty)) => Some((tx as u16, ty as u16)),
                    _ => st.scenes.get(&target_server_id).map(|s| s.primary_spawn()),
                };
                return Some((target_server_id, landing));
            }
        }
        None
    }

    /// Compute an authoritative 8-direction elevation-safe weighted A* path on `map_id`.
    pub fn find_server_path(
        &self,
        map_id: &str,
        start: (u16, u16),
        goal: (u16, u16),
    ) -> Vec<(u16, u16)> {
        let st = self.inner.lock().unwrap();
        let Some(g) = st.scenes.get(map_id).and_then(|s| s.grid.as_ref()) else {
            return Vec::new();
        };
        find_walkable_path(
            g,
            (start.0 as usize, start.1 as usize),
            (goal.0 as usize, goal.1 as usize),
        )
        .unwrap_or_default()
        .into_iter()
        .map(|(x, y)| (x as u16, y as u16))
        .collect()
    }

    /// Return immutable metadata for the 10 core World Maps (`M01`–`M10`, 5 Safe + 5 PVP).
    pub fn list_maps(&self) -> Vec<MapMetadata> {
        let st = self.inner.lock().unwrap();
        let mut out: Vec<MapMetadata> = st
            .scenes
            .values()
            .filter(|s| s.is_world_map)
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

    /// Return immutable metadata for all 34 authoritative maps (10 World + 24 Expansion Maps).
    pub fn list_all_maps(&self) -> Vec<MapMetadata> {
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

    // Update a conquerable PVP map's owning guild (in memory + optional SQLite persistence) and
    // refresh `is_map_owner_guild` flags for all resident entities on that map.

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
        let sect_chosen = ch.sect_chosen;
        let appearance = crate::char_sect::parse_stored_appearance(&ch.appearance_json, class_id);
        let hero_asset_id = crate::char_sect::resolve_hero_asset_id(
            sect_chosen,
            &ch.appearance_json,
            class_id,
            &appearance,
            data,
        );
        let (guild_name, has_potential_aura, equipped_appearances) = db.with_conn(|conn| {
            let gname: Option<String> = match ch.guild_id {
                Some(gid) => conn
                    .query_row("SELECT name FROM guilds WHERE guild_id = ?1", [gid], |r| {
                        r.get(0)
                    })
                    .optional()?,
                None => None,
            };
            let eq_sql = format!(
                "SELECT {} FROM items_equipment
                 WHERE owner_char_id = ?1 AND location = 'equipped' AND identified = 1
                 ORDER BY item_id ASC",
                crate::db::EQUIPMENT_SELECT_COLS
            );
            let mut stmt = conn.prepare(&eq_sql)?;
            let eq_rows = stmt
                .query_map([char_id as i64], crate::db::equipment_row_from_sql)?
                .collect::<Result<Vec<_>, _>>()?;
            let has_pot = eq_rows.iter().any(|r| r.potential_active);
            let mut apps: Vec<EquippedAppearanceEntry> = Vec::with_capacity(eq_rows.len());
            for r in eq_rows {
                if let (Ok(slot), Ok(grade)) = (
                    crate::auth::parse_equip_slot(&r.slot),
                    crate::db::parse_grade(&r.grade),
                ) {
                    if !r.appearance_id.trim().is_empty() {
                        apps.push(EquippedAppearanceEntry {
                            slot,
                            appearance_id: r.appearance_id,
                            grade,
                            burn_active: r.burn_active,
                        });
                    }
                }
            }
            apps.sort_by_key(|a| a.slot as u8);
            Ok((gname, has_pot, apps))
        })?;
        Ok(EntitySummary {
            char_id,
            name: ch.name,
            class_id,
            sect_chosen,
            hero_asset_id,
            appearance,
            pos_x: ch.pos_x as u16,
            pos_y: ch.pos_y as u16,
            guild_id: ch.guild_id.map(|g| g as u64),
            guild_name,
            is_map_owner_guild: false,
            in_battle: false,
            has_potential_aura,
            party_id: None,
            is_party_leader: false,
            party_follow_index: None,
            equipped_appearances,
        })
    }

    /// Fetch a clone of an online world entity's outbound WebSocket channel (for party broadcasts/transfers).
    /// Broadcast `msg` to every currently resident online entity on `map_id`.
    pub fn broadcast_to_map(&self, map_id: &str, msg: ServerMsg) -> usize {
        let senders: Vec<mpsc::Sender<OutboundCommand>> = {
            let st = self.inner.lock().unwrap();
            let Some(scene) = st.scenes.get(map_id) else {
                return 0;
            };
            scene.entities.values().map(|e| e.outbound.clone()).collect()
        };
        let mut sent = 0usize;
        for tx in senders {
            if tx.try_send(OutboundCommand::Send(msg.clone())).is_ok() {
                sent += 1;
            }
        }
        sent
    }

    /// Broadcast `msg` non-blockingly to EVERY currently online entity across all maps.
    pub fn broadcast_all(&self, msg: ServerMsg) -> usize {
        let senders: Vec<mpsc::Sender<OutboundCommand>> = {
            let st = self.inner.lock().unwrap();
            st.scenes
                .values()
                .flat_map(|scene| scene.entities.values().map(|e| e.outbound.clone()))
                .collect()
        };
        let mut sent = 0usize;
        for tx in senders {
            if tx.try_send(OutboundCommand::Send(msg.clone())).is_ok() {
                sent += 1;
            }
        }
        sent
    }

    /// Broadcast `msg` non-blockingly to a specific set of character IDs.
    pub fn broadcast_to_chars(&self, char_ids: &[u64], msg: ServerMsg) -> usize {
        let senders: Vec<mpsc::Sender<OutboundCommand>> = {
            let st = self.inner.lock().unwrap();
            char_ids
                .iter()
                .filter_map(|cid| {
                    let mid = st.char_map.get(cid)?;
                    st.scenes
                        .get(mid)
                        .and_then(|s| s.entities.get(cid))
                        .map(|e| e.outbound.clone())
                })
                .collect()
        };
        let mut sent = 0usize;
        for tx in senders {
            if tx.try_send(OutboundCommand::Send(msg.clone())).is_ok() {
                sent += 1;
            }
        }
        sent
    }

    pub fn get_outbound_sender(&self, char_id: u64) -> Option<mpsc::Sender<OutboundCommand>> {
        let st = self.inner.lock().unwrap();
        let map_id = st.char_map.get(&char_id)?;
        st.scenes
            .get(map_id)
            .and_then(|s| s.entities.get(&char_id))
            .map(|e| e.outbound.clone())
    }
}
