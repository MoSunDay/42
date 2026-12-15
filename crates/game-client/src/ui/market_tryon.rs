//! Market (`万宝坊市`) Five-Tier Style Filtering & Pre-Purchase 3D Try-On Preview Engine.
//!
//! Pure-functional 3D composition & full-body turntable rasterizer:
//! - Composes the buyer's current hero base body + currently equipped slots, overriding ONLY
//!   the previewed listing's slot (ZERO mutation to the buyer's real `CharSnapshot`!).
//! - Produces both a canonical `__paperdoll__:` GPU cache key (for `WgpuRenderer` scenes)
//!   and an instant software RGBA8 full-body preview image (for Web modal / Native `egui` try-on).

use std::collections::BTreeMap;

use game_data::{EquipSlot, Grade};
use shared_proto::{
    extract_equipped_appearances, EquippedAppearanceEntry, MarketItemPayload,
};
use xianforge_core::core::math3d::{transform_normal_mat3, Mat4, Vec3};
use xianforge_core::core::palette::hex_to_rgb;
use xianforge_core::{compose_character_with_equipment, AssetModel, RgbaImage};

use crate::catalog::AssetCatalog;
use crate::paperdoll_cache::{
    appearance_entry_to_piece, paperdoll_asset_key_with_appearance,
};

use super::social_panel::SocialPanelState;

/// Pure immutable snapshot of an active pre-purchase 3D Try-On preview inside the Market.
#[derive(Debug, Clone, PartialEq)]
pub struct MarketTryOnPreview {
    pub listing_id: u64,
    pub hero_asset_id: String,
    pub preview_title: String,
    pub appearance_id: String,
    pub style_tag: String,
    pub slot: EquipSlot,
    pub grade: Grade,
    pub burn_active: bool,
    pub price_silver: u64,
    pub yaw_deg: f32,
    pub solo_plain_body: bool,
    pub composed_appearances: Vec<EquippedAppearanceEntry>,
    pub paperdoll_key: String,
}

/// Pure function: overlay one candidate equipment listing onto a buyer's current equipped slots
/// (or onto a naked `素白中衣` base body when `solo_plain_body == true`) without mutating inputs.
pub fn merge_tryon_appearances(
    current_equipped: &[EquippedAppearanceEntry],
    candidate: EquippedAppearanceEntry,
    solo_plain_body: bool,
) -> Vec<EquippedAppearanceEntry> {
    let slot_order = |s: EquipSlot| -> u8 {
        match s {
            EquipSlot::Armor => 0,
            EquipSlot::Boots => 1,
            EquipSlot::Belt => 2,
            EquipSlot::Helmet => 3,
            EquipSlot::Necklace => 4,
            EquipSlot::Weapon => 5,
        }
    };
    let mut by_slot: BTreeMap<u8, EquippedAppearanceEntry> = BTreeMap::new();
    if !solo_plain_body {
        for e in current_equipped {
            by_slot.insert(slot_order(e.slot), e.clone());
        }
    }
    by_slot.insert(slot_order(candidate.slot), candidate);
    by_slot.into_values().collect()
}

/// Pure full-body 3D turntable rasterizer for Market Try-On & Studio Dressing Room previews
/// (100% WASM-safe, zero disk IO, zero WebGL context interference).
pub fn render_paperdoll_tryon_preview(
    catalog: &AssetCatalog,
    hero_asset_id: &str,
    entries: &[EquippedAppearanceEntry],
    yaw_deg: f32,
    width: u32,
    height: u32,
) -> Result<RgbaImage, String> {
    let (raw_base, custom_app) = match hero_asset_id.split_once('@') {
        Some((hid, code)) => (hid, shared_proto::decode_appearance_code(code)),
        None => (hero_asset_id, None),
    };
    let base_id = if catalog.has_visual(raw_base) {
        raw_base
    } else {
        "hero_plain_male"
    };
    let resolved_bp = catalog.resolve_visual(base_id)?;
    let effective_bp = match custom_app {
        Some(ref app) => xianforge_core::apply_hero_appearance_patch(
            &resolved_bp,
            &crate::paperdoll_cache::hero_appearance_to_patch(app),
        ),
        None => resolved_bp,
    };
    let pieces: Vec<_> = entries.iter().filter_map(appearance_entry_to_piece).collect();
    let model = compose_character_with_equipment(&effective_bp, &pieces)?;
    Ok(rasterize_fullbody_turntable(
        &model,
        yaw_deg,
        width.clamp(96, 512),
        height.clamp(128, 640),
    ))
}

/// Pure head-and-shoulders 3/4 cinema-lit Hero Portrait rasterizer (custom face + hair + equipped gear).
pub fn render_hero_bust_portrait(
    catalog: &AssetCatalog,
    hero_asset_id: &str,
    entries: &[EquippedAppearanceEntry],
    size: u32,
) -> Result<RgbaImage, String> {
    render_hero_bust_portrait_themed(
        catalog,
        hero_asset_id,
        entries,
        crate::rendering::portrait_studio::PortraitTheme::SanXiu,
        size,
    )
}

/// Three-point cinema 3/4 Hero Bust Portrait rasterizer with sect-themed Guofeng ink backdrop.
pub fn render_hero_bust_portrait_themed(
    catalog: &AssetCatalog,
    hero_asset_id: &str,
    entries: &[EquippedAppearanceEntry],
    theme: crate::rendering::portrait_studio::PortraitTheme,
    size: u32,
) -> Result<RgbaImage, String> {
    let (raw_base, custom_app) = match hero_asset_id.split_once('@') {
        Some((hid, code)) => (hid, shared_proto::decode_appearance_code(code)),
        None => (hero_asset_id, None),
    };
    let base_id = if catalog.has_visual(raw_base) {
        raw_base
    } else {
        "hero_plain_male"
    };
    let resolved_bp = catalog.resolve_visual(base_id)?;
    let effective_bp = match custom_app {
        Some(ref app) => xianforge_core::apply_hero_appearance_patch(
            &resolved_bp,
            &crate::paperdoll_cache::hero_appearance_to_patch(app),
        ),
        None => resolved_bp,
    };
    let pieces: Vec<_> = entries.iter().filter_map(appearance_entry_to_piece).collect();
    let model = compose_character_with_equipment(&effective_bp, &pieces)?;
    let sz = size.clamp(48, 512);
    Ok(crate::rendering::portrait_studio::render_model_portrait_studio_rgba(
        &model,
        theme,
        crate::rendering::portrait_studio::PortraitFraming::HERO_BUST,
        sz,
    ))
}

/// Pure orthographic Z-buffered 3D full-body turntable renderer with warm Guofeng ink-gold backdrop.
pub fn rasterize_fullbody_turntable(
    model: &AssetModel,
    yaw_deg: f32,
    width: u32,
    height: u32,
) -> RgbaImage {
    rasterize_turntable_framed(model, yaw_deg, 11.0, 0.485, 0.525, width, height)
}

fn rasterize_turntable_framed(
    model: &AssetModel,
    yaw_deg: f32,
    pitch_deg: f32,
    y_focus_frac: f32,
    half_h_frac: f32,
    width: u32,
    height: u32,
) -> RgbaImage {
    let w = width as usize;
    let h = height as usize;
    let mut img = RgbaImage::new(width, height);

    let bg_top = hex_to_rgb("#162038");
    let bg_bot = hex_to_rgb("#0A0F1D");
    let gold_glow = hex_to_rgb("#E8BC58");
    for y in 0..height {
        let ty = y as f32 / (height.saturating_sub(1).max(1) as f32);
        let grad = bg_top.lerp(bg_bot, ty);
        for x in 0..width {
            let fx = (x as f32 / width as f32) * 2.0 - 1.0;
            let fy = (y as f32 / height as f32) * 2.0 - 1.0;
            let r2 = (fx * fx + (fy - 0.12) * (fy - 0.12)).min(1.8);
            let halo = (1.0 - r2 * 0.62).max(0.0) * 0.22;
            let c = (grad + gold_glow * halo).clamp01();
            img.set_pixel(
                x as i32,
                y as i32,
                [(c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8, 255],
            );
        }
    }

    let parts = model.posed_parts(Some("idle"), 0);
    let (bmin, bmax) = model.rest_bounds();
    let span_y = (bmax.y - bmin.y).max(1.25);
    let center = Vec3::new(0.0, bmin.y + span_y * y_focus_frac, 0.0);
    let half_h_world = (span_y * half_h_frac).max(0.32);

    let view = Mat4::isometric_camera(yaw_deg, pitch_deg, center, 10.0);
    let v_nm = view.normal_matrix();
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let scale = (half_h * 0.90) / half_h_world;

    let key_l = Vec3::new(0.42, 0.72, 0.56).normalized();
    let fill_l = Vec3::new(-0.52, 0.30, 0.40).normalized();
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
            let (sx0, sy0) = (half_w + p0.x * scale, half_h - p0.y * scale);
            let (sx1, sy1) = (half_w + p1.x * scale, half_h - p1.y * scale);
            let (sx2, sy2) = (half_w + p2.x * scale, half_h - p2.y * scale);
            let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
            if area.abs() < 1e-4 {
                continue;
            }
            let inv_area = 1.0 / area;
            let min_x = sx0.min(sx1).min(sx2).floor().max(0.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w - 1) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(0.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h - 1) as f32) as usize;

            let (n0, n1, n2) = (n_view[i0], n_view[i1], n_view[i2]);
            let (c0, c1, c2) = (part.colors[i0], part.colors[i1], part.colors[i2]);

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((sx1 - fx) * (sy2 - fy) - (sy1 - fy) * (sx2 - fx)) * inv_area;
                    let w1 = ((sx2 - fx) * (sy0 - fy) - (sy2 - fy) * (sx0 - fx)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = w0 * p0.z + w1 * p1.z + w2 * p2.z;
                    let idx = py * w + px;
                    if z <= z_buf[idx] {
                        continue;
                    }
                    if part.material.opacity >= 0.95 {
                        z_buf[idx] = z;
                    }
                    let n = (n0 * w0 + n1 * w1 + n2 * w2).normalized();
                    let alb = c0 * w0 + c1 * w1 + c2 * w2;
                    let col = if part.material.unlit {
                        (alb * (1.0 + part.material.emissive * 0.40)).clamp01()
                    } else {
                        let ndotl = n.dot(key_l).max(0.0);
                        let fill = n.dot(fill_l).max(0.0) * 0.25;
                        let diff = 0.36 + ndotl * 0.64 + fill;
                        let ndoth = n.dot(half_key).max(0.0);
                        let spec = ndoth.powf(22.0) * (0.14 + 0.42 * part.material.metallic);
                        let rim = (1.0 - n.dot(view_v).abs()).powf(2.4) * 0.22;
                        (alb * diff
                            + Vec3::ONE * spec
                            + gold_glow * rim
                            + alb * (part.material.emissive * 0.48))
                            .clamp01()
                    };
                    let a = part.material.opacity.clamp(0.0, 1.0);
                    if a < 0.98 {
                        let dst = img.get_pixel(px as u32, py as u32);
                        let blend = |src_f: f32, dst_u: u8| -> u8 {
                            ((src_f * 255.0 * a + dst_u as f32 * (1.0 - a)).clamp(0.0, 255.0)) as u8
                        };
                        img.set_pixel(
                            px as i32,
                            py as i32,
                            [blend(col.x, dst[0]), blend(col.y, dst[1]), blend(col.z, dst[2]), 255],
                        );
                    } else {
                        img.set_pixel(
                            px as i32,
                            py as i32,
                            [(col.x * 255.0) as u8, (col.y * 255.0) as u8, (col.z * 255.0) as u8, 255],
                        );
                    }
                }
            }
        }
    }
    img
}

impl SocialPanelState {
    /// Start or switch a pre-purchase 3D Try-On preview for an Equipment listing in the Market.
    /// Never modifies `self.char_snap`!
    pub fn start_market_tryon(
        &mut self,
        listing_id: u64,
        solo_plain_body: bool,
    ) -> Result<&MarketTryOnPreview, String> {
        let listing = self
            .market_listings
            .iter()
            .find(|l| l.listing_id == listing_id)
            .ok_or_else(|| format!("未找到拍品 #{listing_id}"))?;
        let MarketItemPayload::Equipment(eq) = &listing.item else {
            return Err("仅装备类拍品支持 3D 上身试穿预览".into());
        };
        let hero_asset_id = self
            .char_snap
            .as_ref()
            .map(|c| c.hero_asset_id.clone())
            .unwrap_or_else(|| "hero_jianxiake".to_string());
        let current_apps = self
            .char_snap
            .as_ref()
            .map(|c| extract_equipped_appearances(&c.equipment))
            .unwrap_or_default();
        let candidate = EquippedAppearanceEntry {
            slot: eq.slot,
            appearance_id: eq.appearance_id.clone(),
            grade: eq.grade,
            burn_active: eq.burn_active,
        };
        let composed = merge_tryon_appearances(&current_apps, candidate, solo_plain_body);
        let custom_app = self.char_snap.as_ref().and_then(|c| {
            if !c.sect_chosen || c.hero_asset_id.starts_with("hero_plain_") {
                Some(&c.appearance)
            } else {
                None
            }
        });
        let key = paperdoll_asset_key_with_appearance(&hero_asset_id, custom_app, &composed);
        let app_spec = self.data.equipment_appearance(&eq.appearance_id);
        let preview_title = app_spec
            .map(|a| a.name.clone())
            .unwrap_or_else(|| eq.name.clone());
        let style_tag = app_spec
            .map(|a| a.style_tag.clone())
            .unwrap_or_else(|| "custom".to_string());
        self.tryon_preview = Some(MarketTryOnPreview {
            listing_id,
            hero_asset_id,
            preview_title: preview_title.clone(),
            appearance_id: eq.appearance_id.clone(),
            style_tag,
            slot: eq.slot,
            grade: eq.grade,
            burn_active: eq.burn_active,
            price_silver: listing.price_silver,
            yaw_deg: 16.0,
            solo_plain_body,
            composed_appearances: composed,
            paperdoll_key: key,
        });
        self.feedback_banner = format!("[3D试穿] 正在上身预览「{preview_title}」（未购买，不影响实际属性）");
        Ok(self.tryon_preview.as_ref().unwrap())
    }

    pub fn rotate_market_tryon(&mut self, delta_yaw_deg: f32) {
        if let Some(p) = &mut self.tryon_preview {
            p.yaw_deg = (p.yaw_deg + delta_yaw_deg).rem_euclid(360.0);
        }
    }

    pub fn clear_market_tryon(&mut self) {
        self.tryon_preview = None;
    }
}
