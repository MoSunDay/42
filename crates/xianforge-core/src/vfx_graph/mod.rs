//! Unified Declarative `vfx_graph` DSL Engine (100% Single-Source for Offline & Live GPU VFX).

pub mod emitters;

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::anim_events::AnimEvent;
use crate::core::data::{parse_yaml, Value};
use crate::core::ir::{make_mesh_part, AnimationClip, AssetModel, BonePose, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::motion_spec::parse_combat_motion_spec;
use crate::core::primitives::{make_box, make_tube, xform_verts};

pub use emitters::{
    parse_color_ramp_value, parse_curve_value, parse_emitter_from_value, resolve_color_token,
    ColorRamp, ColorRampStop, KeyframeCurve, KeyframePoint, VfxAnchorSpace, VfxBlendMode,
    VfxEmitterSpec, VfxParticleShape, VfxPhaseTag,
};

pub const MAX_TRACK_PARTICLES: u16 = 128;
pub const MAX_GRAPH_PARTICLES: u32 = 512;
pub const MAX_BLOOM_WEIGHT: f32 = 1.5;

/// One declarative track inside a `vfx_graph` timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct VfxTrack {
    pub name: String,
    pub phase: VfxPhaseTag,
    pub anchor: VfxAnchorSpace,
    pub start_sec: f32,
    pub duration_sec: f32,
    pub blend: VfxBlendMode,
    /// Independent selective bloom weight in `[0.0, 1.5]` (`0.0` = pure dark ink / non-bloom).
    pub bloom_weight: f32,
    pub emitter: VfxEmitterSpec,
}

/// Complete declarative multi-track VFX graph blueprint.
#[derive(Debug, Clone, PartialEq)]
pub struct VfxGraphBlueprint {
    pub id: String,
    pub name: String,
    pub duration_sec: f32,
    pub fps: u32,
    pub frames: usize,
    pub tracks: Vec<VfxTrack>,
}

fn extract_palette(bp: &Value) -> BTreeMap<String, String> {
    let mut pal = BTreeMap::from([
        ("primary".into(), "#38BDF8".into()),
        ("secondary".into(), "#F5C445".into()),
        ("core".into(), "#F0F9FF".into()),
        ("accent".into(), "#818CF8".into()),
    ]);
    if let Some(m) = bp.get("palette").and_then(Value::as_map) {
        for (k, v) in m {
            if let Some(s) = v.as_str() { pal.insert(k.clone(), s.to_string()); }
        }
    }
    pal
}

/// Validate a parsed [`VfxGraphBlueprint`] against timeline, particle, and bloom-budget invariants.
pub fn validate_vfx_graph(graph: &VfxGraphBlueprint) -> Result<(), String> {
    if graph.duration_sec <= 0.0 || !graph.duration_sec.is_finite() {
        return Err(format!("vfx_graph '{}' duration_sec must be > 0", graph.id));
    }
    if graph.tracks.is_empty() {
        return Err(format!("vfx_graph '{}' must declare at least 1 track", graph.id));
    }
    let mut total_particles: u32 = 0;
    for (idx, tr) in graph.tracks.iter().enumerate() {
        if tr.start_sec < 0.0 || !tr.start_sec.is_finite() {
            return Err(format!("track[{idx}] '{}' invalid start_sec={}", tr.name, tr.start_sec));
        }
        if tr.duration_sec <= 0.0 || !tr.duration_sec.is_finite() {
            return Err(format!("track[{idx}] '{}' invalid duration_sec={}", tr.name, tr.duration_sec));
        }
        if !(0.0..=MAX_BLOOM_WEIGHT).contains(&tr.bloom_weight) || !tr.bloom_weight.is_finite() {
            return Err(format!("track[{idx}] '{}' bloom_weight={} outside [0, {MAX_BLOOM_WEIGHT}]", tr.name, tr.bloom_weight));
        }
        if let VfxEmitterSpec::Particles { count, .. } = tr.emitter {
            if count == 0 || count > MAX_TRACK_PARTICLES {
                return Err(format!("track[{idx}] '{}' particle count={count} outside 1..={MAX_TRACK_PARTICLES}", tr.name));
            }
            total_particles += count as u32;
        }
    }
    if total_particles > MAX_GRAPH_PARTICLES {
        return Err(format!("vfx_graph '{}' total particles {total_particles} exceeds {MAX_GRAPH_PARTICLES}", graph.id));
    }
    Ok(())
}

/// Parse optional `vfx_graph:` section from a blueprint `Value` (`Ok(None)` for legacy `vfx:` blueprints).
pub fn parse_vfx_graph_blueprint(bp: &Value) -> Result<Option<VfxGraphBlueprint>, String> {
    let Some(vg) = bp.get("vfx_graph") else { return Ok(None); };
    let id = bp.get_str("id", "vfx_graph_unnamed");
    let name = bp.get_str("name", &id);
    let palette = extract_palette(bp);
    let legacy = bp.get("vfx");
    let frames = vg.get_i64("frames", legacy.map_or(18, |v| v.get_i64("frames", 18))).clamp(4, 32) as usize;
    let fps = vg.get_i64("fps", legacy.map_or(18, |v| v.get_i64("fps", 18))).clamp(4, 60) as u32;
    let duration_sec = vg.get_f32("duration_sec", frames as f32 / fps as f32);
    let seq = vg.get("tracks").and_then(Value::as_seq).ok_or_else(|| format!("vfx_graph '{id}' missing tracks"))?;
    let mut tracks = Vec::with_capacity(seq.len());
    for (idx, item) in seq.iter().enumerate() {
        let blend = VfxBlendMode::parse(&item.get_str("blend", "additive"))?;
        let def_bloom = match blend {
            VfxBlendMode::PremulInk => 0.0,
            VfxBlendMode::Alpha => 0.35,
            VfxBlendMode::Additive => 0.85,
        };
        tracks.push(VfxTrack {
            name: item.get_str("name", &format!("track_{idx}")),
            phase: VfxPhaseTag::parse(&item.get_str("phase", "impact"))?,
            anchor: VfxAnchorSpace::parse(&item.get_str("anchor", "target"))?,
            start_sec: item.get_f32("start_sec", 0.0),
            duration_sec: item.get_f32("duration_sec", 0.35),
            blend,
            bloom_weight: item.get_f32("bloom_weight", def_bloom),
            emitter: parse_emitter_from_value(item, &palette)?,
        });
    }
    let graph = VfxGraphBlueprint { id, name, duration_sec, fps, frames, tracks };
    validate_vfx_graph(&graph)?;
    Ok(Some(graph))
}

/// Parse a standalone YAML document containing a `vfx_graph:` definition.
pub fn parse_vfx_graph_yaml(yaml: &str) -> Result<VfxGraphBlueprint, String> {
    let val = parse_yaml(yaml)?;
    parse_vfx_graph_blueprint(&val)?.ok_or_else(|| "YAML missing top-level 'vfx_graph' block".into())
}

fn material_for_track(tr: &VfxTrack, idx: usize) -> MaterialSpec {
    let tag = format!("vg_mat_{idx}");
    match tr.blend {
        VfxBlendMode::PremulInk => MaterialSpec::glow(&tag, (0.28 + tr.bloom_weight * 0.25).clamp(0.18, 0.65), 0.78, true),
        VfxBlendMode::Alpha => MaterialSpec::glow(&tag, (0.42 + tr.bloom_weight * 0.25).clamp(0.25, 0.71), 0.62, true),
        VfxBlendMode::Additive => MaterialSpec::glow(&tag, (0.74 + tr.bloom_weight * 0.95).clamp(0.72, 2.35), 0.84, true),
    }
}

fn make_ring_mesh(r_in: f32, r_out: f32, y: f32, segs: usize) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let segs = segs.max(8);
    let mut verts = Vec::with_capacity((segs + 1) * 2);
    let mut faces = Vec::with_capacity(segs * 2);
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * TAU;
        verts.push(Vec3::new(a.cos() * r_in, y, a.sin() * r_in));
        verts.push(Vec3::new(a.cos() * r_out, y, a.sin() * r_out));
        if i < segs {
            let b = (i * 2) as u32;
            faces.push([b, b + 1, b + 3]);
            faces.push([b, b + 3, b + 2]);
        }
    }
    (verts, faces)
}

/// Compile a [`VfxGraphBlueprint`] directly into an offline animated 3D [`AssetModel`] (`play` clip),
/// guaranteeing Studio preview, exported icons/GIFs, and live GPU playback share 100% single-source truth.
pub fn compile_vfx_graph_to_model(bp: &Value, graph: &VfxGraphBlueprint) -> Result<AssetModel, String> {
    validate_vfx_graph(graph)?;
    let motion_spec = parse_combat_motion_spec(bp)?;
    let mut model = AssetModel::new(&graph.id, &graph.name, "vfx");
    model.description = bp.get_str("description", "");
    model.palette = extract_palette(bp);
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);

    let mut base_render = Value::empty_map();
    base_render.insert("shadow", Value::Bool(false));
    base_render.insert("vfx_graph", Value::Bool(true));
    model.render_meta = if let Some(r) = bp.get("render") { base_render.deep_merge(r) } else { base_render };

    let mut poses: Vec<BTreeMap<String, BonePose>> = (0..graph.frames).map(|_| BTreeMap::new()).collect();
    let mut events = vec![
        AnimEvent::vfx_cue(0.0, "anticipation"),
        AnimEvent::vfx_cue(0.25, "release"),
        AnimEvent::hit_frame(0.50, 0),
        AnimEvent::vfx_cue(0.78, "afterglow"),
    ];

    for (idx, tr) in graph.tracks.iter().enumerate() {
        let bid = format!("vg_{idx}");
        model.add_bone(&bid, Some("root"), [0.0; 3], [0.0; 3]);
        let mat = material_for_track(tr, idx);

        match &tr.emitter {
            VfxEmitterSpec::GroundDecal { radius_curve, color_ramp, .. } => {
                let r = radius_curve.eval(0.5).max(0.25);
                let c = color_ramp.eval(0.2);
                let (v, f) = make_ring_mesh(r * 0.62, r, 0.04, 18);
                model.add_part(make_mesh_part(&bid, &bid, v, f, Vec3::new(c[0], c[1], c[2]), mat, 0.0, None, false));
            }
            VfxEmitterSpec::InkRibbon { width_curve, radius, tilt_deg, color_ramp, .. } => {
                let w = width_curve.eval(0.5).max(0.08);
                let c = color_ramp.eval(0.35);
                let (v, f) = make_ring_mesh((radius - w * 0.5).max(0.1), radius + w * 0.5, 0.72, 14);
                let v = xform_verts(v, [0.0; 3], [*tilt_deg, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(&bid, &bid, v, f, Vec3::new(c[0], c[1], c[2]), mat, 0.0, None, false));
            }
            VfxEmitterSpec::Shockwave { inner_radius, outer_radius_curve, tilt_deg, color_ramp, .. } => {
                let r_out = outer_radius_curve.eval(0.6).max(inner_radius + 0.12);
                let c = color_ramp.eval(0.25);
                let (v, f) = make_ring_mesh(*inner_radius, r_out, 0.65, 20);
                let v = xform_verts(v, [0.0; 3], [*tilt_deg, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(&bid, &bid, v, f, Vec3::new(c[0], c[1], c[2]), mat, 0.0, None, false));
            }
            VfxEmitterSpec::BranchLightning { branches, width, height, color_ramp, .. } => {
                let c = color_ramp.eval(0.15);
                let (mut all_v, mut all_f) = (Vec::new(), Vec::new());
                for b in 0..(*branches).min(6) {
                    let off = (b as f32 - (*branches as f32 - 1.0) * 0.5) * 0.32;
                    let (v, f) = make_tube(
                        &[Vec3::new(off * 0.4, *height, 0.0), Vec3::new(off, 0.05, 0.0)],
                        &[*width, *width * 0.4], 6, 1, 1.0, true,
                    );
                    let base = all_v.len() as u32;
                    all_v.extend(v);
                    all_f.extend(f.into_iter().map(|tri| [tri[0] + base, tri[1] + base, tri[2] + base]));
                }
                model.add_part(make_mesh_part(&bid, &bid, all_v, all_f, Vec3::new(c[0], c[1], c[2]), mat, 0.0, None, false));
            }
            VfxEmitterSpec::Particles { count, size_curve, color_ramp, .. } => {
                let c = color_ramp.eval(0.25);
                let sz = size_curve.eval(0.3).clamp(0.05, 0.45);
                let (mut all_v, mut all_f) = (Vec::new(), Vec::new());
                let n = (*count as usize).min(12);
                for k in 0..n {
                    let a = (k as f32 / n.max(1) as f32) * TAU;
                    let rad = 0.42 + (k % 3) as f32 * 0.24;
                    let (v, f) = make_box(sz, sz * 1.4, sz, [0.0; 3], 0.0);
                    let v = xform_verts(v, [a.cos() * rad, 0.35 + (k % 4) as f32 * 0.22, a.sin() * rad], [0.0, a.to_degrees(), 0.0], [1.0; 3]);
                    let base = all_v.len() as u32;
                    all_v.extend(v);
                    all_f.extend(f.into_iter().map(|tri| [tri[0] + base, tri[1] + base, tri[2] + base]));
                }
                model.add_part(make_mesh_part(&bid, &bid, all_v, all_f, Vec3::new(c[0], c[1], c[2]), mat, 0.0, None, false));
            }
            VfxEmitterSpec::Afterimage { tint, .. } => {
                let (v, f) = make_box(0.42, 1.05, 0.26, [0.0, 0.65, 0.0], 0.0);
                model.add_part(make_mesh_part(&bid, &bid, v, f, Vec3::new(tint[0], tint[1], tint[2]), mat, 0.0, None, false));
            }
            VfxEmitterSpec::PointLight { .. } => {}
            VfxEmitterSpec::CameraFeel { shake_amp, roll_deg, hitstop_ms, .. } => {
                let t_norm = (tr.start_sec / graph.duration_sec.max(1e-4)).clamp(0.0, 1.0);
                if *hitstop_ms > 0 { events.push(AnimEvent::hitstop_cue(t_norm, *hitstop_ms)); }
                if *shake_amp > 0.001 { events.push(AnimEvent::camera_impulse(t_norm, *shake_amp, *roll_deg)); }
            }
        }

        for (fi, frame_poses) in poses.iter_mut().enumerate() {
            let t_sec = (fi as f32 / graph.frames.max(1) as f32) * graph.duration_sec;
            let u = (t_sec - tr.start_sec) / tr.duration_sec.max(1e-4);
            let active = (0.0..=1.0).contains(&u);
            let sc = if !active { 0.001 } else {
                let env = (u * 4.5).min(1.0) * ((1.0 - u) * 3.5).min(1.0);
                let base_s = match &tr.emitter {
                    VfxEmitterSpec::GroundDecal { radius_curve, .. } => radius_curve.eval(u) / radius_curve.eval(0.5).max(0.1),
                    VfxEmitterSpec::Shockwave { outer_radius_curve, .. } => outer_radius_curve.eval(u) / outer_radius_curve.eval(0.6).max(0.1),
                    _ => 0.65 + 0.55 * env,
                };
                base_s.clamp(0.01, 3.0)
            };
            let rot_y = match &tr.emitter {
                VfxEmitterSpec::GroundDecal { rotation_speed_deg, .. } if active => rotation_speed_deg * (t_sec - tr.start_sec),
                VfxEmitterSpec::InkRibbon { arc_deg, .. } if active => arc_deg * (u - 0.5),
                _ => 0.0,
            };
            frame_poses.insert(bid.clone(), BonePose { pos: [0.0; 3], rot: [0.0, rot_y, 0.0], scale: [sc; 3] });
        }
    }

    model.motion_spec = Some(motion_spec);
    model.animations.insert("play".into(), AnimationClip::new("play", graph.fps, true, poses).with_events(events));
    Ok(model)
}
