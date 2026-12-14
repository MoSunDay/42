//! Procedural 3D->2.5D VFX builders for XianLife crafting & taming milestones:
//! - `life_forge_jia`: Ascending golden anvil flame pillar & spinning Tiangan crown ring
//! - `life_alchemy_double`: Twin orbiting emerald spirit pearls rising over an eight-trigram ring
//! - `life_artifact_cast`: Concentric celestial star-rings converging onto a luminous spirit core
//! - `life_taming_guard`: Protective violet-jade hexagram barrier expanding around a spirit crest

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{make_crystal, make_sphere, make_torus, make_tube, xform_verts};

use super::{ease_out_cubic, VfxCtx};

pub(super) fn build_life_craft_vfx(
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
        "life_forge_jia" => {
            model.add_bone("pillar", Some("root"), [0.0, 0.24, 0.0], [0.0; 3]);
            model.add_bone("crown", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);
            let (cv, cf) = make_crystal(0.24, 0.62, 6, [0.0; 3]);
            model.add_part(make_mesh_part("forge_core_pillar", "pillar", cv, cf, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            let (rv, rf) = make_torus(0.54, 0.042, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("forge_gold_ring", "crown", rv, rf, c_pri, mat_aura.clone(), 0.0, Some(c_core), false));
            for i in 0..6 {
                let a = (i as f32) * TAU / 6.0;
                let (sv, sf) = make_crystal(0.07, 0.22, 4, [a.cos() * 0.48, 0.0, a.sin() * 0.48]);
                model.add_part(make_mesh_part(format!("forge_spark_{i}"), "crown", sv, sf, c_acc, mat_solid.clone(), 0.0, Some(c_core), false));
            }
            for f in 0..n_frames {
                let t = f as f32 / (n_frames.max(2) - 1) as f32;
                let e = ease_out_cubic(t);
                let mut pose = BTreeMap::new();
                pose.insert("pillar".into(), BonePose { pos: [0.0, 0.10 + 0.35 * e, 0.0], rot: [0.0, t * 180.0, 0.0], scale: [0.7 + 0.5 * e, 0.5 + 0.9 * e, 0.7 + 0.5 * e] });
                pose.insert("crown".into(), BonePose { pos: [0.0, 0.32 + 0.28 * e, 0.0], rot: [0.0, t * 360.0, 0.0], scale: [0.5 + 0.75 * e; 3] });
                poses.push(pose);
            }
            true
        }
        "life_alchemy_double" => {
            model.add_bone("pearls", Some("root"), [0.0, 0.36, 0.0], [0.0; 3]);
            model.add_bone("trigram", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);
            for sign in [-1.0_f32, 1.0_f32] {
                let (sv, sf) = make_sphere(0.14, 0.14, 0.14, 12, 12, [sign * 0.28, 0.0, 0.0]);
                model.add_part(make_mesh_part(format!("alchemy_pearl_{}", if sign > 0.0 { "a" } else { "b" }), "pearls", sv, sf, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            }
            let (tv, tf) = make_torus(0.52, 0.036, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("alchemy_ring", "trigram", tv, tf, c_pri, mat_aura.clone(), 0.0, Some(c_core), false));
            let (tv2, tf2) = make_torus(0.34, 0.028, 20, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("alchemy_inner_ring", "trigram", tv2, tf2, c_acc, mat_shell.clone(), 0.0, Some(c_sec), false));
            for f in 0..n_frames {
                let t = f as f32 / (n_frames.max(2) - 1) as f32;
                let e = ease_out_cubic(t);
                let mut pose = BTreeMap::new();
                pose.insert("pearls".into(), BonePose { pos: [0.0, 0.16 + 0.42 * e, 0.0], rot: [0.0, t * 540.0, 0.0], scale: [0.6 + 0.55 * e; 3] });
                pose.insert("trigram".into(), BonePose { pos: [0.0, 0.06, 0.0], rot: [0.0, -t * 180.0, 0.0], scale: [0.75 + 0.45 * e; 3] });
                poses.push(pose);
            }
            true
        }
        "life_artifact_cast" => {
            model.add_bone("orb", Some("root"), [0.0, 0.40, 0.0], [0.0; 3]);
            model.add_bone("orbit_a", Some("root"), [0.0, 0.40, 0.0], [0.0; 3]);
            model.add_bone("orbit_b", Some("root"), [0.0, 0.40, 0.0], [0.0; 3]);
            let (ov, of) = make_crystal(0.18, 0.34, 8, [0.0; 3]);
            model.add_part(make_mesh_part("artifact_core", "orb", ov, of, c_core, mat_glow.clone(), 0.0, Some(c_pri), false));
            let (r1v, r1f) = make_torus(0.46, 0.032, 24, 8, [0.0; 3], false);
            let r1v = xform_verts(r1v, [0.0; 3], [26.0, 0.0, 14.0], [1.0; 3]);
            model.add_part(make_mesh_part("artifact_orbit_a", "orbit_a", r1v, r1f, c_pri, mat_aura.clone(), 0.0, Some(c_core), false));
            let (r2v, r2f) = make_torus(0.38, 0.028, 20, 8, [0.0; 3], false);
            let r2v = xform_verts(r2v, [0.0; 3], [-26.0, 40.0, -18.0], [1.0; 3]);
            model.add_part(make_mesh_part("artifact_orbit_b", "orbit_b", r2v, r2f, c_acc, mat_solid.clone(), 0.0, Some(c_core), false));
            for f in 0..n_frames {
                let t = f as f32 / (n_frames.max(2) - 1) as f32;
                let e = ease_out_cubic(t);
                let mut pose = BTreeMap::new();
                pose.insert("orb".into(), BonePose { pos: [0.0, 0.34 + 0.14 * e, 0.0], rot: [0.0, t * 360.0, 0.0], scale: [0.55 + 0.65 * e; 3] });
                pose.insert("orbit_a".into(), BonePose { pos: [0.0, 0.38, 0.0], rot: [20.0, t * 360.0, 10.0], scale: [1.2 - 0.3 * e; 3] });
                pose.insert("orbit_b".into(), BonePose { pos: [0.0, 0.38, 0.0], rot: [-20.0, -t * 360.0, -10.0], scale: [1.15 - 0.25 * e; 3] });
                poses.push(pose);
            }
            true
        }
        "life_taming_guard" => {
            model.add_bone("seal", Some("root"), [0.0, 0.20, 0.0], [0.0; 3]);
            model.add_bone("ribbon", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
            let (sv, sf) = make_torus(0.56, 0.038, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("taming_outer_seal", "seal", sv, sf, c_pri, mat_aura.clone(), 0.0, Some(c_core), false));
            let mut pts = Vec::with_capacity(19);
            for i in 0..=18 {
                let u = i as f32 / 18.0;
                let a = u * TAU;
                pts.push(Vec3::new(a.cos() * 0.40, 0.14 * (u * TAU * 2.0).sin(), a.sin() * 0.40));
            }
            let radii = vec![0.028; pts.len()];
            let (rv, rf) = make_tube(&pts, &radii, 6, 1, 1.0, false);
            model.add_part(make_mesh_part("taming_guard_ribbon", "ribbon", rv, rf, c_acc, mat_glow.clone(), 0.0, Some(c_core), false));
            let (cv, cf) = make_sphere(0.14, 0.14, 0.14, 10, 12, [0.0; 3]);
            model.add_part(make_mesh_part("taming_heart_core", "ribbon", cv, cf, c_sec, mat_shell.clone(), 0.0, Some(c_pri), false));
            for f in 0..n_frames {
                let t = f as f32 / (n_frames.max(2) - 1) as f32;
                let e = ease_out_cubic(t);
                let mut pose = BTreeMap::new();
                pose.insert("seal".into(), BonePose { pos: [0.0, 0.10 + 0.16 * e, 0.0], rot: [0.0, t * 180.0, 0.0], scale: [0.6 + 0.6 * e; 3] });
                pose.insert("ribbon".into(), BonePose { pos: [0.0, 0.24 + 0.26 * e, 0.0], rot: [0.0, -t * 360.0, 0.0], scale: [0.65 + 0.55 * e; 3] });
                poses.push(pose);
            }
            true
        }
        _ => false,
    }
}
