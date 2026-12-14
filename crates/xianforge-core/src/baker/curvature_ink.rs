//! Mesh curvature estimation, Guofeng hue-shifted shadow/edge-wear blending, and variable-width
//! Chinese brushwork ink-outline weight calculation.

use crate::core::ir::{MeshPart, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;

use super::BakeConfig;

/// Compute signed per-vertex curvature in `[-1.0, +1.0]` (`+` = convex ridge/edge, `-` = concave crease).
pub fn compute_vertex_curvatures(part: &MeshPart) -> Vec<f32> {
    let n = part.vertices.len();
    if n == 0 {
        return Vec::new();
    }
    let mut sum_pos = vec![Vec3::ZERO; n];
    let mut sum_nrm = vec![Vec3::ZERO; n];
    let mut edge_len_acc = vec![0.0f32; n];
    let mut deg = vec![0u32; n];

    for &[ia, ib, ic] in &part.faces {
        let (a, b, c) = (ia as usize, ib as usize, ic as usize);
        if a >= n || b >= n || c >= n {
            continue;
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let pu = part.vertices[u];
            let pv = part.vertices[v];
            let el = (pv - pu).len();
            sum_pos[u] = sum_pos[u] + pv;
            sum_pos[v] = sum_pos[v] + pu;
            let nu = part.normals.get(u).copied().unwrap_or(Vec3::UP);
            let nv = part.normals.get(v).copied().unwrap_or(Vec3::UP);
            sum_nrm[u] = sum_nrm[u] + nv;
            sum_nrm[v] = sum_nrm[v] + nu;
            edge_len_acc[u] += el;
            edge_len_acc[v] += el;
            deg[u] += 1;
            deg[v] += 1;
        }
    }

    (0..n)
        .map(|i| {
            if deg[i] == 0 {
                return 0.0;
            }
            let inv = 1.0 / deg[i] as f32;
            let avg_p = sum_pos[i] * inv;
            let avg_l = (edge_len_acc[i] * inv).max(1e-4);
            let nrm = part.normals.get(i).copied().unwrap_or(Vec3::UP).normalized();
            // Positive when vertex protrudes outward relative to its 1-ring centroid
            let lap_proj = (part.vertices[i] - avg_p).dot(nrm) / avg_l;
            // Normal spread amplifies sharp geometric corners
            let avg_n = (sum_nrm[i] * inv).normalized();
            let dihedral = (1.0 - nrm.dot(avg_n).clamp(-1.0, 1.0)).sqrt();
            let signed = lap_proj * 2.2 + lap_proj.signum() * dihedral * 0.45;
            signed.clamp(-1.0, 1.0)
        })
        .collect()
}

/// Hue-shifted Guofeng crevice shadow pigment per material shader class (never muddy black!).
pub fn guofeng_shadow_tint(shader: ShaderType) -> Vec3 {
    match shader {
        ShaderType::Skin => hex_to_rgb("#C97065"),  // Warm peach-cinnabar shadow
        ShaderType::Jade => hex_to_rgb("#356E72"),  // Celadon mineral shadow
        ShaderType::Metal => hex_to_rgb("#634424"), // Antique bronze-ochre shadow
        ShaderType::Hair => hex_to_rgb("#1E1B38"),  // Deep ink-indigo hair shadow
        ShaderType::Cloth => hex_to_rgb("#324260"), // Song-dynasty indigo shadow
        ShaderType::Vfx => Vec3::ONE,
    }
}

/// Blend baked AO, curvature edge-wear/cavity, and ground proximity into a Guofeng vertex color.
pub fn apply_guofeng_bake_to_color(
    base: Vec3,
    shader: ShaderType,
    ao: f32,
    curvature: f32,
    ground_dirt: f32,
    cfg: &BakeConfig,
) -> Vec3 {
    if shader == ShaderType::Vfx {
        return base;
    }
    let occ = (1.0 - ao).clamp(0.0, 1.0);
    let shadow_hue = guofeng_shadow_tint(shader);
    // Multiply-mix toward rich hue-shifted shadow pigment instead of dull greyscale darkening
    let shaded_target = Vec3::new(
        base.x * (0.48 + 0.52 * shadow_hue.x),
        base.y * (0.48 + 0.52 * shadow_hue.y),
        base.z * (0.48 + 0.52 * shadow_hue.z),
    );
    let mut col = base.lerp(shaded_target, occ * cfg.ao_color_strength);

    // Concave crease deepening + convex ridge wear highlight
    if curvature < -0.06 {
        let cav = (-curvature - 0.06).clamp(0.0, 1.0) * cfg.curvature_strength;
        col = col.lerp(shaded_target, cav * 0.55);
    } else if curvature > 0.10 {
        let ridge = (curvature - 0.10).clamp(0.0, 1.0) * cfg.edge_wear_strength;
        let wear_tint = match shader {
            ShaderType::Metal => hex_to_rgb("#FFF0BF"),
            ShaderType::Jade => hex_to_rgb("#D8FFF4"),
            ShaderType::Skin => hex_to_rgb("#FFEAD8"),
            _ => hex_to_rgb("#F4EFE2"),
        };
        col = col.lerp(wear_tint, (ridge * 0.36).clamp(0.0, 0.38));
    }

    // Subtle grounding dirt tint near base of architectural/prop meshes
    if ground_dirt > 0.01 && cfg.ground_dirt_strength > 0.001 {
        let earth = hex_to_rgb("#3C3D42");
        let mix_t = (ground_dirt * cfg.ground_dirt_strength).clamp(0.0, 0.32);
        col = col.lerp(Vec3::new(base.x * earth.x * 1.4, base.y * earth.y * 1.4, base.z * earth.z * 1.4), mix_t);
    }
    col.clamp01()
}

/// Detect delicate facial/ornament parts that must use fine brushwork outlines to prevent muddy faces.
pub fn is_delicate_detail_part(part: &MeshPart) -> bool {
    if part.material.shader == ShaderType::Skin {
        return true;
    }
    let name = part.name.to_ascii_lowercase();
    name.split(|c: char| !c.is_ascii_alphanumeric()).any(|tok| {
        matches!(
            tok,
            "face" | "eye" | "eyes" | "iris" | "pupil" | "brow" | "brows" | "lash" | "lashes"
                | "mouth" | "lip" | "lips" | "nose" | "blush" | "cheek" | "ear" | "ears"
                | "head" | "ornament" | "jewel" | "gem" | "hairpin"
        )
    })
}

/// Compute per-vertex variable-width Chinese brushwork ink outline weight (`0.35..1.45`).
pub fn compute_vertex_ink_weights(
    part: &MeshPart,
    curvatures: &[f32],
    ao: &[f32],
    cfg: &BakeConfig,
) -> Vec<f32> {
    let n = part.vertices.len();
    if !part.material.outline {
        return vec![0.0; n];
    }
    let delicate = is_delicate_detail_part(part);
    let base_w = if delicate {
        cfg.delicate_ink_weight
    } else if part.material.shader == ShaderType::Hair {
        0.78
    } else {
        cfg.silhouette_ink_weight
    };

    (0..n)
        .map(|i| {
            let curv = curvatures.get(i).copied().unwrap_or(0.0);
            let a = ao.get(i).copied().unwrap_or(1.0);
            let boost = if delicate {
                curv.abs() * 0.08
            } else {
                // Bold calligraphic pressure along sharp ridges & shadowed cloth creases
                curv.max(0.0) * 0.22 + (1.0 - a) * 0.18
            };
            let hi = if delicate { 0.56 } else { 1.42 };
            (base_w + boost).clamp(0.35, hi)
        })
        .collect()
}
