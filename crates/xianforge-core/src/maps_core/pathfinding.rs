//! 8-directional weighted A* pathfinding & new map scaffolding.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::atmosphere::MapAtmosphere;
use super::model::{MapData, MapMarker, MapRegion};
use super::terrain::terrain_spec;
use super::{MAP_SCHEMA_VERSION, MAX_TERRAIN_ID};

#[derive(Copy, Clone, PartialEq)]
struct AStarNode {
    f_score: u32,
    g_score: u32,
    pos: (usize, usize),
}

impl Eq for AStarNode {}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .cmp(&self.f_score)
            .then_with(|| other.g_score.cmp(&self.g_score))
            .then_with(|| self.pos.cmp(&other.pos))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn octile_heuristic_fp(a: (usize, usize), b: (usize, usize)) -> u32 {
    let dx = a.0.abs_diff(b.0) as u32;
    let dy = a.1.abs_diff(b.1) as u32;
    let diag = dx.min(dy);
    let straight = dx.max(dy) - diag;
    // Fixed-point scale 100, min terrain cost ~0.80 so heuristic stays strictly admissible!
    diag * 113 + straight * 80
}

/// 8-directional weighted A* pathfinding across walkable grid cells:
/// - avoids blocked tiles, sheer cliffs (`|Δelev| > 1`), and diagonal corner-cutting
/// - naturally prefers paved roads, marble avenues, and bridges via terrain `move_cost`
pub fn find_walkable_path(
    map: &MapData,
    start: (usize, usize),
    goal: (usize, usize),
) -> Option<Vec<(usize, usize)>> {
    if !map.is_walkable(start.0, start.1) || !map.is_walkable(goal.0, goal.1) {
        return None;
    }
    if start == goal {
        return Some(vec![start]);
    }
    let w = map.width;
    let h = map.height;
    let idx = |x: usize, y: usize| y * w + x;

    let mut g_best = vec![u32::MAX; w * h];
    let mut prev: Vec<Option<(usize, usize)>> = vec![None; w * h];
    let mut open = BinaryHeap::new();

    g_best[idx(start.0, start.1)] = 0;
    open.push(AStarNode {
        f_score: octile_heuristic_fp(start, goal),
        g_score: 0,
        pos: start,
    });

    const DIRS8: [(isize, isize, u32); 8] = [
        (1, 0, 100),
        (-1, 0, 100),
        (0, 1, 100),
        (0, -1, 100),
        (1, 1, 141),
        (1, -1, 141),
        (-1, 1, 141),
        (-1, -1, 141),
    ];

    while let Some(AStarNode { g_score, pos: (cx, cy), .. }) = open.pop() {
        if (cx, cy) == goal {
            let mut path = vec![goal];
            let mut cur = goal;
            while let Some(p) = prev[idx(cur.0, cur.1)] {
                path.push(p);
                cur = p;
            }
            path.reverse();
            return Some(path);
        }
        if g_score > g_best[idx(cx, cy)] {
            continue;
        }
        for &(dx, dy, base_step) in &DIRS8 {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx < 0 || ny < 0 || (nx as usize) >= w || (ny as usize) >= h {
                continue;
            }
            let (ux, uy) = (nx as usize, ny as usize);
            if !map.can_step_between(cx, cy, ux, uy) {
                continue;
            }
            let ts = terrain_spec(map.tiles[uy][ux]);
            let elev_penalty = if map.elevation[uy][ux] != map.elevation[cy][cx] { 12 } else { 0 };
            let step_cost = ((base_step as f32 * ts.move_cost).round() as u32).max(80) + elev_penalty;
            let ng = g_score.saturating_add(step_cost);
            let nidx = idx(ux, uy);
            if ng < g_best[nidx] {
                g_best[nidx] = ng;
                prev[nidx] = Some((cx, cy));
                open.push(AStarNode {
                    f_score: ng.saturating_add(octile_heuristic_fp((ux, uy), goal)),
                    g_score: ng,
                    pos: (ux, uy),
                });
            }
        }
    }
    None
}

/// Like `find_walkable_path`, but automatically snaps a blocked click target to the nearest walkable cell.
pub fn find_walkable_path_nearest(
    map: &MapData,
    start: (usize, usize),
    raw_goal: (usize, usize),
) -> Option<Vec<(usize, usize)>> {
    let s = if map.is_walkable(start.0, start.1) {
        start
    } else {
        map.nearest_walkable(start.0, start.1)?
    };
    let g = if map.is_walkable(raw_goal.0, raw_goal.1) {
        raw_goal
    } else {
        map.nearest_walkable(raw_goal.0, raw_goal.1)?
    };
    find_walkable_path(map, s, g)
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
    let w = width.clamp(8, 96);
    let h = height.clamp(8, 96);
    let mut tiles = vec![vec![base_tile.min(MAX_TERRAIN_ID); w]; h];
    let mut elevation = vec![vec![1u8; w]; h];
    let mut walkable = vec![vec![1u8; w]; h];

    // Border ring as elevated cliff boundary so players stay inside map edges cleanly
    for x in 0..w {
        tiles[0][x] = 7;
        elevation[0][x] = 2;
        walkable[0][x] = 0;
        tiles[h - 1][x] = 7;
        elevation[h - 1][x] = 2;
        walkable[h - 1][x] = 0;
    }
    for y in 0..h {
        tiles[y][0] = 7;
        elevation[y][0] = 2;
        walkable[y][0] = 0;
        tiles[y][w - 1] = 7;
        elevation[y][w - 1] = 2;
        walkable[y][w - 1] = 0;
    }

    MapData {
        schema_version: MAP_SCHEMA_VERSION,
        id: id.to_string(),
        name: name.to_string(),
        zone_type: zone_type.to_string(),
        bgm: bgm.to_string(),
        description: format!("《仙盟斩道》2.5D v2 可视化地图（{w}×{h} 含海拔高度、16地貌与 8 向加权寻路）"),
        width: w,
        height: h,
        tile_w: 64,
        tile_h: 32,
        tiles,
        elevation,
        walkable,
        atmosphere: MapAtmosphere::default_for_map(id, zone_type),
        decals: Vec::new(),
        regions: vec![MapRegion {
            name: format!("{name}中心区"),
            x: w / 4,
            y: h / 4,
            w: (w / 2).max(2),
            h: (h / 2).max(2),
            kind: "plaza".into(),
        }],
        props: Vec::new(),
        markers: vec![
            MapMarker::simple(w / 2, h / 2, "spawn", "主出生点", ""),
            MapMarker::simple((w - 3).max(2), h / 2, "portal", "传送阵", "map_changan_city"),
        ],
    }
}
