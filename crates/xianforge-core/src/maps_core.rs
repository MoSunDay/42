//! Pure-memory 2.5D Isometric Map & Walkability Grid Engine (WASM-compatible, zero filesystem IO).

use std::collections::VecDeque;

use crate::core::data::Value;

#[derive(Debug, Clone, Copy)]
pub struct TerrainSpec {
    pub id: u8,
    pub key: &'static str,
    pub label: &'static str,
    pub tile_asset: &'static str,
    pub default_walkable: u8,
    pub color: &'static str,
    pub border: &'static str,
}

pub const TERRAIN_PALETTE: &[TerrainSpec] = &[
    TerrainSpec { id: 0, key: "void",              label: "虚空/边界", tile_asset: "",                             default_walkable: 0, color: "#111827", border: "#1F2937" },
    TerrainSpec { id: 1, key: "flagstone",         label: "青石仙砖",  tile_asset: "scene_tile_flagstone",         default_walkable: 1, color: "#7B8794", border: "#9AA5B1" },
    TerrainSpec { id: 2, key: "grass_jade",        label: "翠苔草玉",  tile_asset: "scene_tile_grass_jade",        default_walkable: 1, color: "#388E67", border: "#52B788" },
    TerrainSpec { id: 3, key: "longgong_sea",      label: "沧海玉晶",  tile_asset: "scene_tile_longgong_sea",      default_walkable: 1, color: "#0B84B8", border: "#38BDF8" },
    TerrainSpec { id: 4, key: "kunlun_frost",      label: "霜雪玄冰",  tile_asset: "scene_tile_kunlun_frost",      default_walkable: 1, color: "#7CB5EC", border: "#DBEAFE" },
    TerrainSpec { id: 5, key: "volcanic_obsidian", label: "黑曜战纹",  tile_asset: "scene_tile_volcanic_obsidian", default_walkable: 1, color: "#3B4252", border: "#64748B" },
    TerrainSpec { id: 6, key: "water",             label: "灵泉水域",  tile_asset: "",                             default_walkable: 0, color: "#0E7490", border: "#22D3EE" },
    TerrainSpec { id: 7, key: "cliff",             label: "峻崖峭壁",  tile_asset: "",                             default_walkable: 0, color: "#4B3E35", border: "#786254" },
];

pub fn terrain_spec(id: u8) -> TerrainSpec {
    TERRAIN_PALETTE
        .iter()
        .find(|t| t.id == id)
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
        m.insert("border", Value::Str(t.border.into()));
        seq.push(m);
    }
    Value::Seq(seq)
}

#[derive(Debug, Clone)]
pub struct MapProp {
    pub x: usize,
    pub y: usize,
    pub asset_id: String,
    pub blocks: bool,
    pub scale: f32,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct MapMarker {
    pub x: usize,
    pub y: usize,
    pub kind: String, // "spawn" | "portal" | "npc" | "boss" | "guild_flag"
    pub label: String,
    pub target_map: String,
}

#[derive(Debug, Clone)]
pub struct MapData {
    pub id: String,
    pub name: String,
    pub zone_type: String, // "safe" | "pvp" | "guild_war"
    pub bgm: String,
    pub description: String,
    pub width: usize,
    pub height: usize,
    pub tile_w: u32,
    pub tile_h: u32,
    pub tiles: Vec<Vec<u8>>,
    pub walkable: Vec<Vec<u8>>, // 0 = 不可走 (blocked), 1 = 可走 (walkable)
    pub props: Vec<MapProp>,
    pub markers: Vec<MapMarker>,
}

#[derive(Debug, Clone)]
pub struct MapConnectivity {
    pub total_cells: usize,
    pub walkable_cells: usize,
    pub blocked_cells: usize,
    pub walkable_pct: f32,
    pub islands: usize,
    pub spawn_valid: bool,
    pub unreachable_portals: Vec<String>,
    pub errors: Vec<String>,
}

impl MapConnectivity {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("total_cells", Value::Int(self.total_cells as i64));
        m.insert("walkable_cells", Value::Int(self.walkable_cells as i64));
        m.insert("blocked_cells", Value::Int(self.blocked_cells as i64));
        m.insert("walkable_pct", Value::Float(((self.walkable_pct as f64) * 10.0).round() / 10.0));
        m.insert("islands", Value::Int(self.islands as i64));
        m.insert("spawn_valid", Value::Bool(self.spawn_valid));
        m.insert("unreachable_portals", Value::Seq(self.unreachable_portals.iter().cloned().map(Value::Str).collect()));
        m.insert("errors", Value::Seq(self.errors.iter().cloned().map(Value::Str).collect()));
        m
    }
}


impl MapData {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let id = v.get_str("id", "");
        if id.is_empty() {
            return Err("Map missing 'id'".into());
        }
        let name = v.get_str("name", &id);
        let zone_type = v.get_str("zone_type", "safe");
        let bgm = v.get_str("bgm", "bgm_changan_city");
        let description = v.get_str("description", "");
        let width = (v.get_i64("width", 20) as usize).clamp(4, 128);
        let height = (v.get_i64("height", 16) as usize).clamp(4, 128);
        let tile_w = (v.get_i64("tile_w", 64) as u32).clamp(16, 256);
        let tile_h = (v.get_i64("tile_h", 32) as u32).clamp(8, 128);

        let mut tiles = vec![vec![1u8; width]; height];
        if let Some(rows) = v.get("tiles").and_then(|x| x.as_seq()) {
            for (y, row) in rows.iter().take(height).enumerate() {
                if let Some(cols) = row.as_seq() {
                    for (x, cell) in cols.iter().take(width).enumerate() {
                        tiles[y][x] = cell.as_i64().unwrap_or(1).clamp(0, 7) as u8;
                    }
                }
            }
        }

        let mut walkable = vec![vec![1u8; width]; height];
        if let Some(rows) = v.get("walkable").and_then(|x| x.as_seq()) {
            for (y, row) in rows.iter().take(height).enumerate() {
                if let Some(cols) = row.as_seq() {
                    for (x, cell) in cols.iter().take(width).enumerate() {
                        let wv = if let Some(b) = cell.as_bool() {
                            if b { 1 } else { 0 }
                        } else {
                            if cell.as_i64().unwrap_or(0) != 0 { 1 } else { 0 }
                        };
                        walkable[y][x] = wv;
                    }
                }
            }
        } else {
            for y in 0..height {
                for x in 0..width {
                    walkable[y][x] = terrain_spec(tiles[y][x]).default_walkable;
                }
            }
        }

        let mut props = Vec::new();
        if let Some(pseq) = v.get("props").and_then(|x| x.as_seq()) {
            for p in pseq {
                let x = p.get_i64("x", 0).max(0) as usize;
                let y = p.get_i64("y", 0).max(0) as usize;
                let asset_id = p.get_str("asset_id", "");
                if !asset_id.is_empty() && x < width && y < height {
                    props.push(MapProp {
                        x,
                        y,
                        asset_id,
                        blocks: p.get_bool("blocks", true),
                        scale: p.get_f32("scale", 1.0).clamp(0.4, 2.5),
                        label: p.get_str("label", ""),
                    });
                }
            }
        }

        let mut markers = Vec::new();
        if let Some(mseq) = v.get("markers").and_then(|x| x.as_seq()) {
            for mk in mseq {
                let x = mk.get_i64("x", 0).max(0) as usize;
                let y = mk.get_i64("y", 0).max(0) as usize;
                if x < width && y < height {
                    markers.push(MapMarker {
                        x,
                        y,
                        kind: mk.get_str("kind", "spawn"),
                        label: mk.get_str("label", ""),
                        target_map: mk.get_str("target_map", ""),
                    });
                }
            }
        }

        Ok(Self {
            id,
            name,
            zone_type,
            bgm,
            description,
            width,
            height,
            tile_w,
            tile_h,
            tiles,
            walkable,
            props,
            markers,
        })
    }

    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(self.id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("category", Value::Str("map".into()));
        m.insert("zone_type", Value::Str(self.zone_type.clone()));
        m.insert("bgm", Value::Str(self.bgm.clone()));
        m.insert("description", Value::Str(self.description.clone()));
        m.insert("width", Value::Int(self.width as i64));
        m.insert("height", Value::Int(self.height as i64));
        m.insert("tile_w", Value::Int(self.tile_w as i64));
        m.insert("tile_h", Value::Int(self.tile_h as i64));
        m.insert(
            "tiles",
            Value::Seq(
                self.tiles
                    .iter()
                    .map(|row| Value::Seq(row.iter().map(|&c| Value::Int(c as i64)).collect()))
                    .collect(),
            ),
        );
        m.insert(
            "walkable",
            Value::Seq(
                self.walkable
                    .iter()
                    .map(|row| Value::Seq(row.iter().map(|&c| Value::Int(c as i64)).collect()))
                    .collect(),
            ),
        );
        m.insert(
            "props",
            Value::Seq(
                self.props
                    .iter()
                    .map(|p| {
                        let mut pm = Value::empty_map();
                        pm.insert("x", Value::Int(p.x as i64));
                        pm.insert("y", Value::Int(p.y as i64));
                        pm.insert("asset_id", Value::Str(p.asset_id.clone()));
                        pm.insert("blocks", Value::Bool(p.blocks));
                        pm.insert("scale", Value::Float(p.scale as f64));
                        if !p.label.is_empty() {
                            pm.insert("label", Value::Str(p.label.clone()));
                        }
                        pm
                    })
                    .collect(),
            ),
        );
        m.insert(
            "markers",
            Value::Seq(
                self.markers
                    .iter()
                    .map(|mk| {
                        let mut mm = Value::empty_map();
                        mm.insert("x", Value::Int(mk.x as i64));
                        mm.insert("y", Value::Int(mk.y as i64));
                        mm.insert("kind", Value::Str(mk.kind.clone()));
                        mm.insert("label", Value::Str(mk.label.clone()));
                        if !mk.target_map.is_empty() {
                            mm.insert("target_map", Value::Str(mk.target_map.clone()));
                        }
                        mm
                    })
                    .collect(),
            ),
        );
        m
    }

    /// Format as readable compact-row JSON so each row of `tiles` & `walkable` occupies one tidy line!
    pub fn to_pretty_compact_json(&self) -> String {
        let esc = |s: &str| Value::Str(s.to_string()).to_json_compact();
        let grid_str = |g: &[Vec<u8>]| -> String {
            g.iter()
                .map(|row| {
                    let vals: Vec<String> = row.iter().map(|v| v.to_string()).collect();
                    format!("    [{}]", vals.join(","))
                })
                .collect::<Vec<_>>()
                .join(",\n")
        };
        let props_str: Vec<String> = self
            .props
            .iter()
            .map(|p| {
                format!(
                    "    {{\"x\":{},\"y\":{},\"asset_id\":{},\"blocks\":{},\"scale\":{:.2},\"label\":{}}}",
                    p.x,
                    p.y,
                    esc(&p.asset_id),
                    p.blocks,
                    p.scale,
                    esc(&p.label)
                )
            })
            .collect();
        let markers_str: Vec<String> = self
            .markers
            .iter()
            .map(|mk| {
                format!(
                    "    {{\"x\":{},\"y\":{},\"kind\":{},\"label\":{},\"target_map\":{}}}",
                    mk.x,
                    mk.y,
                    esc(&mk.kind),
                    esc(&mk.label),
                    esc(&mk.target_map)
                )
            })
            .collect();
        format!(
            "{{\n  \"id\": {},\n  \"name\": {},\n  \"category\": \"map\",\n  \"zone_type\": {},\n  \"bgm\": {},\n  \"description\": {},\n  \"width\": {},\n  \"height\": {},\n  \"tile_w\": {},\n  \"tile_h\": {},\n  \"tiles\": [\n{}\n  ],\n  \"walkable\": [\n{}\n  ],\n  \"props\": [\n{}\n  ],\n  \"markers\": [\n{}\n  ]\n}}\n",
            esc(&self.id),
            esc(&self.name),
            esc(&self.zone_type),
            esc(&self.bgm),
            esc(&self.description),
            self.width,
            self.height,
            self.tile_w,
            self.tile_h,
            grid_str(&self.tiles),
            grid_str(&self.walkable),
            props_str.join(",\n"),
            markers_str.join(",\n")
        )
    }

    pub fn is_walkable(&self, x: usize, y: usize) -> bool {
        y < self.height && x < self.width && self.walkable[y][x] != 0
    }
}

/// Analyze walkability coverage, connected islands, spawn validity, and portal reachability via BFS.
pub fn analyze_map_connectivity(map: &MapData) -> MapConnectivity {
    let total_cells = map.width * map.height;
    let mut walkable_cells = 0usize;
    for y in 0..map.height {
        for x in 0..map.width {
            if map.walkable[y][x] != 0 {
                walkable_cells += 1;
            }
        }
    }
    let blocked_cells = total_cells.saturating_sub(walkable_cells);
    let walkable_pct = if total_cells > 0 {
        (walkable_cells as f32 / total_cells as f32) * 100.0
    } else {
        0.0
    };

    // Count connected walkable islands (4-neighborhood)
    let mut visited = vec![vec![false; map.width]; map.height];
    let mut islands = 0usize;
    let dirs: [(isize, isize); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for y in 0..map.height {
        for x in 0..map.width {
            if map.walkable[y][x] != 0 && !visited[y][x] {
                islands += 1;
                let mut q = VecDeque::new();
                visited[y][x] = true;
                q.push_back((x, y));
                while let Some((cx, cy)) = q.pop_front() {
                    for (dx, dy) in dirs {
                        let nx = cx as isize + dx;
                        let ny = cy as isize + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                            let (ux, uy) = (nx as usize, ny as usize);
                            if map.walkable[uy][ux] != 0 && !visited[uy][ux] {
                                visited[uy][ux] = true;
                                q.push_back((ux, uy));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut errors = Vec::new();
    if walkable_cells == 0 {
        errors.push("Map has zero walkable cells".into());
    }

    let spawns: Vec<&MapMarker> = map.markers.iter().filter(|m| m.kind == "spawn").collect();
    let mut spawn_valid = true;
    for sp in &spawns {
        if !map.is_walkable(sp.x, sp.y) {
            spawn_valid = false;
            errors.push(format!("Spawn '{}' at ({},{}) is on a blocked cell", sp.label, sp.x, sp.y));
        }
    }

    // BFS from first valid spawn to check every portal is reachable!
    let mut unreachable_portals = Vec::new();
    if let Some(sp0) = spawns.iter().find(|s| map.is_walkable(s.x, s.y)) {
        let mut reach = vec![vec![false; map.width]; map.height];
        let mut q = VecDeque::new();
        reach[sp0.y][sp0.x] = true;
        q.push_back((sp0.x, sp0.y));
        while let Some((cx, cy)) = q.pop_front() {
            for (dx, dy) in dirs {
                let nx = cx as isize + dx;
                let ny = cy as isize + dy;
                if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                    let (ux, uy) = (nx as usize, ny as usize);
                    if map.walkable[uy][ux] != 0 && !reach[uy][ux] {
                        reach[uy][ux] = true;
                        q.push_back((ux, uy));
                    }
                }
            }
        }
        for mk in map.markers.iter().filter(|m| m.kind == "portal") {
            if !map.is_walkable(mk.x, mk.y) || !reach[mk.y][mk.x] {
                let lbl = if mk.label.is_empty() { format!("({},{})", mk.x, mk.y) } else { mk.label.clone() };
                unreachable_portals.push(lbl.clone());
                errors.push(format!("Portal '{lbl}' at ({},{}) is unreachable from spawn", mk.x, mk.y));
            }
        }
    }

    MapConnectivity {
        total_cells,
        walkable_cells,
        blocked_cells,
        walkable_pct,
        islands,
        spawn_valid,
        unreachable_portals,
        errors,
    }
}

/// Shortest walkable path between `(sx, sy)` and `(gx, gy)` avoiding blocked (`walkable == 0`) cells.
pub fn find_walkable_path(map: &MapData, start: (usize, usize), goal: (usize, usize)) -> Option<Vec<(usize, usize)>> {
    if !map.is_walkable(start.0, start.1) || !map.is_walkable(goal.0, goal.1) {
        return None;
    }
    let mut prev: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; map.width]; map.height];
    let mut visited = vec![vec![false; map.width]; map.height];
    let mut q = VecDeque::new();
    visited[start.1][start.0] = true;
    q.push_back(start);
    let dirs: [(isize, isize); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

    while let Some((cx, cy)) = q.pop_front() {
        if (cx, cy) == goal {
            let mut path = vec![goal];
            let mut cur = goal;
            while let Some(p) = prev[cur.1][cur.0] {
                path.push(p);
                cur = p;
            }
            path.reverse();
            return Some(path);
        }
        for (dx, dy) in dirs {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                let (ux, uy) = (nx as usize, ny as usize);
                if map.walkable[uy][ux] != 0 && !visited[uy][ux] {
                    visited[uy][ux] = true;
                    prev[uy][ux] = Some((cx, cy));
                    q.push_back((ux, uy));
                }
            }
        }
    }
    None
}


pub fn scaffold_map(
    id: &str,
    name: &str,
    width: usize,
    height: usize,
    zone_type: &str,
    base_tile: u8,
    bgm: &str,
) -> MapData {
    let w = width.clamp(8, 64);
    let h = height.clamp(8, 64);
    let mut tiles = vec![vec![base_tile; w]; h];
    let mut walkable = vec![vec![1u8; w]; h];

    // Border ring as cliff/non-walkable boundary so players stay inside map edges cleanly!
    for x in 0..w {
        tiles[0][x] = 7; walkable[0][x] = 0;
        tiles[h - 1][x] = 7; walkable[h - 1][x] = 0;
    }
    for y in 0..h {
        tiles[y][0] = 7; walkable[y][0] = 0;
        tiles[y][w - 1] = 7; walkable[y][w - 1] = 0;
    }

    MapData {
        id: id.to_string(),
        name: name.to_string(),
        zone_type: zone_type.to_string(),
        bgm: bgm.to_string(),
        description: format!("《仙盟问道》2.5D 可视化绘制地图（{w}x{h} 含可走/不可走寻路网格）"),
        width: w,
        height: h,
        tile_w: 64,
        tile_h: 32,
        tiles,
        walkable,
        props: Vec::new(),
        markers: vec![
            MapMarker { x: w / 2, y: h / 2, kind: "spawn".into(), label: "主出生点".into(), target_map: String::new() },
            MapMarker { x: (w - 3).max(2), y: h / 2, kind: "portal".into(), label: "传送阵".into(), target_map: "map_changan_city".into() },
        ],
    }
}

