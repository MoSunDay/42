//! Class passive trigger VFX (4) and persistent battle status aura loops (4).

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_box, make_crystal, make_diamond_blade, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{add_lotus_tier, make_crescent_arc, VfxCtx};

pub(super) fn build_aura_vfx(
    vtype: &str,
    model: &mut AssetModel,
    ctx: &VfxCtx,
    poses: &mut Vec<BTreeMap<String, BonePose>>,
) -> bool {
    let VfxCtx { c_pri, c_sec, c_core, c_acc, mat_glow, mat_shell, n_frames, .. } = ctx;
    let n_frames = *n_frames;
    let (c_pri, c_sec, c_core, c_acc) = (*c_pri, *c_sec, *c_core, *c_acc);

    match vtype {
        // ==================== 四大门派被动触发光效 (4) ====================
        "passive_wind_star" => {
            model.add_bone("wind", Some("root"), [0.0, 0.45, 0.0], [0.0; 3]);
            for i in 0..3 {
                let phase = (i as f32 * 120.0).to_radians();
                let pts: Vec<Vec3> = (0..8)
                    .map(|k| {
                        let a = phase + k as f32 * 0.75;
                        Vec3::new(0.52 * a.cos(), (k as f32 - 3.5) * 0.12, 0.52 * a.sin())
                    })
                    .collect();
                let (v, f) = make_ribbon(&pts, &[0.015, 0.048, 0.042, 0.012], 0.008, 3);
                model.add_part(make_mesh_part(format!("p_wind_{i}"), "wind", v, f, if i == 0 { c_sec } else { c_pri }, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.56, 0.024, 8, 6, [0.0, -0.30, 0.0], false);
            model.add_part(make_mesh_part("p_star_ring", "wind", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("wind".into(), BonePose { pos: [0.0, 0.18 * t, 0.0], rot: [0.0, t * 360.0, 0.0], scale: [0.6 + 0.55 * (PI * t).sin(); 3] });
                poses.push(m);
            }
            true
        }

        "passive_sword_surge" => {
            model.add_bone("wings", Some("root"), [0.0, 0.62, 0.0], [0.0; 3]);
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_crescent_arc(0.58, 0.18, -75.0, 75.0, 0.35 * side, 14);
                let v = xform_verts(v, [0.18 * side, 0.0, 0.0], [0.0, if side > 0.0 { 0.0 } else { 180.0 }, 24.0 * side], [1.0; 3]);
                model.add_part(make_mesh_part(format!("p_wing_{idx}"), "wings", v, f, c_sec, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            let (v, f) = make_diamond_blade(0.95, 0.09, 0.06, 0.02, 0.0);
            model.add_part(make_mesh_part("p_blade", "wings", v, f, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("wings".into(), BonePose { pos: [0.0, 0.24 * t, 0.0], rot: [0.0, t * 180.0, 0.0], scale: [0.5 + 0.85 * s; 3] });
                poses.push(m);
            }
            true
        }

        "passive_resonance_ring" => {
            model.add_bone("dual", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);
            for (idx, (rx, col)) in [(36.0f32, c_pri), (-36.0, c_sec)].into_iter().enumerate() {
                let (v, f) = make_torus(0.62, 0.032, 22, 6, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], [rx, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("p_res_{idx}"), "dual", v, f, col, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.18, 0.18, 0.18, 8, 12, [0.0; 3]);
            model.add_part(make_mesh_part("p_res_core", "dual", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("dual".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 320.0, t * 180.0], scale: [0.55 + 0.82 * s; 3] });
                poses.push(m);
            }
            true
        }

        "passive_mercy_lotus" => {
            model.add_bone("halo", Some("root"), [0.0, 0.42, 0.0], [0.0; 3]);
            add_lotus_tier(model, "p_mercy_petal", "halo", 8, 0.0, 0.30, 0.46, 0.10, 0.32, 0.12, c_sec, c_core, mat_glow);
            let (v, f) = make_sphere(0.52, 0.56, 0.52, 10, 14, [0.0, 0.12, 0.0]);
            model.add_part(make_mesh_part("p_mercy_shell", "halo", v, f, c_pri, mat_shell.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("halo".into(), BonePose { pos: [0.0, 0.16 * t, 0.0], rot: [0.0, t * 200.0, 0.0], scale: [0.55 + 0.72 * s; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 持续战斗状态 Buff 环绕特效 (4) ====================
        "buff_shield" => {
            model.add_bone("dome", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("orbit", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            let (v, f) = make_sphere(0.56, 0.62, 0.56, 12, 18, [0.0; 3]);
            model.add_part(make_mesh_part("shield_dome", "dome", v, f, c_pri, mat_shell.clone(), 0.0, Some(c_core), false));
            for (idx, rx) in [24.0f32, -24.0].iter().enumerate() {
                let (v, f) = make_torus(0.62, 0.024, 24, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], [*rx, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("shield_ring_{idx}"), "orbit", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = 1.0 + 0.07 * (TAU * t).sin();
                let mut m = BTreeMap::new();
                m.insert("dome".into(), BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [s, s, s] });
                m.insert("orbit".into(), BonePose::rot(0.0, t * 360.0, 0.0));
                poses.push(m);
            }
            true
        }

        "buff_burn" => {
            model.add_bone("flames", Some("root"), [0.0, 0.25, 0.0], [0.0; 3]);
            let (v, f) = make_torus(0.48, 0.026, 22, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("burn_ring", "flames", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.08, 0.44, 5, [0.46 * a.cos(), 0.24, 0.46 * a.sin()]);
                model.add_part(make_mesh_part(format!("burn_tongue_{i}"), "flames", v, f, c_acc, mat_glow.clone(), 0.0, Some(c_sec), false));
            }
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("flames".into(), BonePose { pos: [0.0, 0.06 * (TAU * t).sin(), 0.0], rot: [0.0, t * 360.0, 0.0], scale: [1.0, 0.85 + 0.35 * (PI * t).sin(), 1.0] });
                poses.push(m);
            }
            true
        }

        "buff_antiheal" => {
            model.add_bone("chains", Some("root"), [0.0, 0.50, 0.0], [0.0; 3]);
            for (idx, rz) in [45.0f32, -45.0].iter().enumerate() {
                let (v, f) = make_box(0.76, 0.08, 0.04, [0.0; 3], 0.008);
                let v = xform_verts(v, [0.0, 0.08, 0.0], [0.0, 0.0, *rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("antiheal_cross_{idx}"), "chains", v, f, c_acc, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.54, 0.028, 16, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("antiheal_ring", "chains", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let p = 0.92 + 0.16 * (TAU * t).sin();
                let mut m = BTreeMap::new();
                m.insert("chains".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 240.0, 0.0], scale: [p, p, p] });
                poses.push(m);
            }
            true
        }

        "buff_atk_def" => {
            model.add_bone("arrows", Some("root"), [0.0, 0.25, 0.0], [0.0; 3]);
            let (v, f) = make_torus(0.50, 0.024, 24, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("buff_base_ring", "arrows", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_crystal(0.075, 0.34, 4, [0.48 * a.cos(), 0.26, 0.48 * a.sin()]);
                model.add_part(make_mesh_part(format!("buff_arrow_{i}"), "arrows", v, f, c_sec, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("arrows".into(), BonePose { pos: [0.0, 0.22 * t, 0.0], rot: [0.0, t * 360.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
