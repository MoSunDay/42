//! Pure-Rust Build/Load-Time Asset Geometry Baker (`AO`, `Curvature`, `Ground Dirt`, `Ink Weight`).
//!
//! Runs deterministically once per compiled `AssetModel`, elevating procedural meshes into
//! hand-painted stylized Guofeng art with zero per-frame GPU overhead.

pub mod ao_bake;
pub mod curvature_ink;

use crate::core::ir::{AssetModel, MeshPart};

use self::ao_bake::{compute_part_ao_and_ground, AoSpatialGrid};
use self::curvature_ink::{
    apply_guofeng_bake_to_color, compute_vertex_curvatures, compute_vertex_ink_weights,
};

/// Tunable pure-data configuration driving the Guofeng geometry baker.
#[derive(Debug, Clone, Copy)]
pub struct BakeConfig {
    /// Local hemisphere occlusion sampling radius in model units.
    pub ao_radius: f32,
    /// Strength of hemisphere occlusion accumulation (`0.0..=1.5`).
    pub ao_strength: f32,
    /// Minimum AO brightness floor so shadows stay luminous & readable.
    pub min_ao: f32,
    /// Strength of hue-shifted AO pigment mixing into vertex colors.
    pub ao_color_strength: f32,
    /// Strength of concave cavity darkening.
    pub curvature_strength: f32,
    /// Strength of convex ridge edge-wear highlight.
    pub edge_wear_strength: f32,
    /// Vertical height band above `min_y` receiving subtle grounding contact tint.
    pub ground_band: f32,
    /// Strength of subtle grounding tint near model base.
    pub ground_dirt_strength: f32,
    /// Base calligraphic ink weight for bold cloth/architecture silhouettes.
    pub silhouette_ink_weight: f32,
    /// Converged fine ink weight for faces, eyes, and delicate jewelry (prevents muddy faces).
    pub delicate_ink_weight: f32,
}

impl Default for BakeConfig {
    fn default() -> Self {
        Self {
            ao_radius: 0.42,
            ao_strength: 0.78,
            min_ao: 0.36,
            ao_color_strength: 0.85,
            curvature_strength: 0.65,
            edge_wear_strength: 0.58,
            ground_band: 0.24,
            ground_dirt_strength: 0.22,
            silhouette_ink_weight: 1.12,
            delicate_ink_weight: 0.44,
        }
    }
}

/// Summary diagnostics emitted after baking an `AssetModel`.
#[derive(Debug, Clone, Copy, Default)]
pub struct BakedModelStats {
    pub baked_parts: usize,
    pub baked_vertices: usize,
    pub min_ao: f32,
    pub avg_ao: f32,
    pub min_ink_weight: f32,
    pub max_ink_weight: f32,
}

/// Pure function: return a new `AssetModel` with baked AO, curvature edge-wear, ground dirt,
/// and per-vertex Guofeng variable-width ink outline weights populated on every part.
pub fn bake_asset_model(model: &AssetModel, cfg: &BakeConfig) -> (AssetModel, BakedModelStats) {
    let mut cloned = model.clone();
    let stats = bake_asset_model_in_place(&mut cloned, cfg);
    (cloned, stats)
}

/// Bake AO, curvature edge-wear, ground tint, and calligraphic ink weights onto `model`.
pub fn bake_asset_model_in_place(model: &mut AssetModel, cfg: &BakeConfig) -> BakedModelStats {
    if model.parts.is_empty() {
        return BakedModelStats::default();
    }
    let (bmin, _) = model.rest_bounds();
    let grid = AoSpatialGrid::build(&model.parts, cfg.ao_radius);
    let ground_strength = if model.category == "scene" {
        cfg.ground_dirt_strength
    } else {
        cfg.ground_dirt_strength * 0.35
    };
    let effective_cfg = BakeConfig { ground_dirt_strength: ground_strength, ..*cfg };

    let mut stats = BakedModelStats {
        baked_parts: 0,
        baked_vertices: 0,
        min_ao: 1.0,
        avg_ao: 0.0,
        min_ink_weight: f32::INFINITY,
        max_ink_weight: 0.0,
    };
    let mut ao_sum = 0.0f64;

    for part in &mut model.parts {
        bake_part_with_grid(part, &grid, bmin.y, &effective_cfg);
        stats.baked_parts += 1;
        stats.baked_vertices += part.vertices.len();
        for &a in &part.baked_ao {
            stats.min_ao = stats.min_ao.min(a);
            ao_sum += a as f64;
        }
        for &iw in &part.ink_weights {
            if iw > 0.0 {
                stats.min_ink_weight = stats.min_ink_weight.min(iw);
                stats.max_ink_weight = stats.max_ink_weight.max(iw);
            }
        }
    }

    if stats.baked_vertices > 0 {
        stats.avg_ao = (ao_sum / stats.baked_vertices as f64) as f32;
    }
    if !stats.min_ink_weight.is_finite() {
        stats.min_ink_weight = 0.0;
    }
    stats
}

fn bake_part_with_grid(part: &mut MeshPart, grid: &AoSpatialGrid, model_min_y: f32, cfg: &BakeConfig) {
    let n = part.vertices.len();
    if n == 0 {
        return;
    }
    let (ao, ground_dirt) = compute_part_ao_and_ground(
        part,
        grid,
        model_min_y,
        cfg.ao_strength,
        cfg.min_ao,
        cfg.ground_band,
    );
    let curvatures = compute_vertex_curvatures(part);
    let ink_weights = compute_vertex_ink_weights(part, &curvatures, &ao, cfg);

    if !part.material.unlit {
        for i in 0..n {
            if let Some(col) = part.colors.get_mut(i) {
                *col = apply_guofeng_bake_to_color(
                    *col,
                    part.material.shader,
                    ao[i],
                    curvatures[i],
                    ground_dirt[i],
                    cfg,
                );
            }
        }
    }

    part.baked_ao = ao;
    part.ink_weights = ink_weights;
}
