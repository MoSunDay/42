//! Seamless Guofeng architectural, textile, mineral & botanical procedural pattern generators.
//! Every generator evaluates purely on `[0, 1)^2` periodic space and returns a `[0, 1]` height/mask field.

use std::f32::consts::{PI, TAU};

use super::noise::{
    hash_f32, tileable_domain_warp, tileable_fbm, tileable_perlin, tileable_value_noise,
    tileable_worley, WorleyMode,
};

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn eval_grid(w: u32, h: u32, f: impl Fn(f32, f32) -> f32) -> Vec<f32> {
    let fw = w.max(1) as f32;
    let fh = h.max(1) as f32;
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        let v = y as f32 / fh;
        for x in 0..w {
            let u = x as f32 / fw;
            out.push(f(u, v).clamp(0.0, 1.0));
        }
    }
    out
}

/// 1. Overlapping glazed Chinese barrel roof tiles (`青瓦叠鳞 / 琉璃筒瓦`).
pub fn pattern_roof_tiles(w: u32, h: u32, cols: u32, rows: u32, seed: u32) -> Vec<f32> {
    let c = cols.max(2);
    let r = rows.max(2);
    eval_grid(w, h, |u, v| {
        let gx = u * c as f32;
        let gy = v * r as f32;
        let row = gy.floor() as u32 % r;
        let stagger = if row % 2 == 1 { 0.5 } else { 0.0 };
        let sx = (gx + stagger).rem_euclid(c as f32);
        let col = sx.floor() as u32 % c;
        let fx = sx.fract();
        let fy = gy.fract();

        // Concave pan channel + convex barrel rib along tile edges
        let rib = (fx * PI).sin();
        let barrel = 1.0 - (rib * rib) * 0.52;
        // Overlapping downward drip-lip ridge at bottom of each course
        let lip = smoothstep(0.0, 0.14, fy) * (1.0 - smoothstep(0.84, 0.99, fy) * 0.58);
        let overlap_shadow = smoothstep(0.0, 0.18, fy);
        let tile_jitter = (hash_f32(col, row, seed) - 0.5) * 0.12;
        let glaze_micro = (tileable_perlin(u, v, c * 2, r * 2, seed + 19) - 0.5) * 0.08;
        (barrel * (0.58 + 0.42 * overlap_shadow) * lip + tile_jitter + glaze_micro).clamp(0.0, 1.0)
    })
}

/// 2. Carved running-bond flagstones (`青石砖砌 / 汉白玉御道`) with subtle mortar wobble & edge bevel.
pub fn pattern_flagstone(
    w: u32,
    h: u32,
    cols: u32,
    rows: u32,
    mortar_w: f32,
    seed: u32,
) -> Vec<f32> {
    let c = cols.max(2);
    let r = rows.max(2);
    let mw = mortar_w.clamp(0.015, 0.18);
    eval_grid(w, h, |u, v| {
        let wob_x = (tileable_perlin(u, v, c, r, seed + 7) - 0.5) * 0.025;
        let wob_y = (tileable_perlin(u, v, c, r, seed + 29) - 0.5) * 0.025;
        let uu = (u + wob_x).rem_euclid(1.0);
        let vv = (v + wob_y).rem_euclid(1.0);

        let gy = vv * r as f32;
        let row = gy.floor() as u32 % r;
        let stagger = if row % 2 == 1 { 0.5 } else { 0.0 };
        let sx = (uu * c as f32 + stagger).rem_euclid(c as f32);
        let col = sx.floor() as u32 % c;
        let fx = sx.fract();
        let fy = gy.fract();

        let dx = fx.min(1.0 - fx);
        let dy = fy.min(1.0 - fy);
        let edge = dx.min(dy);
        let bevel = smoothstep(mw * 0.45, mw * 1.9, edge);
        let block_var = 0.84 + (hash_f32(col, row, seed) - 0.5) * 0.20;
        let stone_grain = (tileable_fbm(u, v, c * 2, r * 2, 3, 0.5, seed + 53, false) - 0.5) * 0.14;
        (bevel * block_var + stone_grain * bevel).clamp(0.0, 1.0)
    })
}

/// 3. Traditional Chinese Hui-wen / cloud-thunder meander fretwork (`云雷回纹`).
pub fn pattern_cloud_fret(w: u32, h: u32, repeat_x: u32, repeat_y: u32, line_w: f32) -> Vec<f32> {
    let rx = repeat_x.max(1);
    let ry = repeat_y.max(1);
    let lw = line_w.clamp(0.03, 0.18);
    eval_grid(w, h, |u, v| {
        let fx = (u * rx as f32).fract();
        let fy = (v * ry as f32).fract();
        // Mirror into quadrant to form nested interlocking square-spiral meander
        let px = (fx - 0.5).abs() * 2.0; // 0..1
        let py = (fy - 0.5).abs() * 2.0; // 0..1
        let ring_outer = (px.max(py) - 0.86).abs();
        let ring_mid = (px.max(py) - 0.54).abs();
        let ring_inner = (px.max(py) - 0.22).abs();
        // Deliberate spiral openings along alternating quadrants
        let open_outer = px < 0.16 && fy > 0.5;
        let open_mid = py < 0.16 && fx < 0.5;
        let d_outer = if open_outer { 1.0 } else { ring_outer };
        let d_mid = if open_mid { 1.0 } else { ring_mid };
        let bridge = ((px - 0.70).abs().max((py - 0.12).abs())).min((py - 0.38).abs().max((px - 0.12).abs()));
        let d = d_outer.min(d_mid).min(ring_inner).min(bridge);
        let stroke = 1.0 - smoothstep(lw * 0.5, lw * 1.15, d);
        let subtle_ground = 0.22 + 0.08 * ((fx * TAU).cos() * (fy * TAU).cos());
        (subtle_ground + stroke * 0.74).clamp(0.0, 1.0)
    })
}

/// 4. Shu Brocade silk damask diamond lattice with micro-weave (`蜀锦菱花暗纹`).
pub fn pattern_brocade_silk(
    w: u32,
    h: u32,
    repeat: u32,
    weave_freq: u32,
    seed: u32,
) -> Vec<f32> {
    let rep = repeat.max(2);
    let wf = weave_freq.max(8);
    eval_grid(w, h, |u, v| {
        let a = (u + v) * rep as f32;
        let b = (u - v) * rep as f32;
        let fa = a.fract() - 0.5;
        let fb = b.fract() - 0.5;
        let diamond_dist = (fa.abs() + fb.abs()) * 2.0; // 0 at center, 1 at diamond rim
        let rim = 1.0 - smoothstep(0.04, 0.14, (diamond_dist - 0.82).abs());
        // 4-petal lotus medallion at center of each brocade diamond
        let r = (fa * fa + fb * fb).sqrt();
        let ang = fb.atan2(fa);
        let petal_r = 0.22 + 0.09 * (ang * 4.0).cos();
        let flower = 1.0 - smoothstep(petal_r - 0.04, petal_r + 0.04, r);
        let core = 1.0 - smoothstep(0.05, 0.09, r);

        // Anisotropic warp/weft silk thread sheen
        let thread_u = (u * TAU * wf as f32).sin() * 0.5 + 0.5;
        let thread_v = (v * TAU * wf as f32).sin() * 0.5 + 0.5;
        let weave = thread_u * 0.55 + thread_v * 0.45;
        let sheen = tileable_perlin(u, v, rep, rep, seed + 3);

        let motif = (rim * 0.72).max(flower * 0.85).max(core);
        (0.30 + weave * 0.18 + sheen * 0.08 + motif * 0.44).clamp(0.0, 1.0)
    })
}

/// 5. Handmade Xuan paper & woven linen bast fibers (`宣纸麻布纤维`).
pub fn pattern_xuan_paper(w: u32, h: u32, density: u32, seed: u32) -> Vec<f32> {
    let d = density.max(4);
    eval_grid(w, h, |u, v| {
        let pulp = tileable_fbm(u, v, d, d, 4, 0.55, seed, false);
        let fiber_h = tileable_perlin(u, v, d * 2, d * 8, seed + 41);
        let fiber_v = tileable_perlin(u, v, d * 8, d * 2, seed + 83);
        let strand = ((fiber_h - 0.5).abs().min((fiber_v - 0.5).abs()) * 2.0).clamp(0.0, 1.0);
        let bast = 1.0 - smoothstep(0.02, 0.14, strand);
        let speck = smoothstep(0.86, 0.96, tileable_value_noise(u, v, d * 6, d * 6, seed + 131));
        (0.42 + pulp * 0.34 + bast * 0.18 - speck * 0.12).clamp(0.0, 1.0)
    })
}

/// 6. Lacquered wood planks & organic growth rings (`朱漆雕木 / 桃木年轮`).
pub fn pattern_wood_grain(w: u32, h: u32, planks: u32, rings: f32, seed: u32) -> Vec<f32> {
    let p = planks.max(1);
    let rg = rings.clamp(2.0, 24.0);
    eval_grid(w, h, |u, v| {
        let gx = u * p as f32;
        let plank_id = gx.floor() as u32 % p;
        let fx = gx.fract();
        let seam = smoothstep(0.015, 0.05, fx.min(1.0 - fx));
        let p_off = hash_f32(plank_id, 0, seed) * 0.45;

        let warp = tileable_fbm(u + p_off, v, p * 2, 3, 3, 0.52, seed + 17, false);
        let ring_val = ((u * p as f32 + warp * 1.45 + p_off) * rg * PI).sin() * 0.5 + 0.5;
        let pore = tileable_perlin(u, v, p * 8, 4, seed + 61);
        let plank_tone = 0.88 + (hash_f32(plank_id, 7, seed) - 0.5) * 0.16;
        ((0.46 + ring_val * 0.34 + pore * 0.16) * plank_tone * (0.28 + 0.72 * seam)).clamp(0.0, 1.0)
    })
}

/// 7. Guofeng faceted cliff strata & basalt cracks (`裂石皴法 / 火山玄武`).
pub fn pattern_rock_fissure(
    w: u32,
    h: u32,
    scale_x: u32,
    scale_y: u32,
    crack_w: f32,
    seed: u32,
) -> Vec<f32> {
    let sx = scale_x.max(2);
    let sy = scale_y.max(2);
    let cw = crack_w.clamp(0.02, 0.30);
    eval_grid(w, h, |u, v| {
        let edge = tileable_worley(u, v, sx, sy, seed, 0.85, WorleyMode::F2MinusF1);
        let crack = smoothstep(cw * 0.3, cw * 1.4, edge);
        let strata = tileable_fbm(u, v, sx, sy * 2, 4, 0.54, seed + 71, true);
        let cell_h = tileable_worley(u, v, sx, sy, seed, 0.85, WorleyMode::CellId);
        (crack * (0.45 + 0.35 * strata + 0.20 * cell_h)).clamp(0.0, 1.0)
    })
}

/// 8. Brushed metal & antique bronze patina pockets (`青铜铜绿 / 鎏金拉丝`).
pub fn pattern_bronze_patina(w: u32, h: u32, brush_freq: u32, patina_scale: u32, seed: u32) -> Vec<f32> {
    let bf = brush_freq.max(4);
    let ps = patina_scale.max(2);
    eval_grid(w, h, |u, v| {
        let brush = tileable_perlin(u, v, 2, bf, seed + 13);
        let micro = tileable_value_noise(u, v, 4, bf * 2, seed + 37);
        let oxid = tileable_domain_warp(u, v, ps, ps, 3, 0.22, seed + 89);
        let pits = tileable_worley(u, v, ps * 2, ps * 2, seed + 149, 0.8, WorleyMode::F1);
        let metal_h = 0.55 + brush * 0.28 + micro * 0.12;
        let patina_dip = smoothstep(0.54, 0.82, oxid) * (0.35 + 0.35 * pits);
        (metal_h - patina_dip * 0.52).clamp(0.0, 1.0)
    })
}
