//! 16-terrain Xianxia biome palette & metadata helpers.

use crate::core::data::Value;

#[derive(Debug, Clone, Copy)]
pub struct TerrainSpec {
    pub id: u8,
    pub key: &'static str,
    pub label: &'static str,
    pub tile_asset: &'static str,
    pub default_walkable: u8,
    pub color: &'static str,
    pub color_alt: &'static str,
    pub border: &'static str,
    /// Relative A* traversal cost (roads/bridges < 1.0 so players naturally prefer paths).
    pub move_cost: f32,
    pub is_liquid: bool,
    pub is_lava: bool,
    pub is_bridge: bool,
    /// Pattern ID consumed by WGSL procedural ground detail shader & studio baker.
    pub pattern_id: u8,
}

/// 16-terrain Xianxia biome palette.
/// IDs 0..=7 strictly preserve v1 map semantics for 100% backward compatibility.
pub const TERRAIN_PALETTE: &[TerrainSpec] = &[
    TerrainSpec {
        id: 0,
        key: "void",
        label: "深渊边界",
        tile_asset: "",
        default_walkable: 0,
        color: "#0D1321",
        color_alt: "#0A0F1A",
        border: "#1E293B",
        move_cost: 99.0,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 0,
    },
    TerrainSpec {
        id: 1,
        key: "flagstone",
        label: "青石仙砖",
        tile_asset: "scene_tile_flagstone",
        default_walkable: 1,
        color: "#7C8A99",
        color_alt: "#6F7D8C",
        border: "#9BA8B8",
        move_cost: 0.88,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 1,
    },
    TerrainSpec {
        id: 2,
        key: "grass_jade",
        label: "翠苔芳草",
        tile_asset: "scene_tile_grass_jade",
        default_walkable: 1,
        color: "#3F8E65",
        color_alt: "#357D58",
        border: "#59B382",
        move_cost: 1.0,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 2,
    },
    TerrainSpec {
        id: 3,
        key: "longgong_sea",
        label: "沧海玉晶",
        tile_asset: "scene_tile_longgong_sea",
        default_walkable: 1,
        color: "#1B7FA8",
        color_alt: "#156F96",
        border: "#56C7F5",
        move_cost: 0.90,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 3,
    },
    TerrainSpec {
        id: 4,
        key: "kunlun_frost",
        label: "霜雪玄冰",
        tile_asset: "scene_tile_kunlun_frost",
        default_walkable: 1,
        color: "#98C4EC",
        color_alt: "#86B6E3",
        border: "#DCEEFF",
        move_cost: 1.04,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 4,
    },
    TerrainSpec {
        id: 5,
        key: "volcanic_obsidian",
        label: "黑曜战纹",
        tile_asset: "scene_tile_volcanic_obsidian",
        default_walkable: 1,
        color: "#3E4352",
        color_alt: "#333745",
        border: "#686F82",
        move_cost: 1.0,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 5,
    },
    TerrainSpec {
        id: 6,
        key: "water",
        label: "碧波深水",
        tile_asset: "",
        default_walkable: 0,
        color: "#0E6F8E",
        color_alt: "#0B5D79",
        border: "#38C8E8",
        move_cost: 99.0,
        is_liquid: true,
        is_lava: false,
        is_bridge: false,
        pattern_id: 6,
    },
    TerrainSpec {
        id: 7,
        key: "cliff",
        label: "峻崖峭壁",
        tile_asset: "",
        default_walkable: 0,
        color: "#57483D",
        color_alt: "#483B31",
        border: "#806A5A",
        move_cost: 99.0,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 7,
    },
    TerrainSpec {
        id: 8,
        key: "jade_marble",
        label: "汉白玉御道",
        tile_asset: "scene_tile_flagstone",
        default_walkable: 1,
        color: "#CFC8BA",
        color_alt: "#C2B9A8",
        border: "#EBE3D2",
        move_cost: 0.80,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 8,
    },
    TerrainSpec {
        id: 9,
        key: "dirt_path",
        label: "古道黄石径",
        tile_asset: "scene_tile_flagstone",
        default_walkable: 1,
        color: "#A98962",
        color_alt: "#987953",
        border: "#C9AB84",
        move_cost: 0.85,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 9,
    },
    TerrainSpec {
        id: 10,
        key: "flower_meadow",
        label: "桃瓣灵草",
        tile_asset: "scene_tile_grass_jade",
        default_walkable: 1,
        color: "#52A36F",
        color_alt: "#489566",
        border: "#F3A6C8",
        move_cost: 0.98,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 10,
    },
    TerrainSpec {
        id: 11,
        key: "bamboo_moss",
        label: "墨竹幽苔",
        tile_asset: "scene_tile_grass_jade",
        default_walkable: 1,
        color: "#2C6B54",
        color_alt: "#245A46",
        border: "#489878",
        move_cost: 0.98,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 11,
    },
    TerrainSpec {
        id: 12,
        key: "youming_slate",
        label: "幽冥玄石",
        tile_asset: "scene_tile_volcanic_obsidian",
        default_walkable: 1,
        color: "#382F4E",
        color_alt: "#2E2642",
        border: "#6E569E",
        move_cost: 1.0,
        is_liquid: false,
        is_lava: false,
        is_bridge: false,
        pattern_id: 12,
    },
    TerrainSpec {
        id: 13,
        key: "shallow_water",
        label: "浅溪灵泉",
        tile_asset: "scene_tile_longgong_sea",
        default_walkable: 1,
        color: "#2EA2BD",
        color_alt: "#2591AC",
        border: "#7CE6F7",
        move_cost: 1.18,
        is_liquid: true,
        is_lava: false,
        is_bridge: false,
        pattern_id: 13,
    },
    TerrainSpec {
        id: 14,
        key: "lava_river",
        label: "灼热熔岩流",
        tile_asset: "",
        default_walkable: 0,
        color: "#D94814",
        color_alt: "#B8320A",
        border: "#FF9F1C",
        move_cost: 99.0,
        is_liquid: true,
        is_lava: true,
        is_bridge: false,
        pattern_id: 14,
    },
    TerrainSpec {
        id: 15,
        key: "wood_bridge",
        label: "朱漆玉栏渡桥",
        tile_asset: "scene_tile_flagstone",
        default_walkable: 1,
        color: "#9C623B",
        color_alt: "#8A5430",
        border: "#E0B46C",
        move_cost: 0.82,
        is_liquid: false,
        is_lava: false,
        is_bridge: true,
        pattern_id: 15,
    },
];

pub fn terrain_spec(id: u8) -> TerrainSpec {
    TERRAIN_PALETTE
        .get(id as usize)
        .copied()
        .unwrap_or(TERRAIN_PALETTE[0])
}

pub fn terrain_palette_value() -> Value {
    let mut seq = Vec::with_capacity(TERRAIN_PALETTE.len());
    for t in TERRAIN_PALETTE {
        let mut m = Value::empty_map();
        m.insert("id", Value::Int(t.id as i64));
        m.insert("key", Value::Str(t.key.into()));
        m.insert("label", Value::Str(t.label.into()));
        m.insert("tile_asset", Value::Str(t.tile_asset.into()));
        m.insert("default_walkable", Value::Int(t.default_walkable as i64));
        m.insert("color", Value::Str(t.color.into()));
        m.insert("color_alt", Value::Str(t.color_alt.into()));
        m.insert("border", Value::Str(t.border.into()));
        m.insert("move_cost", Value::Float(t.move_cost as f64));
        m.insert("is_liquid", Value::Bool(t.is_liquid));
        m.insert("is_lava", Value::Bool(t.is_lava));
        m.insert("is_bridge", Value::Bool(t.is_bridge));
        m.insert("pattern_id", Value::Int(t.pattern_id as i64));
        seq.push(m);
    }
    Value::Seq(seq)
}
