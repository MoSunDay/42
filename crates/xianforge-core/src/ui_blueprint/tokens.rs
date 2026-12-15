//! Pure-functional Guofeng UI Design Tokens parser & `$colors.*` token resolver
//! backed by `assets/ui/tokens.yaml` (single source of truth for Native + WASM + Studio).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::core::data::{parse_yaml, Value};

pub const EMBEDDED_UI_TOKENS_YAML: &str = include_str!("../../../../assets/ui/tokens.yaml");

#[derive(Debug, Clone)]
pub struct UiMaterialToken {
    pub id: String,
    pub name: String,
    pub material_ref: String,
    pub bg_top: String,
    pub bg_bot: String,
    pub border: String,
    pub highlight: String,
    pub text_color: String,
    pub alpha: u8,
    pub radius: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct UiTypographyTokens {
    pub display_px: f32,
    pub title_px: f32,
    pub heading_px: f32,
    pub body_px: f32,
    pub caption_px: f32,
    pub number_px: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct UiSpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct UiRadiiTokens {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub pill: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct UiMotionTokens {
    pub fast_ms: u32,
    pub normal_ms: u32,
    pub slow_ms: u32,
    pub spring_stiffness: f32,
    pub spring_damping: f32,
}

#[derive(Debug, Clone)]
pub struct UiDesignTokens {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub colors: BTreeMap<String, String>,
    pub materials: BTreeMap<String, UiMaterialToken>,
    pub typography: UiTypographyTokens,
    pub spacing: UiSpacingTokens,
    pub radii: UiRadiiTokens,
    pub motion: UiMotionTokens,
}

impl UiDesignTokens {
    /// Resolve either a literal `#RRGGBB` or a token reference `"$colors.gold_hi"`.
    pub fn resolve_color(&self, raw: &str, fallback: &str) -> String {
        let trimmed = raw.trim();
        if let Some(key) = trimmed.strip_prefix("$colors.") {
            if let Some(hex) = self.colors.get(key) {
                return hex.clone();
            }
        }
        if let Some(key) = trimmed.strip_prefix('$') {
            if let Some(hex) = self.colors.get(key) {
                return hex.clone();
            }
        }
        if is_valid_hex6(trimmed) {
            trimmed.to_string()
        } else {
            fallback.to_string()
        }
    }

    /// Resolve a token color directly into `[r, g, b]` bytes.
    pub fn color_rgb(&self, key_or_hex: &str, fallback_hex: &str) -> [u8; 3] {
        let resolved = if let Some(h) = self.colors.get(key_or_hex) {
            h.as_str()
        } else {
            key_or_hex
        };
        let final_hex = self.resolve_color(resolved, fallback_hex);
        parse_hex_rgb(&final_hex)
    }

    pub fn material(&self, id: &str) -> Option<&UiMaterialToken> {
        self.materials.get(id)
    }
}

pub fn is_valid_hex6(hex: &str) -> bool {
    let clean = hex.trim().trim_start_matches('#');
    clean.len() == 6 && clean.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() < 6 {
        return [200, 170, 96];
    }
    let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(200);
    let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(170);
    let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(96);
    [r, g, b]
}

/// Parse `assets/ui/tokens.yaml` into a validated immutable [`UiDesignTokens`] table.
pub fn parse_ui_tokens_yaml(yaml: &str) -> Result<UiDesignTokens, String> {
    let root = parse_yaml(yaml)?;
    let id = root.get_str("id", "ui_design_tokens");
    let version = root.get_i64("version", 1).max(1) as u32;
    let name = root.get_str("name", "Guofeng UI Tokens");

    let mut colors = BTreeMap::new();
    let colors_val = root
        .get("colors")
        .and_then(Value::as_map)
        .ok_or_else(|| "tokens.yaml missing 'colors' map".to_string())?;
    for (k, v) in colors_val {
        let hex = v.as_str().unwrap_or("").trim().to_string();
        if !is_valid_hex6(&hex) {
            return Err(format!("tokens.yaml colors.{k} invalid hex '{hex}'"));
        }
        colors.insert(k.clone(), hex);
    }

    let mut tokens = UiDesignTokens {
        id,
        version,
        name,
        colors,
        materials: BTreeMap::new(),
        typography: UiTypographyTokens {
            display_px: 26.0,
            title_px: 17.5,
            heading_px: 14.0,
            body_px: 12.5,
            caption_px: 10.5,
            number_px: 13.0,
        },
        spacing: UiSpacingTokens { xs: 4.0, sm: 6.0, md: 10.0, lg: 14.0, xl: 20.0 },
        radii: UiRadiiTokens { sm: 4.0, md: 8.0, lg: 12.0, pill: 999.0 },
        motion: UiMotionTokens {
            fast_ms: 120,
            normal_ms: 210,
            slow_ms: 340,
            spring_stiffness: 240.0,
            spring_damping: 22.0,
        },
    };

    if let Some(mats) = root.get("materials").and_then(Value::as_map) {
        for (mid, mv) in mats {
            let mat = UiMaterialToken {
                id: mid.clone(),
                name: mv.get_str("name", mid),
                material_ref: mv.get_str("material_ref", "xuan_paper_linen"),
                bg_top: tokens.resolve_color(&mv.get_str("bg_top", "#141D35"), "#141D35"),
                bg_bot: tokens.resolve_color(&mv.get_str("bg_bot", "#0B101D"), "#0B101D"),
                border: tokens.resolve_color(&mv.get_str("border", "#CFA04A"), "#CFA04A"),
                highlight: tokens.resolve_color(&mv.get_str("highlight", "#FCE8A6"), "#FCE8A6"),
                text_color: tokens.resolve_color(&mv.get_str("text_color", "#F4EFE2"), "#F4EFE2"),
                alpha: mv.get_i64("alpha", 242).clamp(0, 255) as u8,
                radius: mv.get_f32("radius", 8.0).clamp(0.0, 48.0),
            };
            tokens.materials.insert(mid.clone(), mat);
        }
    }
    if tokens.materials.len() < 4 {
        return Err("tokens.yaml must define >= 4 Guofeng container material presets".into());
    }

    if let Some(ty) = root.get("typography") {
        tokens.typography = UiTypographyTokens {
            display_px: ty.get_f32("display_px", 26.0),
            title_px: ty.get_f32("title_px", 17.5),
            heading_px: ty.get_f32("heading_px", 14.0),
            body_px: ty.get_f32("body_px", 12.5),
            caption_px: ty.get_f32("caption_px", 10.5),
            number_px: ty.get_f32("number_px", 13.0),
        };
    }
    if let Some(sp) = root.get("spacing") {
        tokens.spacing = UiSpacingTokens {
            xs: sp.get_f32("xs", 4.0),
            sm: sp.get_f32("sm", 6.0),
            md: sp.get_f32("md", 10.0),
            lg: sp.get_f32("lg", 14.0),
            xl: sp.get_f32("xl", 20.0),
        };
    }
    if let Some(rd) = root.get("radii") {
        tokens.radii = UiRadiiTokens {
            sm: rd.get_f32("sm", 4.0),
            md: rd.get_f32("md", 8.0),
            lg: rd.get_f32("lg", 12.0),
            pill: rd.get_f32("pill", 999.0),
        };
    }
    if let Some(mo) = root.get("motion") {
        tokens.motion = UiMotionTokens {
            fast_ms: mo.get_i64("fast_ms", 120).max(16) as u32,
            normal_ms: mo.get_i64("normal_ms", 210).max(16) as u32,
            slow_ms: mo.get_i64("slow_ms", 340).max(16) as u32,
            spring_stiffness: mo.get_f32("spring_stiffness", 240.0),
            spring_damping: mo.get_f32("spring_damping", 22.0),
        };
    }

    Ok(tokens)
}

/// Global cached embedded Guofeng UI Design Tokens (parsed once, zero I/O, WASM-safe).
pub fn default_embedded_ui_tokens() -> &'static UiDesignTokens {
    static TOKENS: OnceLock<UiDesignTokens> = OnceLock::new();
    TOKENS.get_or_init(|| {
        parse_ui_tokens_yaml(EMBEDDED_UI_TOKENS_YAML)
            .expect("embedded assets/ui/tokens.yaml must be valid")
    })
}
