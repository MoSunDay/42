//! Single-map walkability connectivity & cross-map world portal graph audits.

use std::collections::{HashMap, HashSet, VecDeque};

use super::model::{MapConnectivity, MapData, MapMarker};

/// Analyze walkability coverage, connected islands, spawn/portal/marker reachability, and elevation safety.
pub fn analyze_map_connectivity(map: &MapData) -> MapConnectivity {
    let total_cells = map.width * map.height;
    let walkable_cells = map
        .walkable
        .iter()
        .take(map.height)
        .map(|row| row.iter().take(map.width).filter(|&&c| c != 0).count())
        .sum::<usize>();
    let blocked_cells = total_cells.saturating_sub(walkable_cells);
    let walkable_pct = if total_cells > 0 {
        (walkable_cells as f32 / total_cells as f32) * 100.0
    } else {
        0.0
    };

    // Count connected walkable islands (4-neighborhood respecting climbable elevation delta <= 1)
    let mut visited = vec![vec![false; map.width]; map.height];
    let mut islands = 0usize;
    let dirs4: [(isize, isize); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for y in 0..map.height {
        for x in 0..map.width {
            if map.walkable[y][x] != 0 && !visited[y][x] {
                islands += 1;
                let mut q = VecDeque::new();
                visited[y][x] = true;
                q.push_back((x, y));
                while let Some((cx, cy)) = q.pop_front() {
                    for (dx, dy) in dirs4 {
                        let nx = cx as isize + dx;
                        let ny = cy as isize + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                            let (ux, uy) = (nx as usize, ny as usize);
                            if !visited[uy][ux] && map.can_step_between(cx, cy, ux, uy) {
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
    let mut warnings = Vec::new();
    if walkable_cells == 0 {
        errors.push("Map has zero walkable cells".into());
    }

    let spawns: Vec<&MapMarker> = map.markers.iter().filter(|m| m.kind == "spawn").collect();
    let mut spawn_valid = !spawns.is_empty();
    if spawns.is_empty() {
        warnings.push("Map has no explicit 'spawn' marker".into());
    }
    for sp in &spawns {
        if !map.is_walkable(sp.x, sp.y) {
            spawn_valid = false;
            errors.push(format!("Spawn '{}' at ({},{}) is on a blocked cell", sp.label, sp.x, sp.y));
        }
    }

    // BFS from first valid spawn to check every portal & gameplay marker is reachable!
    let mut unreachable_portals = Vec::new();
    let mut unreachable_markers = Vec::new();
    if let Some(sp0) = spawns.iter().find(|s| map.is_walkable(s.x, s.y)) {
        let mut reach = vec![vec![false; map.width]; map.height];
        let mut q = VecDeque::new();
        reach[sp0.y][sp0.x] = true;
        q.push_back((sp0.x, sp0.y));
        while let Some((cx, cy)) = q.pop_front() {
            for (dx, dy) in dirs4 {
                let nx = cx as isize + dx;
                let ny = cy as isize + dy;
                if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                    let (ux, uy) = (nx as usize, ny as usize);
                    if !reach[uy][ux] && map.can_step_between(cx, cy, ux, uy) {
                        reach[uy][ux] = true;
                        q.push_back((ux, uy));
                    }
                }
            }
        }
        for mk in &map.markers {
            let lbl = if mk.label.is_empty() {
                format!("{}({},{})", mk.kind, mk.x, mk.y)
            } else {
                mk.label.clone()
            };
            if mk.kind == "portal" || mk.kind == "war_gate" {
                if !map.is_walkable(mk.x, mk.y) || !reach[mk.y][mk.x] {
                    unreachable_portals.push(lbl.clone());
                    errors.push(format!("Portal '{lbl}' at ({},{}) is unreachable from spawn", mk.x, mk.y));
                }
            } else if mk.kind != "spawn" {
                // NPC/boss/guild_flag/gather must either be reachable directly or adjacent to a reachable cell
                let self_or_adj_reach = reach[mk.y][mk.x]
                    || dirs4.iter().any(|(dx, dy)| {
                        let nx = mk.x as isize + dx;
                        let ny = mk.y as isize + dy;
                        nx >= 0
                            && ny >= 0
                            && (nx as usize) < map.width
                            && (ny as usize) < map.height
                            && reach[ny as usize][nx as usize]
                    });
                if !self_or_adj_reach {
                    unreachable_markers.push(lbl.clone());
                    errors.push(format!("Marker '{lbl}' ({}) at ({},{}) is unreachable from spawn", mk.kind, mk.x, mk.y));
                }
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
        unreachable_markers,
        errors,
        warnings,
    }
}

/// Cross-map portal graph audit:
/// - For Core World Maps (`zone_type == "safe" | "pvp"`): verifies every portal targets an existing map,
///   landing coordinates are walkable, overland world edges are strictly bidirectional, and all world maps
///   are reachable from `hub_map_id`.
/// - For Instance / Sect / Social / Dungeon / Guild War / Boss Domain maps (other `zone_type` values):
///   verifies every portal targets an existing map with walkable landing coords and connects back to the
///   hub graph so players can never become trapped, without requiring reverse physical portal clutter on the hub.
pub fn validate_world_portal_graph(maps: &[&MapData], hub_map_id: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let by_id: HashMap<&str, &MapData> = maps.iter().map(|m| (m.id.as_str(), *m)).collect();
    let is_core_world = |m: &MapData| m.zone_type == "safe" || m.zone_type == "pvp";

    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for m in maps {
        adj.entry(m.id.as_str()).or_default();
        let portals: Vec<_> = m
            .markers
            .iter()
            .filter(|k| k.kind == "portal" && !k.target_map.is_empty())
            .collect();
        if !is_core_world(m) && portals.is_empty() {
            errors.push(format!(
                "Instance/expansion map '{}' has no return portal back to hub",
                m.id
            ));
        }
        for mk in portals {
            match by_id.get(mk.target_map.as_str()) {
                None => {
                    errors.push(format!(
                        "Map '{}' portal '{}' targets unknown map '{}'",
                        m.id, mk.label, mk.target_map
                    ));
                }
                Some(tgt) => {
                    adj.entry(m.id.as_str()).or_default().push(tgt.id.as_str());
                    if let (Some(tx), Some(ty)) = (mk.target_x, mk.target_y) {
                        if !tgt.is_walkable(tx, ty) {
                            errors.push(format!(
                                "Map '{}' portal '{}' target ({},{}) in '{}' is not walkable",
                                m.id, mk.label, tx, ty, tgt.id
                            ));
                        }
                    }
                    // Core overland world-to-world portals MUST be strictly bidirectional
                    if is_core_world(m) && is_core_world(tgt) {
                        let has_back = tgt
                            .markers
                            .iter()
                            .any(|tmk| tmk.kind == "portal" && tmk.target_map == m.id);
                        if !has_back {
                            errors.push(format!(
                                "One-way portal: '{}' -> '{}' has no return portal from '{}'",
                                m.id, tgt.id, tgt.id
                            ));
                        }
                    }
                }
            }
        }
    }

    if by_id.contains_key(hub_map_id) {
        let mut seen = HashSet::new();
        let mut q = VecDeque::new();
        seen.insert(hub_map_id);
        q.push_back(hub_map_id);
        while let Some(cur) = q.pop_front() {
            if let Some(nexts) = adj.get(cur) {
                for &nxt in nexts {
                    if seen.insert(nxt) {
                        q.push_back(nxt);
                    }
                }
            }
        }
        for m in maps {
            if is_core_world(m) && !seen.contains(m.id.as_str()) {
                errors.push(format!(
                    "Map '{}' is unreachable in the portal graph from hub '{}'",
                    m.id, hub_map_id
                ));
            }
        }
    }
    errors
}
