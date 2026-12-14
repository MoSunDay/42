//! Per-frame world locomotion, click-to-move waypoint traversal, NPC arrival & AOI peer gliding.

use shared_proto::ClientMsg;
use wasm_bindgen::prelude::*;
use xianforge_core::core::math3d::Vec3;

use crate::platform::{PlatformTransport, TransportState};
use crate::render_core::Camera25D;
use crate::scene_layout::{
    can_step_world_point, clamp_camera_to_map, lerp_angle_deg, tile_to_world, world_to_tile_f32,
    HOURLY_SPAWN_ENGAGE_RADIUS_WORLD, PLAYER_WALK_SPEED, TILE_WORLD_SIZE,
};

use super::transport::PendingWorldInteraction;
use super::WasmBrowserClient;

impl WasmBrowserClient {
    pub(super) fn step_world_locomotion(&mut self, dt: f32, time_sec: f32) {
        let (wdx, wdz) = self.wasd_dir;
        let has_wasd = wdx.abs() > 0.01 || wdz.abs() > 0.01;

        if has_wasd {
            let len = (wdx * wdx + wdz * wdz).sqrt().max(1e-4);
            let step_x = (wdx / len) * PLAYER_WALK_SPEED * dt;
            let step_z = (wdz / len) * PLAYER_WALK_SPEED * dt;
            let cand_x = self.player_wx + step_x;
            let cand_z = self.player_wz + step_z;

            let (next_x, next_z) = if let Some(ref map) = self.active_map {
                let can_move_to = |nx: f32, nz: f32| -> bool {
                    can_step_world_point(map, self.player_wx, self.player_wz, nx, nz)
                };
                if can_move_to(cand_x, cand_z) {
                    (cand_x, cand_z)
                } else if can_move_to(cand_x, self.player_wz) {
                    (cand_x, self.player_wz)
                } else if can_move_to(self.player_wx, cand_z) {
                    (self.player_wx, cand_z)
                } else {
                    (self.player_wx, self.player_wz)
                }
            } else {
                (cand_x, cand_z)
            };

            let moved_x = next_x - self.player_wx;
            let moved_z = next_z - self.player_wz;
            let moved_dist = (moved_x * moved_x + moved_z * moved_z).sqrt();
            self.player_wx = next_x;
            self.player_wz = next_z;
            let desired_yaw = wdx.atan2(wdz).to_degrees();
            self.player_yaw_deg = lerp_angle_deg(self.player_yaw_deg, desired_yaw, (16.0 * dt).min(1.0));
            self.is_walking = moved_dist > 1e-4;
        } else if let Some(&(wx, wz)) = self.walk_path.front() {
            let dx = wx - self.player_wx;
            let dz = wz - self.player_wz;
            let dist = (dx * dx + dz * dz).sqrt();
            if dist <= 0.10 {
                self.player_wx = wx;
                self.player_wz = wz;
                self.walk_path.pop_front();
                if self.walk_path.is_empty() {
                    self.walk_dest_marker = None;
                    self.is_walking = false;
                }
            } else {
                let step = (PLAYER_WALK_SPEED * dt).min(dist);
                self.player_wx += (dx / dist) * step;
                self.player_wz += (dz / dist) * step;
                let desired_yaw = dx.atan2(dz).to_degrees();
                self.player_yaw_deg =
                    lerp_angle_deg(self.player_yaw_deg, desired_yaw, (16.0 * dt).min(1.0));
                self.is_walking = true;
            }
        } else {
            self.is_walking = false;
        }

        // Check arrival at a clicked NPC or Portal!
        if let Some(ref pending) = self.pending_interaction {
            let (tx, tz, trigger_r) = match pending {
                PendingWorldInteraction::Npc { wx, wz, .. } => (*wx, *wz, TILE_WORLD_SIZE * 1.75),
                PendingWorldInteraction::Portal { wx, wz, .. } => (*wx, *wz, TILE_WORLD_SIZE * 1.15),
                PendingWorldInteraction::PetRealmSpawn { wx, wz, .. } => (*wx, *wz, HOURLY_SPAWN_ENGAGE_RADIUS_WORLD),
            };
            let d = ((tx - self.player_wx).powi(2) + (tz - self.player_wz).powi(2)).sqrt();
            if d <= trigger_r || self.walk_path.is_empty() {
                self.walk_path.clear();
                self.walk_dest_marker = None;
                self.is_walking = false;
                if d <= trigger_r + TILE_WORLD_SIZE * 0.6 {
                    self.arrived_interaction = self.pending_interaction.take();
                } else {
                    self.pending_interaction = None;
                }
            }
        }

        // Smoothly glide other AOI players toward their authoritative tiles!
        for peer in self.peers.values_mut() {
            let dx = peer.target_wx - peer.wx;
            let dz = peer.target_wz - peer.wz;
            let dist = (dx * dx + dz * dz).sqrt();
            if dist <= 0.06 || dist > 12.0 {
                peer.wx = peer.target_wx;
                peer.wz = peer.target_wz;
                peer.is_walking = false;
            } else {
                let step = (PLAYER_WALK_SPEED * 1.08 * dt).min(dist);
                peer.wx += (dx / dist) * step;
                peer.wz += (dz / dist) * step;
                let desired_yaw = dx.atan2(dz).to_degrees();
                peer.yaw_deg = lerp_angle_deg(peer.yaw_deg, desired_yaw, (14.0 * dt).min(1.0));
                peer.is_walking = true;
            }
        }

        // Smooth camera follow clamped inside real map bounds & elevation-following!
        let self_y = self.surface_y_at_world(self.player_wx, self.player_wz);
        let mut desired_cam = Vec3::new(self.player_wx, self_y + 0.55, self.player_wz);
        if let Some(ref map) = self.active_map {
            desired_cam = clamp_camera_to_map(desired_cam, map);
        }
        let follow_alpha = (9.5 * dt).clamp(0.08, 0.35);
        let next_cam_target = Vec3::new(
            self.camera.target.x + (desired_cam.x - self.camera.target.x) * follow_alpha,
            self.camera.target.y + (desired_cam.y - self.camera.target.y) * follow_alpha,
            self.camera.target.z + (desired_cam.z - self.camera.target.z) * follow_alpha,
        );
        self.camera = Camera25D::world_turn_based(next_cam_target, self.world_zoom);

        // Sync integer tile changes to authoritative game-server over binary `/ws` (~120ms cadence)
        let (max_tx, max_ty) = self
            .active_map
            .as_ref()
            .map(|m| ((m.width.saturating_sub(1)) as f32, (m.height.saturating_sub(1)) as f32))
            .unwrap_or((98.0, 98.0));
        let (ftx, fty) = world_to_tile_f32(self.player_wx, self.player_wz);
        let cur_tile = (
            ftx.round().clamp(0.0, max_tx) as u16,
            fty.round().clamp(0.0, max_ty) as u16,
        );
        let arrived_unsynced = !self.is_walking && cur_tile != self.last_sent_tile;
        if self.scene_state.self_party_follow_index.is_none()
            && ((cur_tile != self.last_sent_tile && (time_sec - self.last_move_sync_sec) >= 0.12)
                || arrived_unsynced)
        {
            if let Some(tr) = self.transport.as_mut() {
                if tr.state() == TransportState::Connected {
                    let _ = tr.send(&ClientMsg::MoveTo {
                        x: cur_tile.0,
                        y: cur_tile.1,
                    });
                    self.last_sent_tile = cur_tile;
                    self.last_move_sync_sec = time_sec;
                }
            }
        }
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Smoothly glide the local character toward an authoritative server party-follow tile
    /// without emitting `ClientMsg::MoveTo` back to the server.
    pub fn follow_server_tile(&mut self, tile_x: u16, tile_y: u16) {
        let (twx, twz) = tile_to_world(tile_x as f32, tile_y as f32);
        let dist = ((twx - self.player_wx).powi(2) + (twz - self.player_wz).powi(2)).sqrt();
        self.last_sent_tile = (tile_x, tile_y);
        self.pending_interaction = None;
        self.walk_dest_marker = None;
        if dist > 12.0 {
            self.walk_path.clear();
            self.player_wx = twx;
            self.player_wz = twz;
            self.is_walking = false;
        } else if dist > 0.08 {
            if self.walk_path.len() > 6 {
                self.walk_path.pop_front();
            }
            self.walk_path.push_back((twx, twz));
        }
    }
}
