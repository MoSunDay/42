//! Pure-functional water distance field, bathymetry, shoreline normals,
//! and Marching Squares + Chaikin smooth shoreline contour extraction.

use std::collections::VecDeque;

use xianforge_core::MapData;

use crate::scene_layout::TILE_WORLD_SIZE;

/// Precomputed per-tile water distance field, smoothed iso-density, bathymetry, and shore normals.
pub struct WaterField {
    pub width: usize,
    pub height: usize,
    pub smooth_density: Vec<f32>,
    pub land_dist_to_water: Vec<f32>,
    pub water_dist_to_land: Vec<f32>,
}

/// Smoothed Marching Squares shoreline polyline in world XZ coordinates.
#[derive(Debug, Clone)]
pub struct ShorePolyline {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
}

#[inline]
pub fn is_water_tile(tid: u8) -> bool {
    tid == 6 || tid == 13
}

impl WaterField {
    #[inline]
    fn idx(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    pub fn density_clamped(&self, x: isize, y: isize) -> f32 {
        let cx = x.clamp(0, self.width as isize - 1) as usize;
        let cy = y.clamp(0, self.height as isize - 1) as usize;
        self.smooth_density[self.idx(cx, cy)]
    }

    /// Smooth proximity to nearest water shoreline (`1.0` at bank edge, `0.0` >= 2.25 tiles inland).
    pub fn land_shore_proximity(&self, x: isize, y: isize) -> f32 {
        let cx = x.clamp(0, self.width as isize - 1) as usize;
        let cy = y.clamp(0, self.height as isize - 1) as usize;
        let d = self.land_dist_to_water[self.idx(cx, cy)];
        (1.0 - (d / 2.25)).clamp(0.0, 1.0)
    }

    /// Smooth bathymetric depth (`0.0` shallow shelf at shore, `1.0` deep open basin >= 3 tiles in).
    pub fn water_depth_at(&self, x: isize, y: isize) -> f32 {
        let cx = x.clamp(0, self.width as isize - 1) as usize;
        let cy = y.clamp(0, self.height as isize - 1) as usize;
        let d = self.water_dist_to_land[self.idx(cx, cy)];
        ((d - 0.35) / 2.65).clamp(0.0, 1.0)
    }

    /// Smooth shoreline normal pointing from water toward nearest land bank (unit 2D XZ vector).
    pub fn shore_normal_at(&self, x: isize, y: isize) -> [f32; 2] {
        let gx = self.density_clamped(x - 1, y) - self.density_clamped(x + 1, y);
        let gz = self.density_clamped(x, y - 1) - self.density_clamped(x, y + 1);
        let len = (gx * gx + gz * gz).sqrt();
        if len > 1e-4 { [gx / len, gz / len] } else { [0.0, 1.0] }
    }
}

/// Pure function: compute BFS land/water chamfer distance fields and 3x3 Gaussian water density.
pub fn build_water_distance_field(map: &MapData) -> WaterField {
    let w = map.width.max(1);
    let h = map.height.max(1);
    let n = w * h;
    let mut raw = vec![0.0f32; n];
    let mut land_d = vec![99.0f32; n];
    let mut water_d = vec![99.0f32; n];
    let mut q_land = VecDeque::new();
    let mut q_water = VecDeque::new();

    for y in 0..h {
        for x in 0..w {
            let tid = map.tile_at(x, y);
            let i = y * w + x;
            if is_water_tile(tid) {
                raw[i] = 1.0;
                land_d[i] = 0.0;
                q_land.push_back((x, y));
            } else if tid != 0 {
                water_d[i] = 0.0;
                q_water.push_back((x, y));
            }
        }
    }

    let propagate = |dist: &mut [f32], q: &mut VecDeque<(usize, usize)>| {
        const DIRS: [(isize, isize, f32); 8] = [
            (-1, 0, 1.0), (1, 0, 1.0), (0, -1, 1.0), (0, 1, 1.0),
            (-1, -1, 1.414), (1, -1, 1.414), (-1, 1, 1.414), (1, 1, 1.414),
        ];
        while let Some((x, y)) = q.pop_front() {
            let cur = dist[y * w + x];
            if cur > 4.5 { continue; }
            for (dx, dy, step) in DIRS {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let ni = ny as usize * w + nx as usize;
                    let nd = cur + step;
                    if nd + 1e-3 < dist[ni] {
                        dist[ni] = nd;
                        q.push_back((nx as usize, ny as usize));
                    }
                }
            }
        }
    };
    propagate(&mut land_d, &mut q_land);
    propagate(&mut water_d, &mut q_water);

    let mut smooth = vec![0.0f32; n];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0f32;
            let mut wt = 0.0f32;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    let nx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                    let ny = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                    let k = match (dx.abs(), dy.abs()) { (0, 0) => 4.0, (1, 0) | (0, 1) => 2.0, _ => 1.0 };
                    acc += raw[ny * w + nx] * k;
                    wt += k;
                }
            }
            smooth[y * w + x] = acc / wt;
        }
    }

    WaterField { width: w, height: h, smooth_density: smooth, land_dist_to_water: land_d, water_dist_to_land: water_d }
}

#[inline]
fn interp_iso(p0: [f32; 2], p1: [f32; 2], v0: f32, v1: f32, iso: f32) -> [f32; 2] {
    let t = ((iso - v0) / (v1 - v0 + 1e-6)).clamp(0.08, 0.92);
    [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t]
}

fn chaikin_smooth(pts: &[[f32; 2]], closed: bool) -> Vec<[f32; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 2);
    let n = pts.len();
    if closed {
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            out.push([a[0] * 0.75 + b[0] * 0.25, a[1] * 0.75 + b[1] * 0.25]);
            out.push([a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75]);
        }
    } else {
        out.push(pts[0]);
        for i in 0..(n - 1) {
            let a = pts[i];
            let b = pts[i + 1];
            out.push([a[0] * 0.75 + b[0] * 0.25, a[1] * 0.75 + b[1] * 0.25]);
            out.push([a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75]);
        }
        out.push(pts[n - 1]);
    }
    out
}

/// Pure function: run Marching Squares at iso = 0.48 on `WaterField` (skipping wooden bridges)
/// and chain + Chaikin-smooth into organic shoreline contours with zero 90° staircases.
pub fn extract_smooth_shore_contours(map: &MapData, field: &WaterField) -> Vec<ShorePolyline> {
    let s = TILE_WORLD_SIZE;
    let iso = 0.48f32;
    let mut segs: Vec<([f32; 2], [f32; 2])> = Vec::new();

    for y in 0..field.height.saturating_sub(1) {
        for x in 0..field.width.saturating_sub(1) {
            let has_bridge = map.tile_at(x, y) == 15
                || map.tile_at(x + 1, y) == 15
                || map.tile_at(x, y + 1) == 15
                || map.tile_at(x + 1, y + 1) == 15;
            if has_bridge { continue; }

            let v0 = field.smooth_density[y * field.width + x];
            let v1 = field.smooth_density[y * field.width + (x + 1)];
            let v2 = field.smooth_density[(y + 1) * field.width + (x + 1)];
            let v3 = field.smooth_density[(y + 1) * field.width + x];
            let mask = ((v0 >= iso) as u8)
                | (((v1 >= iso) as u8) << 1)
                | (((v2 >= iso) as u8) << 2)
                | (((v3 >= iso) as u8) << 3);
            if mask == 0 || mask == 15 { continue; }

            let p0 = [x as f32 * s, y as f32 * s];
            let p1 = [(x + 1) as f32 * s, y as f32 * s];
            let p2 = [(x + 1) as f32 * s, (y + 1) as f32 * s];
            let p3 = [x as f32 * s, (y + 1) as f32 * s];
            let e_top = interp_iso(p0, p1, v0, v1, iso);
            let e_right = interp_iso(p1, p2, v1, v2, iso);
            let e_bot = interp_iso(p3, p2, v3, v2, iso);
            let e_left = interp_iso(p0, p3, v0, v3, iso);

            match mask {
                1 => segs.push((e_left, e_top)),
                2 => segs.push((e_top, e_right)),
                3 => segs.push((e_left, e_right)),
                4 => segs.push((e_right, e_bot)),
                5 => { segs.push((e_left, e_bot)); segs.push((e_top, e_right)); }
                6 => segs.push((e_top, e_bot)),
                7 => segs.push((e_left, e_bot)),
                8 => segs.push((e_bot, e_left)),
                9 => segs.push((e_bot, e_top)),
                10 => { segs.push((e_top, e_left)); segs.push((e_bot, e_right)); }
                11 => segs.push((e_bot, e_right)),
                12 => segs.push((e_right, e_left)),
                13 => segs.push((e_right, e_top)),
                14 => segs.push((e_top, e_left)),
                _ => {}
            }
        }
    }

    let mut used = vec![false; segs.len()];
    let mut contours = Vec::new();
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05;

    for start in 0..segs.len() {
        if used[start] { continue; }
        used[start] = true;
        let mut pts = vec![segs[start].0, segs[start].1];
        loop {
            let tail = *pts.last().unwrap();
            if let Some(j) = (0..segs.len()).find(|&k| !used[k] && near(segs[k].0, tail)) {
                used[j] = true;
                pts.push(segs[j].1);
            } else { break; }
        }
        loop {
            let head = pts[0];
            if let Some(j) = (0..segs.len()).find(|&k| !used[k] && near(segs[k].1, head)) {
                used[j] = true;
                pts.insert(0, segs[j].0);
            } else { break; }
        }
        let closed = pts.len() >= 3 && near(pts[0], *pts.last().unwrap());
        if closed { pts.pop(); }
        let smoothed = chaikin_smooth(&pts, closed);
        if smoothed.len() >= 2 {
            contours.push(ShorePolyline { points: smoothed, closed });
        }
    }
    contours
}
