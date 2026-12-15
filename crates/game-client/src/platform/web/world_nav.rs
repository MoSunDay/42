//! World click-to-move raycasting, NPC/portal auto-walk, teleportation & 8-way pathfinding.

use shared_proto::ClientMsg;
use wasm_bindgen::prelude::*;
use xianforge_core::core::math3d::Vec3;

use crate::platform::{PlatformTransport, TransportState};
use crate::render_core::Camera25D;
use crate::scene_layout::{
    clamp_camera_to_map, find_smooth_world_path, map_spawn_tile, tile_to_world, world_to_tile_f32,
    TILE_WORLD_SIZE,
};

use super::transport::PendingWorldInteraction;
use super::WasmBrowserClient;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Snap the player avatar to an authoritative server map & tile (called on `MapEntered`).
    /// If the server tile falls on an obstacle/out-of-bounds of the real map grid, clamps smoothly
    /// to the map's canonical walkable spawn tile and syncs back to the server!
    pub fn teleport_player_tile(&mut self, map_id: &str, tile_x: u16, tile_y: u16) -> String {
        self.ensure_map_loaded(map_id);
        let (final_tx, final_ty) = if let Some(ref map) = self.active_map {
            let ux = tile_x as usize;
            let uy = tile_y as usize;
            if map.is_walkable(ux, uy) {
                (ux, uy)
            } else {
                map_spawn_tile(map)
            }
        } else {
            (tile_x as usize, tile_y as usize)
        };

        let (wx, wz) = tile_to_world(final_tx as f32, final_ty as f32);
        self.player_wx = wx;
        self.player_wz = wz;
        self.walk_path.clear();
        self.walk_dest_marker = None;
        self.is_walking = false;
        self.pending_interaction = None;
        self.arrived_interaction = None;
        self.peers.clear();
        self.last_sent_tile = (final_tx as u16, final_ty as u16);

        let sy = self.surface_y_at_world(wx, wz);
        let mut cam_tgt = Vec3::new(wx, sy + 0.55, wz);
        if let Some(ref map) = self.active_map {
            cam_tgt = clamp_camera_to_map(cam_tgt, map);
        }
        self.camera = Camera25D::world_turn_based(cam_tgt, self.world_zoom);

        // If we had to clamp away from an unwalkable spawn cell, sync the valid tile to server
        if (final_tx as u16, final_ty as u16) != (tile_x, tile_y) {
            if let Some(tr) = self.transport.as_mut() {
                if tr.state() == TransportState::Connected {
                    let _ = tr.send(&ClientMsg::MoveTo {
                        x: final_tx as u16,
                        y: final_ty as u16,
                    });
                }
            }
        }

        serde_json::json!({
            "tile_x": final_tx,
            "tile_y": final_ty,
        })
        .to_string()
    }

    /// Set continuous WASD / Arrow movement input vector (`dx, dz ∈ [-1, 1]`).
    pub fn set_move_input(&mut self, dx: f32, dz: f32) {
        self.wasd_dir = (dx.clamp(-1.0, 1.0), dz.clamp(-1.0, 1.0));
        if dx.abs() > 0.01 || dz.abs() > 0.01 {
            self.walk_path.clear();
            self.walk_dest_marker = None;
            self.pending_interaction = None;
        }
    }

    /// Walk smoothly to a clicked NPC nameplate and interact upon arrival (or immediately if adjacent).
    pub fn walk_to_npc(&mut self, label: &str, asset_id: &str, tile_x: u16, tile_y: u16) -> String {
        if self.scene_state.mode != "world" || self.in_battle {
            return "{}".to_string();
        }
        let (wx, wz) = tile_to_world(tile_x as f32, tile_y as f32);
        let dist = ((wx - self.player_wx).powi(2) + (wz - self.player_wz).powi(2)).sqrt();
        if dist <= TILE_WORLD_SIZE * 2.2 {
            self.walk_path.clear();
            self.walk_dest_marker = None;
            self.pending_interaction = None;
            self.arrived_interaction = Some(PendingWorldInteraction::Npc {
                label: label.to_string(),
                asset_id: asset_id.to_string(),
                wx,
                wz,
            });
            return serde_json::json!({
                "kind": "npc_ready",
                "label": label,
                "asset_id": asset_id,
            })
            .to_string();
        }
        self.pending_interaction = Some(PendingWorldInteraction::Npc {
            label: label.to_string(),
            asset_id: asset_id.to_string(),
            wx,
            wz,
        });
        let _ = self.start_world_path((wx, wz));
        serde_json::json!({
            "kind": "npc_walk",
            "label": label,
            "asset_id": asset_id,
        })
        .to_string()
    }

    /// Walk smoothly to a clicked Portal nameplate and teleport upon arrival (or immediately if adjacent).
    pub fn walk_to_portal(
        &mut self,
        label: &str,
        target_map_id: &str,
        tile_x: u16,
        tile_y: u16,
    ) -> String {
        if self.scene_state.mode != "world" || self.in_battle {
            return "{}".to_string();
        }
        let (wx, wz) = tile_to_world(tile_x as f32, tile_y as f32);
        let dist = ((wx - self.player_wx).powi(2) + (wz - self.player_wz).powi(2)).sqrt();
        if dist <= TILE_WORLD_SIZE * 1.6 {
            self.walk_path.clear();
            self.walk_dest_marker = None;
            self.pending_interaction = None;
            return serde_json::json!({
                "kind": "portal_ready",
                "label": label,
                "target_map_id": target_map_id,
            })
            .to_string();
        }
        self.pending_interaction = Some(PendingWorldInteraction::Portal {
            label: label.to_string(),
            target_map_id: target_map_id.to_string(),
            wx,
            wz,
        });
        let _ = self.start_world_path((wx, wz));
        serde_json::json!({
            "kind": "portal_walk",
            "label": label,
            "target_map_id": target_map_id,
        })
        .to_string()
    }

    /// Pathfind smoothly to an explicit tile coordinate (used by clicking the Minimap).
    pub fn walk_to_tile(&mut self, tile_x: u16, tile_y: u16) -> String {
        if self.scene_state.mode != "world" || self.in_battle {
            return "{}".to_string();
        }
        let target_w = tile_to_world(tile_x as f32, tile_y as f32);
        self.pending_interaction = None;
        self.start_world_path(target_w)
    }


    /// Classic 2.5D MMO Left-Click on World Canvas:
    /// - Checks AOI Players, NPCs, and Portals first (when `!is_drag_hold`)
    /// - Otherwise raycasts onto terrain surface and runs 8-way smoothed pathfinding!
    pub fn click_world_canvas(&mut self, norm_x: f32, norm_y: f32, is_drag_hold: bool) -> String {
        if self.scene_state.mode != "world" || self.in_battle {
            return "{}".to_string();
        }
        let w = self.surface_config.width;
        let h = self.surface_config.height;

        if !is_drag_hold {
            // 0. Pick hourly guaranteed Bing+ visible spawn on L01
            if let Some(hit_json) = super::pet_realm_bridge::try_pick_pet_realm_spawn_click(self, norm_x, norm_y) {
                return hit_json;
            }
            // 1. Pick other AOI player
            let mut best_peer: Option<(f32, u64, String)> = None;
            for peer in self.peers.values() {
                let py = self.surface_y_at_world(peer.wx, peer.wz);
                if let Some([pu, pv]) = self
                    .camera
                    .project_to_norm(Vec3::new(peer.wx, py + 0.9, peer.wz), w, h)
                {
                    let d = ((pu - norm_x).powi(2) + (pv - norm_y).powi(2)).sqrt();
                    if d < 0.042 && best_peer.as_ref().is_none_or(|b| d < b.0) {
                        best_peer = Some((d, peer.char_id, peer.name.clone()));
                    }
                }
            }
            if let Some((_, char_id, name)) = best_peer {
                return serde_json::json!({
                    "kind": "player",
                    "char_id": char_id,
                    "name": name,
                })
                .to_string();
            }

            // 2. Pick NPC or Portal on the active MapData
            if let Some(ref map) = self.active_map {
                let mut best_npc: Option<(f32, String, String, f32, f32)> = None;
                for npc in self.game_data.npcs_on_map(&self.active_map_id) {
                    let (wx, wz) = tile_to_world(npc.pos_x as f32, npc.pos_y as f32);
                    let wy = map.sample_surface_height(npc.pos_x as f32, npc.pos_y as f32);
                    if let Some([pu, pv]) = self
                        .camera
                        .project_to_norm(Vec3::new(wx, wy + 0.9, wz), w, h)
                    {
                        let d = ((pu - norm_x).powi(2) + (pv - norm_y).powi(2)).sqrt();
                        if d < 0.048 && best_npc.as_ref().is_none_or(|b| d < b.0) {
                            best_npc = Some((
                                d,
                                npc.name.clone(),
                                npc.fixed_appearance.fallback_asset_id.clone(),
                                wx,
                                wz,
                            ));
                        }
                    }
                }
                for prop in &map.props {
                    if !prop.asset_id.starts_with("npc_") && !prop.label.contains("炼灵古炉") {
                        continue;
                    }
                    let (wx, wz) = tile_to_world(prop.x as f32, prop.y as f32);
                    let wy = map.sample_surface_height(prop.x as f32, prop.y as f32);
                    if let Some([pu, pv]) = self
                        .camera
                        .project_to_norm(Vec3::new(wx, wy + 0.9, wz), w, h)
                    {
                        let d = ((pu - norm_x).powi(2) + (pv - norm_y).powi(2)).sqrt();
                        if d < 0.045 && best_npc.as_ref().is_none_or(|b| d < b.0) {
                            best_npc =
                                Some((d, prop.label.clone(), prop.asset_id.clone(), wx, wz));
                        }
                    }
                }
                if let Some((_, label, asset_id, wx, wz)) = best_npc {
                    let dist = ((wx - self.player_wx).powi(2) + (wz - self.player_wz).powi(2)).sqrt();
                    if dist <= TILE_WORLD_SIZE * 1.9 {
                        self.walk_path.clear();
                        self.walk_dest_marker = None;
                        self.pending_interaction = None;
                        self.arrived_interaction = Some(PendingWorldInteraction::Npc {
                            label: label.clone(),
                            asset_id: asset_id.clone(),
                            wx,
                            wz,
                        });
                        return serde_json::json!({
                            "kind": "npc_ready",
                            "label": label,
                            "asset_id": asset_id,
                        })
                        .to_string();
                    }
                    self.pending_interaction = Some(PendingWorldInteraction::Npc {
                        label: label.clone(),
                        asset_id: asset_id.clone(),
                        wx,
                        wz,
                    });
                    let _ = self.start_world_path((wx, wz));
                    return serde_json::json!({
                        "kind": "npc_walk",
                        "label": label,
                        "asset_id": asset_id,
                    })
                    .to_string();
                }

                let mut best_portal: Option<(f32, String, String, f32, f32)> = None;
                for mk in &map.markers {
                    if mk.kind != "portal" {
                        continue;
                    }
                    let (wx, wz) = tile_to_world(mk.x as f32, mk.y as f32);
                    let wy = map.sample_surface_height(mk.x as f32, mk.y as f32);
                    if let Some([pu, pv]) = self
                        .camera
                        .project_to_norm(Vec3::new(wx, wy + 0.65, wz), w, h)
                    {
                        let d = ((pu - norm_x).powi(2) + (pv - norm_y).powi(2)).sqrt();
                        if d < 0.05 && best_portal.as_ref().is_none_or(|b| d < b.0) {
                            if let Some(target_mid) =
                                self.resolve_portal_target_map_id(&mk.target_map)
                            {
                                best_portal =
                                    Some((d, mk.label.clone(), target_mid, wx, wz));
                            }
                        }
                    }
                }
                if let Some((_, label, target_map_id, wx, wz)) = best_portal {
                    let dist = ((wx - self.player_wx).powi(2) + (wz - self.player_wz).powi(2)).sqrt();
                    if dist <= TILE_WORLD_SIZE * 1.35 {
                        self.walk_path.clear();
                        self.walk_dest_marker = None;
                        self.pending_interaction = None;
                        return serde_json::json!({
                            "kind": "portal_ready",
                            "label": label,
                            "target_map_id": target_map_id,
                        })
                        .to_string();
                    }
                    self.pending_interaction = Some(PendingWorldInteraction::Portal {
                        label: label.clone(),
                        target_map_id: target_map_id.clone(),
                        wx,
                        wz,
                    });
                    let _ = self.start_world_path((wx, wz));
                    return serde_json::json!({
                        "kind": "portal_walk",
                        "label": label,
                        "target_map_id": target_map_id,
                    })
                    .to_string();
                }
            }
        }

        // 3. Ground click -> elevation-aware 3D heightfield raycast & smooth 8-way pathfinding
        self.pending_interaction = None;
        let hit = self.camera.raycast_terrain_surface(norm_x, norm_y, w, h, |wx, wz| {
            self.surface_y_at_world(wx, wz)
        });
        self.start_world_path((hit.x, hit.z))
    }

}

impl WasmBrowserClient {
    pub(super) fn start_world_path(&mut self, goal_world: (f32, f32)) -> String {
        let path = if let Some(ref map) = self.active_map {
            find_smooth_world_path(map, (self.player_wx, self.player_wz), goal_world)
        } else {
            vec![goal_world]
        };

        self.walk_path.clear();
        if let Some(&last) = path.last() {
            for pt in path {
                self.walk_path.push_back(pt);
            }
            self.walk_dest_marker = Some(last);
            let (tx, ty) = world_to_tile_f32(last.0, last.1);
            serde_json::json!({
                "kind": "move",
                "reachable": true,
                "tile_x": tx.round().max(0.0) as u16,
                "tile_y": ty.round().max(0.0) as u16,
            })
            .to_string()
        } else {
            self.walk_dest_marker = None;
            serde_json::json!({
                "kind": "blocked",
                "reachable": false,
            })
            .to_string()
        }
    }
}
