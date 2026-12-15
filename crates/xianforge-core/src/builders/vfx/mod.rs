//! Standalone Animated 3D->2.5D Turn-Based Skill & Passive VFX Builder (34 Distinct Guofeng VFX).
//!
//! Covers all 26 active class skills (24 core + 2 Jishi talent branches), 4 class passive triggers,
//! and 4 combat status aura loops with layered additive-glow cores + alpha-blended ink/shell layers
//! and smooth 16-20 frame ease curves.

mod auras;
mod jishi;
mod life_craft_vfx;
mod lingxu;
mod pet_capture_vfx;
mod pet_vfx;
mod tianjian;
mod xuanlei;

use std::collections::BTreeMap;
use std::f32::consts::PI;

use crate::core::anim_events::AnimEvent;
use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AnimationClip, AssetModel, BonePose, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::motion_spec::parse_combat_motion_spec;
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{make_box, make_tube, xform_verts};

use super::append_extra_parts;

pub(super) struct VfxCtx {
    pub c_pri: Vec3,
    pub c_sec: Vec3,
    pub c_core: Vec3,
    pub c_acc: Vec3,
    pub mat_glow: MaterialSpec,
    pub mat_aura: MaterialSpec,
    pub mat_solid: MaterialSpec,
    pub mat_shell: MaterialSpec,
    pub mat_ink: MaterialSpec,
    pub n_frames: usize,
}

/// Smooth ease-out cubic curve for energetic impact bursts.
#[inline]
pub(super) fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Curved crescent blade slash arc with sharp calligraphic tapering at both tips.
pub(super) fn make_crescent_arc(
    radius: f32,
    width: f32,
    arc_start_deg: f32,
    arc_end_deg: f32,
    tilt_y: f32,
    segs: usize,
) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let segs = segs.max(6);
    let a0 = arc_start_deg.to_radians();
    let a1 = arc_end_deg.to_radians();
    let mut verts = Vec::with_capacity((segs + 1) * 2);
    let mut faces = Vec::with_capacity(segs * 2);
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let a = a0 + (a1 - a0) * u;
        let (sa, ca) = a.sin_cos();
        let taper = (u * PI).sin().powf(0.55).max(0.06);
        let r_in = (radius - width * 0.45 * taper).max(0.05);
        let r_out = radius + width * 0.55 * taper;
        let y = (u - 0.5) * tilt_y;
        verts.push(Vec3::new(ca * r_in, y - 0.03 * taper, sa * r_in));
        verts.push(Vec3::new(ca * r_out, y + 0.03 * taper, sa * r_out));
    }
    for i in 0..segs as u32 {
        let k = i * 2;
        faces.push([k, k + 1, k + 3]);
        faces.push([k, k + 3, k + 2]);
    }
    (verts, faces)
}

/// Add a multi-petal blooming lotus tier on the given bone.
#[allow(clippy::too_many_arguments)]
pub(super) fn add_lotus_tier(
    model: &mut AssetModel,
    prefix: &str,
    bone: &str,
    count: usize,
    base_angle_deg: f32,
    r_mid: f32,
    r_tip: f32,
    h_mid: f32,
    h_tip: f32,
    w_mid: f32,
    col_base: Vec3,
    col_tip: Vec3,
    mat: &MaterialSpec,
) {
    for i in 0..count {
        let a = (base_angle_deg + (i as f32) * (360.0 / count as f32)).to_radians();
        let (sa, ca) = a.sin_cos();
        let (v, f) = make_tube(
            &[
                Vec3::new(0.04 * ca, 0.0, 0.04 * sa),
                Vec3::new(r_mid * ca, h_mid, r_mid * sa),
                Vec3::new(r_tip * ca, h_tip, r_tip * sa),
            ],
            &[w_mid * 0.48, w_mid, w_mid * 0.14],
            8,
            3,
            0.48,
            true,
        );
        model.add_part(make_mesh_part(
            format!("{prefix}_{i}"),
            bone,
            v,
            f,
            col_base,
            mat.clone(),
            0.0,
            Some(col_tip),
            false,
        ));
    }
}

/// Add a forked jagged lightning trunk + secondary side branches.
#[allow(clippy::too_many_arguments)]
pub(super) fn add_forked_lightning(
    model: &mut AssetModel,
    prefix: &str,
    bone: &str,
    top: Vec3,
    bot: Vec3,
    jitter: f32,
    radius: f32,
    c_core: Vec3,
    c_halo: Vec3,
    mat_core: &MaterialSpec,
    mat_halo: &MaterialSpec,
) {
    let steps = 6usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let base = top.lerp(bot, u);
        let j = if i == 0 || i == steps { 0.0 } else { jitter };
        let ox = ((i as f32 * 2.91 + top.x * 3.1).sin()) * j;
        let oz = ((i as f32 * 4.13 + top.z * 2.7).cos()) * j;
        pts.push(Vec3::new(base.x + ox, base.y, base.z + oz));
    }
    let r_core = [radius, radius * 0.92, radius * 0.84, radius * 0.76, radius * 0.68, radius * 0.58, radius * 0.44];
    let r_halo = r_core.map(|r| r * 1.75);
    let (v, f) = make_tube(&pts, &r_core, 6, 1, 1.0, true);
    model.add_part(make_mesh_part(format!("{prefix}_core"), bone, v, f, c_core, mat_core.clone(), 0.0, None, false));
    let (v, f) = make_tube(&pts, &r_halo, 6, 1, 1.0, true);
    model.add_part(make_mesh_part(format!("{prefix}_halo"), bone, v, f, c_halo, mat_halo.clone(), 0.0, None, false));

    // Add 2 crisp offshoot branches from upper/mid joints
    for (bi, &(idx, dx, dz)) in [(2usize, 0.28f32, -0.18f32), (4, -0.24, 0.20)].iter().enumerate() {
        let p0 = pts[idx];
        let p1 = Vec3::new(p0.x + dx * 0.55, p0.y - 0.18, p0.z + dz * 0.55);
        let p2 = Vec3::new(p0.x + dx, p0.y - 0.42, p0.z + dz);
        let (v, f) = make_tube(&[p0, p1, p2], &[radius * 0.52, radius * 0.34, radius * 0.14], 5, 1, 1.0, true);
        model.add_part(make_mesh_part(format!("{prefix}_br_{bi}"), bone, v, f, c_core, mat_halo.clone(), 0.0, None, false));
    }
}

/// Add an inscribed Daoist talisman tablet with central rune strokes.
#[allow(clippy::too_many_arguments)]
pub(super) fn add_talisman_tablet(
    model: &mut AssetModel,
    prefix: &str,
    bone: &str,
    offset: [f32; 3],
    rot_deg: [f32; 3],
    scale: f32,
    c_paper: Vec3,
    c_rune: Vec3,
    mat_paper: &MaterialSpec,
    mat_rune: &MaterialSpec,
) {
    let (v, f) = make_box(0.24 * scale, 0.52 * scale, 0.022 * scale, [0.0; 3], 0.006);
    let v = xform_verts(v, offset, rot_deg, [1.0; 3]);
    model.add_part(make_mesh_part(format!("{prefix}_paper"), bone, v, f, c_paper, mat_paper.clone(), 0.0, None, false));
    for (i, ry) in [0.14f32, 0.0, -0.14].iter().enumerate() {
        let (v, f) = make_box(0.15 * scale, 0.036 * scale, 0.030 * scale, [0.0, *ry * scale, 0.0], 0.0);
        let v = xform_verts(v, offset, rot_deg, [1.0; 3]);
        model.add_part(make_mesh_part(format!("{prefix}_h_{i}"), bone, v, f, c_rune, mat_rune.clone(), 0.0, None, false));
    }
    let (v, f) = make_box(0.038 * scale, 0.38 * scale, 0.030 * scale, [0.0; 3], 0.0);
    let v = xform_verts(v, offset, rot_deg, [1.0; 3]);
    model.add_part(make_mesh_part(format!("{prefix}_v"), bone, v, f, c_rune, mat_rune.clone(), 0.0, None, false));
}

pub fn build_vfx(bp: &Value) -> Result<AssetModel, String> {
    if let Some(graph) = crate::vfx_graph::parse_vfx_graph_blueprint(bp)? {
        let mut model = crate::vfx_graph::compile_vfx_graph_to_model(bp, &graph)?;
        let pal = model.palette.clone();
        append_extra_parts(&mut model, bp, &pal);
        return Ok(model);
    }
    let asset_id = bp.get_str("id", "vfx_unknown");
    let name = bp.get_str("name", &asset_id);
    let cfg = bp.get("vfx").cloned().unwrap_or_else(Value::empty_map);
    let vtype = cfg.get_str("type", "fire_lotus").to_lowercase();

    let mut palette: BTreeMap<String, String> = [
        ("primary", "#FF6B35"),
        ("secondary", "#FFD166"),
        ("core", "#FFF7D6"),
        ("accent", "#F43F5E"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
    .collect();
    if let Some(pm) = bp.get("palette").and_then(|v| v.as_map()) {
        for (k, v) in pm {
            if let Some(s) = v.as_str() {
                palette.insert(k.clone(), s.to_string());
            }
        }
    }

    let n_frames = cfg.get_i64("frames", 18).clamp(4, 32) as usize;
    let base_fps = cfg.get_i64("fps", 16).clamp(1, 30) as u32;
    let motion_spec = parse_combat_motion_spec(bp)?;
    let fps = if motion_spec.explicit_duration {
        ((n_frames as f32 / motion_spec.duration_sec.max(0.20)).round() as u32).clamp(4, 60)
    } else {
        base_fps
    };
    let glow_k = motion_spec.glow_intensity;
    let scale_k = motion_spec.scale;

    // Dual-layer VFX materials (modulated by `vfx.glow_intensity` tuning slider):
    // - mat_glow / mat_aura (emissive >= 0.72, opacity < 0.99) -> Pass 5 Additive Glow!
    // - mat_solid / mat_shell / mat_ink (opacity == 1.0 or emissive < 0.72) -> Pass 4 Alpha Translucent!
    let ctx = VfxCtx {
        c_pri: hex_to_rgb(&palette["primary"]),
        c_sec: hex_to_rgb(&palette["secondary"]),
        c_core: hex_to_rgb(&palette["core"]),
        c_acc: hex_to_rgb(&palette["accent"]),
        mat_glow: MaterialSpec::glow("vfx_glow", (0.96 * glow_k).clamp(0.72, 3.0), 0.86, true),
        mat_aura: MaterialSpec::glow("vfx_aura", (0.84 * glow_k).clamp(0.72, 2.5), 0.42, true),
        mat_solid: MaterialSpec::glow("vfx_solid", (0.78 * glow_k).clamp(0.35, 2.4), 1.0, false),
        mat_shell: MaterialSpec::glow("vfx_shell", (0.62 * glow_k).clamp(0.25, 0.71), 0.36, true),
        mat_ink: MaterialSpec::glow("vfx_ink", (0.38 * glow_k).clamp(0.18, 0.70), 0.56, true),
        n_frames,
    };

    let mut model = AssetModel::new(asset_id, name, "vfx");
    model.description = bp.get_str("description", "");
    model.palette = palette.clone();
    let mut base_render = Value::empty_map();
    base_render.insert("shadow", Value::Bool(false));
    base_render.insert("vfx_scale", Value::Float(scale_k as f64));
    base_render.insert("glow_intensity", Value::Float(glow_k as f64));
    base_render.insert("particle_density", Value::Float(motion_spec.particle_density as f64));
    base_render.insert("shake_amp", Value::Float(motion_spec.feel.shake_amp as f64));
    model.render_meta = if let Some(r) = bp.get("render") {
        base_render.deep_merge(r)
    } else {
        base_render
    };
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    if let Some(root_bone) = model.bones.get_mut("root") {
        root_bone.rest_scale = [scale_k, scale_k, scale_k];
    }

    let mut poses: Vec<BTreeMap<String, BonePose>> = Vec::with_capacity(n_frames);
    let handled = lingxu::build_lingxu_vfx(&vtype, &mut model, &ctx, &mut poses)
        || tianjian::build_tianjian_vfx(&vtype, &mut model, &ctx, &mut poses)
        || xuanlei::build_xuanlei_vfx(&vtype, &mut model, &ctx, &mut poses)
        || jishi::build_jishi_vfx(&vtype, &mut model, &ctx, &mut poses)
        || auras::build_aura_vfx(&vtype, &mut model, &ctx, &mut poses)
        || pet_vfx::build_pet_vfx(&vtype, &mut model, &ctx, &mut poses)
        || pet_capture_vfx::build_pet_capture_vfx(&vtype, &mut model, &ctx, &mut poses)
        || life_craft_vfx::build_life_craft_vfx(&vtype, &mut model, &ctx, &mut poses);
    if !handled {
        return Err(format!("Unsupported VFX type: '{vtype}'"));
    }

    append_extra_parts(&mut model, bp, &palette);
    let mut play_events = vec![
        AnimEvent::vfx_cue(0.0, "anticipation"),
        AnimEvent::vfx_cue(0.25, "travel"),
        AnimEvent::hit_frame(0.50, 0),
        AnimEvent::vfx_cue(0.75, "afterglow"),
    ];
    if motion_spec.feel.hitstop_ms > 0 {
        play_events.push(AnimEvent::hitstop_cue(0.50, motion_spec.feel.hitstop_ms));
    }
    if motion_spec.feel.shake_amp > 0.001 {
        play_events.push(AnimEvent::camera_impulse(
            0.50,
            motion_spec.feel.shake_amp,
            motion_spec.feel.camera_roll_deg,
        ));
    }
    model.motion_spec = Some(motion_spec);
    model.animations.insert(
        "play".into(),
        AnimationClip::new("play", fps, true, poses).with_events(play_events),
    );
    Ok(model)
}
