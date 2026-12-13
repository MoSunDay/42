//! Per-map sky, fog, sun, water, and ambient weather atmosphere presets & serialization.

use crate::core::data::Value;

#[derive(Debug, Clone)]
pub struct MapAtmosphere {
    pub sky_top: String,
    pub sky_bottom: String,
    pub fog_color: String,
    pub fog_density: f32,
    pub sun_dir: [f32; 3],
    pub sun_color: String,
    pub ambient_color: String,
    pub water_color: String,
    pub water_foam: String,
    pub water_speed: f32,
    /// `"none" | "petals" | "mist" | "snow" | "embers" | "thunder" | "fireflies" | "bubbles" | "wisps"`
    pub weather: String,
    pub particle_density: f32,
}

impl Default for MapAtmosphere {
    fn default() -> Self {
        Self::default_for_map("map_changan_city", "safe")
    }
}

impl MapAtmosphere {
    pub fn default_for_map(map_id: &str, zone_type: &str) -> Self {
        match map_id {
            "map_changan_city" => Self {
                sky_top: "#101B33".into(),
                sky_bottom: "#253A5E".into(),
                fog_color: "#223452".into(),
                fog_density: 0.22,
                sun_dir: [0.42, 0.78, 0.46],
                sun_color: "#FFF2D6".into(),
                ambient_color: "#7E94B8".into(),
                water_color: "#1B8CA6".into(),
                water_foam: "#B8F2FF".into(),
                water_speed: 1.0,
                weather: "petals".into(),
                particle_density: 0.35,
            },
            "map_qingqiu_taolin" => Self {
                sky_top: "#1E1F3B".into(),
                sky_bottom: "#4A3459".into(),
                fog_color: "#3F3557".into(),
                fog_density: 0.28,
                sun_dir: [0.46, 0.72, 0.52],
                sun_color: "#FFE3EC".into(),
                ambient_color: "#9A8CB8".into(),
                water_color: "#2297A8".into(),
                water_foam: "#FFD6E8".into(),
                water_speed: 1.15,
                weather: "petals".into(),
                particle_density: 0.85,
            },
            "map_baicao_valley" => Self {
                sky_top: "#0E2528".into(),
                sky_bottom: "#234F4E".into(),
                fog_color: "#1E4745".into(),
                fog_density: 0.30,
                sun_dir: [0.38, 0.80, 0.45],
                sun_color: "#F3FFE0".into(),
                ambient_color: "#76AD9A".into(),
                water_color: "#1CA69E".into(),
                water_foam: "#C2FFF3".into(),
                water_speed: 1.2,
                weather: "fireflies".into(),
                particle_density: 0.65,
            },
            "map_mozhu_manor" => Self {
                sky_top: "#0F2224".into(),
                sky_bottom: "#274746".into(),
                fog_color: "#233F40".into(),
                fog_density: 0.34,
                sun_dir: [0.35, 0.76, 0.54],
                sun_color: "#E8FCEB".into(),
                ambient_color: "#6E9E95".into(),
                water_color: "#1B7A7C".into(),
                water_foam: "#B9F0E6".into(),
                water_speed: 0.85,
                weather: "fireflies".into(),
                particle_density: 0.75,
            },
            "map_canglan_palace" => Self {
                sky_top: "#071B33".into(),
                sky_bottom: "#0F456E".into(),
                fog_color: "#0D3A5E".into(),
                fog_density: 0.36,
                sun_dir: [0.28, 0.86, 0.42],
                sun_color: "#BCEFFF".into(),
                ambient_color: "#4B9AC7".into(),
                water_color: "#0B6E9E".into(),
                water_foam: "#8CE8FF".into(),
                water_speed: 1.35,
                weather: "bubbles".into(),
                particle_density: 0.80,
            },
            "map_jianzhong_pvp" => Self {
                sky_top: "#1E1522".into(),
                sky_bottom: "#4A2C34".into(),
                fog_color: "#3A242D".into(),
                fog_density: 0.30,
                sun_dir: [0.55, 0.65, 0.52],
                sun_color: "#FFD2A8".into(),
                ambient_color: "#94747F".into(),
                water_color: "#3C5E6B".into(),
                water_foam: "#B0C8D4".into(),
                water_speed: 0.9,
                weather: "mist".into(),
                particle_density: 0.55,
            },
            "map_leize_pvp" => Self {
                sky_top: "#101129".into(),
                sky_bottom: "#2C2B5C".into(),
                fog_color: "#23234D".into(),
                fog_density: 0.36,
                sun_dir: [0.32, 0.74, 0.58],
                sun_color: "#C4CCFF".into(),
                ambient_color: "#6971B0".into(),
                water_color: "#1B4A7D".into(),
                water_foam: "#8EAFFF".into(),
                water_speed: 1.5,
                weather: "thunder".into(),
                particle_density: 0.80,
            },
            "map_kunlun_pvp" => Self {
                sky_top: "#12233B".into(),
                sky_bottom: "#35587D".into(),
                fog_color: "#2C4C6E".into(),
                fog_density: 0.32,
                sun_dir: [0.40, 0.72, 0.56],
                sun_color: "#E8F6FF".into(),
                ambient_color: "#89B0D6".into(),
                water_color: "#1D78A3".into(),
                water_foam: "#E6F8FF".into(),
                water_speed: 0.7,
                weather: "snow".into(),
                particle_density: 0.90,
            },
            "map_huoshan_pvp" => Self {
                sky_top: "#260B0B".into(),
                sky_bottom: "#591A14".into(),
                fog_color: "#451510".into(),
                fog_density: 0.34,
                sun_dir: [0.48, 0.68, 0.55],
                sun_color: "#FFB885".into(),
                ambient_color: "#9E5140".into(),
                water_color: "#E84B10".into(),
                water_foam: "#FFCF54".into(),
                water_speed: 1.4,
                weather: "embers".into(),
                particle_density: 0.95,
            },
            "map_youming_pvp" => Self {
                sky_top: "#110821".into(),
                sky_bottom: "#2D164A".into(),
                fog_color: "#24123D".into(),
                fog_density: 0.40,
                sun_dir: [0.30, 0.70, 0.64],
                sun_color: "#B8FFE0".into(),
                ambient_color: "#6C5296".into(),
                water_color: "#2E1C59".into(),
                water_foam: "#76FFD9".into(),
                water_speed: 1.1,
                weather: "wisps".into(),
                particle_density: 0.90,
            },
            _ => Self {
                sky_top: if zone_type == "pvp" { "#1D1326" } else { "#101B33" }.into(),
                sky_bottom: if zone_type == "pvp" { "#3B223C" } else { "#223656" }.into(),
                fog_color: if zone_type == "pvp" { "#2E1C33" } else { "#1F324F" }.into(),
                fog_density: 0.25,
                sun_dir: [0.42, 0.76, 0.48],
                sun_color: "#FFF1D0".into(),
                ambient_color: "#7C92B2".into(),
                water_color: "#1B8CA6".into(),
                water_foam: "#B8F2FF".into(),
                water_speed: 1.0,
                weather: if zone_type == "pvp" { "mist" } else { "none" }.into(),
                particle_density: 0.4,
            },
        }
    }

    pub fn from_value(v: &Value, map_id: &str, zone_type: &str) -> Self {
        let def = Self::default_for_map(map_id, zone_type);
        let sun_dir = v
            .get("sun_dir")
            .and_then(|s| s.as_seq())
            .filter(|seq| seq.len() >= 3)
            .map(|seq| {
                [
                    seq[0].as_f64().map(|x| x as f32).unwrap_or(def.sun_dir[0]),
                    seq[1].as_f64().map(|x| x as f32).unwrap_or(def.sun_dir[1]),
                    seq[2].as_f64().map(|x| x as f32).unwrap_or(def.sun_dir[2]),
                ]
            })
            .unwrap_or(def.sun_dir);
        Self {
            sky_top: v.get_str("sky_top", &def.sky_top),
            sky_bottom: v.get_str("sky_bottom", &def.sky_bottom),
            fog_color: v.get_str("fog_color", &def.fog_color),
            fog_density: v.get_f32("fog_density", def.fog_density).clamp(0.0, 1.0),
            sun_dir,
            sun_color: v.get_str("sun_color", &def.sun_color),
            ambient_color: v.get_str("ambient_color", &def.ambient_color),
            water_color: v.get_str("water_color", &def.water_color),
            water_foam: v.get_str("water_foam", &def.water_foam),
            water_speed: v.get_f32("water_speed", def.water_speed).clamp(0.0, 4.0),
            weather: v.get_str("weather", &def.weather),
            particle_density: v
                .get_f32("particle_density", def.particle_density)
                .clamp(0.0, 1.0),
        }
    }

    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("sky_top", Value::Str(self.sky_top.clone()));
        m.insert("sky_bottom", Value::Str(self.sky_bottom.clone()));
        m.insert("fog_color", Value::Str(self.fog_color.clone()));
        m.insert("fog_density", Value::Float(((self.fog_density as f64) * 100.0).round() / 100.0));
        m.insert(
            "sun_dir",
            Value::Seq(
                self.sun_dir
                    .iter()
                    .map(|&v| Value::Float(((v as f64) * 100.0).round() / 100.0))
                    .collect(),
            ),
        );
        m.insert("sun_color", Value::Str(self.sun_color.clone()));
        m.insert("ambient_color", Value::Str(self.ambient_color.clone()));
        m.insert("water_color", Value::Str(self.water_color.clone()));
        m.insert("water_foam", Value::Str(self.water_foam.clone()));
        m.insert("water_speed", Value::Float(((self.water_speed as f64) * 100.0).round() / 100.0));
        m.insert("weather", Value::Str(self.weather.clone()));
        m.insert(
            "particle_density",
            Value::Float(((self.particle_density as f64) * 100.0).round() / 100.0),
        );
        m
    }
}
