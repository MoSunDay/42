//! Standalone Animated 3D->2.5D Turn-Based Skill VFX Builder (三昧真火/万剑归宗/仙灵治愈/镇妖金符/天雷).

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AnimationClip, AssetModel, BonePose, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_diamond_blade, make_ribbon, make_sphere,
    make_torus, make_tube, xform_verts,
};

use super::append_extra_parts;

pub fn build_vfx(bp: &Value) -> Result<AssetModel, String> {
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

    let c_pri = hex_to_rgb(&palette["primary"]);
    let c_sec = hex_to_rgb(&palette["secondary"]);
    let c_core = hex_to_rgb(&palette["core"]);
    let c_acc = hex_to_rgb(&palette["accent"]);

    let mat_glow = MaterialSpec::glow("vfx_glow", 0.95, 0.90, true);
    let mat_solid = MaterialSpec::glow("vfx_solid", 0.80, 1.0, false);
    let mat_aura = MaterialSpec::glow("vfx_aura", 0.85, 0.45, true);

    let mut model = AssetModel::new(asset_id, name, "vfx");
    model.description = bp.get_str("description", "");
    model.palette = palette.clone();
    let mut base_render = Value::empty_map();
    base_render.insert("shadow", Value::Bool(false));
    model.render_meta = if let Some(r) = bp.get("render") {
        base_render.deep_merge(r)
    } else {
        base_render
    };
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);

    let n_frames = cfg.get_i64("frames", 8).clamp(2, 32) as usize;
    let fps = cfg.get_i64("fps", 10).clamp(1, 30) as u32;
    let mut poses: Vec<BTreeMap<String, BonePose>> = Vec::with_capacity(n_frames);

    match vtype.as_str() {
        "fire_lotus" => {
            model.add_bone("ring", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);
            model.add_bone("petals", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("core", Some("root"), [0.0, 0.36, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.58, 0.032, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("lotus_ring", "ring", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (v, f) = make_tube(
                    &[Vec3::ZERO, Vec3::new(0.34 * a.cos(), 0.14, 0.34 * a.sin()), Vec3::new(0.48 * a.cos(), 0.46, 0.48 * a.sin())],
                    &[0.06, 0.13, 0.015],
                    8,
                    3,
                    0.5,
                    true,
                );
                model.add_part(make_mesh_part(format!("petal_{i}"), "petals", v, f, c_acc, MaterialSpec::glow("vfx_petal", 0.55, 1.0, false), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_sphere(0.19, 0.23, 0.19, 10, 14, [0.0; 3]);
            model.add_part(make_mesh_part("lotus_core", "core", v, f, c_core, mat_solid.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.42, 0.50, 0.58, 16, 1.0, 0.05, false, false);
            model.add_part(make_mesh_part("lotus_pillar", "ring", v, f, c_pri, MaterialSpec::glow("lotus_pillar", 0.75, 0.28, true), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let bloom = (PI * t).sin();
                let s_ring = 0.45 + 0.72 * t.powf(0.7);
                let mut m = BTreeMap::new();
                m.insert("ring".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 32.0, 0.0], scale: [s_ring, 0.5 + 0.9 * bloom, s_ring] });
                m.insert("petals".into(), BonePose { pos: [0.0; 3], rot: [0.0, -(i as f32) * 22.0, 0.0], scale: [0.4 + 0.85 * bloom, 0.4 + 0.9 * bloom, 0.4 + 0.85 * bloom] });
                m.insert("core".into(), BonePose { pos: [0.0, 0.24 * bloom, 0.0], rot: [0.0; 3], scale: [0.5 + 0.8 * bloom, 0.5 + 0.9 * bloom, 0.5 + 0.8 * bloom] });
                poses.push(m);
            }
        }

        "sword_rain" => {
            model.add_bone("swords", Some("root"), [0.0, 0.55, 0.0], [0.0; 3]);
            model.add_bone("shockwave", Some("root"), [0.0, 0.06, 0.0], [0.0; 3]);

            let offsets = [
                (0.0f32, 0.24f32, 0.0f32, 1.0f32),
                (-0.28, 0.42, 0.14, 0.82),
                (0.26, 0.36, -0.14, 0.82),
                (-0.16, 0.52, -0.24, 0.76),
                (0.20, 0.48, 0.22, 0.76),
            ];
            for (idx, (ox, oy, oz, sc)) in offsets.into_iter().enumerate() {
                let (v, f) = make_diamond_blade(0.58 * sc, 0.068 * sc, 0.052 * sc, 0.02 * sc, 0.0);
                let v = xform_verts(v, [ox, oy, oz], [180.0, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("rain_blade_{idx}"), "swords", v, f, c_pri, mat_solid.clone(), 0.0, Some(c_core), true));
                let (v, f) = make_box(0.14 * sc, 0.028 * sc, 0.028 * sc, [ox, oy + 0.02, oz], 0.0);
                model.add_part(make_mesh_part(format!("rain_guard_{idx}"), "swords", v, f, c_sec, mat_solid.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.56, 0.030, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("rain_shock", "shockwave", v, f, c_core, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let drop_y = 0.42 * (1.0 - (t * 1.45).min(1.0));
                let wave = if t > 0.30 { ((t - 0.30) * 1.7).max(0.22) } else { 0.22 };
                let mut m = BTreeMap::new();
                m.insert("swords".into(), BonePose::pos(0.0, drop_y, 0.0));
                m.insert("shockwave".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 25.0, 0.0], scale: [wave, 1.0, wave] });
                poses.push(m);
            }
        }

        "heal_aura" => {
            model.add_bone("pillar", Some("root"), [0.0; 3], [0.0; 3]);
            model.add_bone("spiral", Some("root"), [0.0, 0.15, 0.0], [0.0; 3]);

            let (v, f) = make_cylinder(0.46, 0.40, 1.15, 20, 1.0, 0.04, false, false);
            model.add_part(make_mesh_part("heal_beam", "pillar", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.50, 0.026, 24, 8, [0.0, 0.08, 0.0], false);
            model.add_part(make_mesh_part("heal_ring", "pillar", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for (i, side) in [-1.0f32, 1.0f32].iter().enumerate() {
                let mut pts = Vec::with_capacity(7);
                for k in 0..7 {
                    let a = k as f32 * 0.95 + if *side > 0.0 { 0.0 } else { PI };
                    pts.push(Vec3::new(0.44 * a.cos(), k as f32 * 0.16, 0.44 * a.sin()));
                }
                let (v, f) = make_ribbon(&pts, &[0.02, 0.048, 0.048, 0.014], 0.008, 3);
                model.add_part(make_mesh_part(format!("heal_ribbon_{i}"), "spiral", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("pillar".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.8 + 0.3 * s, 0.5 + 0.65 * s, 0.8 + 0.3 * s] });
                m.insert("spiral".into(), BonePose { pos: [0.0, 0.18 * t, 0.0], rot: [0.0, i as f32 * 45.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
        }

        "seal_talisman" => {
            model.add_bone("talisman", Some("root"), [0.0, 0.65, 0.0], [0.0; 3]);
            model.add_bone("rings", Some("root"), [0.0, 0.45, 0.0], [0.0; 3]);

            let (v, f) = make_box(0.28, 0.58, 0.024, [0.0; 3], 0.008);
            model.add_part(make_mesh_part("seal_paper", "talisman", v, f, c_sec, mat_solid.clone(), 0.0, None, true));
            for (i, ry) in [0.15f32, 0.0, -0.15].iter().enumerate() {
                let (v, f) = make_box(0.18, 0.045, 0.032, [0.0, *ry, 0.0], 0.0);
                model.add_part(make_mesh_part(format!("seal_rune_{i}"), "talisman", v, f, c_acc, mat_solid.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(0.045, 0.42, 0.032, [0.0; 3], 0.0);
            model.add_part(make_mesh_part("seal_rune_v", "talisman", v, f, c_acc, mat_solid.clone(), 0.0, None, false));
            for (idx, rx) in [32.0f32, -32.0].iter().enumerate() {
                let (v, f) = make_torus(0.54, 0.024, 24, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], [*rx, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("seal_ring_{idx}"), "rings", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (TAU * t).sin();
                let pulse = 1.0 + 0.18 * s;
                let mut m = BTreeMap::new();
                m.insert("talisman".into(), BonePose { pos: [0.0, 0.06 * s, 0.0], rot: [0.0, 14.0 * s, 0.0], scale: [pulse, pulse, 1.0] });
                m.insert("rings".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 45.0, 0.0], scale: [1.15 - 0.35 * t, 1.0, 1.15 - 0.35 * t] });
                poses.push(m);
            }
        }

        "lightning_strike" => {
            model.add_bone("bolt", Some("root"), [0.0; 3], [0.0; 3]);
            model.add_bone("burst", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);

            let pts = [
                Vec3::new(0.04, 1.48, 0.0),
                Vec3::new(-0.14, 1.12, 0.05),
                Vec3::new(0.16, 0.78, -0.04),
                Vec3::new(-0.10, 0.42, 0.06),
                Vec3::new(0.0, 0.06, 0.0),
            ];
            let (v, f) = make_tube(&pts, &[0.075, 0.068, 0.062, 0.055, 0.042], 6, 1, 1.0, true);
            model.add_part(make_mesh_part("bolt_core", "bolt", v, f, c_core, mat_solid.clone(), 0.0, None, true));
            let (v, f) = make_tube(&pts, &[0.125, 0.115, 0.105, 0.095, 0.075], 6, 1, 1.0, true);
            model.add_part(make_mesh_part("bolt_halo", "bolt", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.52, 0.035, 18, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("bolt_ring", "burst", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.045, 0.26, 4, [0.30 * a.cos(), 0.14, 0.30 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [25.0 * a.sin(), 0.0, -25.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("bolt_spark_{i}"), "burst", v, f, c_sec, mat_solid.clone(), 0.0, None, true));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let flicker = if i % 2 == 0 { 1.15 } else { 0.78 };
                let mut m = BTreeMap::new();
                m.insert("bolt".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 40.0, 0.0], scale: [flicker, 1.0, flicker] });
                m.insert("burst".into(), BonePose { pos: [0.0; 3], rot: [0.0, -(i as f32) * 35.0, 0.0], scale: [0.45 + 0.85 * t, 0.7 + 0.6 * (PI * t).sin(), 0.45 + 0.85 * t] });
                poses.push(m);
            }
        }

        // === 《仙盟问道》四大职业技能扩展 & 战斗 Buff 环绕特效 ===
        "buff_shield" => {
            model.add_bone("dome", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("orbit", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            let (v, f) = make_sphere(0.56, 0.62, 0.56, 12, 18, [0.0; 3]);
            model.add_part(make_mesh_part("shield_dome", "dome", v, f, c_pri, MaterialSpec::glow("shield_shell", 0.72, 0.34, true), 0.0, Some(c_core), false));
            for (idx, rx) in [24.0f32, -24.0].iter().enumerate() {
                let (v, f) = make_torus(0.62, 0.022, 24, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], [*rx, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("shield_ring_{idx}"), "orbit", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = 1.0 + 0.07 * (TAU * t).sin();
                let mut m = BTreeMap::new();
                m.insert("dome".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [s, s, s] });
                m.insert("orbit".into(), BonePose::rot(0.0, i as f32 * 45.0, 0.0));
                poses.push(m);
            }
        }

        "buff_burn" => {
            model.add_bone("flames", Some("root"), [0.0, 0.25, 0.0], [0.0; 3]);
            let (v, f) = make_torus(0.48, 0.026, 22, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("burn_ring", "flames", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.08, 0.44, 5, [0.46 * a.cos(), 0.24, 0.46 * a.sin()]);
                model.add_part(make_mesh_part(format!("burn_tongue_{i}"), "flames", v, f, c_acc, mat_solid.clone(), 0.0, Some(c_sec), true));
            }
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("flames".into(), BonePose { pos: [0.0, 0.05 * (TAU * t).sin(), 0.0], rot: [0.0, i as f32 * 45.0, 0.0], scale: [1.0, 0.85 + 0.35 * (PI * t).sin(), 1.0] });
                poses.push(m);
            }
        }

        "buff_antiheal" => {
            model.add_bone("chains", Some("root"), [0.0, 0.50, 0.0], [0.0; 3]);
            for (idx, rz) in [45.0f32, -45.0].iter().enumerate() {
                let (v, f) = make_box(0.76, 0.08, 0.04, [0.0; 3], 0.008);
                let v = xform_verts(v, [0.0, 0.08, 0.0], [0.0, 0.0, *rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("antiheal_cross_{idx}"), "chains", v, f, c_acc, mat_solid.clone(), 0.0, None, true));
            }
            let (v, f) = make_torus(0.54, 0.028, 16, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("antiheal_ring", "chains", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let p = 0.92 + 0.16 * (TAU * t).sin();
                let mut m = BTreeMap::new();
                m.insert("chains".into(), BonePose { pos: [0.0; 3], rot: [0.0, -(i as f32) * 30.0, 0.0], scale: [p, p, p] });
                poses.push(m);
            }
        }

        "buff_atk_def" => {
            model.add_bone("arrows", Some("root"), [0.0, 0.25, 0.0], [0.0; 3]);
            let (v, f) = make_torus(0.50, 0.024, 24, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("buff_base_ring", "arrows", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_crystal(0.075, 0.34, 4, [0.48 * a.cos(), 0.26, 0.48 * a.sin()]);
                model.add_part(make_mesh_part(format!("buff_arrow_{i}"), "arrows", v, f, c_sec, mat_solid.clone(), 0.0, Some(c_core), true));
            }
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("arrows".into(), BonePose { pos: [0.0, 0.22 * t, 0.0], rot: [0.0, i as f32 * 45.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
        }

        "triple_slash" => {
            model.add_bone("slashes", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            for (idx, (rx, ry, rz)) in [(22.0f32, 0.0f32, -28.0f32), (-18.0, 45.0, 32.0), (8.0, -40.0, 0.0)].into_iter().enumerate() {
                let (v, f) = make_torus(0.62 - idx as f32 * 0.06, 0.036, 20, 6, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], [rx, ry, rz], [1.15, 0.55, 1.0]);
                model.add_part(make_mesh_part(format!("slash_arc_{idx}"), "slashes", v, f, if idx == 0 { c_core } else { c_pri }, mat_glow.clone(), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_sphere(0.18, 0.18, 0.18, 8, 12, [0.0; 3]);
            model.add_part(make_mesh_part("slash_core", "slashes", v, f, c_core, mat_solid.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = 0.55 + 0.78 * (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("slashes".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 52.0, 0.0], scale: [s, s, s] });
                poses.push(m);
            }
        }

        "soul_maze" => {
            model.add_bone("bagua_outer", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("bagua_inner", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
            let (v, f) = make_torus(0.64, 0.028, 8, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("maze_oct_out", "bagua_outer", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.42, 0.024, 8, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("maze_oct_in", "bagua_inner", v, f, c_sec, mat_solid.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.44, 0.28, 0.92, 16, 1.0, 0.0, false, false);
            model.add_part(make_mesh_part("maze_vortex", "bagua_outer", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let mut m = BTreeMap::new();
                m.insert("bagua_outer".into(), BonePose::rot(0.0, i as f32 * 45.0, 0.0));
                m.insert("bagua_inner".into(), BonePose { pos: [0.0, 0.10 * ((i as f32 / n_frames as f32) * TAU).sin(), 0.0], rot: [0.0, -(i as f32) * 45.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
        }

        "ice_freeze" => {
            model.add_bone("cage", Some("root"), [0.0, 0.10, 0.0], [0.0; 3]);
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.14, 0.88, 6, [0.42 * a.cos(), 0.44, 0.42 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [14.0 * a.sin(), 0.0, -14.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("ice_shard_{i}"), "cage", v, f, c_pri, MaterialSpec::glow("ice_shard", 0.72, 0.88, true), 0.0, Some(c_core), true));
            }
            let (v, f) = make_torus(0.56, 0.028, 12, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("ice_ring", "cage", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (0.35 + 0.75 * t.powf(0.5)).min(1.08);
                let mut m = BTreeMap::new();
                m.insert("cage".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 15.0, 0.0], scale: [s, s, s] });
                poses.push(m);
            }
        }

        "revive_lotus" => {
            model.add_bone("lotus", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("beam", Some("root"), [0.0; 3], [0.0; 3]);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (v, f) = make_tube(&[Vec3::ZERO, Vec3::new(0.32 * a.cos(), 0.12, 0.32 * a.sin()), Vec3::new(0.46 * a.cos(), 0.34, 0.46 * a.sin())], &[0.06, 0.14, 0.02], 8, 3, 0.5, true);
                model.add_part(make_mesh_part(format!("revive_petal_{i}"), "lotus", v, f, c_sec, mat_solid.clone(), 0.0, Some(c_core), false));
            }
            let (v, f) = make_cylinder(0.38, 0.24, 1.35, 20, 1.0, 0.08, false, false);
            model.add_part(make_mesh_part("revive_pillar", "beam", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.18, 0.18, 0.18, 10, 14, [0.0, 0.38, 0.0]);
            model.add_part(make_mesh_part("revive_orb", "lotus", v, f, c_core, mat_solid.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = 0.65 + 0.48 * (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("lotus".into(), BonePose { pos: [0.0, 0.16 * t, 0.0], rot: [0.0, i as f32 * 30.0, 0.0], scale: [s, s, s] });
                m.insert("beam".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.8 + 0.35 * (PI * t).sin(), 1.0, 0.8 + 0.35 * (PI * t).sin()] });
                poses.push(m);
            }
        }

        _ => return Err(format!("Unsupported VFX type: '{vtype}'")),
    }

    append_extra_parts(&mut model, bp, &palette);
    model.animations.insert("play".into(), AnimationClip { name: "play".into(), frames: n_frames, fps, loop_anim: true, frame_poses: poses });
    Ok(model)
}
