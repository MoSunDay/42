//! On-demand procedural Guofeng 9-Slice UI & 128px quality-framed icon Texture Atlas.
//!
//! Completely eliminates static PNG downloads: generates all 20 Guofeng UI panels/buttons/frames
//! via `xianforge_core::generate_xianmeng_ui_components()` and lazily renders `128x128` item/hero
//! icons directly from YAML blueprints into a GPU-uploadable RGBA8 shelf-packed texture atlas.

use std::collections::HashMap;

use game_data::{GameData, Grade};
use xianforge_core::core::math3d::{transform_normal_mat3, Mat4, Vec3};
use xianforge_core::core::palette::{hex_to_rgb, rarity_palette};
use xianforge_core::{
    canonical_status_key, generate_xianmeng_ui_components, render_skill_icon_rgba,
    render_status_icon_rgba, AssetModel, RgbaImage,
};

use crate::catalog::AssetCatalog;
use crate::rendering::item_icon_overlay::{composite_item_icon_badges, derive_item_icon_badges};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub slice_9: [i64; 4],
}

/// CPU-side shelf-packed RGBA8 texture atlas synced lazily to GPU (`wgpu::Texture` / WebGL2).
pub struct ProceduralAtlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    regions: HashMap<String, AtlasRegion>,
    pub dirty: bool,
    pub ui_mounted: bool,
    pub icon_cache_hits: u64,
    pub icon_cache_misses: u64,
}

impl ProceduralAtlas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0u8; (width as usize) * (height as usize) * 4],
            cursor_x: 2,
            cursor_y: 2,
            row_height: 0,
            regions: HashMap::new(),
            dirty: false,
            ui_mounted: false,
            icon_cache_hits: 0,
            icon_cache_misses: 0,
        }
    }

    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    pub fn get(&self, key: &str) -> Option<AtlasRegion> {
        self.regions.get(key).copied()
    }

    /// Return all mounted `ui:*` component keys and their atlas regions.
    pub fn ui_kit_regions(&self) -> Vec<(String, AtlasRegion)> {
        let mut out: Vec<(String, AtlasRegion)> = self
            .regions
            .iter()
            .filter_map(|(k, &r)| k.strip_prefix("ui:").map(|f| (f.to_string(), r)))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Extract tightly-packed RGBA8 bytes for a region already residing in this atlas.
    pub fn extract_region_rgba(&self, region: AtlasRegion) -> Vec<u8> {
        let row_bytes = (region.width as usize) * 4;
        let mut out = vec![0u8; row_bytes * (region.height as usize)];
        for sy in 0..region.height {
            let src = (((region.y + sy) as usize) * (self.width as usize) + (region.x as usize)) * 4;
            let dst = (sy as usize) * row_bytes;
            out[dst..dst + row_bytes].copy_from_slice(&self.pixels[src..src + row_bytes]);
        }
        out
    }

    /// Procedurally synthesize and pack all 20 Guofeng 9-Slice UI components in memory.
    pub fn mount_ui_kit(&mut self) -> Result<usize, String> {
        if self.ui_mounted {
            return Ok(0);
        }
        let specs = generate_xianmeng_ui_components();
        let mut count = 0usize;
        for comp in specs {
            let key = format!("ui:{}", comp.filename);
            self.insert_rgba(&key, &comp.image, comp.slice_9)?;
            count += 1;
        }
        self.ui_mounted = true;
        Ok(count)
    }

    /// Pack an arbitrary `RgbaImage` into the shelf atlas and return its UV region.
    pub fn insert_rgba(
        &mut self,
        key: &str,
        img: &RgbaImage,
        slice_9: [i64; 4],
    ) -> Result<AtlasRegion, String> {
        if let Some(&existing) = self.regions.get(key) {
            return Ok(existing);
        }
        let pad = 2u32;
        if self.cursor_x + img.width + pad > self.width {
            self.cursor_x = pad;
            self.cursor_y += self.row_height + pad;
            self.row_height = 0;
        }
        if self.cursor_y + img.height + pad > self.height {
            return Err(format!(
                "ProceduralAtlas ({}x{}) full while packing '{}' ({}x{})",
                self.width, self.height, key, img.width, img.height
            ));
        }

        let dst_x = self.cursor_x;
        let dst_y = self.cursor_y;
        for sy in 0..img.height {
            let src_row = (sy as usize) * (img.width as usize) * 4;
            let dst_row = (((dst_y + sy) as usize) * (self.width as usize) + (dst_x as usize)) * 4;
            let row_bytes = (img.width as usize) * 4;
            self.pixels[dst_row..dst_row + row_bytes]
                .copy_from_slice(&img.data[src_row..src_row + row_bytes]);
        }

        self.cursor_x += img.width + pad;
        self.row_height = self.row_height.max(img.height);

        let region = AtlasRegion {
            x: dst_x,
            y: dst_y,
            width: img.width,
            height: img.height,
            u0: dst_x as f32 / self.width as f32,
            v0: dst_y as f32 / self.height as f32,
            u1: (dst_x + img.width) as f32 / self.width as f32,
            v1: (dst_y + img.height) as f32 / self.height as f32,
            slice_9,
        };
        self.regions.insert(key.to_string(), region);
        self.dirty = true;
        Ok(region)
    }

    /// Lazily synthesize a `128x128` quality-framed Guofeng icon directly from a YAML blueprint
    /// and cache it inside the atlas (zero static PNG assets!).
    pub fn get_or_render_icon(
        &mut self,
        catalog: &AssetCatalog,
        asset_id: &str,
        grade: Grade,
        ignited: bool,
        size: u32,
    ) -> Result<AtlasRegion, String> {
        let size = size.clamp(32, 256);
        let key = format!("icon:{asset_id}:{grade:?}:{ignited}:{size}");
        if let Some(&region) = self.regions.get(&key) {
            self.icon_cache_hits += 1;
            return Ok(region);
        }
        self.icon_cache_misses += 1;
        let model = catalog.compile_visual_with_grade(asset_id, grade)?;
        let img = render_procedural_icon(&model, grade, ignited, size);
        self.insert_rgba(&key, &img, [12, 12, 12, 12])
    }

    /// Synthesize and cache a canonical XianItem icon directly by `item_def_id` (or legacy alias),
    /// automatically applying its Tiangan 5-tier frame, gem Lv1~10 badge, and bound lock seal.
    #[allow(clippy::too_many_arguments)]
    pub fn get_or_render_item_icon(
        &mut self,
        catalog: &AssetCatalog,
        game_data: &GameData,
        item_def_id: &str,
        grade_override: Option<Grade>,
        ignited: bool,
        bound_override: Option<bool>,
        size: u32,
    ) -> Result<AtlasRegion, String> {
        let def = game_data
            .items
            .resolve(item_def_id)
            .ok_or_else(|| format!("Unknown ItemDefId or alias '{item_def_id}'"))?;
        let grade = grade_override.or(def.fixed_grade).unwrap_or(Grade::Ding);
        let badges = derive_item_icon_badges(def, bound_override);
        let size = size.clamp(32, 256);
        let key = format!(
            "item_icon:{}:{:?}:{}:{:?}:{}:{}",
            def.id, grade, ignited, badges.gem_level, badges.bound, size
        );
        if let Some(&region) = self.regions.get(&key) {
            self.icon_cache_hits += 1;
            return Ok(region);
        }
        self.icon_cache_misses += 1;
        let model = if matches!(def.domain_ref, game_data::ItemDomainRef::Equipment { .. }) {
            catalog.compile_equipment_icon(&def.icon_asset_id, grade, ignited)?
        } else {
            catalog.compile_visual_with_grade(&def.icon_asset_id, grade)?
        };
        let mut img = render_procedural_icon(&model, grade, ignited, size);
        composite_item_icon_badges(&mut img, badges);
        self.insert_rgba(&key, &img, [12, 12, 12, 12])
    }

    /// Lazily synthesize a close-up hero/NPC head-and-shoulders portrait medallion directly from a YAML blueprint.
    pub fn get_or_render_portrait(
        &mut self,
        catalog: &AssetCatalog,
        asset_id: &str,
        size: u32,
    ) -> Result<AtlasRegion, String> {
        let size = size.clamp(48, 256);
        let key = format!("portrait:{asset_id}:{size}");
        if let Some(&region) = self.regions.get(&key) {
            self.icon_cache_hits += 1;
            return Ok(region);
        }
        self.icon_cache_misses += 1;
        let model = catalog.compile_visual(asset_id)?;
        let img = render_procedural_portrait(&model, size);
        self.insert_rgba(&key, &img, [8, 8, 8, 8])
    }

    /// Lazily synthesize a pure-Rust procedural Guofeng skill or class-passive icon (`size x size`)
    /// and cache it in the shelf atlas (zero external PNGs).
    pub fn get_or_render_pet_skill_icon(
        &mut self,
        skill_id: &str,
        size: u32,
    ) -> Result<AtlasRegion, String> {
        self.get_or_render_skill_icon(skill_id, size)
    }

    pub fn get_or_render_skill_icon(
        &mut self,
        skill_or_passive_id: &str,
        size: u32,
    ) -> Result<AtlasRegion, String> {
        let size = size.clamp(24, 256);
        let key = format!("skill:{skill_or_passive_id}:{size}");
        if let Some(&region) = self.regions.get(&key) {
            self.icon_cache_hits += 1;
            return Ok(region);
        }
        self.icon_cache_misses += 1;
        let img = render_skill_icon_rgba(skill_or_passive_id, size);
        self.insert_rgba(&key, &img, [8, 8, 8, 8])
    }

    /// Lazily synthesize a high-contrast battle status micro-icon (`size x size`) and cache it.
    pub fn get_or_render_status_icon(
        &mut self,
        status_key: &str,
        size: u32,
    ) -> Result<AtlasRegion, String> {
        let size = size.clamp(16, 128);
        let canon = canonical_status_key(status_key);
        let key = format!("status:{canon}:{size}");
        if let Some(&region) = self.regions.get(&key) {
            self.icon_cache_hits += 1;
            return Ok(region);
        }
        self.icon_cache_misses += 1;
        let img = render_status_icon_rgba(canon, size);
        self.insert_rgba(&key, &img, [4, 4, 4, 4])
    }
}

/// Close-up head-and-shoulders orthographic portrait renderer for Hero / NPC / Pet HUD avatars.
pub fn render_procedural_portrait(model: &AssetModel, size: u32) -> RgbaImage {
    let w = size as usize;
    let h = size as usize;
    let mut img = RgbaImage::new(size, size);

    let bg_top = hex_to_rgb("#24365C");
    let bg_bot = hex_to_rgb("#0C1324");
    let glow_c = hex_to_rgb("#E8BC58");
    for y in 0..size {
        let ty = y as f32 / (size.saturating_sub(1).max(1) as f32);
        let grad = bg_top.lerp(bg_bot, ty);
        for x in 0..size {
            let fx = (x as f32 / size as f32) * 2.0 - 1.0;
            let fy = (y as f32 / size as f32) * 2.0 - 1.0;
            let r2 = (fx * fx + fy * fy).min(1.5);
            let aura = (1.0 - r2 * 0.72).max(0.0) * 0.28;
            let c = (grad + glow_c * aura).clamp01();
            img.set_pixel(
                x as i32,
                y as i32,
                [(c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8, 255],
            );
        }
    }

    let parts = model.posed_parts(Some("idle"), 0);
    let (bmin, bmax) = model.rest_bounds();
    let height_span = (bmax.y - bmin.y).max(0.5);
    // Focus camera cleanly onto upper chest & head (~72% up the character height)
    let center = Vec3::new(
        (bmin.x + bmax.x) * 0.5,
        bmin.y + height_span * 0.72,
        (bmin.z + bmax.z) * 0.5,
    );
    let half_ext = (height_span * 0.34).max(0.28);

    let view = Mat4::isometric_camera(10.0, 12.0, center, 8.0);
    let v_nm = view.normal_matrix();
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let scale = (half_w.min(half_h) * 0.90) / half_ext;

    let key_l = Vec3::new(0.38, 0.72, 0.58).normalized();
    let view_v = Vec3::new(0.0, 0.0, 1.0);
    let half_key = (key_l + view_v).normalized();

    let mut z_buf = vec![f32::NEG_INFINITY; w * h];
    for part in &parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let v_view: Vec<Vec3> = part.vertices.iter().map(|&v| view.transform_point(v)).collect();
        let n_view: Vec<Vec3> = part
            .normals
            .iter()
            .map(|&n| transform_normal_mat3(n, &v_nm))
            .collect();

        for &[ia, ib, ic] in &part.faces {
            let (i0, i1, i2) = (ia as usize, ib as usize, ic as usize);
            if i0 >= v_view.len() || i1 >= v_view.len() || i2 >= v_view.len() {
                continue;
            }
            let (p0, p1, p2) = (v_view[i0], v_view[i1], v_view[i2]);
            let sx0 = half_w + p0.x * scale;
            let sy0 = half_h - p0.y * scale;
            let sx1 = half_w + p1.x * scale;
            let sy1 = half_h - p1.y * scale;
            let sx2 = half_w + p2.x * scale;
            let sy2 = half_h - p2.y * scale;

            let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
            if area.abs() < 1e-5 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = sx0.min(sx1).min(sx2).floor().max(2.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w.saturating_sub(3)) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(2.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h.saturating_sub(3)) as f32) as usize;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            let c0 = part.colors.get(i0).copied().unwrap_or(Vec3::ONE);
            let c1 = part.colors.get(i1).copied().unwrap_or(Vec3::ONE);
            let c2 = part.colors.get(i2).copied().unwrap_or(Vec3::ONE);
            let n0 = n_view.get(i0).copied().unwrap_or(Vec3::UP);
            let n1 = n_view.get(i1).copied().unwrap_or(Vec3::UP);
            let n2 = n_view.get(i2).copied().unwrap_or(Vec3::UP);

            for py in min_y..=max_y {
                let y = py as f32 + 0.5;
                let row = py * w;
                for px in min_x..=max_x {
                    let x = px as f32 + 0.5;
                    let w0 = ((sx1 - x) * (sy2 - y) - (sy1 - y) * (sx2 - x)) * inv_area;
                    let w1 = ((sx2 - x) * (sy0 - y) - (sy2 - y) * (sx0 - x)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = p0.z * w0 + p1.z * w1 + p2.z * w2;
                    let idx = row + px;
                    if z <= z_buf[idx] {
                        continue;
                    }
                    z_buf[idx] = z;

                    let alb = c0 * w0 + c1 * w1 + c2 * w2;
                    let n = (n0 * w0 + n1 * w1 + n2 * w2).normalized();
                    let ndotl = n.dot(key_l).clamp(-1.0, 1.0);
                    let ndoth = n.dot(half_key).clamp(0.0, 1.0);
                    let ndotv = n.dot(view_v).clamp(0.0, 1.0);
                    let diff = 0.56 + 0.54 * ((ndotl + 0.25) / 1.25).clamp(0.0, 1.0);
                    let spec = ndoth.powf(22.0) * (0.16 + 0.35 * part.material.metallic);
                    let rim = (1.0 - ndotv).powf(2.2) * 0.24;
                    let col = alb * diff + Vec3::ONE * spec + glow_c * rim + alb * (part.material.emissive * 0.45);
                    let mapped = Vec3::new(
                        col.x / (1.0 + col.x * 0.14),
                        col.y / (1.0 + col.y * 0.14),
                        col.z / (1.0 + col.z * 0.14),
                    )
                    .clamp01();
                    let alpha = (part.material.opacity.clamp(0.0, 1.0) * 255.0) as u8;
                    let rgba = [(mapped.x * 255.0) as u8, (mapped.y * 255.0) as u8, (mapped.z * 255.0) as u8, alpha];
                    if alpha == 255 {
                        img.set_pixel(px as i32, py as i32, rgba);
                    } else {
                        img.blend_pixel(px as i32, py as i32, rgba);
                    }
                }
            }
        }
    }

    // Subtle gilded double frame trim
    let b_rgba = [216u8, 169, 84, 255];
    let hi_rgba = [255u8, 241, 188, 255];
    let s = size as i32;
    for t in 0..2 {
        let col = if t == 0 { b_rgba } else { hi_rgba };
        img.stroke_rect(t, t, s - 2 * t, s - 2 * t, 1, col);
    }
    img
}

/// Fast pure-Rust in-memory orthographic icon rasterizer with 五品（戊/丁/丙/乙/甲）quality frame
/// and burning/potential flame trim (100% WASM-compatible, zero PNGs).
pub fn render_procedural_icon(
    model: &AssetModel,
    grade: Grade,
    ignited: bool,
    size: u32,
) -> RgbaImage {
    let rarity_key = if ignited {
        "potential_ignited"
    } else {
        match grade {
            Grade::Wu => "grade_wu",
            Grade::Ding => "grade_ding",
            Grade::Bing => "grade_bing",
            Grade::Yi => "grade_yi",
            Grade::Jia => "grade_jia",
        }
    };
    let rp = rarity_palette(rarity_key);
    let bg_top = hex_to_rgb(rp.bg_top);
    let bg_bot = hex_to_rgb(rp.bg_bot);
    let border = hex_to_rgb(rp.border);
    let border_hi = hex_to_rgb(rp.border_hi);
    let glow_c = hex_to_rgb(rp.glow);

    let w = size as usize;
    let h = size as usize;
    let mut img = RgbaImage::new(size, size);

    // 1. Guofeng rarity gradient background + subtle radial aura
    for y in 0..size {
        let ty = y as f32 / (size.saturating_sub(1).max(1) as f32);
        let grad = bg_top.lerp(bg_bot, ty);
        for x in 0..size {
            let fx = (x as f32 / size as f32) * 2.0 - 1.0;
            let fy = (y as f32 / size as f32) * 2.0 - 1.0;
            let r2 = (fx * fx + fy * fy).min(1.5);
            let aura = (1.0 - r2 * 0.65).max(0.0) * 0.22;
            let c = (grad + glow_c * aura).clamp01();
            img.set_pixel(
                x as i32,
                y as i32,
                [
                    (c.x * 255.0) as u8,
                    (c.y * 255.0) as u8,
                    (c.z * 255.0) as u8,
                    255,
                ],
            );
        }
    }

    // 2. Software Z-buffered orthographic rasterization of the procedural 3D IR model
    let parts = if model.category == "vfx" {
        if let Some(clip) = model.animations.get("play") {
            let peak = (clip.frames / 2).min(clip.frames.saturating_sub(1));
            model.posed_parts(Some("play"), peak)
        } else {
            model.posed_parts(Some("idle"), 0)
        }
    } else {
        model.posed_parts(Some("idle"), 0)
    };
    let (bmin, bmax) = if model.category == "vfx" {
        let mut lo = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut hi = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for p in &parts {
            for &v in &p.vertices {
                lo = Vec3::new(lo.x.min(v.x), lo.y.min(v.y), lo.z.min(v.z));
                hi = Vec3::new(hi.x.max(v.x), hi.y.max(v.y), hi.z.max(v.z));
            }
        }
        if lo.x.is_finite() && hi.x.is_finite() { (lo, hi) } else { model.rest_bounds() }
    } else {
        model.rest_bounds()
    };
    let center = Vec3::new(
        (bmin.x + bmax.x) * 0.5,
        (bmin.y + bmax.y) * 0.5,
        (bmin.z + bmax.z) * 0.5,
    );
    let view = Mat4::isometric_camera(14.0, 20.0, center, 8.0);
    let v_nm = view.normal_matrix();
    let mut vx_min = f32::INFINITY;
    let mut vx_max = f32::NEG_INFINITY;
    let mut vy_min = f32::INFINITY;
    let mut vy_max = f32::NEG_INFINITY;
    for part in &parts {
        for &v in &part.vertices {
            let vp = view.transform_point(v);
            if vp.x.is_finite() && vp.y.is_finite() {
                vx_min = vx_min.min(vp.x);
                vx_max = vx_max.max(vp.x);
                vy_min = vy_min.min(vp.y);
                vy_max = vy_max.max(vp.y);
            }
        }
    }
    let (v_cx, v_cy, half_ext) = if vx_min.is_finite() && vy_min.is_finite() {
        let half_x = ((vx_max - vx_min) * 0.5).max(0.12);
        let half_y = ((vy_max - vy_min) * 0.5).max(0.12);
        ((vx_min + vx_max) * 0.5, (vy_min + vy_max) * 0.5, half_x.max(half_y))
    } else {
        (0.0, 0.0, 0.40)
    };
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let scale = (half_w.min(half_h) * 0.82) / half_ext;

    let key_l = Vec3::new(0.42, 0.72, 0.56).normalized();
    let view_v = Vec3::new(0.0, 0.0, 1.0);
    let half_key = (key_l + view_v).normalized();

    let mut z_buf = vec![f32::NEG_INFINITY; w * h];
    for part in &parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let v_view: Vec<Vec3> = part.vertices.iter().map(|&v| view.transform_point(v)).collect();
        let n_view: Vec<Vec3> = part
            .normals
            .iter()
            .map(|&n| transform_normal_mat3(n, &v_nm))
            .collect();

        for &[ia, ib, ic] in &part.faces {
            let (i0, i1, i2) = (ia as usize, ib as usize, ic as usize);
            if i0 >= v_view.len() || i1 >= v_view.len() || i2 >= v_view.len() {
                continue;
            }
            let (p0, p1, p2) = (v_view[i0], v_view[i1], v_view[i2]);
            let sx0 = half_w + (p0.x - v_cx) * scale;
            let sy0 = half_h - (p0.y - v_cy) * scale;
            let sx1 = half_w + (p1.x - v_cx) * scale;
            let sy1 = half_h - (p1.y - v_cy) * scale;
            let sx2 = half_w + (p2.x - v_cx) * scale;
            let sy2 = half_h - (p2.y - v_cy) * scale;

            let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
            if area.abs() < 1e-5 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = sx0.min(sx1).min(sx2).floor().max(4.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w.saturating_sub(5)) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(4.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h.saturating_sub(5)) as f32) as usize;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            let c0 = part.colors.get(i0).copied().unwrap_or(Vec3::ONE);
            let c1 = part.colors.get(i1).copied().unwrap_or(Vec3::ONE);
            let c2 = part.colors.get(i2).copied().unwrap_or(Vec3::ONE);
            let n0 = n_view.get(i0).copied().unwrap_or(Vec3::UP);
            let n1 = n_view.get(i1).copied().unwrap_or(Vec3::UP);
            let n2 = n_view.get(i2).copied().unwrap_or(Vec3::UP);

            for py in min_y..=max_y {
                let y = py as f32 + 0.5;
                let row = py * w;
                for px in min_x..=max_x {
                    let x = px as f32 + 0.5;
                    let w0 = ((sx1 - x) * (sy2 - y) - (sy1 - y) * (sx2 - x)) * inv_area;
                    let w1 = ((sx2 - x) * (sy0 - y) - (sy2 - y) * (sx0 - x)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = p0.z * w0 + p1.z * w1 + p2.z * w2;
                    let idx = row + px;
                    if z <= z_buf[idx] {
                        continue;
                    }
                    z_buf[idx] = z;

                    let alb = c0 * w0 + c1 * w1 + c2 * w2;
                    let n = (n0 * w0 + n1 * w1 + n2 * w2).normalized();
                    let col = if part.material.unlit {
                        alb * (1.0 + part.material.emissive * 0.45)
                    } else {
                        let ndotl = n.dot(key_l).clamp(-1.0, 1.0);
                        let ndoth = n.dot(half_key).clamp(0.0, 1.0);
                        let ndotv = n.dot(view_v).clamp(0.0, 1.0);
                        let diff = 0.52 + 0.56 * ((ndotl + 0.25) / 1.25).clamp(0.0, 1.0);
                        let spec = ndoth.powf(24.0) * (0.18 + 0.40 * part.material.metallic);
                        let rim = (1.0 - ndotv).powf(2.4) * 0.22;
                        alb * diff
                            + Vec3::ONE * spec
                            + glow_c * rim
                            + alb * (part.material.emissive * 0.55)
                    };
                    let mapped = Vec3::new(
                        col.x / (1.0 + col.x * 0.15),
                        col.y / (1.0 + col.y * 0.15),
                        col.z / (1.0 + col.z * 0.15),
                    )
                    .clamp01();
                    let alpha = (part.material.opacity.clamp(0.0, 1.0) * 255.0) as u8;
                    let rgba = [
                        (mapped.x * 255.0) as u8,
                        (mapped.y * 255.0) as u8,
                        (mapped.z * 255.0) as u8,
                        alpha,
                    ];
                    if alpha == 255 {
                        img.set_pixel(px as i32, py as i32, rgba);
                    } else {
                        img.blend_pixel(px as i32, py as i32, rgba);
                    }
                }
            }
        }
    }

    // 3. Guofeng quality border & Lv7+ ignited flame rim
    let b_rgba = [
        (border.x * 255.0) as u8,
        (border.y * 255.0) as u8,
        (border.z * 255.0) as u8,
        255,
    ];
    let hi_rgba = [
        (border_hi.x * 255.0) as u8,
        (border_hi.y * 255.0) as u8,
        (border_hi.z * 255.0) as u8,
        255,
    ];
    let s = size as i32;
    for t in 0..3 {
        for x in t..(s - t) {
            let col = if t == 1 { hi_rgba } else { b_rgba };
            img.set_pixel(x, t, col);
            img.set_pixel(x, s - 1 - t, col);
        }
        for y in t..(s - t) {
            let col = if t == 1 { hi_rgba } else { b_rgba };
            img.set_pixel(t, y, col);
            img.set_pixel(s - 1 - t, y, col);
        }
    }
    if ignited {
        let flame = [255u8, 128, 36, 235];
        for step in (4..(s - 4)).step_by(6) {
            img.blend_pixel(step, 3, flame);
            img.blend_pixel(step + 1, 4, flame);
            img.blend_pixel(step, s - 4, flame);
            img.blend_pixel(step + 1, s - 5, flame);
        }
    }

    img
}
