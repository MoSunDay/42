//! Three-Point Cinema Lighting 3/4 Guofeng Dynamic Bust Portrait Studio & Bounded LRU Cache.
//!
//! Splits synchronous backdrop/rasterization into `portrait_raster.rs` to stay cleanly modular.

use std::collections::{HashMap, VecDeque};

use game_data::{ClassId, Grade};
use xianforge_core::core::ir::AssetModel;
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::hex_to_rgb;
use xianforge_core::RgbaImage;

#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::{RenderedFrame, WgpuRenderer};
use crate::rendering::lighting::{PointLightKind, ScenePointLight};
#[cfg(not(target_arch = "wasm32"))]
use crate::{ProceduralMeshCache, SceneDrawRequest};
use crate::{AssetCatalog, Camera25D};

pub use super::portrait_raster::{paint_guofeng_studio_backdrop, render_model_portrait_studio_rgba};

/// Visual backdrop & lighting theme for a Guofeng portrait medallion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortraitTheme {
    TianJian,
    XuanLei,
    LingXu,
    JiShi,
    SanXiu,
    SpiritPet(Grade),
    CelestialNpc,
}

impl PortraitTheme {
    pub const fn from_class_id(class_id: ClassId, sect_chosen: bool) -> Self {
        if !sect_chosen {
            return Self::SanXiu;
        }
        match class_id {
            ClassId::Tianjian => Self::TianJian,
            ClassId::Xuanlei => Self::XuanLei,
            ClassId::Lingxu => Self::LingXu,
            ClassId::Jishi => Self::JiShi,
        }
    }

    pub const fn cache_tag(self) -> &'static str {
        match self {
            Self::TianJian => "tianjian",
            Self::XuanLei => "xuanlei",
            Self::LingXu => "lingxu",
            Self::JiShi => "jishi",
            Self::SanXiu => "sanxiu",
            Self::SpiritPet(Grade::Wu) => "pet_wu",
            Self::SpiritPet(Grade::Ding) => "pet_ding",
            Self::SpiritPet(Grade::Bing) => "pet_bing",
            Self::SpiritPet(Grade::Yi) => "pet_yi",
            Self::SpiritPet(Grade::Jia) => "pet_jia",
            Self::CelestialNpc => "npc_celestial",
        }
    }

    /// `(top_rgb, bottom_rgb, mountain_ink_rgb, halo_accent_rgb, rim_rgb)`
    pub fn palette_rgb(self) -> (Vec3, Vec3, Vec3, Vec3, Vec3) {
        match self {
            Self::TianJian => (hex_to_rgb("#1C3448"), hex_to_rgb("#0E1A28"), hex_to_rgb("#122638"), hex_to_rgb("#6FD6E6"), hex_to_rgb("#A6F0FF")),
            Self::XuanLei => (hex_to_rgb("#261B44"), hex_to_rgb("#120D24"), hex_to_rgb("#1C1334"), hex_to_rgb("#B278FF"), hex_to_rgb("#C9A0FF")),
            Self::LingXu => (hex_to_rgb("#1B333C"), hex_to_rgb("#0F1D26"), hex_to_rgb("#14262E"), hex_to_rgb("#E8C46A"), hex_to_rgb("#FFE59A")),
            Self::JiShi => (hex_to_rgb("#1A3832"), hex_to_rgb("#0D1F1D"), hex_to_rgb("#122924"), hex_to_rgb("#7BE0B8"), hex_to_rgb("#B2FFE0")),
            Self::SanXiu => (hex_to_rgb("#2C2A32"), hex_to_rgb("#17161E"), hex_to_rgb("#201E28"), hex_to_rgb("#E0C284"), hex_to_rgb("#F8DFAA")),
            Self::SpiritPet(g) => match g {
                Grade::Jia => (hex_to_rgb("#342416"), hex_to_rgb("#160F0A"), hex_to_rgb("#24180F"), hex_to_rgb("#F6C453"), hex_to_rgb("#FFE699")),
                Grade::Yi => (hex_to_rgb("#2A1B3E"), hex_to_rgb("#130C20"), hex_to_rgb("#1E1230"), hex_to_rgb("#B97AFF"), hex_to_rgb("#E0B8FF")),
                Grade::Bing => (hex_to_rgb("#173632"), hex_to_rgb("#0C1C1B"), hex_to_rgb("#112826"), hex_to_rgb("#52D4B0"), hex_to_rgb("#9BF7DF")),
                Grade::Ding => (hex_to_rgb("#1B2D44"), hex_to_rgb("#0E1826"), hex_to_rgb("#142234"), hex_to_rgb("#78B2E8"), hex_to_rgb("#B4DCFF")),
                Grade::Wu => (hex_to_rgb("#262830"), hex_to_rgb("#14161C"), hex_to_rgb("#1C1E26"), hex_to_rgb("#B2ADA2"), hex_to_rgb("#DDD7CC")),
            },
            Self::CelestialNpc => (hex_to_rgb("#342220"), hex_to_rgb("#181014"), hex_to_rgb("#241618"), hex_to_rgb("#F2C464"), hex_to_rgb("#FFE3A2")),
        }
    }
}

/// Golden-ratio 3/4 portrait camera preset.
#[derive(Debug, Clone, Copy)]
pub struct PortraitFraming {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub y_focus_frac: f32,
    pub half_h_frac: f32,
}

impl PortraitFraming {
    pub const HERO_BUST: Self = Self { yaw_deg: 18.0, pitch_deg: 5.5, y_focus_frac: 0.785, half_h_frac: 0.245 };
    pub const PET_BUST: Self = Self { yaw_deg: 22.0, pitch_deg: 9.0, y_focus_frac: 0.56, half_h_frac: 0.52 };

    pub fn for_model(model: &AssetModel) -> Self {
        if model.category.eq_ignore_ascii_case("creature") { crate::rendering::pet_portrait_framing::portrait_framing_for_creature(model) } else { Self::HERO_BUST }
    }
}

/// Three-point cinema studio lighting rig (warm key + cool fill + gilt/sect rim).
#[derive(Debug, Clone, Copy)]
pub struct PortraitLightRig {
    pub key_dir: Vec3,
    pub key_col: Vec3,
    pub fill_dir: Vec3,
    pub fill_col: Vec3,
    pub rim_dir: Vec3,
    pub rim_col: Vec3,
}

pub fn portrait_light_rig(theme: PortraitTheme) -> PortraitLightRig {
    let (_, _, _, _, rim_col) = theme.palette_rgb();
    PortraitLightRig {
        key_dir: Vec3::new(0.50, 0.62, 0.60).normalized(),
        key_col: Vec3::new(1.06, 0.99, 0.90),
        fill_dir: Vec3::new(-0.68, 0.22, 0.46).normalized(),
        fill_col: Vec3::new(0.46, 0.60, 0.78),
        rim_dir: Vec3::new(-0.48, 0.44, -0.76).normalized(),
        rim_col,
    }
}

/// Render any procedural catalog asset (pet / NPC / star boss / hero) via 3-point Portrait Studio.
pub fn render_asset_portrait_studio_rgba(
    catalog: &AssetCatalog,
    asset_id: &str,
    theme: PortraitTheme,
    grade: Option<Grade>,
    size: u32,
) -> Result<RgbaImage, String> {
    let model = match grade {
        Some(g) => catalog.compile_visual_with_grade(asset_id, g)?,
        None => catalog.compile_visual(asset_id)?,
    };
    let framing = PortraitFraming::for_model(&model);
    Ok(render_model_portrait_studio_rgba(&model, theme, framing, size))
}

/// Build the dedicated GPU 3/4 bust studio `Camera25D` & three-point `LocalPointLight` rig for `WgpuRenderer`.
pub fn portrait_studio_camera_and_lights(
    model: &AssetModel,
    theme: PortraitTheme,
) -> (Camera25D, Vec<ScenePointLight>) {
    let framing = PortraitFraming::for_model(model);
    let (bmin, bmax) = model.rest_bounds();
    let span_y = (bmax.y - bmin.y).max(0.65);
    let focus_y = bmin.y + span_y * framing.y_focus_frac;
    let cam = Camera25D {
        target: Vec3::new(0.0, focus_y, 0.0),
        half_height: (span_y * framing.half_h_frac).max(0.26),
        yaw_deg: framing.yaw_deg,
        pitch_deg: framing.pitch_deg,
        roll_deg: 0.0,
        distance: 12.0,
        outline_px: 0.85,
        vignette_strength: 0.16,
    };
    let (_, _, _, halo, rim) = theme.palette_rgb();
    let lights = vec![
        ScenePointLight::new([1.6, focus_y + 1.1, 1.9], [1.0, 0.93, 0.80], 1.15, 6.5, PointLightKind::Static),
        ScenePointLight::new([-2.0, focus_y + 0.3, 1.4], [0.55, 0.78, 1.0], 0.72, 6.5, PointLightKind::Static),
        ScenePointLight::new([-1.3, focus_y + 0.8, -1.8], [rim.x, rim.y, rim.z], 1.25, 5.5, PointLightKind::Static),
        ScenePointLight::new([0.8, focus_y - 0.3, -1.2], [halo.x, halo.y, halo.z], 0.55, 4.5, PointLightKind::Static),
    ];
    (cam, lights)
}

/// Render a high-resolution `256×256` or `512×512` 3-point cinema bust portrait on `WgpuRenderer`.
#[cfg(not(target_arch = "wasm32"))]
pub fn render_portrait_wgpu(
    renderer: &mut WgpuRenderer,
    catalog: &AssetCatalog,
    cache: &mut ProceduralMeshCache,
    asset_id: &str,
    theme: PortraitTheme,
    size: u32,
) -> Result<RenderedFrame, String> {
    let model = catalog.compile_visual(asset_id)?;
    let (cam, lights) = portrait_studio_camera_and_lights(&model, theme);
    let (bg_top, _, _, _, _) = theme.palette_rgb();
    let clear = [(bg_top.x * 0.65) as f64, (bg_top.y * 0.65) as f64, (bg_top.z * 0.65) as f64, 1.0];
    let mut req = SceneDrawRequest::new(asset_id, [0.0, 0.0, 0.0]);
    req.anim_name = Some("idle".into());
    req.time_sec = 0.25;
    renderer.set_extra_point_lights(lights);
    let res = renderer.render_scene_offscreen(catalog, cache, size, size, &cam, 0.25, clear, &[req]);
    renderer.set_extra_point_lights(Vec::new());
    res
}

/// Bounded LRU cache of `egui::TextureHandle` portraits (zero VRAM leak across repeated dress-ups).
pub struct PortraitLruCache {
    max_entries: usize,
    entries: HashMap<String, egui::TextureHandle>,
    order: VecDeque<String>,
}

impl Default for PortraitLruCache {
    fn default() -> Self {
        Self::new(64)
    }
}

impl PortraitLruCache {
    pub fn new(max_entries: usize) -> Self {
        Self { max_entries: max_entries.max(8), entries: HashMap::new(), order: VecDeque::new() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    pub fn get_or_insert_with<F>(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        build_rgba: F,
    ) -> Option<egui::TextureId>
    where
        F: FnOnce() -> Option<RgbaImage>,
    {
        if let Some(handle) = self.entries.get(key) {
            let tid = handle.id();
            if let Some(pos) = self.order.iter().position(|k| k == key) {
                self.order.remove(pos);
            }
            self.order.push_back(key.to_string());
            return Some(tid);
        }

        let rgba = build_rgba()?;
        let image = egui::ColorImage::from_rgba_unmultiplied([rgba.width as usize, rgba.height as usize], &rgba.data);
        let handle = ctx.load_texture(key.to_string(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.entries.insert(key.to_string(), handle);
        self.order.push_back(key.to_string());

        while self.entries.len() > self.max_entries {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        Some(tid)
    }
}
