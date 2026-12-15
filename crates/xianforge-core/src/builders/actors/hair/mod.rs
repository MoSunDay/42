//! Sculpted High-Detail Guofeng 3D Hair Engine (pure functional, zero OOP state).
//!
//! Shared across plain-robe heroes (`build_plain_natural_hair`) and sect-costumed
//! characters/NPCs (`build_styled_hair_core`).

pub mod back_cascades;
pub mod back_updos;
pub mod front_framing;
pub mod front_heroic;
pub mod ornaments;
pub mod strand;

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::ir::{AssetModel, MaterialSpec, MeshPart};
use crate::core::math3d::{compute_vertex_normals, Vec3};
use crate::core::palette::{hex_to_rgb, mix_rgb};

/// Pure immutable mesh buffer carrying custom per-vertex colors.
pub type ColoredMesh = (Vec<Vec3>, Vec<Vec3>, Vec<[u32; 3]>);

/// Luminance-calibrated tonal ramp derived purely from base hair pigment.
#[derive(Debug, Clone, Copy)]
pub struct HairPalette {
    pub base: Vec3,
    pub root: Vec3,
    pub inner: Vec3,
    pub mid_hi: Vec3,
    pub tip: Vec3,
    pub cord: Vec3,
    pub cord_dark: Vec3,
}

/// Pure immutable head/hair geometric context shared across hair builders.
#[derive(Debug, Clone, Copy)]
pub struct HairCtx {
    pub head_c: [f32; 3],
    pub head_r: [f32; 3],
    pub head_scale: f32,
    pub is_female: bool,
    pub pal: HairPalette,
}

/// Derive a rich, luminance-calibrated hair tonal palette (prevents silver blowout & black mud).
pub fn build_hair_palette(base_hex: &str) -> HairPalette {
    let base = hex_to_rgb(base_hex);
    let luma = base.x * 0.299 + base.y * 0.587 + base.z * 0.114;

    let cool_ink = Vec3::new(0.11, 0.12, 0.22);
    let cool_silver_shadow = Vec3::new(0.46, 0.52, 0.68);
    let root = if luma > 0.55 {
        mix_rgb(base, cool_silver_shadow, 0.34)
    } else if luma < 0.18 {
        mix_rgb(base * 0.68, cool_ink, 0.30)
    } else {
        mix_rgb(base * 0.72, cool_ink, 0.20)
    };

    let inner = if luma > 0.55 {
        mix_rgb(base, cool_silver_shadow, 0.44)
    } else {
        mix_rgb(base * 0.60, cool_ink, 0.28)
    };

    let hi_target = if luma > 0.65 {
        Vec3::new(0.95, 0.97, 1.0)
    } else {
        Vec3::new(0.94, 0.92, 0.98)
    };
    let mid_hi = mix_rgb(base, hi_target, if luma > 0.65 { 0.10 } else { 0.18 });
    let tip = if luma > 0.65 {
        mix_rgb(base, Vec3::new(0.86, 0.90, 0.98), 0.12)
    } else {
        mix_rgb(base, hi_target, 0.13)
    };

    HairPalette {
        base,
        root,
        inner,
        mid_hi,
        tip,
        cord: hex_to_rgb("#DDD5C5"),
        cord_dark: hex_to_rgb("#ABA08E"),
    }
}

/// Build immutable `HairCtx` from head center, sculpted radii, palette map, and appearance block.
pub fn make_hair_ctx(
    head_c: [f32; 3],
    head_r: [f32; 3],
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) -> HairCtx {
    let hex = palette.get("hair").map(|s| s.as_str()).unwrap_or("#262130");
    let head_scale = (head_c[1] / 0.175).clamp(0.75, 1.45);
    let is_female = appearance.get_str("gender", "male").eq_ignore_ascii_case("female");
    HairCtx {
        head_c,
        head_r,
        head_scale,
        is_female,
        pal: build_hair_palette(hex),
    }
}

/// Append one colored mesh chunk into an accumulator without sharing vertices (preserves crisp lock normals).
pub fn push_colored(dst: &mut ColoredMesh, src: ColoredMesh) {
    let base_idx = dst.0.len() as u32;
    dst.0.extend(src.0);
    dst.1.extend(src.1);
    dst.2
        .extend(src.2.into_iter().map(|[a, b, c]| [a + base_idx, b + base_idx, c + base_idx]));
}

/// Finalize a `ColoredMesh` into a smooth-shaded `MeshPart` with custom per-vertex colors.
pub fn finalize_hair_part(
    name: impl Into<String>,
    bone: impl Into<String>,
    mesh: ColoredMesh,
    material: MaterialSpec,
) -> MeshPart {
    let (vertices, colors, faces) = mesh;
    let normals = compute_vertex_normals(&vertices, &faces);
    // Generate directional strand UVs: u = azimuth around skull, v = root (0) -> tip (1)
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for v in &vertices {
        min_y = min_y.min(v.y);
        max_y = max_y.max(v.y);
    }
    let y_span = (max_y - min_y).max(1e-4);
    let uvs: Vec<[f32; 2]> = vertices
        .iter()
        .map(|v| {
            let az = v.x.atan2(v.z) / std::f32::consts::TAU + 0.5;
            let v_tip = ((max_y - v.y) / y_span).clamp(0.0, 1.0);
            [az * 3.0, v_tip]
        })
        .collect();
    MeshPart {
        name: name.into(),
        bone: bone.into(),
        vertices,
        normals,
        colors,
        uvs,
        tangents: Vec::new(),
        skin_joints: Vec::new(),
        skin_weights: Vec::new(),
        baked_ao: Vec::new(),
        ink_weights: Vec::new(),
        faces,
        material,
        visible_anims: None,
        visible_phase: None,
    }
}

/// Build complete sculpted natural hair for plain-robe heroes (`plain_hair.rs`).
pub fn build_plain_natural_hair(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) {
    let ctx = make_hair_ctx(head_c, head_r, palette, appearance);
    let style = appearance.get_str("hair_style", "high_ponytail").to_lowercase();
    build_styled_hair_core(model, &ctx, &style, palette, true);
}

/// Shared sculpted hair builder used by both plain-robe heroes (`with_plain_ties = true`)
/// and costumed sect heroes/NPCs (`with_plain_ties = false`, where sect crowns/hairpins layer cleanly on top).
pub fn build_styled_hair_core(
    model: &mut AssetModel,
    ctx: &HairCtx,
    style: &str,
    palette: &BTreeMap<String, String>,
    with_plain_ties: bool,
) {
    let mat_hair = MaterialSpec::hair("hair");
    let mat_cord = MaterialSpec::cloth("hair_cord");

    let cap_mesh = strand::make_sculpted_hair_cap(ctx, style);
    model.add_part(finalize_hair_part("hair_cap", "head", cap_mesh, mat_hair.clone()));

    if style != "merchant_cap" {
        front_framing::build_front_and_side_locks(model, ctx, style, &mat_hair);
    }

    back_cascades::build_back_and_crown_style(
        model,
        ctx,
        style,
        palette,
        &mat_hair,
        &mat_cord,
        with_plain_ties,
    );

    for orn in ornaments::build_guofeng_hair_jewels(ctx, style, palette, with_plain_ties) {
        model.add_part(orn);
    }
}
