//! 灵虚宫 (6) animated skill VFX builders.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, AssetModel, BonePose};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{add_forked_lightning, add_talisman_tablet, ease_out_cubic, VfxCtx};

pub(super) fn build_lingxu_vfx(
    vtype: &str,
    model: &mut AssetModel,
    ctx: &VfxCtx,
    poses: &mut Vec<BTreeMap<String, BonePose>>,
) -> bool {
    let VfxCtx { c_pri, c_sec, c_core, c_acc, mat_glow, mat_aura, mat_solid, mat_shell, n_frames, .. } = ctx;
    let n_frames = *n_frames;
    let (c_pri, c_sec, c_core, c_acc) = (*c_pri, *c_sec, *c_core, *c_acc);

    match vtype {
        // ==================== 灵虚宫 · 封神玄篆 (seal_talisman) ====================
        "seal_talisman" => {
            model.add_bone("talisman", Some("root"), [0.0, 0.70, 0.0], [0.0; 3]);
            model.add_bone("orbit_talismans", Some("root"), [0.0, 0.52, 0.0], [0.0; 3]);
            model.add_bone("rings", Some("root"), [0.0, 0.44, 0.0], [0.0; 3]);

            add_talisman_tablet(model, "seal_main", "talisman", [0.0; 3], [0.0; 3], 1.15, c_sec, c_acc, mat_solid, mat_glow);
            for i in 0..3 {
                let a = (i as f32 * 120.0).to_radians();
                add_talisman_tablet(
                    model,
                    &format!("seal_sub_{i}"),
                    "orbit_talismans",
                    [0.52 * a.cos(), 0.0, 0.52 * a.sin()],
                    [0.0, -(i as f32 * 120.0), 0.0],
                    0.65,
                    c_pri,
                    c_sec,
                    mat_glow,
                    mat_solid,
                );
            }
            for (idx, rx) in [30.0f32, -30.0, 0.0].iter().enumerate() {
                let (v, f) = make_torus(0.58 - idx as f32 * 0.05, 0.024, 24, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0; 3], [*rx, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("seal_ring_{idx}"), "rings", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (TAU * t).sin();
                let constrict = 1.25 - 0.42 * ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("talisman".into(), BonePose { pos: [0.0, 0.14 * (1.0 - t) + 0.04 * s, 0.0], rot: [0.0, 18.0 * s, 0.0], scale: [1.0 + 0.18 * (PI * t).sin(), 1.0 + 0.18 * (PI * t).sin(), 1.0] });
                m.insert("orbit_talismans".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 280.0, 0.0], scale: [constrict, 1.0, constrict] });
                m.insert("rings".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 320.0, 0.0], scale: [constrict, 1.0, constrict] });
                poses.push(m);
            }
            true
        }

        // ==================== 灵虚宫 · 迷神幻阵 (soul_maze) ====================
        "soul_maze" => {
            model.add_bone("bagua_outer", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("bagua_inner", Some("root"), [0.0, 0.36, 0.0], [0.0; 3]);
            model.add_bone("orbs", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.68, 0.030, 8, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("maze_oct_out", "bagua_outer", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.44, 0.026, 8, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("maze_oct_in", "bagua_inner", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.46, 0.26, 0.96, 16, 1.0, 0.0, false, false);
            model.add_part(make_mesh_part("maze_vortex", "bagua_outer", v, f, c_pri, mat_aura.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_sphere(0.085, 0.085, 0.085, 8, 10, [0.46 * a.cos(), 0.0, 0.46 * a.sin()]);
                model.add_part(make_mesh_part(format!("phantom_orb_{i}"), "orbs", v, f, c_core, mat_glow.clone(), 0.0, Some(c_acc), false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let mut m = BTreeMap::new();
                m.insert("bagua_outer".into(), BonePose::rot(0.0, t * 270.0, 0.0));
                m.insert("bagua_inner".into(), BonePose { pos: [0.0, 0.14 * (t * TAU).sin(), 0.0], rot: [0.0, -t * 320.0, 0.0], scale: [1.0 + 0.14 * (PI * t).sin(); 3] });
                m.insert("orbs".into(), BonePose { pos: [0.0, 0.12 * (t * TAU).cos(), 0.0], rot: [0.0, t * 360.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 灵虚宫 · 锁脉天符 (ice_freeze) ====================
        "ice_freeze" => {
            model.add_bone("cage", Some("root"), [0.0, 0.10, 0.0], [0.0; 3]);
            model.add_bone("talisman_top", Some("root"), [0.0, 1.05, 0.0], [0.0; 3]);

            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_crystal(0.14, 0.94, 6, [0.44 * a.cos(), 0.46, 0.44 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [14.0 * a.sin(), 0.0, -14.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("ice_shard_{i}"), "cage", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_core), false));
            }
            let (v, f) = make_torus(0.58, 0.030, 12, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("ice_ring", "cage", v, f, c_core, mat_glow.clone(), 0.0, None, false));
            add_talisman_tablet(model, "ice_seal", "talisman_top", [0.0; 3], [0.0; 3], 0.72, c_sec, c_acc, mat_solid, mat_glow);

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = (0.32 + 0.78 * ease_out_cubic(t)).min(1.10);
                let mut m = BTreeMap::new();
                m.insert("cage".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 90.0, 0.0], scale: [s, s, s] });
                m.insert("talisman_top".into(), BonePose { pos: [0.0, -0.35 * ease_out_cubic(t), 0.0], rot: [0.0, t * 180.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 灵虚宫 · 蚀骨玄印 (bone_shred_mark) ====================
        "bone_shred_mark" => {
            model.add_bone("spears", Some("root"), [0.0, 0.55, 0.0], [0.0; 3]);
            model.add_bone("shards", Some("root"), [0.0, 0.48, 0.0], [0.0; 3]);
            model.add_bone("ring", Some("root"), [0.0, 0.12, 0.0], [0.0; 3]);

            for (idx, (rx, rz)) in [(38.0f32, 38.0f32), (-38.0, -38.0), (38.0, -38.0), (-38.0, 38.0)].into_iter().enumerate() {
                let (v, f) = make_crystal(0.055, 0.68, 4, [0.0, 0.28, 0.0]);
                let v = xform_verts(v, [0.0; 3], [rx, idx as f32 * 45.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("shigu_spear_{idx}"), "spears", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_acc), false));
            }
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_box(0.16, 0.22, 0.032, [0.46 * a.cos(), 0.08 * ((i % 2) as f32), 0.46 * a.sin()], 0.004);
                model.add_part(make_mesh_part(format!("armor_plate_{i}"), "shards", v, f, c_sec, mat_shell.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.58, 0.030, 12, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("shigu_ring", "ring", v, f, c_acc, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let burst = ease_out_cubic(t);
                let mut m = BTreeMap::new();
                m.insert("spears".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 180.0, 0.0], scale: [1.2 - 0.35 * burst; 3] });
                m.insert("shards".into(), BonePose { pos: [0.0, -0.18 * burst, 0.0], rot: [0.0, -t * 140.0, 0.0], scale: [0.6 + 0.85 * burst; 3] });
                m.insert("ring".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [0.5 + 0.78 * burst, 1.0, 0.5 + 0.78 * burst] });
                poses.push(m);
            }
            true
        }

        // ==================== 灵虚宫 · 澄心道诀 (taiji_cleanse) ====================
        "taiji_cleanse" => {
            model.add_bone("disc", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
            model.add_bone("ribbons", Some("root"), [0.0, 0.20, 0.0], [0.0; 3]);

            let (v, f) = make_torus(0.58, 0.028, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("taiji_outer", "disc", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            for (idx, (sx, col)) in [(-0.24f32, c_core), (0.24, c_pri)].into_iter().enumerate() {
                let (v, f) = make_sphere(0.11, 0.07, 0.11, 8, 12, [sx, 0.06, 0.0]);
                model.add_part(make_mesh_part(format!("taiji_eye_{idx}"), "disc", v, f, col, mat_glow.clone(), 0.0, None, false));
            }
            for i in 0..3 {
                let base_a = (i as f32 * 120.0).to_radians();
                let pts: Vec<Vec3> = (0..8)
                    .map(|k| {
                        let a = base_a + k as f32 * 0.72;
                        Vec3::new(0.48 * a.cos(), k as f32 * 0.15, 0.48 * a.sin())
                    })
                    .collect();
                let (v, f) = make_ribbon(&pts, &[0.02, 0.05, 0.04, 0.012], 0.008, 3);
                model.add_part(make_mesh_part(format!("cleanse_rib_{i}"), "ribbons", v, f, if i == 0 { c_core } else { c_sec }, mat_glow.clone(), 0.0, None, false));
            }

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let s = 0.72 + 0.42 * (PI * t).sin();
                let mut m = BTreeMap::new();
                m.insert("disc".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 300.0, 0.0], scale: [s, 1.0, s] });
                m.insert("ribbons".into(), BonePose { pos: [0.0, 0.34 * t, 0.0], rot: [0.0, -t * 260.0, 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            true
        }

        // ==================== 灵虚宫 · 太乙惊雷 (talisman_thunder) ====================
        "talisman_thunder" => {
            model.add_bone("talisman", Some("root"), [0.0, 1.24, 0.0], [0.0; 3]);
            model.add_bone("bolt", Some("root"), [0.0; 3], [0.0; 3]);
            model.add_bone("ring", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);

            add_talisman_tablet(model, "taiyi_fu", "talisman", [0.0; 3], [0.0; 3], 0.85, c_sec, c_acc, mat_solid, mat_glow);
            add_forked_lightning(
                model,
                "taiyi_bolt",
                "bolt",
                Vec3::new(0.0, 1.22, 0.0),
                Vec3::new(0.0, 0.06, 0.0),
                0.13,
                0.068,
                c_core,
                c_pri,
                mat_glow,
                mat_aura,
            );
            let (v, f) = make_torus(0.50, 0.028, 8, 6, [0.0; 3], false);
            model.add_part(make_mesh_part("taiyi_oct", "ring", v, f, c_sec, mat_glow.clone(), 0.0, None, false));

            for i in 0..n_frames {
                let t = i as f32 / (n_frames - 1).max(1) as f32;
                let flick = if i % 2 == 0 { 1.16 } else { 0.80 };
                let mut m = BTreeMap::new();
                m.insert("talisman".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 240.0, 0.0], scale: [1.0 + 0.22 * (PI * t).sin(); 3] });
                m.insert("bolt".into(), BonePose { pos: [0.0; 3], rot: [0.0, t * 180.0, 0.0], scale: [flick, 1.0, flick] });
                m.insert("ring".into(), BonePose { pos: [0.0; 3], rot: [0.0, -t * 270.0, 0.0], scale: [0.45 + 0.85 * ease_out_cubic(t), 1.0, 0.45 + 0.85 * ease_out_cubic(t)] });
                poses.push(m);
            }
            true
        }

        _ => false,
    }
}
