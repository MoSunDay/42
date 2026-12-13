//! Real map loading, streaming cache registration, heightfield queries & minimap topology export.

use wasm_bindgen::prelude::*;

use crate::scene_layout::world_to_tile_f32;

use super::WasmBrowserClient;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Resolve any canonical World Map (`M01`–`M10`) or Expansion Map (`S01`–`B02`) ID to its `map_grid_id`.
    pub fn map_grid_id_for_map(&self, map_id: &str) -> Option<String> {
        self.game_data
            .find_any_map_grid_id(map_id)
            .map(|s| s.to_string())
    }

    /// Check whether `map_grid_id` is already resident in WASM memory (Tier-1 core or cached Tier-2 stream).
    pub fn has_map_loaded(&self, map_grid_id: &str) -> bool {
        self.catalog.has_map(map_grid_id)
    }

    /// Register a lazily fetched Tier-2 expansion map JSON into WASM memory & LRU cache.
    pub fn register_map_json(
        &mut self,
        map_grid_id: &str,
        json_text: &str,
    ) -> Result<String, JsValue> {
        let md = self
            .catalog
            .register_streamed_map(map_grid_id, json_text)
            .map_err(|e| JsValue::from_str(&e))?;
        if self
            .game_data
            .find_any_map_grid_id(&self.active_map_id)
            .is_some_and(|gid| gid == map_grid_id)
        {
            self.active_map = Some(md.clone());
        }
        Ok(serde_json::json!({
            "ok": true,
            "map_grid_id": md.id,
            "width": md.width,
            "height": md.height,
            "regions": md.regions.len(),
            "streamed_cached": self.catalog.streamed_map_count(),
        })
        .to_string())
    }


    /// Return current map terrain, elevation, regions, buildings, markers & world topology for Minimap / World Map.
    pub fn map_minimap_json(&self) -> String {
        let Some(ref map) = self.active_map else {
            return "null".to_string();
        };
        let npcs: Vec<_> = map
            .props
            .iter()
            .filter(|p| p.asset_id.starts_with("npc_"))
            .map(|p| {
                serde_json::json!({
                    "x": p.x,
                    "y": p.y,
                    "label": p.label,
                    "asset_id": p.asset_id,
                })
            })
            .collect();
        let buildings: Vec<_> = map
            .props
            .iter()
            .filter(|p| p.blocks && !p.asset_id.starts_with("npc_"))
            .map(|p| [p.x, p.y, p.footprint[0] as usize, p.footprint[1] as usize])
            .collect();
        let portals: Vec<_> = map
            .markers
            .iter()
            .filter(|m| m.kind == "portal")
            .map(|m| {
                serde_json::json!({
                    "x": m.x,
                    "y": m.y,
                    "label": m.label,
                    "target_map_id": self.resolve_portal_target_map_id(&m.target_map),
                })
            })
            .collect();
        let bosses: Vec<_> = map
            .markers
            .iter()
            .filter(|m| m.kind == "boss" || m.kind == "guild_flag")
            .map(|m| {
                serde_json::json!({
                    "x": m.x,
                    "y": m.y,
                    "kind": m.kind,
                    "label": m.label,
                })
            })
            .collect();
        let regions: Vec<_> = map
            .regions
            .iter()
            .map(|r| {
                serde_json::json!({
                    "name": r.name,
                    "x": r.x,
                    "y": r.y,
                    "w": r.w,
                    "h": r.h,
                    "kind": r.kind,
                })
            })
            .collect();
        let mut world_edges: Vec<(String, String)> = Vec::new();
        for ms in &self.game_data.maps.maps {
            if let Ok(md) = self.catalog.load_map(&ms.map_grid_id) {
                for mk in md.markers.iter().filter(|k| k.kind == "portal") {
                    if let Some(tid) = self.resolve_portal_target_map_id(&mk.target_map) {
                        if ms.id < tid && !world_edges.iter().any(|(a, b)| a == &ms.id && b == &tid) {
                            world_edges.push((ms.id.clone(), tid));
                        }
                    }
                }
            }
        }
        serde_json::json!({
            "map_id": self.active_map_id,
            "name": map.name,
            "description": map.description,
            "weather": map.atmosphere.weather,
            "width": map.width,
            "height": map.height,
            "tiles": map.tiles,
            "elevation": map.elevation,
            "walkable": map.walkable,
            "buildings": buildings,
            "regions": regions,
            "npcs": npcs,
            "portals": portals,
            "bosses": bosses,
            "world_edges": world_edges,
        })
        .to_string()
    }

}

impl WasmBrowserClient {
    pub(super) fn ensure_map_loaded(&mut self, map_id: &str) {
        if self.active_map_id == map_id && self.active_map.is_some() {
            return;
        }
        self.active_map_id = map_id.to_string();
        self.active_map = self
            .game_data
            .find_any_map_grid_id(map_id)
            .and_then(|gid| self.catalog.load_map(gid).ok());
    }

    pub(super) fn resolve_portal_target_map_id(&self, grid_id: &str) -> Option<String> {
        if let Some(m) = self
            .game_data
            .maps
            .maps
            .iter()
            .find(|m| m.map_grid_id == grid_id || m.id == grid_id)
        {
            return Some(m.id.clone());
        }
        self.game_data
            .maps
            .expansion_maps
            .iter()
            .find(|m| m.map_grid_id == grid_id || m.id == grid_id)
            .map(|m| m.id.clone())
    }

    #[inline]
    pub(super) fn surface_y_at_world(&self, wx: f32, wz: f32) -> f32 {
        let Some(ref map) = self.active_map else {
            return 0.0;
        };
        let (tx, ty) = world_to_tile_f32(wx, wz);
        map.sample_surface_height(tx, ty)
    }

}
