//! Stair direction semantics, stair-gated terrace transitions, railing edge checks & map detail audits.

use std::collections::HashSet;

use super::model::{MapData, MapProp};
use super::terrain::terrain_spec;

/// Cardinal uphill grid direction `(dx, dy)` for a `scene_stone_stairs` prop at `yaw_deg`.
///
/// In `architecture.rs::stone_stairs`, the lowest step sits at local `+Z` and the highest step
/// sits at local `-Z`. Under `Mat4::rot_y(yaw_deg)`, local `(0, 0, -1)` maps to
/// `(-sin(yaw), 0, -cos(yaw))`:
/// - `yaw = 0°`    -> `(0, -1)` (climbs North)
/// - `yaw = 180°`  -> `(0, +1)` (climbs South)
/// - `yaw = -90°`  -> `(+1, 0)` (climbs East)
/// - `yaw = +90°`  -> `(-1, 0)` (climbs West)
#[inline]
pub fn stair_uphill_dir(yaw_deg: f32) -> (isize, isize) {
    let rad = yaw_deg.to_radians();
    let dx = (-rad.sin()).round() as isize;
    let dy = (-rad.cos()).round() as isize;
    if dx == 0 && dy == 0 {
        (0, -1)
    } else if dx.abs() >= dy.abs() {
        (dx.signum(), 0)
    } else {
        (0, dy.signum())
    }
}

/// Canonical `yaw_deg` for a `scene_stone_stairs` climbing along cardinal vector `(dx, dy)`.
#[inline]
pub fn expected_stair_yaw(dx: isize, dy: isize) -> Option<f32> {
    match (dx, dy) {
        (0, -1) => Some(0.0),
        (0, 1) => Some(180.0),
        (1, 0) => Some(-90.0),
        (-1, 0) => Some(90.0),
        _ => None,
    }
}

/// Returns true if terrain `tid` is an architectural stone/marble/obsidian/jade/frost floor
/// that receives sculpted 3D terrace balustrades along un-staired drop edges.
#[inline]
pub fn is_architectural_terrace_tile(tid: u8) -> bool {
    matches!(tid, 1 | 3 | 4 | 5 | 8 | 12)
}

impl MapData {
    /// True when this map uses explicit `scene_stone_stairs` props to connect elevation tiers.
    /// (Preserves backward compatibility for synthetic unit-test maps that have zero stair props.)
    #[inline]
    pub fn has_stair_system(&self) -> bool {
        self.props.iter().any(|p| p.asset_id == "scene_stone_stairs")
    }

    /// Return the `scene_stone_stairs` prop anchored at grid cell `(x, y)`, if any.
    #[inline]
    pub fn stair_at(&self, x: usize, y: usize) -> Option<&MapProp> {
        self.props
            .iter()
            .find(|p| p.x == x && p.y == y && p.asset_id == "scene_stone_stairs")
    }

    /// True if stepping orthogonally between `(ax, ay)` and `(bx, by)` traverses a properly
    /// oriented `scene_stone_stairs` placed on the lower cell ascending into the higher cell.
    pub fn is_stair_transition(&self, ax: usize, ay: usize, bx: usize, by: usize) -> bool {
        if ax.abs_diff(bx) + ay.abs_diff(by) != 1 {
            return false;
        }
        let ea = self.elevation_at(ax, ay);
        let eb = self.elevation_at(bx, by);
        if ea.abs_diff(eb) != 1 {
            return false;
        }
        let ((lx, ly), (hx, hy)) = if ea < eb {
            ((ax, ay), (bx, by))
        } else {
            ((bx, by), (ax, ay))
        };
        let step = (hx as isize - lx as isize, hy as isize - ly as isize);
        self.props.iter().any(|p| {
            p.asset_id == "scene_stone_stairs"
                && p.x == lx
                && p.y == ly
                && stair_uphill_dir(p.yaw_deg) == step
        })
    }

    /// True if stepping orthogonally between `(ax, ay)` and `(bx, by)` would clip sideways
    /// through the solid cheek wall of a `scene_stone_stairs` (lateral entry perpendicular to
    /// the stair's ascent axis, unless both cells host parallel adjacent stairs).
    pub fn is_stair_cheek_blocked(&self, ax: usize, ay: usize, bx: usize, by: usize) -> bool {
        if ax.abs_diff(bx) + ay.abs_diff(by) != 1 {
            return false;
        }
        let step_dx = bx as isize - ax as isize;
        let step_dy = by as isize - ay as isize;
        let check_cell = |sx: usize, sy: usize, ox: usize, oy: usize| -> bool {
            let Some(st) = self.stair_at(sx, sy) else {
                return false;
            };
            let (udx, udy) = stair_uphill_dir(st.yaw_deg);
            // Parallel to stair ascent/descent is open; perpendicular hits cheek wall
            if (step_dx == udx && step_dy == udy) || (step_dx == -udx && step_dy == -udy) {
                return false;
            }
            // Allow moving laterally between two parallel side-by-side stairs (double-wide staircase)
            if let Some(other) = self.stair_at(ox, oy) {
                if stair_uphill_dir(other.yaw_deg) == (udx, udy) {
                    return false;
                }
            }
            true
        };
        check_cell(ax, ay, bx, by) || check_cell(bx, by, ax, ay)
    }

    /// True if either orthogonal endpoint is a bridge deck tile (`tile == 15`), allowing smooth
    /// bridge ramp transitions across `|Δelev| <= 1`.
    #[inline]
    pub fn is_bridge_transition(&self, ax: usize, ay: usize, bx: usize, by: usize) -> bool {
        if ax.abs_diff(bx) + ay.abs_diff(by) != 1 {
            return false;
        }
        terrain_spec(self.tile_at(ax, ay)).is_bridge || terrain_spec(self.tile_at(bx, by)).is_bridge
    }

    /// True if an explicit edge-mounted `scene_jade_railing` sits directly on the boundary between
    /// adjacent orthogonal cells `(ax, ay)` and `(bx, by)`.
    pub fn is_railing_blocked_edge(&self, ax: usize, ay: usize, bx: usize, by: usize) -> bool {
        if ax.abs_diff(bx) + ay.abs_diff(by) != 1 {
            return false;
        }
        let dx = (bx as isize - ax as isize) as f32;
        let dy = (by as isize - ay as isize) as f32;
        for p in &self.props {
            if p.asset_id != "scene_jade_railing" {
                continue;
            }
            if p.x == ax && p.y == ay && (p.offset_x * dx + p.offset_y * dy) > 0.15 {
                return true;
            }
            if p.x == bx && p.y == by && (p.offset_x * (-dx) + p.offset_y * (-dy)) > 0.15 {
                return true;
            }
        }
        false
    }

    /// Single-source-of-truth predicate for rendering 3D sculpted terrace balustrades along
    /// edge `(dx, dy)` of cell `(gx, gy)`.
    ///
    /// Matches physical collision rules 1-to-1: every architectural raised terrace drop edge
    /// without a stair or bridge receives a continuous balustrade and blocks crossing!
    pub fn is_terrace_railing_edge(&self, gx: usize, gy: usize, dx: isize, dy: isize) -> bool {
        if dx.abs() + dy.abs() != 1 || gx >= self.width || gy >= self.height {
            return false;
        }
        let elev = self.elevation_at(gx, gy);
        let tid = self.tile_at(gx, gy);
        if elev < 2 || !self.is_walkable(gx, gy) || !is_architectural_terrace_tile(tid) {
            return false;
        }
        let nx = gx as isize + dx;
        let ny = gy as isize + dy;
        if nx < 0 || ny < 0 || (nx as usize) >= self.width || (ny as usize) >= self.height {
            return false;
        }
        let (ux, uy) = (nx as usize, ny as usize);
        let ne = self.elevation_at(ux, uy);
        let ntid = self.tile_at(ux, uy);
        if ne >= elev || ntid == 7 || terrain_spec(ntid).is_bridge {
            return false;
        }
        if self.is_stair_transition(gx, gy, ux, uy) {
            return false;
        }
        // Do not place a balustrade if an explicit `scene_jade_railing` prop already occupies this edge
        if self.is_railing_blocked_edge(gx, gy, ux, uy) {
            return false;
        }
        true
    }

    /// Comprehensive map detail quality gate:
    /// verifies every staircase orientation/elevation/landing, bridge alignment, prop footprint
    /// walkability sync, and aquatic/lava placement hygiene.
    pub fn validate_map_details(&self) -> Vec<String> {
        let mut errs = Vec::new();

        // Protected markers (spawn/portal/war_gate) are intentionally exempt from blocking footprints
        let protected: HashSet<(usize, usize)> = self
            .markers
            .iter()
            .filter(|m| matches!(m.kind.as_str(), "spawn" | "portal" | "war_gate"))
            .map(|m| (m.x, m.y))
            .collect();

        // 1. Every `scene_stone_stairs` must sit on walkable lower cell climbing to elev+1 landing
        for p in &self.props {
            if p.asset_id != "scene_stone_stairs" {
                continue;
            }
            if !self.is_walkable(p.x, p.y) {
                errs.push(format!("Stair at ({},{}) is not walkable", p.x, p.y));
                continue;
            }
            let (udx, udy) = stair_uphill_dir(p.yaw_deg);
            let ux = p.x as isize + udx;
            let uy = p.y as isize + udy;
            if ux < 0 || uy < 0 || (ux as usize) >= self.width || (uy as usize) >= self.height {
                errs.push(format!("Stair at ({},{}) points out of bounds", p.x, p.y));
                continue;
            }
            let (tx, ty) = (ux as usize, uy as usize);
            let e_lo = self.elevation_at(p.x, p.y);
            let e_hi = self.elevation_at(tx, ty);
            if e_hi != e_lo + 1 {
                errs.push(format!(
                    "Stair at ({},{}) yaw={} climbs to ({},{}) with elev {}->{} (expected +1)",
                    p.x, p.y, p.yaw_deg, tx, ty, e_lo, e_hi
                ));
            }
            if !self.is_walkable(tx, ty) {
                errs.push(format!(
                    "Stair at ({},{}) upper landing ({},{}) is blocked",
                    p.x, p.y, tx, ty
                ));
            }
            // Foot approach cell (-uphill) should be walkable or another stair/bridge
            let fx = p.x as isize - udx;
            let fy = p.y as isize - udy;
            if fx >= 0 && fy >= 0 && (fx as usize) < self.width && (fy as usize) < self.height {
                let (bfx, bfy) = (fx as usize, fy as usize);
                if !self.is_walkable(bfx, bfy) {
                    errs.push(format!(
                        "Stair at ({},{}) foot entry ({},{}) is blocked",
                        p.x, p.y, bfx, bfy
                    ));
                }
            }
        }

        // 2. Every blocking prop footprint must be marked unwalkable (except protected markers)
        for p in &self.props {
            if !p.blocks {
                continue;
            }
            for (cx, cy) in p.footprint_cells(self.width, self.height) {
                if !protected.contains(&(cx, cy)) && self.is_walkable(cx, cy) {
                    errs.push(format!(
                        "Blocking prop '{}' ({}) at ({},{}) leaves cell ({},{}) walkable",
                        p.label, p.asset_id, p.x, p.y, cx, cy
                    ));
                }
            }
        }

        // 3. Bridge orientation hygiene: bridge deck axis must match walkable crossing axis
        for p in &self.props {
            if !matches!(
                p.asset_id.as_str(),
                "scene_stone_bridge" | "scene_wood_bridge" | "scene_starlight_bridge"
            ) {
                continue;
            }
            let yaw_mod = p.yaw_deg.rem_euclid(180.0);
            let spans_ew = yaw_mod < 45.0 || yaw_mod > 135.0;
            let scan = |dx: isize, dy: isize| -> (bool, bool) {
                for d in 1..=5isize {
                    let nx = p.x as isize + dx * d;
                    let ny = p.y as isize + dy * d;
                    if nx < 0 || ny < 0 || (nx as usize) >= self.width || (ny as usize) >= self.height {
                        return (false, false);
                    }
                    let (ux, uy) = (nx as usize, ny as usize);
                    let t = self.tile_at(ux, uy);
                    if matches!(t, 0 | 6 | 13 | 14) {
                        return (true, false);
                    }
                    if t != 15 && self.is_walkable(ux, uy) {
                        return (false, true);
                    }
                }
                (false, false)
            };
            let (e_liq, e_land) = scan(1, 0);
            let (w_liq, w_land) = scan(-1, 0);
            let (n_liq, n_land) = scan(0, -1);
            let (s_liq, s_land) = scan(0, 1);
            if n_land && s_land && (e_liq || w_liq) && !n_liq && !s_liq && spans_ew {
                errs.push(format!(
                    "Bridge '{}' at ({},{}) spans E-W (yaw={}) across a N-S crossing",
                    p.label, p.x, p.y, p.yaw_deg
                ));
            } else if e_land && w_land && (n_liq || s_liq) && !e_liq && !w_liq && !spans_ew {
                errs.push(format!(
                    "Bridge '{}' at ({},{}) spans N-S (yaw={}) across an E-W crossing",
                    p.label, p.x, p.y, p.yaw_deg
                ));
            }
        }

        // 4. Non-aquatic props must not be placed inside deep water (6), lava (14), or void (0)
        for p in &self.props {
            let tid = self.tile_at(p.x, p.y);
            if matches!(tid, 0 | 6 | 14) && !is_water_or_lava_compatible_prop(&p.asset_id) {
                errs.push(format!(
                    "Land prop '{}' ({}) placed in deep water/lava tile {} at ({},{})",
                    p.label, p.asset_id, tid, p.x, p.y
                ));
            }
        }

        // 5. Every map marker (spawn/portal/gather/npc/boss/war_gate) must sit on a walkable cell
        for mk in &self.markers {
            if !self.is_walkable(mk.x, mk.y) {
                errs.push(format!(
                    "Marker '{}' ({}) at ({},{}) sits on blocked cell",
                    mk.label, mk.kind, mk.x, mk.y
                ));
            }
        }

        errs
    }
}

#[inline]
fn is_water_or_lava_compatible_prop(asset_id: &str) -> bool {
    matches!(
        asset_id,
        "scene_lotus_pond"
            | "scene_stone_bridge"
            | "scene_wood_bridge"
            | "scene_starlight_bridge"
            | "scene_longgong_coral"
            | "scene_waterfall_cliff"
            | "scene_rock_mountain"
            | "scene_rock_cluster"
            | "scene_volcanic_vent"
            | "scene_huoshan_lava_altar"
            | "scene_crystal_cluster"
    )
}
