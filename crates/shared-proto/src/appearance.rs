//! Pure-functional character gender, hairstyle, and 3D face-sculpting appearance schema.
//!
//! Shared across `game-server` (SQLite persistence & AOI sync), `game-client` (real-time 3D
//! paper-doll & login character creator), and `web-client` (WASM JSON bridge).

use game_data::ClassId;
use serde::{Deserialize, Serialize};

/// Playable character gender selectable at creation (independent of sect!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeroGender {
    #[default]
    Male,
    Female,
}

impl HeroGender {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Male => "m",
            Self::Female => "f",
        }
    }

    pub fn from_str_flex(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "f" | "female" | "女" | "女侠" => Self::Female,
            _ => Self::Male,
        }
    }
}

/// Curated Guofeng hairstyle preset IDs supported by `xianforge-core`.
pub const VALID_HAIR_STYLES: &[&str] = &[
    "high_ponytail",
    "flowing_long",
    "twin_buns",
    "taoist_bun",
    "side_braid",
    "noble_knot",
];

pub const VALID_FACE_SHAPES: &[&str] = &["oval", "slender", "round", "heroic"];
pub const VALID_EYE_STYLES: &[&str] = &["bright", "sharp", "gentle", "wise"];
pub const VALID_BROW_STYLES: &[&str] = &["heroic", "gentle", "stern", "natural"];
pub const VALID_MOUTH_STYLES: &[&str] = &["calm", "smile", "serious"];

fn default_hair_style() -> String {
    "high_ponytail".to_string()
}
fn default_hair_color() -> String {
    "#252130".to_string()
}
fn default_skin_tone() -> String {
    "#FBD6B9".to_string()
}
fn default_face_shape() -> String {
    "oval".to_string()
}
fn default_eye_style() -> String {
    "bright".to_string()
}
fn default_eye_color() -> String {
    "#2A568C".to_string()
}
fn default_brow_style() -> String {
    "heroic".to_string()
}
fn default_mouth_style() -> String {
    "smile".to_string()
}
const fn default_pct_100() -> u8 {
    100
}

/// Complete customizable 3D character appearance persisted per character and overlaid cleanly
/// beneath any 6-slot equipment combination.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HeroAppearance {
    #[serde(default)]
    pub gender: HeroGender,
    #[serde(default = "default_hair_style")]
    pub hair_style: String,
    #[serde(default = "default_hair_color")]
    pub hair_color: String,
    #[serde(default = "default_skin_tone")]
    pub skin_tone: String,
    #[serde(default = "default_face_shape")]
    pub face_shape: String,
    #[serde(default = "default_eye_style")]
    pub eye_style: String,
    #[serde(default = "default_eye_color")]
    pub eye_color: String,
    #[serde(default = "default_brow_style")]
    pub brow_style: String,
    #[serde(default = "default_mouth_style")]
    pub mouth_style: String,
    /// Face horizontal width percentage (`85..=115`).
    #[serde(default = "default_pct_100")]
    pub face_width_pct: u8,
    /// Lower-face / chin vertical length percentage (`85..=115`).
    #[serde(default = "default_pct_100")]
    pub chin_length_pct: u8,
    /// Eye overall scale percentage (`82..=122`).
    #[serde(default = "default_pct_100")]
    pub eye_scale_pct: u8,
    /// Inter-eye spacing percentage (`85..=115`).
    #[serde(default = "default_pct_100")]
    pub eye_spacing_pct: u8,
    /// Eyebrow outer-tail tilt percentage (`70..=130`).
    #[serde(default = "default_pct_100")]
    pub brow_tilt_pct: u8,
    /// Curated lip pigment index (`0..=4`: natural, peach, vermilion, rosewood, crimson).
    #[serde(default)]
    pub lip_hue_idx: u8,
}

impl Default for HeroAppearance {
    fn default() -> Self {
        default_appearance_for_gender(HeroGender::Male)
    }
}

/// Pure preset builder returning the canonical plain-robe starter appearance for a gender.
pub fn default_appearance_for_gender(gender: HeroGender) -> HeroAppearance {
    match gender {
        HeroGender::Male => HeroAppearance {
            gender: HeroGender::Male,
            hair_style: "high_ponytail".to_string(),
            hair_color: "#252130".to_string(),
            skin_tone: "#FBD6B9".to_string(),
            face_shape: "heroic".to_string(),
            eye_style: "sharp".to_string(),
            eye_color: "#2A568C".to_string(),
            brow_style: "heroic".to_string(),
            mouth_style: "calm".to_string(),
            face_width_pct: 100,
            chin_length_pct: 100,
            eye_scale_pct: 98,
            eye_spacing_pct: 100,
            brow_tilt_pct: 105,
            lip_hue_idx: 0,
        },
        HeroGender::Female => HeroAppearance {
            gender: HeroGender::Female,
            hair_style: "flowing_long".to_string(),
            hair_color: "#2B1F33".to_string(),
            skin_tone: "#FDE2CC".to_string(),
            face_shape: "slender".to_string(),
            eye_style: "bright".to_string(),
            eye_color: "#6D3B8E".to_string(),
            brow_style: "gentle".to_string(),
            mouth_style: "smile".to_string(),
            face_width_pct: 96,
            chin_length_pct: 98,
            eye_scale_pct: 108,
            eye_spacing_pct: 100,
            brow_tilt_pct: 96,
            lip_hue_idx: 1,
        },
    }
}

/// Pure helper mapping legacy `CreateChar` calls to a sensible default appearance.
pub fn default_appearance_for_class(class_id: ClassId) -> HeroAppearance {
    match class_id {
        ClassId::Jishi => default_appearance_for_gender(HeroGender::Female),
        ClassId::Lingxu | ClassId::Tianjian | ClassId::Xuanlei => {
            default_appearance_for_gender(HeroGender::Male)
        }
    }
}

/// Canonical plain-white-robe base hero blueprint ID for a gender.
pub const fn base_hero_asset_for_gender(gender: HeroGender) -> &'static str {
    match gender {
        HeroGender::Male => "hero_plain_male",
        HeroGender::Female => "hero_plain_female",
    }
}

fn sanitize_hex(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("#{}", hex.to_ascii_uppercase())
    } else {
        fallback.to_string()
    }
}

fn sanitize_choice(raw: &str, allowed: &[&str], fallback: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if allowed.iter().any(|&v| v == lower) {
        lower
    } else {
        fallback.to_string()
    }
}

/// Pure sanitizer clamping all ranges, hex colors, and presets to valid server-authoritative values.
pub fn sanitize_hero_appearance(input: &HeroAppearance) -> HeroAppearance {
    let fallback = default_appearance_for_gender(input.gender);
    HeroAppearance {
        gender: input.gender,
        hair_style: sanitize_choice(&input.hair_style, VALID_HAIR_STYLES, &fallback.hair_style),
        hair_color: sanitize_hex(&input.hair_color, &fallback.hair_color),
        skin_tone: sanitize_hex(&input.skin_tone, &fallback.skin_tone),
        face_shape: sanitize_choice(&input.face_shape, VALID_FACE_SHAPES, &fallback.face_shape),
        eye_style: sanitize_choice(&input.eye_style, VALID_EYE_STYLES, &fallback.eye_style),
        eye_color: sanitize_hex(&input.eye_color, &fallback.eye_color),
        brow_style: sanitize_choice(&input.brow_style, VALID_BROW_STYLES, &fallback.brow_style),
        mouth_style: sanitize_choice(&input.mouth_style, VALID_MOUTH_STYLES, &fallback.mouth_style),
        face_width_pct: input.face_width_pct.clamp(85, 115),
        chin_length_pct: input.chin_length_pct.clamp(85, 115),
        eye_scale_pct: input.eye_scale_pct.clamp(82, 122),
        eye_spacing_pct: input.eye_spacing_pct.clamp(85, 115),
        brow_tilt_pct: input.brow_tilt_pct.clamp(70, 130),
        lip_hue_idx: input.lip_hue_idx.min(4),
    }
}

/// Encode `HeroAppearance` into a deterministic, key-safe compact string (no `|` or `@`).
pub fn encode_appearance_code(app: &HeroAppearance) -> String {
    let a = sanitize_hero_appearance(app);
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        a.gender.code(),
        a.hair_style,
        a.hair_color.trim_start_matches('#'),
        a.skin_tone.trim_start_matches('#'),
        a.face_shape,
        a.eye_style,
        a.eye_color.trim_start_matches('#'),
        a.brow_style,
        a.mouth_style,
        a.face_width_pct,
        a.chin_length_pct,
        a.eye_scale_pct,
        a.eye_spacing_pct,
        a.brow_tilt_pct,
        a.lip_hue_idx,
    )
}

/// Inverse of `encode_appearance_code`.
pub fn decode_appearance_code(code: &str) -> Option<HeroAppearance> {
    let p: Vec<&str> = code.split(',').collect();
    if p.len() < 15 {
        return None;
    }
    let gender = HeroGender::from_str_flex(p[0]);
    Some(sanitize_hero_appearance(&HeroAppearance {
        gender,
        hair_style: p[1].to_string(),
        hair_color: format!("#{}", p[2]),
        skin_tone: format!("#{}", p[3]),
        face_shape: p[4].to_string(),
        eye_style: p[5].to_string(),
        eye_color: format!("#{}", p[6]),
        brow_style: p[7].to_string(),
        mouth_style: p[8].to_string(),
        face_width_pct: p[9].parse().unwrap_or(100),
        chin_length_pct: p[10].parse().unwrap_or(100),
        eye_scale_pct: p[11].parse().unwrap_or(100),
        eye_spacing_pct: p[12].parse().unwrap_or(100),
        brow_tilt_pct: p[13].parse().unwrap_or(100),
        lip_hue_idx: p[14].parse().unwrap_or(0),
    }))
}
