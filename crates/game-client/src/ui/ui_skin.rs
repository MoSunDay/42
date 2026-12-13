//! Cross-platform (PC Native + Web WASM) Declarative Guofeng UI Skin Cache & 9-Slice Painter.
//!
//! Lazily compiles pure-text `assets/ui/*.yaml` blueprints via `xianforge_core::render_ui_blueprint_yaml`
//! into GPU `egui::TextureHandle` entries and renders pixel-sharp 9-slice frames, plaques,
//! recessed inputs, gilded/jade buttons, cloud dividers, and procedural emblem icons.

use std::collections::HashMap;

use xianforge_core::render_ui_blueprint_yaml;

use crate::assets::catalog::AssetCatalog;
use crate::assets::ui_blueprints::find_embedded_ui_yaml;
use crate::ui::ui_theme::{BG_PANEL, BORDER_GOLD, GOLD_HI, JADE_HI};

#[derive(Clone)]
pub struct CachedUiSkinTex {
    pub handle: egui::TextureHandle,
    pub size: [f32; 2],
    pub slice_9: [u32; 4],
}

/// Lazy texture cache for declarative `assets/ui/*.yaml` procedural textures.
#[derive(Default, Clone)]
pub struct UiSkinCache {
    textures: HashMap<String, CachedUiSkinTex>,
}

impl std::fmt::Debug for UiSkinCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiSkinCache")
            .field("loaded_count", &self.textures.len())
            .finish()
    }
}

impl UiSkinCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn loaded_count(&self) -> usize {
        self.textures.len()
    }

    /// Resolve and lazily compile a declarative UI YAML asset into an `egui::TextureHandle`.
    pub fn ensure(
        &mut self,
        ctx: &egui::Context,
        catalog: Option<&AssetCatalog>,
        id: &str,
    ) -> Option<&CachedUiSkinTex> {
        if !self.textures.contains_key(id) {
            let yaml = catalog
                .and_then(|c| c.ui_blueprint_yaml(id))
                .or_else(|| find_embedded_ui_yaml(id))?;
            let rendered = render_ui_blueprint_yaml(yaml).ok()?;
            let w = rendered.image.width as usize;
            let h = rendered.image.height as usize;
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rendered.image.data);
            let handle = ctx.load_texture(
                format!("xm_ui_skin:{id}"),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.textures.insert(
                id.to_string(),
                CachedUiSkinTex {
                    handle,
                    size: [w as f32, h as f32],
                    slice_9: rendered.slice_9,
                },
            );
        }
        self.textures.get(id)
    }
}

/// Paint a crisp 3×3 9-slice procedural texture into `target_rect` with unstretched corners.
pub fn paint_nine_slice(
    painter: &egui::Painter,
    tex: &CachedUiSkinTex,
    target_rect: egui::Rect,
    tint: egui::Color32,
) {
    let mut shapes = Vec::with_capacity(9);
    paint_nine_slice_into_shapes(tex, target_rect, tint, &mut shapes);
    painter.add(egui::Shape::Vec(shapes));
}

/// Draw a declarative 9-slice procedural Guofeng panel behind `add_contents`.
pub fn show_skinned_panel<R>(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    skin_id: &str,
    margin: egui::Margin,
    add_contents: impl FnOnce(&mut egui::Ui, &mut UiSkinCache) -> R,
) -> R {
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::NONE
        .inner_margin(margin)
        .show(ui, |ui| add_contents(ui, skin));
    let rect = inner.response.rect;
    if let Some(tex) = skin.ensure(ui.ctx(), catalog, skin_id).cloned() {
        let mut shapes = Vec::with_capacity(9);
        paint_nine_slice_into_shapes(&tex, rect, egui::Color32::WHITE, &mut shapes);
        ui.painter().set(bg_idx, egui::Shape::Vec(shapes));
    } else {
        ui.painter().set(
            bg_idx,
            egui::Shape::rect_filled(rect, 8.0, BG_PANEL.gamma_multiply(0.92)),
        );
    }
    inner.inner
}

fn paint_nine_slice_into_shapes(
    tex: &CachedUiSkinTex,
    target_rect: egui::Rect,
    tint: egui::Color32,
    out: &mut Vec<egui::Shape>,
) {
    let tid = tex.handle.id();
    let [tw, th] = tex.size;
    let [sl, st, sr, sb] = tex.slice_9;
    let push_quad = |out: &mut Vec<egui::Shape>, dst: egui::Rect, uv: egui::Rect| {
        let mut mesh = egui::Mesh::with_texture(tid);
        mesh.add_rect_with_uv(dst, uv, tint);
        out.push(egui::Shape::mesh(mesh));
    };
    if sl == 0 && st == 0 && sr == 0 && sb == 0 {
        push_quad(
            out,
            target_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        );
        return;
    }
    let rw = target_rect.width().max(1.0);
    let rh = target_rect.height().max(1.0);
    let dl = (sl as f32).min(rw * 0.45);
    let dr = (sr as f32).min(rw * 0.45);
    let dt = (st as f32).min(rh * 0.45);
    let db = (sb as f32).min(rh * 0.45);
    let xs = [target_rect.min.x, target_rect.min.x + dl, target_rect.max.x - dr, target_rect.max.x];
    let ys = [target_rect.min.y, target_rect.min.y + dt, target_rect.max.y - db, target_rect.max.y];
    let us = [0.0, (sl as f32 / tw).clamp(0.0, 0.49), (1.0 - sr as f32 / tw).clamp(0.51, 1.0), 1.0];
    let vs = [0.0, (st as f32 / th).clamp(0.0, 0.49), (1.0 - sb as f32 / th).clamp(0.51, 1.0), 1.0];
    for row in 0..3 {
        if ys[row + 1] <= ys[row] + 0.01 {
            continue;
        }
        for col in 0..3 {
            if xs[col + 1] <= xs[col] + 0.01 {
                continue;
            }
            push_quad(
                out,
                egui::Rect::from_min_max(egui::pos2(xs[col], ys[row]), egui::pos2(xs[col + 1], ys[row + 1])),
                egui::Rect::from_min_max(egui::pos2(us[col], vs[row]), egui::pos2(us[col + 1], vs[row + 1])),
            );
        }
    }
}

/// Paint the declarative gilded signboard plaque (`ui_login_plaque_banner`) with title & subtitle.
pub fn paint_skinned_plaque(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    skin_id: &str,
    size: egui::Vec2,
    title: &str,
    subtitle: &str,
) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if let Some(tex) = skin.ensure(ui.ctx(), catalog, skin_id).cloned() {
        paint_nine_slice(ui.painter(), &tex, rect, egui::Color32::WHITE);
    } else {
        ui.painter().rect_filled(rect, 8.0, BG_PANEL);
        ui.painter().rect_stroke(rect, 8.0, egui::Stroke::new(1.2, BORDER_GOLD), egui::StrokeKind::Inside);
    }
    ui.painter().text(
        egui::pos2(rect.center().x, rect.min.y + size.y * 0.38),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::proportional(21.0),
        GOLD_HI,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, rect.min.y + size.y * 0.74),
        egui::Align2::CENTER_CENTER,
        subtitle,
        egui::FontId::proportional(10.5),
        JADE_HI,
    );
}

/// Paint the ornamental Guofeng cloud-knot horizontal divider (`ui_divider_cloud`).
pub fn paint_skinned_divider(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    width: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width.max(40.0), 12.0), egui::Sense::hover());
    if let Some(tex) = skin.ensure(ui.ctx(), catalog, "ui_divider_cloud").cloned() {
        paint_nine_slice(ui.painter(), &tex, rect, egui::Color32::WHITE);
    } else {
        ui.painter().hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.0, BORDER_GOLD));
    }
}

/// Render a declarative 9-slice procedural Guofeng button with optional crisp procedural emblem icon.
#[allow(clippy::too_many_arguments)]
pub fn skinned_button(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    bg_id: &str,
    hover_bg_id: Option<&str>,
    emblem_id: Option<&str>,
    label: &str,
    size: egui::Vec2,
    text_color: egui::Color32,
    font_size: f32,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let active_bg = if enabled && resp.hovered() {
        hover_bg_id.unwrap_or(bg_id)
    } else {
        bg_id
    };
    let tint = if !enabled {
        egui::Color32::from_rgba_unmultiplied(180, 180, 180, 165)
    } else if resp.is_pointer_button_down_on() {
        egui::Color32::from_rgb(225, 215, 195)
    } else if resp.hovered() && hover_bg_id.is_none() {
        egui::Color32::from_rgb(255, 250, 236)
    } else {
        egui::Color32::WHITE
    };

    if let Some(tex) = skin.ensure(ui.ctx(), catalog, active_bg).cloned() {
        paint_nine_slice(ui.painter(), &tex, rect, tint);
    } else {
        ui.painter().rect_filled(rect, 6.0, BG_PANEL);
    }

    let fg_col = if enabled {
        text_color
    } else {
        text_color.gamma_multiply(0.55)
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(font_size),
        fg_col,
    );
    let icon_sz = if emblem_id.is_some() { (size.y * 0.52).clamp(13.0, 18.0) } else { 0.0 };
    let gap = if emblem_id.is_some() && !label.is_empty() { 5.0 } else { 0.0 };
    let content_w = icon_sz + gap + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;

    if let Some(eid) = emblem_id {
        if let Some(etex) = skin.ensure(ui.ctx(), catalog, eid).cloned() {
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(start_x + icon_sz * 0.5, rect.center().y),
                egui::vec2(icon_sz, icon_sz),
            );
            ui.painter().image(
                etex.handle.id(),
                icon_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                tint,
            );
        }
    }
    let text_pos = egui::pos2(
        start_x + icon_sz + gap,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, fg_col);
    resp
}

/// Render a declarative carved inkstone input slot (`ui_input_slot_9slice` / focus glow) around `TextEdit`.
pub fn skinned_text_edit(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    buf: &mut String,
    desired_width: f32,
    hint: &str,
    is_password: bool,
) -> egui::Response {
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(buf)
                    .password(is_password)
                    .frame(egui::Frame::NONE)
                    .desired_width((desired_width - 20.0).max(60.0))
                    .hint_text(hint),
            )
        });
    let resp = inner.inner;
    let skin_id = if resp.has_focus() {
        "ui_input_slot_focus_9slice"
    } else {
        "ui_input_slot_9slice"
    };
    if let Some(tex) = skin.ensure(ui.ctx(), catalog, skin_id).cloned() {
        let mut shapes = Vec::with_capacity(9);
        paint_nine_slice_into_shapes(&tex, inner.response.rect, egui::Color32::WHITE, &mut shapes);
        ui.painter().set(bg_idx, egui::Shape::Vec(shapes));
    }
    resp
}

/// Paint a small inline declarative procedural emblem icon (e.g. lotus or crest badge).
pub fn paint_inline_emblem(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    emblem_id: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    if let Some(tex) = skin.ensure(ui.ctx(), catalog, emblem_id).cloned() {
        ui.painter().image(
            tex.handle.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
}
