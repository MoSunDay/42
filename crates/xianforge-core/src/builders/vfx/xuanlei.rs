//! 玄雷殿 (6) animated skill VFX builders.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_crystal, make_cylinder, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{add_forked_lightning, add_lotus_tier, ease_out_cubic, make_crescent_arc, VfxCtx};

pub(super) fn build_xuanlei_vfx(
    vtype: &str,
    model: &mut AssetModel,
    ctx: &VfxCtx,
    poses: &mut Vec<BTreeMap<String, BonePose>>,
) -> bool {
    let VfxCtx { c_pri, c_sec, c_core, c_acc, mat_glow, mat_aura, mat_solid, mat_ink, n_frames, .. } = ctx;
    let n_frames = *n_frames;
    let (c_pri, c_sec, c_core, c_acc) = (*c_pri, *c_sec, *c_core, *c_acc);

    match vtype {
        // ==================== 玄雷殿 · 赤阳业莲 (fire_lotus) ====================
        "fire_lotus" => {
            model.add_bone("ring", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);
            model.add_bone("petals_outer", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("petals_inner", Some("root"), [0.0, 0.22, 0.0], [0.0; 3]);
            model.add_bone("core", Some("root"), [0.0, 0.38, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.64, 0.032, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("lotus_ring", "ring", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            add_lotus_tier(model, "outer_petal", "petals_outer", 8, 0.0, 0.38, 0.56, 0.14, 0.46, 0.14, c_acc, c_sec, mat_glow);
            add_lotus_tier(model, "inner_petal", "petals_inner", 6, 30.0, 0.22, 0.34, 0.18, 0.52, 0.10, c_sec, c_core, mat_solid);
            let (v, f) = make_sphere(0.18, 0.24, 0.18, 10, 14, [0.0; 3]);
            model.add_part(make_mesh_part("lotus_core", "core", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.44, 0.54, 0.78, 16, 1.0, 0.05, false, false);
            model.add_part(make_mesh_part("lotus_pillar", "ring", v, f, c_pri, mat_aura.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let bloom = (PI * t).sin();
                let open = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("ring".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [0.45 + 0.78 * open, 0.5 + 0.95 * bloom, 0.45 + 0.78 * open] });
                m.insert("petals_outer".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 165.0, 0.0], scale: [0.35 + 0.92 * bloom, 0.4 + 0.92 * bloom, 0.35 + 0.92 * bloom] });
                m.insert("petals_inner".into(), BonePose { pos: [0.0, 0.08 * bloom, 0.0], rot: [0.0, t * 210.0, 0.0], scale: [0.4 + 0.85 * bloom, 0.5 + 1.0 * bloom, 0.4 + 0.85 * bloom] });
                m.insert("core".into(), BonePose { pos: [0.0, 0.28 * bloom, 0.0], rot: [0.0; 3], scale: [0.5 + 0.9 * bloom, 0.5 + 1.0 * bloom, 0.5 + 0.9 * bloom] });
                poses.push(m);
            }
            true
        }

        // ==================== 玄雷殿 · 九天玄雷 (lightning_strike) ====================
        "lightning_strike" => {
            model.add_bone("cloud", Some("root"), [0.0, 1.50, 0.0], [0.0; 3]);
            model.add_bone("bolt", Some("root"), [0.0; 3], [0.0; 3]);
            model.add_bone("burst", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.56, 0.11, 16, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("storm_halo", "cloud", v, f, c_acc, mat_ink.clone(), 0.0, None, false));
            add_forked_lightning(
                model,
                "sky_bolt",
                "bolt",
                Vec3::new(0.05, 1.56, 0.0),
                Vec3::new(0.0, 0.06, 0.0),
                0.18,
                0.082,
                c_core,
                c_pri,
                mat_glow,
                mat_aura,
            );
            let (v, f) = make_torus(0.58, 0.036, 20, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("bolt_ring", "burst", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (v, f) = make_crystal(0.048, 0.30, 4, [0.34 * a.cos(), 0.16, 0.34 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [28.0 * a.sin(), 0.0, -28.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("bolt_spark_{i}"), "burst", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let flicker = if i % 2 == 0 { 1.20 } else { 0.76 };
                let mut m = BTreeMap::new();
                m.insert("cloud".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 140.0, 0.0], scale: [0.8 + 0.35 * (PI * t).sin(), 0.65, 0.8 + 0.35 * (PI * t).sin()] });
                m.insert("bolt".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [flicker, 1.0, flicker] });
                m.insert("burst".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 210.0, 0.0], scale: [0.42 + 0.92 * ease_out_cubic(t), 0.7 + 0.65 * (PI * t).sin(), 0.42 + 0.92 * ease_out_cubic(t)] });
                poses.push(m);
            }
            true
        }

        // ==================== 玄雷殿 · 雷霆震魂 (thunder_siphon) ====================
        "thunder_siphon" => {
            model.add_bone("arcs", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);
            model.add_bone("orbs", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);

            for i in 0..3 {
                let a = (i as f32 * 120.0).to_radians();
                add_forked_lightning(
                    model,
                    &format!("siphon_{i}"),
                    "arcs",
                    Vec3::new(0.56 * a.cos(), 0.58, 0.56 * a.sin()),
                    Vec3::new(0.0, -0.35, 0.0),
                    0.12,
                    0.052,
                    c_core,
                    c_pri,
                    mat_glow,
                    mat_aura,
                );
            }
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_sphere(0.085, 0.085, 0.085, 8, 10, [0.32 * a.cos(), (i % 2) as f32 * 0.22 - 0.10, 0.32 * a.sin()]);
                let col = if i % 2 == 0 { c_sec } else { c_acc };
                model.add_part(make_mesh_part(format!("drained_orb_{i}"), "orbs", v, f, col, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let pull = 0.55 + 0.95 * ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("arcs".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 280.0, 0.0], scale: [1.0; 3] });
                m.insert("orbs".into(), BonePose { pos: [0.0, 0.32 * t, 0.0], rot: [0.0, -t * 360.0, 0.0], scale: [pull; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 玄雷殿 · 风雷破盾 (storm_shatter) ====================
        "storm_shatter" => {
            model.add_bone("vortex", Some("root"), [0.0, 0.45, 0.0], [0.0; 3]);
            model.add_bone("fragments", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);

            for arm in 0..2 {
                let phase = arm as f32 * PI;
                let pts: Vec<Vec3> = (0..9)
                    .map(|k| {
                        let u = k as f32 / 8.0;
                        let a = phase + u * TAU * 1.6;
                        let r = 0.12 + u * 0.42;
                        Vec3::new(r * a.cos(), -0.35 + u * 0.95, r * a.sin())
                    })
                    .collect();
                let (v, f) = make_ribbon(&pts, &[0.02, 0.065, 0.055, 0.015], 0.010, 3);
                model.add_part(make_mesh_part(format!("storm_helix_{arm}"), "vortex", v, f, if arm == 0 { c_pri } else { c_sec }, mat_glow.clone(), 0.0, None, false));
            }
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (v, f) = make_crystal(0.09, 0.24, 4, [0.46 * a.cos(), (i % 3) as f32 * 0.16 - 0.12, 0.46 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [32.0 * a.sin(), i as f32 * 30.0, -32.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("shield_frag_{i}"), "fragments", v, f, c_core, mat_glow.clone(), 0.0, Some(c_acc), false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let shatter = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("vortex".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 480.0, 0.0], scale: [0.6 + 0.6 * (PI * t).sin(); 3] });
                m.insert("fragments".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 160.0, 0.0], scale: [0.42 + 1.15 * shatter; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 玄雷殿 · 焚天业火 (karma_flame_wave) ====================
        "karma_flame_wave" => {
            model.add_bone("wave", Some("root"), [0.0, 0.18, 0.0], [0.0; 3]);
            model.add_bone("tongues", Some("root"), [0.0, 0.22, 0.0], [0.0; 3]);

            let (v, f) = make_crescent_arc(0.70, 0.38, -110.0, 110.0, 0.25, 20);
            model.add_part(make_mesh_part("karma_crest", "wave", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_sec), false));
            for i in 0..7 {
                let a = (-90.0 + i as f32 * 30.0).to_radians();
                let (v, f) = make_crystal(0.11, 0.56, 5, [0.58 * a.cos(), 0.28, 0.58 * a.sin()]);
                model.add_part(make_mesh_part(format!("karma_flame_{i}"), "tongues", v, f, c_acc, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            let (v, f) = make_torus(0.60, 0.032, 20, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("karma_scorch", "wave", v, f, c_sec, mat_aura.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let surge = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("wave".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 140.0, 0.0], scale: [0.55 + 0.85 * ease_out_cubic(t), 0.7 + 0.65 * surge, 0.55 + 0.85 * ease_out_cubic(t)] });
                m.insert("tongues".into(), BonePose { pos: [0.0, 0.12 * surge, 0.0], rot: [0.0, -t * 110.0, 0.0], scale: [0.65 + 0.65 * surge, 0.55 + 0.95 * surge, 0.65 + 0.65 * surge] });
                poses.push(m);
            }
            true
        }

        // ==================== 玄雷殿 · 聚灵归元 (thunder_fire_converge) ====================
        "thunder_fire_converge" => {
            model.add_bone("vortex", Some("root"), [0.0, 0.22, 0.0], [0.0; 3]);
            model.add_bone("core", Some("root"), [0.0, 0.58, 0.0], [0.0; 3]);

            for (arm, col) in [(0, c_pri), (1, c_sec), (2, c_acc)] {
                let phase = (arm as f32 * 120.0).to_radians();
                let pts: Vec<Vec3> = (0..9)
                    .map(|k| {
                        let u = k as f32 / 8.0;
                        let a = phase + u * TAU * 1.4;
                        let r = 0.62 * (1.0 - u * 0.68);
                        Vec3::new(r * a.cos(), u * 0.72, r * a.sin())
                    })
                    .collect();
                let (v, f) = make_ribbon(&pts, &[0.025, 0.055, 0.045, 0.014], 0.008, 3);
                model.add_part(make_mesh_part(format!("focus_rib_{arm}"), "vortex", v, f, col, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.20, 0.20, 0.20, 10, 14, [0.0; 3]);
            model.add_part(make_mesh_part("focus_core", "core", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.56, 0.026, 20, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("focus_ring", "vortex", v, f, c_pri, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let charge = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("vortex".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 380.0, 0.0], scale: [1.22 - 0.38 * charge, 0.8 + 0.4 * charge, 1.22 - 0.38 * charge] });
                m.insert("core".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.45 + 0.92 * (PI * t).sin(); 3] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
