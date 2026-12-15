//! Declarative Pure-Text Procedural Guofeng UI Asset Engine (`assets/ui/*.yaml`).
//!
//! Zero static PNGs, 100% deterministic pure Rust, shared identically by:
//! - `xianforge-studio` CUI (`xianforge ui list|check|render|scaffold|inspect`)
//! - `game-client` Native Desktop & Web WASM (`egui-wgpu` 9-slice & emblem skinning).

pub mod graph;
mod graph_ornaments;
pub mod graph_render;
mod render_emblems;
mod render_primitives;
mod sdf;
pub mod svg_raster;
pub mod tokens;

use crate::core::data::{parse_yaml, Value};
use crate::image::RgbaImage;

pub use graph::{
    is_ui_skin_graph_value, parse_ui_skin_graph_value, parse_ui_skin_graph_yaml,
    validate_ui_skin_graph, UiBlendMode, UiInteractionState, UiLayer, UiSkinGraph, UiStateOverride,
};
pub use graph_render::render_ui_skin_graph;
pub use tokens::{
    default_embedded_ui_tokens, parse_ui_tokens_yaml, UiDesignTokens, UiMaterialToken,
};
pub use render_emblems::render_emblem_icon;
pub use render_primitives::{
    render_button_9slice, render_divider_ornament, render_input_9slice, render_panel_9slice,
    render_plaque_banner,
};

/// Declarative UI asset structural archetype.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAssetKind {
    Panel9Slice,
    PlaqueBanner,
    Button9Slice,
    Input9Slice,
    DividerOrnament,
    EmblemIcon,
}

impl UiAssetKind {
    pub fn from_str_id(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "panel_9slice" | "panel" => Ok(Self::Panel9Slice),
            "plaque_banner" | "plaque" | "banner" => Ok(Self::PlaqueBanner),
            "button_9slice" | "button" => Ok(Self::Button9Slice),
            "input_9slice" | "input" => Ok(Self::Input9Slice),
            "divider_ornament" | "divider" => Ok(Self::DividerOrnament),
            "emblem_icon" | "emblem" | "icon" => Ok(Self::EmblemIcon),
            other => Err(format!("Unsupported ui.kind '{other}'")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Panel9Slice => "panel_9slice",
            Self::PlaqueBanner => "plaque_banner",
            Self::Button9Slice => "button_9slice",
            Self::Input9Slice => "input_9slice",
            Self::DividerOrnament => "divider_ornament",
            Self::EmblemIcon => "emblem_icon",
        }
    }
}

/// Declarative procedural emblem glyph kinds (zero Unicode tofu).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiGlyphKind {
    None,
    SwordCrest,
    Dice,
    Reset,
    Rotate,
    Male,
    Female,
    BackArrow,
    Lotus,
    EyeOpen,
    EyeClosed,
    Spark,
}

impl UiGlyphKind {
    pub fn from_str_id(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "none" => Ok(Self::None),
            "sword_crest" | "sword" => Ok(Self::SwordCrest),
            "dice" | "random" => Ok(Self::Dice),
            "reset" => Ok(Self::Reset),
            "rotate" | "compass" => Ok(Self::Rotate),
            "male" => Ok(Self::Male),
            "female" => Ok(Self::Female),
            "back_arrow" | "back" => Ok(Self::BackArrow),
            "lotus" => Ok(Self::Lotus),
            "eye_open" | "eye" => Ok(Self::EyeOpen),
            "eye_closed" | "eye_off" => Ok(Self::EyeClosed),
            "spark" | "star" => Ok(Self::Spark),
            other => Err(format!("Unsupported ui.ornaments.glyph '{other}'")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::SwordCrest => "sword_crest",
            Self::Dice => "dice",
            Self::Reset => "reset",
            Self::Rotate => "rotate",
            Self::Male => "male",
            Self::Female => "female",
            Self::BackArrow => "back_arrow",
            Self::Lotus => "lotus",
            Self::EyeOpen => "eye_open",
            Self::EyeClosed => "eye_closed",
            Self::Spark => "spark",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UiPalette {
    pub bg_top: String,
    pub bg_bot: String,
    pub border: String,
    pub highlight: String,
    pub accent: String,
    pub inner_rim: String,
}

#[derive(Debug, Clone)]
pub struct UiOrnaments {
    pub double_gilt_rim: bool,
    pub corner_cloud_scroll: bool,
    pub jade_studs: bool,
    pub top_specular_sheen: bool,
    pub inner_scroll_glow: bool,
    pub inset_shadow: bool,
    pub side_rivets: bool,
    pub glyph: UiGlyphKind,
}

/// Pure-text declarative UI asset blueprint parsed from `assets/ui/*.yaml`.
#[derive(Debug, Clone)]
pub struct UiAssetBlueprint {
    pub id: String,
    pub name: String,
    pub screen: String,
    pub kind: UiAssetKind,
    pub width: u32,
    pub height: u32,
    /// `[left, top, right, bottom]` 9-slice margins in pixels (`[0,0,0,0]` for non-9-slice emblems/dividers).
    pub slice_9: [u32; 4],
    pub radius: f32,
    pub alpha: u8,
    pub palette: UiPalette,
    pub ornaments: UiOrnaments,
}

/// Deterministic rendered UI texture + metadata returned by the procedural UI engine.
#[derive(Debug, Clone)]
pub struct RenderedUiAsset {
    pub id: String,
    pub kind: UiAssetKind,
    pub slice_9: [u32; 4],
    pub image: RgbaImage,
}

/// Parse a declarative `assets/ui/*.yaml` [`Value`] tree into [`UiAssetBlueprint`].
pub fn parse_ui_blueprint(val: &Value) -> Result<UiAssetBlueprint, String> {
    let id = val.get_str("id", "").trim().to_string();
    if id.is_empty() {
        return Err("UI blueprint missing non-empty 'id'".into());
    }
    let category = val.get_str("category", "");
    if category != "ui" {
        return Err(format!("UI blueprint '{id}' must declare category: ui (got '{category}')"));
    }
    let ui = val
        .get("ui")
        .ok_or_else(|| format!("UI blueprint '{id}' missing 'ui' section"))?;
    let kind = UiAssetKind::from_str_id(&ui.get_str("kind", "panel_9slice"))?;
    let width = ui.get_i64("width", 96).clamp(16, 512) as u32;
    let height = ui.get_i64("height", 96).clamp(8, 512) as u32;
    let slice_9 = parse_slice_9(ui.get("slice_9"));
    let radius = ui.get_f32("radius", 10.0).clamp(0.0, 64.0);
    let alpha = ui.get_i64("alpha", 242).clamp(0, 255) as u8;

    let pal = ui.get("palette");
    let p_str = |k: &str, d: &str| pal.map(|m| m.get_str(k, d)).unwrap_or_else(|| d.to_string());
    let palette = UiPalette {
        bg_top: p_str("bg_top", "#151D34"),
        bg_bot: p_str("bg_bot", "#0A0F1E"),
        border: p_str("border", "#C99A44"),
        highlight: p_str("highlight", "#FCE7A2"),
        accent: p_str("accent", "#2DD4BF"),
        inner_rim: p_str("inner_rim", "#5C4520"),
    };

    let orn = ui.get("ornaments");
    let o_bool = |k: &str, d: bool| orn.map(|m| m.get_bool(k, d)).unwrap_or(d);
    let glyph_str = orn.map(|m| m.get_str("glyph", "none")).unwrap_or_else(|| "none".into());
    let ornaments = UiOrnaments {
        double_gilt_rim: o_bool("double_gilt_rim", true),
        corner_cloud_scroll: o_bool("corner_cloud_scroll", false),
        jade_studs: o_bool("jade_studs", false),
        top_specular_sheen: o_bool("top_specular_sheen", true),
        inner_scroll_glow: o_bool("inner_scroll_glow", false),
        inset_shadow: o_bool("inset_shadow", false),
        side_rivets: o_bool("side_rivets", false),
        glyph: UiGlyphKind::from_str_id(&glyph_str)?,
    };

    Ok(UiAssetBlueprint {
        id: id.clone(),
        name: val.get_str("name", &id),
        screen: ui.get_str("screen", "shared"),
        kind,
        width,
        height,
        slice_9,
        radius,
        alpha,
        palette,
        ornaments,
    })
}

fn parse_slice_9(v: Option<&Value>) -> [u32; 4] {
    let Some(Value::Seq(arr)) = v else {
        return [0, 0, 0, 0];
    };
    if arr.len() < 4 {
        return [0, 0, 0, 0];
    }
    [
        arr[0].as_i64().unwrap_or(0).max(0) as u32,
        arr[1].as_i64().unwrap_or(0).max(0) as u32,
        arr[2].as_i64().unwrap_or(0).max(0) as u32,
        arr[3].as_i64().unwrap_or(0).max(0) as u32,
    ]
}

/// Parse declarative YAML text directly into a [`UiAssetBlueprint`].
pub fn parse_ui_blueprint_yaml(yaml: &str) -> Result<UiAssetBlueprint, String> {
    let val = parse_yaml(yaml)?;
    parse_ui_blueprint(&val)
}

/// Validate dimensions, 9-slice invariants, and hex colors on a declarative UI blueprint.
pub fn validate_ui_blueprint(bp: &UiAssetBlueprint) -> Vec<String> {
    let mut errs = Vec::new();
    if bp.slice_9[0] + bp.slice_9[2] >= bp.width {
        errs.push(format!(
            "{}: horizontal slice_9 ({}+{}) must be < width ({})",
            bp.id, bp.slice_9[0], bp.slice_9[2], bp.width
        ));
    }
    if bp.slice_9[1] + bp.slice_9[3] >= bp.height {
        errs.push(format!(
            "{}: vertical slice_9 ({}+{}) must be < height ({})",
            bp.id, bp.slice_9[1], bp.slice_9[3], bp.height
        ));
    }
    for (field, hex) in [
        ("bg_top", &bp.palette.bg_top),
        ("bg_bot", &bp.palette.bg_bot),
        ("border", &bp.palette.border),
        ("highlight", &bp.palette.highlight),
        ("accent", &bp.palette.accent),
        ("inner_rim", &bp.palette.inner_rim),
    ] {
        let clean = hex.trim().trim_start_matches('#');
        if clean.len() != 6 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
            errs.push(format!("{}: invalid hex color palette.{field} = '{hex}'", bp.id));
        }
    }
    errs
}

/// Deterministically rasterize any [`UiAssetBlueprint`] via the pure-Rust procedural renderer.
pub fn render_ui_blueprint(bp: &UiAssetBlueprint) -> RenderedUiAsset {
    let image = match bp.kind {
        UiAssetKind::Panel9Slice => render_panel_9slice(bp),
        UiAssetKind::PlaqueBanner => render_plaque_banner(bp),
        UiAssetKind::Button9Slice => render_button_9slice(bp),
        UiAssetKind::Input9Slice => render_input_9slice(bp),
        UiAssetKind::DividerOrnament => render_divider_ornament(bp),
        UiAssetKind::EmblemIcon => render_emblem_icon(bp),
    };
    RenderedUiAsset {
        id: bp.id.clone(),
        kind: bp.kind,
        slice_9: bp.slice_9,
        image,
    }
}

/// Convenience entry point: parse v1 or v2 layered `ui_skin_graph` YAML and render RGBA pixels.
pub fn render_ui_blueprint_yaml(yaml: &str) -> Result<RenderedUiAsset, String> {
    render_ui_blueprint_yaml_for_state(yaml, UiInteractionState::Idle, false)
}

/// Render either a v2 layered `ui_skin_graph` (with state overrides & 2× SSAA) or a v1 UI blueprint.
pub fn render_ui_blueprint_yaml_for_state(
    yaml: &str,
    state: UiInteractionState,
    hidpi_2x: bool,
) -> Result<RenderedUiAsset, String> {
    let root = parse_yaml(yaml)?;
    if is_ui_skin_graph_value(&root) {
        let g = parse_ui_skin_graph_value(&root, default_embedded_ui_tokens())?;
        let errs = validate_ui_skin_graph(&g);
        if !errs.is_empty() {
            return Err(errs.join("; "));
        }
        return Ok(render_ui_skin_graph(&g, state, hidpi_2x));
    }
    let bp = parse_ui_blueprint(&root)?;
    let errs = validate_ui_blueprint(&bp);
    if !errs.is_empty() {
        return Err(errs.join("; "));
    }
    Ok(render_ui_blueprint(&bp))
}

/// Generate a concise starter declarative YAML blueprint for `xianforge ui create/scaffold`.
pub fn scaffold_ui_blueprint_yaml(
    id: &str,
    name: &str,
    screen: &str,
    kind: UiAssetKind,
    glyph: UiGlyphKind,
) -> String {
    let (w, h, s9, rad, corner, studs, sheen, inset, rivets) = match kind {
        UiAssetKind::Panel9Slice => (96, 96, "[24, 24, 24, 24]", 10.0, true, true, true, false, false),
        UiAssetKind::PlaqueBanner => (256, 64, "[44, 18, 44, 18]", 12.0, true, true, true, false, false),
        UiAssetKind::Button9Slice => (96, 42, "[18, 10, 18, 10]", 8.0, false, false, true, false, true),
        UiAssetKind::Input9Slice => (64, 38, "[12, 10, 12, 10]", 6.0, false, false, false, true, false),
        UiAssetKind::DividerOrnament => (256, 16, "[0, 0, 0, 0]", 0.0, false, false, false, false, false),
        UiAssetKind::EmblemIcon => (32, 32, "[0, 0, 0, 0]", 8.0, false, false, true, false, false),
    };
    format!(
        "id: {id}\ncategory: ui\nname: \"{name}\"\nui:\n  screen: {screen}\n  kind: {}\n  width: {w}\n  height: {h}\n  slice_9: {s9}\n  radius: {rad:.1}\n  alpha: 242\n  palette:\n    bg_top: \"#161F38\"\n    bg_bot: \"#0A0F1E\"\n    border: \"#CFA04A\"\n    highlight: \"#FCE8A6\"\n    accent: \"#2DD4BF\"\n    inner_rim: \"#57411D\"\n  ornaments:\n    double_gilt_rim: true\n    corner_cloud_scroll: {corner}\n    jade_studs: {studs}\n    top_specular_sheen: {sheen}\n    inner_scroll_glow: true\n    inset_shadow: {inset}\n    side_rivets: {rivets}\n    glyph: {}\n",
        kind.as_str(),
        glyph.as_str(),
    )
}
