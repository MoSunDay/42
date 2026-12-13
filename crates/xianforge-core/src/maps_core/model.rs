//! Map v2 domain types (decals, regions, props, markers, `MapData`, `MapConnectivity`) & grid queries.

use std::collections::HashSet;

use crate::core::data::Value;

use super::atmosphere::MapAtmosphere;
use super::terrain::terrain_spec;

#[derive(Debug, Clone)]
pub struct MapDecal {
    pub x: f32,
    pub y: f32,
    /// `"bagua_plaza" | "petal_carpet" | "lotus_ring" | "rune_circle" | "moss_patch" | "snow_drift" | "lava_crack" | "stepping_stones" | "guild_crest"`
    pub kind: String,
    pub radius: f32,
    pub yaw_deg: f32,
    pub color: String,
    pub alpha: f32,
}

#[derive(Debug, Clone)]
pub struct MapRegion {
    pub name: String,
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    /// `"plaza" | "market" | "forge" | "scenic" | "shrine" | "gate" | "pvp_choke" | "capture" | "camp"`
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct MapProp {
    pub x: usize,
    pub y: usize,
    pub asset_id: String,
    pub blocks: bool,
    pub scale: f32,
    pub label: String,
    // v2 fields
    pub yaw_deg: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub elevation_offset: f32,
    pub footprint: [u8; 2],
    pub tint: String,
    /// `"ground" | "structure" | "canopy" | "fx"`
    pub layer: String,
}

impl MapProp {
    pub fn simple(x: usize, y: usize, asset_id: impl Into<String>, blocks: bool, scale: f32, label: impl Into<String>) -> Self {
        Self {
            x,
            y,
            asset_id: asset_id.into(),
            blocks,
            scale,
            label: label.into(),
            yaw_deg: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            elevation_offset: 0.0,
            footprint: [1, 1],
            tint: String::new(),
            layer: "structure".into(),
        }
    }

    /// Footprint cells occupied by this prop centered around `(self.x, self.y)`.
    pub fn footprint_cells(&self, width: usize, height: usize) -> Vec<(usize, usize)> {
        let fw = self.footprint[0].max(1) as isize;
        let fh = self.footprint[1].max(1) as isize;
        let x0 = self.x as isize - (fw - 1) / 2;
        let y0 = self.y as isize - (fh - 1) / 2;
        let mut out = Vec::with_capacity((fw * fh) as usize);
        for dy in 0..fh {
            for dx in 0..fw {
                let cx = x0 + dx;
                let cy = y0 + dy;
                if cx >= 0 && cy >= 0 && (cx as usize) < width && (cy as usize) < height {
                    out.push((cx as usize, cy as usize));
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct MapMarker {
    pub x: usize,
    pub y: usize,
    /// `"spawn" | "portal" | "npc" | "boss" | "guild_flag" | "gather" | "war_gate"`
    pub kind: String,
    pub label: String,
    pub target_map: String,
    // v2 fields
    pub target_x: Option<usize>,
    pub target_y: Option<usize>,
    pub npc_role: String,
    pub radius: u8,
}

impl MapMarker {
    pub fn simple(x: usize, y: usize, kind: impl Into<String>, label: impl Into<String>, target_map: impl Into<String>) -> Self {
        Self {
            x,
            y,
            kind: kind.into(),
            label: label.into(),
            target_map: target_map.into(),
            target_x: None,
            target_y: None,
            npc_role: String::new(),
            radius: 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MapData {
    pub schema_version: u8,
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
    pub elevation: Vec<Vec<u8>>, // 0 = water/chasm bed, 1 = base ground, 2..=5 = terraced heights
    pub walkable: Vec<Vec<u8>>,  // 0 = blocked, 1 = walkable
    pub atmosphere: MapAtmosphere,
    pub decals: Vec<MapDecal>,
    pub regions: Vec<MapRegion>,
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
    pub unreachable_markers: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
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
        m.insert("unreachable_markers", Value::Seq(self.unreachable_markers.iter().cloned().map(Value::Str).collect()));
        m.insert("errors", Value::Seq(self.errors.iter().cloned().map(Value::Str).collect()));
        m.insert("warnings", Value::Seq(self.warnings.iter().cloned().map(Value::Str).collect()));
        m
    }
}

/// Convert discrete elevation level `0..=5` into 3D world Y height (in meters/units).
#[inline]
pub fn elevation_level_to_world_y(level: u8) -> f32 {
    match level {
        0 => -0.34,
        1 => 0.0,
        2 => 0.42,
        3 => 0.84,
        4 => 1.26,
        _ => 1.68,
    }
}

impl MapData {
    #[inline]
    pub fn is_walkable(&self, x: usize, y: usize) -> bool {
        y < self.height && x < self.width && self.walkable[y][x] != 0
    }

    #[inline]
    pub fn tile_at(&self, x: usize, y: usize) -> u8 {
        if y < self.height && x < self.width {
            self.tiles[y][x]
        } else {
            0
        }
    }

    #[inline]
    pub fn elevation_at(&self, x: usize, y: usize) -> u8 {
        if y < self.height && x < self.width {
            self.elevation[y][x]
        } else {
            0
        }
    }

    /// World-space surface height at integer grid cell `(x, y)` (bridges gently arch above water/lava).
    pub fn surface_height_at_cell(&self, x: usize, y: usize) -> f32 {
        let tid = self.tile_at(x, y);
        let elev = self.elevation_at(x, y);
        let base = elevation_level_to_world_y(elev);
        let ts = terrain_spec(tid);
        if ts.is_bridge {
            base.max(0.14)
        } else if tid == 13 {
            // Shallow stream slightly recessed
            base - 0.08
        } else {
            base
        }
    }

    /// Smooth surface height for continuous locomotion & prop grounding:
    /// - Inside a `scene_stone_stairs` cell connecting `low -> low+1`, smoothly ramps along the
    ///   stair's exact uphill axis so character feet ascend/descend flush on the stone treads.
    /// - On flat terrace cells, never bleeds height prematurely across vertical cliff drops (`ea != eb`),
    ///   eliminating ankle-sinking near railings and terrace rims.
    pub fn sample_surface_height(&self, gx: f32, gy: f32) -> f32 {
        if self.width == 0 || self.height == 0 {
            return 0.0;
        }
        let max_x = (self.width - 1) as f32;
        let max_y = (self.height - 1) as f32;
        let fx = gx.clamp(0.0, max_x);
        let fy = gy.clamp(0.0, max_y);
        let cx = fx.round().clamp(0.0, max_x) as usize;
        let cy = fy.round().clamp(0.0, max_y) as usize;

        if let Some(st) = self.stair_at(cx, cy) {
            let (udx, udy) = super::stairs::stair_uphill_dir(st.yaw_deg);
            let ux = cx as isize + udx;
            let uy = cy as isize + udy;
            if ux >= 0 && uy >= 0 && (ux as usize) < self.width && (uy as usize) < self.height {
                let e_lo = self.elevation_at(cx, cy);
                let e_hi = self.elevation_at(ux as usize, uy as usize);
                if e_hi == e_lo + 1 {
                    let h_lo = self.surface_height_at_cell(cx, cy);
                    let h_hi = self.surface_height_at_cell(ux as usize, uy as usize);
                    let proj = (fx - cx as f32) * (udx as f32) + (fy - cy as f32) * (udy as f32);
                    let t = (proj + 0.5).clamp(0.0, 1.0);
                    return h_lo + (h_hi - h_lo) * t;
                }
            }
        }

        let center_elev = self.elevation_at(cx, cy);
        let center_h = self.surface_height_at_cell(cx, cy);
        let center_bridge = terrain_spec(self.tile_at(cx, cy)).is_bridge;

        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let sample_or_clamp = |qx: usize, qy: usize| -> f32 {
            let qe = self.elevation_at(qx, qy);
            let q_bridge = terrain_spec(self.tile_at(qx, qy)).is_bridge;
            if qe == center_elev || (center_bridge && qe.abs_diff(center_elev) <= 1) || (q_bridge && qe.abs_diff(center_elev) <= 1) {
                self.surface_height_at_cell(qx, qy)
            } else {
                center_h
            }
        };

        let h00 = sample_or_clamp(x0, y0);
        let h10 = sample_or_clamp(x1, y0);
        let h01 = sample_or_clamp(x0, y1);
        let h11 = sample_or_clamp(x1, y1);
        let hx0 = h00 + (h10 - h00) * tx;
        let hx1 = h01 + (h11 - h01) * tx;
        hx0 + (hx1 - hx0) * ty
    }

    /// Return the named district/region containing `(x, y)` (smallest area wins on overlap).
    pub fn region_at(&self, x: usize, y: usize) -> Option<&MapRegion> {
        self.regions
            .iter()
            .filter(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .min_by_key(|r| r.w * r.h)
    }

    /// Return the first valid walkable spawn coordinate, or fall back to center/first walkable cell.
    pub fn primary_spawn(&self) -> (usize, usize) {
        if let Some(sp) = self
            .markers
            .iter()
            .find(|m| m.kind == "spawn" && self.is_walkable(m.x, m.y))
        {
            return (sp.x, sp.y);
        }
        if let Some(p) = self.nearest_walkable(self.width / 2, self.height / 2) {
            return p;
        }
        (1.min(self.width.saturating_sub(1)), 1.min(self.height.saturating_sub(1)))
    }

    /// Find the closest walkable tile to `(gx, gy)` using an expanding ring BFS.
    pub fn nearest_walkable(&self, gx: usize, gy: usize) -> Option<(usize, usize)> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let cx = gx.min(self.width - 1);
        let cy = gy.min(self.height - 1);
        if self.is_walkable(cx, cy) {
            return Some((cx, cy));
        }
        let max_r = self.width.max(self.height);
        let mut best: Option<((usize, usize), usize)> = None;
        for r in 1..=max_r {
            let x0 = cx.saturating_sub(r);
            let x1 = (cx + r).min(self.width - 1);
            let y0 = cy.saturating_sub(r);
            let y1 = (cy + r).min(self.height - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if x != x0 && x != x1 && y != y0 && y != y1 {
                        continue;
                    }
                    if self.is_walkable(x, y) {
                        let d2 = x.abs_diff(cx).pow(2) + y.abs_diff(cy).pow(2);
                        if best.is_none_or(|(_, bd)| d2 < bd) {
                            best = Some(((x, y), d2));
                        }
                    }
                }
            }
            if let Some((pt, _)) = best {
                return Some(pt);
            }
        }
        None
    }

    /// True if an actor can step directly from `(ax, ay)` to adjacent `(bx, by)`:
    /// - both cells walkable
    /// - elevation delta `<= 1` (sheer >=2 cliffs can never be scaled)
    /// - explicit rim railings & stair cheek walls block perpendicular crossing
    /// - on maps with `scene_stone_stairs`, stepping between different elevations REQUIRES
    ///   an aligned stone staircase (or bridge ramp) — players CANNOT bypass railings/stairs!
    /// - diagonal moves require uniform elevation & all 4 orthogonal intermediate hops to pass
    ///   (zero corner-cutting around walls, railings, or stair cheek walls!)
    pub fn can_step_between(&self, ax: usize, ay: usize, bx: usize, by: usize) -> bool {
        if !self.is_walkable(ax, ay) || !self.is_walkable(bx, by) {
            return false;
        }
        let dx = bx.abs_diff(ax);
        let dy = by.abs_diff(ay);
        if dx > 1 || dy > 1 || (dx == 0 && dy == 0) {
            return false;
        }
        let ea = self.elevation_at(ax, ay);
        let eb = self.elevation_at(bx, by);
        if ea.abs_diff(eb) > 1 {
            return false;
        }
        if dx == 1 && dy == 1 {
            // Never jump diagonally across an elevation change or cut corners past railings/walls
            if ea != eb {
                return false;
            }
            return self.can_step_between(ax, ay, bx, ay)
                && self.can_step_between(bx, ay, bx, by)
                && self.can_step_between(ax, ay, ax, by)
                && self.can_step_between(ax, by, bx, by);
        }
        // Orthogonal single step: enforce edge railings, stair cheek walls, and stair-gated elevation!
        if self.is_railing_blocked_edge(ax, ay, bx, by) {
            return false;
        }
        if self.is_stair_cheek_blocked(ax, ay, bx, by) {
            return false;
        }
        if ea != eb && self.has_stair_system()
            && !self.is_stair_transition(ax, ay, bx, by)
                && !self.is_bridge_transition(ax, ay, bx, by)
            {
                return false;
            }
        true
    }

    /// Re-apply blocking prop multi-cell footprints onto `walkable` without blocking spawn/portal markers.
    pub fn sync_prop_footprints(&mut self) {
        let protected: HashSet<(usize, usize)> = self
            .markers
            .iter()
            .filter(|m| matches!(m.kind.as_str(), "spawn" | "portal" | "war_gate"))
            .map(|m| (m.x, m.y))
            .collect();
        for p in &self.props {
            if !p.blocks {
                continue;
            }
            for (cx, cy) in p.footprint_cells(self.width, self.height) {
                if !protected.contains(&(cx, cy)) {
                    self.walkable[cy][cx] = 0;
                }
            }
        }
    }
}
