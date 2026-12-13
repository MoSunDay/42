//! 10-Map + 24-Expansion Scene Manager with 9-cell spatial grid AOI (`CELL_SIZE = 16`),
//! live territory ownership, potential aura, battle locks, and 5-member party trail synchronization.

mod movement;
mod party_sync;
mod pvp_lock;
mod queries;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use game_data::{ExpansionMapSpec, GameData, MapSpec};
use shared_proto::{EntitySummary, ServerMsg};
use tokio::sync::mpsc;
use xianforge_core::maps_core::MapData;
use xianforge_core::parse_json;

use crate::db::{Database, DbError};
use crate::net::session::OutboundCommand;

pub const MAP_WIDTH: u16 = 120;
pub const MAP_HEIGHT: u16 = 120;
pub const AOI_CELL_SIZE: u16 = 16;
pub const DEFAULT_SPAWN_X: u16 = 10;
pub const DEFAULT_SPAWN_Y: u16 = 10;

fn embedded_map_json(grid_id: &str) -> Option<&'static str> {
    match grid_id {
        "map_changan_city" => Some(include_str!("../../../../assets/maps/map_changan_city.json")),
        "map_qingqiu_taolin" => Some(include_str!("../../../../assets/maps/map_qingqiu_taolin.json")),
        "map_baicao_valley" => Some(include_str!("../../../../assets/maps/map_baicao_valley.json")),
        "map_mozhu_manor" => Some(include_str!("../../../../assets/maps/map_mozhu_manor.json")),
        "map_canglan_palace" => Some(include_str!("../../../../assets/maps/map_canglan_palace.json")),
        "map_jianzhong_pvp" => Some(include_str!("../../../../assets/maps/map_jianzhong_pvp.json")),
        "map_leize_pvp" => Some(include_str!("../../../../assets/maps/map_leize_pvp.json")),
        "map_kunlun_pvp" => Some(include_str!("../../../../assets/maps/map_kunlun_pvp.json")),
        "map_huoshan_pvp" => Some(include_str!("../../../../assets/maps/map_huoshan_pvp.json")),
        "map_youming_pvp" => Some(include_str!("../../../../assets/maps/map_youming_pvp.json")),
        _ => None,
    }
}

fn load_embedded_map_grid(grid_id: &str) -> Option<MapData> {
    let raw = embedded_map_json(grid_id)?;
    let val = parse_json(raw).ok()?;
    MapData::from_value(&val).ok()
}

fn load_map_grid_for_server(grid_id: &str) -> Option<MapData> {
    if let Some(md) = load_embedded_map_grid(grid_id) {
        return Some(md);
    }
    let file_name = format!("{grid_id}.json");
    let candidates = [
        Path::new("assets/maps_ext").join(&file_name),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/maps_ext")
            .join(&file_name),
    ];
    for path in candidates {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(val) = parse_json(&raw) {
                if let Ok(md) = MapData::from_value(&val) {
                    return Some(md);
                }
            }
        }
    }
    None
}

fn expansion_to_map_spec(em: &ExpansionMapSpec) -> MapSpec {
    MapSpec {
        id: em.id.clone(),
        name: em.name.clone(),
        is_pvp: em.is_pvp,
        conquerable: false,
        is_main_city: false,
        bgm_asset_id: em.bgm_asset_id.clone(),
        map_grid_id: em.map_grid_id.clone(),
        landmark_asset_ids: Vec::new(),
        featured_drops: Vec::new(),
    }
}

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
pub(super) struct ResidentEntity {
    pub(super) summary: EntitySummary,
    pub(super) outbound: mpsc::Sender<OutboundCommand>,
}

pub(super) struct MapScene {
    pub(super) spec: MapSpec,
    pub(super) is_world_map: bool,
    pub(super) grid: Option<MapData>,
    pub(super) owner_guild_id: Option<u64>,
    pub(super) owner_guild_name: Option<String>,
    pub(super) entities: HashMap<u64, ResidentEntity>,
    pub(super) cells: HashMap<(u16, u16), HashSet<u64>>,
}

impl MapScene {
    fn new(
        spec: MapSpec,
        is_world_map: bool,
        owner_guild_id: Option<u64>,
        owner_guild_name: Option<String>,
    ) -> Self {
        let grid = load_map_grid_for_server(&spec.map_grid_id);
        Self {
            spec,
            is_world_map,
            grid,
            owner_guild_id,
            owner_guild_name,
            entities: HashMap::new(),
            cells: HashMap::new(),
        }
    }

    pub(super) fn primary_spawn(&self) -> (u16, u16) {
        if let Some(ref g) = self.grid {
            if let Some(mk) = g.markers.iter().find(|m| m.kind == "spawn") {
                return (mk.x as u16, mk.y as u16);
            }
            for y in 0..g.height {
                for x in 0..g.width {
                    if g.is_walkable(x, y) {
                        return (x as u16, y as u16);
                    }
                }
            }
        }
        (DEFAULT_SPAWN_X, DEFAULT_SPAWN_Y)
    }

    pub(super) fn neighbors_of_cell(&self, cx: u16, cy: u16, exclude_char_id: u64) -> HashSet<u64> {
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

    pub(super) fn insert_into_cell(&mut self, char_id: u64, cell: (u16, u16)) {
        self.cells.entry(cell).or_default().insert(char_id);
    }

    pub(super) fn remove_from_cell(&mut self, char_id: u64, cell: (u16, u16)) {
        if let Some(set) = self.cells.get_mut(&cell) {
            set.remove(&char_id);
            if set.is_empty() {
                self.cells.remove(&cell);
            }
        }
    }

    pub(super) fn is_owner_guild(&self, guild_id: Option<u64>) -> bool {
        self.owner_guild_id.is_some() && self.owner_guild_id == guild_id
    }
}

pub(super) struct WorldInner {
    pub(super) scenes: HashMap<String, MapScene>,
    pub(super) grid_to_map_id: HashMap<String, String>,
    pub(super) char_map: HashMap<u64, String>,
    pub(super) enforce_map_walkable: bool,
}

/// Thread-safe authoritative world manager hosting all 10 maps and spatial AOI broadcasting.
pub struct WorldManager {
    pub(super) inner: Mutex<WorldInner>,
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

        let total_maps = data.maps.maps.len() + data.maps.expansion_maps.len();
        let mut scenes = HashMap::with_capacity(total_maps);
        let mut grid_to_map_id = HashMap::with_capacity(total_maps);
        for spec in &data.maps.maps {
            let (gid, gname) = ownership
                .get(&spec.id)
                .map(|(id, name)| (Some(*id), Some(name.clone())))
                .unwrap_or((None, None));
            grid_to_map_id.insert(spec.map_grid_id.clone(), spec.id.clone());
            scenes.insert(
                spec.id.clone(),
                MapScene::new(spec.clone(), true, gid, gname),
            );
        }
        for em in &data.maps.expansion_maps {
            grid_to_map_id.insert(em.map_grid_id.clone(), em.id.clone());
            scenes.insert(
                em.id.clone(),
                MapScene::new(expansion_to_map_spec(em), false, None, None),
            );
        }

        Ok(Self {
            inner: Mutex::new(WorldInner {
                scenes,
                grid_to_map_id,
                char_map: HashMap::new(),
                enforce_map_walkable: false,
            }),
        })
    }
}

pub(super) fn dispatch_notifications(notifications: Vec<(mpsc::Sender<OutboundCommand>, ServerMsg)>) {
    for (tx, msg) in notifications {
        let _ = tx.try_send(OutboundCommand::Send(msg));
    }
}
