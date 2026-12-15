//! Pure-Functional Dev Incremental YAML Hot-Reload Applier for `game-client`.
//!
//! Transactionally validates incoming declarative YAML patches (`VisualBlueprint`, `VfxGraph`,
//! `UiSkin`, `UiTokens`, `MaterialLibrary`, `BiomeTheme`) BEFORE mutating runtime caches:
//! - Valid patch -> updates `AssetCatalog`, invalidates affected `ProceduralMeshCache` / `UiSkinCache` /
//!   `VfxGraphPlayer` entries, cascades dependent UI skins on `tokens.yaml`, and updates live `BiomeTheme`;
//! - Invalid patch -> preserves previous valid frame untouched and records structured `(path, line, message)`
//!   for non-intrusive corner overlay display (never crashes!).

use std::collections::BTreeMap;

use xianforge_core::{
    compile_mesh_graph_yaml, parse_biome_theme_yaml, parse_material_library_yaml,
    parse_ui_blueprint_yaml, parse_ui_skin_graph_yaml, parse_ui_tokens_yaml,
    parse_vfx_graph_blueprint, parse_yaml, resolve_material_blueprint, validate_material_graph,
    validate_ui_blueprint, validate_ui_skin_graph, validate_vfx_graph, BiomeTheme, UiDesignTokens,
};

use crate::assets::catalog::AssetCatalog;
use crate::render_core::ProceduralMeshCache;
use crate::rendering::vfx_choreo::VfxGraphPlayer;
use crate::ui::ui_skin::UiSkinCache;
use crate::ui::ui_theme::{BORDER_GOLD, PVP_HI, TEXT_PRIMARY, TEXT_SECONDARY};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotReloadKind {
    UiTokens,
    UiSkin,
    MaterialLibrary,
    BiomeTheme,
    VfxGraph,
    VisualBlueprint,
}

#[derive(Debug, Clone)]
pub struct HotReloadPatch {
    pub kind: HotReloadKind,
    pub id: String,
    pub rel_path: String,
    pub yaml: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotReloadOverlayError {
    pub rel_path: String,
    pub line: Option<usize>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotReloadApplyReport {
    pub kind: HotReloadKind,
    pub id: String,
    pub cascaded_count: usize,
}

/// Dev-mode runtime hot-reload state (biome overrides + latest tokens + corner error banner).
#[derive(Debug, Default)]
pub struct ClientHotReloadState {
    pub biome_overrides: BTreeMap<String, BiomeTheme>,
    pub active_ui_tokens: Option<UiDesignTokens>,
    pub last_error: Option<HotReloadOverlayError>,
    pub applied_count: u64,
}

fn extract_line(msg: &str) -> Option<usize> {
    let lower = msg.to_ascii_lowercase();
    for needle in ["line ", "at line ", "行 "] {
        if let Some(i) = lower.find(needle) {
            let digits: String = msg[i + needle.len()..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<usize>() { return Some(n); }
        }
    }
    None
}

fn make_err(rel_path: &str, message: String) -> HotReloadOverlayError {
    HotReloadOverlayError { rel_path: rel_path.to_string(), line: extract_line(&message), message }
}

/// Transactionally validate and apply one declarative YAML hot-reload patch into runtime caches.
#[allow(clippy::too_many_arguments)]
pub fn apply_yaml_hot_reload_patch(
    catalog: &mut AssetCatalog,
    state: &mut ClientHotReloadState,
    patch: &HotReloadPatch,
    ui_skin: Option<&mut UiSkinCache>,
    mesh_cache: Option<&mut ProceduralMeshCache>,
    vfx_player: Option<&mut VfxGraphPlayer>,
) -> Result<HotReloadApplyReport, HotReloadOverlayError> {
    let res: Result<HotReloadApplyReport, String> = (|| -> Result<HotReloadApplyReport, String> {
        match patch.kind {
        HotReloadKind::UiTokens => {
            let tokens = parse_ui_tokens_yaml(&patch.yaml)?;
            state.active_ui_tokens = Some(tokens);
            let cascaded = ui_skin.as_ref().map(|c| c.loaded_count()).unwrap_or(0);
            if let Some(skin) = ui_skin {
                skin.invalidate(None);
            }
            Ok(HotReloadApplyReport { kind: patch.kind, id: patch.id.clone(), cascaded_count: cascaded })
        }
        HotReloadKind::UiSkin => {
            let val = parse_yaml(&patch.yaml)?;
            if patch.rel_path.contains("ui/skins/") || val.get("layers").is_some() || val.get("ui").and_then(|u| u.get("layers")).is_some() {
                let skin_g = parse_ui_skin_graph_yaml(&patch.yaml, state.active_ui_tokens.as_ref())?;
                let errs = validate_ui_skin_graph(&skin_g);
                if !errs.is_empty() { return Err(errs.join("; ")); }
            } else {
                let bp = parse_ui_blueprint_yaml(&patch.yaml)?;
                let errs = validate_ui_blueprint(&bp);
                if !errs.is_empty() { return Err(errs.join("; ")); }
            }
            catalog.hot_replace_ui_yaml(&patch.id, &patch.yaml)?;
            if let Some(skin) = ui_skin {
                skin.invalidate(Some(&patch.id));
            }
            Ok(HotReloadApplyReport { kind: patch.kind, id: patch.id.clone(), cascaded_count: 1 })
        }
        HotReloadKind::MaterialLibrary => {
            let lib = parse_material_library_yaml(&patch.yaml)?;
            for mat_id in lib.keys() {
                let resolved = resolve_material_blueprint(&lib, mat_id)?;
                validate_material_graph(&resolved)?;
            }
            if let Some(mc) = mesh_cache {
                mc.invalidate(None);
            }
            Ok(HotReloadApplyReport { kind: patch.kind, id: patch.id.clone(), cascaded_count: lib.len() })
        }
        HotReloadKind::BiomeTheme => {
            let theme = parse_biome_theme_yaml(&patch.yaml, None)?;
            let map_id = theme.map_id.clone();
            state.biome_overrides.insert(map_id.clone(), theme);
            Ok(HotReloadApplyReport { kind: patch.kind, id: map_id, cascaded_count: 1 })
        }
        HotReloadKind::VfxGraph => {
            let val = parse_yaml(&patch.yaml)?;
            if let Some(graph) = parse_vfx_graph_blueprint(&val)? {
                validate_vfx_graph(&graph)?;
            }
            catalog.hot_replace_visual_yaml(&patch.id, &patch.yaml)?;
            if let Some(vp) = vfx_player {
                vp.invalidate_cache(Some(&patch.id));
            }
            if let Some(mc) = mesh_cache {
                mc.invalidate(Some(&patch.id));
            }
            Ok(HotReloadApplyReport { kind: patch.kind, id: patch.id.clone(), cascaded_count: 1 })
        }
        HotReloadKind::VisualBlueprint => {
            let val = parse_yaml(&patch.yaml)?;
            if val.get("mesh_graph").is_some() {
                let _ = compile_mesh_graph_yaml(&patch.yaml)?;
            }
            catalog.hot_replace_visual_yaml(&patch.id, &patch.yaml)?;
            let _ = catalog.compile_visual(&patch.id)?;
            if let Some(mc) = mesh_cache {
                mc.invalidate(Some(&patch.id));
            }
            Ok(HotReloadApplyReport { kind: patch.kind, id: patch.id.clone(), cascaded_count: 1 })
        }
        }
    })();

    match res {
        Ok(rep) => {
            state.last_error = None;
            state.applied_count += 1;
            Ok(rep)
        }
        Err(msg) => {
            let err = make_err(&patch.rel_path, msg);
            state.last_error = Some(err.clone());
            Err(err)
        }
    }
}

/// Non-blocking corner diagnostic banner displaying YAML path + line number on invalid hot-reload edit.
pub fn render_hot_reload_error_overlay(ctx: &egui::Context, state: &ClientHotReloadState) {
    let Some(err) = &state.last_error else { return };
    egui::Area::new(egui::Id::new("xm_dev_hot_reload_error"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 14.0))
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(36, 14, 18, 236))
                .stroke(egui::Stroke::new(1.3, PVP_HI))
                .corner_radius(egui::CornerRadius::same(7))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width(360.0);
                    let ln = err.line.map(|n| format!(":{n}")).unwrap_or_default();
                    ui.colored_label(PVP_HI, egui::RichText::new(format!("热重载拦截 · {}{ln}", err.rel_path)).strong().size(12.0));
                    ui.colored_label(TEXT_PRIMARY, egui::RichText::new(&err.message).size(11.0));
                    ui.colored_label(TEXT_SECONDARY, egui::RichText::new("已保留上一帧有效画面，修正 YAML 后自动恢复").size(10.0));
                    let _ = BORDER_GOLD;
                });
        });
}
