//! Pure-functional 24-slot dynamic local point-light system for 2.5D Guofeng scenes.
//!
//! Automatically harvests warm lantern glow, brazier/furnace firelight, spirit portals,
//! ignited Lv7+ weapon auras, and active combat skill flashes from `SceneDrawRequest`s
//! alongside explicit scene light emitters, ranks them by distance-weighted significance
//! relative to `Camera25D.target`, and packs the top 24 modulated lights into a fixed
//! WebGPU/WebGL2-safe uniform buffer (`@group(3) @binding(3)`).

use bytemuck::{Pod, Zeroable};
use xianforge_core::core::math3d::Vec3;

use crate::render_core::SceneDrawRequest;

/// Hard cap of concurrent local dynamic point lights evaluated in WGSL fragment shaders.
pub const MAX_POINT_LIGHTS: usize = 24;

/// Physical animation profile for a Guofeng local point light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointLightKind {
    Static,
    Lantern,
    Furnace,
    Portal,
    Thunder,
    SpiritWell,
    SkillFlash,
    WeaponAura,
}

/// Pure scene point-light descriptor before per-frame culling & time modulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScenePointLight {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
    pub kind: PointLightKind,
    pub phase: f32,
}

impl ScenePointLight {
    pub fn new(
        position: [f32; 3],
        color: [f32; 3],
        intensity: f32,
        radius: f32,
        kind: PointLightKind,
    ) -> Self {
        let phase = (position[0] * 1.73 + position[2] * 2.41).sin() * 3.14159;
        Self { position, color, intensity, radius, kind, phase }
    }
}

/// GPU-aligned single point light entry (`32 bytes`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Pod, Zeroable)]
pub struct GpuPointLight {
    /// xyz = modulated world position, w = attenuation cutoff radius (> 0.05)
    pub pos_radius: [f32; 4],
    /// rgb = linear light pigment, w = modulated intensity
    pub color_intensity: [f32; 4],
}

/// Fixed 24-slot point-light uniform bound at `@group(3) @binding(3)` (`784 bytes`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PointLightUniform {
    /// x = active_count (0..=24), y = diffuse_gain, z = specular_gain, w = time_sec
    pub params: [f32; 4],
    pub lights: [GpuPointLight; MAX_POINT_LIGHTS],
}

impl Default for PointLightUniform {
    fn default() -> Self {
        Self {
            params: [0.0, 1.0, 0.24, 0.0],
            lights: [GpuPointLight::default(); MAX_POINT_LIGHTS],
        }
    }
}

/// Pure function: infer an automatic local point light from a `SceneDrawRequest`
/// (lantern posts, fire braziers, spirit portals, crystals, pavilions, skill VFX, Lv7 burn aura).
pub fn infer_draw_point_light(req: &SceneDrawRequest) -> Option<ScenePointLight> {
    let id = req.asset_id.as_str();
    let s = req.scale.clamp(0.45, 3.5);
    let [x, y, z] = req.world_pos;

    if id.starts_with("__vfx_fx__:") {
        if id.contains(":barrier") || id.contains(":weather") {
            return None;
        }
        let life = req.vfx_progress.clamp(0.0, 1.0);
        let env = if life <= 0.001 {
            1.0
        } else {
            (life * 5.0).min(1.0) * (1.0 - ((life - 0.55).max(0.0) / 0.45).min(1.0))
        };
        if env <= 0.05 {
            return None;
        }
        let tint = if req.dye_tint[3] > 0.05 {
            [req.dye_tint[0], req.dye_tint[1], req.dye_tint[2]]
        } else {
            [0.36, 0.86, 1.0]
        };
        let intensity = (req.vfx_intensity * 0.68 * env).clamp(0.25, 1.30);
        return Some(ScenePointLight::new(
            [x, y + 0.72 * s, z],
            tint,
            intensity,
            (3.6 * s).clamp(2.4, 5.5),
            PointLightKind::SkillFlash,
        ));
    }

    if id.contains("lantern") || id.contains("lamp") || id.contains("denglong") {
        return Some(ScenePointLight::new(
            [x, y + 1.80 * s, z],
            [1.0, 0.56, 0.20],
            1.35,
            5.2 * s.sqrt(),
            PointLightKind::Lantern,
        ));
    }
    if id.contains("brazier")
        || id.contains("furnace")
        || id.contains("lava_altar")
        || id.contains("incense")
        || id.contains("torch")
    {
        return Some(ScenePointLight::new(
            [x, y + 1.15 * s, z],
            [1.0, 0.42, 0.13],
            1.45,
            5.6 * s.sqrt(),
            PointLightKind::Furnace,
        ));
    }
    if id.contains("portal") || id.contains("celestial_gate") {
        return Some(ScenePointLight::new(
            [x, y + 1.45 * s, z],
            [0.24, 0.86, 1.0],
            1.50,
            6.2 * s.sqrt(),
            PointLightKind::Portal,
        ));
    }
    if id.contains("thunder_pillar") || id.contains("frostfire") {
        let col = if id.contains("thunder") {
            [0.66, 0.42, 1.0]
        } else {
            [0.36, 0.82, 1.0]
        };
        return Some(ScenePointLight::new(
            [x, y + 1.60 * s, z],
            col,
            1.28,
            5.2 * s.sqrt(),
            PointLightKind::Thunder,
        ));
    }
    if id.contains("crystal")
        || id.contains("ice_altar")
        || id.contains("armillary")
        || id.contains("hexagram")
        || id.contains("leyline")
    {
        return Some(ScenePointLight::new(
            [x, y + 1.20 * s, z],
            [0.28, 0.94, 0.80],
            1.15,
            4.8 * s.sqrt(),
            PointLightKind::SpiritWell,
        ));
    }
    if id.contains("inn_house") || id.contains("palace_hall") || id.contains("pavilion") {
        return Some(ScenePointLight::new(
            [x, y + 1.35 * s, z + 0.9 * s],
            [1.0, 0.66, 0.30],
            0.68,
            4.8 * s.sqrt(),
            PointLightKind::Lantern,
        ));
    }
    if req.potential_ignited {
        return Some(ScenePointLight::new(
            [x, y + 0.95, z],
            [1.0, 0.74, 0.30],
            0.82,
            3.2,
            PointLightKind::WeaponAura,
        ));
    }
    None
}

/// Pure function: apply deterministic wind sway, candle flicker, furnace breath, or arcane shimmer.
pub fn modulate_point_light(light: &ScenePointLight, time_sec: f32) -> GpuPointLight {
    let p = light.phase;
    let [mut px, mut py, mut pz] = light.position;
    let mut gain = 1.0f32;

    match light.kind {
        PointLightKind::Static => {}
        PointLightKind::Lantern => {
            px += (time_sec * 1.45 + p).sin() * 0.055;
            pz += (time_sec * 1.12 + p * 1.3).cos() * 0.045;
            gain = 0.92 + 0.06 * (time_sec * 5.2 + p).sin() + 0.04 * (time_sec * 11.7 + p * 2.1).cos();
        }
        PointLightKind::Furnace => {
            py += (time_sec * 2.8 + p).sin() * 0.04;
            gain = 0.84 + 0.14 * (time_sec * 3.1 + p).sin() + 0.08 * (time_sec * 9.4 + p * 1.7).sin();
        }
        PointLightKind::Portal => {
            py += (time_sec * 1.9 + p).sin() * 0.08;
            gain = 0.90 + 0.12 * (time_sec * 2.6 + p).sin();
        }
        PointLightKind::Thunder => {
            let crackle = ((time_sec * 19.0 + p * 3.0).sin() * (time_sec * 7.3 + p).cos()).abs();
            gain = 0.76 + 0.42 * crackle;
        }
        PointLightKind::SpiritWell => {
            gain = 0.92 + 0.08 * (time_sec * 1.6 + p).sin();
        }
        PointLightKind::SkillFlash => {
            gain = 0.94 + 0.10 * (time_sec * 14.0 + p).sin();
        }
        PointLightKind::WeaponAura => {
            gain = 0.88 + 0.14 * (time_sec * 6.4 + p).sin();
        }
    }

    let eff_intensity = (light.intensity * gain).clamp(0.0, 3.0);
    let eff_radius = light.radius.clamp(0.25, 18.0);
    GpuPointLight {
        pos_radius: [px, py, pz, eff_radius],
        color_intensity: [
            light.color[0].clamp(0.0, 2.0),
            light.color[1].clamp(0.0, 2.0),
            light.color[2].clamp(0.0, 2.0),
            eff_intensity,
        ],
    }
}

/// Pure function: collect, distance-prioritize, cull to top 24, and animate all active local point lights.
pub fn collect_scene_point_lights(
    draws: &[SceneDrawRequest],
    extra_lights: &[ScenePointLight],
    focus: Vec3,
    time_sec: f32,
) -> (PointLightUniform, usize) {
    let mut candidates: Vec<(f32, ScenePointLight)> =
        Vec::with_capacity(extra_lights.len() + draws.len().min(32));

    let push_scored = |list: &mut Vec<(f32, ScenePointLight)>, light: ScenePointLight| {
        if light.intensity <= 0.005 || light.radius <= 0.1 {
            return;
        }
        let dx = light.position[0] - focus.x;
        let dy = light.position[1] - focus.y;
        let dz = light.position[2] - focus.z;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        let score = (light.intensity * light.radius) / (1.0 + dist_sq * 0.08);
        list.push((score, light));
    };

    for &light in extra_lights {
        push_scored(&mut candidates, light);
    }
    for req in draws {
        if let Some(light) = infer_draw_point_light(req) {
            push_scored(&mut candidates, light);
        }
    }

    candidates.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.position[0].total_cmp(&b.1.position[0]))
            .then_with(|| a.1.position[2].total_cmp(&b.1.position[2]))
    });

    let active_count = candidates.len().min(MAX_POINT_LIGHTS);
    let mut uniform = PointLightUniform {
        params: [active_count as f32, 1.0, 0.24, time_sec],
        lights: [GpuPointLight::default(); MAX_POINT_LIGHTS],
    };
    for (idx, (_, light)) in candidates.into_iter().take(active_count).enumerate() {
        uniform.lights[idx] = modulate_point_light(&light, time_sec);
    }
    (uniform, active_count)
}
