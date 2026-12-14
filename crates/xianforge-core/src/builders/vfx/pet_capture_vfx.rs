//! Dedicated Pet Realm Capture & Hourly Visible Spawn Aura 3D VFX Builders:
//! - `capture_rope`: Spiraling golden-jade lasso coils constricting around target + flying rune sparks
//! - `capture_orb_success`: Condensing luminous spirit orb + ascending lotus crest & triumph rings
//! - `capture_orb_fail`: Fracturing containment orb shards bursting outward + shockwave ring
//! - `hourly_grade_halo`: Rotating sanctuary ground seal + 6 orbiting Tiangan spirit pillars

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{make_crystal, make_sphere, make_torus, make_tube, xform_verts};

use super::{add_lotus_tier, ease_out_cubic, VfxCtx};

pub(super) fn build_pet_capture_vfx(
    vtype: &str,
    model: &mut AssetModel,
    ctx: &VfxCtx,
    poses: &mut Vec<BTreeMap<String, BonePose>>,
) -> bool {
    let VfxCtx {
        c_pri,
        c_sec,
        c_core,
        c_acc,
        mat_glow,
        mat_aura,
        mat_solid,
        mat_shell,
        n_frames,
        ..
    } = ctx;
    let n_frames = *n_frames;
    let (c_pri, c_sec, c_core, c_acc) = (*c_pri, *c_sec, *c_core, *c_acc);

    match vtype {
        "capture_rope" => {
            model.add_bone("lasso", Some("root"), [0.0, 0.28, 0.0], [0.0; 3]);
            model.add_bone("sparks", Some("root"), [0.0, 0.24, 0.0], [0.0; 3]);
            for k in 0..3 {
                let y0 = -0.14 + (k as f32) * 0.14;
                let mut pts = Vec::with_capacity(21);
                for s in 0..=20 {
                    let u = s as f32 / 20.0;
                    let a = u * TAU + (k as f32) * 1.1;
                    let r = 0.50 - 0.05 * (k as f32);
                    pts.push(Vec3::new(a.cos() * r, y0 + 0.06 * (u * TAU).sin(), a.sin() * r));
                }
                let radii = vec![0.030; pts.len()];
                let (v, f) = make_tube(&pts, &radii, 6, 1, 1.0, false);
                model.add_part(make_mesh_part(
                    format!("capture_lasso_coil_{k}"),
                    "lasso",
                    v,
                    f,
                    if k == 1 { c_sec } else { c_pri },
                    mat_glow.clone(),
                    0.0,
                    Some(c_core),
                    false,
                ));
            }
            for i in 0..6 {
                let a = (i as f32) * TAU / 6.0;
                let (v, f) = make_crystal(0.055, 0.14, 5, [a.cos() * 0.44, 0.04, a.sin() * 0.44]);
                model.add_part(make_mesh_part(
                    format!("capture_spark_{i}"),
                    "sparks",
                    v,
                    f,
                    c_acc,
                    mat_glow.clone(),
                    0.0,
                    Some(c_core),
                    false,
                ));
            }
            for fi in 0..n_frames {
                let t = fi as f32 / n_frames.max(1) as f32;
                let pinch = 1.25 - 0.62 * ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("lasso".into(), BonePose { pos: [0.0, 0.04 * (t * PI).sin(), 0.0], rot: [0.0, t * 420.0, 0.0], scale: [pinch, 1.0 + 0.18 * t, pinch] });
                m.insert("sparks".into(), BonePose { pos: [0.0, 0.18 * t, 0.0], rot: [0.0, -t * 280.0, 0.0], scale: [1.1 - 0.4 * t; 3] });
                poses.push(m);
            }
            true
        }

        "capture_orb_success" => {
            model.add_bone("orb", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
            model.add_bone("rings", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
            model.add_bone("crest", Some("root"), [0.0, 0.10, 0.0], [0.0; 3]);
            let (v, f) = make_sphere(0.22, 0.22, 0.22, 12, 16, [0.0; 3]);
            model.add_part(make_mesh_part("capture_orb_core", "orb", v, f, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            let (v, f) = make_sphere(0.32, 0.32, 0.32, 12, 16, [0.0; 3]);
            model.add_part(make_mesh_part("capture_orb_shell", "orb", v, f, c_pri, mat_shell.clone(), 0.0, Some(c_sec), false));
            for (i, tilt) in [(0, [24.0, 0.0, 14.0]), (1, [-28.0, 40.0, -18.0])] {
                let (v, f) = make_torus(0.42 + 0.08 * i as f32, 0.022, 24, 6, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], tilt, [1.0; 3]);
                model.add_part(make_mesh_part(format!("capture_ring_{i}"), "rings", v, f, c_acc, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            add_lotus_tier(model, "capture_lotus", "crest", 8, 0.0, 0.34, 0.52, 0.10, 0.24, 0.11, c_pri, c_core, mat_aura);
            for fi in 0..n_frames {
                let t = fi as f32 / n_frames.max(1) as f32;
                let e = ease_out_cubic(t);
                let pulse = 1.0 + 0.16 * (t * TAU * 1.5).sin();
                let mut m = BTreeMap::new();
                m.insert("orb".into(), BonePose { pos: [0.0, 0.26 * e, 0.0], rot: [0.0, t * 240.0, 0.0], scale: [(0.45 + 0.65 * e) * pulse; 3] });
                m.insert("rings".into(), BonePose { pos: [0.0, 0.26 * e, 0.0], rot: [0.0, -t * 360.0, 0.0], scale: [0.55 + 0.70 * e; 3] });
                m.insert("crest".into(), BonePose { pos: [0.0, 0.08 * e, 0.0], rot: [0.0, t * 140.0, 0.0], scale: [0.35 + 0.90 * e; 3] });
                poses.push(m);
            }
            true
        }

        "capture_orb_fail" => {
            model.add_bone("shards", Some("root"), [0.0, 0.32, 0.0], [0.0; 3]);
            model.add_bone("shock", Some("root"), [0.0, 0.16, 0.0], [0.0; 3]);
            for i in 0..6 {
                let a = (i as f32) * TAU / 6.0;
                let (v, f) = make_crystal(0.085, 0.22, 5, [a.cos() * 0.26, 0.06 * ((i % 2) as f32 - 0.5), a.sin() * 0.26]);
                model.add_part(make_mesh_part(format!("fail_shard_{i}"), "shards", v, f, if i % 2 == 0 { c_pri } else { c_acc }, mat_solid.clone(), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_torus(0.46, 0.032, 24, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("fail_shockwave", "shock", v, f, c_sec, mat_aura.clone(), 0.0, Some(c_core), false));
            for fi in 0..n_frames {
                let t = fi as f32 / n_frames.max(1) as f32;
                let e = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("shards".into(), BonePose { pos: [0.0, 0.12 * (t * PI).sin(), 0.0], rot: [0.0, t * 220.0, 0.0], scale: [0.55 + 1.15 * e; 3] });
                m.insert("shock".into(), BonePose { pos: [0.0, 0.0, 0.0], rot: [0.0, -t * 160.0, 0.0], scale: [0.40 + 1.35 * e, 0.65, 0.40 + 1.35 * e] });
                poses.push(m);
            }
            true
        }

        "hourly_grade_halo" => {
            model.add_bone("seal_ring", Some("root"), [0.0, 0.05, 0.0], [0.0; 3]);
            model.add_bone("pillars", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            let (v, f) = make_torus(0.68, 0.028, 32, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("halo_outer_ring", "seal_ring", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            let (v, f) = make_torus(0.48, 0.020, 28, 6, [0.0, 0.03, 0.0], false);
            model.add_part(make_mesh_part("halo_inner_ring", "seal_ring", v, f, c_sec, mat_aura.clone(), 0.0, Some(c_core), false));
            for i in 0..6 {
                let a = (i as f32) * TAU / 6.0;
                let (v, f) = make_crystal(0.055, 0.34, 6, [a.cos() * 0.62, 0.16, a.sin() * 0.62]);
                model.add_part(make_mesh_part(format!("halo_pillar_{i}"), "pillars", v, f, if i % 2 == 0 { c_acc } else { c_pri }, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            for fi in 0..n_frames {
                let t = fi as f32 / n_frames.max(1) as f32;
                let bob = 0.06 * (t * TAU).sin();
                let mut m = BTreeMap::new();
                m.insert("seal_ring".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 360.0, 0.0], scale: [1.0 + 0.06 * (t * TAU).sin(); 3] });
                m.insert("pillars".into(), BonePose { pos: [0.0, bob, 0.0], rot: [0.0, -t * 180.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
