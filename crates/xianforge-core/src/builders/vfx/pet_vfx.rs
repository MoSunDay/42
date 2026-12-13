//! Dedicated Independent 3D Pet VFX Geometry Builders (Zero School-VFX Clones!):
//! - `pet_meteor_rock`: Falling faceted magma boulder + exploding debris + earth crater shockwave
//! - `pet_dragon_rend`: 3 curving azure-gold dragon claws + spatial rift shard burst
//! - `pet_karma_duality`: Counter-rotating Yang-Gold / Yin-Violet Taiji judgment wheel & dual eyes
//! - `pet_nirvana_ember`: Twin phoenix ember wings + blazing solar detonation core
//! - `pet_burn_aura`: Helical rising twin soul-flame ribbons + pulsing ember crown

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_crystal, make_extruded_polygon, make_sphere, make_torus, make_tube, xform_verts,
};

use super::{ease_out_cubic, make_crescent_arc, VfxCtx};

pub(super) fn build_pet_vfx(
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
        // ==================== 陨石诀: Sky-Crashing Faceted Magma Boulder ====================
        "pet_meteor_rock" => {
            model.add_bone("boulder", Some("root"), [0.0, 0.35, 0.0], [0.0; 3]);
            model.add_bone("debris", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("crater", Some("root"), [0.0, 0.04, 0.0], [0.0; 3]);

            // Craggy faceted volcanic rock core + protruding crystalline basalt spikes + glowing magma seam
            let (v, f) = make_sphere(0.32, 0.28, 0.30, 5, 7, [0.0; 3]);
            model.add_part(make_mesh_part("meteor_core", "boulder", v, f, c_pri, mat_solid.clone(), 0.22, Some(c_acc), false));
            for i in 0..5 {
                let a = (i as f32 * 72.0).to_radians();
                let (v, f) = make_crystal(0.11, 0.26, 4, [0.20 * a.cos(), 0.06 * (i as f32 - 2.0), 0.20 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [28.0 * a.sin(), i as f32 * 52.0, 32.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("meteor_ridge_{i}"), "boulder", v, f, c_acc, mat_solid.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.30, 0.042, 16, 6, [0.0; 3], false);
            let v = xform_verts(v, [0.0; 3], [42.0, 0.0, 28.0], [1.0; 3]);
            model.add_part(make_mesh_part("meteor_magma_seam", "boulder", v, f, c_sec, mat_glow.clone(), 0.0, Some(c_core), false));

            // 6 outward-bursting rock debris shards
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.085, 0.24, 5, [0.36 * a.cos(), 0.14, 0.36 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [36.0 * a.sin(), i as f32 * 60.0, -36.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("meteor_chunk_{i}"), "debris", v, f, c_pri, mat_solid.clone(), 0.0, Some(c_sec), false));
            }

            // Ground crater fracture torus + golden earth shockwave
            let (v, f) = make_torus(0.64, 0.060, 18, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("meteor_crater_rim", "crater", v, f, c_sec, mat_glow.clone(), 0.0, Some(c_core), false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let fall_t = (t / 0.44).clamp(0.0, 1.0);
                let boulder_y = 1.95 * (1.0 - fall_t * fall_t);
                let boulder_s = if t < 0.48 { 0.82 + 0.32 * fall_t } else { (1.14 * (1.0 - (t - 0.48) / 0.52)).max(0.05) };
                let blast = ((t - 0.42) / 0.58).clamp(0.0, 1.0);
                let blast_e = ease_out_cubic(blast);
                let mut m = BTreeMap::new();
                m.insert("boulder".into(), BonePose {
                    pos: [0.0, boulder_y, 0.0],
                    rot: [t * 280.0, t * 190.0, 24.0],
                    scale: [boulder_s; 3],
                });
                m.insert("debris".into(), BonePose {
                    pos: [0.0, 0.42 * (blast * PI).sin(), 0.0],
                    rot: [0.0, blast * 140.0, 0.0],
                    scale: [0.15 + 1.45 * blast_e, 0.15 + 1.10 * (blast * PI).sin(), 0.15 + 1.45 * blast_e],
                });
                m.insert("crater".into(), BonePose {
                    pos: [0.0; 3],
                    rot: [0.0, blast * 65.0, 0.0],
                    scale: [0.22 + 1.38 * blast_e, 0.9, 0.22 + 1.38 * blast_e],
                });
                poses.push(m);
            }
            true
        }

        // ==================== 裂空龙噬: 3 Curving Azure-Gold Dragon Claws + Spatial Rift ====================
        "pet_dragon_rend" => {
            model.add_bone("claws", Some("root"), [0.0, 0.62, 0.0], [0.0; 3]);
            model.add_bone("rift", Some("root"), [0.0, 0.54, 0.0], [0.0; 3]);

            // 3 parallel razor-curved dragon claw slash arcs with tapered tips
            for (ci, off_y) in [-0.20f32, 0.0, 0.20].into_iter().enumerate() {
                let (v, f) = make_crescent_arc(0.68 + (ci as f32) * 0.06, 0.14, -108.0, 108.0, 0.42, 16);
                let v = xform_verts(v, [0.0, off_y, 0.0], [22.0, 0.0, -34.0], [1.0; 3]);
                let col = if ci == 1 { c_core } else { c_pri };
                model.add_part(make_mesh_part(format!("dragon_claw_{ci}"), "claws", v, f, col, mat_glow.clone(), 0.0, Some(c_acc), false));
            }
            // Jagged spatial-rift fracture ring & piercing dragon fang crystals
            let (v, f) = make_torus(0.56, 0.036, 12, 6, [0.0; 3], true);
            model.add_part(make_mesh_part("dragon_rift_ring", "rift", v, f, c_acc, mat_glow.clone(), 0.0, Some(c_core), false));
            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_crystal(0.065, 0.34, 4, [0.42 * a.cos(), 0.42 * a.sin(), 0.0]);
                let v = xform_verts(v, [0.0; 3], [0.0, 0.0, i as f32 * 90.0 - 45.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("dragon_rift_shard_{i}"), "rift", v, f, c_sec, mat_aura.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let sweep = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("claws".into(), BonePose {
                    pos: [0.0, 0.14 * (1.0 - sweep), 0.18 * (t * PI).sin()],
                    rot: [0.0, -90.0 + 210.0 * sweep, -16.0 * (1.0 - t)],
                    scale: [0.55 + 0.72 * (t * PI).sin(); 3],
                });
                m.insert("rift".into(), BonePose {
                    pos: [0.0; 3],
                    rot: [0.0, 0.0, -t * 160.0],
                    scale: [0.25 + 1.25 * sweep; 3],
                });
                poses.push(m);
            }
            true
        }

        // ==================== 阴阳判生: Dual-Tone Yang-Gold / Yin-Violet Taiji Judgment Wheel ====================
        "pet_karma_duality" => {
            model.add_bone("yang_half", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("yin_half", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
            model.add_bone("axis", Some("root"), [0.0, 0.06, 0.0], [0.0; 3]);

            // Yang-Gold upper crescent blade + golden judgment eye orb
            let (v, f) = make_crescent_arc(0.64, 0.22, -10.0, 175.0, 0.0, 18);
            model.add_part(make_mesh_part("karma_yang_arc", "yang_half", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            let (v, f) = make_sphere(0.11, 0.11, 0.11, 10, 14, [0.30, 0.04, 0.0]);
            model.add_part(make_mesh_part("karma_yang_eye", "yang_half", v, f, c_core, mat_glow.clone(), 0.0, None, false));

            // Yin-Violet opposing crescent blade + violet eclipse eye orb
            let (v, f) = make_crescent_arc(0.64, 0.22, 170.0, 355.0, 0.0, 18);
            model.add_part(make_mesh_part("karma_yin_arc", "yin_half", v, f, c_sec, mat_glow.clone(), 0.0, Some(c_acc), false));
            let (v, f) = make_sphere(0.11, 0.11, 0.11, 10, 14, [-0.30, 0.04, 0.0]);
            model.add_part(make_mesh_part("karma_yin_eye", "yin_half", v, f, c_acc, mat_solid.clone(), 0.0, None, false));

            // Outer celestial judgment ring & vertical fate spire
            let (v, f) = make_torus(0.76, 0.032, 24, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("karma_outer_ring", "axis", v, f, c_pri, mat_shell.clone(), 0.0, Some(c_sec), false));
            let (v, f) = make_crystal(0.09, 0.92, 6, [0.0, 0.46, 0.0]);
            model.add_part(make_mesh_part("karma_fate_spire", "axis", v, f, c_core, mat_aura.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let spin = ease_out_cubic(t) * 360.0;
                let pulse = 0.72 + 0.46 * (t * PI).sin();
                let mut m = BTreeMap::new();
                m.insert("yang_half".into(), BonePose { pos: [0.0, 0.12 * (t * PI).sin(), 0.0], rot: [12.0, spin, 0.0], scale: [pulse; 3] });
                m.insert("yin_half".into(), BonePose { pos: [0.0, -0.08 * (t * PI).sin(), 0.0], rot: [-12.0, -spin * 0.85, 0.0], scale: [pulse; 3] });
                m.insert("axis".into(), BonePose { pos: [0.0; 3], rot: [0.0, spin * 0.5, 0.0], scale: [0.45 + 0.85 * ease_out_cubic(t), 0.75 + 0.55 * (t * PI).sin(), 0.45 + 0.85 * ease_out_cubic(t)] });
                poses.push(m);
            }
            true
        }

        // ==================== 烬火同归: Twin Phoenix Ember Wings + Nirvana Core Burst ====================
        "pet_nirvana_ember" => {
            model.add_bone("wings", Some("root"), [0.0, 0.54, 0.0], [0.0; 3]);
            model.add_bone("core", Some("root"), [0.0, 0.48, 0.0], [0.0; 3]);

            let wing_poly = [(0.0f32, 0.0f32), (0.32, 0.24), (0.68, 0.36), (0.86, 0.12), (0.56, -0.06), (0.20, -0.14)];
            for side in [-1.0f32, 1.0f32] {
                let mut poly: Vec<(f32, f32)> = wing_poly.iter().map(|&(x, y)| (side * x, y)).collect();
                if side < 0.0 { poly.reverse(); }
                let (v, f) = make_extruded_polygon(&poly, 0.045, 0.0);
                model.add_part(make_mesh_part(if side > 0.0 { "nirvana_wing_l" } else { "nirvana_wing_r" }, "wings", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_sphere(0.28, 0.28, 0.28, 12, 16, [0.0; 3]);
            model.add_part(make_mesh_part("nirvana_sun_core", "core", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.66, 0.052, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("nirvana_blast_ring", "core", v, f, c_acc, mat_aura.clone(), 0.0, Some(c_sec), false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let e = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("wings".into(), BonePose { pos: [0.0, 0.42 * e, 0.0], rot: [-18.0 * (1.0 - t), t * 90.0, 0.0], scale: [0.45 + 0.95 * e, 0.55 + 0.75 * (t * PI).sin(), 0.75 + 0.45 * e] });
                m.insert("core".into(), BonePose { pos: [0.0, 0.14 * (t * PI).sin(), 0.0], rot: [0.0, -t * 210.0, 0.0], scale: [0.35 + 1.30 * e; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 灵兽燃魂: Twin Helical Soul-Flame Ribbons + Ember Crown ====================
        "pet_burn_aura" => {
            model.add_bone("helix", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);
            model.add_bone("crown", Some("root"), [0.0, 0.88, 0.0], [0.0; 3]);

            for strand in 0..2 {
                let phase = strand as f32 * PI;
                let pts: Vec<Vec3> = (0..10)
                    .map(|k| {
                        let u = k as f32 / 9.0;
                        let a = phase + u * TAU * 1.4;
                        let r = 0.46 - 0.12 * u;
                        Vec3::new(a.cos() * r, u * 0.92, a.sin() * r)
                    })
                    .collect();
                let rads = [0.045, 0.055, 0.062, 0.058, 0.052, 0.046, 0.040, 0.032, 0.024, 0.012];
                let (v, f) = make_tube(&pts, &rads, 7, 2, 1.0, true);
                let col = if strand == 0 { c_pri } else { c_sec };
                model.add_part(make_mesh_part(format!("burn_helix_{strand}"), "helix", v, f, col, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            let (v, f) = make_torus(0.32, 0.028, 18, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("burn_crown_ring", "crown", v, f, c_sec, mat_glow.clone(), 0.0, Some(c_core), false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("helix".into(), BonePose { pos: [0.0, 0.06 * (t * TAU).sin(), 0.0], rot: [0.0, t * 360.0, 0.0], scale: [1.0 + 0.08 * (t * TAU).sin(), 1.0, 1.0 + 0.08 * (t * TAU).sin()] });
                m.insert("crown".into(), BonePose { pos: [0.0, 0.05 * (t * TAU).cos(), 0.0], rot: [0.0, -t * 180.0, 0.0], scale: [1.0 + 0.10 * (t * TAU).sin(); 3] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
