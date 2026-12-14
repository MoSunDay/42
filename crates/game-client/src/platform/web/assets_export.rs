//! Game data catalog, procedural UI/icon RGBA exports, camera zoom & login showcase controls.

use game_data::Grade;
use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;
use xianforge_core::core::math3d::Vec3;

use crate::render_core::{
    DEFAULT_WORLD_HALF_HEIGHT, MAX_WORLD_HALF_HEIGHT, MIN_WORLD_HALF_HEIGHT,
};

use super::WasmBrowserClient;

#[wasm_bindgen]
impl WasmBrowserClient {
    pub fn game_data_catalog_json(&self) -> String {
        serde_json::json!({
            "classes": &self.game_data.classes,
            "equipment": &self.game_data.equipment,
            "equipment_appearances": &self.game_data.equipment_appearances,
            "enlightenment": &self.game_data.enlightenment,
            "maps": &self.game_data.maps,
            "artifacts": &self.game_data.artifacts,
            "gems": &self.game_data.gems,
            "activities": &self.game_data.activities,
            "pets": &self.game_data.pets,
            "pet_skills": &self.game_data.pet_skills,
            "medicines": &self.game_data.medicines,
            "economy": &self.game_data.economy,
            "containers": &self.game_data.containers,
            "items": {
                "categories": &self.game_data.items.categories.categories,
                "sub_categories": &self.game_data.items.categories.sub_categories,
                "items": &self.game_data.items.items,
                "aliases": &self.game_data.items.aliases,
            },
        })
        .to_string()
    }

    /// Export metadata (filename, width, height, 9-slice insets) for all mounted procedural UI kit components.
    pub fn export_ui_kit_manifest_json(&self) -> String {
        let items: Vec<_> = self
            .atlas
            .ui_kit_regions()
            .into_iter()
            .map(|(filename, reg)| {
                serde_json::json!({
                    "filename": filename,
                    "name": filename.trim_end_matches(".png"),
                    "width": reg.width,
                    "height": reg.height,
                    "slice_9": reg.slice_9,
                })
            })
            .collect();
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
    }

    /// Export RGBA8 pixels of a mounted `ui_xianmeng_kit` component directly from the in-memory atlas (zero re-synth).
    pub fn export_ui_component_rgba(&self, filename: &str) -> Result<Uint8Array, JsValue> {
        let key = if filename.starts_with("ui:") {
            filename.to_string()
        } else if filename.ends_with(".png") {
            format!("ui:{filename}")
        } else {
            format!("ui:{filename}.png")
        };
        let region = self
            .atlas
            .get(&key)
            .ok_or_else(|| JsValue::from_str(&format!("UI component not found: {key}")))?;
        let rgba = self.atlas.extract_region_rgba(region);
        Ok(Uint8Array::from(rgba.as_slice()))
    }

    /// On-demand procedural 2.5D quality-framed icon renderer (`size x size` RGBA8, cached in atlas).
    /// Transparently supports both raw blueprint `asset_id` and canonical `ItemDefId` (auto-compositing
    /// Tiangan 5-tier frame, gem Lv1~10 badge, and bound lock seal when given an `ItemDefId`).
    pub fn render_asset_icon_rgba(
        &mut self,
        asset_id: &str,
        grade: &str,
        ignited: bool,
        size: u32,
    ) -> Result<Uint8Array, JsValue> {
        let parsed_grade = parse_grade_opt(grade);
        let clamped = size.clamp(32, 256);
        let region = if !self.catalog.has_visual(asset_id)
            && self.game_data.items.resolve(asset_id).is_some()
        {
            self.atlas
                .get_or_render_item_icon(
                    &self.catalog,
                    &self.game_data,
                    asset_id,
                    parsed_grade,
                    ignited,
                    None,
                    clamped,
                )
                .map_err(|e| JsValue::from_str(&e))?
        } else {
            self.atlas
                .get_or_render_icon(
                    &self.catalog,
                    asset_id,
                    parsed_grade.unwrap_or(Grade::Ding),
                    ignited,
                    clamped,
                )
                .map_err(|e| JsValue::from_str(&e))?
        };
        let rgba = self.atlas.extract_region_rgba(region);
        Ok(Uint8Array::from(rgba.as_slice()))
    }

    /// Canonical `ItemDefId`-driven procedural icon renderer with explicit Tiangan frame,
    /// gem Lv1~10 corner badge, ignited flame rim, and bound lock seal overlay.
    pub fn render_item_icon_rgba(
        &mut self,
        item_def_id: &str,
        grade: &str,
        ignited: bool,
        bound: bool,
        size: u32,
    ) -> Result<Uint8Array, JsValue> {
        let parsed_grade = parse_grade_opt(grade);
        let clamped = size.clamp(32, 256);
        let region = self
            .atlas
            .get_or_render_item_icon(
                &self.catalog,
                &self.game_data,
                item_def_id,
                parsed_grade,
                ignited,
                Some(bound),
                clamped,
            )
            .map_err(|e| JsValue::from_str(&e))?;
        let rgba = self.atlas.extract_region_rgba(region);
        Ok(Uint8Array::from(rgba.as_slice()))
    }

    /// On-demand close-up head-and-shoulders procedural hero/NPC portrait (`size x size` RGBA8, cached in atlas).
    pub fn render_hero_portrait_rgba(
        &mut self,
        asset_id: &str,
        size: u32,
    ) -> Result<Uint8Array, JsValue> {
        let clamped = size.clamp(48, 256);
        let region = self
            .atlas
            .get_or_render_portrait(&self.catalog, asset_id, clamped)
            .map_err(|e| JsValue::from_str(&e))?;
        let rgba = self.atlas.extract_region_rgba(region);
        Ok(Uint8Array::from(rgba.as_slice()))
    }

    /// Pre-purchase 3D Paper-Doll full-body turntable preview renderer for Market Try-On & Dressing Room
    /// (`width x height` RGBA8, zero GPU context conflict, never mutates real character gear).
    pub fn render_paperdoll_tryon_rgba(
        &self,
        hero_asset_id: &str,
        appearances_json: &str,
        yaw_deg: f32,
        width: u32,
        height: u32,
    ) -> Result<Uint8Array, JsValue> {
        let entries: Vec<shared_proto::EquippedAppearanceEntry> =
            serde_json::from_str(appearances_json)
                .map_err(|e| JsValue::from_str(&format!("Invalid appearances JSON: {e}")))?;
        let img = crate::ui::market_tryon::render_paperdoll_tryon_preview(
            &self.catalog,
            hero_asset_id,
            &entries,
            yaw_deg,
            width,
            height,
        )
        .map_err(|e| JsValue::from_str(&e))?;
        Ok(Uint8Array::from(img.data.as_slice()))
    }

    /// On-demand pure-Rust procedural Guofeng skill / class-passive icon (`size x size` RGBA8).
    /// Cached in `ProceduralAtlas` with graceful direct-render fallback if atlas shelf is full.
    pub fn render_skill_icon_rgba(
        &mut self,
        skill_or_passive_id: &str,
        size: u32,
    ) -> Result<Uint8Array, JsValue> {
        let clamped = size.clamp(24, 256);
        if let Ok(region) = self.atlas.get_or_render_skill_icon(skill_or_passive_id, clamped) {
            let rgba = self.atlas.extract_region_rgba(region);
            return Ok(Uint8Array::from(rgba.as_slice()));
        }
        let img = xianforge_core::render_skill_icon_rgba(skill_or_passive_id, clamped);
        Ok(Uint8Array::from(img.data.as_slice()))
    }

    /// On-demand pure-Rust procedural battle Buff/Debuff micro-icon (`size x size` RGBA8).
    pub fn render_status_icon_rgba(
        &mut self,
        status_key: &str,
        size: u32,
    ) -> Result<Uint8Array, JsValue> {
        let clamped = size.clamp(16, 128);
        if let Ok(region) = self.atlas.get_or_render_status_icon(status_key, clamped) {
            let rgba = self.atlas.extract_region_rgba(region);
            return Ok(Uint8Array::from(rgba.as_slice()));
        }
        let img = xianforge_core::render_status_icon_rgba(status_key, clamped);
        Ok(Uint8Array::from(img.data.as_slice()))
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width < 16 || height < 16 {
            return;
        }
        self.surface_config.width = width;
        self.surface_config.height = height;
        self.surface
            .configure(self.renderer.device(), &self.surface_config);
    }

    /// Smoothly zoom the conventional turn-based 2.5D camera (locked classic angle, zero accidental spin).
    pub fn zoom_camera(&mut self, zoom_delta: f32) {
        self.world_zoom = (self.world_zoom + zoom_delta)
            .clamp(MIN_WORLD_HALF_HEIGHT, MAX_WORLD_HALF_HEIGHT);
    }

    /// Restore default turn-based zoom & locked 40° overhead camera.
    pub fn reset_camera(&mut self) {
        self.world_zoom = DEFAULT_WORLD_HALF_HEIGHT;
        self.camera.yaw_deg = 0.0;
    }

    /// Backwards-compatible camera hook: adjusts zoom while preserving classic fixed turn-based angle.
    pub fn adjust_camera(&mut self, _yaw_delta_deg: f32, zoom_delta: f32) {
        self.zoom_camera(zoom_delta);
    }

    /// Smoothly spin the highlighted hero on the 3D Login / Class Creation showcase stage.
    pub fn rotate_login_showcase(&mut self, delta_deg: f32) {
        self.showcase_yaw_deg = (self.showcase_yaw_deg + delta_deg).rem_euclid(360.0);
    }

    /// Reset 3D Login showcase rotation angle when switching sects.
    pub fn reset_login_showcase(&mut self) {
        self.showcase_yaw_deg = 0.0;
    }

    /// Smoothly zoom creator camera between full-body far view (0.0) and face close-up (1.0).
    pub fn zoom_login_showcase(&mut self, delta: f32) {
        if self.scene_state.mode == "create" {
            self.auth_creator_ui.adjust_creator_zoom(delta);
            self.scene_state.login_closeup = self.auth_creator_ui.closeup;
        }
    }

    /// Toggle creator camera between close-up face view and full-body far view.
    pub fn toggle_login_closeup(&mut self) {
        if self.scene_state.mode == "create" {
            self.auth_creator_ui.toggle_closeup();
            self.scene_state.login_closeup = self.auth_creator_ui.closeup;
        }
    }

    /// Hit-test a normalized canvas click `(norm_x, norm_y)` against the 4 heroes in the 3D login showcase.
    pub fn pick_login_class(&self, norm_x: f32, norm_y: f32) -> String {
        if self.scene_state.mode != "login" {
            return String::new();
        }
        let w = self.surface_config.width;
        let h = self.surface_config.height;
        let showcase = [
            ("lingxu", -2.5f32, 0.2f32),
            ("tianjian", -0.85, 0.35),
            ("xuanlei", 0.85, 0.35),
            ("jishi", 2.5, 0.2),
        ];
        let mut best: Option<(&str, f32)> = None;
        for (cid, x, z) in showcase {
            let z_pos = if self.scene_state.selected_class == cid { z + 0.55 } else { z };
            if let Some([u, v]) = self.camera.project_to_norm(Vec3::new(x, 0.95, z_pos), w, h) {
                let dx = u - norm_x;
                let dy = (v - norm_y) * 0.72;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < 0.09 && best.map(|(_, bd)| dist < bd).unwrap_or(true) {
                    best = Some((cid, dist));
                }
            }
        }
        best.map(|(cid, _)| cid.to_string()).unwrap_or_default()
    }
}

fn parse_grade_opt(grade: &str) -> Option<Grade> {
    let trimmed = grade.trim();
    if trimmed.is_empty() {
        return None;
    }
    Grade::parse_flex(trimmed)
}
