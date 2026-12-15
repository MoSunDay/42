//! Main 60 FPS WebGPU/WebGL2 frame loop for login showcase, 2.5D world, battle & Skill Dojo.

use game_data::Grade;
use wasm_bindgen::prelude::*;

use xianforge_core::core::math3d::Vec3;

use crate::render_core::{Camera25D, SceneDrawRequest};
use crate::screen_fx::ScreenPostFxFrame;
use crate::scene_layout::{
    append_humanized_npc_draws,
    append_battle_arena_draws, append_pet_realm_hourly_spawn_draws, append_real_map_draws,
    map_clear_rgba, map_theme,
};
use crate::ui::ui_creator_backdrop::paint_xianxia_creator_backdrop;
use crate::ui::ui_creator_stage::CreatorStageMetrics;

use super::WasmBrowserClient;

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Advance locomotion / battle playback & render one live 60 FPS frame matching `login | world | battle`.
    pub fn render_frame(&mut self, time_sec: f32) -> Result<u32, JsValue> {
        let dt = if self.last_frame_sec > 0.0 {
            (time_sec - self.last_frame_sec).clamp(0.0, 0.05)
        } else {
            0.016
        };
        self.last_frame_sec = time_sec;
        self.tick_background_tabs(time_sec, dt);

        if self.in_battle {
            self.battle_state.tick(dt);
            self.camera = self
                .battle_state
                .camera_rig
                .apply_to_camera(Camera25D::battle_turn_based());
        } else if let Some(ref mut dojo) = self.dojo_state {
            dojo.tick(dt * self.dojo_speed_scale);
            self.camera = dojo
                .camera_rig
                .apply_to_camera(Camera25D::battle_turn_based());
        } else if self.scene_state.mode == "world" {
            self.step_world_locomotion(dt, time_sec);
        } else if self.scene_state.mode == "create" {
            let target_zoom = if self.auth_creator_ui.closeup != (self.auth_creator_ui.creator_zoom >= 0.5) {
                if self.auth_creator_ui.closeup { 1.0 } else { 0.0 }
            } else {
                self.auth_creator_ui.creator_zoom
            };
            let blend = 1.0 - (-dt * 12.0).exp();
            self.creator_zoom_anim = (self.creator_zoom_anim + (target_zoom - self.creator_zoom_anim) * blend)
                .clamp(0.0, 1.0);
            if (target_zoom - self.creator_zoom_anim).abs() < 0.002 {
                self.creator_zoom_anim = target_zoom;
            }
            self.camera = Camera25D::login_creator_interpolated(self.creator_zoom_anim);
        } else {
            self.camera = Camera25D::login_showcase();
        }

        self.renderer.sync_atlas(&mut self.atlas);
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            other => {
                return Err(JsValue::from_str(&format!(
                    "Surface frame unavailable: {other:?}"
                )));
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let (_, _, fallback_clear) = map_theme(&self.scene_state.map_id);
        let is_creator_stage =
            !self.in_battle && self.dojo_state.is_none() && self.scene_state.mode == "create";
        let clear_col = if is_creator_stage {
            [0.0, 0.0, 0.0, 0.0]
        } else if self.scene_state.mode == "world" && !self.in_battle {
            self.active_map
                .as_ref()
                .map(map_clear_rgba)
                .unwrap_or(fallback_clear)
        } else {
            fallback_clear
        };
        let mut draws: Vec<SceneDrawRequest> = Vec::with_capacity(140);
        let aspect = (self.surface_config.width.max(1) as f32)
            / (self.surface_config.height.max(1) as f32);

        if self.in_battle {
            let b_clock = self.battle_state.battle_clock_sec();
            append_battle_arena_draws(&mut draws, &self.catalog, &self.scene_state.map_id, b_clock);
            let (_, mut battle_draws) = self.battle_state.build_25d_battle_draws(b_clock);
            // Skip duplicate default banner from build_25d_battle_draws (we already placed map landmark!)
            if !battle_draws.is_empty() && battle_draws[0].asset_id == "scene_guild_banner" {
                battle_draws.remove(0);
            }
            // Note: modern shader foot rings (`__vfx_fx__:circle:*`) for active_command_unit & selected_target
            // are already emitted inside `build_25d_battle_draws` (draws.rs) — no duplicate legacy VFX rings!
            draws.extend(battle_draws);
        } else if let Some(ref dojo) = self.dojo_state {
            let d_clock = dojo.battle_clock_sec();
            append_battle_arena_draws(&mut draws, &self.catalog, "M01", d_clock);
            let (_, mut dojo_draws) = dojo.build_25d_battle_draws(d_clock);
            if !dojo_draws.is_empty() && dojo_draws[0].asset_id == "scene_guild_banner" {
                dojo_draws.remove(0);
            }
            draws.extend(dojo_draws);
        } else if self.scene_state.mode == "world" {
            // 1. Real 10-map seamless ground tiles + hand-crafted pavilions, statues, trees, portals & NPCs
            if let Some(ref map) = self.active_map {
                append_real_map_draws(
                    &mut draws,
                    &self.catalog,
                    map,
                    &self.scene_state.map_id,
                    &self.camera,
                    aspect,
                    time_sec,
                    self.scene_state.has_territory_lord,
                );
                // Replace generic static npc_* statues with full humanized 3D paper-dolls + fixed pets!
                if !self.game_data.npcs_on_map(&self.scene_state.map_id).is_empty() {
                    draws.retain(|d| !d.asset_id.starts_with("npc_"));
                    let aligned_grade = self.npc_bond_ui.player_aligned_star.base_grade();
                    let burn_active = self.npc_bond_ui.player_aligned_star == game_data::ChallengeStar::Star7JiaPlus;
                    append_humanized_npc_draws(
                        &mut draws,
                        &self.catalog,
                        &self.game_data,
                        map,
                        &self.scene_state.map_id,
                        &self.camera,
                        aspect,
                        time_sec,
                        aligned_grade,
                        burn_active,
                    );
                }
                if self.scene_state.map_id == self.game_data.pet_realm.map_id {
                    append_pet_realm_hourly_spawn_draws(
                        &mut draws,
                        &self.catalog,
                        map,
                        &self.world_hud_ui.pet_realm.active_spawns,
                        &self.camera,
                        aspect,
                        time_sec,
                    );
                }
            }

            // 2. Glowing click-to-move destination waypoint marker (elevation-grounded!)
            if let Some((tx, tz)) = self.walk_dest_marker {
                if self.catalog.has_visual("vfx_heal_aura") {
                    let wp_y = self.surface_y_at_world(tx, tz) + 0.04;
                    let mut wp = SceneDrawRequest::new("vfx_heal_aura", [tx, wp_y, tz]);
                    wp.scale = 0.42 + 0.06 * (time_sec * 6.0).sin();
                    wp.time_sec = time_sec;
                    wp.cast_shadow = false;
                    draws.push(wp);
                }
            }

            // 3. Self player hero with live custom appearance + 6-slot 3D paper-doll (or active Market 3D Try-On!)
            let self_base = if self.catalog.has_visual(&self.scene_state.self_asset_id) {
                self.scene_state.self_asset_id.as_str()
            } else {
                "hero_plain_male"
            };
            let active_gear = self
                .social_panel
                .tryon_preview
                .as_ref()
                .map(|p| p.composed_appearances.as_slice())
                .unwrap_or(self.scene_state.self_equipped_appearances.as_slice());
            let self_aid = crate::paperdoll_cache::paperdoll_asset_key_with_appearance(
                self_base,
                self.scene_state.self_appearance.as_ref(),
                active_gear,
            );
            let self_y = self.surface_y_at_world(self.player_wx, self.player_wz);
            let mut hero = SceneDrawRequest::new(self_aid, [self.player_wx, self_y, self.player_wz]);
            hero.scale = 1.04;
            hero.yaw_deg = self
                .social_panel
                .tryon_preview
                .as_ref()
                .map(|p| p.yaw_deg)
                .unwrap_or(self.player_yaw_deg);
            hero.anim_name = Some(if self.is_walking { "walk" } else { "idle" }.to_string());
            hero.time_sec = if self.is_walking { time_sec * 1.35 } else { time_sec };
            hero.potential_ignited = self.scene_state.self_potential_ignited;
            if self.scene_state.self_is_lord {
                hero.grade_highlight = Some(Grade::Jia);
            }
            draws.push(hero);

            // 4. Other smoothly interpolated AOI players with live 6-slot 3D paper-doll assembly!
            for peer in self.peers.values() {
                let base_aid = if self.catalog.has_visual(&peer.asset_id) {
                    peer.asset_id.as_str()
                } else {
                    "hero_lingxugong"
                };
                let aid = crate::paperdoll_cache::paperdoll_asset_key_with_appearance(
                    base_aid,
                    peer.appearance.as_ref(),
                    &peer.equipped_appearances,
                );
                let peer_y = self.surface_y_at_world(peer.wx, peer.wz);
                let mut r = SceneDrawRequest::new(aid, [peer.wx, peer_y, peer.wz]);
                r.scale = 1.0;
                r.yaw_deg = peer.yaw_deg;
                r.anim_name = Some(
                    if peer.in_battle {
                        "attack"
                    } else if peer.is_walking {
                        "walk"
                    } else {
                        "idle"
                    }
                    .to_string(),
                );
                r.time_sec = if peer.is_walking { time_sec * 1.35 } else { time_sec };
                r.potential_ignited = peer.potential_ignited;
                if peer.is_map_owner_guild {
                    r.grade_highlight = Some(Grade::Jia);
                }
                draws.push(r);
            }
        } else if self.scene_state.mode == "create" {
            // Painterly Xianxia sky/mountains/cloud-sea + floating jade lotus terrace rendered in Pass 1;
            // Pass 2 renders ONLY the crisp 3D character + contact shadow cleanly composited on top!
            let login_app = self
                .scene_state
                .login_appearance
                .clone()
                .unwrap_or_default();
            let base_plain_id = shared_proto::base_hero_asset_for_gender(login_app.gender);
            let creator_aid = crate::paperdoll_cache::paperdoll_asset_key_with_appearance(
                base_plain_id,
                Some(&login_app),
                &[],
            );
            let mut r = SceneDrawRequest::new(creator_aid, [0.0, 0.0, 0.55]);
            r.scale = 1.12;
            r.yaw_deg = self.showcase_yaw_deg.rem_euclid(360.0);
            r.anim_name = Some("idle".to_string());
            // Loop cleanly within the 8-frame @ 7fps breathing period (< 3.0s) so idle never flashes dead face_ko
            const IDLE_PERIOD_SEC: f32 = 8.0 / 7.0;
            r.time_sec = if self.creator_zoom_anim > 0.72 {
                0.0
            } else {
                (time_sec * 0.35).rem_euclid(IDLE_PERIOD_SEC)
            };
            draws.push(r);
        }

        let (render_time, screen_fx) = if self.in_battle {
            (
                self.battle_state.battle_clock_sec(),
                self.battle_state.camera_rig.sample_screen_post_fx(
                    &self.camera,
                    self.surface_config.width,
                    self.surface_config.height,
                ),
            )
        } else if let Some(ref dojo) = self.dojo_state {
            (
                dojo.battle_clock_sec(),
                dojo.camera_rig.sample_screen_post_fx(
                    &self.camera,
                    self.surface_config.width,
                    self.surface_config.height,
                ),
            )
        } else {
            (time_sec, ScreenPostFxFrame::default())
        };
        if is_creator_stage {
            self.render_creator_backdrop_pass(&view, time_sec);
        }
        self.renderer.set_screen_post_fx(screen_fx);
        let stats = self
            .renderer
            .render_to_surface_view(
                &view,
                &self.catalog,
                &mut self.mesh_cache,
                self.surface_config.width,
                self.surface_config.height,
                &self.camera,
                render_time,
                clear_col,
                &draws,
            )
            .map_err(|e| JsValue::from_str(&e))?;
        self.render_egui_overlay_pass(&view, time_sec, stats.triangles_submitted);
        self.renderer.queue().present(output);
        Ok(stats.triangles_submitted as u32)
    }
}

impl WasmBrowserClient {
    /// Pass 1 for Stage 2 Character Creation: render the painterly Xianxia panorama & camera-projected
    /// Floating White-Jade Lotus Terrace directly onto `view` BEFORE the 3D hero alpha-over pass.
    fn render_creator_backdrop_pass(&mut self, view: &wgpu::TextureView, time_sec: f32) {
        let phys_w = self.surface_config.width.max(1);
        let phys_h = self.surface_config.height.max(1);
        let ppp = self.egui_host.pixels_per_point().max(0.5);
        let logical_w = (phys_w as f32) / ppp;
        let logical_h = (phys_h as f32) / ppp;

        let foot_uv = self
            .camera
            .project_to_norm(Vec3::new(0.0, 0.0, 0.55), phys_w, phys_h)
            .unwrap_or([0.5, 0.716]);
        let right_uv = self
            .camera
            .project_to_norm(Vec3::new(1.42, 0.0, 0.55), phys_w, phys_h)
            .unwrap_or([0.70, 0.716]);
        let back_uv = self
            .camera
            .project_to_norm(Vec3::new(0.0, 0.0, 0.55 - 1.42), phys_w, phys_h)
            .unwrap_or([0.5, 0.62]);
        let hero_y = 1.12 + self.creator_zoom_anim * 0.34;
        let hero_uv = self
            .camera
            .project_to_norm(Vec3::new(0.0, hero_y, 0.55), phys_w, phys_h)
            .unwrap_or([0.5, 0.48]);

        let metrics = CreatorStageMetrics {
            foot_pos: egui::pos2(foot_uv[0] * logical_w, foot_uv[1] * logical_h),
            hero_center: egui::pos2(hero_uv[0] * logical_w, hero_uv[1] * logical_h),
            rx: ((right_uv[0] - foot_uv[0]).abs() * logical_w).clamp(110.0, logical_w * 0.42),
            ry: ((foot_uv[1] - back_uv[1]).abs() * logical_h).clamp(24.0, logical_h * 0.22),
            yaw_deg: self.showcase_yaw_deg.rem_euclid(360.0),
            zoom: self.creator_zoom_anim,
            time_sec,
        };

        let mut raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(logical_w, logical_h),
            )),
            time: Some(time_sec as f64),
            ..Default::default()
        };
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);

        let full_output = self.backdrop_egui_ctx.run_ui(raw_input, |ui| {
            let screen = ui.ctx().content_rect();
            let bg_painter = ui.ctx().layer_painter(egui::LayerId::background());
            paint_xianxia_creator_backdrop(&bg_painter, screen, &metrics);
        });
        crate::gpu::render_egui_output_to_view(
            self.renderer.device(),
            self.renderer.queue(),
            &mut self.backdrop_egui_renderer,
            &self.backdrop_egui_ctx,
            view,
            phys_w,
            phys_h,
            wgpu::LoadOp::Clear(wgpu::Color {
                r: 0.02,
                g: 0.05,
                b: 0.12,
                a: 1.0,
            }),
            full_output,
        );
    }
}

