//! Pure-memory Production 2.5D Isometric Map v2, Terraced Elevation, Atmosphere,
//! Multi-Cell Prop Footprint, Biome Decal & 8-Directional Weighted A* Core (WASM-compatible, zero IO).

mod atmosphere;
mod biome_theme;
mod connectivity;
mod decode;
mod encode;
mod model;
mod pathfinding;
mod stairs;
mod terrain;

pub use atmosphere::MapAtmosphere;
pub use biome_theme::{
    biome_theme_for_map, load_all_biome_themes, parse_biome_theme_yaml, resolve_biome_theme,
    BiomeColorGrading, BiomeHorizon, BiomeLighting, BiomeScatterRule, BiomeTheme, BiomeWeather,
    BIOME_THEME_YAMLS,
};
pub use connectivity::{analyze_map_connectivity, validate_world_portal_graph};
pub use model::{
    elevation_level_to_world_y, MapConnectivity, MapData, MapDecal, MapMarker, MapProp, MapRegion,
};
pub use pathfinding::{find_walkable_path, find_walkable_path_nearest, scaffold_map};
pub use stairs::{expected_stair_yaw, is_architectural_terrace_tile, stair_uphill_dir};
pub use terrain::{terrain_palette_value, terrain_spec, TerrainSpec, TERRAIN_PALETTE};

pub const MAP_SCHEMA_VERSION: u8 = 2;
pub const MAX_TERRAIN_ID: u8 = 15;
pub const MAX_ELEVATION_LEVEL: u8 = 5;
