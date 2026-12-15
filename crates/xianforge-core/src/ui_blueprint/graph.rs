//! Declarative Layered UI Skin Graph + Interactive State Machine DSL (`ui_skin_graph`).
//!
//! Pure functional IR supporting:
//! - `sdf_shape` (`rounded_rect`, `octagon`, `circle`, `capsule`, `scroll_rod`)
//! - `material_fill` (reusing procedural `material_graph` Xuan-paper / silk / lacquer / jade / gold tiles)
//! - `svg_path` (arbitrary Bezier vector paths via `svg_raster.rs`)
//! - `corner_ornament` (`window_lattice`, `cloud_scroll`, `jade_rivet`, `scroll_rods`)
//! - `edge_repeat` (`double_gilt`, `huiwen`, `silk_border`)
//! - `effect` (`drop_shadow`, `inner_shadow`, `bevel_emboss`, `top_sheen`) and `states:` overrides.

use std::collections::BTreeMap;

use crate::core::data::{parse_yaml, Value};

use super::svg_raster::parse_and_flatten_svg_path;
use super::tokens::{default_embedded_ui_tokens, is_valid_hex6, UiDesignTokens};
use super::UiAssetKind;

/// Interactive widget visual state driven by declarative `states:` overrides in YAML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UiInteractionState {
    Idle,
    Hover,
    Pressed,
    Active,
    Disabled,
}

impl UiInteractionState {
    pub fn from_str_id(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "idle" | "normal" | "default" => Ok(Self::Idle),
            "hover" | "hovered" => Ok(Self::Hover),
            "pressed" | "down" => Ok(Self::Pressed),
            "active" | "selected" | "checked" => Ok(Self::Active),
            "disabled" => Ok(Self::Disabled),
            other => Err(format!("Unsupported UI interaction state '{other}'")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Hover => "hover",
            Self::Pressed => "pressed",
            Self::Active => "active",
            Self::Disabled => "disabled",
        }
    }
}

/// Compositing blend mode for layered UI rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiBlendMode {
    Normal,
    Add,
    Multiply,
    Screen,
    Overlay,
}

impl UiBlendMode {
    pub fn from_str_id(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "normal" => Ok(Self::Normal),
            "add" | "additive" => Ok(Self::Add),
            "multiply" | "mul" => Ok(Self::Multiply),
            "screen" => Ok(Self::Screen),
            "overlay" => Ok(Self::Overlay),
            other => Err(format!("Unsupported UI blend_mode '{other}'")),
        }
    }
}

/// One declarative visual layer inside a [`UiSkinGraph`].
#[derive(Debug, Clone)]
pub enum UiLayer {
    SdfShape {
        shape: String,
        inset: f32,
        radius: f32,
        fill_top: Option<String>,
        fill_bot: Option<String>,
        stroke: Option<String>,
        stroke_width: f32,
        opacity: f32,
        blend: UiBlendMode,
    },
    MaterialFill {
        material_ref: String,
        clip_shape: String,
        inset: f32,
        radius: f32,
        tile_scale: f32,
        tint: Option<String>,
        opacity: f32,
        blend: UiBlendMode,
    },
    SvgPath {
        d: String,
        view_box: [f32; 4],
        pad: f32,
        fill_top: Option<String>,
        fill_bot: Option<String>,
        stroke: Option<String>,
        stroke_width: f32,
        glow: Option<String>,
        glow_radius: f32,
        opacity: f32,
    },
    CornerOrnament {
        style: String,
        color: String,
        accent: String,
        size: f32,
        inset: f32,
        opacity: f32,
    },
    EdgeRepeat {
        style: String,
        color: String,
        accent: String,
        inset: f32,
        thickness: f32,
        opacity: f32,
    },
    Effect {
        kind: String,
        color: String,
        inset: f32,
        radius: f32,
        strength: f32,
    },
}

/// Declarative per-state styling delta applied cleanly on top of base layers.
#[derive(Debug, Clone, Default)]
pub struct UiStateOverride {
    pub border_color: Option<String>,
    pub glow_color: Option<String>,
    pub glow_strength: f32,
    pub brightness_mul: f32,
    pub offset_y_px: f32,
    pub icon_tint: Option<String>,
    pub opacity_mul: f32,
    pub extra_layers: Vec<UiLayer>,
}

/// Complete declarative layered UI skin / vector icon blueprint (`ui_skin_graph`).
#[derive(Debug, Clone)]
pub struct UiSkinGraph {
    pub id: String,
    pub name: String,
    pub kind: UiAssetKind,
    pub width: u32,
    pub height: u32,
    pub slice_9: [u32; 4],
    pub three_slice: Option<[u32; 2]>,
    pub material_preset: Option<String>,
    pub layers: Vec<UiLayer>,
    pub states: BTreeMap<UiInteractionState, UiStateOverride>,
}

fn opt_color(v: &Value, key: &str, tokens: &UiDesignTokens) -> Option<String> {
    let raw = v.get(key).and_then(Value::as_str)?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("none") {
        return None;
    }
    Some(tokens.resolve_color(raw, raw))
}

fn req_color(v: &Value, key: &str, fallback: &str, tokens: &UiDesignTokens) -> String {
    let raw = v.get_str(key, fallback);
    tokens.resolve_color(&raw, fallback)
}

fn parse_view_box(v: &Value) -> [f32; 4] {
    let Some(arr) = v.get("view_box").and_then(Value::as_seq) else {
        return [0.0, 0.0, 48.0, 48.0];
    };
    if arr.len() < 4 {
        return [0.0, 0.0, 48.0, 48.0];
    }
    [
        arr[0].as_f64().unwrap_or(0.0) as f32,
        arr[1].as_f64().unwrap_or(0.0) as f32,
        arr[2].as_f64().unwrap_or(48.0).max(1.0) as f32,
        arr[3].as_f64().unwrap_or(48.0).max(1.0) as f32,
    ]
}

fn parse_layer(v: &Value, tokens: &UiDesignTokens) -> Result<UiLayer, String> {
    let op = v.get_str("type", &v.get_str("op", "")).to_ascii_lowercase();
    let blend = UiBlendMode::from_str_id(&v.get_str("blend_mode", "normal"))?;
    let opacity = v.get_f32("opacity", 1.0).clamp(0.0, 1.0);
    match op.as_str() {
        "sdf_shape" => Ok(UiLayer::SdfShape {
            shape: v.get_str("shape", "rounded_rect").to_ascii_lowercase(),
            inset: v.get_f32("inset", 1.5).max(0.0),
            radius: v.get_f32("radius", 8.0).max(0.0),
            fill_top: opt_color(v, "fill_top", tokens).or_else(|| opt_color(v, "fill", tokens)),
            fill_bot: opt_color(v, "fill_bot", tokens),
            stroke: opt_color(v, "stroke", tokens),
            stroke_width: v.get_f32("stroke_width", 1.5).max(0.0),
            opacity,
            blend,
        }),
        "material_fill" => Ok(UiLayer::MaterialFill {
            material_ref: v.get_str("material_ref", "xuan_paper_linen"),
            clip_shape: v.get_str("clip_shape", "rounded_rect").to_ascii_lowercase(),
            inset: v.get_f32("inset", 2.0).max(0.0),
            radius: v.get_f32("radius", 8.0).max(0.0),
            tile_scale: v.get_f32("tile_scale", 1.0).clamp(0.25, 8.0),
            tint: opt_color(v, "tint", tokens),
            opacity,
            blend,
        }),
        "svg_path" => Ok(UiLayer::SvgPath {
            d: v.get_str("d", ""),
            view_box: parse_view_box(v),
            pad: v.get_f32("pad", 4.0).max(0.0),
            fill_top: opt_color(v, "fill_top", tokens).or_else(|| opt_color(v, "fill", tokens)),
            fill_bot: opt_color(v, "fill_bot", tokens),
            stroke: opt_color(v, "stroke", tokens),
            stroke_width: v.get_f32("stroke_width", 0.0).max(0.0),
            glow: opt_color(v, "glow", tokens),
            glow_radius: v.get_f32("glow_radius", 0.0).max(0.0),
            opacity,
        }),
        "corner_ornament" => Ok(UiLayer::CornerOrnament {
            style: v.get_str("style", "window_lattice").to_ascii_lowercase(),
            color: req_color(v, "color", "#CFA04A", tokens),
            accent: req_color(v, "accent", "#5CE6C8", tokens),
            size: v.get_f32("size", 14.0).clamp(4.0, 48.0),
            inset: v.get_f32("inset", 4.0).max(0.0),
            opacity,
        }),
        "edge_repeat" => Ok(UiLayer::EdgeRepeat {
            style: v.get_str("style", "double_gilt").to_ascii_lowercase(),
            color: req_color(v, "color", "#CFA04A", tokens),
            accent: req_color(v, "accent", "#FCE8A6", tokens),
            inset: v.get_f32("inset", 3.5).max(0.0),
            thickness: v.get_f32("thickness", 1.5).clamp(0.5, 8.0),
            opacity,
        }),
        "effect" | "inner_shadow" | "drop_shadow" | "bevel_emboss" | "top_sheen" => {
            let kind = if op == "effect" { v.get_str("kind", "top_sheen").to_ascii_lowercase() } else { op };
            Ok(UiLayer::Effect {
                kind,
                color: req_color(v, "color", "#FCE8A6", tokens),
                inset: v.get_f32("inset", 2.5).max(0.0),
                radius: v.get_f32("radius", 8.0).max(0.0),
                strength: v.get_f32("strength", 0.35).clamp(0.0, 1.0),
            })
        }
        other => Err(format!("Unsupported ui_skin_graph layer type '{other}'")),
    }
}

/// Detect whether raw YAML uses the v2 layered `ui_skin_graph` schema (`layers:` present).
pub fn is_ui_skin_graph_value(root: &Value) -> bool {
    root.get("layers").is_some() || root.get("ui").and_then(|u| u.get("layers")).is_some()
}

/// Parse a declarative v2 layered `ui_skin_graph` YAML into a validated [`UiSkinGraph`].
pub fn parse_ui_skin_graph_yaml(yaml: &str, tokens: Option<&UiDesignTokens>) -> Result<UiSkinGraph, String> {
    let root = parse_yaml(yaml)?;
    let tok = match tokens {
        Some(t) => t,
        None => default_embedded_ui_tokens(),
    };
    parse_ui_skin_graph_value(&root, tok)
}

pub fn parse_ui_skin_graph_value(root: &Value, tokens: &UiDesignTokens) -> Result<UiSkinGraph, String> {
    let id = root.get_str("id", "");
    if id.is_empty() {
        return Err("ui_skin_graph missing 'id'".into());
    }
    let name = root.get_str("name", &id);
    let ui = root.get("ui").unwrap_or(root);
    let kind = UiAssetKind::from_str_id(&ui.get_str("kind", "panel_9slice"))?;
    let width = ui.get_i64("width", 96).clamp(16, 512) as u32;
    let height = ui.get_i64("height", 96).clamp(16, 512) as u32;
    let slice_9 = ui
        .get("slice_9")
        .and_then(Value::as_seq)
        .filter(|a| a.len() >= 4)
        .map(|a| [
            a[0].as_i64().unwrap_or(0).max(0) as u32,
            a[1].as_i64().unwrap_or(0).max(0) as u32,
            a[2].as_i64().unwrap_or(0).max(0) as u32,
            a[3].as_i64().unwrap_or(0).max(0) as u32,
        ])
        .unwrap_or([0, 0, 0, 0]);
    let three_slice = ui
        .get("three_slice")
        .and_then(Value::as_seq)
        .filter(|a| a.len() >= 2)
        .map(|a| [
            a[0].as_i64().unwrap_or(0).max(0) as u32,
            a[1].as_i64().unwrap_or(0).max(0) as u32,
        ]);
    let material_preset = ui.get("material_preset").and_then(Value::as_str).map(String::from);

    let raw_layers = root
        .get("layers")
        .or_else(|| ui.get("layers"))
        .and_then(Value::as_seq)
        .ok_or_else(|| format!("{id}: ui_skin_graph missing 'layers' list"))?;
    let mut layers = Vec::with_capacity(raw_layers.len());
    for lv in raw_layers {
        layers.push(parse_layer(lv, tokens)?);
    }

    let mut states = BTreeMap::new();
    if let Some(st_map) = root.get("states").or_else(|| ui.get("states")).and_then(Value::as_map) {
        for (sk, sv) in st_map {
            let st = UiInteractionState::from_str_id(sk)?;
            let mut extra = Vec::new();
            if let Some(el) = sv.get("extra_layers").and_then(Value::as_seq) {
                for lv in el {
                    extra.push(parse_layer(lv, tokens)?);
                }
            }
            states.insert(
                st,
                UiStateOverride {
                    border_color: opt_color(sv, "border_color", tokens),
                    glow_color: opt_color(sv, "glow_color", tokens),
                    glow_strength: sv.get_f32("glow_strength", 0.0).clamp(0.0, 1.0),
                    brightness_mul: sv.get_f32("brightness_mul", 1.0).clamp(0.35, 1.45),
                    offset_y_px: sv.get_f32("offset_y_px", 0.0).clamp(-4.0, 4.0),
                    icon_tint: opt_color(sv, "icon_tint", tokens),
                    opacity_mul: sv.get_f32("opacity_mul", 1.0).clamp(0.25, 1.0),
                    extra_layers: extra,
                },
            );
        }
    }

    Ok(UiSkinGraph {
        id,
        name,
        kind,
        width,
        height,
        slice_9,
        three_slice,
        material_preset,
        layers,
        states,
    })
}

/// Static schema validation for [`UiSkinGraph`] (dimensions, 9-slice, colors, SVG path syntax).
pub fn validate_ui_skin_graph(g: &UiSkinGraph) -> Vec<String> {
    let mut errs = Vec::new();
    if g.layers.is_empty() {
        errs.push(format!("{}: must declare >= 1 layer", g.id));
    }
    if g.slice_9[0] + g.slice_9[2] >= g.width {
        errs.push(format!("{}: horizontal slice_9 exceeds width {}", g.id, g.width));
    }
    if g.slice_9[1] + g.slice_9[3] >= g.height {
        errs.push(format!("{}: vertical slice_9 exceeds height {}", g.id, g.height));
    }
    let check_hex = |errs: &mut Vec<String>, ctx: &str, h: &str| {
        if !is_valid_hex6(h) {
            errs.push(format!("{}: invalid hex '{h}' in {ctx}", g.id));
        }
    };
    for (idx, layer) in g.layers.iter().enumerate() {
        match layer {
            UiLayer::SdfShape { fill_top, fill_bot, stroke, .. } => {
                if let Some(h) = fill_top { check_hex(&mut errs, &format!("layer[{idx}].fill_top"), h); }
                if let Some(h) = fill_bot { check_hex(&mut errs, &format!("layer[{idx}].fill_bot"), h); }
                if let Some(h) = stroke { check_hex(&mut errs, &format!("layer[{idx}].stroke"), h); }
            }
            UiLayer::SvgPath { d, view_box, fill_top, fill_bot, stroke, glow, .. } => {
                if let Err(e) = parse_and_flatten_svg_path(d, *view_box, [0.0, 0.0, 48.0, 48.0]) {
                    errs.push(format!("{}: layer[{idx}] invalid svg_path: {e}", g.id));
                }
                if let Some(h) = fill_top { check_hex(&mut errs, &format!("layer[{idx}].fill_top"), h); }
                if let Some(h) = fill_bot { check_hex(&mut errs, &format!("layer[{idx}].fill_bot"), h); }
                if let Some(h) = stroke { check_hex(&mut errs, &format!("layer[{idx}].stroke"), h); }
                if let Some(h) = glow { check_hex(&mut errs, &format!("layer[{idx}].glow"), h); }
            }
            UiLayer::CornerOrnament { color, accent, .. } | UiLayer::EdgeRepeat { color, accent, .. } => {
                check_hex(&mut errs, &format!("layer[{idx}].color"), color);
                check_hex(&mut errs, &format!("layer[{idx}].accent"), accent);
            }
            UiLayer::Effect { color, .. } => check_hex(&mut errs, &format!("layer[{idx}].color"), color),
            UiLayer::MaterialFill { tint, .. } => {
                if let Some(h) = tint { check_hex(&mut errs, &format!("layer[{idx}].tint"), h); }
            }
        }
    }
    errs
}
