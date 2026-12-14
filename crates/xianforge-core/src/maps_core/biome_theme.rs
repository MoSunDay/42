//! Declarative 11-Map Guofeng Biome Theme Engine (`assets/maps/biome_themes/*.yaml`).
//!
//! Pure functional parser & resolver driving directional sun/moon lighting, cool-indigo
//! shadow tint, SSAO balance, multi-layer ink-wash horizon ridges + cloud-sea mist,
//! cinematic 3D LUT color grading parameters, weather particle palettes, and roadside scatter.

use crate::core::data::{parse_yaml, Value};

/// Declarative lighting, shadow, SSAO, and atmospheric fog specification for a map biome.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeLighting {
    pub sun_dir: [f32; 3],
    pub sun_color: String,
    pub shadow_tint: [f32; 3],
    pub shadow_strength: f32,
    pub ssao_strength: f32,
    pub ambient_color: String,
    pub fog_color: String,
    pub fog_density: f32,
}

/// Multi-layer Guofeng shanshui distant horizon & drifting cloud-sea specification.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeHorizon {
    pub sky_top: String,
    pub sky_bottom: String,
    pub ground_inner: String,
    pub ground_outer: String,
    pub ridge_near: String,
    pub ridge_far: String,
    pub cloud_mist_color: String,
    pub cloud_mist_alpha: f32,
    pub terrain_pattern: u8,
    pub base_y: f32,
    pub is_ocean: bool,
    pub is_lava: bool,
}

/// Post-process cinematic LUT & Guofeng color grading parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeColorGrading {
    pub lut_preset: String,
    pub saturation: f32,
    pub contrast: f32,
    pub warmth: f32,
    pub tint_highlights: [f32; 3],
    pub tint_shadows: [f32; 3],
}

/// GPU ambient weather particle palette & density profile.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeWeather {
    pub kind: String,
    pub count: usize,
    pub color_a: String,
    pub color_b: String,
    pub alpha: f32,
}

/// Pure decorative roadside/shoreside ecological scatter rule.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeScatterRule {
    pub kind: String,
    pub density: f32,
    pub scale_min: f32,
    pub scale_max: f32,
}

/// Complete declarative biome atmosphere theme parsed from `biome_*.yaml`.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeTheme {
    pub id: String,
    pub name: String,
    pub map_id: String,
    pub time_of_day: String,
    pub water_color: String,
    pub lighting: BiomeLighting,
    pub horizon: BiomeHorizon,
    pub color_grading: BiomeColorGrading,
    pub weather: BiomeWeather,
    pub scatter_rules: Vec<BiomeScatterRule>,
}

/// Embedded 11 core declarative biome theme YAML sources (zero disk IO, 100% WASM-native).
pub const BIOME_THEME_YAMLS: &[(&str, &str)] = &[
    ("biome_changan_city", include_str!("../../../../assets/maps/biome_themes/biome_changan_city.yaml")),
    ("biome_qingqiu_taolin", include_str!("../../../../assets/maps/biome_themes/biome_qingqiu_taolin.yaml")),
    ("biome_baicao_valley", include_str!("../../../../assets/maps/biome_themes/biome_baicao_valley.yaml")),
    ("biome_mozhu_manor", include_str!("../../../../assets/maps/biome_themes/biome_mozhu_manor.yaml")),
    ("biome_canglan_palace", include_str!("../../../../assets/maps/biome_themes/biome_canglan_palace.yaml")),
    ("biome_jianzhong_pvp", include_str!("../../../../assets/maps/biome_themes/biome_jianzhong_pvp.yaml")),
    ("biome_leize_pvp", include_str!("../../../../assets/maps/biome_themes/biome_leize_pvp.yaml")),
    ("biome_kunlun_pvp", include_str!("../../../../assets/maps/biome_themes/biome_kunlun_pvp.yaml")),
    ("biome_huoshan_pvp", include_str!("../../../../assets/maps/biome_themes/biome_huoshan_pvp.yaml")),
    ("biome_youming_pvp", include_str!("../../../../assets/maps/biome_themes/biome_youming_pvp.yaml")),
    ("biome_wanling_sanctuary", include_str!("../../../../assets/maps/biome_themes/biome_wanling_sanctuary.yaml")),
];

fn read_vec3(v: &Value, key: &str, default: [f32; 3]) -> [f32; 3] {
    if let Some(seq) = v.get(key).and_then(Value::as_seq) {
        if seq.len() >= 3 {
            return [
                seq[0].as_f64().map(|x| x as f32).unwrap_or(default[0]),
                seq[1].as_f64().map(|x| x as f32).unwrap_or(default[1]),
                seq[2].as_f64().map(|x| x as f32).unwrap_or(default[2]),
            ];
        }
    }
    default
}

/// Pure function: parse a `BiomeTheme` from a YAML string, optionally applying a `time_of_day`
/// variant override (`"day"`, `"dusk"`, `"moonlight"`).
pub fn parse_biome_theme_yaml(raw: &str, variant: Option<&str>) -> Result<BiomeTheme, String> {
    let root = parse_yaml(raw)?;
    let var_node = variant.and_then(|vn| root.get("variants").and_then(|m| m.get(vn)));

    let pick_section = |sec: &str| -> Value {
        let mut base = root.get(sec).cloned().unwrap_or_else(Value::empty_map);
        if let Some(ov) = var_node.and_then(|v| v.get(sec)).and_then(Value::as_map) {
            for (k, val) in ov {
                base.insert(k.as_str(), val.clone());
            }
        }
        base
    };

    let l = pick_section("lighting");
    let h = pick_section("horizon");
    let g = pick_section("color_grading");
    let w = pick_section("weather");

    let mut scatter_rules = Vec::new();
    if let Some(seq) = root.get("scatter_rules").and_then(Value::as_seq) {
        for item in seq {
            scatter_rules.push(BiomeScatterRule {
                kind: item.get_str("kind", "wild_grass"),
                density: item.get_f32("density", 0.25).clamp(0.0, 1.0),
                scale_min: item.get_f32("scale_min", 0.75).clamp(0.2, 3.0),
                scale_max: item.get_f32("scale_max", 1.25).clamp(0.2, 4.0),
            });
        }
    }

    let tod = var_node
        .and_then(|v| v.get("time_of_day").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| root.get_str("time_of_day", "day"));

    Ok(BiomeTheme {
        id: root.get_str("id", "biome_default"),
        name: root.get_str("name", "默认国风秘境"),
        map_id: root.get_str("map_id", "map_changan_city"),
        time_of_day: tod,
        water_color: root.get_str("water_color", "#1B8CA6"),
        lighting: BiomeLighting {
            sun_dir: read_vec3(&l, "sun_dir", [0.46, 0.78, 0.42]),
            sun_color: l.get_str("sun_color", "#FFF2D6"),
            shadow_tint: read_vec3(&l, "shadow_tint", [0.46, 0.52, 0.72]),
            shadow_strength: l.get_f32("shadow_strength", 0.44).clamp(0.0, 0.85),
            ssao_strength: l.get_f32("ssao_strength", 0.36).clamp(0.0, 0.85),
            ambient_color: l.get_str("ambient_color", "#7E94B8"),
            fog_color: l.get_str("fog_color", "#233859"),
            fog_density: l.get_f32("fog_density", 0.24).clamp(0.0, 0.90),
        },
        horizon: BiomeHorizon {
            sky_top: h.get_str("sky_top", "#101B33"),
            sky_bottom: h.get_str("sky_bottom", "#253C63"),
            ground_inner: h.get_str("ground_inner", "#2F6D52"),
            ground_outer: h.get_str("ground_outer", "#224B3E"),
            ridge_near: h.get_str("ridge_near", "#417B62"),
            ridge_far: h.get_str("ridge_far", "#294D5C"),
            cloud_mist_color: h.get_str("cloud_mist_color", "#B8D6E6"),
            cloud_mist_alpha: h.get_f32("cloud_mist_alpha", 0.32).clamp(0.0, 0.85),
            terrain_pattern: h.get_f32("terrain_pattern", 2.0).clamp(0.0, 15.0) as u8,
            base_y: h.get_f32("base_y", -0.26),
            is_ocean: h.get_bool("is_ocean", false),
            is_lava: h.get_bool("is_lava", false),
        },
        color_grading: BiomeColorGrading {
            lut_preset: g.get_str("lut_preset", "song_jade_warm"),
            saturation: g.get_f32("saturation", 1.04).clamp(0.5, 1.6),
            contrast: g.get_f32("contrast", 1.04).clamp(0.7, 1.5),
            warmth: g.get_f32("warmth", 0.04).clamp(-0.5, 0.5),
            tint_highlights: read_vec3(&g, "tint_highlights", [1.02, 0.99, 0.94]),
            tint_shadows: read_vec3(&g, "tint_shadows", [0.88, 0.92, 1.04]),
        },
        weather: BiomeWeather {
            kind: w.get_str("kind", "petals"),
            count: (w.get_f32("count", 64.0).clamp(0.0, 128.0)) as usize,
            color_a: w.get_str("color_a", "#FFB4D2"),
            color_b: w.get_str("color_b", "#FFE3EE"),
            alpha: w.get_f32("alpha", 0.82).clamp(0.0, 1.0),
        },
        scatter_rules,
    })
}

/// Pure function: resolve the canonical `BiomeTheme` for any map ID (with optional time-of-day variant).
pub fn resolve_biome_theme(map_id: &str, variant: Option<&str>) -> BiomeTheme {
    let key = if map_id.contains("changan") {
        "biome_changan_city"
    } else if map_id.contains("qingqiu") || map_id.contains("taolin") {
        "biome_qingqiu_taolin"
    } else if map_id.contains("baicao") || map_id.contains("jishi") {
        "biome_baicao_valley"
    } else if map_id.contains("mozhu") {
        "biome_mozhu_manor"
    } else if map_id.contains("canglan") || map_id.contains("longgong") {
        "biome_canglan_palace"
    } else if map_id.contains("jianzhong") || map_id.contains("tianjian") {
        "biome_jianzhong_pvp"
    } else if map_id.contains("leize") || map_id.contains("xuanlei") {
        "biome_leize_pvp"
    } else if map_id.contains("kunlun") {
        "biome_kunlun_pvp"
    } else if map_id.contains("huoshan") {
        "biome_huoshan_pvp"
    } else if map_id.contains("youming") {
        "biome_youming_pvp"
    } else if map_id.contains("wanling") || map_id.contains("sanctuary") || map_id.contains("L01") {
        "biome_wanling_sanctuary"
    } else {
        "biome_changan_city"
    };
    let raw = BIOME_THEME_YAMLS
        .iter()
        .find(|(id, _)| *id == key)
        .map(|(_, src)| *src)
        .unwrap_or(BIOME_THEME_YAMLS[0].1);
    parse_biome_theme_yaml(raw, variant).expect("embedded biome theme YAML must always parse cleanly")
}

/// Pure convenience helper returning the default time-of-day `BiomeTheme` for a map ID.
pub fn biome_theme_for_map(map_id: &str) -> BiomeTheme {
    resolve_biome_theme(map_id, None)
}

/// Pure function: parse all 11 embedded biome themes for validation & tooling inspection.
pub fn load_all_biome_themes() -> Result<Vec<BiomeTheme>, String> {
    BIOME_THEME_YAMLS
        .iter()
        .map(|(_, src)| parse_biome_theme_yaml(src, None))
        .collect()
}
