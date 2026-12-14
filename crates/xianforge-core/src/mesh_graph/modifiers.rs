//! Pure-functional 3D mesh modifiers for `mesh_graph`:
//! `subdiv`, `bevel`, `taper`, `bend`, `twist`, `ffd`, `mirror`, `radial_array`, `linear_array`.

use std::collections::HashMap;
use std::f32::consts::TAU;

use crate::core::data::Value;
use crate::core::math3d::{Mat4, Vec3};

use super::organic_prims::RichMesh;

fn mesh_bounds(verts: &[Vec3]) -> (Vec3, Vec3) {
    let mut mn = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut mx = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for &v in verts {
        mn.x = mn.x.min(v.x); mn.y = mn.y.min(v.y); mn.z = mn.z.min(v.z);
        mx.x = mx.x.max(v.x); mx.y = mx.y.max(v.y); mx.z = mx.z.max(v.z);
    }
    if verts.is_empty() { (Vec3::ZERO, Vec3::ONE) } else { (mn, mx) }
}

/// Apply one declarative modifier spec from YAML (`{ op: "...", ... }`) onto a `RichMesh`.
pub fn apply_modifier(mesh: RichMesh, spec: &Value) -> Result<RichMesh, String> {
    let op = spec.get_str("op", "").trim().to_ascii_lowercase();
    match op.as_str() {
        "subdiv" | "subdivide" => {
            let iters = spec.get_f32("iterations", 1.0).clamp(1.0, 2.0) as usize;
            let smooth = spec.get_f32("smooth", 0.35).clamp(0.0, 0.75);
            Ok(apply_subdiv(mesh, iters, smooth))
        }
        "bevel" => {
            let amount = spec.get_f32("amount", 0.14).clamp(0.02, 0.45);
            Ok(apply_bevel(mesh, amount))
        }
        "taper" => {
            let axis = spec.get_str("axis", "y");
            let bot = spec.get_f32("bottom", 1.0);
            let top = spec.get_f32("top", 0.5);
            Ok(apply_taper(mesh, &axis, bot, top))
        }
        "bend" => {
            let axis = spec.get_str("axis", "x");
            let angle = spec.get_f32("angle_deg", 30.0);
            Ok(apply_bend(mesh, &axis, angle))
        }
        "twist" => {
            let axis = spec.get_str("axis", "y");
            let angle = spec.get_f32("angle_deg", 45.0);
            Ok(apply_twist(mesh, &axis, angle))
        }
        "ffd" => {
            let bot = spec.get_f32("scale_bot", 1.0);
            let mid = spec.get_f32("scale_mid", 1.15);
            let top = spec.get_f32("scale_top", 0.85);
            let shear_x = spec.get_f32("shear_x", 0.0);
            let shear_z = spec.get_f32("shear_z", 0.0);
            Ok(apply_ffd(mesh, bot, mid, top, [shear_x, shear_z]))
        }
        "mirror" => {
            let axis = spec.get_str("axis", "x");
            Ok(apply_mirror(mesh, &axis))
        }
        "radial_array" => {
            let count = spec.get_f32("count", 6.0).clamp(2.0, 32.0) as usize;
            let radius = spec.get_f32("radius", 0.0);
            let span = spec.get_f32("angle_span_deg", 360.0);
            Ok(apply_radial_array(mesh, count, radius, span))
        }
        "noise_displace" | "displace_noise" => {
            let amp = spec.get_f32("amplitude", 0.06);
            let freq = spec.get_f32("freq", 3.5);
            let seed = spec.get_f32("seed", 1.0) as u32;
            Ok(apply_noise_displace(mesh, amp, freq, seed))
        }
        "linear_array" => {
            let count = spec.get_f32("count", 3.0).clamp(2.0, 32.0) as usize;
            let step = read_vec3(spec, "step", [0.4, 0.0, 0.0]);
            Ok(apply_linear_array(mesh, count, step))
        }
        other => Err(format!("Unsupported mesh_graph modifier '{other}'")),
    }
}

fn read_vec3(spec: &Value, key: &str, def: [f32; 3]) -> [f32; 3] {
    let Some(seq) = spec.get(key).and_then(Value::as_seq) else { return def; };
    if seq.len() < 3 { return def; }
    [
        seq[0].as_f64().unwrap_or(def[0] as f64) as f32,
        seq[1].as_f64().unwrap_or(def[1] as f64) as f32,
        seq[2].as_f64().unwrap_or(def[2] as f64) as f32,
    ]
}

/// Midpoint triangle subdivision + Laplacian relaxation smoothing.
pub fn apply_subdiv(mut mesh: RichMesh, iterations: usize, smooth: f32) -> RichMesh {
    for _ in 0..iterations {
        let mut new_verts = mesh.verts.clone();
        let mut new_uvs = mesh.uvs.clone();
        if new_uvs.len() != new_verts.len() {
            new_uvs = vec![[0.0, 0.0]; new_verts.len()];
        }
        let mut edge_mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut new_faces = Vec::with_capacity(mesh.faces.len() * 4);

        let mut get_mid = |a: u32, b: u32, vs: &mut Vec<Vec3>, uvs: &mut Vec<[f32; 2]>| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&idx) = edge_mid.get(&key) {
                return idx;
            }
            let idx = vs.len() as u32;
            vs.push((vs[a as usize] + vs[b as usize]) * 0.5);
            let ua = uvs[a as usize];
            let ub = uvs[b as usize];
            uvs.push([(ua[0] + ub[0]) * 0.5, (ua[1] + ub[1]) * 0.5]);
            edge_mid.insert(key, idx);
            idx
        };

        for &[a, b, c] in &mesh.faces {
            let ab = get_mid(a, b, &mut new_verts, &mut new_uvs);
            let bc = get_mid(b, c, &mut new_verts, &mut new_uvs);
            let ca = get_mid(c, a, &mut new_verts, &mut new_uvs);
            new_faces.push([a, ab, ca]);
            new_faces.push([ab, b, bc]);
            new_faces.push([ca, bc, c]);
            new_faces.push([ab, bc, ca]);
        }

        if smooth > 1e-4 {
            let n = new_verts.len();
            let mut acc = vec![Vec3::ZERO; n];
            let mut deg = vec![0u32; n];
            for &[a, b, c] in &new_faces {
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    acc[u as usize] = acc[u as usize] + new_verts[v as usize];
                    acc[v as usize] = acc[v as usize] + new_verts[u as usize];
                    deg[u as usize] += 1;
                    deg[v as usize] += 1;
                }
            }
            for i in 0..n {
                if deg[i] > 0 {
                    let avg = acc[i] * (1.0 / deg[i] as f32);
                    new_verts[i] = new_verts[i].lerp(avg, smooth);
                }
            }
        }
        mesh = RichMesh { verts: new_verts, faces: new_faces, uvs: new_uvs };
    }
    mesh
}

/// Crisp chamfer bevel softening sharp bounding corners into light-catching facets.
pub fn apply_bevel(mesh: RichMesh, amount: f32) -> RichMesh {
    let sub = apply_subdiv(mesh, 1, 0.0);
    let (mn, mx) = mesh_bounds(&sub.verts);
    let center = (mn + mx) * 0.5;
    let half = (mx - mn) * 0.5;
    let verts = sub
        .verts
        .into_iter()
        .map(|v| {
            let rel = v - center;
            let nx = (rel.x.abs() / half.x.max(1e-5)).clamp(0.0, 1.0);
            let ny = (rel.y.abs() / half.y.max(1e-5)).clamp(0.0, 1.0);
            let nz = (rel.z.abs() / half.z.max(1e-5)).clamp(0.0, 1.0);
            let cornerness = (nx * ny + ny * nz + nz * nx) / 3.0;
            let pull = (cornerness - 0.55).max(0.0) * amount * 1.4;
            center + rel * (1.0 - pull)
        })
        .collect();
    RichMesh { verts, faces: sub.faces, uvs: sub.uvs }
}

/// Linearly taper cross-section along `axis` (`x`, `y`, or `z`).
pub fn apply_taper(mesh: RichMesh, axis: &str, factor_min: f32, factor_max: f32) -> RichMesh {
    let (mn, mx) = mesh_bounds(&mesh.verts);
    let ax = axis.trim().to_ascii_lowercase();
    let verts = mesh
        .verts
        .into_iter()
        .map(|v| match ax.as_str() {
            "x" => {
                let t = ((v.x - mn.x) / (mx.x - mn.x).max(1e-5)).clamp(0.0, 1.0);
                let s = factor_min + (factor_max - factor_min) * t;
                Vec3::new(v.x, v.y * s, v.z * s)
            }
            "z" => {
                let t = ((v.z - mn.z) / (mx.z - mn.z).max(1e-5)).clamp(0.0, 1.0);
                let s = factor_min + (factor_max - factor_min) * t;
                Vec3::new(v.x * s, v.y * s, v.z)
            }
            _ => {
                let t = ((v.y - mn.y) / (mx.y - mn.y).max(1e-5)).clamp(0.0, 1.0);
                let s = factor_min + (factor_max - factor_min) * t;
                Vec3::new(v.x * s, v.y, v.z * s)
            }
        })
        .collect();
    RichMesh { verts, faces: mesh.faces, uvs: mesh.uvs }
}

/// Smooth circular-arc bend along height `Y` curving toward `X` or `Z`.
pub fn apply_bend(mesh: RichMesh, axis: &str, angle_deg: f32) -> RichMesh {
    let ang = angle_deg.to_radians();
    if ang.abs() < 1e-4 {
        return mesh;
    }
    let (mn, mx) = mesh_bounds(&mesh.verts);
    let span_y = (mx.y - mn.y).max(1e-4);
    let radius = span_y / ang;
    let toward_z = axis.trim().eq_ignore_ascii_case("z");
    let verts = mesh
        .verts
        .into_iter()
        .map(|v| {
            let t = (v.y - mn.y) / span_y;
            let theta = t * ang;
            let (s, c) = theta.sin_cos();
            if toward_z {
                let r = radius - v.z;
                Vec3::new(v.x, mn.y + s * r, radius - c * r)
            } else {
                let r = radius - v.x;
                Vec3::new(radius - c * r, mn.y + s * r, v.z)
            }
        })
        .collect();
    RichMesh { verts, faces: mesh.faces, uvs: mesh.uvs }
}

/// Helical twist around `Y` (or `X`/`Z`) proportional to normalized coordinate along the axis.
pub fn apply_twist(mesh: RichMesh, axis: &str, angle_deg: f32) -> RichMesh {
    let ang = angle_deg.to_radians();
    let (mn, mx) = mesh_bounds(&mesh.verts);
    let ax = axis.trim().to_ascii_lowercase();
    let verts = mesh
        .verts
        .into_iter()
        .map(|v| match ax.as_str() {
            "x" => {
                let t = ((v.x - mn.x) / (mx.x - mn.x).max(1e-5)).clamp(0.0, 1.0);
                let (s, c) = (t * ang).sin_cos();
                Vec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c)
            }
            "z" => {
                let t = ((v.z - mn.z) / (mx.z - mn.z).max(1e-5)).clamp(0.0, 1.0);
                let (s, c) = (t * ang).sin_cos();
                Vec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z)
            }
            _ => {
                let t = ((v.y - mn.y) / (mx.y - mn.y).max(1e-5)).clamp(0.0, 1.0);
                let (s, c) = (t * ang).sin_cos();
                Vec3::new(v.x * c - v.z * s, v.y, v.x * s + v.z * c)
            }
        })
        .collect();
    RichMesh { verts, faces: mesh.faces, uvs: mesh.uvs }
}

/// 3-tier quadratic Bezier Free-Form Deformation lattice across vertical height `Y`.
pub fn apply_ffd(
    mesh: RichMesh,
    scale_bot: f32,
    scale_mid: f32,
    scale_top: f32,
    shear_xz: [f32; 2],
) -> RichMesh {
    let (mn, mx) = mesh_bounds(&mesh.verts);
    let span = (mx.y - mn.y).max(1e-5);
    let cx = (mn.x + mx.x) * 0.5;
    let cz = (mn.z + mx.z) * 0.5;
    let verts = mesh
        .verts
        .into_iter()
        .map(|v| {
            let t = ((v.y - mn.y) / span).clamp(0.0, 1.0);
            let omt = 1.0 - t;
            let s = omt * omt * scale_bot + 2.0 * omt * t * scale_mid + t * t * scale_top;
            Vec3::new(
                cx + (v.x - cx) * s + shear_xz[0] * t,
                v.y,
                cz + (v.z - cz) * s + shear_xz[1] * t,
            )
        })
        .collect();
    RichMesh { verts, faces: mesh.faces, uvs: mesh.uvs }
}

/// Mirror and merge geometry across `x`, `y`, or `z` plane, flipping winding on the mirrored copy.
pub fn apply_mirror(mesh: RichMesh, axis: &str) -> RichMesh {
    let base = mesh.verts.len() as u32;
    let ax = axis.trim().to_ascii_lowercase();
    let mut verts = mesh.verts.clone();
    let mut uvs = mesh.uvs.clone();
    let mut faces = mesh.faces.clone();

    for &v in &mesh.verts {
        let mv = match ax.as_str() {
            "y" => Vec3::new(v.x, -v.y, v.z),
            "z" => Vec3::new(v.x, v.y, -v.z),
            _ => Vec3::new(-v.x, v.y, v.z),
        };
        verts.push(mv);
    }
    uvs.extend_from_slice(&mesh.uvs);
    for &[a, b, c] in &mesh.faces {
        faces.push([base + a, base + c, base + b]);
    }
    RichMesh { verts, faces, uvs }
}

/// Duplicate mesh radially around the Y axis (`count` instances, optional `radius_offset`).
pub fn apply_radial_array(
    mesh: RichMesh,
    count: usize,
    radius_offset: f32,
    angle_span_deg: f32,
) -> RichMesh {
    let n = count.max(1);
    let span = angle_span_deg.to_radians();
    let mut verts = Vec::with_capacity(mesh.verts.len() * n);
    let mut uvs = Vec::with_capacity(mesh.uvs.len() * n);
    let mut faces = Vec::with_capacity(mesh.faces.len() * n);

    for k in 0..n {
        let ang = if (span - TAU).abs() < 1e-3 {
            TAU * (k as f32) / (n as f32)
        } else {
            span * (k as f32) / (n.saturating_sub(1).max(1) as f32)
        };
        let rot = Mat4::trs([0.0; 3], [0.0, ang.to_degrees(), 0.0], [1.0; 3]);
        let base = verts.len() as u32;
        for &v in &mesh.verts {
            verts.push(rot.transform_point(Vec3::new(v.x + radius_offset, v.y, v.z)));
        }
        uvs.extend_from_slice(&mesh.uvs);
        for &[a, b, c] in &mesh.faces {
            faces.push([base + a, base + b, base + c]);
        }
    }
    RichMesh { verts, faces, uvs }
}

/// Duplicate mesh linearly along `step` (`count` copies).
pub fn apply_linear_array(mesh: RichMesh, count: usize, step: [f32; 3]) -> RichMesh {
    let n = count.max(1);
    let mut verts = Vec::with_capacity(mesh.verts.len() * n);
    let mut uvs = Vec::with_capacity(mesh.uvs.len() * n);
    let mut faces = Vec::with_capacity(mesh.faces.len() * n);
    for k in 0..n {
        let kf = k as f32;
        let off = Vec3::new(step[0] * kf, step[1] * kf, step[2] * kf);
        let base = verts.len() as u32;
        for &v in &mesh.verts {
            verts.push(v + off);
        }
        uvs.extend_from_slice(&mesh.uvs);
        for &[a, b, c] in &mesh.faces {
            faces.push([base + a, base + b, base + c]);
        }
    }
    RichMesh { verts, faces, uvs }
}

fn apply_noise_displace(mut mesh: RichMesh, amplitude: f32, freq: f32, seed: u32) -> RichMesh {
    if mesh.verts.is_empty() || amplitude.abs() < 1e-6 {
        return mesh;
    }
    let verts = &mut mesh.verts;
    let mut sum = Vec3::ZERO;
    for &v in verts.iter() {
        sum = sum + v;
    }
    let center = sum * (1.0 / verts.len() as f32);
    let ph = (seed as f32) * 1.37;
    for v in verts.iter_mut() {
        let rel = *v - center;
        let len = rel.len();
        if len < 1e-5 { continue; }
        let dir = rel * (1.0 / len);
        let p = *v * freq;
        let n1 = (p.x + ph).sin() * (p.y * 1.13 - ph * 0.7).cos() * (p.z * 0.91 + ph * 0.4).sin();
        let n2 = (p.x * 2.1 - p.z * 1.7 + ph).cos() * (p.y * 2.3 + p.x * 0.8).sin() * 0.5;
        *v = *v + dir * ((n1 + n2) * amplitude);
    }
    mesh
}
