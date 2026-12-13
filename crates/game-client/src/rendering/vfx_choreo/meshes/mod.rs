//! Synthetic procedural GPU VFX mesh compiler (`__vfx_fx__:<kind>:<variant>`).

mod fx;
pub mod lightning_pillar;
mod shapes;

use crate::render_core::CompiledMeshData;

pub use lightning_pillar::{
    build_world_branched_lightning_mesh, LIGHTNING_JITTER_INTERVAL_SEC, LIGHTNING_JITTER_SEEDS,
};

fn parse_jitter_seed(variant: &str, prefix: &str) -> Option<u32> {
    if variant == prefix {
        return Some(0);
    }
    variant
        .strip_prefix(prefix)
        .and_then(|s| s.strip_prefix("_s"))
        .and_then(|n| n.parse::<u32>().ok())
}

/// Compile a synthetic procedural GPU VFX mesh for `ProceduralMeshCache`.
///
/// Supported spec keys (after stripping `"__vfx_fx__:"`):
/// - `circle:<bagua|lotus|thunder|sword|afterglow|crack_phys|crack_thunder|crack_frost>` (Shader 13)
/// - `slash:<crescent|cross|thrust|wave>` (Shader 9, Guofeng ink-wash dry-brush razor + ink wake)
/// - `barrier:<dome|prism|ring>` (Shader 12, Translucent interior + Additive Fresnel shell)
/// - `burst:<sparks|petals|thunder|shards|feathers|heal>` (Shader 14, 48 GPU burst billboards)
/// - `orb:<fire|thunder|seal|jade|blade>` (Shader 5 + Shader 9 tail, Additive)
/// - `beam:<lightning[_s0..7]|chain[_s0..7]|holy|pillar|revive|summon|blade_drop>`
pub fn compile_synthetic_vfx_mesh(spec: &str) -> Result<CompiledMeshData, String> {
    let mut parts = spec.splitn(2, ':');
    let kind = parts.next().unwrap_or("");
    let variant = parts.next().unwrap_or("default");
    match kind {
        "circle" => Ok(shapes::build_magic_circle_mesh(spec, variant)),
        "slash" => Ok(shapes::build_slash_ribbon_mesh(spec, variant)),
        "barrier" => Ok(shapes::build_fresnel_barrier_mesh(spec, variant)),
        "burst" => Ok(fx::build_burst_particles_mesh(spec, variant)),
        "orb" => Ok(fx::build_energy_orb_mesh(spec, variant)),
        "spark" => Ok(fx::build_hit_spark_cross_mesh(spec)),
        "beam" => {
            if let Some(seed) = parse_jitter_seed(variant, "lightning") {
                Ok(lightning_pillar::build_branched_lightning_mesh(spec, false, seed))
            } else if let Some(seed) = parse_jitter_seed(variant, "chain") {
                Ok(lightning_pillar::build_branched_lightning_mesh(spec, true, seed))
            } else if matches!(variant, "holy" | "pillar" | "revive" | "summon") {
                Ok(lightning_pillar::build_volumetric_pillar_mesh(spec, variant))
            } else {
                Ok(fx::build_sky_beam_mesh(spec, variant))
            }
        }
        _ => Err(format!("Unsupported synthetic VFX mesh spec: '__vfx_fx__:{spec}'")),
    }
}
