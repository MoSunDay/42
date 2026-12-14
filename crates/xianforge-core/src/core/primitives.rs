//! Procedural 3D solid & surface primitives for flagship Guofeng Xianxia modeling.
//! Every generator outputs outward counter-clockwise triangle winding.

use std::f32::consts::PI;

use super::math3d::{catmull_rom_chain, Mat4, Vec3};

pub type MeshData = (Vec<Vec3>, Vec<[u32; 3]>);

pub fn xform_verts(verts: Vec<Vec3>, pos: [f32; 3], rot_deg: [f32; 3], scale: [f32; 3]) -> Vec<Vec3> {
    let m = Mat4::trs(pos, rot_deg, scale);
    verts.into_iter().map(|v| m.transform_point(v)).collect()
}

pub fn make_sphere(rx: f32, ry: f32, rz: f32, rings: usize, sectors: usize, center: [f32; 3]) -> MeshData {
    let [cx, cy, cz] = center;
    let mut verts = Vec::with_capacity(2 + (rings.saturating_sub(1)) * sectors);
    verts.push(Vec3::new(cx, cy + ry, cz));
    for i in 1..rings {
        let phi = PI * (i as f32) / (rings as f32);
        let (sp, cp) = phi.sin_cos();
        for j in 0..sectors {
            let theta = 2.0 * PI * (j as f32) / (sectors as f32);
            let (st, ct) = theta.sin_cos();
            verts.push(Vec3::new(cx + rx * sp * ct, cy + ry * cp, cz + rz * sp * st));
        }
    }
    verts.push(Vec3::new(cx, cy - ry, cz));

    let mut faces = Vec::new();
    let s = sectors as u32;
    for j in 0..s {
        let jn = (j + 1) % s;
        faces.push([0, 1 + jn, 1 + j]);
    }
    for i in 0..(rings.saturating_sub(2)) {
        let r0 = 1 + (i as u32) * s;
        let r1 = r0 + s;
        for j in 0..s {
            let jn = (j + 1) % s;
            faces.push([r0 + j, r0 + jn, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r1 + j]);
        }
    }
    let bot = (verts.len() - 1) as u32;
    let last_r = 1 + ((rings.saturating_sub(2)) as u32) * s;
    for j in 0..s {
        let jn = (j + 1) % s;
        faces.push([bot, last_r + j, last_r + jn]);
    }
    (verts, faces)
}

/// Sculpted natural human-anime Guofeng head (三庭五眼 proportions — smooth soft cheeks,
/// natural gentle jawline & chin, subtle brow/eye socket planes, ZERO alien cone-chin!).
/// Pure human-head surface deformation shared by `make_human_head` and conformed facial patches.
pub fn deform_human_head_local(v: Vec3, ry: f32, rz: f32) -> Vec3 {
    let yn = v.y / ry.max(1e-5); // -1 (chin) .. +1 (top of skull)
    let zn = v.z / rz.max(1e-5); // +1 (front face)

    // Gentle natural human jawline (subtle 16% taper below cheek line, smooth rounded chin!)
    let cheek_soft = (-((yn + 0.14) / 0.36).powi(2)).exp() * 0.032;
    let jaw_t = ((-yn - 0.32) / 0.68).clamp(0.0, 1.0);
    let jaw_taper = 1.0 - 0.16 * jaw_t * jaw_t;
    // Slightly fuller back of cranium (natural human skull silhouette in side/3-4 view!)
    let cranium_back = if zn < -0.15 && yn > -0.15 {
        1.0 + 0.07 * (-zn - 0.15) * ((yn + 0.15) / 1.15).clamp(0.0, 1.0)
    } else {
        1.0
    };
    // Very gentle front face plane so eyes/brows sit naturally without bulging
    let front_plane = if zn > 0.55 {
        1.0 - 0.045 * ((zn - 0.55) / 0.45).powi(2)
    } else {
        1.0
    };
    let chin_z = if yn < -0.45 {
        1.0 - 0.09 * ((-yn - 0.45) / 0.55).clamp(0.0, 1.0)
    } else {
        1.0
    };
    Vec3::new(
        v.x * (1.0 + cheek_soft) * jaw_taper,
        v.y,
        v.z * front_plane * cranium_back * chin_z,
    )
}

pub fn make_human_head(rx: f32, ry: f32, rz: f32, center: [f32; 3]) -> MeshData {
    let (mut verts, faces) = make_sphere(rx, ry, rz, 20, 28, [0.0, 0.0, 0.0]);
    for v in &mut verts {
        let d = deform_human_head_local(*v, ry, rz);
        v.x = d.x + center[0];
        v.y = d.y + center[1];
        v.z = d.z + center[2];
    }
    (verts, faces)
}

/// Sculpted subtle 3D human nose bridge & tip positioned on the front face!
pub fn make_human_nose(scale: f32, center: [f32; 3]) -> MeshData {
    // Sleek soft pyramid/teardrop nose bridge -> gentle rounded tip
    let prof = [
        (0.004 * scale, -0.022 * scale),
        (0.014 * scale, -0.014 * scale),
        (0.015 * scale, -0.004 * scale),
        (0.009 * scale, 0.016 * scale),
        (0.003 * scale, 0.032 * scale),
    ];
    let (mut verts, faces) = make_lathe(&prof, 10, 1.35, true, true, [0.0, 0.0, 0.0], (0.0, 2.0 * PI));
    // Push nose tip gently forward (+Z) near the bottom
    for v in &mut verts {
        let t = (1.0 - ((v.y + 0.022 * scale) / (0.054 * scale)).clamp(0.0, 1.0)).powf(1.3);
        v.z += 0.014 * scale * t;
        v.x += center[0];
        v.y += center[1];
        v.z += center[2];
    }
    (verts, faces)
}

pub fn make_lathe(
    profile: &[(f32, f32)],
    sectors: usize,
    scale_z: f32,
    cap_bottom: bool,
    cap_top: bool,
    center: [f32; 3],
    theta_range: (f32, f32),
) -> MeshData {
    let (t0, t1) = theta_range;
    let full = ((t1 - t0) - 2.0 * PI).abs() < 1e-4;
    let n_cols = if full { sectors } else { sectors + 1 };
    let mut verts = Vec::with_capacity(profile.len() * n_cols + 2);
    for &(r, y) in profile {
        for j in 0..n_cols {
            let frac = j as f32 / sectors as f32;
            let theta = t0 + (t1 - t0) * frac;
            verts.push(Vec3::new(
                r * theta.cos() + center[0],
                y + center[1],
                r * theta.sin() * scale_z + center[2],
            ));
        }
    }
    let mut faces = Vec::new();
    let nc = n_cols as u32;
    for i in 0..(profile.len().saturating_sub(1)) {
        let r0 = (i as u32) * nc;
        let r1 = r0 + nc;
        for j in 0..(sectors as u32) {
            let jn = if full { (j + 1) % nc } else { j + 1 };
            faces.push([r0 + j, r1 + j, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r0 + jn]);
        }
    }
    if full && cap_bottom && profile[0].0 > 1e-5 {
        let ci = verts.len() as u32;
        verts.push(Vec3::new(center[0], profile[0].1 + center[1], center[2]));
        for j in 0..(sectors as u32) {
            let jn = (j + 1) % (sectors as u32);
            faces.push([ci, j, jn]);
        }
    }
    if full && cap_top && profile[profile.len() - 1].0 > 1e-5 {
        let ci = verts.len() as u32;
        verts.push(Vec3::new(center[0], profile[profile.len() - 1].1 + center[1], center[2]));
        let tr = ((profile.len() - 1) as u32) * nc;
        for j in 0..(sectors as u32) {
            let jn = (j + 1) % (sectors as u32);
            faces.push([ci, tr + jn, tr + j]);
        }
    }
    (verts, faces)
}

#[allow(clippy::too_many_arguments)]
pub fn make_cylinder(
    r_bot: f32,
    r_top: f32,
    height: f32,
    sectors: usize,
    scale_z: f32,
    y_bot: f32,
    cap_bot: bool,
    cap_top: bool,
) -> MeshData {
    make_lathe(&[(r_bot, y_bot), (r_top, y_bot + height)], sectors, scale_z, cap_bot, cap_top, [0.0; 3], (0.0, 2.0 * PI))
}

pub fn make_capsule(radius: f32, length: f32, sectors: usize, y_bot: f32, r_top: Option<f32>) -> MeshData {
    let rt = r_top.unwrap_or(radius);
    let body = (length - radius - rt).max(0.0);
    let hemi = 5usize;
    let mut prof = Vec::with_capacity((hemi + 1) * 2);
    let yc0 = y_bot + radius;
    for i in 0..=hemi {
        let ang = -0.5 * PI + 0.5 * PI * (i as f32 / hemi as f32);
        prof.push(((radius * ang.cos()).max(1e-4), yc0 + radius * ang.sin()));
    }
    let yc1 = yc0 + body;
    for i in 0..=hemi {
        let ang = 0.5 * PI * (i as f32 / hemi as f32);
        prof.push(((rt * ang.cos()).max(1e-4), yc1 + rt * ang.sin()));
    }
    make_lathe(&prof, sectors, 1.0, false, false, [0.0; 3], (0.0, 2.0 * PI))
}

pub fn make_box(sx: f32, sy: f32, sz: f32, center: [f32; 3], bevel: f32) -> MeshData {
    let [cx, cy, cz] = center;
    let (hx, hy, hz) = (sx * 0.5, sy * 0.5, sz * 0.5);
    if bevel <= 1e-5 {
        let verts = vec![
            Vec3::new(cx - hx, cy - hy, cz - hz),
            Vec3::new(cx + hx, cy - hy, cz - hz),
            Vec3::new(cx + hx, cy + hy, cz - hz),
            Vec3::new(cx - hx, cy + hy, cz - hz),
            Vec3::new(cx - hx, cy - hy, cz + hz),
            Vec3::new(cx + hx, cy - hy, cz + hz),
            Vec3::new(cx + hx, cy + hy, cz + hz),
            Vec3::new(cx - hx, cy + hy, cz + hz),
        ];
        let faces = vec![
            [4, 5, 6], [4, 6, 7],
            [1, 0, 3], [1, 3, 2],
            [0, 4, 7], [0, 7, 3],
            [5, 1, 2], [5, 2, 6],
            [7, 6, 2], [7, 2, 3],
            [0, 1, 5], [0, 5, 4],
        ];
        return (verts, faces);
    }
    let b = bevel.min(hx * 0.4).min(hy * 0.4).min(hz * 0.4);
    let layers = [
        (cy - hy, hx - b, hz - b),
        (cy - hy + b, hx, hz),
        (cy + hy - b, hx, hz),
        (cy + hy, hx - b, hz - b),
    ];
    let mut verts = Vec::with_capacity(layers.len() * 8 + 2);
    for &(y, rx, rz) in &layers {
        let bx = b.min(rx * 0.45);
        let bz = b.min(rz * 0.45);
        let pts = [
            (rx - bx, rz), (rx, rz - bz), (rx, -(rz - bz)), (rx - bx, -rz),
            (-(rx - bx), -rz), (-rx, -(rz - bz)), (-rx, rz - bz), (-(rx - bx), rz),
        ];
        for (px, pz) in pts {
            verts.push(Vec3::new(cx + px, y, cz + pz));
        }
    }
    let mut faces = Vec::new();
    for li in 0..(layers.len() - 1) {
        let r0 = (li * 8) as u32;
        let r1 = r0 + 8;
        for j in 0..8u32 {
            let jn = (j + 1) % 8;
            faces.push([r0 + j, r0 + jn, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r1 + j]);
        }
    }
    let bot_c = verts.len() as u32;
    verts.push(Vec3::new(cx, cy - hy, cz));
    for j in 0..8u32 {
        faces.push([bot_c, (j + 1) % 8, j]);
    }
    let top_c = verts.len() as u32;
    verts.push(Vec3::new(cx, cy + hy, cz));
    let tr = ((layers.len() - 1) * 8) as u32;
    for j in 0..8u32 {
        faces.push([top_c, tr + j, tr + (j + 1) % 8]);
    }
    (verts, faces)
}

pub fn make_torus(major_r: f32, minor_r: f32, major_seg: usize, minor_seg: usize, center: [f32; 3], xy_plane: bool) -> MeshData {
    let [cx, cy, cz] = center;
    let mut verts = Vec::with_capacity(major_seg * minor_seg);
    for i in 0..major_seg {
        let u = 2.0 * PI * (i as f32) / (major_seg as f32);
        let (su, cu) = u.sin_cos();
        for j in 0..minor_seg {
            let v = 2.0 * PI * (j as f32) / (minor_seg as f32);
            let (sv, cv) = v.sin_cos();
            let r = major_r + minor_r * cv;
            if xy_plane {
                verts.push(Vec3::new(cx + r * cu, cy + r * su, cz + minor_r * sv));
            } else {
                verts.push(Vec3::new(cx + r * cu, cy + minor_r * sv, cz + r * su));
            }
        }
    }
    let mut faces = Vec::with_capacity(major_seg * minor_seg * 2);
    let ms = minor_seg as u32;
    for i in 0..major_seg {
        let inext = (i + 1) % major_seg;
        for j in 0..minor_seg {
            let jnext = (j + 1) % minor_seg;
            let a = (i as u32) * ms + (j as u32);
            let b = (inext as u32) * ms + (j as u32);
            let c = (inext as u32) * ms + (jnext as u32);
            let d = (i as u32) * ms + (jnext as u32);
            if xy_plane {
                faces.push([a, b, c]);
                faces.push([a, c, d]);
            } else {
                faces.push([a, d, c]);
                faces.push([a, c, b]);
            }
        }
    }
    (verts, faces)
}

pub fn make_tube(points: &[Vec3], radii: &[f32], sides: usize, subdivisions: usize, flatten_z: f32, cap_ends: bool) -> MeshData {
    let spine = catmull_rom_chain(points, subdivisions);
    let n = spine.len();
    if n < 2 || radii.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut r_arr = Vec::with_capacity(n);
    for i in 0..n {
        if radii.len() == 1 {
            r_arr.push(radii[0]);
        } else {
            let t = i as f32 / (n - 1).max(1) as f32;
            let pos = t * (radii.len() - 1) as f32;
            let i0 = (pos.floor() as usize).min(radii.len() - 1);
            let i1 = (i0 + 1).min(radii.len() - 1);
            let frac = pos - i0 as f32;
            r_arr.push(radii[i0] * (1.0 - frac) + radii[i1] * frac);
        }
    }

    let mut tangents = vec![Vec3::ZERO; n];
    tangents[0] = (spine[1] - spine[0]).normalized();
    tangents[n - 1] = (spine[n - 1] - spine[n - 2]).normalized();
    for i in 1..(n - 1) {
        tangents[i] = (spine[i + 1] - spine[i - 1]).normalized();
    }

    let mut ref_v = Vec3::new(0.0, 0.0, 1.0);
    if tangents[0].dot(ref_v).abs() > 0.9 {
        ref_v = Vec3::new(1.0, 0.0, 0.0);
    }
    let mut normal = tangents[0].cross(ref_v).normalized();
    let mut binormal = tangents[0].cross(normal).normalized();

    let mut verts = Vec::with_capacity(n * sides + 2);
    for i in 0..n {
        let t = tangents[i];
        if i > 0 {
            let proj = normal - t * normal.dot(t);
            if proj.len() < 1e-5 {
                let mut alt = Vec3::UP;
                if t.dot(alt).abs() > 0.9 {
                    alt = Vec3::new(1.0, 0.0, 0.0);
                }
                normal = t.cross(alt).normalized();
            } else {
                normal = proj.normalized();
            }
            binormal = t.cross(normal).normalized();
        }
        let r = r_arr[i];
        let p = spine[i];
        for j in 0..sides {
            let ang = 2.0 * PI * (j as f32) / (sides as f32);
            let q = p + normal * (ang.cos() * r) + binormal * (ang.sin() * r * flatten_z);
            verts.push(q);
        }
    }

    let mut faces = Vec::new();
    let s = sides as u32;
    for i in 0..(n - 1) {
        let r0 = (i as u32) * s;
        let r1 = r0 + s;
        for j in 0..s {
            let jn = (j + 1) % s;
            faces.push([r0 + j, r0 + jn, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r1 + j]);
        }
    }
    if cap_ends {
        let c0 = verts.len() as u32;
        verts.push(spine[0]);
        for j in 0..s {
            faces.push([c0, (j + 1) % s, j]);
        }
        let c1 = verts.len() as u32;
        verts.push(spine[n - 1]);
        let last = ((n - 1) as u32) * s;
        for j in 0..s {
            faces.push([c1, last + j, last + (j + 1) % s]);
        }
    }
    (verts, faces)
}

pub fn make_ribbon(points: &[Vec3], widths: &[f32], thickness: f32, subdivisions: usize) -> MeshData {
    let max_w = widths.iter().copied().fold(0.01f32, f32::max);
    let fz = (thickness / max_w).max(0.08);
    make_tube(points, widths, 6, subdivisions, fz, true)
}

pub fn make_diamond_blade(length: f32, base_w: f32, mid_w: f32, thickness: f32, y_start: f32) -> MeshData {
    let stations = [
        (y_start, base_w * 0.5, thickness * 0.5),
        (y_start + length * 0.15, base_w * 0.48, thickness * 0.48),
        (y_start + length * 0.78, mid_w * 0.5, thickness * 0.36),
        (y_start + length * 0.92, mid_w * 0.25, thickness * 0.20),
    ];
    let mut verts = Vec::with_capacity(stations.len() * 4 + 2);
    for &(y, hw, ht) in &stations {
        verts.push(Vec3::new(hw, y, 0.0));
        verts.push(Vec3::new(0.0, y, ht));
        verts.push(Vec3::new(-hw, y, 0.0));
        verts.push(Vec3::new(0.0, y, -ht));
    }
    let tip = verts.len() as u32;
    verts.push(Vec3::new(0.0, y_start + length, 0.0));
    let base = verts.len() as u32;
    verts.push(Vec3::new(0.0, y_start, 0.0));

    let mut faces = Vec::new();
    for s in 0..(stations.len() - 1) {
        let r0 = (s * 4) as u32;
        let r1 = r0 + 4;
        for j in 0..4u32 {
            let jn = (j + 1) % 4;
            faces.push([r0 + j, r1 + j, r1 + jn]);
            faces.push([r0 + j, r1 + jn, r0 + jn]);
        }
    }
    let last = ((stations.len() - 1) * 4) as u32;
    for j in 0..4u32 {
        faces.push([last + j, tip, last + (j + 1) % 4]);
        faces.push([base, j, (j + 1) % 4]);
    }
    (verts, faces)
}

pub fn make_crystal(radius: f32, height: f32, sides: usize, center: [f32; 3]) -> MeshData {
    let hh = height * 0.5;
    let body = hh * 0.72;
    let prof = [(1e-4, -hh), (radius * 0.92, -body), (radius, body), (1e-4, hh)];
    make_lathe(&prof, sides, 1.0, false, false, center, (0.0, 2.0 * PI))
}

pub fn make_extruded_polygon(poly_xy: &[(f32, f32)], depth: f32, z_center: f32) -> MeshData {
    let n = poly_xy.len();
    if n < 3 {
        return (Vec::new(), Vec::new());
    }
    let z0 = z_center - depth * 0.5;
    let z1 = z_center + depth * 0.5;
    let cx: f32 = poly_xy.iter().map(|p| p.0).sum::<f32>() / n as f32;
    let cy: f32 = poly_xy.iter().map(|p| p.1).sum::<f32>() / n as f32;

    let mut verts = Vec::with_capacity(n * 2 + 2);
    for &(x, y) in poly_xy {
        verts.push(Vec3::new(x, y, z0));
    }
    for &(x, y) in poly_xy {
        verts.push(Vec3::new(x, y, z1));
    }
    let c_back = verts.len() as u32;
    verts.push(Vec3::new(cx, cy, z0));
    let c_front = verts.len() as u32;
    verts.push(Vec3::new(cx, cy, z1));

    let mut faces = Vec::new();
    let nu = n as u32;
    for i in 0..nu {
        let inext = (i + 1) % nu;
        faces.push([c_front, nu + i, nu + inext]);
        faces.push([c_back, inext, i]);
        faces.push([i, inext, nu + inext]);
        faces.push([i, nu + inext, nu + i]);
    }
    (verts, faces)
}

/// Curved elliptical or almond-shaped patch hugging an ellipsoid head surface (outward +Z CCW winding).
/// `almond`: 0.0 = pure ellipse, 0.35 = graceful pointed almond eye corners!
/// `tilt`: slight angular slant (positive lifts outer corner for heroic gaze).
#[allow(clippy::too_many_arguments)]
pub fn make_almond_patch(
    rx: f32,
    ry: f32,
    rz: f32,
    theta_c: f32,
    theta_span: f32,
    phi_c: f32,
    phi_span: f32,
    almond: f32,
    tilt: f32,
    center: [f32; 3],
) -> MeshData {
    let [cx, cy, cz] = center;
    let ring = 20usize;
    let mut verts = Vec::with_capacity(1 + ring * 2);
    let eval = |th: f32, ph: f32| -> Vec3 {
        let (sp, cp) = ph.sin_cos();
        let (st, ct) = th.sin_cos();
        Vec3::new(cx + rx * sp * ct, cy + ry * cp, cz + rz * sp * st)
    };
    verts.push(eval(theta_c, phi_c));
    let (stilt, ctilt) = tilt.sin_cos();
    for &rad in &[0.55_f32, 1.0_f32] {
        for k in 0..ring {
            let ang = 2.0 * PI * (k as f32) / (ring as f32);
            let u0 = ang.cos() * rad;
            // Almond pinch narrows vertical height near left/right corners (|u0| -> 1)
            let pinch = 1.0 - almond * (u0 * u0);
            let v0 = ang.sin() * rad * pinch;
            let ur = u0 * ctilt - v0 * stilt;
            let vr = u0 * stilt + v0 * ctilt;
            let th = theta_c + 0.5 * theta_span * ur;
            let ph = phi_c + 0.5 * phi_span * vr;
            verts.push(eval(th, ph));
        }
    }
    let mut faces = Vec::with_capacity(ring * 3);
    let ru = ring as u32;
    for k in 0..ru {
        let kn = (k + 1) % ru;
        let i0 = 1 + k;
        let i1 = 1 + kn;
        let o0 = 1 + ru + k;
        let o1 = 1 + ru + kn;
        faces.push([0, i0, i1]);
        faces.push([i0, o0, o1]);
        faces.push([i0, o1, i1]);
    }
    (verts, faces)
}

/// Curved thin ribbon arc hugging a head surface (ideal for graceful upper eyelashes, eyebrows, smiles!).
#[allow(clippy::too_many_arguments)]
pub fn make_face_arc(
    rx: f32,
    ry: f32,
    rz: f32,
    theta_start: f32,
    theta_end: f32,
    phi_mid: f32,
    arch_amp: f32,
    thickness: f32,
    tilt_end: f32,
    center: [f32; 3],
) -> MeshData {
    let [cx, cy, cz] = center;
    let segs = 12usize;
    let mut verts = Vec::with_capacity((segs + 1) * 2);
    let eval = |th: f32, ph: f32| -> Vec3 {
        let (sp, cp) = ph.sin_cos();
        let (st, ct) = th.sin_cos();
        Vec3::new(cx + rx * sp * ct, cy + ry * cp, cz + rz * sp * st)
    };
    for i in 0..=segs {
        let t = i as f32 / segs as f32;
        let th = theta_start + (theta_end - theta_start) * t;
        // Parabolic graceful arch (negative phi = UP toward forehead!)
        let arch = -(4.0 * t * (1.0 - t)) * arch_amp + (t - 0.5) * tilt_end;
        // Taper thickness smoothly at tips
        let w = thickness * (0.35 + 0.65 * (PI * t).sin());
        let p_top = phi_mid + arch - w * 0.5;
        let p_bot = phi_mid + arch + w * 0.5;
        verts.push(eval(th, p_top));
        verts.push(eval(th, p_bot));
    }
    let mut faces = Vec::with_capacity(segs * 2);
    for i in 0..segs {
        let a = (i * 2) as u32;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        // Ensure outward +Z winding regardless of theta direction
        if theta_end >= theta_start {
            faces.push([a, c, d]);
            faces.push([a, d, b]);
        } else {
            faces.push([a, b, d]);
            faces.push([a, d, c]);
        }
    }
    (verts, faces)
}

pub fn make_slash_arc(
    inner_r: f32,
    outer_r: f32,
    start_deg: f32,
    end_deg: f32,
    segments: usize,
    y_tilt: f32,
    center: [f32; 3],
) -> MeshData {
    let [cx, cy, cz] = center;
    let mut verts = Vec::with_capacity((segments + 1) * 2);
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let ang = (start_deg + (end_deg - start_deg) * t).to_radians();
        let taper = (PI * t).sin().max(0.0).powf(0.7);
        let r_in = outer_r - (outer_r - inner_r) * taper;
        let y_off = (t - 0.5) * y_tilt;
        verts.push(Vec3::new(cx + r_in * ang.sin(), cy + y_off, cz + r_in * ang.cos()));
        verts.push(Vec3::new(cx + outer_r * ang.sin(), cy + y_off + 0.02, cz + outer_r * ang.cos()));
    }
    let mut faces = Vec::with_capacity(segments * 2);
    for i in 0..segments {
        let a = (i * 2) as u32;
        faces.push([a, a + 1, a + 3]);
        faces.push([a, a + 3, a + 2]);
    }
    (verts, faces)
}
