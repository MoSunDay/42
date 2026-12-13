//! Traditional Chinese Mineral Pigment Palettes, 8 Dye Presets, and Luxury Rarity Frame Colors.

use std::collections::BTreeMap;

use super::math3d::Vec3;

pub fn hex_to_rgb(hex: &str) -> Vec3 {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).unwrap_or(12) * 17;
        let g = u8::from_str_radix(&s[1..2], 16).unwrap_or(12) * 17;
        let b = u8::from_str_radix(&s[2..3], 16).unwrap_or(12) * 17;
        return Vec3::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    }
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(200);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(200);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(200);
        return Vec3::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    }
    Vec3::new(0.8, 0.8, 0.8)
}

#[inline]
pub fn adjust_rgb(c: Vec3, factor: f32) -> Vec3 {
    (c * factor).clamp01()
}

#[inline]
pub fn mix_rgb(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a.lerp(b, t).clamp01()
}

pub fn default_character_palette() -> BTreeMap<String, String> {
    let pairs = [
        ("skin", "#FCE0CA"),
        ("blush", "#EE9CA0"),
        ("hair", "#262130"),
        ("eye", "#2B568A"),
        ("primary", "#2D5D7B"),
        ("secondary", "#F1EFEA"),
        ("accent", "#D8A954"),
        ("ribbon", "#69BFC4"),
        ("boots", "#262D3B"),
        ("metal", "#D6E2EE"),
        ("weapon_glow", "#74E3EC"),
    ];
    pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
}

pub fn dye_presets() -> BTreeMap<String, BTreeMap<String, String>> {
    let specs: &[(&str, &[(&str, &str)])] = &[
        ("qingyun", &[("primary", "#2D5D7B"), ("secondary", "#F1EFEA"), ("accent", "#D8A954"), ("ribbon", "#69BFC4"), ("boots", "#262D3B"), ("weapon_glow", "#74E3EC")]),
        ("zhuque", &[("primary", "#9E2E35"), ("secondary", "#F5ECE0"), ("accent", "#E2AE4B"), ("ribbon", "#E2644F"), ("boots", "#2F1B22"), ("weapon_glow", "#FF9854")]),
        ("xuanwu", &[("primary", "#262838"), ("secondary", "#433860"), ("accent", "#E6B856"), ("ribbon", "#9376E8"), ("boots", "#181924"), ("weapon_glow", "#B79CFF")]),
        ("cuiyu", &[("primary", "#2D7864"), ("secondary", "#ECF4F0"), ("accent", "#DFB563"), ("ribbon", "#7DD7B5"), ("boots", "#213A34"), ("weapon_glow", "#7BF0C7")]),
        ("taohua", &[("primary", "#CE6A8B"), ("secondary", "#FBF2F5"), ("accent", "#E5B863"), ("ribbon", "#F29FBC"), ("boots", "#4D2C3D"), ("weapon_glow", "#FFB0CC")]),
        ("liujin", &[("primary", "#ECE6D8"), ("secondary", "#C59C50"), ("accent", "#C44D42"), ("ribbon", "#EAD08C"), ("boots", "#3E3225"), ("weapon_glow", "#FFE082")]),
        ("hanbing", &[("primary", "#27436B"), ("secondary", "#DFECF7"), ("accent", "#79C5EC"), ("ribbon", "#8EBCEB"), ("boots", "#1B2538"), ("weapon_glow", "#5AD2FF")]),
        ("mojia", &[("primary", "#5C3D32"), ("secondary", "#D7C4A9"), ("accent", "#CE8640"), ("ribbon", "#B2563F"), ("boots", "#2C1E19"), ("weapon_glow", "#F5A742")]),
    ];
    let mut map = BTreeMap::new();
    for (name, entries) in specs {
        let mut inner = BTreeMap::new();
        for (k, v) in *entries {
            inner.insert((*k).to_string(), (*v).to_string());
        }
        map.insert((*name).to_string(), inner);
    }
    map
}

#[derive(Debug, Clone, Copy)]
pub struct RarityPalette {
    pub border: &'static str,
    pub border_hi: &'static str,
    pub bg_top: &'static str,
    pub bg_bot: &'static str,
    pub glow: &'static str,
}

pub fn rarity_palette(rarity: &str) -> RarityPalette {
    match rarity.to_lowercase().as_str() {
        "common" | "grade_wu" | "wu" | "d" | "戊" => RarityPalette {
            border: "#8E8B82",
            border_hi: "#C8C3B8",
            bg_top: "#292826",
            bg_bot: "#141312",
            glow: "#ACA89E",
        },
        "uncommon" | "grade_ding" | "ding" | "grade_c" | "c" | "丁" => RarityPalette {
            border: "#5E8DB8",
            border_hi: "#A8D0FF",
            bg_top: "#1A2C42",
            bg_bot: "#0D1624",
            glow: "#7AB4EA",
        },
        "rare" | "grade_bing" | "bing" | "grade_b" | "b" | "丙" => RarityPalette {
            border: "#34C89A",
            border_hi: "#98FFE0",
            bg_top: "#163830",
            bg_bot: "#0B1E1A",
            glow: "#58E6BC",
        },
        "epic" | "grade_yi" | "yi" | "grade_a" | "a" | "乙" => RarityPalette {
            border: "#A86EE8",
            border_hi: "#DFB8FF",
            bg_top: "#311C4A",
            bg_bot: "#170D26",
            glow: "#CE9EFF",
        },
        "legendary" | "grade_jia" | "jia" | "grade_s" | "s" | "甲" => RarityPalette {
            border: "#E2AA3B",
            border_hi: "#FFE594",
            bg_top: "#442C13",
            bg_bot: "#1E1207",
            glow: "#FFD76A",
        },
        "potential_ignited" | "s_ignited" | "ignited" | "burn" => RarityPalette {
            border: "#FF6B2B",
            border_hi: "#FFF0A6",
            bg_top: "#571E12",
            bg_bot: "#240A08",
            glow: "#FF9F43",
        },
        _ => RarityPalette {
            border: "#5E8DB8",
            border_hi: "#A8D0FF",
            bg_top: "#1A2C42",
            bg_bot: "#0D1624",
            glow: "#7AB4EA",
        },
    }
}
