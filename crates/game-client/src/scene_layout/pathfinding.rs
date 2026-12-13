//! 8-directional weighted A* pathfinding, LOS string-pulling & closest-reachable fallback.

use std::collections::VecDeque;

use xianforge_core::{find_walkable_path, MapData};

use super::{tile_to_world, TILE_WORLD_SIZE};

/// Return the map's canonical walkable spawn tile (preferring its `"spawn"` marker).
pub fn map_spawn_tile(map: &MapData) -> (usize, usize) {
    if let Some(sp) = map
        .markers
        .iter()
        .find(|m| m.kind == "spawn" && map.is_walkable(m.x, m.y))
    {
        return (sp.x, sp.y);
    }
    nearest_walkable_tile(map, map.width / 2, map.height / 2).unwrap_or((1, 1))
}

/// Find the closest walkable cell to `(tx, ty)` using expanding BFS rings.
pub fn nearest_walkable_tile(map: &MapData, tx: usize, ty: usize) -> Option<(usize, usize)> {
    let cx = tx.min(map.width.saturating_sub(1));
    let cy = ty.min(map.height.saturating_sub(1));
    if map.is_walkable(cx, cy) {
        return Some((cx, cy));
    }
    let mut visited = vec![vec![false; map.width]; map.height];
    let mut q = VecDeque::new();
    visited[cy][cx] = true;
    q.push_back((cx, cy));
    const DIRS: [(isize, isize); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ];
    while let Some((x, y)) = q.pop_front() {
        for (dx, dy) in DIRS {
            let nx = x as isize + dx;
            let ny = y as isize + dy;
            if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                let (ux, uy) = (nx as usize, ny as usize);
                if visited[uy][ux] {
                    continue;
                }
                if map.is_walkable(ux, uy) {
                    return Some((ux, uy));
                }
                visited[uy][ux] = true;
                q.push_back((ux, uy));
            }
        }
    }
    None
}

/// Collision body clearance radius (in tiles) preventing players from clipping visually into
/// railings, walls, stair cheek walls, or terrace drop edges while leaving 1-tile stairs/corridors
/// spacious (`0.22 < 0.50`, so every walkable cell center is strictly clear).
const PLAYER_CLEARANCE_TILES: f32 = 0.22;

#[inline]
fn world_to_cell_checked(map: &MapData, wx: f32, wz: f32) -> Option<(usize, usize)> {
    let gx = (wx / TILE_WORLD_SIZE).round();
    let gy = (wz / TILE_WORLD_SIZE).round();
    if gx < 0.0 || gy < 0.0 {
        return None;
    }
    let ux = gx as usize;
    let uy = gy as usize;
    if ux < map.width && uy < map.height {
        Some((ux, uy))
    } else {
        None
    }
}

/// Check if a continuous world point `(wx, wz)` falls on a walkable cell of `map`.
pub fn is_world_point_walkable(map: &MapData, wx: f32, wz: f32) -> bool {
    world_to_cell_checked(map, wx, wz).is_some_and(|(ux, uy)| map.is_walkable(ux, uy))
}

/// Check if `(wx, wz)` is walkable AND maintains body clearance from blocked cells, railings,
/// stair cheek walls, and impassable terrace drop edges.
pub fn is_world_point_clear(map: &MapData, wx: f32, wz: f32) -> bool {
    let Some((cx, cy)) = world_to_cell_checked(map, wx, wz) else {
        return false;
    };
    if !map.is_walkable(cx, cy) {
        return false;
    }
    let r = PLAYER_CLEARANCE_TILES * TILE_WORLD_SIZE;
    for (ox, oz) in [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
        let Some((px, py)) = world_to_cell_checked(map, wx + ox, wz + oz) else {
            return false;
        };
        if (px, py) != (cx, cy) && !map.can_step_between(cx, cy, px, py) {
            return false;
        }
    }
    true
}

/// Check if a continuous locomotion step from `(from_wx, from_wz)` to `(to_wx, to_wz)` is legal:
/// - target point is clear of railings/cliffs/obstacles (or moves strictly closer to cell center
///   if already slightly outside the clearance margin)
/// - any tile transition strictly obeys `MapData::can_step_between` (stair-gated elevation & no corner-cut!)
pub fn can_step_world_point(
    map: &MapData,
    from_wx: f32,
    from_wz: f32,
    to_wx: f32,
    to_wz: f32,
) -> bool {
    let Some((cx0, cy0)) = world_to_cell_checked(map, from_wx, from_wz) else {
        return is_world_point_clear(map, to_wx, to_wz);
    };
    let Some((cx1, cy1)) = world_to_cell_checked(map, to_wx, to_wz) else {
        return false;
    };
    if !map.is_walkable(cx1, cy1) {
        return false;
    }
    if (cx0, cy0) != (cx1, cy1) && !map.can_step_between(cx0, cy0, cx1, cy1) {
        return false;
    }
    if is_world_point_clear(map, to_wx, to_wz) {
        return true;
    }
    // Defensive recovery: if somehow already near a wall on the same cell, allow stepping back toward center
    if (cx0, cy0) == (cx1, cy1) {
        let (ccx, ccz) = tile_to_world(cx0 as f32, cy0 as f32);
        let d0 = (from_wx - ccx).powi(2) + (from_wz - ccz).powi(2);
        let d1 = (to_wx - ccx).powi(2) + (to_wz - ccz).powi(2);
        return d1 < d0;
    }
    false
}

/// Check clear walkable line-of-sight between two world points:
/// enforces `can_step_between` on every crossed cell boundary AND body clearance from railings/cliffs.
fn line_of_sight_walkable(map: &MapData, a: (f32, f32), b: (f32, f32)) -> bool {
    let dx = b.0 - a.0;
    let dz = b.1 - a.1;
    let dist = (dx * dx + dz * dz).sqrt();
    let steps = (dist / (TILE_WORLD_SIZE * 0.20)).ceil().max(1.0) as usize;
    let Some(mut prev_cell) = world_to_cell_checked(map, a.0, a.1) else {
        return false;
    };
    if !map.is_walkable(prev_cell.0, prev_cell.1) {
        return false;
    }
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let wx = a.0 + dx * t;
        let wz = a.1 + dz * t;
        if !is_world_point_clear(map, wx, wz) {
            return false;
        }
        let Some(cur_cell) = world_to_cell_checked(map, wx, wz) else {
            return false;
        };
        if cur_cell != prev_cell {
            if !map.can_step_between(prev_cell.0, prev_cell.1, cur_cell.0, cur_cell.1) {
                return false;
            }
            prev_cell = cur_cell;
        }
    }
    true
}

/// When the clicked goal lies on an unreachable cliff/island, BFS across all legally reachable tiles
/// from `start` and return the shortest path to whichever reachable tile sits closest to `goal_world`.
fn find_closest_reachable_path(
    map: &MapData,
    start: (usize, usize),
    goal_world: (f32, f32),
) -> Option<Vec<(usize, usize)>> {
    let w = map.width;
    let h = map.height;
    if w == 0 || h == 0 || !map.is_walkable(start.0, start.1) {
        return None;
    }
    let idx = |x: usize, y: usize| y * w + x;
    let mut visited = vec![false; w * h];
    let mut prev: Vec<Option<(usize, usize)>> = vec![None; w * h];
    let mut q = VecDeque::new();
    visited[idx(start.0, start.1)] = true;
    q.push_back(start);

    let dist2_to_goal = |(x, y): (usize, usize)| -> f32 {
        let (wx, wz) = tile_to_world(x as f32, y as f32);
        let dx = wx - goal_world.0;
        let dz = wz - goal_world.1;
        dx * dx + dz * dz
    };

    let mut best = start;
    let mut best_d2 = dist2_to_goal(start);
    const DIRS8: [(isize, isize); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];

    while let Some((cx, cy)) = q.pop_front() {
        for &(dx, dy) in &DIRS8 {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx < 0 || ny < 0 || (nx as usize) >= w || (ny as usize) >= h {
                continue;
            }
            let (ux, uy) = (nx as usize, ny as usize);
            let nidx = idx(ux, uy);
            if visited[nidx] || !map.can_step_between(cx, cy, ux, uy) {
                continue;
            }
            visited[nidx] = true;
            prev[nidx] = Some((cx, cy));
            let d2 = dist2_to_goal((ux, uy));
            if d2 < best_d2 {
                best_d2 = d2;
                best = (ux, uy);
            }
            q.push_back((ux, uy));
        }
    }

    if best == start {
        return None;
    }
    let mut path = vec![best];
    let mut cur = best;
    while let Some(p) = prev[idx(cur.0, cur.1)] {
        path.push(p);
        cur = p;
    }
    path.reverse();
    Some(path)
}

/// 8-directional weighted A* path on `MapData` v2 (respecting elevation, road preference & no corner cutting)
/// followed by string-pulling LOS smoothing so clicking anywhere produces natural direct walking!
pub fn find_smooth_world_path(
    map: &MapData,
    start_world: (f32, f32),
    goal_world: (f32, f32),
) -> Vec<(f32, f32)> {
    if map.width == 0 || map.height == 0 {
        return Vec::new();
    }
    let max_x = (map.width - 1) as f32;
    let max_y = (map.height - 1) as f32;
    let raw_sx = (start_world.0 / TILE_WORLD_SIZE).round().clamp(0.0, max_x) as usize;
    let raw_sy = (start_world.1 / TILE_WORLD_SIZE).round().clamp(0.0, max_y) as usize;
    let raw_gx = (goal_world.0 / TILE_WORLD_SIZE).round().clamp(0.0, max_x) as usize;
    let raw_gy = (goal_world.1 / TILE_WORLD_SIZE).round().clamp(0.0, max_y) as usize;

    let Some(start) = nearest_walkable_tile(map, raw_sx, raw_sy) else {
        return Vec::new();
    };
    let Some(goal) = nearest_walkable_tile(map, raw_gx, raw_gy) else {
        return Vec::new();
    };

    let goal_in_bounds = goal_world.0 >= 0.0
        && goal_world.1 >= 0.0
        && (goal_world.0 / TILE_WORLD_SIZE).round() <= max_x
        && (goal_world.1 / TILE_WORLD_SIZE).round() <= max_y;
    let exact_goal = if goal_in_bounds
        && is_world_point_clear(map, goal_world.0, goal_world.1)
        && ((goal_world.0 / TILE_WORLD_SIZE).round() as usize == goal.0)
        && ((goal_world.1 / TILE_WORLD_SIZE).round() as usize == goal.1)
    {
        goal_world
    } else {
        tile_to_world(goal.0 as f32, goal.1 as f32)
    };

    if line_of_sight_walkable(map, start_world, exact_goal) {
        return vec![exact_goal];
    }
    if start == goal {
        return vec![exact_goal];
    }

    let (tile_path, used_fallback) = match find_walkable_path(map, start, goal) {
        Some(p) => (p, false),
        None => match find_closest_reachable_path(map, start, goal_world) {
            Some(p) => (p, true),
            None => return Vec::new(),
        },
    };
    let mut raw_pts: Vec<(f32, f32)> = tile_path
        .iter()
        .skip(1)
        .map(|&(tx, ty)| tile_to_world(tx as f32, ty as f32))
        .collect();
    if !used_fallback {
        if let Some(last) = raw_pts.last_mut() {
            *last = exact_goal;
        } else {
            raw_pts.push(exact_goal);
        }
    }
    if raw_pts.is_empty() {
        return Vec::new();
    }

    let mut smooth = Vec::with_capacity(raw_pts.len());
    let mut anchor = start_world;
    let mut idx = 0;
    while idx < raw_pts.len() {
        let mut farthest = idx;
        for (j, pt) in raw_pts.iter().enumerate().skip(idx + 1) {
            if line_of_sight_walkable(map, anchor, *pt) {
                farthest = j;
            }
        }
        let chosen = raw_pts[farthest];
        smooth.push(chosen);
        anchor = chosen;
        idx = farthest + 1;
    }
    smooth
}

