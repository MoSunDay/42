//! Cross-platform (`Native + wasm32`) procedural `ItemDef`, asset icon & 3D Try-On texture cache for `egui 0.36`.
//!
//! Rasterizes canonical `xianforge-core` 3D item/equipment/artifact blueprints on demand, composites
//! XianItem badges (gem `L1..L10` pill & bronze bound padlock seal), and caches live full-body
//! 3D Market Try-On turntable renders as `egui::TextureHandle`s.

use std::collections::HashMap;

use game_data::{Grade, ItemDef, SkillKind};
use shared_proto::{encode_appearance_code, extract_equipped_appearances, CharSnapshot};

use crate::atlas::render_procedural_icon;
use crate::catalog::AssetCatalog;
use crate::rendering::item_icon_overlay::{composite_item_icon_badges, derive_item_icon_badges};
use crate::paperdoll_cache::paperdoll_asset_key_with_appearance;
use crate::rendering::pet_portrait_framing::render_pet_stage_turntable_rgba;
use crate::rendering::portrait_studio::{render_asset_portrait_studio_rgba, PortraitLruCache, PortraitTheme};
use crate::ui::market_tryon::{render_hero_bust_portrait_themed, render_paperdoll_tryon_preview, MarketTryOnPreview};
use crate::ui::ui_theme::{grade_color, grade_seal_bg};

const FALLBACK_ICON_ASSET: &str = "item_spirit_crystal";

/// Lazily populated procedural item-icon & 3D try-on GPU texture cache shared by Native and WASM `egui`.
#[derive(Default)]
pub struct ItemIconCache {
    textures: HashMap<String, egui::TextureHandle>,
    portraits: PortraitLruCache,
}

impl ItemIconCache {
    pub fn new() -> Self {
        Self { textures: HashMap::new(), portraits: PortraitLruCache::default() }
    }

    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    pub fn portrait_cache_len(&self) -> usize {
        self.portraits.len()
    }

    pub(crate) fn get_texture_id(&self, key: &str) -> Option<egui::TextureId> {
        self.textures.get(key).map(|h| h.id())
    }

    pub(crate) fn insert_texture(&mut self, ctx: &egui::Context, key: String, image: egui::ColorImage) -> egui::TextureId {
        let handle = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.textures.insert(key, handle);
        tid
    }

    pub fn clear(&mut self) {
        self.textures.clear();
        self.portraits.clear();
    }

    /// Rasterize (once) and return the cached `egui::TextureId` for `def` at `grade`, `bound_override`, and `size`.
    pub fn ensure_item_icon(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        def: &ItemDef,
        grade: Grade,
        bound_override: Option<bool>,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(32, 128);
        let badges = derive_item_icon_badges(def, bound_override);
        let key = format!(
            "item:{}:{:?}:g{}:b{}:{}",
            def.id.as_str(),
            grade,
            badges.gem_level.unwrap_or(0),
            u8::from(badges.bound),
            px
        );
        if let Some(handle) = self.textures.get(&key) {
            return Some(handle.id());
        }

        let model = catalog
            .compile_visual_with_grade(&def.icon_asset_id, grade)
            .or_else(|_| catalog.compile_visual_with_grade(FALLBACK_ICON_ASSET, grade))
            .ok()?;
        let mut rgba = render_procedural_icon(&model, grade, false, px);
        composite_item_icon_badges(&mut rgba, badges);

        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width as usize, rgba.height as usize],
            &rgba.data,
        );
        let handle = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.textures.insert(key, handle);
        Some(tid)
    }

    /// Rasterize (once) and return the cached `egui::TextureId` for any procedural asset ID & grade.
    pub fn ensure_asset_icon(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        asset_id: &str,
        grade: Grade,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(32, 128);
        let key = format!("asset:{asset_id}:{grade:?}:{px}");
        if let Some(handle) = self.textures.get(&key) {
            return Some(handle.id());
        }
        let model = catalog
            .compile_visual_with_grade(asset_id, grade)
            .or_else(|_| catalog.compile_visual_with_grade(FALLBACK_ICON_ASSET, grade))
            .ok()?;
        let rgba = render_procedural_icon(&model, grade, false, px);
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width as usize, rgba.height as usize],
            &rgba.data,
        );
        let handle = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.textures.insert(key, handle);
        Some(tid)
    }

    /// Rasterize (cached per paperdoll key + yaw) the live 3D Market Try-On full-body turntable portrait.
    pub fn ensure_tryon_preview(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        preview: &MarketTryOnPreview,
        width: u32,
        height: u32,
    ) -> Option<egui::TextureId> {
        let yaw_bucket = preview.yaw_deg.round() as i32;
        let key = format!("tryon:{}:{yaw_bucket}:{width}x{height}", preview.paperdoll_key);
        if let Some(handle) = self.textures.get(&key) {
            return Some(handle.id());
        }
        let rgba = render_paperdoll_tryon_preview(
            catalog,
            &preview.hero_asset_id,
            &preview.composed_appearances,
            preview.yaw_deg,
            width,
            height,
        )
        .ok()?;
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width as usize, rgba.height as usize],
            &rgba.data,
        );
        let handle = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.textures.insert(key, handle);
        Some(tid)
    }

    /// Rasterize (LRU-cached per appearance + equipped set + sect theme) a 3-point cinema 3/4 Hero Bust Portrait.
    pub fn ensure_hero_portrait(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        snap: &CharSnapshot,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(48, 256);
        let theme = PortraitTheme::from_class_id(snap.class_id, snap.sect_chosen);
        let apps = extract_equipped_appearances(&snap.equipment);
        let pd_key = paperdoll_asset_key_with_appearance(&snap.hero_asset_id, Some(&snap.appearance), &apps);
        let key = format!("portrait_v2:{}:{pd_key}:{px}", theme.cache_tag());
        let encoded = format!("{}@{}", snap.hero_asset_id, encode_appearance_code(&snap.appearance));
        self.portraits.get_or_insert_with(ctx, &key, || {
            render_hero_bust_portrait_themed(catalog, &encoded, &apps, theme, px).ok()
        })
    }

    /// Rasterize (LRU-cached) a 3-point cinema 3/4 Spirit Pet Bust Portrait with Tiangan grade backdrop.
    pub fn ensure_pet_portrait(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        asset_id: &str,
        grade: Grade,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(48, 256);
        let theme = PortraitTheme::SpiritPet(grade);
        let key = format!("pet_portrait_v2:{asset_id}:{}:{px}", theme.cache_tag());
        let resolved_id = if catalog.has_visual(asset_id) { asset_id } else { "pet_paopao" };
        self.portraits.get_or_insert_with(ctx, &key, || {
            render_asset_portrait_studio_rgba(catalog, resolved_id, theme, Some(grade), px).ok()
        })
    }

    /// Rasterize (LRU-cached) a 3-point cinema 3/4 NPC / Celestial Boss Dialogue Bust Portrait.
    pub fn ensure_npc_portrait(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        asset_id: &str,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(48, 256);
        let theme = PortraitTheme::CelestialNpc;
        let key = format!("npc_portrait_v2:{asset_id}:{px}");
        let resolved_id = if catalog.has_visual(asset_id) {
            asset_id
        } else if catalog.has_visual("boss_star_mansion") {
            "boss_star_mansion"
        } else {
            "hero_jianxiake"
        };
        self.portraits.get_or_insert_with(ctx, &key, || {
            render_asset_portrait_studio_rgba(catalog, resolved_id, theme, None, px).ok()
        })
    }

    /// Rasterize (once per appearance + equipped set) a full-body 3D paperdoll preview for Bag/Stats.
    pub fn ensure_hero_fullbody(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        snap: &CharSnapshot,
        width: u32,
        height: u32,
    ) -> Option<egui::TextureId> {
        let apps = extract_equipped_appearances(&snap.equipment);
        let pd_key = paperdoll_asset_key_with_appearance(&snap.hero_asset_id, Some(&snap.appearance), &apps);
        let key = format!("hero_body:{pd_key}:{width}x{height}");
        if let Some(handle) = self.textures.get(&key) {
            return Some(handle.id());
        }
        let encoded = format!("{}@{}", snap.hero_asset_id, encode_appearance_code(&snap.appearance));
        let rgba = render_paperdoll_tryon_preview(catalog, &encoded, &apps, 14.0, width, height).ok()?;
        Some(self.insert_rgba_texture(ctx, key, rgba))
    }

    fn insert_rgba_texture(&mut self, ctx: &egui::Context, key: String, rgba: xianforge_core::RgbaImage) -> egui::TextureId {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width as usize, rgba.height as usize],
            &rgba.data,
        );
        let handle = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
        let tid = handle.id();
        self.textures.insert(key, handle);
        tid
    }


    /// Rasterize (cached) any of the 86 Summoned Beast SDF Guofeng skill badges (`p_*` / `sp_*`).
    pub fn ensure_pet_skill_icon(
        &mut self,
        ctx: &egui::Context,
        skill_id: &str,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(24, 160);
        let key = format!("pet_skill_sdf:{skill_id}:{px}");
        if let Some(handle) = self.textures.get(&key) {
            return Some(handle.id());
        }
        let rgba = xianforge_core::render_pet_skill_icon_rgba(skill_id, px);
        Some(self.insert_rgba_texture(ctx, key, rgba))
    }

    /// Rasterize (cached) either a canonical Pet SDF badge (86 skills), a Class SDF skill badge
    /// (30 skills), or gracefully fall back to the procedural 3D VFX icon for custom entries.
    pub fn ensure_skill_badge_by_id(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        skill_id: &str,
        vfx_asset_id: &str,
        kind: SkillKind,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(24, 160);
        if xianforge_core::is_pet_skill_icon_id(skill_id) {
            return self.ensure_pet_skill_icon(ctx, skill_id, px);
        }
        if xianforge_core::ALL_SKILL_AND_PASSIVE_ICON_IDS.contains(&skill_id) {
            let key = format!("class_skill_sdf:{skill_id}:{px}");
            if let Some(handle) = self.textures.get(&key) {
                return Some(handle.id());
            }
            let rgba = xianforge_core::render_skill_icon_rgba(skill_id, px);
            return Some(self.insert_rgba_texture(ctx, key, rgba));
        }
        self.ensure_skill_icon(ctx, catalog, vfx_asset_id, kind, px)
    }

    /// Rasterize (LRU-cached, 15-degree yaw bucket) a transparent 360-degree rotatable pet figure.
    pub fn ensure_pet_turntable(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        asset_id: &str,
        grade: Grade,
        yaw_deg: f32,
        size: u32,
    ) -> Option<egui::TextureId> {
        let px = size.clamp(96, 320);
        let bucket = ((yaw_deg.rem_euclid(360.0) / 15.0).round() as i32).rem_euclid(24);
        let snapped_yaw = bucket as f32 * 15.0;
        let key = format!("pet_turntable_v1:{asset_id}:{grade:?}:y{bucket}:{px}");
        let resolved_id = if catalog.has_visual(asset_id) { asset_id } else { "pet_paopao" };
        self.portraits.get_or_insert_with(ctx, &key, || {
            render_pet_stage_turntable_rgba(catalog, resolved_id, grade, snapped_yaw, px).ok()
        })
    }

    /// Rasterize (once) a procedural VFX skill icon for battle spell cards.
    pub fn ensure_skill_icon(
        &mut self,
        ctx: &egui::Context,
        catalog: &AssetCatalog,
        vfx_asset_id: &str,
        kind: SkillKind,
        size: u32,
    ) -> Option<egui::TextureId> {
        let grade = match kind {
            SkillKind::Seal | SkillKind::Debuff => Grade::Yi,
            SkillKind::Heal | SkillKind::Cleanse | SkillKind::Revive => Grade::Bing,
            SkillKind::Buff | SkillKind::CounterStance => Grade::Ding,
            _ => Grade::Jia,
        };
        let fallback = match kind {
            SkillKind::Heal | SkillKind::Cleanse => "vfx_heal_aura",
            SkillKind::Revive => "vfx_revive_lotus",
            SkillKind::Seal | SkillKind::Debuff => "vfx_seal_talisman",
            SkillKind::MagicAttack => "vfx_lightning_strike",
            SkillKind::Buff | SkillKind::CounterStance => "vfx_buff_shield",
            _ => "vfx_triple_slash",
        };
        let aid = if catalog.has_visual(vfx_asset_id) {
            vfx_asset_id
        } else {
            fallback
        };
        self.ensure_asset_icon(ctx, catalog, aid, grade, size)
    }
}

/// Paint a crisp procedural item icon tile (with quality border + gem/bound badges) inside an `egui::Ui`.
#[allow(clippy::too_many_arguments)]
pub fn paint_item_icon(
    ui: &mut egui::Ui,
    cache: Option<&mut ItemIconCache>,
    catalog: Option<&AssetCatalog>,
    def: Option<&ItemDef>,
    grade: Grade,
    bound_override: Option<bool>,
    display_px: f32,
) -> egui::Response {
    let size = egui::vec2(display_px, display_px);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let tex_id = match (cache, catalog, def) {
        (Some(c), Some(cat), Some(d)) => {
            c.ensure_item_icon(ui.ctx(), cat, d, grade, bound_override, (display_px * 2.0) as u32)
        }
        _ => None,
    };
    paint_icon_texture_rect(ui, rect, tex_id, grade, display_px);
    resp
}

/// Paint a crisp procedural asset icon tile (for Growth Equipment/Forge/Artifacts & Market listings).
pub fn paint_asset_icon(
    ui: &mut egui::Ui,
    cache: Option<&mut ItemIconCache>,
    catalog: Option<&AssetCatalog>,
    asset_id: &str,
    grade: Grade,
    display_px: f32,
) -> egui::Response {
    let size = egui::vec2(display_px, display_px);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let tex_id = match (cache, catalog) {
        (Some(c), Some(cat)) => c.ensure_asset_icon(ui.ctx(), cat, asset_id, grade, (display_px * 2.0) as u32),
        _ => None,
    };
    paint_icon_texture_rect(ui, rect, tex_id, grade, display_px);
    resp
}

pub(crate) fn paint_icon_texture_rect(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    tex_id: Option<egui::TextureId>,
    grade: Grade,
    display_px: f32,
) {
    let p = ui.painter();
    p.rect_filled(rect, 4.0, grade_seal_bg(grade));
    if let Some(tid) = tex_id {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        p.image(tid, rect.shrink(1.0), uv, egui::Color32::WHITE);
    } else {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            grade.zh_name(),
            egui::FontId::proportional((display_px * 0.42).max(10.0)),
            grade_color(grade),
        );
    }
    p.rect_stroke(rect, 4.0, egui::Stroke::new(1.2, grade_color(grade)), egui::StrokeKind::Inside);
}
